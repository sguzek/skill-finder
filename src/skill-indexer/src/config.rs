//! Configuration loading and validation for the skill indexer.

use globset::Glob;
use serde::Deserialize;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

const DEFAULT_EXCLUDES: &[&str] = &[
    "**/.archive/**",
    "**/.system/**",
    "**/.git/**",
    "**/.obsidian/**",
    "**/.index/**",
];

/// Effective discovery and embedding settings.
#[derive(Clone, Debug)]
pub struct Config {
    /// Selected self-contained index file; absent uses the repository default.
    pub output: Option<PathBuf>,
    /// Skills repository and discovery settings.
    pub skills: SkillsConfig,
    /// Embedding provider settings.
    pub embedding: EmbeddingConfig,
    /// Whether `skills.root` came from the documented binary-relative fallback.
    pub inferred_root: bool,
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

/// Settings for the selected embedding provider.
#[derive(Clone, Debug)]
pub struct EmbeddingConfig {
    /// Selected provider (`local`, `ollama`, `api`, or `cli`).
    pub provider: String,
    /// Embedding model identifier.
    pub model: String,
    /// Ollama endpoint.
    pub ollama_url: String,
    /// Model name required by the Ollama provider.
    pub ollama_model: Option<String>,
    /// Endpoint required by the API provider.
    pub api_url: Option<String>,
    /// Environment variable name holding the API key.
    pub api_key_env: Option<String>,
    /// Extended embedding input and adapter settings.
    pub options: EmbeddingOptions,
}

/// Explicit command-line values that supersede file and environment settings.
#[derive(Clone, Debug, Default)]
pub struct Overrides {
    /// Invocation-only index output file.
    pub output: Option<PathBuf>,
    /// Highest-priority skills root.
    pub skills_root: Option<PathBuf>,
    /// Highest-priority discovery depth.
    pub discovery_depth: Option<usize>,
    /// Additional exclusion globs.
    pub exclude_paths: Vec<String>,
    /// Invocation-only local model selector.
    pub model: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct FileConfig {
    skills: FileSkills,
    embedding: FileEmbedding,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
struct FileSkills {
    root: String,
    discovery_depth: usize,
    exclude_paths: Vec<String>,
    include_dirs: Vec<String>,
}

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

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
struct FileEmbedding {
    provider: String,
    model: String,
    ollama_url: String,
    ollama_model: Option<String>,
    api_url: Option<String>,
    api_key_env: Option<String>,
    #[serde(flatten)]
    options: EmbeddingOptions,
}

impl Default for FileEmbedding {
    fn default() -> Self {
        Self {
            provider: "local".into(),
            model: "BAAI/bge-small-en-v1.5".into(),
            ollama_url: "http://localhost:11434".into(),
            ollama_model: None,
            api_url: None,
            api_key_env: None,
            options: EmbeddingOptions::default(),
        }
    }
}

impl Config {
    /// Load, combine, and validate configuration sources for the running binary.
    pub fn load(
        binary: &Path,
        env_root: Option<&str>,
        overrides: &Overrides,
    ) -> Result<Self, String> {
        let binary_dir = binary.parent().ok_or_else(|| "Cannot determine the configuration folder from the binary path. Check the executable path and run the indexer again.".to_string())?;
        let main_path = binary_dir.join("skill-indexer.toml");
        let local_path = binary_dir.join("skill-indexer.local.toml");
        let mut merged = toml::Value::Table(toml::map::Map::new());
        for path in [&main_path, &local_path] {
            if path.exists() {
                let contents = fs::read_to_string(path).map_err(|_| format!("The configuration file {} cannot be read. Check file permissions and encoding, or rename the file to start with defaults.", path.display()))?;
                let parsed = toml::from_str::<toml::Value>(&contents).map_err(|error| {
                    let (line, column) = error.span().map(|span| {
                        let before = &contents[..span.start.min(contents.len())];
                        let line = before.bytes().filter(|byte| *byte == b'\n').count() + 1;
                        let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
                        (line, column)
                    }).unwrap_or((1, 1));
                    format!("The configuration file {} cannot be read: {} at line {}, column {}. Fix that line, or rename the file to start with defaults.", path.display(), error.message(), line, column)
                })?;
                merge(&mut merged, parsed);
            }
        }
        validate_file_value(&merged)?;
        let mut file: FileConfig = merged.try_into().map_err(|_| "The configuration contains an invalid setting or value. Check the skills and embedding settings in skill-indexer.toml and skill-indexer.local.toml.".to_string())?;
        let mut inferred_root = false;
        if let Some(root) = env_root.filter(|root| !root.is_empty()) {
            file.skills.root = root.to_string();
        }
        if let Some(root) = &overrides.skills_root {
            file.skills.root = root.to_string_lossy().into_owned();
        }
        if file.skills.root.is_empty() {
            let inferred = binary_dir.parent().ok_or_else(|| "Cannot infer the skills folder from the binary location. Set skills.root in skill-indexer.toml or set SKILLS_ROOT.".to_string())?;
            file.skills.root = inferred.to_string_lossy().into_owned();
            inferred_root = true;
        }
        if let Some(depth) = overrides.discovery_depth {
            file.skills.discovery_depth = depth;
        }
        if !file.skills.root.is_empty() {
            validate_root(Path::new(&file.skills.root), inferred_root)?;
        }
        for pattern in &file.skills.exclude_paths {
            validate_pattern("skills.exclude_paths", pattern)?;
        }
        for pattern in &file.skills.include_dirs {
            validate_pattern("skills.include_dirs", pattern)?;
        }
        if file.skills.exclude_paths.is_empty() {
            file.skills.exclude_paths = DEFAULT_EXCLUDES
                .iter()
                .map(|pattern| (*pattern).to_string())
                .collect();
        }
        for pattern in &overrides.exclude_paths {
            validate_pattern("--exclude-path", pattern)?;
        }
        file.skills
            .exclude_paths
            .extend(overrides.exclude_paths.iter().cloned());
        file.embedding.options.validate()?;
        if let Some(model) = &overrides.model {
            file.embedding.provider = "local".into();
            file.embedding.model = model.clone();
        } else {
            let managed = if file.embedding.provider == "local" {
                crate::managed_model::folder(Path::new(&file.skills.root), &file.embedding.model)?
            } else {
                PathBuf::new()
            };
            if file.embedding.provider == "local" && managed.join("model-bundle.json").exists() {
                let meta = crate::managed_model::descriptor(&managed)?;
                if meta.identity != file.embedding.model {
                    return Err("Managed model identity does not match its descriptor. Reimport the model with --rebuild.".into());
                }
                if file.embedding.options.query_prefix.is_none() {
                    file.embedding.options.query_prefix = Some(meta.query_prefix);
                }
            } else {
                validate_provider(&file.embedding)?;
            }
        }
        Ok(Self {
            output: overrides
                .output
                .as_ref()
                .map(std::path::absolute)
                .transpose()
                .map_err(|_| {
                    "Cannot resolve --output. Supply an accessible index file path.".to_owned()
                })?,
            skills: SkillsConfig {
                root: PathBuf::from(file.skills.root),
                discovery_depth: file.skills.discovery_depth,
                exclude_paths: file.skills.exclude_paths,
                include_dirs: file.skills.include_dirs,
            },
            embedding: EmbeddingConfig {
                provider: file.embedding.provider,
                model: file.embedding.model,
                ollama_url: file.embedding.ollama_url,
                ollama_model: file.embedding.ollama_model,
                api_url: file.embedding.api_url,
                api_key_env: file.embedding.api_key_env,
                options: file.embedding.options,
            },
            inferred_root,
        })
    }

    /// Return stable embedding identity fields for index compatibility checks.
    pub fn identity(&self) -> Value {
        let mut identity = json!({"provider": self.embedding.provider, "model": provider_model(&self.embedding), "preprocessing_version": 1});
        match self.embedding.provider.as_str() {
            "ollama" => identity["endpoint"] = json!(self.embedding.ollama_url),
            "api" => {
                identity["endpoint"] = json!(self.embedding.api_url.as_deref().unwrap_or_default())
            }
            _ => {}
        }
        self.embedding
            .options
            .add_identity(&mut identity, provider_model(&self.embedding));
        identity
    }
}

fn provider_model(config: &EmbeddingConfig) -> &str {
    if config.provider == "ollama" {
        config.ollama_model.as_deref().unwrap_or(&config.model)
    } else {
        &config.model
    }
}

fn validate_root(root: &Path, inferred: bool) -> Result<(), String> {
    if !root.is_absolute() {
        return Err(format!(
            "skills.root must be an absolute path, but {} is relative. Set skills.root or SKILLS_ROOT to an absolute folder path.",
            root.display()
        ));
    }
    if !root.is_dir() {
        let action = if inferred {
            "Set skills.root in skill-indexer.toml or set the SKILLS_ROOT environment variable."
        } else {
            "Check the configured path and ensure it is an accessible folder."
        };
        return Err(format!(
            "Cannot find the skills folder: {} does not exist or cannot be read. {}",
            root.display(),
            action
        ));
    }
    fs::read_dir(root).map_err(|_| format!("Cannot read the skills folder {}. Check folder permissions or set skills.root to an accessible folder.", root.display()))?;
    Ok(())
}

fn validate_pattern(setting: &str, pattern: &str) -> Result<(), String> {
    let components = pattern.split(['/', '\\']);
    let is_include = setting == "skills.include_dirs";
    if pattern.starts_with('/')
        || pattern.starts_with('\\')
        || pattern.as_bytes().get(1) == Some(&b':')
        || (is_include && pattern.contains(".."))
        || (!is_include && components.into_iter().any(|part| part == ".."))
    {
        return Err(format!(
            "{} contains an unsafe path glob {:?}. Remove absolute paths and parent-directory components.",
            setting, pattern
        ));
    }
    Glob::new(pattern).map_err(|_| {
        format!(
            "{} contains an invalid glob pattern. Correct the pattern syntax in the configuration.",
            setting
        )
    })?;
    Ok(())
}

fn validate_provider(config: &FileEmbedding) -> Result<(), String> {
    match config.provider.as_str() {
        "local" if config.model.trim().is_empty() => Err("embedding.model must not be empty for provider local. Set it to a supported fastembed model name.".into()),
        "local" if !fastembed::TextEmbedding::list_supported_models().iter().any(|info| {
            let selected = normalize_model(&config.model);
            normalize_model(&format!("{:?}", info.model)) == selected || normalize_model(&info.model_code) == selected
        }) => Err(format!("embedding.model value {:?} is not supported by fastembed. Set it to a supported model identifier.", config.model)),
        "local" => Ok(()),
        "ollama" if config.ollama_url.trim().is_empty() => Err("embedding.ollama_url must not be empty for provider ollama. Set it to the Ollama endpoint URL.".into()),
        "ollama" if config.ollama_model.as_deref().is_some_and(|model| !model.trim().is_empty()) => Ok(()),
        "ollama" => Err("embedding.ollama_model is required for provider ollama. Set it to an available Ollama model name.".into()),
        "cli" if config.options.cli_program.as_deref().is_some_and(|value| !value.trim().is_empty()) => Ok(()),
        "cli" => Err("embedding.cli_program is required for provider cli. Set it to an embedding adapter executable in skill-indexer.toml.".into()),
        "api" if config.api_url.as_deref().is_none_or(|url| url.trim().is_empty()) => Err("embedding.api_url is required for provider api. Set it to the embedding endpoint URL.".into()),
        "api" if config.api_key_env.as_deref().is_none_or(|name| name.trim().is_empty()) => Err("embedding.api_key_env is required for provider api. Set it to the environment variable name containing the API key.".into()),
        "api" => Ok(()),
        _ => Err(format!("embedding.provider has unsupported value {:?}. Set it to local, ollama, api, or cli.", config.provider)),
    }
}

fn normalize_model(value: &str) -> String {
    if value.eq_ignore_ascii_case("BAAI/bge-small-en-v1.5") {
        return "bgesmallenv15q".to_owned();
    }
    value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn validate_file_value(value: &toml::Value) -> Result<(), String> {
    let Some(table) = value.as_table() else {
        return Err("The configuration root must be a TOML table. Correct skill-indexer.toml or skill-indexer.local.toml.".into());
    };
    for (section_name, string_fields, list_fields) in [
        (
            "skills",
            &["root"][..],
            &["exclude_paths", "include_dirs"][..],
        ),
        (
            "embedding",
            &[
                "provider",
                "model",
                "ollama_url",
                "ollama_model",
                "api_url",
                "api_key_env",
            ][..],
            &[][..],
        ),
    ] {
        let Some(section) = table.get(section_name) else {
            continue;
        };
        let Some(section) = section.as_table() else {
            return Err(format!(
                "{} must be a table. Correct that section in skill-indexer.toml or skill-indexer.local.toml.",
                section_name
            ));
        };
        for name in string_fields {
            if section.get(*name).is_some_and(|field| !field.is_str()) {
                return Err(format!(
                    "{}.{} must be a string. Correct that setting in skill-indexer.toml or skill-indexer.local.toml.",
                    section_name, name
                ));
            }
        }
        for name in list_fields {
            if section.get(*name).is_some_and(|field| {
                !field
                    .as_array()
                    .is_some_and(|items| items.iter().all(toml::Value::is_str))
            }) {
                return Err(format!(
                    "{}.{} must be an array of strings. Correct that setting in skill-indexer.toml or skill-indexer.local.toml.",
                    section_name, name
                ));
            }
        }
    }
    if let Some(skills) = table.get("skills").and_then(toml::Value::as_table)
        && skills
            .get("discovery_depth")
            .is_some_and(|depth| !depth.as_integer().is_some_and(|depth| depth >= 0))
    {
        return Err("skills.discovery_depth must be a nonnegative integer. Set it to 0 for unlimited depth or a positive level.".into());
    }
    Ok(())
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
        let query_prefix = self.effective_query_prefix(model);
        if !query_prefix.is_empty() {
            identity["query_prefix"] = json!(query_prefix);
        }
        if !self.document_prefix.is_empty() {
            identity["document_prefix"] = json!(self.document_prefix);
        }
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
        if self.dimensions == Some(0)
            || !(1..=256).contains(&self.batch_size)
            || self.cli_timeout_seconds == 0
        {
            return Err("Embedding dimensions, batch_size, or cli_timeout_seconds are invalid. Use positive dimensions, batch_size from 1 to 256, and a positive timeout in skill-indexer.toml.".into());
        }
        for parameters in [&self.document_parameters, &self.query_parameters] {
            if parameters.keys().any(|key| {
                matches!(
                    key.as_str(),
                    "model" | "input" | "dimensions" | "encoding_format"
                )
            }) {
                return Err("Embedding parameters replace a reserved request field. Remove model, input, dimensions, and encoding_format from document_parameters and query_parameters.".into());
            }
        }
        Ok(())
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
    /// Absolute target file, independent of the shared model cache location.
    pub fn index_path(&self) -> PathBuf {
        self.output
            .clone()
            .unwrap_or_else(|| self.skills.root.join(".index/data/index.json"))
    }
}
