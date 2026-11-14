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
    /// Root-relative path of the canonical same-name record.
    pub canonical: Option<String>,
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
    walk(
        &root,
        &root,
        0,
        depth,
        &excludes,
        &includes,
        &mut Vec::new(),
        &mut discovery,
    )?;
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

#[allow(clippy::too_many_arguments)]
fn walk(
    root: &Path,
    dir: &Path,
    dir_depth: usize,
    max_depth: usize,
    excludes: &GlobSet,
    includes: &GlobSet,
    stack: &mut Vec<PathBuf>,
    out: &mut Discovery,
) -> Result<(), String> {
    let canonical = match dir.canonicalize() {
        Ok(path) => path,
        Err(_) => return Ok(()),
    };
    if !canonical.starts_with(root) || stack.contains(&canonical) {
        return Ok(());
    }
    stack.push(canonical);
    let relative = relative_slashes(root, dir);
    if excluded(excludes, &relative) {
        stack.pop();
        return Ok(());
    }
    if dir_depth > 0 && (max_depth == 0 || dir_depth <= max_depth) {
        consider_skill(root, dir, dir_depth, excludes, out)?;
    }
    if max_depth != 0 && dir_depth >= max_depth && includes.is_empty() {
        stack.pop();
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
        let path = entry.path();
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        if !meta.is_dir() && !meta.file_type().is_symlink() {
            continue;
        }
        let child_rel = relative_slashes(root, &path);
        if excluded(excludes, &child_rel) {
            continue;
        }
        let Ok(target) = path.canonicalize() else {
            continue;
        };
        if !target.starts_with(root) || stack.contains(&target) {
            continue;
        }
        if !fs::metadata(&target).is_ok_and(|meta| meta.is_dir()) {
            continue;
        }
        let included = includes.is_match(&child_rel);
        if included {
            consider_skill(root, &path, dir_depth + 1, excludes, out)?;
        }
        if !included && (max_depth == 0 || dir_depth < max_depth || !includes.is_empty()) {
            walk(
                root,
                &path,
                dir_depth + 1,
                max_depth,
                excludes,
                includes,
                stack,
                out,
            )?;
        }
    }
    stack.pop();
    Ok(())
}

fn consider_skill(
    root: &Path,
    dir: &Path,
    dir_depth: usize,
    excludes: &GlobSet,
    out: &mut Discovery,
) -> Result<(), String> {
    let path = dir.join("SKILL.md");
    if excluded(excludes, &relative_slashes(root, &path)) {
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
                            let md5 = format!("{:x}", md5::compute(raw.as_bytes()));
                            out.skills.push(DiscoveredSkill {
                                name,
                                description,
                                file,
                                raw,
                                md5,
                                nested: dir_depth > 1,
                                duplicate: false,
                                canonical: None,
                            });
                            if dir_depth > 1 {
                                out.warnings.push(Warning {
                                    file: out.skills.last().unwrap().file.clone(),
                                    message: "nested skill".into(),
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
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    for (idx, skill) in out.skills.iter().enumerate() {
        groups
            .entry(skill.name.nfc().collect())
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
            out.warnings.push(Warning {
                file: loser_file.clone(),
                message: format!("duplicate of {winner_file}; losing path {loser_file}"),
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
