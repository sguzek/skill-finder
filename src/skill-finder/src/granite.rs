//! Shared inference and cache handling for the application-owned Granite export.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

use fastembed::{
    InitOptionsUserDefined, OutputKey, TextEmbedding, TokenizerFiles, UserDefinedEmbeddingModel,
};
use hf_hub::{Repo, RepoType, api::sync::ApiBuilder};
use serde_json::{Value, json};

/// Published identity of the built-in local encoder.
pub(crate) const MODEL: &str = "ibm-granite/granite-embedding-small-english-r2";
/// Repository containing the unquantized ONNX export.
pub(crate) const REPOSITORY: &str = "onnx-community/granite-embedding-small-english-r2-ONNX";
/// Number of elements in each sentence vector.
pub(crate) const DIMENSIONS: usize = 384;
pub(crate) const PREPROCESSING_VERSION: u64 = 2;
pub(crate) const BATCH_SIZE: usize = 32;

// Pin the benchmarked export so rebuilding with the same identity cannot change embedding spaces.
const REVISION: &str = "1dc7835ba0cb9c76a3618d0bf0c427c97671b3c8";
const MAX_TOKENS: usize = 8192;
const GRAPH: &str = "onnx/model.onnx";
const EXTERNAL_DATA: &str = "onnx/model.onnx_data";
const TOKENIZER: &str = "tokenizer.json";
const CONFIG: &str = "config.json";
const SPECIAL_TOKENS: &str = "special_tokens_map.json";
const TOKENIZER_CONFIG: &str = "tokenizer_config.json";

/// The exact embedding identity published by indexing and required for search.
pub(crate) fn identity() -> Value {
    json!({
        "model": MODEL,
        "dimensions": DIMENSIONS,
        "preprocessing_version": PREPROCESSING_VERSION,
    })
}

/// Validate recorded identity independently of which encoder produced the vectors.
pub(crate) fn valid_identity(identity: &Value) -> bool {
    identity.as_object().is_some_and(|fields| fields.len() == 3)
        && identity["model"]
            .as_str()
            .is_some_and(|model| !model.trim().is_empty())
        && identity["dimensions"].as_u64().is_some_and(|size| size > 0)
        && identity["preprocessing_version"]
            .as_u64()
            .is_some_and(|version| version > 0)
}

/// Resolve the built-in encoder's cache folder beside the selected index.
pub(crate) fn model_folder(index_directory: &Path) -> PathBuf {
    let name: String = MODEL
        .replace(['/', '\\'], "_")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
        .collect();
    extended_path(&index_directory.join("models").join(name))
}

#[cfg(windows)]
fn extended_path(path: &Path) -> PathBuf {
    let value = path.to_string_lossy();
    if value.len() <= 180 || value.starts_with(r"\\?\") || !path.is_absolute() {
        return path.to_path_buf();
    }
    match value.strip_prefix(r"\\") {
        Some(unc) => PathBuf::from(format!(r"\\?\UNC\{unc}")),
        None => PathBuf::from(format!(r"\\?\{value}")),
    }
}

#[cfg(not(windows))]
fn extended_path(path: &Path) -> PathBuf {
    path.to_path_buf()
}

/// Download the fixed export to a build-owned partial cache directory.
pub(crate) fn acquire(partial: &Path) -> Result<(), String> {
    let error = || {
        format!(
            "The local model {MODEL} could not be downloaded to {}. Check network access and the models directory beside the selected index.",
            partial.display()
        )
    };
    let api = ApiBuilder::from_env()
        .with_cache_dir(partial.to_path_buf())
        .with_progress(false)
        .build()
        .map_err(|_| error())?;
    let repo = api.repo(export_repo());
    for file in [
        GRAPH,
        EXTERNAL_DATA,
        TOKENIZER,
        CONFIG,
        SPECIAL_TOKENS,
        TOKENIZER_CONFIG,
    ] {
        repo.get(file).map_err(|_| error())?;
    }
    Ok(())
}

/// Start inference from the pinned snapshot using only completed local artifacts.
pub(crate) fn load(folder: &Path) -> Result<TextEmbedding, String> {
    let model = load_artifacts(folder).map_err(|_| {
        format!("Cached model {MODEL} is incomplete at {}. Move the incomplete cache aside and run skill-finder build to reacquire it.", folder.display())
    })?;
    TextEmbedding::try_new_from_user_defined(
        model,
        InitOptionsUserDefined::new().with_max_length(MAX_TOKENS),
    )
    .map_err(|_| format!("Cannot activate cached model {MODEL} at {}. Check the ONNX and tokenizer files, or move the cache aside and run skill-finder build.", folder.display()))
}

/// Initialize the linked runtime once, keeping its diagnostics off protocol streams.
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
            std::env::current_exe().ok()
                .and_then(|path| path.parent().map(|dir| dir.join("onnxruntime.dll")))
        })
        .ok_or_else(|| "The ONNX Runtime DLL path is unavailable. Set ORT_DYLIB_PATH or place onnxruntime.dll beside the executable.".to_owned())?;
    ort::init_from(&path)
        .map_err(|_| format!("The ONNX Runtime library at {} could not be loaded. Set ORT_DYLIB_PATH to a compatible runtime DLL.", path.display()))?
        .with_logger(silent_logger())
        .with_telemetry(false)
        .commit();
    Ok(())
}

#[cfg(not(all(windows, target_env = "gnu")))]
fn initialize_runtime_once() -> Result<(), String> {
    ort::init()
        .with_logger(silent_logger())
        .with_telemetry(false)
        .commit();
    Ok(())
}

fn silent_logger() -> ort::logging::LoggerFunction {
    Arc::new(|_level, _category, _id, _location, _message| {})
}

fn export_repo() -> Repo {
    Repo::with_revision(REPOSITORY.into(), RepoType::Model, REVISION.into())
}

fn load_artifacts(folder: &Path) -> std::io::Result<UserDefinedEmbeddingModel> {
    let repository = folder.join(export_repo().folder_name()).canonicalize()?;
    let snapshot = repository.join("snapshots").join(REVISION);
    let load = |name: &str| read_cached_file(&repository, &snapshot, name);
    let tokens = TokenizerFiles {
        tokenizer_file: load(TOKENIZER)?,
        config_file: load(CONFIG)?,
        special_tokens_map_file: load(SPECIAL_TOKENS)?,
        tokenizer_config_file: load(TOKENIZER_CONFIG)?,
    };
    Ok(UserDefinedEmbeddingModel::new(load(GRAPH)?, tokens)
        // External data is stored alongside the graph, which references it by basename.
        .with_external_initializer("model.onnx_data".into(), load(EXTERNAL_DATA)?))
}

fn read_cached_file(repository: &Path, snapshot: &Path, name: &str) -> std::io::Result<Vec<u8>> {
    let path = snapshot.join(name).canonicalize()?;
    if !path.starts_with(repository) || !path.is_file() {
        return Err(std::io::Error::from(std::io::ErrorKind::InvalidData));
    }
    fs::read(path)
}

/// Return the graph's pooled vectors without FastEmbed's default L2 normalization.
pub(crate) fn embed(
    model: &mut TextEmbedding,
    texts: &[impl AsRef<str> + Send + Sync],
) -> Result<Vec<Vec<f32>>, ()> {
    let batches = model.transform(texts, None).map_err(|_| ())?;
    let mut vectors = Vec::with_capacity(texts.len());
    for batch in batches.into_raw() {
        let output = batch
            .select_output(&&OutputKey::ByName("sentence_embedding"))
            .map_err(|_| ())?;
        if output.shape() != [batch.attention_mask_array.nrows(), DIMENSIONS] {
            return Err(());
        }
        vectors.extend(
            output
                .outer_iter()
                .map(|row| row.iter().copied().collect::<Vec<_>>()),
        );
    }
    if vectors.iter().flatten().any(|value| !value.is_finite()) {
        return Err(());
    }
    Ok(vectors)
}
