//! Candidate discovery inside one agent skill folder, folder digests and skill validation.

use super::paths;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

/// What kind of candidate a folder is.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Status {
    /// A valid skill that may move.
    Movable,
    /// An invalid skill, with its failure codes.
    Invalid(Vec<String>),
    /// A link or junction, or a folder that holds one.
    Link {
        reason: String,
        owner: Option<String>,
    },
    /// A plugin-managed skill, with the plugin name when known.
    Plugin { owner: Option<String> },
    /// The `skill-finder` bootstrap.
    Bootstrap,
}

/// One direct child of an agent skill folder that holds a `SKILL.md`.
#[derive(Clone, Debug)]
pub struct Candidate {
    /// Folder name, NFC normalised.
    pub name: String,
    /// Holding agent.
    pub agent: String,
    /// Absolute folder.
    pub source: PathBuf,
    /// Relative path to MD5 of each file, when the folder was read.
    pub files: BTreeMap<String, String>,
    /// Folder digest, when computed.
    pub digest: Option<String>,
    /// Classification of this candidate.
    pub status: Status,
}

/// Names that are never candidates and count as kept.
fn is_kept_name(name: &str) -> bool {
    name.starts_with('.') || matches!(name, "plugins" | "commands" | "prompts")
}

/// Candidates of one agent skill folder, sorted by name, and the number of kept children.
pub fn scan(agent: &str, folder: &Path, root: &Path) -> (Vec<Candidate>, usize) {
    let mut names: Vec<(String, PathBuf)> = match fs::read_dir(folder) {
        Ok(entries) => entries
            .filter_map(Result::ok)
            .map(|entry| {
                (
                    entry.file_name().to_string_lossy().into_owned(),
                    entry.path(),
                )
            })
            .collect(),
        Err(_) => return (Vec::new(), 0),
    };
    names.sort();
    let context = Context::new(folder, root);
    let mut found = Vec::new();
    let mut kept = 0;
    for (name, path) in names {
        if is_kept_name(&name) {
            kept += usize::from(fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir()));
            continue;
        }
        if let Some(candidate) = examine(agent, &name, &path, &context) {
            found.push(candidate);
        }
    }
    (found, kept)
}

struct Context {
    root: PathBuf,
    plugin_context: Option<Option<String>>,
}

impl Context {
    fn new(folder: &Path, root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            plugin_context: plugin_above(folder),
        }
    }
}

fn candidate(agent: &str, name: &str, path: &Path, status: Status) -> Candidate {
    Candidate {
        name: name.nfc().collect(),
        agent: agent.to_owned(),
        source: path.to_path_buf(),
        files: BTreeMap::new(),
        digest: None,
        status,
    }
}

fn examine(agent: &str, name: &str, path: &Path, context: &Context) -> Option<Candidate> {
    if name == "skill-finder" {
        return Some(candidate(agent, name, path, Status::Bootstrap));
    }
    if paths::is_link(path) {
        return link_candidate(agent, name, path, &context.root);
    }
    if !fs::metadata(path).is_ok_and(|m| m.is_dir()) || !path.join("SKILL.md").exists() {
        return None;
    }
    if let Some(owner) = &context.plugin_context {
        return Some(candidate(
            agent,
            name,
            path,
            Status::Plugin {
                owner: owner.clone(),
            },
        ));
    }
    if let Some(owner) = plugin_manifest_name(path) {
        return Some(candidate(agent, name, path, Status::Plugin { owner }));
    }
    read_folder(agent, name, path)
}

fn link_candidate(agent: &str, name: &str, path: &Path, root: &Path) -> Option<Candidate> {
    let target = path.canonicalize().ok().map(|t| paths::strip_verbatim(&t));
    if target.as_deref().is_some_and(Path::is_file) {
        return None;
    }
    let reason = match &target {
        Some(target) if paths::inside(target, root) => "already in the root",
        _ => "owned elsewhere",
    };
    let owner = target.map(|t| paths::display(&t));
    Some(candidate(
        agent,
        name,
        path,
        Status::Link {
            reason: reason.to_owned(),
            owner,
        },
    ))
}

fn read_folder(agent: &str, name: &str, path: &Path) -> Option<Candidate> {
    let mut files = BTreeMap::new();
    let mut link = None;
    if walk(path, path, &mut files, &mut link).is_err() {
        let codes = vec!["unreadable".to_owned()];
        return Some(candidate(agent, name, path, Status::Invalid(codes)));
    }
    if let Some(link) = link {
        let status = Status::Link {
            reason: "contains a link".to_owned(),
            owner: Some(paths::display(&link)),
        };
        return Some(candidate(agent, name, path, status));
    }
    let status = match validate_skill_md(&path.join("SKILL.md"), name) {
        Ok(()) => Status::Movable,
        Err(codes) => Status::Invalid(codes),
    };
    let mut found = candidate(agent, name, path, status);
    found.digest = Some(digest_of(&files));
    found.files = files;
    Some(found)
}

/// Walk a folder without following links. The first link found is returned in `link`.
pub fn walk(
    base: &Path,
    dir: &Path,
    files: &mut BTreeMap<String, String>,
    link: &mut Option<PathBuf>,
) -> std::io::Result<()> {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    entries.sort();
    for path in entries {
        if paths::is_link(&path) {
            link.get_or_insert(path);
            continue;
        }
        let meta = fs::symlink_metadata(&path)?;
        if meta.is_dir() {
            walk(base, &path, files, link)?;
        } else if meta.is_file() {
            let relative = path.strip_prefix(base).unwrap_or(&path);
            let text = relative.to_string_lossy().replace('\\', "/");
            files.insert(text, format!("{:x}", md5::compute(fs::read(&path)?)));
        }
    }
    Ok(())
}

/// Folder digest: MD5 over the sorted (relative path, file MD5) list.
pub fn digest_of(files: &BTreeMap<String, String>) -> String {
    let mut text = String::new();
    for (path, md5) in files {
        text.push_str(path);
        text.push('\t');
        text.push_str(md5);
        text.push('\n');
    }
    format!("{:x}", md5::compute(text.as_bytes()))
}

/// Digest of a folder on disk; `None` when it cannot be read or holds a link.
pub fn digest_folder(path: &Path) -> Option<String> {
    let mut files = BTreeMap::new();
    let mut link = None;
    walk(path, path, &mut files, &mut link).ok()?;
    Some(digest_of(&files))
}

/// Folder name rule check shared with auto-discovery: true when the folder holds a valid skill.
pub fn is_valid_skill(dir: &Path) -> bool {
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned());
    name.is_some_and(|name| validate_skill_md(&dir.join("SKILL.md"), &name).is_ok())
}

/// Validate a `SKILL.md` under the discovery rules; `Err` holds the failure codes.
pub fn validate_skill_md(file: &Path, folder: &str) -> Result<(), Vec<String>> {
    let meta = fs::symlink_metadata(file).map_err(|_| vec!["not_a_file".to_owned()])?;
    if !meta.is_file() {
        return Err(vec!["not_a_file".to_owned()]);
    }
    let bytes = fs::read(file).map_err(|_| vec!["not_utf8".to_owned()])?;
    let raw = String::from_utf8(bytes).map_err(|_| vec!["not_utf8".to_owned()])?;
    validate_text(&raw, folder)
}

fn validate_text(raw: &str, folder: &str) -> Result<(), Vec<String>> {
    let Some(front) = frontmatter(raw) else {
        let closed = raw.starts_with("---\n") || raw.starts_with("---\r\n");
        let code = if closed {
            "unclosed_frontmatter"
        } else {
            "no_frontmatter"
        };
        return Err(vec![code.to_owned()]);
    };
    let mut codes = Vec::new();
    let value = serde_yaml_ng::from_str::<serde_yaml_ng::Value>(front).unwrap_or_else(|_| {
        codes.push("invalid_yaml".to_owned());
        serde_yaml_ng::Value::Null
    });
    let name = yaml_string(&value, "name");
    if name.as_deref().is_none_or(str::is_empty) {
        codes.push("missing_name".to_owned());
    }
    if yaml_string(&value, "description").is_none_or(|d| d.is_empty()) {
        codes.push("missing_description".to_owned());
    }
    let mismatch = name.as_deref().is_some_and(|n| {
        !n.is_empty() && n.nfc().collect::<String>() != folder.nfc().collect::<String>()
    });
    if mismatch {
        codes.push("name_mismatch".to_owned());
    }
    if codes.is_empty() { Ok(()) } else { Err(codes) }
}

fn frontmatter(raw: &str) -> Option<&str> {
    let rest = raw
        .strip_prefix("---\r\n")
        .or_else(|| raw.strip_prefix("---\n"))?;
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        let clean = line.trim_end_matches(['\r', '\n']);
        if clean == "---" || clean == "..." {
            return Some(&rest[..offset]);
        }
        offset += line.len();
    }
    None
}

fn yaml_string(value: &serde_yaml_ng::Value, key: &str) -> Option<String> {
    value
        .as_mapping()?
        .get(serde_yaml_ng::Value::String(key.to_owned()))?
        .as_str()
        .map(str::to_owned)
}

const MANIFESTS: [&str; 3] = [
    ".claude-plugin/plugin.json",
    ".codex-plugin/plugin.json",
    ".plugin/plugin.json",
];

/// Plugin name (inner `None` when the manifest names none) when the folder has a manifest.
fn plugin_manifest_name(dir: &Path) -> Option<Option<String>> {
    for manifest in MANIFESTS {
        let file = dir.join(manifest);
        if !file.is_file() {
            continue;
        }
        let name = fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|json| json.get("name")?.as_str().map(str::to_owned));
        return Some(name);
    }
    None
}

/// Plugin context above an agent skill folder: a folder named `plugins`, or a manifest.
fn plugin_above(folder: &Path) -> Option<Option<String>> {
    let home = folder.parent()?;
    for dir in [folder, home] {
        let named = dir.file_name().is_some_and(|n| n == "plugins");
        if named {
            return Some(None);
        }
        if let Some(name) = plugin_manifest_name(dir) {
            return Some(name);
        }
    }
    None
}
