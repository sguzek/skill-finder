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

/// Compiles configured glob patterns into one set.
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

/// Handles a folder the walk has entered: its own skill check, then its entries.
fn walk_entered(
    ctx: &Ctx,
    dir: &Path,
    dir_depth: usize,
    stack: &mut Vec<PathBuf>,
    out: &mut Discovery,
) -> Result<(), String> {
    if excluded(ctx.excludes, &relative_slashes(ctx.root, dir)) {
        return Ok(());
    }
    if is_skill_depth(ctx, dir_depth) {
        consider_skill(ctx, dir, dir_depth, out)?;
    }
    if stops_at_depth(ctx, dir_depth) {
        return Ok(());
    }
    visit_entries(ctx, dir, dir_depth, stack, out)
}

/// Whether a folder at this depth may hold a skill file.
fn is_skill_depth(ctx: &Ctx, dir_depth: usize) -> bool {
    dir_depth > 0 && (ctx.max_depth == 0 || dir_depth <= ctx.max_depth)
}

/// Whether the walk must not look inside a folder at this depth.
fn stops_at_depth(ctx: &Ctx, dir_depth: usize) -> bool {
    ctx.max_depth != 0 && dir_depth >= ctx.max_depth && ctx.includes.is_empty()
}

/// Reads a folder and visits each of its entries in the order the file system gives.
fn visit_entries(
    ctx: &Ctx,
    dir: &Path,
    dir_depth: usize,
    stack: &mut Vec<PathBuf>,
    out: &mut Discovery,
) -> Result<(), String> {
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

/// Decides what one entry of a folder becomes: an agent scope, an included folder, or a folder to walk.
fn visit_child(
    ctx: &Ctx,
    path: &Path,
    dir_depth: usize,
    stack: &mut Vec<PathBuf>,
    out: &mut Discovery,
) -> Result<(), String> {
    let Some(child_rel) = walkable_child(ctx, path, stack) else {
        return Ok(());
    };
    if let Some(agent) = scope_agent(ctx, dir_depth, path) {
        let scoped = Ctx {
            agent: Some(&agent),
            ..*ctx
        };
        return walk(&scoped, path, 0, stack, out);
    }
    if ctx.includes.is_match(&child_rel) {
        return consider_skill(ctx, path, dir_depth + 1, out);
    }
    if !stops_at_depth(ctx, dir_depth) {
        walk(ctx, path, dir_depth + 1, stack, out)?;
    }
    Ok(())
}

/// The root-relative path of an entry the walk may enter, or `None` when it must be skipped.
fn walkable_child(ctx: &Ctx, path: &Path, stack: &[PathBuf]) -> Option<String> {
    if !is_folder_or_link(path) {
        return None;
    }
    let child_rel = relative_slashes(ctx.root, path);
    if excluded(ctx.excludes, &child_rel) {
        return None;
    }
    if !is_walkable_target(ctx.root, path, stack) {
        return None;
    }
    Some(child_rel)
}

/// Whether an entry is a folder or a symbolic link (or junction), judged without following links.
fn is_folder_or_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir() || meta.file_type().is_symlink())
}

/// Whether the folder a path leads to is a folder inside the root that the walk is not already visiting.
fn is_walkable_target(root: &Path, path: &Path, stack: &[PathBuf]) -> bool {
    let Ok(target) = path.canonicalize() else {
        return false;
    };
    if !target.starts_with(root) || stack.contains(&target) {
        return false;
    }
    fs::metadata(&target).is_ok_and(|meta| meta.is_dir())
}

/// The agent name when `path` is an agent scope: a direct child named `.<agent>` that holds a valid skill.
fn scope_agent(ctx: &Ctx, dir_depth: usize, path: &Path) -> Option<String> {
    let agent = scope_name(ctx, dir_depth, path)?;
    has_direct_valid_skill(ctx, path).then_some(agent)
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
    entries
        .flatten()
        .any(|entry| is_valid_child_skill(ctx, &entry.path()))
}

/// Whether one child of a scope candidate is a non-excluded folder with a valid `SKILL.md`.
fn is_valid_child_skill(ctx: &Ctx, dir: &Path) -> bool {
    let file = dir.join("SKILL.md");
    if excluded(ctx.excludes, &relative_slashes(ctx.root, dir))
        || excluded(ctx.excludes, &relative_slashes(ctx.root, &file))
        || !fs::metadata(dir).is_ok_and(|meta| meta.is_dir())
    {
        return false;
    }
    let Ok(raw) = fs::read_to_string(&file) else {
        return false;
    };
    validate(&raw, folder_name(dir)).is_ok()
}

/// The last component of a folder path as text, or an empty text when there is none.
fn folder_name(dir: &Path) -> &str {
    dir.file_name().and_then(|v| v.to_str()).unwrap_or("")
}

/// The result of reading and validating one `SKILL.md` file.
pub(crate) enum SkillCheck {
    /// The file is a valid skill with these frontmatter values and contents.
    Valid {
        name: String,
        description: String,
        raw: String,
    },
    /// The file fails validation with these codes.
    Broken(Vec<String>),
}

/// Records the `SKILL.md` of one folder as a valid skill, a broken skill, or nothing.
fn consider_skill(
    ctx: &Ctx,
    dir: &Path,
    dir_depth: usize,
    out: &mut Discovery,
) -> Result<(), String> {
    let path = dir.join("SKILL.md");
    let Some(meta) = present_skill_file(ctx, &path)? else {
        return Ok(());
    };
    let file = relative_slashes(ctx.root, &path);
    let check = if meta.file_type().is_file() {
        check_skill_file(&path, folder_name(dir))?
    } else {
        SkillCheck::Broken(vec!["not_a_file".to_string()])
    };
    match check {
        SkillCheck::Valid {
            name,
            description,
            raw,
        } => record_valid(out, ctx, dir_depth, file, name, description, raw),
        SkillCheck::Broken(codes) => record_broken(out, file, codes),
    }
    Ok(())
}

/// Metadata of `SKILL.md` when the file exists and is not excluded; `None` when it is absent or excluded.
fn present_skill_file(ctx: &Ctx, path: &Path) -> Result<Option<fs::Metadata>, String> {
    if excluded(ctx.excludes, &relative_slashes(ctx.root, path)) {
        return Ok(None);
    }
    skill_metadata(path)
}

fn skill_metadata(path: &Path) -> Result<Option<fs::Metadata>, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(format!(
            "Cannot inspect skill file {}. Check its permissions and filesystem availability.",
            path.display()
        )),
    }
}

/// Inspect an explicitly recorded file using the same validation as discovery.
pub(crate) fn read_recorded_skill(path: &Path) -> Result<Option<SkillCheck>, String> {
    let Some(meta) = skill_metadata(path)? else {
        return Ok(None);
    };
    let check = if meta.is_file() {
        let folder = path.parent().map_or("", folder_name);
        check_skill_file(path, folder)?
    } else {
        SkillCheck::Broken(vec!["not_a_file".into()])
    };
    Ok(Some(check))
}

/// Translate discovery's validation codes for a human-facing rebuild warning.
pub(crate) fn describe_validation(codes: &[String]) -> String {
    codes
        .iter()
        .map(|code| match code.as_str() {
            "not_a_file" => "the path is not a regular file",
            "not_utf8" => "the file is not valid UTF-8",
            "no_frontmatter" => "missing frontmatter",
            "unclosed_frontmatter" => "the frontmatter is not closed",
            "invalid_yaml" => "the frontmatter is not valid YAML",
            "missing_name" => "the frontmatter has no skill name",
            "missing_description" => "the frontmatter has no skill description",
            "name_mismatch" => "the skill name does not match its folder name",
            _ => "the skill file failed validation",
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Reads a skill file and validates its contents; an error only when the file cannot be read.
fn check_skill_file(path: &Path, folder: &str) -> Result<SkillCheck, String> {
    let bytes = fs::read(path).map_err(|_| {
        format!(
            "Cannot read skill file {}. Check its permissions and encoding.",
            path.display()
        )
    })?;
    let Ok(raw) = String::from_utf8(bytes) else {
        return Ok(SkillCheck::Broken(vec!["not_utf8".into()]));
    };
    match validate(&raw, folder) {
        Ok((name, description)) => Ok(SkillCheck::Valid {
            name,
            description,
            raw,
        }),
        Err(codes) => Ok(SkillCheck::Broken(codes)),
    }
}

/// Adds a valid skill, and a nested-skill warning when the skill sits deeper than one folder.
fn record_valid(
    out: &mut Discovery,
    ctx: &Ctx,
    dir_depth: usize,
    file: String,
    name: String,
    description: String,
    raw: String,
) {
    let nested = dir_depth > 1;
    if nested {
        out.warnings.push(Warning {
            file: file.clone(),
            message: scoped_message("nested skill", ctx.agent),
        });
    }
    out.skills.push(DiscoveredSkill {
        name,
        description,
        file,
        raw,
        nested,
        duplicate: false,
        canonical: None,
        agent: ctx.agent.map(str::to_string),
    });
}

/// Adds a broken skill and its warning; a record without codes is left out.
fn record_broken(out: &mut Discovery, file: String, codes: Vec<String>) {
    if codes.is_empty() {
        return;
    }
    out.warnings.push(Warning {
        file: file.clone(),
        message: codes.join("; "),
    });
    out.broken.push(BrokenSkill { file, codes });
}

/// Validates the text of a skill file; `Err` carries every failure code found.
fn validate(raw: &str, folder: &str) -> Result<(String, String), Vec<String>> {
    let mut codes = Vec::new();
    let Some(frontmatter) = frontmatter(raw, &mut codes) else {
        return Err(codes);
    };
    let value = parse_yaml(frontmatter, &mut codes);
    let name = yaml_string(&value, "name");
    let description = yaml_string(&value, "description");
    check_required_fields(name.as_deref(), description.as_deref(), folder, &mut codes);
    match (name, description) {
        (Some(name), Some(description)) if codes.is_empty() => Ok((name, description)),
        _ => Err(codes),
    }
}

/// Parses frontmatter text as YAML; invalid YAML adds `invalid_yaml` and yields an empty value.
fn parse_yaml(frontmatter: &str, codes: &mut Vec<String>) -> serde_yaml_ng::Value {
    match serde_yaml_ng::from_str::<serde_yaml_ng::Value>(frontmatter) {
        Ok(value) => value,
        Err(_) => {
            codes.push("invalid_yaml".into());
            serde_yaml_ng::Value::Null
        }
    }
}

/// Adds the missing-field codes and the name-mismatch code, in that order.
fn check_required_fields(
    name: Option<&str>,
    description: Option<&str>,
    folder: &str,
    codes: &mut Vec<String>,
) {
    if name.is_none_or(str::is_empty) {
        codes.push("missing_name".into());
    }
    if description.is_none_or(str::is_empty) {
        codes.push("missing_description".into());
    }
    if name_mismatches(name, folder) {
        codes.push("name_mismatch".into());
    }
}

/// Whether a name differs from the folder name after Unicode NFC normalization.
fn name_mismatches(name: Option<&str>, folder: &str) -> bool {
    name.is_some_and(|name| name.nfc().collect::<String>() != folder.nfc().collect::<String>())
}

/// The text between the opening and closing frontmatter fences; a missing fence adds a code.
fn frontmatter<'a>(raw: &'a str, codes: &mut Vec<String>) -> Option<&'a str> {
    let Some(rest) = after_opening_fence(raw) else {
        codes.push("no_frontmatter".into());
        return None;
    };
    let Some(end) = closing_fence_offset(rest) else {
        codes.push("unclosed_frontmatter".into());
        return None;
    };
    Some(&rest[..end])
}

/// The text that follows the opening `---` line, for LF or CRLF line endings.
fn after_opening_fence(raw: &str) -> Option<&str> {
    raw.strip_prefix("---\r\n")
        .or_else(|| raw.strip_prefix("---\n"))
}

/// The byte offset at which the closing fence line starts, if there is one.
fn closing_fence_offset(rest: &str) -> Option<usize> {
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        if is_closing_fence(line) {
            return Some(offset);
        }
        offset += line.len();
    }
    None
}

/// Whether a line is the closing fence `---` or `...`, ignoring its line ending.
fn is_closing_fence(line: &str) -> bool {
    let clean = line.trim_end_matches(['\r', '\n']);
    clean == "---" || clean == "..."
}

fn yaml_string(value: &serde_yaml_ng::Value, key: &str) -> Option<String> {
    value
        .as_mapping()?
        .get(serde_yaml_ng::Value::String(key.to_string()))?
        .as_str()
        .map(str::to_string)
}

/// Marks duplicates: within each agent scope and name, the first record wins and the rest are losers.
fn classify(out: &mut Discovery) {
    let mut groups = same_name_groups(&out.skills);
    for indices in groups.values_mut() {
        sort_group(&out.skills, indices);
        let winner_path = out.skills[indices[0]].file.clone();
        mark_group(out, indices, &winner_path);
    }
}

/// Skill indices grouped by agent scope and NFC-normalized name.
fn same_name_groups(skills: &[DiscoveredSkill]) -> HashMap<(Option<String>, String), Vec<usize>> {
    let mut groups: HashMap<(Option<String>, String), Vec<usize>> = HashMap::new();
    for (idx, skill) in skills.iter().enumerate() {
        groups
            .entry((skill.agent.clone(), skill.name.nfc().collect()))
            .or_default()
            .push(idx);
    }
    groups
}

/// Orders a group so the winner comes first: direct skills before nested ones, then by path.
fn sort_group(skills: &[DiscoveredSkill], indices: &mut [usize]) {
    indices.sort_by(|a, b| {
        skills[*a]
            .nested
            .cmp(&skills[*b].nested)
            .then_with(|| skills[*a].file.cmp(&skills[*b].file))
    });
}

/// Points every record of a group at the winner, and marks every other record as a duplicate.
fn mark_group(out: &mut Discovery, indices: &[usize], winner_path: &str) {
    for index in indices.iter().copied() {
        out.skills[index].canonical = Some(winner_path.to_string());
    }
    for loser in indices.iter().skip(1).copied() {
        mark_duplicate(out, loser, winner_path);
    }
}

/// Marks one losing record as a duplicate and adds its warning.
fn mark_duplicate(out: &mut Discovery, loser: usize, winner_path: &str) {
    out.skills[loser].duplicate = true;
    let loser_file = out.skills[loser].file.clone();
    let agent = out.skills[loser].agent.clone();
    out.warnings.push(Warning {
        file: loser_file.clone(),
        message: scoped_message(
            &format!("duplicate of {winner_path}; losing path {loser_file}"),
            agent.as_deref(),
        ),
    });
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
