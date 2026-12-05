//! Embedding providers used while building the skill index.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::Duration,
};

use fastembed::{
    EmbeddingModel, TextEmbedding, TextInitOptions, TokenizerFiles, UserDefinedEmbeddingModel,
};
use reqwest::blocking::Client;

use crate::indexing::config::{
    EmbeddingConfig, EmbeddingOptions, LOCAL_DIMENSIONS, LOCAL_MODEL, validate_local_encoder,
};
use crate::indexing::logging::debug;

#[cfg(all(windows, target_env = "gnu"))]
use std::sync::OnceLock;

#[path = "cli_embed.rs"]
mod cli;
#[path = "provider_protocol.rs"]
mod protocol;

const RETRY_DELAYS: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(4),
    Duration::from_secs(15),
];
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);

/// Retry counters for one provider instance, excluding each batch's initial request.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RetryStats {
    /// Distinct skill inputs whose batch was retried at least once.
    pub retried_skills: usize,
    /// Additional HTTP requests across all batches.
    pub retry_requests: usize,
}

/// Produces one embedding vector for the supplied text.
pub trait Embedder {
    /// Return current-run retry counts; providers without retries return zero.
    fn retry_stats(&self) -> RetryStats {
        RetryStats::default()
    }
    /// Returns a non-empty, finite vector whose dimension remains stable per provider.
    fn embed(&mut self, text: &str) -> Result<Vec<f32>, String>;
    /// Embed a batch in input order, retaining individual failure attribution.
    fn embed_batch(&mut self, texts: &[String]) -> Vec<Result<Vec<f32>, String>> {
        texts.iter().map(|text| self.embed(text)).collect()
    }
}

/// Creates the configured local, Ollama, or OpenAI-compatible embedding provider.
pub fn create(root: &Path, config: &EmbeddingConfig) -> Result<Box<dyn Embedder>, String> {
    debug(&format!(
        "initializing {} embedding provider",
        config.provider
    ));
    create_with_sleeper(root, config, Arc::new(thread::sleep))
}

pub(crate) fn create_with_sleeper(
    root: &Path,
    config: &EmbeddingConfig,
    sleeper: Arc<dyn Fn(Duration) + Send + Sync>,
) -> Result<Box<dyn Embedder>, String> {
    match config.provider.as_str() {
        "cli" => cli::CliEmbedder::new(root, config).map(|provider| Box::new(provider) as _),
        "local" => create_local(root, config),
        "ollama" => create_ollama(config, sleeper),
        "api" => create_api(config, sleeper),
        _ => Err("The embedding provider is unsupported. Set embedding.provider to local, ollama, api, or cli.".to_owned()),
    }
}

/// Returns the value when it is not empty.
fn non_empty(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !value.is_empty())
}

/// Checks the fixed local encoder settings and creates the local provider.
fn create_local(root: &Path, config: &EmbeddingConfig) -> Result<Box<dyn Embedder>, String> {
    validate_local_encoder(&config.model, &config.options)?;
    LocalEmbedder::new(root).map(|mut provider| {
        provider.dimension = Some(LOCAL_DIMENSIONS);
        Box::new(provider) as _
    })
}

/// Creates the Ollama provider after checking that a model name is set.
fn create_ollama(
    config: &EmbeddingConfig,
    sleeper: Arc<dyn Fn(Duration) + Send + Sync>,
) -> Result<Box<dyn Embedder>, String> {
    let model = non_empty(config.ollama_model.as_deref()).ok_or_else(|| {
        "The Ollama model is missing. Set embedding.ollama_model in skill-finder.toml.".to_owned()
    })?;
    RemoteEmbedder::new(
        "ollama",
        &config.ollama_url,
        model,
        None,
        RemoteKind::Ollama,
        sleeper,
    )
    .map(|provider| configure_remote(provider, config))
}

/// Creates the API provider after checking the endpoint and the credential.
fn create_api(
    config: &EmbeddingConfig,
    sleeper: Arc<dyn Fn(Duration) + Send + Sync>,
) -> Result<Box<dyn Embedder>, String> {
    let endpoint = non_empty(config.api_url.as_deref()).ok_or_else(|| {
        "The API endpoint is missing. Set embedding.api_url in skill-finder.toml.".to_owned()
    })?;
    let key = api_key(config)?;
    RemoteEmbedder::new(
        "api",
        endpoint,
        &config.model,
        Some(key),
        RemoteKind::Api,
        sleeper,
    )
    .map(|provider| configure_remote(provider, config))
}

/// Reads the API credential named in the settings and rejects a blank value.
fn api_key(config: &EmbeddingConfig) -> Result<String, String> {
    let env_name = non_empty(config.api_key_env.as_deref())
        .ok_or_else(|| "The API key environment variable is missing. Set embedding.api_key_env in skill-finder.toml.".to_owned())?;
    let key = std::env::var(env_name)
        .map_err(|_| format!("The API credential in environment variable {env_name} is unavailable. Set that environment variable and retry."))?;
    if key.trim().is_empty() {
        return Err(format!(
            "The API credential in environment variable {env_name} is empty. Set that environment variable and retry."
        ));
    }
    Ok(key)
}

/// Applies the configured dimensions and request options to a remote provider.
fn configure_remote(mut provider: RemoteEmbedder, config: &EmbeddingConfig) -> Box<dyn Embedder> {
    provider.dimension = config.options.dimensions;
    provider.options = config.options.clone();
    Box::new(provider)
}

/// Sanitises a model identifier into the shared on-disk cache folder name.
pub fn sanitise_model_name(model: &str) -> String {
    model
        .replace(['/', '\\'], "_")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
        .collect()
}

/// Validate and load a complete registry cache without downloading.
pub(crate) fn validate_cache(folder: &Path, model: &str) -> Result<TextEmbedding, String> {
    initialize_runtime()?;
    let selected = resolve_model(model)
        .ok_or("The cached registry model is not recognized. Restore its original supported registry artifacts, or run skill-finder rebuild to create an index with the application-owned encoder.")?;
    let info = TextEmbedding::list_supported_models()
        .into_iter()
        .find(|info| info.model == selected)
        .expect("registered model exists");
    TextEmbedding::try_new_from_user_defined(
        cache_artifacts(folder, &info)?,
        fastembed::InitOptionsUserDefined::new(),
    )
    .map_err(|_| {
        format!(
            "Cannot activate cached model {model}. Check ONNX and tokenizer artifacts at {}.",
            folder.display()
        )
    })
}

pub(crate) fn cache_artifacts(
    folder: &Path,
    info: &fastembed::ModelInfo<EmbeddingModel>,
) -> Result<UserDefinedEmbeddingModel, String> {
    load_cached_model(folder, info, &info.model_code)
}

fn load_cached_model(
    folder: &Path,
    info: &fastembed::ModelInfo<EmbeddingModel>,
    model: &str,
) -> Result<UserDefinedEmbeddingModel, String> {
    let model_repository = folder.join(format!("models--{}", info.model_code.replace('/', "--")));
    let reference = fs::read_to_string(model_repository.join("refs").join("main"))
        .map_err(|_| incomplete_cache(model, folder))?;
    let revision = reference.trim();
    if is_unsafe_revision(revision) {
        return Err(incomplete_cache(model, folder));
    }
    let snapshot = model_repository.join("snapshots").join(revision);
    let onnx_file = required_file(
        &model_repository,
        &snapshot,
        &info.model_file,
        model,
        folder,
    )?;
    let tokenizer_files = read_tokenizer_files(&model_repository, &snapshot, model, folder)?;
    let user_model = UserDefinedEmbeddingModel::new(onnx_file, tokenizer_files)
        .with_quantization(TextEmbedding::get_quantization_mode(&info.model));
    let user_model = with_pooling(user_model, info);
    let mut user_model = with_additional_files(
        user_model,
        info,
        &model_repository,
        &snapshot,
        model,
        folder,
    )?;
    user_model.output_key = info.output_key.clone();
    Ok(user_model)
}

/// Builds the message for a cache that is missing files or has an unusable reference.
fn incomplete_cache(model: &str, folder: &Path) -> String {
    format!(
        "Cached model {model} is incomplete at {}. Restore the complete original cache. For the application-owned encoder, move the incomplete cache aside and run skill-finder rebuild to reacquire it.",
        folder.display()
    )
}

/// Reports whether a snapshot reference could escape its snapshot folder.
fn is_unsafe_revision(revision: &str) -> bool {
    revision.is_empty()
        || revision.contains(['/', '\\', ':'])
        || revision == "."
        || revision == ".."
}

/// Reads one required cached file, mapping any failure to the incomplete-cache error.
fn required_file(
    repository: &Path,
    snapshot: &Path,
    name: &str,
    model: &str,
    folder: &Path,
) -> Result<Vec<u8>, String> {
    read_cached_file(repository, snapshot, name).map_err(|_| incomplete_cache(model, folder))
}

/// Reads the four tokenizer and configuration files in their fixed order.
fn read_tokenizer_files(
    repository: &Path,
    snapshot: &Path,
    model: &str,
    folder: &Path,
) -> Result<TokenizerFiles, String> {
    Ok(TokenizerFiles {
        tokenizer_file: required_file(repository, snapshot, "tokenizer.json", model, folder)?,
        config_file: required_file(repository, snapshot, "config.json", model, folder)?,
        special_tokens_map_file: required_file(
            repository,
            snapshot,
            "special_tokens_map.json",
            model,
            folder,
        )?,
        tokenizer_config_file: required_file(
            repository,
            snapshot,
            "tokenizer_config.json",
            model,
            folder,
        )?,
    })
}

/// Applies the registry pooling method when the model defines one.
fn with_pooling(
    user_model: UserDefinedEmbeddingModel,
    info: &fastembed::ModelInfo<EmbeddingModel>,
) -> UserDefinedEmbeddingModel {
    match TextEmbedding::get_default_pooling_method(&info.model) {
        Some(pooling) => user_model.with_pooling(pooling),
        None => user_model,
    }
}

/// Attaches every additional model file as an external initializer.
fn with_additional_files(
    mut user_model: UserDefinedEmbeddingModel,
    info: &fastembed::ModelInfo<EmbeddingModel>,
    repository: &Path,
    snapshot: &Path,
    model: &str,
    folder: &Path,
) -> Result<UserDefinedEmbeddingModel, String> {
    for file in &info.additional_files {
        let bytes = required_file(repository, snapshot, file, model, folder)?;
        user_model = user_model.with_external_initializer(file.clone(), bytes);
    }
    Ok(user_model)
}

fn read_cached_file(repository: &Path, snapshot: &Path, name: &str) -> Result<Vec<u8>, ()> {
    let path = snapshot.join(name);
    let canonical_repository = repository.canonicalize().map_err(|_| ())?;
    let canonical_file = path.canonicalize().map_err(|_| ())?;
    if !canonical_file.starts_with(canonical_repository) || !canonical_file.is_file() {
        return Err(());
    }
    fs::read(canonical_file).map_err(|_| ())
}

/// Maps a configured model name to an existing registry cache folder, or the preferred folder.
fn registry_cache_folder(base: &Path, model: &str, preferred: PathBuf) -> Result<PathBuf, String> {
    if preferred.is_dir() {
        return Ok(preferred);
    }
    let Some(info) = registry_entry(model) else {
        return Ok(preferred);
    };
    let paths = cache_folders(base, &cache_names(&info));
    select_cache_folder(model, paths, preferred)
}

/// Finds the first supported model that matches the name or a registry-cache alias.
fn registry_entry(model: &str) -> Option<fastembed::ModelInfo<EmbeddingModel>> {
    TextEmbedding::list_supported_models()
        .into_iter()
        .find(|info| is_name_match(info, model) || is_registry_alias(info, model))
}

/// Checks the registry code and the enum name, ignoring case.
fn is_name_match(info: &fastembed::ModelInfo<EmbeddingModel>, model: &str) -> bool {
    info.model_code.eq_ignore_ascii_case(model)
        || format!("{:?}", info.model).eq_ignore_ascii_case(model)
}

/// Checks the two cache aliases used by the registry cache lookup (case-sensitive MiniLM names).
fn is_registry_alias(info: &fastembed::ModelInfo<EmbeddingModel>, model: &str) -> bool {
    (info.model == EmbeddingModel::BGESmallENV15Q
        && model.eq_ignore_ascii_case("BAAI/bge-small-en-v1.5"))
        || (info.model == EmbeddingModel::AllMiniLML6V2
            && matches!(
                model,
                "all-MiniLM-L6-v2" | "sentence-transformers/all-MiniLM-L6-v2"
            ))
}

/// Lists every folder name that may hold the registry model.
fn cache_names(info: &fastembed::ModelInfo<EmbeddingModel>) -> Vec<String> {
    let mut names = vec![info.model_code.clone(), format!("{:?}", info.model)];
    names.extend(alias_cache_names(&info.model));
    names
}

/// Returns the extra folder names that one registry model accepts.
fn alias_cache_names(model: &EmbeddingModel) -> Vec<String> {
    if *model == EmbeddingModel::AllMiniLML6V2 {
        return vec![
            "all-MiniLM-L6-v2".into(),
            "sentence-transformers/all-MiniLM-L6-v2".into(),
        ];
    }
    if *model == EmbeddingModel::BGESmallENV15Q {
        return vec!["BAAI/bge-small-en-v1.5".into()];
    }
    Vec::new()
}

/// Returns the existing folders for the names, sorted and without duplicates.
fn cache_folders(base: &Path, names: &[String]) -> Vec<PathBuf> {
    let mut paths: Vec<_> = names
        .iter()
        .map(|name| base.join(sanitise_model_name(name)))
        .filter(|path| path.is_dir())
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

/// Picks the one existing folder. Two or more folders are an error.
fn select_cache_folder(
    model: &str,
    mut paths: Vec<PathBuf>,
    preferred: PathBuf,
) -> Result<PathBuf, String> {
    if paths.len() > 1 {
        return Err(format!(
            "Multiple cache folders identify model {model}. Select an unambiguous cache name or remove duplicate caches."
        ));
    }
    Ok(paths.pop().unwrap_or(preferred))
}

struct LocalEmbedder {
    model: TextEmbedding,
    dimension: Option<usize>,
}

impl LocalEmbedder {
    fn new(root: &Path) -> Result<Self, String> {
        let model = LOCAL_MODEL;
        let _cache_lock = crate::indexing::publication::model_lock(root)?;
        let embedding_model = EmbeddingModel::BGESmallENV15Q;
        initialize_runtime()?;
        let models_root = extended_path(&root.join("models"));
        let folder =
            registry_cache_folder(&models_root, model, model_cache_path(&models_root, model)?)?;
        let partial = suffixed_path(&folder, ".partial");
        fs::create_dir_all(&models_root).map_err(|_| "The local model cache folder cannot be created. Check access to the models directory beside the selected index.".to_owned())?;
        if partial.exists() {
            ensure_child(&models_root, &partial)?;
            fs::remove_dir_all(&partial).map_err(|_| "An incomplete local model cache could not be removed. Check access to the models directory beside the selected index.".to_owned())?;
        }
        if folder.exists() {
            return validate_cache(&folder, model).map(|model| Self {
                model,
                dimension: None,
            });
        }
        fs::create_dir_all(&partial).map_err(|_| "The local model cache folder cannot be created. Check access to the models directory beside the selected index.".to_owned())?;
        println!("Download starting: {model} (Qdrant/bge-small-en-v1.5-onnx-Q)");
        debug("acquiring application-owned local model into partial cache");
        let options = TextInitOptions::new(embedding_model.clone())
            .with_cache_dir(partial.clone())
            .with_show_download_progress(false);
        let model_obj = TextEmbedding::try_new(options)
            .map_err(|_| format!("The local model '{model}' could not be loaded or acquired. Check network access and the models directory beside the selected index."))?;
        drop(model_obj);
        fs::rename(&partial, &folder).map_err(|_| "The downloaded local model could not be finalized. Check access to the models directory beside the selected index.".to_owned())?;
        let model_obj = validate_cache(&folder, model)?;
        println!("Download completed: {model}; cache: {}", folder.display());
        Ok(Self {
            model: model_obj,
            dimension: None,
        })
    }
}

#[cfg(all(windows, target_env = "gnu"))]
pub(crate) fn initialize_runtime() -> Result<(), String> {
    static INITIALIZED: OnceLock<Result<(), String>> = OnceLock::new();
    INITIALIZED.get_or_init(initialize_runtime_once).clone()
}

#[cfg(all(windows, target_env = "gnu"))]
fn initialize_runtime_once() -> Result<(), String> {
    let path = std::env::var_os("ORT_DYLIB_PATH")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|path| path.parent().map(|dir| dir.join("onnxruntime.dll")))
        })
        .ok_or_else(|| "The ONNX Runtime library path cannot be determined. Set ORT_DYLIB_PATH to the runtime DLL path or place onnxruntime.dll beside the executable.".to_owned())?;
    if !path.is_file() {
        return Err(format!(
            "The ONNX Runtime library {} is missing. Set ORT_DYLIB_PATH to a compatible runtime DLL or place onnxruntime.dll beside the executable.",
            path.display()
        ));
    }
    ort::init_from(&path)
        .map_err(|_| format!("The ONNX Runtime library {} could not be loaded. Check that it is a compatible Windows GNU runtime DLL and set ORT_DYLIB_PATH to its path.", path.display()))?
        .commit();
    Ok(())
}

#[cfg(not(all(windows, target_env = "gnu")))]
pub(crate) fn initialize_runtime() -> Result<(), String> {
    Ok(())
}

pub(crate) fn resolve_model(model: &str) -> Option<EmbeddingModel> {
    // Match the Qdrant quantized export used by the BGE-small benchmark baseline.
    if model.eq_ignore_ascii_case("BAAI/bge-small-en-v1.5") {
        return Some(EmbeddingModel::BGESmallENV15Q);
    }
    if model.eq_ignore_ascii_case("all-MiniLM-L6-v2")
        || model.eq_ignore_ascii_case("sentence-transformers/all-MiniLM-L6-v2")
    {
        return Some(EmbeddingModel::AllMiniLML6V2);
    }
    TextEmbedding::list_supported_models()
        .into_iter()
        .find(|info| {
            info.model_code.eq_ignore_ascii_case(model)
                || format!("{:?}", info.model).eq_ignore_ascii_case(model)
        })
        .map(|info| info.model)
}

pub(crate) fn model_cache_path(models_root: &Path, model: &str) -> Result<PathBuf, String> {
    let name = sanitise_model_name(model);
    if name.is_empty() || matches!(name.as_str(), "." | "..") {
        return Err("The local model identifier has no safe cache folder name. Set embedding.model to a supported model identifier.".to_owned());
    }
    let path = models_root.join(name);
    ensure_child(models_root, &path)?;
    Ok(path)
}

impl Embedder for LocalEmbedder {
    fn embed_batch(&mut self, texts: &[String]) -> Vec<Result<Vec<f32>, String>> {
        if texts.is_empty() {
            return Vec::new();
        }
        match self.model.embed(texts, None) {
            Ok(vectors) => vectors.into_iter().map(|vector| checked_vector(vector, &mut self.dimension, "local")).collect(),
            Err(_) => texts.iter().map(|_| Err("The local model failed to embed a batch. Check the cached model files in the models directory beside the selected index.".into())).collect(),
        }
    }
    fn embed(&mut self, text: &str) -> Result<Vec<f32>, String> {
        let vectors = self.model.embed([text], None).map_err(|_| "The local model failed to embed text. Check the cached model files in the models directory beside the selected index.".to_owned())?;
        checked_vector(vectors.into_iter().next().ok_or_else(|| "The local model returned no embedding. Check the cached model files in the models directory beside the selected index.".to_owned())?, &mut self.dimension, "local")
    }
}

#[derive(Clone, Copy)]
enum RemoteKind {
    Ollama,
    Api,
}

struct RemoteEmbedder {
    retries: RetryStats,
    provider: &'static str,
    options: EmbeddingOptions,
    endpoint: String,
    model: String,
    key: Option<String>,
    kind: RemoteKind,
    client: Client,
    dimension: Option<usize>,
    sleeper: Arc<dyn Fn(Duration) + Send + Sync>,
}

impl RemoteEmbedder {
    fn new(
        provider: &'static str,
        endpoint: &str,
        model: &str,
        key: Option<String>,
        kind: RemoteKind,
        sleeper: Arc<dyn Fn(Duration) + Send + Sync>,
    ) -> Result<Self, String> {
        let endpoint = endpoint.trim_end_matches('/').to_owned();
        let client = Client::builder()
            .timeout(HTTP_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| format!("The {provider} HTTP client could not be initialized. Check the provider configuration and network environment."))?;
        Ok(Self {
            retries: RetryStats::default(),
            options: EmbeddingOptions::default(),
            provider,
            endpoint,
            model: model.to_owned(),
            key,
            kind,
            client,
            dimension: None,
            sleeper,
        })
    }

    fn request_batch(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
        let target = self.target_url();
        for (attempt, retry_delay) in retry_schedule() {
            self.count_retry(attempt, texts.len());
            match self.send_batch(&target, texts) {
                Ok(response) if response.status().is_success() => {
                    return self.parse_batch(response, texts.len());
                }
                Ok(response) => self.handle_status(response, attempt, retry_delay)?,
                Err(_) => self.handle_connection(attempt, retry_delay)?,
            }
        }
        Err(format!(
            "The {} provider failed after three retries. Check service availability and retry the index build.",
            self.provider
        ))
    }

    /// Chooses the Ollama embed path or the configured API endpoint as the request target.
    fn target_url(&self) -> String {
        match self.kind {
            RemoteKind::Ollama => format!("{}/api/embed", self.endpoint),
            RemoteKind::Api => self.endpoint.clone(),
        }
    }

    /// Counts the retry requests. The first retry also counts the batch inputs once.
    fn count_retry(&mut self, attempt: usize, skills: usize) {
        if attempt == 0 {
            return;
        }
        self.retries.retry_requests += 1;
        if attempt == 1 {
            self.retries.retried_skills += skills;
        }
    }

    /// Builds one batch request with the optional bearer credential and sends it.
    fn send_batch(
        &self,
        target: &str,
        texts: &[String],
    ) -> Result<reqwest::blocking::Response, reqwest::Error> {
        let payload = protocol::request_body(
            &self.model,
            texts,
            self.options.dimensions,
            &self.options.document_parameters,
            matches!(self.kind, RemoteKind::Api),
        );
        let mut request = self.client.post(target).json(&payload);
        if let Some(key) = &self.key {
            request = request.bearer_auth(key);
        }
        request.send()
    }

    /// Decodes a successful batch response into vectors in input order.
    fn parse_batch(
        &self,
        response: reqwest::blocking::Response,
        expected: usize,
    ) -> Result<Vec<Vec<f32>>, String> {
        let body = response.json::<serde_json::Value>().map_err(|_| {
            "The embedding provider returned invalid JSON. Check its response format.".to_owned()
        })?;
        match self.kind {
            RemoteKind::Api => protocol::api_vectors(&body, expected),
            RemoteKind::Ollama => protocol::ordered_vectors(&body, expected),
        }
    }

    /// Fails on permanent statuses. Otherwise waits before the next attempt, if one is left.
    fn handle_status(
        &self,
        response: reqwest::blocking::Response,
        attempt: usize,
        retry_delay: Option<Duration>,
    ) -> Result<(), String> {
        let status = response.status();
        if is_permanent_status(status) {
            return Err(self.rejected_status_error(status));
        }
        if attempt == RETRY_DELAYS.len() {
            return Ok(());
        }
        let delay = status_retry_delay(&response, status, retry_delay);
        debug(&format!(
            "{} provider retry {} in {} seconds after HTTP {}",
            self.provider,
            attempt + 1,
            delay.as_secs(),
            status.as_u16()
        ));
        (self.sleeper)(delay);
        Ok(())
    }

    /// Builds the permanent-failure message without the URL, credential or response body.
    fn rejected_status_error(&self, status: reqwest::StatusCode) -> String {
        format!(
            "The {} provider rejected the embedding request (HTTP {}). Check its endpoint, model, and credentials.",
            self.provider,
            status.as_u16()
        )
    }

    /// Waits before the next attempt after a connection failure, if one is left.
    fn handle_connection(
        &self,
        attempt: usize,
        retry_delay: Option<Duration>,
    ) -> Result<(), String> {
        if attempt == RETRY_DELAYS.len() {
            return Ok(());
        }
        let delay = retry_delay.unwrap_or_default();
        debug(&format!(
            "{} provider retry {} in {} seconds after connection failure",
            self.provider,
            attempt + 1,
            delay.as_secs()
        ));
        (self.sleeper)(delay);
        Ok(())
    }
}

impl Embedder for RemoteEmbedder {
    fn retry_stats(&self) -> RetryStats {
        self.retries
    }
    fn embed(&mut self, text: &str) -> Result<Vec<f32>, String> {
        self.embed_batch(&[text.to_owned()])
            .into_iter()
            .next()
            .unwrap_or_else(|| {
                Err("The provider returned no vector. Check its output format.".into())
            })
    }
    fn embed_batch(&mut self, texts: &[String]) -> Vec<Result<Vec<f32>, String>> {
        if texts.is_empty() {
            return Vec::new();
        }
        match self.request_batch(texts) {
            Ok(vectors) => vectors
                .into_iter()
                .map(|vector| checked_vector(vector, &mut self.dimension, self.provider))
                .collect(),
            Err(error) => texts.iter().map(|_| Err(error.clone())).collect(),
        }
    }
}

fn checked_vector(
    vector: Vec<f32>,
    dimension: &mut Option<usize>,
    provider: &str,
) -> Result<Vec<f32>, String> {
    if vector.is_empty() || vector.iter().any(|value| !value.is_finite()) {
        return Err(format!(
            "The {provider} provider returned an empty or non-finite embedding. Check the configured model and provider response."
        ));
    }
    if dimension.is_some_and(|expected| expected != vector.len()) {
        return Err(format!(
            "The {provider} provider changed embedding dimensions. Check that the configured model is consistent."
        ));
    }
    *dimension = Some(vector.len());
    Ok(vector)
}

/// Pairs each attempt with its wait before the next attempt. The last attempt has no wait.
fn retry_schedule() -> impl Iterator<Item = (usize, Option<Duration>)> {
    RETRY_DELAYS
        .into_iter()
        .map(Some)
        .chain(std::iter::once(None))
        .enumerate()
}

/// Client errors other than 429 and every redirect end the request without a retry.
fn is_permanent_status(status: reqwest::StatusCode) -> bool {
    (status.is_client_error() && status.as_u16() != 429) || status.is_redirection()
}

/// Waits for Retry-After on HTTP 429 and uses the schedule delay for other transient statuses.
fn status_retry_delay(
    response: &reqwest::blocking::Response,
    status: reqwest::StatusCode,
    retry_delay: Option<Duration>,
) -> Duration {
    if status.as_u16() == 429 {
        return retry_after_delay(response);
    }
    retry_delay.unwrap_or_default()
}

/// Reads the Retry-After seconds, or waits 60 seconds when the header is missing or invalid.
fn retry_after_delay(response: &reqwest::blocking::Response) -> Duration {
    response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .map(Duration::from_secs)
        .unwrap_or(Duration::from_secs(60))
}

fn suffixed_path(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_owned();
    value.push(suffix);
    PathBuf::from(value)
}

#[cfg(windows)]
fn extended_path(path: &Path) -> PathBuf {
    let value = path.to_string_lossy();
    if !needs_extended_prefix(path, &value) {
        return path.to_path_buf();
    }
    add_extended_prefix(&value)
}

/// Long absolute paths need the extended-length prefix. Short, relative or prefixed paths do not.
#[cfg(windows)]
fn needs_extended_prefix(path: &Path, value: &str) -> bool {
    value.len() > 180 && !value.starts_with(r"\\?\") && path.is_absolute()
}

/// Adds the UNC form for network paths and the drive form for other absolute paths.
#[cfg(windows)]
fn add_extended_prefix(value: &str) -> PathBuf {
    if let Some(unc) = value.strip_prefix(r"\\") {
        PathBuf::from(format!(r"\\?\UNC\{unc}"))
    } else {
        PathBuf::from(format!(r"\\?\{value}"))
    }
}

#[cfg(not(windows))]
fn extended_path(path: &Path) -> PathBuf {
    path.to_path_buf()
}

fn ensure_child(parent: &Path, child: &Path) -> Result<(), String> {
    if child.parent() != Some(parent) {
        return Err("The local model cache path is outside the models directory beside the selected index. Check the configured model identifier.".to_owned());
    }
    Ok(())
}

/// Scope the model cache and adapter temporary files to the selected index.
pub fn create_at(output: &Path, config: &EmbeddingConfig) -> Result<Box<dyn Embedder>, String> {
    if config.provider == "cli" {
        return cli::CliEmbedder::new_at(&crate::indexing::publication::state_dir(output), config)
            .map(|provider| Box::new(provider) as _);
    }
    create(output.parent().unwrap_or(Path::new(".")), config)
}

#[cfg(test)]
mod refactor_tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::Mutex,
    };

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    type Sleeps = Arc<Mutex<Vec<Duration>>>;

    fn recorder() -> (Sleeps, Arc<dyn Fn(Duration) + Send + Sync>) {
        let sleeps: Sleeps = Arc::new(Mutex::new(Vec::new()));
        let observed = Arc::clone(&sleeps);
        (
            sleeps,
            Arc::new(move |delay| observed.lock().unwrap().push(delay)),
        )
    }

    fn no_sleep() -> Arc<dyn Fn(Duration) + Send + Sync> {
        Arc::new(|_| panic!("this response must not be retried"))
    }

    fn settings(provider: &str) -> EmbeddingConfig {
        EmbeddingConfig {
            provider: provider.into(),
            model: "all-MiniLM-L6-v2".into(),
            ollama_url: String::new(),
            ollama_model: None,
            api_url: None,
            api_key_env: None,
            options: Default::default(),
        }
    }

    fn create_error(
        config: &EmbeddingConfig,
        sleeper: Arc<dyn Fn(Duration) + Send + Sync>,
    ) -> String {
        match create_with_sleeper(Path::new("."), config, sleeper) {
            Ok(_) => panic!("provider was created"),
            Err(error) => error,
        }
    }

    fn http(status: &str, extra_headers: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\n{extra_headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    /// Serves one canned response per connection and records each request text.
    fn serve(responses: Vec<String>) -> (String, thread::JoinHandle<()>, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        let handle = thread::spawn(move || {
            for response in responses {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 8192];
                let count = stream.read(&mut request).unwrap();
                recorded
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&request[..count]).into_owned());
                stream.write_all(response.as_bytes()).unwrap();
            }
        });
        (format!("http://{address}"), handle, requests)
    }

    fn closed_endpoint() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        format!("http://{address}")
    }

    fn ollama_at(endpoint: &str) -> EmbeddingConfig {
        let mut config = settings("ollama");
        config.ollama_url = endpoint.into();
        config.ollama_model = Some("fixture-model".into());
        config
    }

    fn batch_errors(
        config: &EmbeddingConfig,
        sleeper: Arc<dyn Fn(Duration) + Send + Sync>,
    ) -> Vec<String> {
        let mut provider = create_with_sleeper(Path::new("."), config, sleeper).unwrap();
        provider
            .embed_batch(&["one".into(), "two".into()])
            .into_iter()
            .map(|result| result.unwrap_err())
            .collect()
    }

    fn incomplete(model: &str, folder: &Path) -> String {
        format!(
            "Cached model {model} is incomplete at {}. Restore the complete original cache. For the application-owned encoder, move the incomplete cache aside and run skill-finder rebuild to reacquire it.",
            folder.display()
        )
    }

    #[test]
    fn create_rejects_unknown_provider_with_exact_message() {
        assert_eq!(
            create_error(&settings("bogus"), no_sleep()),
            "The embedding provider is unsupported. Set embedding.provider to local, ollama, api, or cli."
        );
    }

    #[test]
    fn ollama_rejects_empty_model_but_accepts_blank_model_text() {
        let message =
            "The Ollama model is missing. Set embedding.ollama_model in skill-finder.toml.";
        let mut config = settings("ollama");
        config.ollama_url = "http://127.0.0.1:1".into();
        assert_eq!(create_error(&config, no_sleep()), message);
        config.ollama_model = Some(String::new());
        assert_eq!(create_error(&config, no_sleep()), message);
        config.ollama_model = Some("   ".into());
        assert!(create_with_sleeper(Path::new("."), &config, no_sleep()).is_ok());
    }

    #[test]
    fn api_reports_missing_endpoint_before_missing_key_variable() {
        let mut config = settings("api");
        let endpoint_message =
            "The API endpoint is missing. Set embedding.api_url in skill-finder.toml.";
        let key_message = "The API key environment variable is missing. Set embedding.api_key_env in skill-finder.toml.";
        assert_eq!(create_error(&config, no_sleep()), endpoint_message);
        config.api_url = Some(String::new());
        assert_eq!(create_error(&config, no_sleep()), endpoint_message);
        config.api_url = Some("http://127.0.0.1:1/embed".into());
        assert_eq!(create_error(&config, no_sleep()), key_message);
        config.api_key_env = Some(String::new());
        assert_eq!(create_error(&config, no_sleep()), key_message);
    }

    #[test]
    fn api_credential_unset_or_blank_reports_exact_messages() {
        let _guard = ENV_LOCK.lock().unwrap();
        let name = "SKILL_FINDER_U12_INDEX_BLANK_KEY";
        let mut config = settings("api");
        config.api_url = Some("http://127.0.0.1:1/embed".into());
        config.api_key_env = Some(name.into());
        unsafe { std::env::remove_var(name) };
        assert_eq!(
            create_error(&config, no_sleep()),
            format!(
                "The API credential in environment variable {name} is unavailable. Set that environment variable and retry."
            )
        );
        unsafe { std::env::set_var(name, "  ") };
        assert_eq!(
            create_error(&config, no_sleep()),
            format!(
                "The API credential in environment variable {name} is empty. Set that environment variable and retry."
            )
        );
        unsafe { std::env::set_var(name, "fixture-only-key") };
        assert!(create_with_sleeper(Path::new("."), &config, no_sleep()).is_ok());
        unsafe { std::env::remove_var(name) };
    }

    #[test]
    fn api_endpoint_and_key_name_are_checked_only_for_emptiness() {
        let _guard = ENV_LOCK.lock().unwrap();
        let name = "SKILL_FINDER_U12_INDEX_WHITESPACE_KEY";
        unsafe { std::env::set_var(name, "fixture-only-key") };
        let mut config = settings("api");
        config.api_url = Some("   ".into());
        config.api_key_env = Some(name.into());
        assert!(create_with_sleeper(Path::new("."), &config, no_sleep()).is_ok());
        config.api_key_env = Some("   ".into());
        assert_eq!(
            create_error(&config, no_sleep()),
            "The API credential in environment variable     is unavailable. Set that environment variable and retry."
        );
        unsafe { std::env::remove_var(name) };
    }

    #[test]
    fn ollama_provider_sends_configured_dimensions_and_enforces_them() {
        let (endpoint, handle, requests) = serve(vec![http(
            "200 OK",
            "Content-Type: application/json\r\n",
            r#"{"embeddings":[[0.1,0.2,0.3]]}"#,
        )]);
        let mut config = ollama_at(&endpoint);
        config.options.dimensions = Some(2);
        let mut provider = create_with_sleeper(Path::new("."), &config, no_sleep()).unwrap();
        assert!(
            provider
                .embed("text")
                .unwrap_err()
                .contains("changed embedding dimensions")
        );
        handle.join().unwrap();
        assert!(requests.lock().unwrap()[0].contains(r#""dimensions":2"#));
    }

    #[test]
    fn api_provider_sends_configured_dimensions_and_enforces_them() {
        let _guard = ENV_LOCK.lock().unwrap();
        let name = "SKILL_FINDER_U12_INDEX_API_DIMS";
        unsafe { std::env::set_var(name, "fixture-only-key") };
        let body = r#"{"data":[{"embedding":[0.5,0.25]}]}"#;
        let (endpoint, handle, requests) = serve(vec![http(
            "200 OK",
            "Content-Type: application/json\r\n",
            body,
        )]);
        let mut config = settings("api");
        config.api_url = Some(endpoint);
        config.api_key_env = Some(name.into());
        config.options.dimensions = Some(3);
        let mut provider = create_with_sleeper(Path::new("."), &config, no_sleep()).unwrap();
        assert!(
            provider
                .embed("text")
                .unwrap_err()
                .contains("changed embedding dimensions")
        );
        handle.join().unwrap();
        assert!(requests.lock().unwrap()[0].contains(r#""dimensions":3"#));
        unsafe { std::env::remove_var(name) };
    }

    #[test]
    fn ollama_request_targets_embed_path_without_authorization() {
        let (endpoint, handle, requests) =
            serve(vec![http("200 OK", "", r#"{"embeddings":[[0.5]]}"#)]);
        let mut provider =
            create_with_sleeper(Path::new("."), &ollama_at(&endpoint), no_sleep()).unwrap();
        assert_eq!(provider.embed("text").unwrap(), vec![0.5]);
        handle.join().unwrap();
        let request = requests.lock().unwrap()[0].to_ascii_lowercase();
        assert!(request.starts_with("post /api/embed http/1.1"));
        assert!(!request.contains("authorization"));
    }

    #[test]
    fn api_request_targets_exact_endpoint_with_bearer_key() {
        let _guard = ENV_LOCK.lock().unwrap();
        let name = "SKILL_FINDER_U12_INDEX_API_KEY";
        unsafe { std::env::set_var(name, "fixture-only-key") };
        let body = r#"{"data":[{"embedding":[0.5,0.25]}]}"#;
        let (endpoint, handle, requests) = serve(vec![http(
            "200 OK",
            "Content-Type: application/json\r\n",
            body,
        )]);
        let mut config = settings("api");
        config.api_url = Some(format!("{endpoint}/embed?token=x"));
        config.api_key_env = Some(name.into());
        let mut provider = create_with_sleeper(Path::new("."), &config, no_sleep()).unwrap();
        assert_eq!(provider.embed("text").unwrap(), vec![0.5, 0.25]);
        handle.join().unwrap();
        let request = requests.lock().unwrap()[0].to_ascii_lowercase();
        assert!(request.starts_with("post /embed?token=x http/1.1"));
        assert!(request.contains("authorization: bearer fixture-only-key"));
        unsafe { std::env::remove_var(name) };
    }

    #[test]
    fn single_retry_counts_the_batch_inputs_once() {
        let (endpoint, handle, _) = serve(vec![
            http("503 Service Unavailable", "", "{}"),
            http("200 OK", "", r#"{"embeddings":[[0.5],[0.25]]}"#),
        ]);
        let mut provider =
            create_with_sleeper(Path::new("."), &ollama_at(&endpoint), Arc::new(|_| {})).unwrap();
        assert!(
            provider
                .embed_batch(&["one".into(), "two".into()])
                .iter()
                .all(Result::is_ok)
        );
        handle.join().unwrap();
        assert_eq!(
            provider.retry_stats(),
            RetryStats {
                retried_skills: 2,
                retry_requests: 1
            }
        );
    }

    #[test]
    fn invalid_json_success_reports_error_without_retry() {
        let (endpoint, handle, _) = serve(vec![http("200 OK", "", "not json")]);
        let errors = batch_errors(&ollama_at(&endpoint), no_sleep());
        assert_eq!(
            errors,
            vec!["The embedding provider returned invalid JSON. Check its response format."; 2]
        );
        handle.join().unwrap();
    }

    #[test]
    fn rate_limit_without_retry_after_waits_sixty_seconds_three_times() {
        let (endpoint, handle, _) = serve(vec![http("429 Too Many Requests", "", ""); 4]);
        let (sleeps, sleeper) = recorder();
        let errors = batch_errors(&ollama_at(&endpoint), sleeper);
        assert!(errors.iter().all(|error| error.contains("three retries")));
        assert_eq!(*sleeps.lock().unwrap(), vec![Duration::from_secs(60); 3]);
        handle.join().unwrap();
    }

    #[test]
    fn rate_limit_with_unparseable_retry_after_waits_sixty_seconds() {
        let (endpoint, handle, _) = serve(vec![
            http(
                "429 Too Many Requests",
                "Retry-After: soon\r\n",
                ""
            );
            4
        ]);
        let (sleeps, sleeper) = recorder();
        let _ = batch_errors(&ollama_at(&endpoint), sleeper);
        assert_eq!(*sleeps.lock().unwrap(), vec![Duration::from_secs(60); 3]);
        handle.join().unwrap();
    }

    #[test]
    fn permanent_client_error_reports_status_without_retry() {
        let (endpoint, handle, _) = serve(vec![http("400 Bad Request", "", "{}")]);
        assert_eq!(
            batch_errors(&ollama_at(&endpoint), no_sleep()),
            vec![
                "The ollama provider rejected the embedding request (HTTP 400). Check its endpoint, model, and credentials.";
                2
            ]
        );
        handle.join().unwrap();
    }

    #[test]
    fn connection_failure_retries_with_schedule_then_reports_three_retries() {
        let (sleeps, sleeper) = recorder();
        let errors = batch_errors(&ollama_at(&closed_endpoint()), sleeper);
        assert_eq!(
            errors,
            vec![
                "The ollama provider failed after three retries. Check service availability and retry the index build.";
                2
            ]
        );
        assert_eq!(
            *sleeps.lock().unwrap(),
            vec![
                Duration::from_secs(1),
                Duration::from_secs(4),
                Duration::from_secs(15)
            ]
        );
    }

    #[test]
    fn registry_cache_keeps_existing_preferred_folder() {
        let base = tempfile::tempdir().unwrap();
        let preferred = base.path().join("custom");
        fs::create_dir_all(&preferred).unwrap();
        fs::create_dir_all(base.path().join("all-MiniLM-L6-v2")).unwrap();
        assert_eq!(
            registry_cache_folder(base.path(), "all-MiniLM-L6-v2", preferred.clone()).unwrap(),
            preferred
        );
    }

    #[test]
    fn registry_cache_returns_preferred_for_unknown_model_even_with_matching_names() {
        let base = tempfile::tempdir().unwrap();
        fs::create_dir_all(base.path().join("nope")).unwrap();
        let preferred = base.path().join("preferred-missing");
        assert_eq!(
            registry_cache_folder(base.path(), "nope", preferred.clone()).unwrap(),
            preferred
        );
    }

    #[test]
    fn registry_cache_returns_preferred_when_no_candidate_folder_exists() {
        let base = tempfile::tempdir().unwrap();
        let preferred = base.path().join("preferred-missing");
        assert_eq!(
            registry_cache_folder(base.path(), "all-MiniLM-L6-v2", preferred.clone()).unwrap(),
            preferred
        );
    }

    #[test]
    fn registry_cache_selects_exact_minilm_alias_folder() {
        let base = tempfile::tempdir().unwrap();
        fs::create_dir_all(base.path().join("all-MiniLM-L6-v2")).unwrap();
        let preferred = base.path().join("preferred-missing");
        assert_eq!(
            registry_cache_folder(base.path(), "all-MiniLM-L6-v2", preferred).unwrap(),
            base.path().join("all-MiniLM-L6-v2")
        );
    }

    #[test]
    fn registry_cache_selects_sentence_transformers_alias_folder() {
        let base = tempfile::tempdir().unwrap();
        let folder = base.path().join("sentence-transformers_all-MiniLM-L6-v2");
        fs::create_dir_all(&folder).unwrap();
        let preferred = base.path().join("preferred-missing");
        assert_eq!(
            registry_cache_folder(
                base.path(),
                "sentence-transformers/all-MiniLM-L6-v2",
                preferred
            )
            .unwrap(),
            folder
        );
    }

    #[test]
    fn registry_cache_selects_debug_name_folder_for_registry_model() {
        let base = tempfile::tempdir().unwrap();
        let folder = base.path().join("AllMiniLML6V2");
        fs::create_dir_all(&folder).unwrap();
        let preferred = base.path().join("preferred-missing");
        assert_eq!(
            registry_cache_folder(base.path(), "allminilml6v2", preferred).unwrap(),
            folder
        );
    }

    #[test]
    fn registry_cache_selects_registry_code_folder() {
        let base = tempfile::tempdir().unwrap();
        let folder = base.path().join("Qdrant_all-MiniLM-L6-v2-onnx");
        fs::create_dir_all(&folder).unwrap();
        let preferred = base.path().join("preferred-missing");
        assert_eq!(
            registry_cache_folder(base.path(), "Qdrant/all-MiniLM-L6-v2-onnx", preferred).unwrap(),
            folder
        );
    }

    #[test]
    fn registry_cache_selects_bge_baseline_alias_folder() {
        let base = tempfile::tempdir().unwrap();
        let folder = base.path().join("BAAI_bge-small-en-v1.5");
        fs::create_dir_all(&folder).unwrap();
        let preferred = base.path().join("preferred-missing");
        assert_eq!(
            registry_cache_folder(base.path(), "BAAI/bge-small-en-v1.5", preferred).unwrap(),
            folder
        );
    }

    #[test]
    fn registry_cache_rejects_two_candidate_folders_with_exact_message() {
        let base = tempfile::tempdir().unwrap();
        fs::create_dir_all(base.path().join("AllMiniLML6V2")).unwrap();
        fs::create_dir_all(base.path().join("all-MiniLM-L6-v2")).unwrap();
        let preferred = base.path().join("preferred-missing");
        let error = registry_cache_folder(base.path(), "all-MiniLM-L6-v2", preferred).unwrap_err();
        assert_eq!(
            error,
            "Multiple cache folders identify model all-MiniLM-L6-v2. Select an unambiguous cache name or remove duplicate caches."
        );
    }

    fn minilm_info() -> fastembed::ModelInfo<EmbeddingModel> {
        TextEmbedding::list_supported_models()
            .into_iter()
            .find(|info| info.model == EmbeddingModel::AllMiniLML6V2)
            .unwrap()
    }

    const MINILM_REQUIRED: [&str; 5] = [
        "model.onnx",
        "tokenizer.json",
        "config.json",
        "special_tokens_map.json",
        "tokenizer_config.json",
    ];

    fn write_cache(folder: &Path, reference: &str, files: &[&str]) -> PathBuf {
        let repository = folder.join("models--Qdrant--all-MiniLM-L6-v2-onnx");
        let snapshot = repository.join("snapshots").join("revision-one");
        fs::create_dir_all(repository.join("refs")).unwrap();
        fs::create_dir_all(&snapshot).unwrap();
        fs::write(repository.join("refs").join("main"), reference).unwrap();
        for name in files {
            fs::write(snapshot.join(name), b"model-bytes").unwrap();
        }
        folder.to_path_buf()
    }

    fn load_error(folder: &Path) -> String {
        match load_cached_model(folder, &minilm_info(), "all-MiniLM-L6-v2") {
            Ok(_) => panic!("incomplete cache was loaded"),
            Err(error) => error,
        }
    }

    #[test]
    fn complete_cache_loads_onnx_bytes_pooling_and_output_key() {
        let base = tempfile::tempdir().unwrap();
        let folder = write_cache(base.path(), "revision-one\n", &MINILM_REQUIRED);
        let info = minilm_info();
        let user = load_cached_model(&folder, &info, "all-MiniLM-L6-v2").unwrap();
        assert_eq!(user.onnx_file, b"model-bytes");
        assert_eq!(
            format!("{:?}", user.pooling),
            format!(
                "{:?}",
                TextEmbedding::get_default_pooling_method(&info.model)
            )
        );
        assert_eq!(
            format!("{:?}", user.output_key),
            format!("{:?}", info.output_key)
        );
    }

    #[test]
    fn cache_missing_any_required_file_reports_incomplete_cache() {
        for missing in MINILM_REQUIRED {
            let base = tempfile::tempdir().unwrap();
            let remaining: Vec<&str> = MINILM_REQUIRED
                .into_iter()
                .filter(|name| *name != missing)
                .collect();
            let folder = write_cache(base.path(), "revision-one", &remaining);
            assert_eq!(
                load_error(&folder),
                incomplete("all-MiniLM-L6-v2", &folder),
                "missing {missing}"
            );
        }
    }

    #[test]
    fn cache_without_refs_main_reports_incomplete_cache() {
        let base = tempfile::tempdir().unwrap();
        assert_eq!(
            load_error(base.path()),
            incomplete("all-MiniLM-L6-v2", base.path())
        );
    }

    #[test]
    fn cache_with_unsafe_or_blank_revision_reports_incomplete_cache() {
        for reference in ["", "   ", "a/b", "a\\b", "c:d", ".", ".."] {
            let base = tempfile::tempdir().unwrap();
            let folder = write_cache(base.path(), reference, &MINILM_REQUIRED);
            assert_eq!(
                load_error(&folder),
                incomplete("all-MiniLM-L6-v2", &folder),
                "reference {reference:?}"
            );
        }
    }

    #[test]
    fn cache_dot_or_dotdot_revision_cannot_point_at_snapshot_root_or_repository() {
        for reference in [".", "..", "", "   "] {
            let base = tempfile::tempdir().unwrap();
            let folder = write_cache(base.path(), reference, &[]);
            let repository = folder.join("models--Qdrant--all-MiniLM-L6-v2-onnx");
            let root = if reference == ".." {
                repository.clone()
            } else {
                repository.join("snapshots")
            };
            for name in MINILM_REQUIRED {
                fs::write(root.join(name), b"model-bytes").unwrap();
            }
            assert_eq!(
                load_error(&folder),
                incomplete("all-MiniLM-L6-v2", &folder),
                "reference {reference}"
            );
        }
    }

    #[test]
    fn cache_revision_with_path_separators_cannot_reach_nested_snapshot() {
        for reference in ["a/b", "a\\b"] {
            let base = tempfile::tempdir().unwrap();
            let folder = write_cache(base.path(), reference, &[]);
            let repository = folder.join("models--Qdrant--all-MiniLM-L6-v2-onnx");
            let nested = repository.join("snapshots").join("a").join("b");
            fs::create_dir_all(&nested).unwrap();
            for name in MINILM_REQUIRED {
                fs::write(nested.join(name), b"model-bytes").unwrap();
            }
            assert_eq!(
                load_error(&folder),
                incomplete("all-MiniLM-L6-v2", &folder),
                "reference {reference}"
            );
        }
    }

    #[test]
    fn cache_revision_is_trimmed_before_use() {
        let base = tempfile::tempdir().unwrap();
        let folder = write_cache(base.path(), "  revision-one \n", &MINILM_REQUIRED);
        assert!(load_cached_model(&folder, &minilm_info(), "all-MiniLM-L6-v2").is_ok());
    }

    #[test]
    fn additional_model_files_are_required_and_attached_as_initializers() {
        let base = tempfile::tempdir().unwrap();
        let folder = write_cache(base.path(), "revision-one", &MINILM_REQUIRED);
        let mut info = minilm_info();
        info.additional_files.push("extra.data".into());
        match load_cached_model(&folder, &info, "all-MiniLM-L6-v2") {
            Ok(_) => panic!("missing additional file was loaded"),
            Err(error) => assert_eq!(error, incomplete("all-MiniLM-L6-v2", &folder)),
        }
        let snapshot = folder
            .join("models--Qdrant--all-MiniLM-L6-v2-onnx")
            .join("snapshots")
            .join("revision-one");
        fs::write(snapshot.join("extra.data"), b"extra-bytes").unwrap();
        let user = load_cached_model(&folder, &info, "all-MiniLM-L6-v2").unwrap();
        assert_eq!(user.external_initializers.len(), 1);
        assert_eq!(user.external_initializers[0].file_name, "extra.data");
        assert_eq!(user.external_initializers[0].buffer, b"extra-bytes");
    }

    #[cfg(windows)]
    #[test]
    fn extended_path_keeps_short_absolute_paths_including_the_limit() {
        assert_eq!(
            extended_path(Path::new(r"C:\models")),
            PathBuf::from(r"C:\models")
        );
        let at_limit = format!(r"C:\{}", "a".repeat(177));
        assert_eq!(at_limit.len(), 180);
        assert_eq!(
            extended_path(Path::new(&at_limit)),
            PathBuf::from(&at_limit)
        );
    }

    #[cfg(windows)]
    #[test]
    fn extended_path_prefixes_long_drive_paths() {
        let long = format!(r"C:\{}", "a".repeat(178));
        assert_eq!(
            extended_path(Path::new(&long)),
            PathBuf::from(format!(r"\\?\{long}"))
        );
    }

    #[cfg(windows)]
    #[test]
    fn extended_path_prefixes_long_unc_paths_as_unc() {
        let long = format!(r"\\server\share\{}", "a".repeat(170));
        assert_eq!(
            extended_path(Path::new(&long)),
            PathBuf::from(format!(r"\\?\UNC\{}", &long[2..]))
        );
    }

    #[cfg(windows)]
    #[test]
    fn extended_path_leaves_existing_extended_prefix_and_relative_paths_unchanged() {
        let extended = format!(r"\\?\C:\{}", "a".repeat(180));
        assert_eq!(
            extended_path(Path::new(&extended)),
            PathBuf::from(&extended)
        );
        let relative = format!(r"models\{}", "a".repeat(180));
        assert_eq!(
            extended_path(Path::new(&relative)),
            PathBuf::from(&relative)
        );
    }
}
