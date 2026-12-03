//! Finder configuration loading and validation.

use serde_json::{Value, json};
use std::env;
use std::path::{Path, PathBuf};

const DEFAULT_MODEL: &str = "BAAI/bge-small-en-v1.5";
const DEFAULT_OLLAMA_URL: &str = "http://localhost:11434";
const DEFAULT_MAX_RESULTS: usize = 5;
const MAX_RESULTS_MESSAGE: &str = "output.max_results_default must be an integer from 1 to 100. Set it to a value in that range in skill-finder.toml or skill-finder.local.toml.";

/// Effective finder configuration.
#[derive(Clone, Debug)]
pub struct Config {
    /// Root of the installation containing the running binary.
    pub installation_root: PathBuf,
    /// Configured index file, overridden by an explicit --index-path selection.
    pub index_path: Option<PathBuf>,
    /// Absolute path to the skills repository.
    pub root: PathBuf,
    /// Embedding provider settings.
    pub embedding: EmbeddingConfig,
    /// Invocation visibility; root-only by default and excluded from embedding identity.
    pub root_only: bool,
    /// Agent scope selected by `--agent` for search; `None` selects global skills only.
    pub agent: Option<String>,
    /// Default maximum number of results returned by a search.
    pub max_results_default: usize,
}

/// Settings used to select an embedding provider and model.
#[derive(Clone, Debug)]
pub struct EmbeddingConfig {
    /// Selected provider (`local`, `ollama`, `api`, or `external`).
    pub provider: String,
    /// Embedding model identifier.
    pub model: String,
    /// Ollama endpoint.
    pub ollama_url: String,
    /// Model name required by Ollama.
    pub ollama_model: Option<String>,
    /// Endpoint required by the API provider.
    pub api_url: Option<String>,
    /// Environment variable name holding the API key.
    pub api_key_env: Option<String>,
    /// Extended embedding input and adapter settings.
    pub options: EmbeddingOptions,
}

#[derive(Clone, Debug)]
struct FileConfig {
    embedding: EmbeddingConfig,
    max_results_default: usize,
}

impl Default for FileConfig {
    fn default() -> Self {
        Self {
            embedding: EmbeddingConfig {
                provider: "local".into(),
                model: DEFAULT_MODEL.into(),
                ollama_url: DEFAULT_OLLAMA_URL.into(),
                ollama_model: None,
                api_url: None,
                api_key_env: None,
                options: EmbeddingOptions::default(),
            },
            max_results_default: DEFAULT_MAX_RESULTS,
        }
    }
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
        let file = parse_consumed(&resolved.values)?;
        if !(1..=100).contains(&file.max_results_default) {
            return Err(format!(
                "output.max_results_default is {}, but it must be an integer from 1 to 100. Set it to a value in that range in skill-finder.toml or skill-finder.local.toml.",
                file.max_results_default
            ));
        }

        let config = Self {
            installation_root: resolved.installation_root.clone(),
            index_path: resolved.explicit_index.then(|| resolved.index_path.clone()),
            root: resolved.root.clone(),
            embedding: file.embedding,
            max_results_default: file.max_results_default,
            root_only: true,
            agent: None,
        };
        Ok(config)
    }

    /// Return the default index directly inside the selected skills root.
    pub fn default_index_path(&self) -> PathBuf {
        self.root.join("skill-finder.index.sqlite")
    }

    /// Return stable embedding identity fields for index compatibility checks.
    pub fn identity(&self) -> Value {
        let model = if self.embedding.provider == "ollama" {
            self.embedding
                .ollama_model
                .as_deref()
                .unwrap_or(&self.embedding.model)
        } else {
            &self.embedding.model
        };
        let mut identity = json!({
            "provider": self.embedding.provider,
            "model": model,
            "preprocessing_version": 2
        });
        match self.embedding.provider.as_str() {
            "ollama" => identity["endpoint"] = json!(self.embedding.ollama_url),
            "api" => {
                identity["endpoint"] = json!(self.embedding.api_url.as_deref().unwrap_or_default())
            }
            _ => {}
        }
        self.embedding.options.add_identity(&mut identity, model);
        identity
    }

    /// Check that the selected API credential exists without exposing its value.
    pub fn check_credentials(&self) -> Result<(), String> {
        if self.embedding.provider != "api" {
            return Ok(());
        }
        let Some(name) = self.embedding.api_key_env.as_deref() else {
            return Err("embedding.api_key_env is required for provider api. Set it to the environment variable name containing the API key in skill-finder.toml or skill-finder.local.toml.".into());
        };
        match env::var(name) {
            Ok(value) if !value.is_empty() => Ok(()),
            _ => Err(crate::errors::api_key(name)),
        }
    }
}

fn parse_consumed(value: &toml::Value) -> Result<FileConfig, String> {
    let Some(root_table) = value.as_table() else {
        return Err("The configuration root must be a TOML table. Correct skill-finder.toml or skill-finder.local.toml.".into());
    };
    let mut config = FileConfig::default();
    check_skills_table(root_table)?;
    read_embedding(root_table, &mut config)?;
    read_max_results(root_table, &mut config)?;
    Ok(config)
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

/// Read the provider and API key variable from the `embedding` section, when present.
fn read_embedding(
    root_table: &toml::map::Map<String, toml::Value>,
    config: &mut FileConfig,
) -> Result<(), String> {
    let Some(embedding) = consumed_section(root_table, "embedding")? else {
        return Ok(());
    };
    config.embedding.provider = string_value(
        embedding,
        "provider",
        "embedding.provider",
        &config.embedding.provider,
    )?;
    config.embedding.api_key_env =
        optional_string(embedding, "api_key_env", "embedding.api_key_env")?;
    Ok(())
}

/// Read the result limit from the `output` section, when present.
fn read_max_results(
    root_table: &toml::map::Map<String, toml::Value>,
    config: &mut FileConfig,
) -> Result<(), String> {
    let Some(output) = consumed_section(root_table, "output")? else {
        return Ok(());
    };
    let Some(value) = output.get("max_results_default") else {
        return Ok(());
    };
    config.max_results_default = max_results_value(value)?;
    Ok(())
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

fn string_value(
    table: &toml::map::Map<String, toml::Value>,
    key: &str,
    setting: &str,
    default: &str,
) -> Result<String, String> {
    match table.get(key) {
        None => Ok(default.to_string()),
        Some(toml::Value::String(value)) => Ok(value.clone()),
        Some(_) => Err(format!(
            "{setting} must be a string. Correct that setting in skill-finder.toml or skill-finder.local.toml."
        )),
    }
}

fn optional_string(
    table: &toml::map::Map<String, toml::Value>,
    key: &str,
    setting: &str,
) -> Result<Option<String>, String> {
    match table.get(key) {
        None => Ok(None),
        Some(toml::Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(format!(
            "{setting} must be a string. Correct that setting in skill-finder.toml or skill-finder.local.toml."
        )),
    }
}

/// Return true when a parameter map uses a field reserved for the request itself.
fn has_reserved_key(parameters: &std::collections::BTreeMap<String, Value>) -> bool {
    parameters.keys().any(|key| {
        matches!(
            key.as_str(),
            "model" | "input" | "dimensions" | "encoding_format"
        )
    })
}

fn normalize_model(value: &str) -> String {
    if value.eq_ignore_ascii_case("BAAI/bge-small-en-v1.5") {
        return "bgesmallenv15q".to_owned();
    }
    value
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Input preparation, provider batching, and external adapter settings.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(default)]
pub struct EmbeddingOptions {
    /// Requested/expected output dimension; absent uses the encoder default.
    pub dimensions: Option<usize>,
    /// Explicit query prefix; absent selects the model default.
    pub query_prefix: Option<String>,
    /// Prefix included in each stored document embedding input.
    pub document_prefix: String,
    /// Provider parameters for document embedding.
    pub document_parameters: std::collections::BTreeMap<String, Value>,
    /// Provider parameters for query embedding.
    pub query_parameters: std::collections::BTreeMap<String, Value>,
    /// Maximum changed documents in one provider request.
    pub batch_size: usize,
    /// Executable used by the indexer's batch CLI provider.
    pub cli_program: Option<String>,
    /// Literal arguments supplied without a shell.
    pub cli_args: Vec<String>,
    /// Maximum lifetime of a batch CLI process, in seconds.
    pub cli_timeout_seconds: u64,
}

impl Default for EmbeddingOptions {
    fn default() -> Self {
        Self {
            dimensions: None,
            query_prefix: None,
            document_prefix: String::new(),
            document_parameters: Default::default(),
            query_parameters: Default::default(),
            batch_size: 32,
            cli_program: None,
            cli_args: Vec::new(),
            cli_timeout_seconds: 120,
        }
    }
}

impl EmbeddingOptions {
    /// Return the configured query prefix or the selected model's default.
    pub fn effective_query_prefix<'a>(&'a self, model: &str) -> &'a str {
        if let Some(prefix) = &self.query_prefix {
            return prefix;
        }
        let selected = normalize_model(model);
        if matches!(
            selected.as_str(),
            "bgesmallenv15q" | "bgesmallenv15" | "qdrantbgesmallenv15onnxq" | "xenovabgesmallenv15"
        ) {
            return "Represent this sentence for searching relevant passages: ";
        }
        ""
    }

    /// Add vector-affecting preparation options to a publication identity.
    pub fn add_identity(&self, identity: &mut Value, model: &str) {
        self.add_prefix_identity(identity, model);
        self.add_parameter_identity(identity);
    }

    /// Add the query and document prefixes to a publication identity when they are set.
    fn add_prefix_identity(&self, identity: &mut Value, model: &str) {
        let query_prefix = self.effective_query_prefix(model);
        if !query_prefix.is_empty() {
            identity["query_prefix"] = json!(query_prefix);
        }
        if !self.document_prefix.is_empty() {
            identity["document_prefix"] = json!(self.document_prefix);
        }
    }

    /// Add the dimension and provider parameters to a publication identity when they are set.
    fn add_parameter_identity(&self, identity: &mut Value) {
        if let Some(dimensions) = self.dimensions {
            identity["dimensions"] = json!(dimensions);
        }
        if !self.document_parameters.is_empty() {
            identity["document_parameters"] = json!(self.document_parameters);
        }
        if !self.query_parameters.is_empty() {
            identity["query_parameters"] = json!(self.query_parameters);
        }
    }

    /// Reject invalid limits and parameters that replace the embedding contract.
    pub fn validate(&self) -> Result<(), String> {
        if !self.has_valid_limits() {
            return Err("Embedding dimensions, batch_size, or cli_timeout_seconds are invalid. Use positive dimensions, batch_size from 1 to 256, and a positive timeout in skill-finder.toml.".into());
        }
        for parameters in [&self.document_parameters, &self.query_parameters] {
            if has_reserved_key(parameters) {
                return Err("Embedding parameters replace a reserved request field. Remove model, input, dimensions, and encoding_format from document_parameters and query_parameters.".into());
            }
        }
        Ok(())
    }

    /// Return true when dimensions, batch size and timeout are within their limits.
    fn has_valid_limits(&self) -> bool {
        self.dimensions != Some(0)
            && (1..=256).contains(&self.batch_size)
            && self.cli_timeout_seconds != 0
    }
}

impl EmbeddingConfig {
    /// Return the encoder model, independent of the consuming agent's language model.
    pub fn model_name(&self) -> &str {
        if self.provider == "ollama" {
            self.ollama_model.as_deref().unwrap_or(&self.model)
        } else {
            &self.model
        }
    }

    /// Prepare normalized query prose for the selected embedding model.
    pub fn query_input(&self, normalized: &str) -> String {
        format!(
            "{}{}",
            self.options.effective_query_prefix(self.model_name()),
            normalized
        )
    }
}

impl Config {
    /// Derive the exact automatic query encoder from a validated snapshot.
    pub fn for_snapshot(&self, snapshot: &crate::snapshot::Snapshot) -> Result<Self, String> {
        let identity = &snapshot.embedding_parameters;
        let mut selected = self.clone();
        let options = EmbeddingOptions {
            dimensions: identity
                .get("dimensions")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                .or_else(|| {
                    snapshot
                        .records
                        .first()
                        .map(|record| record.embedding.len())
                }),
            query_prefix: Some(
                identity
                    .get("query_prefix")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
            ),
            document_prefix: identity
                .get("document_prefix")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            document_parameters: serde_json::from_value(
                identity
                    .get("document_parameters")
                    .cloned()
                    .unwrap_or_else(|| json!({})),
            )
            .map_err(|_| index_settings_error())?,
            query_parameters: serde_json::from_value(
                identity
                    .get("query_parameters")
                    .cloned()
                    .unwrap_or_else(|| json!({})),
            )
            .map_err(|_| index_settings_error())?,
            ..EmbeddingOptions::default()
        };
        options.validate()?;
        let model = identity["model"].as_str().unwrap_or_default().to_owned();
        let endpoint = identity
            .get("endpoint")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        selected.embedding = EmbeddingConfig {
            provider: identity["provider"].as_str().unwrap_or_default().to_owned(),
            model: model.clone(),
            ollama_model: Some(model),
            ollama_url: endpoint.clone(),
            api_url: Some(endpoint),
            api_key_env: self.embedding.api_key_env.clone(),
            options,
        };
        Ok(selected)
    }
}

fn index_settings_error() -> String {
    "The selected index has invalid embedding parameters. Rebuild it with a compatible skill-finder binary by running `skill-finder rebuild`.".into()
}
