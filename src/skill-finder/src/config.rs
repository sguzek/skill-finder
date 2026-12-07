//! Finder configuration loading and validation.
//!
//! Turns the raw merged settings (see `settings.rs`, which decides which file and path win)
//! into a typed [`Config`] that the commands use. Its job is to check every value early and
//! give one clear, localized error, so later code can trust the values. All location rules,
//! including the environment and the search for files, live in `settings.rs`.

use crate::i18n::{msg, t};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Result limit used when the configuration does not set `output.max_results_default`.
const DEFAULT_MAX_RESULTS: usize = 5;

/// Effective finder configuration.
#[derive(Clone, Debug)]
pub struct Config {
    /// Configured index file, overridden by an explicit --index-path selection.
    pub index_path: Option<PathBuf>,
    /// Absolute path to the skills repository.
    pub root: PathBuf,
    /// Folder that holds the model folders. Search reads the model there and never creates it.
    pub models_folder: PathBuf,
    /// Invocation visibility; root-only by default. It only filters results and leaves
    /// the embedding of skills unchanged, so it is outside the embedding identity.
    pub root_only: bool,
    /// Agent scope selected by `--agent` for search; `None` selects global skills only.
    pub agent: Option<String>,
    /// Agent names configured in `[agents.home]`, or the default seed when it is absent.
    pub known_agents: Vec<String>,
    /// Default maximum number of results returned by a search.
    pub max_results_default: usize,
}

impl Config {
    /// Load, merge, and validate finder configuration beside the running binary.
    pub fn load(binary: &Path, env_root: Option<&str>) -> Result<Self, String> {
        Self::load_selected(binary, env_root, None)
    }

    /// Load finder configuration with an optional explicitly selected config file.
    pub fn load_selected(
        binary: &Path,
        env_root: Option<&str>,
        config_path: Option<&Path>,
    ) -> Result<Self, String> {
        let resolved = crate::settings::load(binary, env_root, config_path, None)?;
        Self::from_settings(&resolved)
    }

    /// Parse the finder settings selected by the canonical application resolver.
    pub fn from_settings(resolved: &crate::settings::Resolved) -> Result<Self, String> {
        let max_results_default = parse_consumed(&resolved.values)?;
        if !(1..=100).contains(&max_results_default) {
            return Err(t!(
                msg::CONFIG_MAX_RESULTS_OUT_OF_RANGE,
                value = max_results_default
            ));
        }

        Ok(Self {
            index_path: resolved.explicit_index.then(|| resolved.index_path.clone()),
            root: resolved.root.clone(),
            models_folder: resolved.models_folder.clone(),
            max_results_default,
            root_only: true,
            agent: None,
            known_agents: configured_agents(&resolved.values),
        })
    }

    /// Return the default index directly inside the selected skills root.
    pub fn default_index_path(&self) -> PathBuf {
        crate::settings::default_index_in(&self.root)
    }

    /// Return the identity of the built-in model: model name, vector size and preprocessing
    /// version. The index stores it, and a search refuses an index built with another one.
    pub fn identity(&self) -> Value {
        crate::encoder::identity()
    }
}

/// The agent names of `[agents.home]`, or of the default seed when the table is absent.
///
/// A malformed registry gives no names: a search must not fail on a table that only
/// `migrate` reads, and an indexed agent is still accepted by the record check.
pub fn configured_agents(values: &toml::Value) -> Vec<String> {
    crate::migrate::registry::configured(values)
        .map(|specs| specs.into_iter().map(|spec| spec.name).collect())
        .unwrap_or_default()
}

/// The optional `[output] language` setting; `None` when it is not set.
pub fn output_language(values: &toml::Value) -> Result<Option<String>, String> {
    let Some(root_table) = values.as_table() else {
        return Ok(None);
    };
    let Some(value) =
        consumed_section(root_table, "output")?.and_then(|table| table.get("language"))
    else {
        return Ok(None);
    };
    value
        .as_str()
        .map(|text| Some(text.to_string()))
        .ok_or_else(|| t!(msg::CONFIG_LANGUAGE_INVALID))
}

/// Checks the settings this program owns and returns the default result limit.
/// ("Consumed" means the program reads these keys; other tables belong to other commands.)
fn parse_consumed(value: &toml::Value) -> Result<usize, String> {
    let Some(root_table) = value.as_table() else {
        return Err(t!(msg::CONFIG_ROOT_NOT_TABLE));
    };
    check_skills_table(root_table)?;
    read_max_results(root_table)
}

/// Reject a `skills` setting that is present but not a table.
fn check_skills_table(root_table: &toml::map::Map<String, toml::Value>) -> Result<(), String> {
    if let Some(section) = root_table.get("skills")
        && !section.is_table()
    {
        return Err(t!(msg::CONFIG_SKILLS_NOT_TABLE));
    }
    Ok(())
}

/// Read the optional result limit from the output table.
fn read_max_results(root_table: &toml::map::Map<String, toml::Value>) -> Result<usize, String> {
    match consumed_section(root_table, "output")?.and_then(|table| table.get("max_results_default"))
    {
        Some(value) => max_results_value(value),
        None => Ok(DEFAULT_MAX_RESULTS),
    }
}

/// Convert a configured result limit to a non-negative count, or fail with the limit message.
fn max_results_value(value: &toml::Value) -> Result<usize, String> {
    let integer = value
        .as_integer()
        .filter(|number| *number >= 0)
        .ok_or_else(max_results_invalid)?;
    usize::try_from(integer).map_err(|_| max_results_invalid())
}

/// The one message for every kind of bad limit (wrong type, negative, too large for `usize`).
fn max_results_invalid() -> String {
    t!(msg::CONFIG_MAX_RESULTS_INVALID)
}

/// Returns table `name` from the root, `None` when absent, or an error when it is not a table.
fn consumed_section<'a>(
    root: &'a toml::map::Map<String, toml::Value>,
    name: &str,
) -> Result<Option<&'a toml::map::Map<String, toml::Value>>, String> {
    let Some(value) = root.get(name) else {
        return Ok(None);
    };
    value
        .as_table()
        .map(Some)
        .ok_or_else(|| t!(msg::CONFIG_SECTION_NOT_TABLE, name = name))
}
