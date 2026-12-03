//! Skill-folder discovery and validation.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use globset::{Glob, GlobSet, GlobSetBuilder};
use unicode_normalization::UnicodeNormalization;

/// One valid skill discovered beneath the configured root.
#[derive(Debug, Clone)]
pub struct DiscoveredSkill {
    /// Frontmatter name, as written in the skill file.
    pub name: String,
    /// Frontmatter description, as written in the skill file.
    pub description: String,
    /// Root-relative path to `SKILL.md`, with forward slashes.
    pub file: String,
    /// Complete UTF-8 file contents.
    pub raw: String,
    /// Lowercase hexadecimal MD5 of `raw`.
    pub md5: String,
    /// Whether the skill directory is deeper than a direct child of root.
    pub nested: bool,
    /// Whether another record with this name is the canonical winner.
    pub duplicate: bool,
    /// Root-relative path of the canonical same-name record in the same scope.
    pub canonical: Option<String>,
    /// Agent scope (`.<agent>` folder directly in the root); `None` for the global scope.
    pub agent: Option<String>,
}

/// A skill candidate excluded from indexing because validation failed.
#[derive(Debug, Clone)]
pub struct BrokenSkill {
    /// Root-relative path to the broken `SKILL.md`.
    pub file: String,
    /// All applicable validation failure codes.
    pub codes: Vec<String>,
}

/// A discovery warning for a broken, nested, or duplicate skill.
#[derive(Debug, Clone)]
pub struct Warning {
    /// Root-relative path associated with the warning.
    pub file: String,
    /// Human-readable warning details; caller supplies timestamps/logging.
    pub message: String,
}

/// Complete discovery output; warnings are returned without writing logs.
#[derive(Debug, Clone)]
pub struct Discovery {
    /// Valid records, including duplicate and nested records.
    pub skills: Vec<DiscoveredSkill>,
    /// Invalid candidates omitted from `skills`.
    pub broken: Vec<BrokenSkill>,
    /// Per-run warnings for broken, nested, and duplicate records.
    pub warnings: Vec<Warning>,
}

/// Find and validate skill files under `root` using configured selection rules.
pub fn discover(
    root: &Path,
    depth: usize,
    exclude_paths: &[String],
    include_dirs: &[String],
) -> Result<Discovery, String> {
    let root = root.canonicalize().map_err(|_| {
        format!(
            "Cannot read skills root {}. Check that it exists and is accessible.",
            root.display()
        )
    })?;
    let excludes = compile_globs(exclude_paths)?;
    let includes = compile_globs(include_dirs)?;
    let mut discovery = Discovery {
        skills: Vec::new(),
        broken: Vec::new(),
        warnings: Vec::new(),
    };
    let ctx = Ctx {
        root: &root,
        max_depth: depth,
        excludes: &excludes,
        includes: &includes,
        agent: None,
    };
    walk(&ctx, &root, 0, &mut Vec::new(), &mut discovery)?;
    classify(&mut discovery);
    Ok(discovery)
}

fn compile_globs(patterns: &[String]) -> Result<GlobSet, String> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        builder.add(Glob::new(pattern).map_err(|_| {
            format!("Invalid discovery glob {pattern}. Correct the configured path pattern.")
        })?);
    }
    builder.build().map_err(|_| {
        "Cannot compile discovery path patterns. Check exclude_paths and include_dirs.".to_string()
    })
}

/// Fixed parameters of one walk: the whole root, or one agent scope inside it.
#[derive(Clone, Copy)]
struct Ctx<'a> {
    root: &'a Path,
    max_depth: usize,
    excludes: &'a GlobSet,
    includes: &'a GlobSet,
    agent: Option<&'a str>,
}

fn walk(
    ctx: &Ctx,
    dir: &Path,
    dir_depth: usize,
    stack: &mut Vec<PathBuf>,
    out: &mut Discovery,
) -> Result<(), String> {
    let Ok(canonical) = dir.canonicalize() else {
        return Ok(());
    };
    if !canonical.starts_with(ctx.root) || stack.contains(&canonical) {
        return Ok(());
    }
    stack.push(canonical);
    let result = walk_entered(ctx, dir, dir_depth, stack, out);
    stack.pop();
    result
}

fn walk_entered(
    ctx: &Ctx,
    dir: &Path,
    dir_depth: usize,
    stack: &mut Vec<PathBuf>,
    out: &mut Discovery,
) -> Result<(), String> {
    let max_depth = ctx.max_depth;
    if excluded(ctx.excludes, &relative_slashes(ctx.root, dir)) {
        return Ok(());
    }
    if dir_depth > 0 && (max_depth == 0 || dir_depth <= max_depth) {
        consider_skill(ctx, dir, dir_depth, out)?;
    }
    if max_depth != 0 && dir_depth >= max_depth && ctx.includes.is_empty() {
        return Ok(());
    }
    let entries = fs::read_dir(dir).map_err(|_| {
        format!(
            "Cannot read discovery directory {}. Check its permissions and filesystem availability.",
            dir.display()
        )
    })?;
    for entry in entries {
        let entry = entry.map_err(|_| {
            format!(
                "Cannot read an entry in discovery directory {}. Check its permissions and filesystem availability.",
                dir.display()
            )
        })?;
        visit_child(ctx, &entry.path(), dir_depth, stack, out)?;
    }
    Ok(())
}

fn visit_child(
    ctx: &Ctx,
    path: &Path,
    dir_depth: usize,
    stack: &mut Vec<PathBuf>,
    out: &mut Discovery,
) -> Result<(), String> {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return Ok(());
    };
    if !meta.is_dir() && !meta.file_type().is_symlink() {
        return Ok(());
    }
    let child_rel = relative_slashes(ctx.root, path);
    if excluded(ctx.excludes, &child_rel) {
        return Ok(());
    }
    let Ok(target) = path.canonicalize() else {
        return Ok(());
    };
    if !target.starts_with(ctx.root) || stack.contains(&target) {
        return Ok(());
    }
    if !fs::metadata(&target).is_ok_and(|meta| meta.is_dir()) {
        return Ok(());
    }
    if let Some(agent) = scope_name(ctx, dir_depth, path)
        && has_direct_valid_skill(ctx, path)
    {
        let scoped = Ctx {
            agent: Some(&agent),
            ..*ctx
        };
        return walk(&scoped, path, 0, stack, out);
    }
    if ctx.includes.is_match(&child_rel) {
        return consider_skill(ctx, path, dir_depth + 1, out);
    }
    if ctx.max_depth == 0 || dir_depth < ctx.max_depth || !ctx.includes.is_empty() {
        walk(ctx, path, dir_depth + 1, stack, out)?;
    }
    Ok(())
}

/// The agent name when `path` is a direct child of the root named `.<agent>`.
fn scope_name(ctx: &Ctx, dir_depth: usize, path: &Path) -> Option<String> {
    if ctx.agent.is_some() || dir_depth != 0 {
        return None;
    }
    let name = path.file_name()?.to_str()?.strip_prefix('.')?;
    valid_agent_name(name).then(|| name.to_string())
}

/// Agent names are lowercase and match `[a-z0-9][a-z0-9-]*`.
fn valid_agent_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Whether a candidate scope folder holds a direct child folder with a valid `SKILL.md`.
fn has_direct_valid_skill(ctx: &Ctx, scope: &Path) -> bool {
    let Ok(entries) = fs::read_dir(scope) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let dir = entry.path();
        let file = dir.join("SKILL.md");
        if excluded(ctx.excludes, &relative_slashes(ctx.root, &dir))
            || excluded(ctx.excludes, &relative_slashes(ctx.root, &file))
            || !fs::metadata(&dir).is_ok_and(|meta| meta.is_dir())
        {
            return false;
        }
        let Ok(raw) = fs::read_to_string(&file) else {
            return false;
        };
        validate(&raw, dir.file_name().and_then(|v| v.to_str()).unwrap_or("")).is_ok()
    })
}

fn consider_skill(
    ctx: &Ctx,
    dir: &Path,
    dir_depth: usize,
    out: &mut Discovery,
) -> Result<(), String> {
    let root = ctx.root;
    let path = dir.join("SKILL.md");
    if excluded(ctx.excludes, &relative_slashes(root, &path)) {
        return Ok(());
    }
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => {
            return Err(format!(
                "Cannot inspect skill file {}. Check its permissions and filesystem availability.",
                path.display()
            ));
        }
    };
    let file = relative_slashes(root, &path);
    let mut codes = Vec::new();
    if !meta.file_type().is_file() {
        codes.push("not_a_file".to_string());
    } else {
        match fs::read(&path) {
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(raw) => {
                    match validate(&raw, dir.file_name().and_then(|v| v.to_str()).unwrap_or("")) {
                        Ok((name, description)) => {
                            let md5 = digest(raw.as_bytes());
                            out.skills.push(DiscoveredSkill {
                                name,
                                description,
                                file,
                                raw,
                                md5,
                                nested: dir_depth > 1,
                                duplicate: false,
                                canonical: None,
                                agent: ctx.agent.map(str::to_string),
                            });
                            if dir_depth > 1 {
                                out.warnings.push(Warning {
                                    file: out.skills.last().unwrap().file.clone(),
                                    message: scoped_message("nested skill", ctx.agent),
                                });
                            }
                            return Ok(());
                        }
                        Err(found) => codes = found,
                    }
                }
                Err(_) => codes.push("not_utf8".into()),
            },
            Err(_) => {
                return Err(format!(
                    "Cannot read skill file {}. Check its permissions and encoding.",
                    path.display()
                ));
            }
        }
    }
    if !codes.is_empty() {
        out.warnings.push(Warning {
            file: file.clone(),
            message: codes.join("; "),
        });
        out.broken.push(BrokenSkill { file, codes });
    }
    Ok(())
}

fn validate(raw: &str, folder: &str) -> Result<(String, String), Vec<String>> {
    let mut codes = Vec::new();
    let Some(frontmatter) = frontmatter(raw, &mut codes) else {
        return Err(codes);
    };
    let parsed = serde_yaml_ng::from_str::<serde_yaml_ng::Value>(frontmatter);
    let value = match parsed {
        Ok(value) => value,
        Err(_) => {
            codes.push("invalid_yaml".into());
            serde_yaml_ng::Value::Null
        }
    };
    let name = yaml_string(&value, "name");
    let description = yaml_string(&value, "description");
    if name.as_deref().is_none_or(str::is_empty) {
        codes.push("missing_name".into());
    }
    if description.as_deref().is_none_or(str::is_empty) {
        codes.push("missing_description".into());
    }
    if let Some(name) = &name
        && name.nfc().collect::<String>() != folder.nfc().collect::<String>()
    {
        codes.push("name_mismatch".into());
    }
    if codes.is_empty() {
        Ok((name.unwrap(), description.unwrap()))
    } else {
        Err(codes)
    }
}

fn frontmatter<'a>(raw: &'a str, codes: &mut Vec<String>) -> Option<&'a str> {
    let after_open = raw
        .strip_prefix("---\r\n")
        .or_else(|| raw.strip_prefix("---\n"));
    let Some(rest) = after_open else {
        codes.push("no_frontmatter".into());
        return None;
    };
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        let clean = line.trim_end_matches(['\r', '\n']);
        if clean == "---" || clean == "..." {
            return Some(&rest[..offset]);
        }
        offset += line.len();
    }
    codes.push("unclosed_frontmatter".into());
    None
}

fn yaml_string(value: &serde_yaml_ng::Value, key: &str) -> Option<String> {
    value
        .as_mapping()?
        .get(serde_yaml_ng::Value::String(key.to_string()))?
        .as_str()
        .map(str::to_string)
}

fn classify(out: &mut Discovery) {
    let mut groups: HashMap<(Option<String>, String), Vec<usize>> = HashMap::new();
    for (idx, skill) in out.skills.iter().enumerate() {
        groups
            .entry((skill.agent.clone(), skill.name.nfc().collect()))
            .or_default()
            .push(idx);
    }
    for indices in groups.values_mut() {
        indices.sort_by(|a, b| {
            out.skills[*a]
                .nested
                .cmp(&out.skills[*b].nested)
                .then_with(|| out.skills[*a].file.cmp(&out.skills[*b].file))
        });
        let winner = indices[0];
        let winner_path = out.skills[winner].file.clone();
        for index in indices.iter().copied() {
            out.skills[index].canonical = Some(winner_path.clone());
        }
        for loser in indices.iter().skip(1).copied() {
            out.skills[loser].duplicate = true;
            let winner_file = winner_path.clone();
            let loser_file = out.skills[loser].file.clone();
            let agent = out.skills[loser].agent.clone();
            out.warnings.push(Warning {
                file: loser_file.clone(),
                message: scoped_message(
                    &format!("duplicate of {winner_file}; losing path {loser_file}"),
                    agent.as_deref(),
                ),
            });
        }
    }
}

fn excluded(globs: &GlobSet, path: &str) -> bool {
    if globs.is_empty() {
        return false;
    }
    let mut parts = path.split('/').collect::<Vec<_>>();
    while !parts.is_empty() {
        let prefix = parts.join("/");
        if globs.is_match(&prefix) || globs.is_match(format!("{prefix}/__discovery_probe__")) {
            return true;
        }
        parts.pop();
    }
    false
}

fn relative_slashes(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

fn scoped_message(message: &str, agent: Option<&str>) -> String {
    match agent {
        Some(agent) => format!("{message} in scope {agent}"),
        None => message.to_string(),
    }
}

/// Lowercase hexadecimal MD5 of a skill file's bytes: the digest incremental builds compare.
pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", md5::compute(bytes))
}
