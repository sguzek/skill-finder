//! Agent registry: default seed, configuration reading, redirects, discovery and resolution.

use super::{MigrateEnv, MigrateError, classify, paths};
use std::fs;
use std::path::{Path, PathBuf};

const NEWLINE: char = '\n';

/// Default seed: (name, home folder relative to the profile, redirect).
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

/// One configured agent.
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

/// An agent resolved to folders.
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

/// The default seed as specs.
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

/// True when the settings define `[agents.home]`.
pub fn has_agents_home(values: &toml::Value) -> bool {
    values
        .get("agents")
        .and_then(|agents| agents.get("home"))
        .is_some_and(toml::Value::is_table)
}

/// True for names matching `[a-z0-9][a-z0-9-]*`.
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    let first = chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    first && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn valid_home(home: &str) -> bool {
    let relative =
        !home.is_empty() && !Path::new(home).is_absolute() && !home.starts_with(['/', '\\']);
    relative && !home.contains(':') && !home.split(['/', '\\']).any(|part| part == "..")
}

/// Agents from `[agents.home]` and `[agents.redirect]`; the seed when `[agents.home]` is absent.
pub fn configured(values: &toml::Value) -> Result<Vec<AgentSpec>, String> {
    let agents = values.get("agents");
    let Some(home) = agents.and_then(|a| a.get("home")) else {
        return redirect_without_home(agents).map_or_else(|| Ok(default_seed()), Err);
    };
    let home = home.as_table().ok_or(
        "agents.home must be a table. Correct that section in the selected configuration file.",
    )?;
    let mut specs = Vec::new();
    for (name, value) in home {
        let text = value.as_str().filter(|text| valid_home(text));
        let text = text.ok_or_else(|| format!("agents.home.{name} must be a relative folder without `..`. Correct that key in the selected configuration file."))?;
        if !valid_name(name) {
            return Err(format!(
                "agents.home.{name} is not a valid agent name. Use lowercase letters, digits and hyphens."
            ));
        }
        specs.push(AgentSpec {
            name: name.clone(),
            home: text.replace('\\', "/"),
            redirect: None,
        });
    }
    apply_redirects(&mut specs, agents.and_then(|a| a.get("redirect")))?;
    Ok(specs)
}

fn redirect_without_home(agents: Option<&toml::Value>) -> Option<String> {
    let redirect = agents?.get("redirect")?.as_table()?;
    let key = redirect.keys().next()?;
    Some(format!(
        "agents.redirect.{key} has no matching key in agents.home. Add the agent to [agents.home]."
    ))
}

fn apply_redirects(specs: &mut [AgentSpec], redirect: Option<&toml::Value>) -> Result<(), String> {
    let Some(redirect) = redirect else {
        return Ok(());
    };
    let table = redirect.as_table().ok_or(
        "agents.redirect must be a table. Correct that section in the selected configuration file.",
    )?;
    for (name, value) in table {
        let text = value.as_str().filter(|text| !text.is_empty());
        let text = text.ok_or_else(|| {
            format!("agents.redirect.{name} must be a nonempty text value. Correct that key.")
        })?;
        let spec = specs.iter_mut().find(|spec| &spec.name == name);
        let spec = spec.ok_or_else(|| format!("agents.redirect.{name} has no matching key in agents.home. Add the agent to [agents.home]."))?;
        spec.redirect = Some(text.to_owned());
    }
    Ok(())
}

/// Effective home for a redirect: `Some` only for a set, nonempty, absolute value.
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

fn resolve_one(spec: &AgentSpec, env: &dyn MigrateEnv) -> Result<AgentFolder, MigrateError> {
    if let Some((variable, given)) = spec
        .redirect
        .as_deref()
        .and_then(|r| redirected_home(r, env))
    {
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
        return Ok(finish(
            spec,
            home,
            Some(variable),
            linked.then_some(given),
            state,
        ));
    }
    let profile = env.profile_dir().ok_or_else(|| {
        MigrateError::new(
            1,
            "Cannot determine the user profile folder. Set USERPROFILE (or HOME) and run again.",
        )
    })?;
    let home = profile.join(&spec.home);
    Ok(finish(spec, home, None, None, AgentState::Found))
}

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

fn readable_state(skill_folder: &Path) -> AgentState {
    match fs::read_dir(skill_folder) {
        Ok(_) => AgentState::Found,
        Err(_) if !skill_folder.exists() => AgentState::Missing,
        Err(error) => AgentState::Unreadable(error.to_string()),
    }
}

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

fn ignored(name: &str) -> bool {
    let lowered = name.to_lowercase();
    IGNORED.iter().any(|item| *item == lowered)
        || [".intellijidea", ".pycharm", ".zsh", ".bash"]
            .iter()
            .any(|prefix| lowered.starts_with(prefix))
}

fn real_dir(path: &Path) -> bool {
    !paths::is_link(path) && fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

/// Agents found in the profile that `[agents.home]` does not list. Reads only.
/// The second value holds names that two folders gave, which neither is used.
pub fn discover(profile: &Path, configured: &[String]) -> (Vec<(String, PathBuf)>, Vec<String>) {
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    for dir in profile_candidates(profile) {
        let folder = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let name = folder.trim_start_matches('.').to_owned();
        if name.is_empty() || configured.contains(&name) || !valid_name(&name) {
            continue;
        }
        if has_valid_skill(&dir) {
            found.push((name, dir.join("skills")));
        }
    }
    found.sort();
    let mut ambiguous: Vec<String> = Vec::new();
    for pair in found.windows(2) {
        if pair[0].0 == pair[1].0 && !ambiguous.contains(&pair[0].0) {
            ambiguous.push(pair[0].0.clone());
        }
    }
    found.retain(|(name, _)| !ambiguous.contains(name));
    (found, ambiguous)
}

fn profile_candidates(profile: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(profile) else {
        return out;
    };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if !name.starts_with('.') || !real_dir(&path) {
            continue;
        }
        if name == ".config" {
            out.extend(config_children(&path));
        } else if !ignored(&name) {
            out.push(path);
        }
    }
    out
}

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

fn discover_for(
    specs: &[AgentSpec],
    env: &dyn MigrateEnv,
    names: &[String],
) -> Result<Vec<(String, PathBuf)>, MigrateError> {
    let configured: Vec<String> = specs.iter().map(|spec| spec.name.clone()).collect();
    let profile = env.profile_dir().ok_or_else(|| {
        MigrateError::new(
            1,
            "Cannot determine the user profile folder. Set USERPROFILE (or HOME) and run again.",
        )
    })?;
    let (found, ambiguous) = discover(&profile, &configured);
    let unknown: Vec<&String> = names
        .iter()
        .filter(|name| !configured.contains(name) && !found.iter().any(|(n, _)| n == *name))
        .collect();
    let Some(first) = unknown.first() else {
        return Ok(found);
    };
    let found_names: Vec<String> = found.iter().map(|(name, _)| name.clone()).collect();
    let mut message = format!(
        "Unknown agent '{first}'. Configured agents: {}. Discovered in this run: {}.",
        join_or_none(&configured),
        join_or_none(&found_names)
    );
    if !ambiguous.is_empty() {
        message.push_str(&format!(
            " Found in two places and not used: {}.",
            ambiguous.join(", ")
        ));
    }
    message.push_str(" Add the agent to [agents.home] in the configuration to use it.");
    Err(MigrateError::new(2, message))
}

fn join_or_none(names: &[String]) -> String {
    if names.is_empty() {
        return "none".to_owned();
    }
    names.join(", ")
}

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
/// A missing file is created; existing text stays unchanged and the seed is appended.
pub fn write_seed(path: &Path) -> Result<(), String> {
    let existing = match fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("Cannot read {}: {error}", path.display())),
    };
    let mut text = existing.clone().unwrap_or_default();
    if existing.is_some() {
        let parsed = toml::from_str::<toml::Value>(&text)
            .map_err(|error| format!("Cannot parse {}: {}", path.display(), error.message()))?;
        if has_agents_home(&parsed) {
            return Ok(());
        }
        if !text.is_empty() && !text.ends_with(NEWLINE) {
            text.push(NEWLINE);
        }
        if !text.is_empty() {
            text.push(NEWLINE);
        }
    }
    text.push_str(&seed_text());
    atomic_write(path, &text)
}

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
        format!("Cannot write {}: {error}", path.display())
    })
}
