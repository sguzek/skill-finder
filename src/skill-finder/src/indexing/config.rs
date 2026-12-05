//! Configuration loading and validation for the skill indexer.

use globset::Glob;
use serde::Deserialize;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

/// Canonical identity of the application-owned quantized local build encoder.
pub const LOCAL_MODEL: &str = "BAAI/bge-small-en-v1.5";
/// Output size of the application-owned local build encoder.
pub const LOCAL_DIMENSIONS: usize = 384;
/// Query preparation used by the application-owned local build encoder.
pub const LOCAL_QUERY_PREFIX: &str = "Represent this sentence for searching relevant passages: ";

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
    /// Root of the installed application, inferred from the running binary.
    pub installation_root: PathBuf,
    /// Explicit or frozen index file; absent uses the selected skills root default.
    pub output: Option<PathBuf>,
    /// Invocation-only human description for the published index.
    pub description: Option<String>,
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

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct FileConfig {
    index: FileIndex,
    skills: FileSkills,
    embedding: FileEmbedding,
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
            model: LOCAL_MODEL.into(),
            ollama_url: "http://localhost:11434".into(),
            ollama_model: None,
            api_url: None,
            api_key_env: None,
            options: EmbeddingOptions::default(),
        }
    }
}

impl Config {
    /// Load shared settings and apply legacy indexer-only command overrides.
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
    pub fn from_settings(
        resolved: &crate::settings::Resolved,
        overrides: &Overrides,
    ) -> Result<Self, String> {
        Self::parse_settings(resolved, overrides, true)
    }

    /// Resolve paths and defaults for inspection without validating unused build settings.
    pub fn for_inspection(resolved: &crate::settings::Resolved) -> Result<Self, String> {
        Self::parse_settings(resolved, &Overrides::default(), false)
    }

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
        fill_default_excludes(&mut file.skills);
        let index_path = resolved.index_path.clone();
        add_generated_exclusions(&mut file.skills.exclude_paths, resolved, &root, &index_path);
        Ok(Self {
            installation_root: resolved.installation_root.clone(),
            output: writes_explicit_index(resolved, overrides, &root).then_some(index_path),
            description: overrides.description.clone(),
            skills: SkillsConfig {
                root,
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
            inferred_root: is_inferred_root(resolved, overrides),
        })
    }

    /// Return stable embedding identity fields for index compatibility checks.
    pub fn identity(&self) -> Value {
        let mut identity = json!({"provider": self.embedding.provider, "model": provider_model(&self.embedding), "preprocessing_version": 2});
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
/// Applies a command-line discovery depth, which replaces the configured depth.
fn apply_depth_override(skills: &mut FileSkills, overrides: &Overrides) {
    if let Some(depth) = overrides.discovery_depth {
        skills.discovery_depth = depth;
    }
}

/// True when the index goes to an explicit path, or when a changed command-line root moves it.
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
    validate_local_types(&resolved.values)?;
    validate_file_value(&resolved.values)?;
    resolved.values.clone().try_into().map_err(|_| "The configuration contains an invalid setting or value. Check the skills and embedding settings in the selected configuration files.".to_string())
}

/// Resolves the skills root; a command-line root is always checked, and the configured root is checked when building.
fn resolve_root(
    resolved: &crate::settings::Resolved,
    overrides: &Overrides,
    build: bool,
) -> Result<PathBuf, String> {
    if let Some(source_override) = &overrides.skills_root {
        let root = std::path::absolute(source_override).map_err(|_| "Cannot resolve --skills-root from the invocation directory. Supply an accessible skills folder path.".to_string())?;
        validate_root(&root)?;
        return Ok(root);
    }
    let root = resolved.root.clone();
    if build {
        validate_root(&root)?;
    }
    Ok(root)
}

/// Checks the settings that only a build uses, then applies the build defaults and command-line exclusions.
fn validate_build_settings(file: &mut FileConfig, overrides: &Overrides) -> Result<(), String> {
    validate_patterns("skills.exclude_paths", &file.skills.exclude_paths)?;
    validate_patterns("skills.include_dirs", &file.skills.include_dirs)?;
    fill_default_excludes(&mut file.skills);
    validate_patterns("--exclude-path", &overrides.exclude_paths)?;
    file.skills
        .exclude_paths
        .extend(overrides.exclude_paths.iter().cloned());
    validate_provider(&file.embedding)?;
    file.embedding.options.validate()?;
    if file.embedding.provider == "local" {
        file.embedding.model = LOCAL_MODEL.into();
        file.embedding.options.dimensions = Some(LOCAL_DIMENSIONS);
        file.embedding.options.query_prefix = Some(LOCAL_QUERY_PREFIX.into());
    }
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

/// Adds the exclusions for the model folders, the executable folder, and the index and its state folder.
fn add_generated_exclusions(
    excludes: &mut Vec<String>,
    resolved: &crate::settings::Resolved,
    root: &Path,
    index_path: &Path,
) {
    for path in [
        resolved.binary_dir.clone(),
        resolved.installation_root.join("models"),
        index_path.parent().unwrap_or(Path::new(".")).join("models"),
    ] {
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

fn provider_model(config: &EmbeddingConfig) -> &str {
    if config.provider == "ollama" {
        config.ollama_model.as_deref().unwrap_or(&config.model)
    } else {
        &config.model
    }
}

fn validate_root(root: &Path) -> Result<(), String> {
    if !root.is_absolute() {
        return Err(format!(
            "skills.root must be an absolute path, but {} is relative. Set skills.root or SKILL_ROOT to an absolute folder path.",
            root.display()
        ));
    }
    let missing = format!(
        "Cannot find the skills folder: {} does not exist or cannot be read. Set skills.root in the selected configuration file, or set the SKILL_ROOT environment variable.",
        root.display()
    );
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

/// Include patterns may not contain `..` anywhere; other patterns may not use `..` as a path component.
fn escapes_root(setting: &str, pattern: &str) -> bool {
    if setting == "skills.include_dirs" {
        return pattern.contains("..");
    }
    pattern.split(['/', '\\']).any(|part| part == "..")
}

/// The message for a pattern that is absolute or climbs out of the root.
fn unsafe_pattern_error(setting: &str, pattern: &str) -> String {
    format!(
        "{} contains an unsafe path glob {:?}. Remove absolute paths and parent-directory components.",
        setting, pattern
    )
}

/// Checks that a glob pattern parses.
fn check_glob_syntax(setting: &str, pattern: &str) -> Result<(), String> {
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
        "local" => validate_local_encoder(&config.model, &config.options),
        "ollama" => validate_ollama(config),
        "cli" => validate_cli(config),
        "api" => validate_api(config),
        _ => Err(format!(
            "embedding.provider has unsupported value {:?}. Set it to local, ollama, api, or cli.",
            config.provider
        )),
    }
}

/// Ollama needs a non-blank endpoint and a non-blank model name.
fn validate_ollama(config: &FileEmbedding) -> Result<(), String> {
    if config.ollama_url.trim().is_empty() {
        return Err("embedding.ollama_url must not be empty for provider ollama. Set it to the Ollama endpoint URL.".into());
    }
    if config
        .ollama_model
        .as_deref()
        .is_some_and(|model| !model.trim().is_empty())
    {
        return Ok(());
    }
    Err("embedding.ollama_model is required for provider ollama. Set it to an available Ollama model name.".into())
}

/// The CLI provider needs a non-blank adapter program.
fn validate_cli(config: &FileEmbedding) -> Result<(), String> {
    if config
        .options
        .cli_program
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty())
    {
        return Ok(());
    }
    Err("embedding.cli_program is required for provider cli. Set it to an embedding adapter executable in skill-finder.toml.".into())
}

/// The API provider needs a non-blank endpoint and a non-blank credential name.
fn validate_api(config: &FileEmbedding) -> Result<(), String> {
    if config
        .api_url
        .as_deref()
        .is_none_or(|url| url.trim().is_empty())
    {
        return Err(
            "embedding.api_url is required for provider api. Set it to the embedding endpoint URL."
                .into(),
        );
    }
    if config
        .api_key_env
        .as_deref()
        .is_none_or(|name| name.trim().is_empty())
    {
        return Err("embedding.api_key_env is required for provider api. Set it to the environment variable name containing the API key.".into());
    }
    Ok(())
}

/// Reject local build selectors before any cache access, acquisition or writer locking.
pub fn validate_local_encoder(model: &str, options: &EmbeddingOptions) -> Result<(), String> {
    if crate::indexing::embed::resolve_model(model)
        != Some(fastembed::EmbeddingModel::BGESmallENV15Q)
    {
        return Err(local_setting_error("model"));
    }
    if options
        .dimensions
        .is_some_and(|size| size != LOCAL_DIMENSIONS)
    {
        return Err(local_setting_error("dimensions"));
    }
    validate_local_preparation(options)
}

fn validate_local_preparation(options: &EmbeddingOptions) -> Result<(), String> {
    for (setting, incompatible) in [
        (
            "query_prefix",
            options
                .query_prefix
                .as_deref()
                .is_some_and(|prefix| prefix != LOCAL_QUERY_PREFIX),
        ),
        ("document_prefix", !options.document_prefix.is_empty()),
        (
            "document_parameters",
            !options.document_parameters.is_empty(),
        ),
        ("query_parameters", !options.query_parameters.is_empty()),
    ] {
        if incompatible {
            return Err(local_setting_error(setting));
        }
    }
    Ok(())
}

fn local_setting_error(setting: &str) -> String {
    format!(
        "embedding.{setting} is incompatible with the application-owned local encoder {LOCAL_MODEL}. Remove embedding.{setting} from the selected configuration and run skill-finder build or skill-finder rebuild."
    )
}

fn validate_local_types(value: &toml::Value) -> Result<(), String> {
    let Some(embedding) = value.get("embedding").and_then(toml::Value::as_table) else {
        return Ok(());
    };
    if embedding
        .get("provider")
        .and_then(toml::Value::as_str)
        .unwrap_or("local")
        != "local"
    {
        return Ok(());
    }
    for (setting, valid_type) in [
        ("model", toml::Value::is_str as fn(&toml::Value) -> bool),
        ("dimensions", |value| {
            value.as_integer().is_some_and(|size| size > 0)
        }),
        ("query_prefix", toml::Value::is_str),
        ("document_prefix", toml::Value::is_str),
        ("document_parameters", toml::Value::is_table),
        ("query_parameters", toml::Value::is_table),
    ] {
        if embedding
            .get(setting)
            .is_some_and(|value| !valid_type(value))
        {
            return Err(local_setting_error(setting));
        }
    }
    Ok(())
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
        return Err("The configuration root must be a TOML table. Correct skill-finder.toml or skill-finder.local.toml.".into());
    };
    for (section_name, string_fields, list_fields) in [
        ("index", &["path"][..], &[][..]),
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
        validate_section(table, section_name, string_fields, list_fields)?;
    }
    check_discovery_depth(table)
}

/// Checks one section: it must be a table, its text settings must be strings, and its list settings must be string arrays.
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
        return Err(format!(
            "{} must be a table. Correct that section in skill-finder.toml or skill-finder.local.toml.",
            section_name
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
        return Err(format!(
            "{}.{} must be a string. Correct that setting in skill-finder.toml or skill-finder.local.toml.",
            section_name, name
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
        return Err(format!(
            "{}.{} must be an array of strings. Correct that setting in skill-finder.toml or skill-finder.local.toml.",
            section_name, name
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
        return Err("skills.discovery_depth must be a nonnegative integer. Set it to 0 for unlimited depth or a positive level.".into());
    }
    Ok(())
}

/// True when a value is an integer that is zero or positive.
fn is_valid_depth(value: &toml::Value) -> bool {
    value.as_integer().is_some_and(|depth| depth >= 0)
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
            return LOCAL_QUERY_PREFIX;
        }
        ""
    }

    /// Add vector-affecting preparation options to a publication identity.
    pub fn add_identity(&self, identity: &mut Value, model: &str) {
        self.add_prefix_identity(identity, model);
        self.add_option_identity(identity);
    }

    /// Record the query and document prefixes that change stored vectors.
    fn add_prefix_identity(&self, identity: &mut Value, model: &str) {
        let query_prefix = self.effective_query_prefix(model);
        if !query_prefix.is_empty() {
            identity["query_prefix"] = json!(query_prefix);
        }
        if !self.document_prefix.is_empty() {
            identity["document_prefix"] = json!(self.document_prefix);
        }
    }

    /// Record the dimension and parameter settings that change stored vectors.
    fn add_option_identity(&self, identity: &mut Value) {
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
        self.check_limits()?;
        self.check_reserved_parameters()
    }

    /// Rejects a zero dimension, a batch size outside 1 to 256, or a zero timeout.
    fn check_limits(&self) -> Result<(), String> {
        if self.dimensions == Some(0)
            || !(1..=256).contains(&self.batch_size)
            || self.cli_timeout_seconds == 0
        {
            return Err("Embedding dimensions, batch_size, or cli_timeout_seconds are invalid. Use positive dimensions, batch_size from 1 to 256, and a positive timeout in skill-finder.toml.".into());
        }
        Ok(())
    }

    /// Rejects a document or query parameter whose key is a reserved request field.
    fn check_reserved_parameters(&self) -> Result<(), String> {
        for parameters in [&self.document_parameters, &self.query_parameters] {
            if has_reserved_key(parameters) {
                return Err("Embedding parameters replace a reserved request field. Remove model, input, dimensions, and encoding_format from document_parameters and query_parameters.".into());
            }
        }
        Ok(())
    }
}

/// True when a parameter map has a key that replaces a reserved request field.
fn has_reserved_key(parameters: &std::collections::BTreeMap<String, Value>) -> bool {
    parameters.keys().any(|key| {
        matches!(
            key.as_str(),
            "model" | "input" | "dimensions" | "encoding_format"
        )
    })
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
    /// Absolute target file. Its directory also contains the model cache.
    pub fn index_path(&self) -> PathBuf {
        self.output
            .clone()
            .unwrap_or_else(|| self.skills.root.join("skill-finder.index.sqlite"))
    }
}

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
    fn an_embedding_section_that_is_not_a_table_is_rejected() {
        let err = file_error("embedding = 1\n");
        assert_eq!(err, format!("embedding must be a table. {SECTION_HINT}"));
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
    fn each_embedding_text_field_must_be_a_string() {
        for field in [
            "provider",
            "model",
            "ollama_url",
            "ollama_model",
            "api_url",
            "api_key_env",
        ] {
            let err = file_error(&format!("[embedding]\n{field} = 3\n"));
            assert_eq!(err, string_error(&format!("embedding.{field}")));
        }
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
    fn an_embedding_error_wins_over_a_discovery_depth_error() {
        let err = file_error("[skills]\ndiscovery_depth = -1\n[embedding]\nprovider = 3\n");
        assert_eq!(err, string_error("embedding.provider"));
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
            installation_root: PathBuf::from("/install"),
            inferred_root: inferred,
            binary_dir: PathBuf::from("/install/bin"),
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
    fn the_limit_check_rejects_a_zero_batch_size() {
        let options = EmbeddingOptions {
            batch_size: 0,
            ..Default::default()
        };
        assert!(options.check_limits().is_err());
        assert!(EmbeddingOptions::default().check_limits().is_ok());
    }

    #[test]
    fn the_reserved_parameter_check_rejects_a_reserved_query_key() {
        let options = EmbeddingOptions {
            query_parameters: std::collections::BTreeMap::from([(
                "model".to_string(),
                serde_json::json!(1),
            )]),
            ..Default::default()
        };
        assert!(options.check_reserved_parameters().is_err());
        assert!(
            EmbeddingOptions::default()
                .check_reserved_parameters()
                .is_ok()
        );
    }

    #[test]
    fn a_reserved_key_is_one_of_the_four_request_fields() {
        let with =
            |key: &str| std::collections::BTreeMap::from([(key.to_string(), serde_json::json!(1))]);
        assert!(has_reserved_key(&with("encoding_format")));
        assert!(!has_reserved_key(&with("task")));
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
