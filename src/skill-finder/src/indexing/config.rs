//! The indexer's settings: where the skills are, which folders to skip, and where the index goes.
//!
//! The shared `settings` module finds the config files and decides the paths. This module takes
//! that result and adds what only the indexer needs: the discovery depth, the include and
//! exclude globs, and the checks on them. A bad value stops the command before any index is
//! built or published, so a typo cannot silently produce a wrong index.
//!
//! This module must not read skill files or touch the index. It only produces `Config`.

use crate::i18n::{msg, t};
use globset::Glob;
use serde::Deserialize;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

/// Folders no skill should be read from: archives, tool state, version control and the index
/// folder itself. They are used only when the user has set no exclusions of their own.
const DEFAULT_EXCLUDES: &[&str] = &[
    "**/.archive/**",
    "**/.system/**",
    "**/.git/**",
    "**/.obsidian/**",
    "**/.index/**",
];

/// Effective index location and discovery settings.
#[derive(Clone, Debug)]
pub struct Config {
    /// Explicit or frozen index file; absent uses the selected skills root default.
    pub output: Option<PathBuf>,
    /// Invocation-only human description for the published index.
    pub description: Option<String>,
    /// Skills repository and discovery settings.
    pub skills: SkillsConfig,
    /// Whether `skills.root` came from the documented binary-relative fallback.
    pub inferred_root: bool,
    /// Diagnostic file, if enabled.
    pub log: Option<PathBuf>,
    /// Additional roots, in source order.
    pub extra_roots: Vec<PathBuf>,
    /// Print repository timings.
    pub verbose: bool,
}

/// Settings that control skill folder discovery.
#[derive(Clone, Debug)]
pub struct SkillsConfig {
    /// Absolute path to the skills repository.
    pub root: PathBuf,
    /// Maximum discovery depth, where zero means unlimited.
    pub discovery_depth: usize,
    /// Relative path globs that are excluded from discovery.
    pub exclude_paths: Vec<String>,
    /// Relative directory globs that add skill folders to discovery.
    pub include_dirs: Vec<String>,
}

/// Explicit command-line values that supersede file and environment settings.
#[derive(Clone, Debug, Default)]
pub struct Overrides {
    /// Explicit configuration file selected for this invocation.
    pub config: Option<PathBuf>,
    /// Invocation-only index output file.
    pub output: Option<PathBuf>,
    /// Highest-priority skills root.
    pub skills_root: Option<PathBuf>,
    /// Highest-priority discovery depth.
    pub discovery_depth: Option<usize>,
    /// Additional exclusion globs.
    pub exclude_paths: Vec<String>,
    /// Invocation-only human description for the published index.
    pub description: Option<String>,
}

/// The parts of the TOML config file that the indexer reads. Other sections are ignored.
// `serde(default)` fills every missing setting with its default, so a short file is valid.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct FileConfig {
    index: FileIndex,
    skills: FileSkills,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct FileIndex {
    path: Option<PathBuf>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
struct FileSkills {
    root: String,
    discovery_depth: usize,
    exclude_paths: Vec<String>,
    include_dirs: Vec<String>,
}

// The default depth is 1: only folders directly under the root are searched. Zero means unlimited depth.
impl Default for FileSkills {
    fn default() -> Self {
        Self {
            root: String::new(),
            discovery_depth: 1,
            exclude_paths: Vec::new(),
            include_dirs: Vec::new(),
        }
    }
}

impl FileSkills {
    /// Turn the file values into the final settings once the root has been resolved.
    fn with_root(self, root: PathBuf) -> SkillsConfig {
        SkillsConfig {
            root,
            discovery_depth: self.discovery_depth,
            exclude_paths: self.exclude_paths,
            include_dirs: self.include_dirs,
        }
    }
}

impl Config {
    /// Load shared settings and apply indexer-only command overrides.
    pub fn load(
        binary: &Path,
        env_root: Option<&str>,
        overrides: &Overrides,
    ) -> Result<Self, String> {
        let resolved = crate::settings::load(
            binary,
            env_root,
            overrides.config.as_deref(),
            overrides.output.as_deref(),
        )?;
        Self::from_settings(&resolved, overrides)
    }

    /// Parse build settings from the canonical shared resolution.
    ///
    /// Every setting is validated here, so the build stops early on bad input.
    pub fn from_settings(
        resolved: &crate::settings::Resolved,
        overrides: &Overrides,
    ) -> Result<Self, String> {
        Self::parse_settings(resolved, overrides, true)
    }

    /// Select the index to re-embed without checking discovery settings or the skills root.
    ///
    /// A rebuild works from the skills already recorded in the index. It does not discover
    /// skills, so discovery settings do not apply and a missing root is not an error.
    pub fn for_rebuild(resolved: &crate::settings::Resolved, description: Option<&str>) -> Self {
        Self {
            output: Some(resolved.index_path.clone()),
            description: description.map(str::to_owned),
            skills: FileSkills::default().with_root(resolved.root.clone()),
            inferred_root: resolved.inferred_root,
            verbose: resolved.verbose,
            extra_roots: resolved.extra_roots.clone(),
            log: resolved.log.clone(),
        }
    }

    /// Resolve paths and defaults for inspection without validating unused build settings.
    ///
    /// Read-only commands such as `stats` must still work when the build settings are broken.
    pub fn for_inspection(resolved: &crate::settings::Resolved) -> Result<Self, String> {
        Self::parse_settings(resolved, &Overrides::default(), false)
    }

    /// Shared worker. `build` is true when the settings will be used to build an index.
    fn parse_settings(
        resolved: &crate::settings::Resolved,
        overrides: &Overrides,
        build: bool,
    ) -> Result<Self, String> {
        let mut file = load_file_config(resolved, build)?;
        let root = resolve_root(resolved, overrides, build)?;
        file.skills.root = root.to_string_lossy().into_owned();
        apply_depth_override(&mut file.skills, overrides);
        if build {
            validate_build_settings(&mut file, overrides)?;
        }
        if resolved
            .values
            .get("skills")
            .and_then(|v| v.get("exclude_paths"))
            .and_then(toml::Value::as_array)
            .is_some_and(Vec::is_empty)
        {
            file.skills
                .exclude_paths
                .clone_from(&overrides.exclude_paths);
        } else {
            fill_default_excludes(&mut file.skills);
        }
        let index_path = resolved.index_path.clone();
        add_generated_exclusions(&mut file.skills.exclude_paths, resolved, &root, &index_path);
        Ok(Self {
            output: writes_explicit_index(resolved, overrides, &root).then_some(index_path),
            description: overrides.description.clone(),
            verbose: resolved.verbose,
            extra_roots: resolved.extra_roots.clone(),
            log: resolved.log.clone(),
            inferred_root: is_inferred_root(resolved, overrides),
            skills: file.skills.with_root(root),
        })
    }

    /// Resolve the ordered repositories, dropping repeated physical directories.
    pub(crate) fn roots(&self) -> Vec<PathBuf> {
        let mut roots = Vec::new();
        for root in std::iter::once(&self.skills.root).chain(&self.extra_roots) {
            let root = crate::migrate::paths::canonical(root);
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
        roots
    }
    /// Return stable embedding identity fields for index compatibility checks.
    ///
    /// A vector is reusable only when the index was made by the same model and text rules.
    pub fn identity(&self) -> Value {
        crate::encoder::identity()
    }
}

/// A command-line depth wins over the file value.
fn apply_depth_override(skills: &mut FileSkills, overrides: &Overrides) {
    if let Some(depth) = overrides.discovery_depth {
        skills.discovery_depth = depth;
    }
}

/// Retain the resolved index when discovery uses an invocation-only root.
fn writes_explicit_index(
    resolved: &crate::settings::Resolved,
    overrides: &Overrides,
    root: &Path,
) -> bool {
    resolved.explicit_index || (overrides.skills_root.is_some() && root != resolved.root.as_path())
}

/// True when the skills root came from inference and no command-line root replaced it.
fn is_inferred_root(resolved: &crate::settings::Resolved, overrides: &Overrides) -> bool {
    resolved.inferred_root && overrides.skills_root.is_none()
}
/// Reads the file-level settings; inspection skips validation and starts from defaults.
fn load_file_config(
    resolved: &crate::settings::Resolved,
    build: bool,
) -> Result<FileConfig, String> {
    if !build {
        return Ok(FileConfig::default());
    }
    parse_file_config(resolved.values.clone())
}

/// Check file values before deserializing the settings used by the operation.
fn parse_file_config(values: toml::Value) -> Result<FileConfig, String> {
    validate_file_value(&values)?;
    values
        .try_into()
        .map_err(|_| t!(msg::INDEXING_CONFIG_INVALID_SETTING))
}

/// Resolves the skills root.
/// A command-line root is always checked. The configured root is checked only when building.
fn resolve_root(
    resolved: &crate::settings::Resolved,
    overrides: &Overrides,
    build: bool,
) -> Result<PathBuf, String> {
    if let Some(source_override) = &overrides.skills_root {
        let root = std::path::absolute(source_override)
            .map_err(|_| t!(msg::INDEXING_CONFIG_ROOT_UNRESOLVABLE))?;
        validate_root(&root)?;
        return Ok(root);
    }
    let root = resolved.root.clone();
    if build {
        validate_root(&root)?;
    }
    Ok(root)
}

/// Checks the settings that only a build uses, then applies the build defaults and
/// command-line exclusions.
fn validate_build_settings(file: &mut FileConfig, overrides: &Overrides) -> Result<(), String> {
    validate_patterns("skills.exclude_paths", &file.skills.exclude_paths)?;
    validate_patterns("skills.include_dirs", &file.skills.include_dirs)?;
    fill_default_excludes(&mut file.skills);
    validate_patterns("--exclude-path", &overrides.exclude_paths)?;
    file.skills
        .exclude_paths
        .extend(overrides.exclude_paths.iter().cloned());
    Ok(())
}

/// Checks each glob pattern of one setting, in order, and stops at the first unsafe one.
fn validate_patterns(setting: &str, patterns: &[String]) -> Result<(), String> {
    for pattern in patterns {
        validate_pattern(setting, pattern)?;
    }
    Ok(())
}

/// Uses the built-in exclusions when no exclusion pattern is configured.
fn fill_default_excludes(skills: &mut FileSkills) {
    if skills.exclude_paths.is_empty() {
        skills.exclude_paths = DEFAULT_EXCLUDES
            .iter()
            .map(|pattern| (*pattern).to_string())
            .collect();
    }
}

/// Adds the exclusions for the models folder, the executable folder, and the index and its
/// state folder.
fn add_generated_exclusions(
    excludes: &mut Vec<String>,
    resolved: &crate::settings::Resolved,
    root: &Path,
    index_path: &Path,
) {
    for path in [resolved.binary_dir.clone(), resolved.models_folder.clone()] {
        add_path_exclusion(excludes, root, &path, true);
    }
    exclude_index_parent(excludes, root, index_path);
    add_path_exclusion(excludes, root, index_path, false);
    add_path_exclusion(
        excludes,
        root,
        &PathBuf::from(format!("{}.state", index_path.display())),
        true,
    );
}

/// Excludes the folder that holds the index file, unless that folder is the skills root.
fn exclude_index_parent(excludes: &mut Vec<String>, root: &Path, index_path: &Path) {
    let Some(parent) = index_path.parent() else {
        return;
    };
    if resolve_existing_path(parent) != resolve_existing_path(root) {
        add_path_exclusion(excludes, root, parent, true);
    }
}

/// The root must be an absolute path to a folder that can be listed.
/// A missing and an unreadable folder give the same message, because the fix is the same.
fn validate_root(root: &Path) -> Result<(), String> {
    if !root.is_absolute() {
        return Err(t!(msg::INDEXING_CONFIG_ROOT_RELATIVE, path = root));
    }
    let missing = t!(msg::INDEXING_CONFIG_ROOT_MISSING, path = root);
    if !root.is_dir() {
        return Err(missing);
    }
    fs::read_dir(root).map_err(|_| missing)?;
    Ok(())
}

/// Rejects a glob that is absolute, climbs out of the root, or does not parse.
fn validate_pattern(setting: &str, pattern: &str) -> Result<(), String> {
    if is_unsafe_pattern(setting, pattern) {
        return Err(unsafe_pattern_error(setting, pattern));
    }
    check_glob_syntax(setting, pattern)
}

/// True when a pattern is absolute, or when it escapes the root by the rule for its setting.
fn is_unsafe_pattern(setting: &str, pattern: &str) -> bool {
    is_absolute_pattern(pattern) || escapes_root(setting, pattern)
}

/// True when a pattern starts with a slash, a backslash, or a drive letter.
fn is_absolute_pattern(pattern: &str) -> bool {
    pattern.starts_with('/')
        || pattern.starts_with('\\')
        || pattern.as_bytes().get(1) == Some(&b':')
}

/// Include patterns may not contain `..` anywhere.
/// Other patterns may not use `..` as a path component.
fn escapes_root(setting: &str, pattern: &str) -> bool {
    if setting == "skills.include_dirs" {
        return pattern.contains("..");
    }
    pattern.split(['/', '\\']).any(|part| part == "..")
}

/// The message for a pattern that is absolute or climbs out of the root.
fn unsafe_pattern_error(setting: &str, pattern: &str) -> String {
    t!(
        msg::INDEXING_CONFIG_UNSAFE_GLOB,
        setting = setting,
        pattern = format!("{pattern:?}")
    )
}

/// Checks that a glob pattern parses.
fn check_glob_syntax(setting: &str, pattern: &str) -> Result<(), String> {
    Glob::new(pattern).map_err(|_| t!(msg::INDEXING_CONFIG_INVALID_GLOB, setting = setting))?;
    Ok(())
}
/// Check the types of the file values the indexer uses. This gives a clear message that names
/// the setting. Plain deserialization would only say that something is wrong.
fn validate_file_value(value: &toml::Value) -> Result<(), String> {
    let Some(table) = value.as_table() else {
        return Err(t!(msg::INDEXING_CONFIG_ROOT_NOT_TABLE));
    };
    for (section_name, string_fields, list_fields) in [
        ("index", &["path"][..], &[][..]),
        (
            "skills",
            &["root"][..],
            &["exclude_paths", "include_dirs"][..],
        ),
    ] {
        validate_section(table, section_name, string_fields, list_fields)?;
    }
    check_discovery_depth(table)
}

/// Checks one section: it must be a table, its text settings must be strings, and its list
/// settings must be string arrays.
fn validate_section(
    table: &toml::map::Map<String, toml::Value>,
    section_name: &str,
    string_fields: &[&str],
    list_fields: &[&str],
) -> Result<(), String> {
    let Some(section) = table.get(section_name) else {
        return Ok(());
    };
    let Some(section) = section.as_table() else {
        return Err(t!(
            msg::INDEXING_CONFIG_SECTION_NOT_TABLE,
            section = section_name
        ));
    };
    for name in string_fields {
        check_string_field(section_name, section, name)?;
    }
    for name in list_fields {
        check_list_field(section_name, section, name)?;
    }
    Ok(())
}

/// Checks that a text setting, when present, is a string.
fn check_string_field(
    section_name: &str,
    section: &toml::map::Map<String, toml::Value>,
    name: &str,
) -> Result<(), String> {
    if section.get(name).is_some_and(|field| !field.is_str()) {
        return Err(t!(
            msg::INDEXING_CONFIG_FIELD_NOT_STRING,
            section = section_name,
            name = name
        ));
    }
    Ok(())
}

/// Checks that a list setting, when present, is an array of strings.
fn check_list_field(
    section_name: &str,
    section: &toml::map::Map<String, toml::Value>,
    name: &str,
) -> Result<(), String> {
    if section
        .get(name)
        .is_some_and(|field| !is_string_list(field))
    {
        return Err(t!(
            msg::INDEXING_CONFIG_FIELD_NOT_LIST,
            section = section_name,
            name = name
        ));
    }
    Ok(())
}

/// True when a value is an array whose items are all strings.
fn is_string_list(value: &toml::Value) -> bool {
    value
        .as_array()
        .is_some_and(|items| items.iter().all(toml::Value::is_str))
}

/// Checks that a present discovery depth is a nonnegative integer.
fn check_discovery_depth(table: &toml::map::Map<String, toml::Value>) -> Result<(), String> {
    let Some(skills) = table.get("skills").and_then(toml::Value::as_table) else {
        return Ok(());
    };
    if skills
        .get("discovery_depth")
        .is_some_and(|depth| !is_valid_depth(depth))
    {
        return Err(t!(msg::INDEXING_CONFIG_DEPTH_INVALID));
    }
    Ok(())
}

/// True when a value is an integer that is zero or positive.
fn is_valid_depth(value: &toml::Value) -> bool {
    value.as_integer().is_some_and(|depth| depth >= 0)
}
impl Config {
    /// Absolute target file.
    pub fn index_path(&self) -> PathBuf {
        self.output
            .clone()
            .unwrap_or_else(|| crate::settings::default_index_in(&self.skills.root))
    }
}

/// Add a glob for `path` to the exclusions, relative to the root. Nothing is added when the path
/// is outside the root, is the root itself, or is already listed.
///
/// The indexer's own files (model cache, index, logs) must never be read as skills.
fn add_path_exclusion(excludes: &mut Vec<String>, root: &Path, path: &Path, directory: bool) {
    let resolved_root = resolve_existing_path(root);
    let resolved_path = resolve_existing_path(path);
    let Ok(relative) = resolved_path.strip_prefix(&resolved_root) else {
        return;
    };
    if relative.as_os_str().is_empty() {
        return;
    }
    let mut pattern = relative.to_string_lossy().replace('\\', "/");
    if directory {
        pattern.push_str("/**");
    }
    if !excludes.contains(&pattern) {
        excludes.push(pattern);
    }
}

/// Make a path comparable with the root: follow links and `..` when the path exists.
/// When it does not exist yet (a new index file), resolve its folder and add the name.
fn resolve_existing_path(path: &Path) -> PathBuf {
    if let Ok(resolved) = path.canonicalize() {
        return resolved;
    }
    if let Some(parent) = path.parent()
        && let Ok(resolved) = parent.canonicalize()
        && let Some(name) = path.file_name()
    {
        return resolved.join(name);
    }
    path.to_path_buf()
}

#[cfg(test)]
mod refactor_tests {
    use super::*;

    const SETTING_HINT: &str =
        "Correct that setting in skill-finder.toml or skill-finder.local.toml.";
    const SECTION_HINT: &str =
        "Correct that section in skill-finder.toml or skill-finder.local.toml.";

    fn file_value(text: &str) -> toml::Value {
        toml::from_str(text).expect("test TOML parses")
    }

    fn file_error(text: &str) -> String {
        validate_file_value(&file_value(text)).unwrap_err()
    }

    fn string_error(name: &str) -> String {
        format!("{name} must be a string. {SETTING_HINT}")
    }

    fn list_error(name: &str) -> String {
        format!("{name} must be an array of strings. {SETTING_HINT}")
    }

    fn depth_error() -> String {
        "skills.discovery_depth must be a nonnegative integer. Set it to 0 for unlimited depth or a positive level.".to_string()
    }

    #[test]
    fn a_file_value_that_is_not_a_table_names_the_root() {
        let err = validate_file_value(&toml::Value::Integer(1)).unwrap_err();
        assert_eq!(
            err,
            "The configuration root must be a TOML table. Correct skill-finder.toml or skill-finder.local.toml."
        );
    }

    #[test]
    fn an_empty_file_value_is_accepted() {
        assert!(validate_file_value(&file_value("")).is_ok());
    }

    #[test]
    fn unused_encoder_settings_are_ignored() {
        // Only settings consumed by the indexer are validated.
        let values = file_value("[embedding]\nprovider = []\ndimensions = false");
        assert!(parse_file_config(values).is_ok());
    }

    #[test]
    fn an_unknown_section_is_ignored() {
        assert!(validate_file_value(&file_value("[other]\nx = 1\n")).is_ok());
    }

    #[test]
    fn an_index_section_that_is_not_a_table_is_rejected() {
        let err = file_error("index = 1\n");
        assert_eq!(err, format!("index must be a table. {SECTION_HINT}"));
    }

    #[test]
    fn a_skills_section_that_is_not_a_table_is_rejected() {
        let err = file_error("skills = 'x'\n");
        assert_eq!(err, format!("skills must be a table. {SECTION_HINT}"));
    }

    #[test]
    fn the_index_section_is_checked_before_the_skills_section() {
        let err = file_error("index = 1\nskills = 'x'\n");
        assert_eq!(err, format!("index must be a table. {SECTION_HINT}"));
    }

    #[test]
    fn a_non_string_index_path_is_rejected() {
        let err = file_error("[index]\npath = 3\n");
        assert_eq!(err, string_error("index.path"));
    }

    #[test]
    fn a_non_string_skills_root_is_rejected() {
        let err = file_error("[skills]\nroot = 3\n");
        assert_eq!(err, string_error("skills.root"));
    }

    #[test]
    fn a_string_field_error_wins_over_a_list_field_error_in_the_same_section() {
        let err = file_error("[skills]\nroot = 3\nexclude_paths = 'x'\n");
        assert_eq!(err, string_error("skills.root"));
    }

    #[test]
    fn a_non_array_exclude_paths_is_rejected() {
        let err = file_error("[skills]\nexclude_paths = 'x'\n");
        assert_eq!(err, list_error("skills.exclude_paths"));
    }

    #[test]
    fn a_non_array_include_dirs_is_rejected() {
        let err = file_error("[skills]\ninclude_dirs = 'x'\n");
        assert_eq!(err, list_error("skills.include_dirs"));
    }

    #[test]
    fn an_exclude_paths_array_with_a_number_is_rejected() {
        let err = file_error("[skills]\nexclude_paths = ['a', 1]\n");
        assert_eq!(err, list_error("skills.exclude_paths"));
    }

    #[test]
    fn an_include_dirs_array_with_a_number_is_rejected() {
        let err = file_error("[skills]\ninclude_dirs = ['a', 1]\n");
        assert_eq!(err, list_error("skills.include_dirs"));
    }

    #[test]
    fn empty_list_settings_are_accepted() {
        assert!(
            validate_file_value(&file_value(
                "[skills]\nexclude_paths = []\ninclude_dirs = []\n"
            ))
            .is_ok()
        );
    }

    #[test]
    fn the_exclude_paths_error_wins_over_the_include_dirs_error() {
        let err = file_error("[skills]\nexclude_paths = 'x'\ninclude_dirs = 'y'\n");
        assert_eq!(err, list_error("skills.exclude_paths"));
    }

    #[test]
    fn a_negative_discovery_depth_is_rejected() {
        let err = file_error("[skills]\ndiscovery_depth = -1\n");
        assert_eq!(err, depth_error());
    }

    #[test]
    fn a_text_discovery_depth_is_rejected() {
        let err = file_error("[skills]\ndiscovery_depth = 'x'\n");
        assert_eq!(err, depth_error());
    }

    #[test]
    fn a_fractional_discovery_depth_is_rejected() {
        let err = file_error("[skills]\ndiscovery_depth = 1.5\n");
        assert_eq!(err, depth_error());
    }

    #[test]
    fn zero_and_positive_discovery_depths_are_accepted() {
        assert!(validate_file_value(&file_value("[skills]\ndiscovery_depth = 0\n")).is_ok());
        assert!(validate_file_value(&file_value("[skills]\ndiscovery_depth = 4\n")).is_ok());
    }

    #[test]
    fn a_skills_root_error_wins_over_a_discovery_depth_error() {
        let err = file_error("[skills]\nroot = 3\ndiscovery_depth = -1\n");
        assert_eq!(err, string_error("skills.root"));
    }

    fn unsafe_error(setting: &str, pattern: &str) -> String {
        format!(
            "{setting} contains an unsafe path glob {pattern:?}. Remove absolute paths and parent-directory components."
        )
    }

    const GLOB_ERROR: &str = "skills.exclude_paths contains an invalid glob pattern. Correct the pattern syntax in the configuration.";

    #[test]
    fn an_absolute_slash_exclude_pattern_is_unsafe() {
        let err = validate_pattern("skills.exclude_paths", "/abs/**").unwrap_err();
        assert_eq!(err, unsafe_error("skills.exclude_paths", "/abs/**"));
    }

    #[test]
    fn a_backslash_leading_exclude_pattern_is_unsafe() {
        let err = validate_pattern("skills.exclude_paths", "\\abs").unwrap_err();
        assert_eq!(err, unsafe_error("skills.exclude_paths", "\\abs"));
    }

    #[test]
    fn a_drive_letter_pattern_is_unsafe() {
        let err = validate_pattern("skills.exclude_paths", "C:foo").unwrap_err();
        assert_eq!(err, unsafe_error("skills.exclude_paths", "C:foo"));
    }

    #[test]
    fn a_single_character_pattern_is_not_taken_for_a_drive() {
        assert!(validate_pattern("skills.exclude_paths", "C").is_ok());
    }

    #[test]
    fn an_absolute_slash_include_pattern_is_unsafe() {
        let err = validate_pattern("skills.include_dirs", "/abs").unwrap_err();
        assert_eq!(err, unsafe_error("skills.include_dirs", "/abs"));
    }

    #[test]
    fn an_exclude_pattern_with_a_parent_component_is_unsafe() {
        let err = validate_pattern("skills.exclude_paths", "a/../b").unwrap_err();
        assert_eq!(err, unsafe_error("skills.exclude_paths", "a/../b"));
    }

    #[test]
    fn an_exclude_pattern_with_a_backslash_parent_component_is_unsafe() {
        let err = validate_pattern("skills.exclude_paths", "a\\..\\b").unwrap_err();
        assert_eq!(err, unsafe_error("skills.exclude_paths", "a\\..\\b"));
    }

    #[test]
    fn an_exclude_pattern_with_dots_inside_a_name_is_accepted() {
        assert!(validate_pattern("skills.exclude_paths", "..b").is_ok());
        assert!(validate_pattern("skills.exclude_paths", "a..b").is_ok());
    }

    #[test]
    fn an_include_pattern_with_dots_inside_a_name_is_unsafe() {
        let err = validate_pattern("skills.include_dirs", "a..b").unwrap_err();
        assert_eq!(err, unsafe_error("skills.include_dirs", "a..b"));
    }

    #[test]
    fn an_include_pattern_with_a_parent_component_is_unsafe() {
        let err = validate_pattern("skills.include_dirs", "a/../b").unwrap_err();
        assert_eq!(err, unsafe_error("skills.include_dirs", "a/../b"));
    }

    #[test]
    fn a_plain_include_pattern_is_accepted() {
        assert!(validate_pattern("skills.include_dirs", "a/b").is_ok());
    }

    #[test]
    fn the_unsafe_message_names_the_command_line_option() {
        let err = validate_pattern("--exclude-path", "../x").unwrap_err();
        assert_eq!(err, unsafe_error("--exclude-path", "../x"));
    }

    #[test]
    fn an_invalid_glob_syntax_is_reported_as_an_invalid_glob() {
        let err = validate_pattern("skills.exclude_paths", "a[").unwrap_err();
        assert_eq!(err, GLOB_ERROR);
    }

    #[test]
    fn an_unsafe_pattern_wins_over_an_invalid_glob_syntax() {
        let err = validate_pattern("skills.exclude_paths", "/a[").unwrap_err();
        assert_eq!(err, unsafe_error("skills.exclude_paths", "/a["));
    }

    #[test]
    fn a_valid_relative_exclude_pattern_is_accepted() {
        assert!(validate_pattern("skills.exclude_paths", "a/b/**").is_ok());
    }
    fn table_of(text: &str) -> toml::map::Map<String, toml::Value> {
        toml::from_str(text).expect("test TOML parses")
    }

    fn resolved_with(explicit: bool, root: &str, inferred: bool) -> crate::settings::Resolved {
        crate::settings::Resolved {
            values: toml::Value::Table(Default::default()),
            root: PathBuf::from(root),
            index_path: PathBuf::from("/index/skill-finder.index.sqlite"),
            explicit_index: explicit,
            log: None,
            verbose: false,
            ignored: 0,
            extra_roots: vec![],
            installation_root: PathBuf::from("/install"),
            inferred_root: inferred,
            binary_dir: PathBuf::from("/install/bin"),
            models_folder: PathBuf::from("/install/bin/models"),
        }
    }

    #[test]
    fn a_string_list_is_an_array_of_only_strings() {
        assert!(is_string_list(&toml::Value::Array(vec![])));
        assert!(is_string_list(&toml::Value::Array(vec![
            toml::Value::String("a".into())
        ])));
        assert!(!is_string_list(&toml::Value::Array(vec![
            toml::Value::Integer(1)
        ])));
        assert!(!is_string_list(&toml::Value::String("a".into())));
    }

    #[test]
    fn a_depth_is_valid_only_as_a_nonnegative_integer() {
        assert!(is_valid_depth(&toml::Value::Integer(0)));
        assert!(!is_valid_depth(&toml::Value::Integer(-1)));
        assert!(!is_valid_depth(&toml::Value::Float(1.0)));
    }

    #[test]
    fn a_string_field_check_names_the_section_and_setting() {
        let section = table_of("root = 3");
        let err = check_string_field("skills", &section, "root").unwrap_err();
        assert_eq!(err, string_error("skills.root"));
        assert!(check_string_field("skills", &table_of("root = 'x'"), "root").is_ok());
        assert!(check_string_field("skills", &table_of(""), "root").is_ok());
    }

    #[test]
    fn a_list_field_check_names_the_section_and_setting() {
        let section = table_of("exclude_paths = 'x'");
        let err = check_list_field("skills", &section, "exclude_paths").unwrap_err();
        assert_eq!(err, list_error("skills.exclude_paths"));
        assert!(check_list_field("skills", &table_of(""), "exclude_paths").is_ok());
    }

    #[test]
    fn a_section_check_accepts_a_missing_section() {
        assert!(validate_section(&table_of("x = 1"), "index", &["path"], &[]).is_ok());
    }

    #[test]
    fn a_section_check_reports_a_section_that_is_not_a_table() {
        let err = validate_section(&table_of("index = 1"), "index", &["path"], &[]).unwrap_err();
        assert_eq!(err, format!("index must be a table. {SECTION_HINT}"));
    }

    #[test]
    fn the_depth_check_rejects_a_negative_depth_in_the_skills_section() {
        let err = check_discovery_depth(&table_of("[skills]\ndiscovery_depth = -1\n")).unwrap_err();
        assert_eq!(err, depth_error());
        assert!(check_discovery_depth(&table_of("[other]\nx = 1\n")).is_ok());
    }

    #[test]
    fn an_absolute_pattern_starts_with_a_slash_a_backslash_or_a_drive() {
        assert!(is_absolute_pattern("/a"));
        assert!(is_absolute_pattern("\\a"));
        assert!(is_absolute_pattern("C:x"));
        assert!(!is_absolute_pattern("a"));
        assert!(!is_absolute_pattern("C"));
    }

    #[test]
    fn a_pattern_escapes_the_root_by_its_setting_rule() {
        assert!(escapes_root("skills.include_dirs", "a..b"));
        assert!(!escapes_root("skills.exclude_paths", "a..b"));
        assert!(escapes_root("skills.exclude_paths", "a/../b"));
    }

    #[test]
    fn an_unsafe_pattern_is_absolute_or_escapes_the_root() {
        assert!(is_unsafe_pattern("skills.exclude_paths", "/a"));
        assert!(is_unsafe_pattern("skills.exclude_paths", "a/../b"));
        assert!(!is_unsafe_pattern("skills.exclude_paths", "a/b"));
    }

    #[test]
    fn the_unsafe_pattern_error_text_quotes_the_pattern() {
        assert_eq!(
            unsafe_pattern_error("skills.exclude_paths", "/a"),
            unsafe_error("skills.exclude_paths", "/a")
        );
    }

    #[test]
    fn the_glob_syntax_check_rejects_an_unclosed_bracket() {
        assert_eq!(
            check_glob_syntax("skills.exclude_paths", "a[").unwrap_err(),
            GLOB_ERROR
        );
        assert!(check_glob_syntax("skills.exclude_paths", "a/b").is_ok());
    }

    #[test]
    fn an_explicit_index_or_a_changed_root_with_a_skills_root_writes_the_index() {
        let explicit = resolved_with(true, "/r", false);
        let default = resolved_with(false, "/r", false);
        let none = Overrides::default();
        let same = Overrides {
            skills_root: Some(PathBuf::from("/r")),
            ..Default::default()
        };
        let other = Overrides {
            skills_root: Some(PathBuf::from("/other")),
            ..Default::default()
        };
        assert!(writes_explicit_index(&explicit, &none, Path::new("/r")));
        assert!(!writes_explicit_index(&default, &none, Path::new("/r")));
        assert!(!writes_explicit_index(&default, &same, Path::new("/r")));
        assert!(writes_explicit_index(&default, &other, Path::new("/other")));
    }

    #[test]
    fn the_root_is_inferred_only_without_a_skills_root_override() {
        let inferred = resolved_with(false, "/r", true);
        let none = Overrides::default();
        let some = Overrides {
            skills_root: Some(PathBuf::from("/r")),
            ..Default::default()
        };
        assert!(is_inferred_root(&inferred, &none));
        assert!(!is_inferred_root(&inferred, &some));
        assert!(!is_inferred_root(&resolved_with(false, "/r", false), &none));
    }

    #[test]
    fn a_depth_override_replaces_the_skills_depth_only_when_present() {
        let mut skills = FileSkills::default();
        apply_depth_override(&mut skills, &Overrides::default());
        assert_eq!(skills.discovery_depth, 1);
        let overrides = Overrides {
            discovery_depth: Some(4),
            ..Default::default()
        };
        apply_depth_override(&mut skills, &overrides);
        assert_eq!(skills.discovery_depth, 4);
    }
}
