//! Shared configuration source and application location resolution.

use crate::i18n::{msg, t};
use std::fs;
use std::path::{Path, PathBuf};

/// Configuration values and canonical locations selected for one invocation.
#[derive(Clone, Debug)]
pub struct Resolved {
    /// Deep-merged settings, with explicit configuration values over adjacent values.
    pub values: toml::Value,
    /// Configured or inferred source-library root; build validates directory access.
    pub root: PathBuf,
    /// Diagnostic file. None disables logging.
    pub log: Option<PathBuf>,
    /// Per-skill progress requested.
    pub verbose: bool,
    /// Number of extra migration destinations.
    pub ignored: usize,
    /// Additional repositories in source order.
    pub extra_roots: Vec<PathBuf>,
    /// Selected index file, including the root-derived default.
    pub index_path: PathBuf,
    /// Whether the index file was selected explicitly by CLI or configuration.
    pub explicit_index: bool,
    /// Package root or standalone executable directory.
    pub installation_root: PathBuf,
    /// Whether the skills root came from binary-directory inference.
    pub inferred_root: bool,
    /// Directory containing the running executable.
    pub binary_dir: PathBuf,
    /// Folder that holds the model folders and the model lock. It does not depend on the index,
    /// `SKILL_ROOT` or `skills.root`.
    pub models_folder: PathBuf,
}

/// Whether loading the settings may print warnings on standard error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warnings {
    /// Print each warning once on standard error.
    Print,
    /// Print nothing. The `search` command uses this, because it never writes to standard error.
    Silent,
}

/// Load configuration once and resolve its effective root, index, and installation paths.
/// Warnings are printed on standard error.
pub fn load(
    binary: &Path,
    env_root: Option<&str>,
    config_path: Option<&Path>,
    index_override: Option<&Path>,
) -> Result<Resolved, String> {
    load_with(
        binary,
        env_root,
        config_path,
        index_override,
        Warnings::Print,
    )
}

/// Like [`load`], with the choice of whether warnings are printed.
pub fn load_with(
    binary: &Path,
    env_root: Option<&str>,
    config_path: Option<&Path>,
    index_override: Option<&Path>,
    warnings: Warnings,
) -> Result<Resolved, String> {
    Ok(
        load_all(binary, env_root, config_path, index_override, warnings)?
            .remove(0)
            .resolved,
    )
}
mod catalog;
pub use catalog::Target;
/// Load all effective definitions once, retaining configuration order.
pub fn load_all(
    binary: &Path,
    env_root: Option<&str>,
    config_path: Option<&Path>,
    index_override: Option<&Path>,
    warnings: Warnings,
) -> Result<Vec<Target>, String> {
    let binary_dir = configuration_folder(binary)?;
    let installation_root = package_root(&binary_dir).to_owned();
    let selected_dir = config_dir(&installation_root, &binary_dir);
    check_env_root(env_root)?;
    let mut explicit = read_explicit(config_path)?;
    let mut named = Vec::new();
    if let Some((file, values)) = &mut explicit {
        catalog::extract(file, values, &mut named)?;
    }
    let mut adjacent = read_adjacent(selected_dir)?;
    if let Some((_, selected)) = &explicit {
        mask_defaults(&mut adjacent.values, selected);
    }
    let mut values = adjacent.values.clone();
    if let Some((_, selected)) = &explicit {
        merge(&mut values, selected.clone());
    }
    restore_agents(&mut values)?;
    remove_defaults(&mut values);
    let cli_index = index_override.map(resolve_cli_path).transpose()?;
    let config_location = explicit_location(explicit.as_ref(), cli_index.is_none())?;
    let needs = AdjacentNeeds::for_sources(config_location.as_ref(), cli_index.is_some(), env_root);
    let adjacent_location = read_adjacent_location(&adjacent, needs)?;
    let mut roots = choose_roots(config_location.as_ref(), env_root, &adjacent_location)?;
    let inferred_root = roots.is_empty();
    let root = if inferred_root {
        installation_root.clone()
    } else {
        roots.remove(0)
    };
    let (index_path, explicit_index) = select_index(IndexSelection {
        cli_index: cli_index.as_deref(),
        config: config_location.as_ref(),
        config_path: explicit.as_ref().map(|(path, _)| path.as_path()),
        env_root,
        adjacent: &adjacent_location,
        adjacent_origin: adjacent.index_origin.as_deref(),
        root: &root,
        binary_dir: selected_dir,
    })?;
    let models_folder = select_models_folder(
        explicit.as_ref(),
        &adjacent.values,
        selected_dir,
        &installation_root,
        warnings,
    )?;
    let log = log_file(&values, explicit.as_ref(), selected_dir, &index_path)?;
    strip_locations(&mut values);
    let base = Resolved {
        values,
        root,
        verbose: false,
        ignored: 0,
        extra_roots: roots,
        log,
        index_path,
        explicit_index,
        installation_root: installation_root.clone(),
        inferred_root,
        binary_dir: binary_dir.clone(),
        models_folder,
    };
    catalog::targets(
        named,
        adjacent.named,
        config_location.as_ref(),
        env_root,
        cli_index,
        base,
        explicit.as_ref(),
        selected_dir,
    )
}

/// Return the folder containing the executable, or fail when the path has no parent.
fn configuration_folder(binary: &Path) -> Result<PathBuf, String> {
    binary
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| t!(msg::SETTINGS_FOLDER_UNKNOWN))
}

/// Reject SKILL_ROOT when it is set but empty.
fn check_env_root(env_root: Option<&str>) -> Result<(), String> {
    if env_root == Some("") {
        return Err(t!(msg::SETTINGS_SKILL_ROOT_EMPTY));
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
    named: Vec<catalog::Definition>,
    values: toml::Value,
    index_origin: Option<PathBuf>,
}

#[derive(Default)]
struct Location {
    root: Option<Vec<PathBuf>>,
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
    let mut named = Vec::new();
    let mut index_origin = None;
    for name in ["skill-finder.toml", "skill-finder.local.toml"] {
        let path = binary_dir.join(name);
        if path.exists() {
            let mut parsed = read_config(&path, false)?;
            catalog::extract(&path, &mut parsed, &mut named)?;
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
    catalog::check_legacy(&named, &values)?;
    Ok(Adjacent {
        named,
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

fn choose_roots(
    config: Option<&Location>,
    env: Option<&str>,
    adjacent: &Location,
) -> Result<Vec<PathBuf>, String> {
    if let Some(roots) = config.and_then(|c| c.root.clone()) {
        return Ok(roots);
    }
    if let Some(raw) = env {
        return split_roots(raw, "SKILL_ROOT");
    }
    Ok(adjacent.root.clone().unwrap_or_default())
}

/// Parse ordered command line or environment paths relative to the caller.
pub fn split_roots(raw: &str, source: &str) -> Result<Vec<PathBuf>, String> {
    raw.split(';')
        .enumerate()
        .map(|(i, part)| {
            let path = part.trim_matches([' ', '\t']);
            if path.is_empty() {
                return Err(t!(msg::SETTINGS_ROOT_ENTRY, source = source, entry = i + 1));
            }
            resolve_cli_path(Path::new(path))
        })
        .collect()
}

pub(crate) fn package_root(bin: &Path) -> &Path {
    bin.parent()
        .filter(|p| bin.ends_with("bin") && p.join("SKILL.md").is_file())
        .unwrap_or(bin)
}

pub(crate) fn config_dir<'a>(package: &'a Path, bin: &'a Path) -> &'a Path {
    if !package.join("skill-finder.toml").exists() && bin.join("skill-finder.toml").exists() {
        bin
    } else {
        package
    }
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

/// The default folder name for the models, directly inside the installation root.
const DEFAULT_MODELS_FOLDER: &str = "models";

/// Resolve relative paths from their supplying file, using package models by default.
fn select_models_folder(
    explicit: Option<&(PathBuf, toml::Value)>,
    adjacent: &toml::Value,
    binary_dir: &Path,
    package: &Path,
    _warnings: Warnings,
) -> Result<PathBuf, String> {
    let selected = match explicit {
        Some((path, values)) => {
            model_location(values)?.map(|text| (text, path.parent().unwrap_or(binary_dir)))
        }
        None => None,
    };
    let chosen = match selected {
        Some(found) => Some(found),
        None => model_location(adjacent)?.map(|text| (text, binary_dir)),
    };
    let default_folder = package.join(DEFAULT_MODELS_FOLDER);
    let Some((text, origin)) = chosen else {
        return Ok(default_folder);
    };
    let folder = resolve_from(&text, origin);
    if folder.is_file() {
        return Err(t!(
            msg::SETTINGS_MODEL_LOCATION_IS_FILE,
            setting = MODEL_LOCATION_SETTING,
            path = folder.display()
        ));
    }
    Ok(folder)
}

/// The name of the model folder setting, as written in messages.
pub(crate) const MODEL_LOCATION_SETTING: &str = "model.location";

/// Read `model.location` from one configuration value; an empty text is returned as written.
fn model_location(values: &toml::Value) -> Result<Option<String>, String> {
    location_value(values, "model", "location", MODEL_LOCATION_SETTING, false)
}

/// The default index file name, directly inside a skills root.
const DEFAULT_INDEX_FILE: &str = "skill-finder.index.sqlite";

/// Return the default index file directly inside a skills root.
pub fn default_index_in(root: &Path) -> PathBuf {
    root.join(DEFAULT_INDEX_FILE)
}

fn location_root(values: &toml::Value) -> Result<Option<Vec<PathBuf>>, String> {
    let Some(value) = section_table(values, "skills", "skills.root")?
        .and_then(|s| s.get("root"))
        .filter(|v| !blank(v))
    else {
        return Ok(None);
    };
    let parts = value
        .as_array()
        .map_or(std::slice::from_ref(value), Vec::as_slice);
    if parts.is_empty() {
        return Err(t!(
            msg::SETTINGS_ROOT_ENTRY,
            source = "skills.root",
            entry = 1usize
        ));
    }
    parts
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let raw = string_setting(v, "skills.root")?;
            if raw.trim().is_empty() {
                return Err(t!(
                    msg::SETTINGS_ROOT_ENTRY,
                    source = "skills.root",
                    entry = i + 1
                ));
            }
            let path = PathBuf::from(expand(raw, "skills.root")?);
            validate_root_path(&path)?;
            Ok(path)
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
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
    let Some(value) = section_table(values, section, setting)?
        .and_then(|t| t.get(key))
        .filter(|v| !blank(v))
    else {
        return Ok(None);
    };
    let text = string_setting(value, setting)?;
    if !nonempty && text.trim().is_empty() {
        return Err(t!(
            msg::SETTINGS_ROOT_ENTRY,
            source = setting,
            entry = 1usize
        ));
    }
    check_nonempty(text, nonempty)?;
    expand(text, setting).map(Some)
}

/// Return the named section as a table, or None when the section is absent.
fn section_table<'a>(
    values: &'a toml::Value,
    section: &str,
    setting: &str,
) -> Result<Option<&'a toml::map::Map<String, toml::Value>>, String> {
    let Some(root) = values.as_table() else {
        return Err(t!(msg::SETTINGS_ROOT_NOT_TABLE));
    };
    let Some(section) = root.get(section) else {
        return Ok(None);
    };
    section
        .as_table()
        .map(Some)
        .ok_or_else(|| t!(msg::SETTINGS_SECTION_NOT_TABLE, setting = setting))
}

/// Return a setting value as text, or fail with the setting name.
fn string_setting<'a>(value: &'a toml::Value, setting: &str) -> Result<&'a str, String> {
    value
        .as_str()
        .ok_or_else(|| t!(msg::SETTINGS_STRING_REQUIRED, setting = setting))
}

/// Reject a blank index path when the setting must name a file.
fn check_nonempty(text: &str, nonempty: bool) -> Result<(), String> {
    if nonempty && text.trim().is_empty() {
        return Err(t!(msg::SETTINGS_INDEX_PATH_EMPTY));
    }
    Ok(())
}

fn resolve_cli_path(path: &Path) -> Result<PathBuf, String> {
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    std::env::current_dir()
        .map(|cwd| cwd.join(path))
        .map_err(|_| t!(msg::SETTINGS_CLI_PATH_UNRESOLVED))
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
        Err(t!(msg::SETTINGS_ROOT_RELATIVE, root = root.display()))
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
            t!(msg::SETTINGS_SELECTED_UNREADABLE, path = path.display())
        } else {
            t!(msg::SETTINGS_FILE_UNREADABLE, path = path.display())
        }
    })?;
    let contents = normalize(&contents);
    toml::from_str(&contents).map_err(|error: toml::de::Error| {
        let (line, column) = error.span().map_or((1, 1), |span| {
            let before = &contents[..span.start.min(contents.len())];
            (
                before.bytes().filter(|byte| *byte == b'\n').count() + 1,
                before.rsplit('\n').next().unwrap_or("").chars().count() + 1,
            )
        });
        t!(
            msg::SETTINGS_FILE_INVALID,
            path = path.display(),
            detail = error.message(),
            line = line,
            column = column
        )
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

fn expand(raw: &str, setting: &str) -> Result<String, String> {
    let mut rest = raw;
    let mut out = String::new();
    while let Some((prefix, tail)) = rest.split_once('%') {
        let Some((name, suffix)) = tail.split_once('%') else {
            break;
        };
        out.push_str(prefix);
        if name.is_empty() {
            out.push_str("%%");
        } else {
            let value = std::env::var(name)
                .ok()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| t!(msg::SETTINGS_PATH_ENV, setting = setting, name = name))?;
            out.push_str(&value);
        }
        rest = suffix;
    }
    out.push_str(rest);
    Ok(out)
}

// Only repair a missing value diagnosed by the TOML parser. Literal strings and
// comments that happen to contain an assignment therefore stay byte-identical.
const RESET: &str = "\u{0}skill-finder-default";
pub(crate) fn normalize(raw: &str) -> String {
    let mut text = raw.to_owned();
    while let Err(error) = toml::from_str::<toml::Value>(&text) {
        let Some(span) = error.span() else { break };
        let Some(pos) = assignment_end(&text, span.start) else {
            break;
        };
        text.insert_str(pos, r#""\u0000skill-finder-default""#);
    }
    text
}
fn assignment_end(text: &str, at: usize) -> Option<usize> {
    let prefix = text.get(..at)?.trim_end_matches([' ', '\t']);
    if !prefix.ends_with('=') {
        return None;
    }
    let next = text.get(at..)?.chars().next();
    matches!(next, None | Some('#' | '\r' | '\n')).then_some(prefix.len())
}
fn blank(v: &toml::Value) -> bool {
    v.as_str() == Some(RESET)
}
fn mask_defaults(base: &mut toml::Value, selected: &toml::Value) {
    let Some(base) = base.as_table_mut() else {
        return;
    };
    let Some(overlay) = selected.as_table() else {
        return;
    };
    for (key, value) in overlay {
        if blank(value) {
            base.remove(key);
        } else if let Some(child) = base.get_mut(key) {
            mask_defaults(child, value);
        }
    }
}
fn remove_defaults(values: &mut toml::Value) {
    if let Some(table) = values.as_table_mut() {
        table.retain(|_, v| !blank(v));
        for (_, v) in table.iter_mut() {
            remove_defaults(v);
        }
    }
}

fn log_file(
    values: &toml::Value,
    explicit: Option<&(PathBuf, toml::Value)>,
    dir: &Path,
    index: &Path,
) -> Result<Option<PathBuf>, String> {
    let table = section_table(values, "log", "log")?;
    let name = table.and_then(|t| t.get("name"));
    let path = table.and_then(|t| t.get("path"));
    if [name, path]
        .into_iter()
        .flatten()
        .any(|v| v.as_str() == Some(""))
    {
        return Ok(None);
    }
    let name = name
        .map(|v| string_setting(v, "log.name"))
        .transpose()?
        .unwrap_or("index.log");
    if !valid_name(name) {
        return Err(t!(msg::SETTINGS_LOG_NAME));
    }
    let folder = match path {
        None => crate::indexing::publication::state_dir(index),
        Some(path) => {
            let origin = explicit
                .filter(|(_, v)| v.get("log").and_then(|t| t.get("path")).is_some())
                .and_then(|(p, _)| p.parent())
                .unwrap_or(dir);
            resolve_from(
                &expand(string_setting(path, "log.path")?, "log.path")?,
                origin,
            )
        }
    };
    Ok(Some(folder.join(name)))
}
fn valid_name(name: &str) -> bool {
    if matches!(name, "." | "..") || name.contains(['/', '\\', '\0']) {
        return false;
    }
    if name.as_bytes().get(1) == Some(&b':') {
        return false;
    }
    !cfg!(windows)
        || !(name.ends_with([' ', '.'])
            || name.contains([':', '<', '>', '"', '|', '?', '*'])
            || name.chars().any(char::is_control))
}

fn restore_agents(values: &mut toml::Value) -> Result<(), String> {
    let Some(agents) = values.get_mut("agents") else {
        return Ok(());
    };
    for section in ["home", "redirect"] {
        let Some(table) = agents.get_mut(section).and_then(toml::Value::as_table_mut) else {
            continue;
        };
        for (name, v) in table.iter_mut().filter(|(_, v)| blank(v)) {
            let seed = crate::migrate::registry::SEED
                .iter()
                .find(|(n, _, _)| n == name);
            let default = match section {
                "home" => Some(
                    seed.ok_or_else(|| {
                        t!(msg::MIGRATE_REGISTRY_HOME_FOLDER, name = name.as_str())
                    })?
                    .1,
                ),
                _ => seed.and_then(|(_, _, redirect)| *redirect),
            };
            if let Some(text) = default {
                *v = toml::Value::String(text.into());
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod named_tests {
    use super::*;
    /// Derived names replace the corresponding main entry, including its old path.
    #[test]
    fn local_index_replaces_main() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let root = d.join("group");
        std::fs::write(
            d.join("skill-finder.toml"),
            format!("[[index]]\nroots=['{}']\npath='old'", root.display()),
        )
        .unwrap();
        std::fs::write(
            d.join("skill-finder.local.toml"),
            format!("[[index]]\nroots=['{}']", root.display()),
        )
        .unwrap();
        let s = load(&d.join("finder"), None, None, None).unwrap();
        assert_eq!(s.index_path, default_index_in(&root));
    }
}
