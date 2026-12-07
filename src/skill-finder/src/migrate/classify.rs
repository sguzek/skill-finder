//! Candidate discovery inside one agent skill folder, folder digests and skill validation.
//!
//! This is the first step of planning. It looks at each direct child of a source folder and
//! decides what kind of thing it is: a skill that may move, or something that must stay where
//! it is (an invalid skill, a link, a plugin skill, or the `skill-finder` bootstrap). The
//! reasons are in the migrate contract, section "Candidate skills".
//!
//! It also computes the folder digest. Two skill copies are "identical" only if every file in
//! the folder matches, not just `SKILL.md`. The digest is what makes that comparison cheap.
//!
//! It only reads. It must never move, copy, change or delete anything, because a dry run
//! uses it and a dry run must leave the disk untouched.

use super::paths;
use crate::i18n::{msg, t};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

/// Why a skill folder or its `SKILL.md` is invalid. [`ValidationCode::as_str`] is the stable
/// spelling that plans and discovery warnings print.
///
/// The rules match the discovery module, so that `migrate` never moves a skill that the
/// indexer would reject.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ValidationCode {
    /// The folder cannot be read.
    Unreadable,
    /// `SKILL.md` is missing or is not a regular file.
    NotAFile,
    /// `SKILL.md` cannot be read as UTF-8 text.
    NotUtf8,
    /// There is no frontmatter block.
    NoFrontmatter,
    /// The frontmatter block never closes.
    UnclosedFrontmatter,
    /// The frontmatter is not valid YAML.
    InvalidYaml,
    /// The frontmatter has no name.
    MissingName,
    /// The frontmatter has no description.
    MissingDescription,
    /// The name differs from the folder name.
    NameMismatch,
}

impl ValidationCode {
    /// The stable machine spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unreadable => "unreadable",
            Self::NotAFile => "not_a_file",
            Self::NotUtf8 => "not_utf8",
            Self::NoFrontmatter => "no_frontmatter",
            Self::UnclosedFrontmatter => "unclosed_frontmatter",
            Self::InvalidYaml => "invalid_yaml",
            Self::MissingName => "missing_name",
            Self::MissingDescription => "missing_description",
            Self::NameMismatch => "name_mismatch",
        }
    }
}

/// The codes in their machine spelling, separated by `; `.
pub fn join_codes(codes: &[ValidationCode]) -> String {
    let spelled: Vec<&str> = codes.iter().map(|code| code.as_str()).collect();
    spelled.join("; ")
}

/// What kind of candidate a folder is. Only `Movable` can be moved or removed as a duplicate.
///
/// Every other status means "leave it where it is and say why". Such a skill stays
/// advertised by its agent, so `migrate` must not take it away from the agent.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Status {
    /// A valid skill that may move.
    Movable,
    /// An invalid skill, with its failure codes.
    Invalid(Vec<ValidationCode>),
    /// A link or junction, or a folder that holds one. Its owner manages it, not `migrate`.
    Link {
        /// Finished text that says why the link is left alone.
        reason: String,
        /// The link target, or the inner link, when known.
        owner: Option<String>,
    },
    /// A plugin-managed skill. `owner` is the plugin name from its manifest, when it gives one.
    Plugin { owner: Option<String> },
    /// The `skill-finder` bootstrap. `migrate` installs it itself and never moves it.
    Bootstrap,
}

/// One direct child of an agent skill folder that holds a `SKILL.md`.
///
/// Deeper folders are never candidates. The bootstrap folder and links are also kept here,
/// so that the plan can report them.
#[derive(Clone, Debug)]
pub struct Candidate {
    /// Folder name, NFC normalised.
    pub name: String,
    /// Holding agent.
    pub agent: String,
    /// Absolute folder.
    pub source: PathBuf,
    /// Relative path (forward slashes) to MD5 of each file, when the folder was read.
    /// Kept so that a report can name the files in which two copies differ.
    pub files: BTreeMap<String, String>,
    /// Folder digest, when computed.
    pub digest: Option<String>,
    /// Classification of this candidate.
    pub status: Status,
}

/// Names that are never candidates and count as kept. They are agent-owned folders, such as
/// `.system`, not user skills.
fn is_kept_name(name: &str) -> bool {
    name.starts_with('.') || matches!(name, "plugins" | "commands" | "prompts")
}

/// Candidates of one agent skill folder, sorted by name, and the number of kept children.
///
/// A folder that cannot be read gives no candidates. The caller reports the missing folder.
/// The sort keeps the plan, and so the dry run, the same on every run.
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

/// Facts that are the same for every child of one source folder, found once per scan.
struct Context {
    /// The skills root, used to tell a link that already points into it.
    root: PathBuf,
    /// Set when the whole source folder belongs to a plugin. The inner `Option` is the plugin
    /// name, if its manifest gives one.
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

/// Decide what one child of the source folder is. `None` means "not a candidate at all".
///
/// The order matters. The bootstrap name is tested first so that no later rule can make it
/// movable. A link is tested before any read, so `migrate` never follows it into a folder
/// that another owner manages.
fn examine(agent: &str, name: &str, path: &Path, context: &Context) -> Option<Candidate> {
    if name.eq_ignore_ascii_case("skill-finder") {
        return Some(candidate(agent, name, path, Status::Bootstrap));
    }
    if paths::is_link(path) {
        return link_candidate(agent, name, path, &context.root);
    }
    if !is_skill_folder(path) {
        return None;
    }
    examine_skill(agent, name, path, context)
}

/// True when the path is a folder (links followed) that holds a `SKILL.md`.
fn is_skill_folder(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_dir()) && path.join("SKILL.md").exists()
}

/// Classify a skill folder: a plugin when the context or its manifest says so, else a read skill.
fn examine_skill(agent: &str, name: &str, path: &Path, context: &Context) -> Option<Candidate> {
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

/// Report a link or junction. The reason depends on whether its target is already in the root.
///
/// A link that points to a plain file is not a skill folder, so it is ignored.
fn link_candidate(agent: &str, name: &str, path: &Path, root: &Path) -> Option<Candidate> {
    let target = path.canonicalize().ok().map(|t| paths::strip_verbatim(&t));
    if target.as_deref().is_some_and(Path::is_file) {
        return None;
    }
    let reason = match &target {
        Some(target) if paths::inside(target, root) => t!(msg::MIGRATE_CLASSIFY_LINK_IN_ROOT),
        _ => t!(msg::MIGRATE_CLASSIFY_LINK_ELSEWHERE),
    };
    let owner = target.map(|t| paths::display(&t));
    Some(candidate(agent, name, path, Status::Link { reason, owner }))
}

/// Read a skill folder fully: find a nested link, hash every file and validate `SKILL.md`.
///
/// A folder that holds a link inside is not moved, because linked content belongs to its owner.
fn read_folder(agent: &str, name: &str, path: &Path) -> Option<Candidate> {
    let mut files = BTreeMap::new();
    let mut link = None;
    if walk(path, path, &mut files, &mut link).is_err() {
        let codes = vec![ValidationCode::Unreadable];
        return Some(candidate(agent, name, path, Status::Invalid(codes)));
    }
    if let Some(link) = link {
        let status = Status::Link {
            reason: t!(msg::MIGRATE_CLASSIFY_LINK_INSIDE),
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
///
/// It records the MD5 of each file under its relative path. The same walk is used for the
/// source and for the verified copy, so both digests are made in the same way.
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
///
/// The map is sorted, so the same files always give the same digest. A changed script or
/// reference file changes the digest, not only a changed `SKILL.md`.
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
///
/// The executor uses it to prove that a copy equals its source before the source is removed.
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
pub fn validate_skill_md(file: &Path, folder: &str) -> Result<(), Vec<ValidationCode>> {
    let meta = fs::symlink_metadata(file).map_err(|_| vec![ValidationCode::NotAFile])?;
    if !meta.is_file() {
        return Err(vec![ValidationCode::NotAFile]);
    }
    let bytes = fs::read(file).map_err(|_| vec![ValidationCode::NotUtf8])?;
    let raw = String::from_utf8(bytes).map_err(|_| vec![ValidationCode::NotUtf8])?;
    validate_text(&raw, folder)
}

fn validate_text(raw: &str, folder: &str) -> Result<(), Vec<ValidationCode>> {
    let Some(front) = frontmatter(raw) else {
        return Err(vec![missing_frontmatter_code(raw)]);
    };
    let (value, mut codes) = parse_front(front);
    let name = yaml_string(&value, "name");
    codes.extend(missing_field_codes(&value, name.as_deref()));
    if name_mismatches(name.as_deref(), folder) {
        codes.push(ValidationCode::NameMismatch);
    }
    if codes.is_empty() { Ok(()) } else { Err(codes) }
}

/// The code for a file whose frontmatter block is absent (`no_frontmatter`) or never closed.
fn missing_frontmatter_code(raw: &str) -> ValidationCode {
    let closed = raw.starts_with("---\n") || raw.starts_with("---\r\n");
    if closed {
        ValidationCode::UnclosedFrontmatter
    } else {
        ValidationCode::NoFrontmatter
    }
}

/// The parsed frontmatter, or a null value and the `invalid_yaml` code when it does not parse.
fn parse_front(front: &str) -> (serde_yaml_ng::Value, Vec<ValidationCode>) {
    match serde_yaml_ng::from_str::<serde_yaml_ng::Value>(front) {
        Ok(value) => (value, Vec::new()),
        Err(_) => (
            serde_yaml_ng::Value::Null,
            vec![ValidationCode::InvalidYaml],
        ),
    }
}

/// The `missing_name` and `missing_description` codes, in that order.
fn missing_field_codes(value: &serde_yaml_ng::Value, name: Option<&str>) -> Vec<ValidationCode> {
    let mut codes = Vec::new();
    if name.is_none_or(str::is_empty) {
        codes.push(ValidationCode::MissingName);
    }
    if yaml_string(value, "description").is_none_or(|d| d.is_empty()) {
        codes.push(ValidationCode::MissingDescription);
    }
    codes
}

/// True when the name is set and differs from the folder name after NFC normalisation.
fn name_mismatches(name: Option<&str>, folder: &str) -> bool {
    name.is_some_and(|n| {
        !n.is_empty() && n.nfc().collect::<String>() != folder.nfc().collect::<String>()
    })
}

/// The text between the opening and closing `---` lines of a `SKILL.md`, or `None`.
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

/// A string value of a top-level key. Other value types count as absent.
fn yaml_string(value: &serde_yaml_ng::Value, key: &str) -> Option<String> {
    value
        .as_mapping()?
        .get(serde_yaml_ng::Value::String(key.to_owned()))?
        .as_str()
        .map(str::to_owned)
}

/// Where agents keep a plugin manifest. A folder that holds one is a plugin package.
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

#[cfg(test)]
mod refactor_tests {
    use super::*;

    #[test]
    fn a_missing_frontmatter_code_is_unclosed_only_when_a_dash_line_opens_it() {
        assert_eq!(missing_frontmatter_code("x"), ValidationCode::NoFrontmatter);
        assert_eq!(
            missing_frontmatter_code("---\nname: a"),
            ValidationCode::UnclosedFrontmatter
        );
        assert_eq!(
            missing_frontmatter_code("---\r\nname: a"),
            ValidationCode::UnclosedFrontmatter
        );
    }

    #[test]
    fn unparsable_frontmatter_gives_null_and_the_invalid_yaml_code() {
        let (value, codes) = parse_front("name: [");
        assert_eq!(value, serde_yaml_ng::Value::Null);
        assert_eq!(codes, vec![ValidationCode::InvalidYaml]);
    }

    #[test]
    fn parsable_frontmatter_gives_its_value_and_no_code() {
        let (value, codes) = parse_front("name: a");
        assert_eq!(yaml_string(&value, "name").as_deref(), Some("a"));
        assert!(codes.is_empty());
    }

    #[test]
    fn missing_field_codes_name_both_absent_fields_in_order() {
        let value = serde_yaml_ng::Value::Null;
        assert_eq!(
            missing_field_codes(&value, None),
            vec![
                ValidationCode::MissingName,
                ValidationCode::MissingDescription
            ]
        );
    }

    #[test]
    fn missing_field_codes_are_empty_when_name_and_description_are_set() {
        let (value, _) = parse_front("name: a\ndescription: d");
        assert!(missing_field_codes(&value, Some("a")).is_empty());
    }

    #[test]
    fn an_empty_name_is_a_missing_name_code() {
        let (value, _) = parse_front("description: d");
        assert_eq!(
            missing_field_codes(&value, Some("")),
            vec![ValidationCode::MissingName]
        );
    }

    #[test]
    fn a_name_mismatch_needs_a_non_empty_name_that_differs_from_the_folder() {
        assert!(!name_mismatches(None, "a"));
        assert!(!name_mismatches(Some(""), "a"));
        assert!(!name_mismatches(Some("a"), "a"));
        assert!(name_mismatches(Some("a"), "b"));
    }

    fn failure(codes: &[ValidationCode]) -> Result<(), Vec<ValidationCode>> {
        Err(codes.to_vec())
    }

    #[test]
    fn a_text_without_a_frontmatter_block_gives_no_frontmatter() {
        assert_eq!(
            validate_text("# Title\n", "a"),
            failure(&[ValidationCode::NoFrontmatter])
        );
    }

    #[test]
    fn an_unclosed_frontmatter_block_with_lf_gives_unclosed_frontmatter() {
        assert_eq!(
            validate_text("---\nname: a\n", "a"),
            failure(&[ValidationCode::UnclosedFrontmatter])
        );
    }

    #[test]
    fn an_unclosed_frontmatter_block_with_crlf_gives_unclosed_frontmatter() {
        assert_eq!(
            validate_text("---\r\nname: a\r\n", "a"),
            failure(&[ValidationCode::UnclosedFrontmatter])
        );
    }

    #[test]
    fn a_dash_line_without_a_line_break_gives_no_frontmatter() {
        assert_eq!(
            validate_text("---name: a", "a"),
            failure(&[ValidationCode::NoFrontmatter])
        );
    }

    #[test]
    fn a_valid_skill_text_gives_ok() {
        let raw = "---\nname: a\ndescription: d\n---\nbody\n";
        assert_eq!(validate_text(raw, "a"), Ok(()));
    }

    #[test]
    fn invalid_yaml_is_reported_before_the_missing_fields() {
        let raw = "---\nname: [\n---\n";
        assert_eq!(
            validate_text(raw, "x"),
            failure(&[
                ValidationCode::InvalidYaml,
                ValidationCode::MissingName,
                ValidationCode::MissingDescription
            ])
        );
    }

    #[test]
    fn a_missing_name_is_reported() {
        let raw = "---\ndescription: d\n---\n";
        assert_eq!(
            validate_text(raw, "a"),
            failure(&[ValidationCode::MissingName])
        );
    }

    #[test]
    fn an_empty_name_is_missing_and_is_not_also_a_mismatch() {
        let raw = "---\nname: ''\ndescription: d\n---\n";
        assert_eq!(
            validate_text(raw, "a"),
            failure(&[ValidationCode::MissingName])
        );
    }

    #[test]
    fn a_name_that_is_not_text_is_missing() {
        let raw = "---\nname: 5\ndescription: d\n---\n";
        assert_eq!(
            validate_text(raw, "a"),
            failure(&[ValidationCode::MissingName])
        );
    }

    #[test]
    fn a_missing_description_is_reported() {
        let raw = "---\nname: a\n---\n";
        assert_eq!(
            validate_text(raw, "a"),
            failure(&[ValidationCode::MissingDescription])
        );
    }

    #[test]
    fn an_empty_description_is_missing() {
        let raw = "---\nname: a\ndescription: ''\n---\n";
        assert_eq!(
            validate_text(raw, "a"),
            failure(&[ValidationCode::MissingDescription])
        );
    }

    #[test]
    fn a_missing_name_and_description_are_reported_in_that_order() {
        let raw = "---\nother: 1\n---\n";
        assert_eq!(
            validate_text(raw, "a"),
            failure(&[
                ValidationCode::MissingName,
                ValidationCode::MissingDescription
            ])
        );
    }

    #[test]
    fn a_name_that_differs_from_the_folder_is_a_mismatch() {
        let raw = "---\nname: a\ndescription: d\n---\n";
        assert_eq!(
            validate_text(raw, "b"),
            failure(&[ValidationCode::NameMismatch])
        );
    }

    #[test]
    fn names_are_compared_after_unicode_normalisation() {
        let raw = "---\nname: \"\u{e9}\"\ndescription: d\n---\n";
        assert_eq!(validate_text(raw, "e\u{301}"), Ok(()));
    }

    fn write_skill(dir: &Path, name: &str) {
        fs::create_dir_all(dir).unwrap();
        let text = format!("---\nname: {name}\ndescription: d\n---\n");
        fs::write(dir.join("SKILL.md"), text).unwrap();
    }

    fn statuses(folder: &Path) -> Vec<(String, Status)> {
        scan("claude", folder, folder)
            .0
            .into_iter()
            .map(|c| (c.name, c.status))
            .collect()
    }

    fn make_dir_link(link: &Path, target: &Path) -> bool {
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output();
        status.is_ok_and(|o| o.status.success())
    }

    #[test]
    fn a_folder_named_skill_finder_is_the_bootstrap_whatever_it_holds() {
        let tmp = tempfile::TempDir::new().unwrap();
        let folder = tmp.path().join("skills");
        fs::create_dir_all(folder.join("skill-finder")).unwrap();
        assert_eq!(
            statuses(&folder),
            vec![("skill-finder".to_owned(), Status::Bootstrap)]
        );
    }

    #[test]
    fn a_plain_file_or_a_folder_without_skill_md_is_not_a_candidate() {
        let tmp = tempfile::TempDir::new().unwrap();
        let folder = tmp.path().join("skills");
        fs::create_dir_all(folder.join("empty")).unwrap();
        fs::write(folder.join("notes.txt"), "x").unwrap();
        assert!(statuses(&folder).is_empty());
    }

    #[test]
    fn a_skill_folder_inside_a_plugins_folder_is_a_plugin_without_a_name() {
        let tmp = tempfile::TempDir::new().unwrap();
        let folder = tmp.path().join("plugins").join("skills");
        write_skill(&folder.join("a"), "a");
        assert_eq!(
            statuses(&folder),
            vec![("a".to_owned(), Status::Plugin { owner: None })]
        );
    }

    #[test]
    fn a_skill_folder_with_a_plugin_manifest_is_a_plugin_with_its_name() {
        let tmp = tempfile::TempDir::new().unwrap();
        let folder = tmp.path().join("skills");
        let skill = folder.join("a");
        write_skill(&skill, "a");
        fs::create_dir_all(skill.join(".claude-plugin")).unwrap();
        fs::write(
            skill.join(".claude-plugin").join("plugin.json"),
            r#"{"name":"p"}"#,
        )
        .unwrap();
        assert_eq!(
            statuses(&folder),
            vec![(
                "a".to_owned(),
                Status::Plugin {
                    owner: Some("p".to_owned())
                }
            )]
        );
    }

    #[test]
    fn a_plain_skill_folder_outside_plugins_is_read_as_a_skill() {
        let tmp = tempfile::TempDir::new().unwrap();
        let folder = tmp.path().join("skills");
        write_skill(&folder.join("a"), "a");
        assert_eq!(statuses(&folder), vec![("a".to_owned(), Status::Movable)]);
    }

    #[test]
    fn a_link_to_a_skill_is_a_link_candidate_and_not_read_as_a_skill() {
        let tmp = tempfile::TempDir::new().unwrap();
        let target = tmp.path().join("target");
        write_skill(&target, "a");
        let folder = tmp.path().join("skills");
        fs::create_dir_all(&folder).unwrap();
        if !make_dir_link(&folder.join("a"), &target) {
            eprintln!("skipped: this account cannot create a link");
            return;
        }
        let found = statuses(&folder);
        assert_eq!(found.len(), 1);
        assert!(matches!(found[0].1, Status::Link { .. }), "{found:?}");
    }

    #[test]
    fn a_folder_is_a_skill_folder_only_when_it_holds_a_skill_md() {
        let tmp = tempfile::TempDir::new().unwrap();
        let with_skill = tmp.path().join("a");
        write_skill(&with_skill, "a");
        let without = tmp.path().join("b");
        fs::create_dir_all(&without).unwrap();
        let file = tmp.path().join("c.txt");
        fs::write(&file, "x").unwrap();
        assert!(is_skill_folder(&with_skill));
        assert!(!is_skill_folder(&without));
        assert!(!is_skill_folder(&file));
    }

    #[test]
    fn a_skill_folder_in_a_plugin_context_is_a_plugin_with_that_owner() {
        let tmp = tempfile::TempDir::new().unwrap();
        let skill = tmp.path().join("a");
        write_skill(&skill, "a");
        let context = Context {
            root: tmp.path().to_path_buf(),
            plugin_context: Some(Some("p".to_owned())),
        };
        let found = examine_skill("claude", "a", &skill, &context).unwrap();
        assert_eq!(
            found.status,
            Status::Plugin {
                owner: Some("p".to_owned())
            }
        );
    }
}
