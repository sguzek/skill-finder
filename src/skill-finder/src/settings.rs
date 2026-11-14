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
    let binary_dir = binary.parent().ok_or_else(|| {
        "Cannot determine the configuration folder from the binary path. Check the executable path and run the utility again.".to_string()
    })?.to_path_buf();
    let installation_root = binary_dir.clone();
    if env_root == Some("") {
        return Err(
            "SKILL_ROOT is empty. Set it to an accessible skills folder or unset the variable."
                .into(),
        );
    }

    let adjacent = read_adjacent(&binary_dir)?;
    let explicit = config_path
        .map(resolve_cli_path)
        .transpose()?
        .map(|path| read_config(&path, true).map(|values| (path, values)))
        .transpose()?;
    let mut values = adjacent.values.clone();
    if let Some((_, selected)) = &explicit {
        merge(&mut values, selected.clone());
    }

    let cli_index = index_override.map(resolve_cli_path).transpose()?;
    let config_location = explicit
        .as_ref()
        .map(|(_, values)| {
            let root = location_root(values)?;
            let index = if cli_index.is_none() {
                location_index(values)?
            } else {
                None
            };
            Ok::<Location, String>(Location { root, index })
        })
        .transpose()?;
    let explicit_has_root = config_location
        .as_ref()
        .and_then(|value| value.root.as_deref())
        .is_some_and(|root| !root.is_empty());
    let explicit_has_index = config_location
        .as_ref()
        .and_then(|value| value.index.as_ref())
        .is_some();
    let need_adjacent_root = !explicit_has_root && env_root.is_none_or(str::is_empty);
    let need_adjacent_index = cli_index.is_none()
        && !explicit_has_root
        && !explicit_has_index
        && env_root.is_none_or(str::is_empty);
    let adjacent_location = Location {
        root: if need_adjacent_root {
            location_root(&adjacent.values)?
        } else {
            None
        },
        index: if need_adjacent_index {
            location_index(&adjacent.values)?
        } else {
            None
        },
    };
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

struct Adjacent {
    values: toml::Value,
    index_origin: Option<PathBuf>,
}

#[derive(Default)]
struct Location {
    root: Option<String>,
    index: Option<String>,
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

fn select_index(selection: IndexSelection<'_>) -> Result<(PathBuf, bool), String> {
    let IndexSelection {
        cli_index,
        config,
        config_path,
        env_root,
        adjacent,
        adjacent_origin,
        root,
        binary_dir,
    } = selection;
    if let Some(path) = cli_index {
        return Ok((path.to_path_buf(), true));
    }
    if let Some(config) = config {
        if let Some(path) = config.index.as_deref() {
            let origin = config_path.and_then(Path::parent).unwrap_or(binary_dir);
            return Ok((resolve_from(path, origin), true));
        }
        if config.root.as_deref().is_some_and(|path| !path.is_empty()) {
            return Ok((root.join("skill-finder.index.sqlite"), false));
        }
    }
    if env_root.is_some_and(|value| !value.is_empty()) {
        return Ok((root.join("skill-finder.index.sqlite"), false));
    }
    if let Some(path) = adjacent.index.as_deref() {
        let origin = adjacent_origin.and_then(Path::parent).unwrap_or(binary_dir);
        return Ok((resolve_from(path, origin), true));
    }
    Ok((root.join("skill-finder.index.sqlite"), false))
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
    let Some(root) = values.as_table() else {
        return Err(
            "The configuration root must be a TOML table. Correct the selected configuration file."
                .into(),
        );
    };
    let Some(section) = root.get(section) else {
        return Ok(None);
    };
    let table = section.as_table().ok_or_else(|| {
        format!(
            "{setting} must be in a table. Correct that section in the selected configuration file."
        )
    })?;
    let Some(value) = table.get(key) else {
        return Ok(None);
    };
    let text = value.as_str().ok_or_else(|| {
        format!(
            "{setting} must be a string. Correct that setting in the selected configuration file."
        )
    })?;
    if nonempty && text.trim().is_empty() {
        return Err("index.path is empty. Set it to an index file path in the selected configuration file, or remove the setting to use the default.".into());
    }
    Ok(Some(text.to_owned()))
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
