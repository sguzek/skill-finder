//! Shared configuration source and application location resolution.

use std::fs;
use std::path::{Path, PathBuf};

/// Configuration values and canonical locations selected for one invocation.
#[derive(Clone, Debug)]
pub struct Resolved {
    /// Deep-merged settings, with explicit configuration values over adjacent values.
    pub values: toml::Value,
    /// Configured or inferred source-library root; build validates directory access.
    pub root: PathBuf,
    /// Selected index file, including the root-derived default.
    pub index_path: PathBuf,
    /// Whether the index file was selected explicitly by CLI or configuration.
    pub explicit_index: bool,
    /// Directory containing the executable, used for application-owned storage.
    pub installation_root: PathBuf,
    /// Whether the skills root came from binary-directory inference.
    pub inferred_root: bool,
    /// Directory containing the running executable.
    pub binary_dir: PathBuf,
}

/// Load configuration once and resolve its effective root, index, and installation paths.
pub fn load(
    binary: &Path,
    env_root: Option<&str>,
    config_path: Option<&Path>,
    index_override: Option<&Path>,
) -> Result<Resolved, String> {
    let binary_dir = configuration_folder(binary)?;
    let installation_root = binary_dir.clone();
    check_env_root(env_root)?;

    let adjacent = read_adjacent(&binary_dir)?;
    let explicit = read_explicit(config_path)?;
    let mut values = adjacent.values.clone();
    if let Some((_, selected)) = &explicit {
        merge(&mut values, selected.clone());
    }

    let cli_index = index_override.map(resolve_cli_path).transpose()?;
    let config_location = explicit_location(explicit.as_ref(), cli_index.is_none())?;
    let needs = AdjacentNeeds::for_sources(config_location.as_ref(), cli_index.is_some(), env_root);
    let adjacent_location = read_adjacent_location(&adjacent, needs)?;
    let (root, inferred_root) = select_root(
        config_location.as_ref(),
        env_root,
        &adjacent_location,
        &binary_dir,
    );
    validate_root_path(&root)?;
    let (index_path, explicit_index) = select_index(IndexSelection {
        cli_index: cli_index.as_deref(),
        config: config_location.as_ref(),
        config_path: explicit.as_ref().map(|(path, _)| path.as_path()),
        env_root,
        adjacent: &adjacent_location,
        adjacent_origin: adjacent.index_origin.as_deref(),
        root: &root,
        binary_dir: &binary_dir,
    })?;

    strip_locations(&mut values);
    Ok(Resolved {
        values,
        root,
        index_path,
        explicit_index,
        installation_root,
        inferred_root,
        binary_dir,
    })
}

/// Return the folder containing the executable, or fail when the path has no parent.
fn configuration_folder(binary: &Path) -> Result<PathBuf, String> {
    binary.parent().map(Path::to_path_buf).ok_or_else(|| {
        "Cannot determine the configuration folder from the binary path. Check the executable path and run the utility again.".to_string()
    })
}

/// Reject SKILL_ROOT when it is set but empty.
fn check_env_root(env_root: Option<&str>) -> Result<(), String> {
    if env_root == Some("") {
        return Err(
            "SKILL_ROOT is empty. Set it to an accessible skills folder or unset the variable."
                .into(),
        );
    }
    Ok(())
}

/// Read the selected configuration file, when one was given, with its resolved path.
fn read_explicit(config_path: Option<&Path>) -> Result<Option<(PathBuf, toml::Value)>, String> {
    config_path
        .map(resolve_cli_path)
        .transpose()?
        .map(|path| read_config(&path, true).map(|values| (path, values)))
        .transpose()
}

/// Read the root, and the index only without a command-line index, from the selected file.
fn explicit_location(
    explicit: Option<&(PathBuf, toml::Value)>,
    read_index: bool,
) -> Result<Option<Location>, String> {
    let Some((_, values)) = explicit else {
        return Ok(None);
    };
    let root = location_root(values)?;
    let index = if read_index {
        location_index(values)?
    } else {
        None
    };
    Ok(Some(Location { root, index }))
}

struct Adjacent {
    values: toml::Value,
    index_origin: Option<PathBuf>,
}

#[derive(Default)]
struct Location {
    root: Option<String>,
    index: Option<String>,
}

/// Which adjacent location keys can still change the result after the higher sources.
struct AdjacentNeeds {
    root: bool,
    index: bool,
}

impl AdjacentNeeds {
    /// Decide from the higher sources whether the adjacent root and index are consulted.
    fn for_sources(config: Option<&Location>, cli_given: bool, env_root: Option<&str>) -> Self {
        let env_absent = env_root.is_none_or(str::is_empty);
        let explicit_root = has_nonempty_root(config);
        Self {
            root: !explicit_root && env_absent,
            index: !cli_given && !explicit_root && !has_index(config) && env_absent,
        }
    }
}

/// Read the adjacent root and index only where the higher sources leave them open.
fn read_adjacent_location(adjacent: &Adjacent, needs: AdjacentNeeds) -> Result<Location, String> {
    let root = if needs.root {
        location_root(&adjacent.values)?
    } else {
        None
    };
    let index = if needs.index {
        location_index(&adjacent.values)?
    } else {
        None
    };
    Ok(Location { root, index })
}

fn read_adjacent(binary_dir: &Path) -> Result<Adjacent, String> {
    let mut values = empty_table();
    let mut index_origin = None;
    for name in ["skill-finder.toml", "skill-finder.local.toml"] {
        let path = binary_dir.join(name);
        if path.exists() {
            let parsed = read_config(&path, false)?;
            if parsed
                .get("index")
                .and_then(|value| value.get("path"))
                .is_some()
            {
                index_origin = Some(path);
            }
            merge(&mut values, parsed);
        }
    }
    Ok(Adjacent {
        values,
        index_origin,
    })
}

/// Return true when the selected configuration sets a non-empty root.
fn has_nonempty_root(config: Option<&Location>) -> bool {
    config
        .and_then(|value| value.root.as_deref())
        .is_some_and(|root| !root.is_empty())
}

/// Return true when the selected configuration sets an index path.
fn has_index(config: Option<&Location>) -> bool {
    config.and_then(|value| value.index.as_ref()).is_some()
}

fn select_root(
    config: Option<&Location>,
    env_root: Option<&str>,
    adjacent: &Location,
    binary_dir: &Path,
) -> (PathBuf, bool) {
    let configured = config
        .and_then(|value| value.root.as_deref())
        .filter(|root| !root.is_empty());
    if let Some(root) = configured.or(env_root.filter(|root| !root.is_empty())) {
        return (PathBuf::from(root), false);
    }
    if let Some(root) = adjacent.root.as_deref().filter(|root| !root.is_empty()) {
        return (PathBuf::from(root), false);
    }
    (binary_dir.to_path_buf(), true)
}

struct IndexSelection<'a> {
    cli_index: Option<&'a Path>,
    config: Option<&'a Location>,
    config_path: Option<&'a Path>,
    env_root: Option<&'a str>,
    adjacent: &'a Location,
    adjacent_origin: Option<&'a Path>,
    root: &'a Path,
    binary_dir: &'a Path,
}

/// Choose the index file by the fixed order: command line, selected file, root, adjacent files.
fn select_index(selection: IndexSelection<'_>) -> Result<(PathBuf, bool), String> {
    if let Some(path) = selection.cli_index {
        return Ok((path.to_path_buf(), true));
    }
    if let Some(path) = selected_config_index(&selection) {
        return Ok((path, true));
    }
    if keeps_default_index(&selection) {
        return Ok((default_index_in(selection.root), false));
    }
    match adjacent_index(&selection) {
        Some(path) => Ok((path, true)),
        None => Ok((default_index_in(selection.root), false)),
    }
}

/// Return the index path set by the selected file, resolved from that file's folder.
fn selected_config_index(selection: &IndexSelection<'_>) -> Option<PathBuf> {
    let path = selection.config?.index.as_deref()?;
    let origin = selection
        .config_path
        .and_then(Path::parent)
        .unwrap_or(selection.binary_dir);
    Some(resolve_from(path, origin))
}

/// Return true when a root from the selected file or SKILL_ROOT makes the default index apply.
fn keeps_default_index(selection: &IndexSelection<'_>) -> bool {
    has_nonempty_root(selection.config) || selection.env_root.is_some_and(|value| !value.is_empty())
}

/// Return the index path set by an adjacent file, resolved from the file that set it.
fn adjacent_index(selection: &IndexSelection<'_>) -> Option<PathBuf> {
    let path = selection.adjacent.index.as_deref()?;
    let origin = selection
        .adjacent_origin
        .and_then(Path::parent)
        .unwrap_or(selection.binary_dir);
    Some(resolve_from(path, origin))
}

/// Return the default index file directly inside a skills root.
fn default_index_in(root: &Path) -> PathBuf {
    root.join("skill-finder.index.sqlite")
}

fn location_root(values: &toml::Value) -> Result<Option<String>, String> {
    location_value(values, "skills", "root", "skills.root", false)
}

fn location_index(values: &toml::Value) -> Result<Option<String>, String> {
    location_value(values, "index", "path", "index.path", true)
}

fn location_value(
    values: &toml::Value,
    section: &str,
    key: &str,
    setting: &str,
    nonempty: bool,
) -> Result<Option<String>, String> {
    let Some(table) = section_table(values, section, setting)? else {
        return Ok(None);
    };
    let Some(value) = table.get(key) else {
        return Ok(None);
    };
    let text = string_setting(value, setting)?;
    check_nonempty(text, nonempty)?;
    Ok(Some(text.to_owned()))
}

/// Return the named section as a table, or None when the section is absent.
fn section_table<'a>(
    values: &'a toml::Value,
    section: &str,
    setting: &str,
) -> Result<Option<&'a toml::map::Map<String, toml::Value>>, String> {
    let Some(root) = values.as_table() else {
        return Err(
            "The configuration root must be a TOML table. Correct the selected configuration file."
                .into(),
        );
    };
    let Some(section) = root.get(section) else {
        return Ok(None);
    };
    section.as_table().map(Some).ok_or_else(|| {
        format!(
            "{setting} must be in a table. Correct that section in the selected configuration file."
        )
    })
}

/// Return a setting value as text, or fail with the setting name.
fn string_setting<'a>(value: &'a toml::Value, setting: &str) -> Result<&'a str, String> {
    value.as_str().ok_or_else(|| {
        format!(
            "{setting} must be a string. Correct that setting in the selected configuration file."
        )
    })
}

/// Reject a blank index path when the setting must name a file.
fn check_nonempty(text: &str, nonempty: bool) -> Result<(), String> {
    if nonempty && text.trim().is_empty() {
        return Err("index.path is empty. Set it to an index file path in the selected configuration file, or remove the setting to use the default.".into());
    }
    Ok(())
}

fn resolve_cli_path(path: &Path) -> Result<PathBuf, String> {
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    std::env::current_dir().map(|cwd| cwd.join(path)).map_err(|_| "Cannot resolve a command-line path from the invocation directory. Check the current folder and run the utility again.".into())
}

fn resolve_from(path: &str, origin: &Path) -> PathBuf {
    let path = PathBuf::from(path);
    if path.is_absolute() {
        path
    } else {
        origin.join(path)
    }
}

fn validate_root_path(root: &Path) -> Result<(), String> {
    if root.is_absolute() {
        Ok(())
    } else {
        Err(format!(
            "skills.root must be an absolute path, but {} is relative. Set skills.root or SKILL_ROOT to an absolute folder path.",
            root.display()
        ))
    }
}

fn empty_table() -> toml::Value {
    toml::Value::Table(toml::map::Map::new())
}

fn strip_locations(values: &mut toml::Value) {
    let Some(table) = values.as_table_mut() else {
        return;
    };
    table.remove("index");
    if let Some(skills) = table.get_mut("skills").and_then(toml::Value::as_table_mut) {
        skills.remove("root");
    }
}

fn read_config(path: &Path, selected: bool) -> Result<toml::Value, String> {
    let contents = fs::read_to_string(path).map_err(|_| {
        if selected {
            format!("The explicitly selected configuration file {} cannot be read. Check file permissions and encoding, or select another file with --config PATH.", path.display())
        } else {
            format!("The configuration file {} cannot be read. Check file permissions and encoding, or rename the file to start with defaults.", path.display())
        }
    })?;
    toml::from_str(&contents).map_err(|error: toml::de::Error| {
        let (line, column) = error.span().map_or((1, 1), |span| {
            let before = &contents[..span.start.min(contents.len())];
            (before.bytes().filter(|byte| *byte == b'\n').count() + 1, before.rsplit('\n').next().unwrap_or("").chars().count() + 1)
        });
        format!("The configuration file {} cannot be read: {} at line {}, column {}. Fix that line, or rename the file to start with defaults.", path.display(), error.message(), line, column)
    })
}

fn merge(base: &mut toml::Value, overlay: toml::Value) {
    match (base, overlay) {
        (toml::Value::Table(base), toml::Value::Table(overlay)) => {
            for (key, value) in overlay {
                match base.get_mut(&key) {
                    Some(existing) => merge(existing, value),
                    None => {
                        base.insert(key, value);
                    }
                }
            }
        }
        (base, overlay) => *base = overlay,
    }
}
