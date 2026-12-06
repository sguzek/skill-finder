//! Finder configuration loading and validation.

use serde_json::Value;
use std::path::{Path, PathBuf};

const DEFAULT_MAX_RESULTS: usize = 5;
const MAX_RESULTS_MESSAGE: &str = "output.max_results_default must be an integer from 1 to 100. Set it to a value in that range in skill-finder.toml or skill-finder.local.toml.";
const LANGUAGE_MESSAGE: &str = "output.language must be a string. Set it to \"auto\" or a language code such as \"en\" in skill-finder.toml or skill-finder.local.toml.";

/// Effective finder configuration.
#[derive(Clone, Debug)]
pub struct Config {
    /// Configured index file, overridden by an explicit --index-path selection.
    pub index_path: Option<PathBuf>,
    /// Absolute path to the skills repository.
    pub root: PathBuf,
    /// Invocation visibility; root-only by default and excluded from embedding identity.
    pub root_only: bool,
    /// Agent scope selected by `--agent` for search; `None` selects global skills only.
    pub agent: Option<String>,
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
            return Err(format!(
                "output.max_results_default is {max_results_default}, but it must be an integer from 1 to 100. Set it to a value in that range in skill-finder.toml or skill-finder.local.toml."
            ));
        }

        Ok(Self {
            index_path: resolved.explicit_index.then(|| resolved.index_path.clone()),
            root: resolved.root.clone(),
            max_results_default,
            root_only: true,
            agent: None,
        })
    }

    /// Return the default index directly inside the selected skills root.
    pub fn default_index_path(&self) -> PathBuf {
        self.root.join("skill-finder.index.sqlite")
    }

    /// Return the application-owned encoder identity.
    pub fn identity(&self) -> Value {
        crate::granite::identity()
    }
}

/// The optional `[output] language` setting; `None` when it is not set.
pub fn output_language(values: &toml::Value) -> Result<Option<String>, String> {
    let Some(root_table) = values.as_table() else {
        return Ok(None);
    };
    let Some(value) = consumed_section(root_table, "output")?.and_then(|table| table.get("language")) else {
        return Ok(None);
    };
    value.as_str().map(|text| Some(text.to_string())).ok_or_else(|| LANGUAGE_MESSAGE.to_string())
}

fn parse_consumed(value: &toml::Value) -> Result<usize, String> {
    let Some(root_table) = value.as_table() else {
        return Err("The configuration root must be a TOML table. Correct skill-finder.toml or skill-finder.local.toml.".into());
    };
    check_skills_table(root_table)?;
    read_max_results(root_table)
}

/// Reject a `skills` setting that is present but not a table.
fn check_skills_table(root_table: &toml::map::Map<String, toml::Value>) -> Result<(), String> {
    if let Some(section) = root_table.get("skills")
        && !section.is_table()
    {
        return Err(
            "skills must be a table. Correct that section in the selected configuration file."
                .into(),
        );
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
        .ok_or_else(|| MAX_RESULTS_MESSAGE.to_string())?;
    usize::try_from(integer).map_err(|_| MAX_RESULTS_MESSAGE.to_string())
}

fn consumed_section<'a>(
    root: &'a toml::map::Map<String, toml::Value>,
    name: &str,
) -> Result<Option<&'a toml::map::Map<String, toml::Value>>, String> {
    let Some(value) = root.get(name) else {
        return Ok(None);
    };
    value.as_table().map(Some).ok_or_else(|| {
        format!("{} must be a table. Correct that section in skill-finder.toml or skill-finder.local.toml.", name)
    })
}
