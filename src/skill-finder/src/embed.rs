//! Query embedding providers for the finder.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    thread,
    time::Duration,
};

use fastembed::{
    EmbeddingModel, InitOptionsUserDefined, TextEmbedding, TokenizerFiles,
    UserDefinedEmbeddingModel,
};
use reqwest::blocking::Client;

use crate::{
    config::{EmbeddingConfig, EmbeddingOptions},
    errors,
};

#[path = "provider_protocol.rs"]
mod protocol;

const RETRY_DELAYS: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(4),
    Duration::from_secs(15),
];
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);

/// Produces one embedding vector for the supplied query text.
pub trait Embedder {
    /// Returns a non-empty, finite vector with stable dimensions for this provider.
    fn embed(&mut self, text: &str) -> Result<Vec<f32>, String>;

    /// Returns tokens in the same order as the supplied text.
    fn tokens(&self, text: &str) -> Result<Vec<String>, String> {
        Ok(text.split_whitespace().map(str::to_owned).collect())
    }

    /// Names the tokenization method used by [`Embedder::tokens`].
    fn tokenization(&self) -> &'static str {
        "normalized-words"
    }
}

/// Creates the configured local, Ollama, or API embedding provider.
pub fn create(root: &Path, settings: &EmbeddingConfig) -> Result<Box<dyn Embedder>, String> {
    create_with_sleeper(root, settings, Arc::new(thread::sleep))
}

pub(crate) fn create_with_sleeper(
    root: &Path,
    settings: &EmbeddingConfig,
    sleeper: Arc<dyn Fn(Duration) + Send + Sync>,
) -> Result<Box<dyn Embedder>, String> {
    match settings.provider.as_str() {
        "local" => LocalEmbedder::new(root, &settings.model).map(|mut provider| { provider.dimension = settings.options.dimensions; Box::new(provider) as _ }),
        "ollama" => {
            let model = settings.ollama_model.as_deref().filter(|value| !value.trim().is_empty())
                .ok_or_else(|| "The Ollama model is missing. Set embedding.ollama_model in skill-finder.toml.".to_owned())?;
            RemoteEmbedder::new("ollama", &settings.ollama_url, model, None, RemoteKind::Ollama, sleeper)
                .map(|mut provider| { provider.dimension = settings.options.dimensions; provider.options = settings.options.clone(); Box::new(provider) as _ })
        }
        "api" => {
            let endpoint = settings.api_url.as_deref().filter(|value| !value.trim().is_empty())
                .ok_or_else(|| "The API endpoint is missing. Set embedding.api_url in skill-finder.toml.".to_owned())?;
            let env_name = settings.api_key_env.as_deref().filter(|value| !value.trim().is_empty())
                .ok_or_else(|| "The API key environment variable is missing. Set embedding.api_key_env in skill-finder.toml.".to_owned())?;
            let key = std::env::var(env_name).ok().filter(|value| !value.trim().is_empty())
                .ok_or_else(|| errors::api_key(env_name))?;
            RemoteEmbedder::new("api", endpoint, &settings.model, Some(key), RemoteKind::Api, sleeper)
                .map(|mut provider| { provider.dimension = settings.options.dimensions; provider.options = settings.options.clone(); Box::new(provider) as _ })
        }
        _ => Err("The embedding provider is unsupported. Set embedding.provider to local, ollama, or api.".to_owned()),
    }
}

/// Sanitises a model identifier into the shared on-disk cache folder name.
pub fn sanitise_model_name(model: &str) -> String {
    model
        .replace(['/', '\\'], "_")
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | '-')
        })
        .collect()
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
    fn new(root: &Path, model: &str) -> Result<Self, String> {
        let managed = crate::managed_model::folder(root, model)?;
        if managed.join("model-bundle.json").exists()
            && !PathBuf::from(format!("{}.partial", managed.display())).exists()
        {
            initialize_runtime()?;
            return crate::managed_model::activate(&managed).map(|model| Self {
                model,
                dimension: None,
            });
        }
        let info = resolve_model(model).ok_or_else(|| {
            format!("The local model '{model}' is not supported by fastembed. Choose a supported ONNX model in embedding.model.")
        })?;
        let folder =
            registry_cache_folder(&root.join("models"), model, model_cache_path(root, model)?)?;
        if !folder.is_dir() {
            return Err(errors::missing_model(model, &folder));
        }
        initialize_runtime()?;
        let user_model = load_cached_model(&folder, &info, model)?;
        let embedding =
            TextEmbedding::try_new_from_user_defined(user_model, InitOptionsUserDefined::new())
                .map_err(|_| errors::missing_model(model, &folder))?;
        Ok(Self {
            model: embedding,
            dimension: None,
        })
    }
}

fn resolve_model(model: &str) -> Option<fastembed::ModelInfo<EmbeddingModel>> {
    let is_bge_baseline = model.eq_ignore_ascii_case("BAAI/bge-small-en-v1.5");
    let is_minilm_default = model.eq_ignore_ascii_case("all-MiniLM-L6-v2")
        || model.eq_ignore_ascii_case("sentence-transformers/all-MiniLM-L6-v2");
    TextEmbedding::list_supported_models()
        .into_iter()
        .find(|info| {
            (is_bge_baseline && info.model == EmbeddingModel::BGESmallENV15Q)
                || (is_minilm_default && info.model == EmbeddingModel::AllMiniLML6V2)
                || info.model_code.eq_ignore_ascii_case(model)
                || format!("{:?}", info.model).eq_ignore_ascii_case(model)
        })
}

fn model_cache_path(root: &Path, model: &str) -> Result<PathBuf, String> {
    let name = sanitise_model_name(model);
    if name.is_empty() || matches!(name.as_str(), "." | "..") {
        return Err("The local model identifier has no safe cache folder name. Set embedding.model to a supported model identifier.".to_owned());
    }
    Ok(extended_path(root).join("models").join(name))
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

fn load_cached_model(
    folder: &Path,
    info: &fastembed::ModelInfo<EmbeddingModel>,
    model: &str,
) -> Result<UserDefinedEmbeddingModel, String> {
    let model_repository = folder.join(format!("models--{}", info.model_code.replace('/', "--")));
    let reference = fs::read_to_string(model_repository.join("refs").join("main"))
        .map_err(|_| errors::missing_model(model, folder))?;
    let revision = reference.trim();
    if revision.is_empty()
        || revision.contains(['/', '\\', ':'])
        || revision == "."
        || revision == ".."
    {
        return Err(errors::missing_model(model, folder));
    }
    let snapshot = model_repository.join("snapshots").join(revision);
    let onnx_file = read_cached_file(&model_repository, &snapshot, &info.model_file)
        .map_err(|_| errors::missing_model(model, folder))?;
    let tokenizer_files = TokenizerFiles {
        tokenizer_file: read_cached_file(&model_repository, &snapshot, "tokenizer.json")
            .map_err(|_| errors::missing_model(model, folder))?,
        config_file: read_cached_file(&model_repository, &snapshot, "config.json")
            .map_err(|_| errors::missing_model(model, folder))?,
        special_tokens_map_file: read_cached_file(
            &model_repository,
            &snapshot,
            "special_tokens_map.json",
        )
        .map_err(|_| errors::missing_model(model, folder))?,
        tokenizer_config_file: read_cached_file(
            &model_repository,
            &snapshot,
            "tokenizer_config.json",
        )
        .map_err(|_| errors::missing_model(model, folder))?,
    };
    let mut user_model = UserDefinedEmbeddingModel::new(onnx_file, tokenizer_files)
        .with_quantization(TextEmbedding::get_quantization_mode(&info.model));
    if let Some(pooling) = TextEmbedding::get_default_pooling_method(&info.model) {
        user_model = user_model.with_pooling(pooling);
    }
    for file in &info.additional_files {
        let bytes = read_cached_file(&model_repository, &snapshot, file)
            .map_err(|_| errors::missing_model(model, folder))?;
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

#[cfg(all(windows, target_env = "gnu"))]
fn initialize_runtime() -> Result<(), String> {
    static INITIALIZED: OnceLock<Result<(), String>> = OnceLock::new();
    INITIALIZED.get_or_init(initialize_runtime_once).clone()
}

#[cfg(all(windows, target_env = "gnu"))]
fn initialize_runtime_once() -> Result<(), String> {
    let path = std::env::var_os("ORT_DYLIB_PATH")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok().and_then(|path| path.parent().map(|dir| dir.join("onnxruntime.dll"))))
        .ok_or_else(|| "The ONNX Runtime library path cannot be determined. Set ORT_DYLIB_PATH to the runtime DLL path or place onnxruntime.dll beside the executable.".to_owned())?;
    if !path.is_file() {
        return Err(format!(
            "The ONNX Runtime library {} is missing. Set ORT_DYLIB_PATH to a compatible runtime DLL or place onnxruntime.dll beside the executable.",
            path.display()
        ));
    }
    ort::init_from(&path)
        .map_err(|_| format!("The ONNX Runtime library {} could not be loaded. Check that it is a compatible Windows GNU runtime DLL and set ORT_DYLIB_PATH to its path.", path.display()))?
        .with_logger(silent_ort_logger())
        .with_telemetry(false)
        .commit();
    Ok(())
}

#[cfg(not(all(windows, target_env = "gnu")))]
fn initialize_runtime() -> Result<(), String> {
    static INITIALIZED: OnceLock<()> = OnceLock::new();
    INITIALIZED.get_or_init(|| {
        ort::init()
            .with_logger(silent_ort_logger())
            .with_telemetry(false)
            .commit();
    });
    Ok(())
}

fn silent_ort_logger() -> ort::logging::LoggerFunction {
    Arc::new(|_level, _category, _id, _location, _message| {})
}

impl Embedder for LocalEmbedder {
    fn embed(&mut self, text: &str) -> Result<Vec<f32>, String> {
        let vectors = self.model.embed([text], None)
            .map_err(|_| "The local model failed to embed the query. Check the cached model files in the models directory beside the executable.".to_owned())?;
        let vector = vectors.into_iter().next()
            .ok_or_else(|| "The local model returned no embedding. Check the cached model files in the models directory beside the executable.".to_owned())?;
        checked_vector(vector, &mut self.dimension, "local")
    }

    fn tokens(&self, text: &str) -> Result<Vec<String>, String> {
        self.model
            .tokenizer
            .encode(text, true)
            .map(|encoding| encoding.get_tokens().to_vec())
            .map_err(|_| {
                "The local tokenizer could not process the query. Check the cached model files in the models directory beside the executable."
                    .to_owned()
            })
    }

    fn tokenization(&self) -> &'static str {
        "local-model"
    }
}

#[derive(Clone, Copy)]
enum RemoteKind {
    Ollama,
    Api,
}

struct RemoteEmbedder {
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
        let client = Client::builder().timeout(HTTP_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none()).build()
            .map_err(|_| format!("The {provider} HTTP client could not be initialized. Check the provider configuration and network environment."))?;
        Ok(Self {
            options: EmbeddingOptions::default(),
            provider,
            endpoint: endpoint.trim_end_matches('/').to_owned(),
            model: model.to_owned(),
            key,
            kind,
            client,
            dimension: None,
            sleeper,
        })
    }

    fn request(&self, text: &str) -> Result<Vec<f32>, String> {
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
            match self.send(&target, text) {
                Ok(response) if response.status().is_success() => return self.parse(response),
                Ok(response) => self.handle_status(response, attempt, retry_delay)?,
                Err(()) => self.handle_connection(attempt, retry_delay)?,
            }
        }
        Err(format!(
            "The {} provider failed after three retries. Check service availability and retry the search.",
            self.provider
        ))
    }

    fn send(&self, target: &str, text: &str) -> Result<reqwest::blocking::Response, ()> {
        let payload = protocol::request_body(
            &self.model,
            &[text.to_owned()],
            self.options.dimensions,
            &self.options.query_parameters,
            matches!(self.kind, RemoteKind::Api),
        );
        let mut request = self.client.post(target).json(&payload);
        if let Some(key) = &self.key {
            request = request.bearer_auth(key);
        }
        request.send().map_err(|_| ())
    }

    fn parse(&self, response: reqwest::blocking::Response) -> Result<Vec<f32>, String> {
        let body = response.json::<serde_json::Value>().map_err(|_| {
            "The embedding provider returned invalid JSON. Check its response format.".to_owned()
        })?;
        let vectors = match self.kind {
            RemoteKind::Api => protocol::api_vectors(&body, 1),
            RemoteKind::Ollama => protocol::ordered_vectors(&body, 1),
        }?;
        vectors.into_iter().next().ok_or_else(|| {
            "The embedding provider returned no vector. Check its response format.".to_owned()
        })
    }

    fn handle_status(
        &self,
        response: reqwest::blocking::Response,
        attempt: usize,
        retry_delay: Option<Duration>,
    ) -> Result<(), String> {
        let status = response.status();
        if (status.is_client_error() && status.as_u16() != 429) || status.is_redirection() {
            return Err(format!(
                "The {} provider rejected the embedding request (HTTP {}). Check its endpoint, model, and credentials.",
                self.provider,
                status.as_u16()
            ));
        }
        if attempt == RETRY_DELAYS.len() {
            return Ok(());
        }
        let delay = if status.as_u16() == 429 {
            response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse::<u64>().ok())
                .map(Duration::from_secs)
                .unwrap_or(Duration::from_secs(60))
        } else {
            retry_delay.unwrap_or_default()
        };
        (self.sleeper)(delay);
        Ok(())
    }

    fn handle_connection(
        &self,
        attempt: usize,
        retry_delay: Option<Duration>,
    ) -> Result<(), String> {
        if attempt == RETRY_DELAYS.len() {
            return Ok(());
        }
        (self.sleeper)(retry_delay.unwrap_or_default());
        Ok(())
    }
}

impl Embedder for RemoteEmbedder {
    fn embed(&mut self, text: &str) -> Result<Vec<f32>, String> {
        checked_vector(self.request(text)?, &mut self.dimension, self.provider)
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
