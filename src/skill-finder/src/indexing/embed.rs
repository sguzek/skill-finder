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
        "local" => {
            validate_local_encoder(&config.model, &config.options)?;
            LocalEmbedder::new(root).map(|mut provider| { provider.dimension = Some(LOCAL_DIMENSIONS); Box::new(provider) as _ })
        },
        "ollama" => {
            let model = config.ollama_model.as_deref().filter(|v| !v.is_empty())
                .ok_or_else(|| "The Ollama model is missing. Set embedding.ollama_model in skill-finder.toml.".to_owned())?;
            RemoteEmbedder::new("ollama", &config.ollama_url, model, None, RemoteKind::Ollama, sleeper)
                .map(|mut provider| { provider.dimension = config.options.dimensions; provider.options = config.options.clone(); Box::new(provider) as _ })
        }
        "api" => {
            let endpoint = config.api_url.as_deref().filter(|v| !v.is_empty())
                .ok_or_else(|| "The API endpoint is missing. Set embedding.api_url in skill-finder.toml.".to_owned())?;
            let env_name = config.api_key_env.as_deref().filter(|v| !v.is_empty())
                .ok_or_else(|| "The API key environment variable is missing. Set embedding.api_key_env in skill-finder.toml.".to_owned())?;
            let key = std::env::var(env_name)
                .map_err(|_| format!("The API credential in environment variable {env_name} is unavailable. Set that environment variable and retry."))?;
            if key.trim().is_empty() {
                return Err(format!("The API credential in environment variable {env_name} is empty. Set that environment variable and retry."));
            }
            RemoteEmbedder::new("api", endpoint, &config.model, Some(key), RemoteKind::Api, sleeper)
                .map(|mut provider| { provider.dimension = config.options.dimensions; provider.options = config.options.clone(); Box::new(provider) as _ })
        }
        _ => Err("The embedding provider is unsupported. Set embedding.provider to local, ollama, api, or cli.".to_owned()),
    }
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
        .map_err(|_| format!("Cached model {model} is incomplete at {}. Restore the complete original cache. For the application-owned encoder, move the incomplete cache aside and run skill-finder rebuild to reacquire it.", folder.display()))?;
    let revision = reference.trim();
    if revision.is_empty()
        || revision.contains(['/', '\\', ':'])
        || revision == "."
        || revision == ".."
    {
        return Err(format!(
            "Cached model {model} is incomplete at {}. Restore the complete original cache. For the application-owned encoder, move the incomplete cache aside and run skill-finder rebuild to reacquire it.",
            folder.display()
        ));
    }
    let snapshot = model_repository.join("snapshots").join(revision);
    let onnx_file = read_cached_file(&model_repository, &snapshot, &info.model_file)
        .map_err(|_| format!("Cached model {model} is incomplete at {}. Restore the complete original cache. For the application-owned encoder, move the incomplete cache aside and run skill-finder rebuild to reacquire it.", folder.display()))?;
    let tokenizer_files = TokenizerFiles {
        tokenizer_file: read_cached_file(&model_repository, &snapshot, "tokenizer.json")
            .map_err(|_| format!("Cached model {model} is incomplete at {}. Restore the complete original cache. For the application-owned encoder, move the incomplete cache aside and run skill-finder rebuild to reacquire it.", folder.display()))?,
        config_file: read_cached_file(&model_repository, &snapshot, "config.json")
            .map_err(|_| format!("Cached model {model} is incomplete at {}. Restore the complete original cache. For the application-owned encoder, move the incomplete cache aside and run skill-finder rebuild to reacquire it.", folder.display()))?,
        special_tokens_map_file: read_cached_file(
            &model_repository,
            &snapshot,
            "special_tokens_map.json",
        )
        .map_err(|_| format!("Cached model {model} is incomplete at {}. Restore the complete original cache. For the application-owned encoder, move the incomplete cache aside and run skill-finder rebuild to reacquire it.", folder.display()))?,
        tokenizer_config_file: read_cached_file(
            &model_repository,
            &snapshot,
            "tokenizer_config.json",
        )
        .map_err(|_| format!("Cached model {model} is incomplete at {}. Restore the complete original cache. For the application-owned encoder, move the incomplete cache aside and run skill-finder rebuild to reacquire it.", folder.display()))?,
    };
    let mut user_model = UserDefinedEmbeddingModel::new(onnx_file, tokenizer_files)
        .with_quantization(TextEmbedding::get_quantization_mode(&info.model));
    if let Some(pooling) = TextEmbedding::get_default_pooling_method(&info.model) {
        user_model = user_model.with_pooling(pooling);
    }
    for file in &info.additional_files {
        let bytes = read_cached_file(&model_repository, &snapshot, file)
            .map_err(|_| format!("Cached model {model} is incomplete at {}. Restore the complete original cache. For the application-owned encoder, move the incomplete cache aside and run skill-finder rebuild to reacquire it.", folder.display()))?;
        user_model = user_model.with_external_initializer(file.clone(), bytes);
    }
    user_model.output_key = info.output_key.clone();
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

fn registry_cache_folder(base: &Path, model: &str, preferred: PathBuf) -> Result<PathBuf, String> {
    if preferred.is_dir() {
        return Ok(preferred);
    }
    let selected = TextEmbedding::list_supported_models()
        .into_iter()
        .find(|info| {
            info.model_code.eq_ignore_ascii_case(model)
                || format!("{:?}", info.model).eq_ignore_ascii_case(model)
                || (info.model == EmbeddingModel::BGESmallENV15Q
                    && model.eq_ignore_ascii_case("BAAI/bge-small-en-v1.5"))
                || (info.model == EmbeddingModel::AllMiniLML6V2
                    && matches!(
                        model,
                        "all-MiniLM-L6-v2" | "sentence-transformers/all-MiniLM-L6-v2"
                    ))
        });
    let Some(info) = selected else {
        return Ok(preferred);
    };
    let mut names = vec![info.model_code.clone(), format!("{:?}", info.model)];
    if info.model == EmbeddingModel::AllMiniLML6V2 {
        names.extend([
            "all-MiniLM-L6-v2".into(),
            "sentence-transformers/all-MiniLM-L6-v2".into(),
        ]);
    }
    if info.model == EmbeddingModel::BGESmallENV15Q {
        names.push("BAAI/bge-small-en-v1.5".into());
    }
    let mut paths: Vec<_> = names
        .into_iter()
        .map(|name| base.join(sanitise_model_name(&name)))
        .filter(|path| path.is_dir())
        .collect();
    paths.sort();
    paths.dedup();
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
        fs::create_dir_all(&models_root).map_err(|_| "The local model cache folder cannot be created. Check access to the models directory beside the executable.".to_owned())?;
        if partial.exists() {
            ensure_child(&models_root, &partial)?;
            fs::remove_dir_all(&partial).map_err(|_| "An incomplete local model cache could not be removed. Check access to the models directory beside the executable.".to_owned())?;
        }
        if folder.exists() {
            return validate_cache(&folder, model).map(|model| Self {
                model,
                dimension: None,
            });
        }
        fs::create_dir_all(&partial).map_err(|_| "The local model cache folder cannot be created. Check access to the models directory beside the executable.".to_owned())?;
        println!("Download starting: {model} (Qdrant/bge-small-en-v1.5-onnx-Q)");
        debug("acquiring application-owned local model into partial cache");
        let options = TextInitOptions::new(embedding_model.clone())
            .with_cache_dir(partial.clone())
            .with_show_download_progress(false);
        let model_obj = TextEmbedding::try_new(options)
            .map_err(|_| format!("The local model '{model}' could not be loaded or acquired. Check network access and the models directory beside the executable."))?;
        drop(model_obj);
        fs::rename(&partial, &folder).map_err(|_| "The downloaded local model could not be finalized. Check access to the models directory beside the executable.".to_owned())?;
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
            Err(_) => texts.iter().map(|_| Err("The local model failed to embed a batch. Check the cached model files in the models directory beside the executable.".into())).collect(),
        }
    }
    fn embed(&mut self, text: &str) -> Result<Vec<f32>, String> {
        let vectors = self.model.embed([text], None).map_err(|_| "The local model failed to embed text. Check the cached model files in the models directory beside the executable.".to_owned())?;
        checked_vector(vectors.into_iter().next().ok_or_else(|| "The local model returned no embedding. Check the cached model files in the models directory beside the executable.".to_owned())?, &mut self.dimension, "local")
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
        let target = match self.kind {
            RemoteKind::Ollama => format!("{}/api/embed", self.endpoint),
            RemoteKind::Api => self.endpoint.clone(),
        };
        for (attempt, retry_delay) in RETRY_DELAYS
            .iter()
            .copied()
            .map(Some)
            .chain(std::iter::once(None))
            .enumerate()
        {
            if attempt > 0 {
                self.retries.retry_requests += 1;
                if attempt == 1 {
                    self.retries.retried_skills += texts.len();
                }
            }
            let payload = protocol::request_body(
                &self.model,
                texts,
                self.options.dimensions,
                &self.options.document_parameters,
                matches!(self.kind, RemoteKind::Api),
            );
            let mut request = self.client.post(&target).json(&payload);
            if let Some(key) = &self.key {
                request = request.bearer_auth(key);
            }
            let response = request.send();
            match response {
                Ok(response) if response.status().is_success() => {
                    let body = response.json::<serde_json::Value>().map_err(|_| "The embedding provider returned invalid JSON. Check its response format.".to_owned())?;
                    return match self.kind {
                        RemoteKind::Api => protocol::api_vectors(&body, texts.len()),
                        RemoteKind::Ollama => protocol::ordered_vectors(&body, texts.len()),
                    };
                }
                Ok(response) => {
                    let status = response.status();
                    if (status.is_client_error() && status.as_u16() != 429)
                        || status.is_redirection()
                    {
                        return Err(format!(
                            "The {} provider rejected the embedding request (HTTP {}). Check its endpoint, model, and credentials.",
                            self.provider,
                            status.as_u16()
                        ));
                    }
                    if attempt == RETRY_DELAYS.len() {
                        break;
                    }
                    let delay = if status.as_u16() == 429 {
                        response
                            .headers()
                            .get(reqwest::header::RETRY_AFTER)
                            .and_then(|h| h.to_str().ok())
                            .and_then(|s| s.parse::<u64>().ok())
                            .map(Duration::from_secs)
                            .unwrap_or(Duration::from_secs(60))
                    } else {
                        retry_delay.unwrap_or_default()
                    };
                    debug(&format!(
                        "{} provider retry {} in {} seconds after HTTP {}",
                        self.provider,
                        attempt + 1,
                        delay.as_secs(),
                        status.as_u16()
                    ));
                    (self.sleeper)(delay);
                }
                Err(_) => {
                    if attempt == RETRY_DELAYS.len() {
                        break;
                    }
                    let delay = retry_delay.unwrap_or_default();
                    debug(&format!(
                        "{} provider retry {} in {} seconds after connection failure",
                        self.provider,
                        attempt + 1,
                        delay.as_secs()
                    ));
                    (self.sleeper)(delay);
                }
            }
        }
        Err(format!(
            "The {} provider failed after three retries. Check service availability and retry the index build.",
            self.provider
        ))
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

fn suffixed_path(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_owned();
    value.push(suffix);
    PathBuf::from(value)
}

#[cfg(windows)]
fn extended_path(path: &Path) -> PathBuf {
    let value = path.to_string_lossy();
    if value.len() <= 180 || value.starts_with(r"\\?\") || !path.is_absolute() {
        return path.to_path_buf();
    }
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
        return Err("The local model cache path is outside the models directory beside the executable. Check the configured model identifier.".to_owned());
    }
    Ok(())
}

/// Create a provider with adapter temporary files scoped to the selected output file.
pub fn create_at(
    root: &Path,
    output: &Path,
    config: &EmbeddingConfig,
) -> Result<Box<dyn Embedder>, String> {
    if config.provider == "cli" {
        return cli::CliEmbedder::new_at(&crate::indexing::publication::state_dir(output), config)
            .map(|provider| Box::new(provider) as _);
    }
    create(root, config)
}
