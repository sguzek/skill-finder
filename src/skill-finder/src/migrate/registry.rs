//! Agent registry: default seed, configuration reading, redirects, discovery and resolution.
//!
//! `migrate --agent NAME` must know where each agent keeps its user skills. This module turns an
//! agent name into folders. The rules are in the agent registry contract.
//!
//! A name comes from one of three places, in this order of trust. First, `[agents.home]` in the
//! configuration. Second, the built-in seed, which is used when that section is missing.
//! Third, discovery of unlisted agents in the user profile. An environment variable can move
//! the home folder of an agent. The registry follows it and never falls back silently to the
//! default folder, because that would move skills from the wrong place.
//!
//! Reading and discovery only read. The one write is the seed (`write_seed`), and the executor
//! calls it as a planned action, never a dry run.

use super::{MigrateEnv, MigrateError, classify, paths};
use crate::i18n::{msg, t};
use std::fs;
use std::path::{Path, PathBuf};

const NEWLINE: char = '\n';

/// Default seed: (name, home folder relative to the profile, redirect).
///
/// It is written into the configuration the first time, so a user can see the list and edit it.
/// The folders are the vendor-documented user skill folders. A redirect is the environment
/// variable that the agent itself reads to move its home folder, optionally with a sub folder.
pub const SEED: &[(&str, &str, Option<&str>)] = &[
    ("claude", ".claude", Some("CLAUDE_CONFIG_DIR")),
    ("codex", ".codex", Some("CODEX_HOME")),
    ("gemini", ".gemini", Some("GEMINI_CLI_HOME/.gemini")),
    ("cursor", ".cursor", None),
    ("copilot", ".copilot", Some("COPILOT_HOME")),
    ("windsurf", ".codeium/windsurf", None),
    ("kiro", ".kiro", None),
    ("cline", ".cline", None),
    ("roo", ".roo", None),
    ("kilo", ".kilo", None),
    ("junie", ".junie", None),
    ("factory", ".factory", None),
    ("qwen", ".qwen", None),
    ("augment", ".augment", None),
    ("vibe", ".vibe", Some("VIBE_HOME")),
    ("trae", ".trae", None),
    ("trae-cn", ".trae-cn", None),
    ("openhands", ".openhands", None),
    ("aider-desk", ".aider-desk", None),
    (
        "opencode",
        ".config/opencode",
        Some("XDG_CONFIG_HOME/opencode"),
    ),
    ("crush", ".config/crush", Some("XDG_CONFIG_HOME/crush")),
    ("devin", ".config/devin", Some("XDG_CONFIG_HOME/devin")),
    ("amp", ".config/amp", None),
    ("goose", ".config/goose", None),
    ("agents", ".agents", None),
];

/// One configured agent, as read from the configuration or the seed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AgentSpec {
    /// Agent name.
    pub name: String,
    /// Home folder relative to the profile, with forward slashes.
    pub home: String,
    /// Redirect: `VARIABLE` or `VARIABLE/relative/path`.
    pub redirect: Option<String>,
}

/// Why an agent folder is or is not processed.
///
/// Only `Found` is read. The other states are kept so that the plan
/// can tell the user why an agent was skipped.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AgentState {
    /// The skill folder exists and was read.
    Found,
    /// The skill folder does not exist.
    Missing,
    /// The redirected home folder does not exist.
    RedirectMissing,
    /// The folder cannot be read.
    Unreadable(String),
    /// The folder is the same physical folder as an earlier agent (named here).
    SameFolder(String),
}

/// An agent resolved to folders. The state says whether those folders can be used.
#[derive(Clone, Debug)]
pub struct AgentFolder {
    /// Agent name.
    pub name: String,
    /// Effective home folder.
    pub home: PathBuf,
    /// `<home>/skills`.
    pub skill_folder: PathBuf,
    /// Redirect variable in use.
    pub redirect_variable: Option<String>,
    /// The redirect value as given, when it was a link and `home` is its target.
    pub given_home: Option<PathBuf>,
    /// Whether auto-discovery found this agent.
    pub discovered: bool,
    /// Processing state.
    pub state: AgentState,
}

/// The default seed as specs. Used when the configuration has no `[agents.home]`.
pub fn default_seed() -> Vec<AgentSpec> {
    SEED.iter()
        .map(|(name, home, redirect)| AgentSpec {
            name: (*name).to_owned(),
            home: (*home).to_owned(),
            redirect: redirect.map(str::to_owned),
        })
        .collect()
}

/// TOML text of the whole seed, as written to configuration.
///
/// It holds both tables, so the redirects are visible to the user and can be changed.
pub fn seed_text() -> String {
    let mut text = String::from("[agents.home]\n");
    for (name, home, _) in SEED.iter() {
        text.push_str(&format!("{name} = \"{home}\"\n"));
    }
    text.push_str("\n[agents.redirect]\n");
    for (name, _, redirect) in SEED.iter() {
        if let Some(redirect) = redirect {
            text.push_str(&format!("{name} = \"{redirect}\"\n"));
        }
    }
    text
}

/// True when the settings define `[agents.home]`. An empty table counts as defined, because the
/// user chose to list no agents. Only a missing table triggers the seed.
pub fn has_agents_home(values: &toml::Value) -> bool {
    values
        .get("agents")
        .and_then(|agents| agents.get("home"))
        .is_some_and(toml::Value::is_table)
}

/// A home folder must stay inside the profile: relative, not empty, no drive letter, no `..`.
/// Otherwise a configuration entry could point `migrate` at an arbitrary folder.
fn valid_home(home: &str) -> bool {
    let relative =
        !home.is_empty() && !Path::new(home).is_absolute() && !home.starts_with(['/', '\\']);
    relative && !home.contains(':') && !home.split(['/', '\\']).any(|part| part == "..")
}

/// Agents from `[agents.home]` and `[agents.redirect]`; the seed when `[agents.home]` is absent.
///
/// A configuration error stops the run with a message. The program never rewrites or drops an
/// entry of the user.
pub fn configured(values: &toml::Value) -> Result<Vec<AgentSpec>, String> {
    let agents = values.get("agents");
    let Some(home) = agents.and_then(|a| a.get("home")) else {
        return redirect_without_home(agents).map_or_else(|| Ok(default_seed()), Err);
    };
    let mut specs = home_specs(home)?;
    apply_redirects(&mut specs, agents.and_then(|a| a.get("redirect")))?;
    Ok(specs)
}

/// One spec per entry of `[agents.home]`, in the order of the table.
fn home_specs(home: &toml::Value) -> Result<Vec<AgentSpec>, String> {
    let table = home
        .as_table()
        .ok_or_else(|| t!(msg::MIGRATE_REGISTRY_HOME_NOT_TABLE))?;
    table
        .iter()
        .map(|(name, value)| home_spec(name, value))
        .collect()
}

/// The spec of one `[agents.home]` entry. The folder value is checked before the name.
fn home_spec(name: &str, value: &toml::Value) -> Result<AgentSpec, String> {
    let text = value.as_str().filter(|text| valid_home(text));
    let text = text.ok_or_else(|| t!(msg::MIGRATE_REGISTRY_HOME_FOLDER, name = name))?;
    if !crate::agent::is_valid_name(name) {
        return Err(t!(msg::MIGRATE_REGISTRY_HOME_NAME, name = name));
    }
    Ok(AgentSpec {
        name: name.to_owned(),
        home: text.replace('\\', "/"),
        redirect: None,
    })
}

/// An error text when `[agents.redirect]` exists but `[agents.home]` does not.
/// A redirect has no meaning without the home entry that it moves.
fn redirect_without_home(agents: Option<&toml::Value>) -> Option<String> {
    let redirect = agents?.get("redirect")?.as_table()?;
    let key = redirect.keys().next()?;
    Some(t!(
        msg::MIGRATE_REGISTRY_REDIRECT_NO_HOME,
        name = key.as_str()
    ))
}

/// Attach each redirect to the agent with the same name.
fn apply_redirects(specs: &mut [AgentSpec], redirect: Option<&toml::Value>) -> Result<(), String> {
    let Some(redirect) = redirect else {
        return Ok(());
    };
    let table = redirect
        .as_table()
        .ok_or_else(|| t!(msg::MIGRATE_REGISTRY_REDIRECT_NOT_TABLE))?;
    for (name, value) in table {
        let text = value.as_str().filter(|text| !text.is_empty());
        let text =
            text.ok_or_else(|| t!(msg::MIGRATE_REGISTRY_REDIRECT_EMPTY, name = name.as_str()))?;
        let spec = specs.iter_mut().find(|spec| &spec.name == name);
        let spec =
            spec.ok_or_else(|| t!(msg::MIGRATE_REGISTRY_REDIRECT_NO_HOME, name = name.as_str()))?;
        spec.redirect = Some(text.to_owned());
    }
    Ok(())
}

/// Effective home for a redirect: `Some` only for a set, nonempty, absolute value.
///
/// A relative value is ignored on purpose. It would depend on the folder the command was run
/// from, so it could name a different place each time.
fn redirected_home(redirect: &str, env: &dyn MigrateEnv) -> Option<(String, PathBuf)> {
    let (variable, relative) = redirect.split_once('/').unwrap_or((redirect, ""));
    let value = env
        .var(variable)
        .filter(|value| paths::is_absolute_value(value))?;
    let mut path = PathBuf::from(value);
    if !relative.is_empty() {
        path.push(relative);
    }
    Some((variable.to_owned(), path))
}

/// Resolve one configured agent. A usable redirect wins over the default home.
fn resolve_one(spec: &AgentSpec, env: &dyn MigrateEnv) -> Result<AgentFolder, MigrateError> {
    if let Some((variable, given)) = spec
        .redirect
        .as_deref()
        .and_then(|r| redirected_home(r, env))
    {
        return Ok(resolve_redirected(spec, variable, given));
    }
    let home = profile_dir(env)?.join(&spec.home);
    Ok(finish(spec, home, None, None, AgentState::Found))
}

/// The folder of an agent whose redirect variable is set to an absolute value.
///
/// When the value is a link, its target is the home, and the given path is kept for the report.
/// A missing redirected folder is reported as such. The default folder is not used instead.
fn resolve_redirected(spec: &AgentSpec, variable: String, given: PathBuf) -> AgentFolder {
    let linked = paths::is_link(&given);
    let home = if linked {
        paths::canonical(&given)
    } else {
        given.clone()
    };
    let state = if home.is_dir() {
        AgentState::Found
    } else {
        AgentState::RedirectMissing
    };
    finish(spec, home, Some(variable), linked.then_some(given), state)
}

/// The user profile folder. Without it no default agent folder can be found.
fn profile_dir(env: &dyn MigrateEnv) -> Result<PathBuf, MigrateError> {
    env.profile_dir()
        .ok_or_else(|| MigrateError::new(1, t!(msg::MIGRATE_REGISTRY_NO_PROFILE)))
}

/// Complete an `AgentFolder`: derive the skill folder and check that it can be read.
fn finish(
    spec: &AgentSpec,
    home: PathBuf,
    redirect_variable: Option<String>,
    given_home: Option<PathBuf>,
    state: AgentState,
) -> AgentFolder {
    let skill_folder = home.join("skills");
    let state = match state {
        AgentState::Found => readable_state(&skill_folder),
        other => other,
    };
    AgentFolder {
        name: spec.name.clone(),
        home,
        skill_folder,
        redirect_variable,
        given_home,
        discovered: false,
        state,
    }
}

/// `Found` when the skill folder can be listed, else `Missing` or `Unreadable` with the cause.
fn readable_state(skill_folder: &Path) -> AgentState {
    match fs::read_dir(skill_folder) {
        Ok(_) => AgentState::Found,
        Err(_) if !skill_folder.exists() => AgentState::Missing,
        Err(error) => AgentState::Unreadable(error.to_string()),
    }
}

/// Dot folders of tools that are not agents (editors, package managers, cloud tools). They are
/// never examined. This second guard also avoids reading large folders during discovery.
const IGNORED: &[&str] = &[
    ".git",
    ".ssh",
    ".gnupg",
    ".cache",
    ".local",
    ".npm",
    ".pnpm-store",
    ".yarn",
    ".bun",
    ".deno",
    ".nvm",
    ".volta",
    ".vscode",
    ".vscode-insiders",
    ".vscode-server",
    ".idea",
    ".vs",
    ".cargo",
    ".rustup",
    ".docker",
    ".gradle",
    ".m2",
    ".nuget",
    ".dotnet",
    ".azure",
    ".aws",
    ".kube",
    ".minikube",
    ".terraform.d",
    ".pyenv",
    ".conda",
    ".virtualenvs",
    ".pki",
    ".android",
    ".jupyter",
    ".ipython",
    ".matplotlib",
    ".streamlit",
    ".ollama",
    ".oh-my-zsh",
    ".vim",
    ".omnisharp",
    ".templateengine",
    ".openjfx",
    ".gitkraken",
];

/// True for a name on the ignore list, compared without regard to case, or one of the
/// shell and editor families that share a prefix.
fn ignored(name: &str) -> bool {
    let lowered = name.to_lowercase();
    IGNORED.iter().any(|item| *item == lowered)
        || [".intellijidea", ".pycharm", ".zsh", ".bash"]
            .iter()
            .any(|prefix| lowered.starts_with(prefix))
}

/// True for a real folder. A link is not one, so discovery never follows a link out of the profile.
fn real_dir(path: &Path) -> bool {
    !paths::is_link(path) && fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

/// Agents found in the profile that `[agents.home]` does not list. Reads only.
///
/// Discovery lets a user migrate from an agent that the seed does not know. It never writes the
/// configuration.
/// The second value holds names that two folders gave, which neither is used.
pub fn discover(profile: &Path, configured: &[String]) -> (Vec<(String, PathBuf)>, Vec<String>) {
    let mut found = collect_found(profile, configured);
    found.sort();
    let ambiguous = ambiguous_names(&found);
    found.retain(|(name, _)| !ambiguous.contains(name));
    (found, ambiguous)
}

/// Agent names with their skill folders, for every candidate folder that holds a valid skill.
fn collect_found(profile: &Path, configured: &[String]) -> Vec<(String, PathBuf)> {
    profile_candidates(profile)
        .into_iter()
        .filter_map(|dir| {
            let name = discovered_name(&dir, configured)?;
            has_valid_skill(&dir).then(|| (name, dir.join("skills")))
        })
        .collect()
}

/// The agent name of a dot folder. `None` when the name is empty, configured or invalid.
fn discovered_name(dir: &Path, configured: &[String]) -> Option<String> {
    let folder = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = folder.trim_start_matches('.').to_owned();
    if name.is_empty() || configured.contains(&name) || !crate::agent::is_valid_name(&name) {
        return None;
    }
    Some(name)
}

/// Names that appear more than once in the sorted list, each listed once.
fn ambiguous_names(found: &[(String, PathBuf)]) -> Vec<String> {
    let mut ambiguous: Vec<String> = Vec::new();
    for pair in found.windows(2) {
        if pair[0].0 == pair[1].0 && !ambiguous.contains(&pair[0].0) {
            ambiguous.push(pair[0].0.clone());
        }
    }
    ambiguous
}

/// Dot folders of the profile, and the folders one level inside `.config`, that may be agents.
fn profile_candidates(profile: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(profile) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .flat_map(|entry| candidates_for_entry(&entry))
        .collect()
}

/// The candidate folders that one profile entry contributes.
fn candidates_for_entry(entry: &fs::DirEntry) -> Vec<PathBuf> {
    let name = entry.file_name().to_string_lossy().into_owned();
    let path = entry.path();
    if !name.starts_with('.') || !real_dir(&path) {
        return Vec::new();
    }
    if name == ".config" {
        return config_children(&path);
    }
    if ignored(&name) {
        return Vec::new();
    }
    vec![path]
}

/// The folders inside `~/.config` that may be agents. `.config` itself is not an agent.
fn config_children(config: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(config) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| !ignored(&entry.file_name().to_string_lossy()))
        .map(|entry| entry.path())
        .filter(|path| real_dir(path))
        .collect()
}

/// True when the folder has a `skills` folder with at least one valid skill.
/// This proof keeps ordinary dot folders from being taken for agents.
fn has_valid_skill(dir: &Path) -> bool {
    let skills = dir.join("skills");
    if !real_dir(&skills) {
        return false;
    }
    let Ok(entries) = fs::read_dir(&skills) else {
        return false;
    };
    entries
        .filter_map(Result::ok)
        .any(|entry| classify::is_valid_skill(&entry.path()))
}

/// Resolve the requested agent names to folders. Same physical folders are merged.
///
/// The profile is read only when a name is not configured. A configured name needs no scan.
pub fn resolve(
    names: &[String],
    values: &toml::Value,
    env: &dyn MigrateEnv,
) -> Result<Vec<AgentFolder>, MigrateError> {
    let specs = configured(values).map_err(|message| MigrateError::new(1, message))?;
    let mut discovered: Vec<(String, PathBuf)> = Vec::new();
    if names
        .iter()
        .any(|name| !specs.iter().any(|spec| &spec.name == name))
    {
        discovered = discover_for(&specs, env, names)?;
    }
    let mut folders = Vec::new();
    for name in names {
        let folder = match specs.iter().find(|spec| &spec.name == name) {
            Some(spec) => resolve_one(spec, env)?,
            None => discovered_folder(name, &discovered),
        };
        folders.push(folder);
    }
    merge_same_folder(&mut folders);
    Ok(folders)
}

/// The folders of an agent found by discovery. It has no redirect.
fn discovered_folder(name: &str, discovered: &[(String, PathBuf)]) -> AgentFolder {
    let skill_folder = discovered
        .iter()
        .find(|(found, _)| found == name)
        .map(|(_, folder)| folder.clone())
        .unwrap_or_default();
    AgentFolder {
        name: name.to_owned(),
        home: skill_folder
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default(),
        skill_folder,
        redirect_variable: None,
        given_home: None,
        discovered: true,
        state: AgentState::Found,
    }
}

/// Run discovery for names that are not configured. An unknown name is an argument error that
/// lists the names that are known, so the user can see the spelling that works.
fn discover_for(
    specs: &[AgentSpec],
    env: &dyn MigrateEnv,
    names: &[String],
) -> Result<Vec<(String, PathBuf)>, MigrateError> {
    let configured: Vec<String> = specs.iter().map(|spec| spec.name.clone()).collect();
    let profile = profile_dir(env)?;
    let (found, ambiguous) = discover(&profile, &configured);
    let unknown: Vec<&String> = names
        .iter()
        .filter(|name| !configured.contains(name) && !found.iter().any(|(n, _)| n == *name))
        .collect();
    let Some(first) = unknown.first() else {
        return Ok(found);
    };
    let found_names: Vec<String> = found.iter().map(|(name, _)| name.clone()).collect();
    let mut parts = vec![t!(
        msg::MIGRATE_REGISTRY_UNKNOWN_AGENT,
        first = first.as_str(),
        configured = join_or_none(&configured),
        found = join_or_none(&found_names)
    )];
    if !ambiguous.is_empty() {
        parts.push(t!(
            msg::MIGRATE_REGISTRY_UNKNOWN_AGENT_AMBIGUOUS,
            list = ambiguous.join(", ")
        ));
    }
    parts.push(t!(msg::MIGRATE_REGISTRY_UNKNOWN_AGENT_HINT));
    Err(MigrateError::new(2, parts.join(" ")))
}

/// Names joined by commas, or the text for "none" when the list is empty.
fn join_or_none(names: &[String]) -> String {
    if names.is_empty() {
        return t!(msg::MIGRATE_REGISTRY_NONE);
    }
    names.join(", ")
}

/// Mark an agent whose skill folder is the same as an earlier agent's folder.
///
/// Two names can share one folder (for example when redirects point to the same place). Reading
/// it twice would plan one skill twice and move it twice.
fn merge_same_folder(folders: &mut [AgentFolder]) {
    let mut seen: Vec<(PathBuf, String)> = Vec::new();
    for folder in folders.iter_mut() {
        if folder.state != AgentState::Found {
            continue;
        }
        let key = paths::key(&folder.skill_folder);
        if let Some((_, first)) = seen.iter().find(|(seen_key, _)| *seen_key == key) {
            folder.state = AgentState::SameFolder(first.clone());
            continue;
        }
        seen.push((key, folder.name.clone()));
    }
}

/// Write the seed to a configuration file when it lacks `[agents.home]`. The write is atomic.
///
/// The only configuration that `migrate` ever writes. Text that the user wrote stays as it is.
/// A missing file is created; existing text stays unchanged and the seed is appended.
pub fn write_seed(path: &Path) -> Result<(), String> {
    let Some(mut text) = read_existing_config(path)? else {
        return atomic_write(
            path,
            &format!("{}{}", include_str!("../../defaults.toml"), seed_text()),
        );
    };
    if config_has_agents_home(path, &text)? {
        return Ok(());
    }
    append_seed_separator(&mut text);
    text.push_str(&seed_text());
    atomic_write(path, &text)
}

/// Text of an existing configuration file, or `None` when the file does not exist.
fn read_existing_config(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(t!(
            msg::MIGRATE_REGISTRY_READ_FAILED,
            path = path,
            error = error.to_string()
        )),
    }
}

/// True when the configuration text defines `[agents.home]`. A parse error names the file.
fn config_has_agents_home(path: &Path, text: &str) -> Result<bool, String> {
    let parsed =
        toml::from_str::<toml::Value>(&crate::settings::normalize(text)).map_err(|error| {
            t!(
                msg::MIGRATE_REGISTRY_PARSE_FAILED,
                path = path,
                error = error.message()
            )
        })?;
    Ok(has_agents_home(&parsed))
}

/// Adds the blank line that separates existing text from the appended seed.
fn append_seed_separator(text: &mut String) {
    if !text.is_empty() && !text.ends_with(NEWLINE) {
        text.push(NEWLINE);
    }
    if !text.is_empty() {
        text.push(NEWLINE);
    }
}

/// Write a file through a temporary file and a rename, so a failure cannot leave half a file.
fn atomic_write(path: &Path, text: &str) -> Result<(), String> {
    let folder = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temporary = folder.join(format!(".{name}.tmp-{}", std::process::id()));
    let result = fs::create_dir_all(folder)
        .and_then(|()| fs::write(&temporary, text))
        .and_then(|()| fs::rename(&temporary, path));
    result.map_err(|error| {
        let _ = fs::remove_file(&temporary);
        t!(
            msg::MIGRATE_REGISTRY_WRITE_FAILED,
            path = path,
            error = error.to_string()
        )
    })
}

#[cfg(test)]
mod refactor_tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("skill-finder-u3-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reading_a_missing_configuration_file_gives_no_text() {
        let dir = scratch("helper-missing");
        assert_eq!(read_existing_config(&dir.join("absent.toml")), Ok(None));
    }

    #[test]
    fn reading_an_existing_configuration_file_gives_its_text() {
        let dir = scratch("helper-existing");
        let path = dir.join("skill-finder.toml");
        fs::write(&path, "x = 1\n").unwrap();
        assert_eq!(read_existing_config(&path), Ok(Some("x = 1\n".to_owned())));
    }

    #[test]
    fn the_agents_home_check_reports_a_parse_error_with_the_file_name() {
        let path = Path::new("skill-finder.toml");
        assert!(config_has_agents_home(path, "[agents.home]\n").unwrap());
        assert!(!config_has_agents_home(path, "x = 1\n").unwrap());
        assert!(
            config_has_agents_home(path, "[broken\n")
                .unwrap_err()
                .starts_with("Cannot parse skill-finder.toml: ")
        );
    }

    #[test]
    fn a_separator_is_added_only_when_text_is_nonempty() {
        let mut empty = String::new();
        append_seed_separator(&mut empty);
        assert_eq!(empty, "");
        let mut bare = "x = 1".to_owned();
        append_seed_separator(&mut bare);
        assert_eq!(bare, "x = 1\n\n");
        let mut ended = "x = 1\n".to_owned();
        append_seed_separator(&mut ended);
        assert_eq!(ended, "x = 1\n\n");
    }

    #[test]
    fn a_dot_folder_gives_its_agent_name_unless_configured_or_invalid() {
        let root = Path::new("profile");
        assert_eq!(
            discovered_name(&root.join(".claude"), &[]),
            Some("claude".to_owned())
        );
        assert_eq!(
            discovered_name(&root.join(".claude"), &["claude".to_owned()]),
            None
        );
        assert_eq!(discovered_name(&root.join(".Bad_name"), &[]), None);
        assert_eq!(discovered_name(&root.join("..."), &[]), None);
    }

    #[test]
    fn a_name_given_twice_is_reported_once_as_ambiguous() {
        let found = vec![
            ("alpha".to_owned(), PathBuf::from("a")),
            ("alpha".to_owned(), PathBuf::from("b")),
            ("beta".to_owned(), PathBuf::from("c")),
        ];
        assert_eq!(ambiguous_names(&found), vec!["alpha".to_owned()]);
        assert!(ambiguous_names(&found[2..]).is_empty());
    }

    #[test]
    fn a_profile_entry_is_a_candidate_unless_ignored_and_config_gives_its_children() {
        let dir = scratch("profile-entries");
        fs::create_dir_all(dir.join(".zeta")).unwrap();
        fs::create_dir_all(dir.join(".cache")).unwrap();
        fs::create_dir_all(dir.join(".config").join("inner")).unwrap();
        fs::write(dir.join(".file"), "x").unwrap();
        let mut names: Vec<String> = profile_candidates(&dir)
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, vec![".zeta".to_owned(), "inner".to_owned()]);
        let entry = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .find(|entry| entry.file_name().to_string_lossy() == ".zeta")
            .unwrap();
        assert_eq!(candidates_for_entry(&entry), vec![dir.join(".zeta")]);
    }

    struct NoProfile;

    impl MigrateEnv for NoProfile {
        fn var(&self, _name: &str) -> Option<String> {
            None
        }
        fn profile_dir(&self) -> Option<PathBuf> {
            None
        }
        fn installation_dir(&self) -> PathBuf {
            PathBuf::new()
        }
        fn run_id(&self) -> String {
            String::new()
        }
    }

    #[test]
    fn without_a_profile_folder_the_error_is_exit_1_with_the_setup_message() {
        let error = profile_dir(&NoProfile).unwrap_err();
        assert_eq!(error.exit_code, 1);
        assert_eq!(
            error.message,
            "Cannot determine the user profile folder. Set USERPROFILE (or HOME) and run again."
        );
    }

    #[test]
    fn a_redirect_to_a_missing_folder_is_redirect_missing_and_keeps_the_variable() {
        let spec = AgentSpec {
            name: "codex".to_owned(),
            home: ".codex".to_owned(),
            redirect: Some("CODEX_HOME".to_owned()),
        };
        let given = std::env::temp_dir().join("skill-finder-u3-no-such-home-xyz");
        let folder = resolve_redirected(&spec, "CODEX_HOME".to_owned(), given.clone());
        assert_eq!(folder.state, AgentState::RedirectMissing);
        assert_eq!(folder.redirect_variable.as_deref(), Some("CODEX_HOME"));
        assert_eq!(folder.home, given);
        assert_eq!(folder.given_home, None);
    }

    #[test]
    fn one_home_entry_becomes_a_spec_and_a_bad_value_or_name_is_named() {
        let good = toml::Value::String(".claude".to_owned());
        let spec = home_spec("claude", &good).unwrap();
        assert_eq!(
            (spec.name.as_str(), spec.home.as_str()),
            ("claude", ".claude")
        );
        let bad_value = toml::Value::Integer(3);
        assert!(
            home_spec("claude", &bad_value)
                .unwrap_err()
                .starts_with("agents.home.claude must be a relative folder")
        );
        assert!(
            home_spec("Bad", &good)
                .unwrap_err()
                .starts_with("agents.home.Bad is not a valid agent name")
        );
    }

    #[test]
    fn a_home_section_that_is_not_a_table_is_named() {
        let error = home_specs(&toml::Value::Integer(1)).unwrap_err();
        assert!(error.starts_with("agents.home must be a table"));
    }

    #[test]
    fn a_configuration_path_that_is_a_folder_is_an_error_naming_that_path() {
        let dir = scratch("folder-as-config");
        let error = write_seed(&dir).unwrap_err();
        assert!(
            error.starts_with(&format!("Cannot read {}: ", dir.display())),
            "{error}"
        );
    }

    #[test]
    fn a_configuration_file_that_is_not_toml_is_an_error_and_is_not_rewritten() {
        let dir = scratch("broken-toml");
        let path = dir.join("skill-finder.toml");
        fs::write(&path, "[broken\n").unwrap();
        let parse_message = toml::from_str::<toml::Value>("[broken\n")
            .unwrap_err()
            .message()
            .to_owned();
        let error = write_seed(&path).unwrap_err();
        assert_eq!(
            error,
            format!("Cannot parse {}: {parse_message}", path.display())
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "[broken\n");
    }

    #[test]
    fn two_different_discovered_agents_are_both_found_and_none_is_ambiguous() {
        let dir = scratch("two-agents");
        for folder in [".alpha", ".beta"] {
            let skill = dir.join(folder).join("skills").join("one");
            fs::create_dir_all(&skill).unwrap();
            fs::write(
                skill.join("SKILL.md"),
                "---\nname: one\ndescription: d\n---\n",
            )
            .unwrap();
        }
        let (found, ambiguous) = discover(&dir, &[]);
        let names: Vec<&str> = found.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, vec!["alpha", "beta"]);
        assert!(ambiguous.is_empty());
    }

    #[test]
    fn a_redirect_without_a_home_entry_is_a_configuration_error_naming_the_key() {
        let values: toml::Value = toml::from_str("[agents.redirect]\nclaude = \"X\"\n").unwrap();
        assert_eq!(
            configured(&values).unwrap_err(),
            "agents.redirect.claude has no matching key in agents.home. Add the agent to [agents.home]."
        );
    }

    #[test]
    fn a_home_with_backslashes_is_stored_with_forward_slashes() {
        let values: toml::Value = toml::from_str("[agents.home]\nwin = '.win\\sub'\n").unwrap();
        let specs = configured(&values).unwrap();
        assert_eq!(specs[0].home, ".win/sub");
    }

    #[test]
    fn an_empty_configuration_file_receives_only_the_seed() {
        let dir = scratch("empty-config");
        let path = dir.join("skill-finder.toml");
        fs::write(&path, "").unwrap();
        write_seed(&path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), seed_text());
    }

    #[test]
    fn a_file_without_a_final_newline_gets_a_newline_and_a_blank_line_before_the_seed() {
        let dir = scratch("no-final-newline");
        let path = dir.join("skill-finder.toml");
        fs::write(&path, "x = 1").unwrap();
        write_seed(&path).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!("x = 1\n\n{}", seed_text())
        );
    }

    #[test]
    fn a_file_with_a_final_newline_gets_one_blank_line_before_the_seed() {
        let dir = scratch("final-newline");
        let path = dir.join("skill-finder.toml");
        fs::write(&path, "x = 1\n").unwrap();
        write_seed(&path).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!("x = 1\n\n{}", seed_text())
        );
    }
}
