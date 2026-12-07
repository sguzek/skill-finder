//! Shared inference and cache handling for the application-owned Granite export.
//!
//! Granite is the one built-in model that turns text into vectors. Both the index build
//! (many skills) and search (one query) use this file, so they get vectors from the same
//! model, in the same space. It owns the model identity, the local model cache, and the
//! ONNX runtime start-up. It must not download anything while a search runs: only
//! [`acquire`], called by the index build, uses the network.

use crate::i18n::{msg, t};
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

/// Published name of the built-in local model.
pub(crate) const MODEL: &str = "ibm-granite/granite-embedding-small-english-r2";
/// Repository containing the unquantized ONNX export.
pub(crate) const REPOSITORY: &str = "onnx-community/granite-embedding-small-english-r2-ONNX";
/// Number of elements in each sentence vector.
pub(crate) const DIMENSIONS: usize = 384;
/// How many texts are embedded in one model call. It bounds memory use during an index build.
pub(crate) const BATCH_SIZE: usize = 32;

// Pin the benchmarked export so rebuilding with the same identity cannot change embedding spaces.
const REVISION: &str = "1dc7835ba0cb9c76a3618d0bf0c427c97671b3c8";
/// Longest text, in tokens, that the model reads. Longer text is cut off before it
/// reaches the network. (The tokenizer is the small part of the model bundle that
/// turns text into the numbers the network reads, and it runs inside this program.)
const MAX_TOKENS: usize = 8192;
// File names inside the pinned repository. The model weights are stored in a second file
// (`EXTERNAL_DATA`) next to the graph.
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
        "preprocessing_version": crate::preprocess::PREPROCESSING_VERSION,
    })
}

/// Checks that a stored identity has the right shape. It does not compare values with the
/// current model: an older index may be valid but built with another model, and the caller
/// decides what that means.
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

/// Resolve the model cache folder beside the selected index, so a copied index brings its
/// model. The name is reduced to safe characters because it becomes a folder name.
pub(crate) fn model_folder(index_directory: &Path) -> PathBuf {
    let name: String = MODEL
        .replace(['/', '\\'], "_")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
        .collect();
    extended_path(&index_directory.join("models").join(name))
}

/// Windows rejects paths longer than about 260 characters unless they start with `\\?\`.
/// Paths above 180 are rewritten (with margin for file names added later). Other systems
/// have no such limit.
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
        t!(
            msg::GRANITE_DOWNLOAD_FAILED,
            model = MODEL,
            path = partial.display()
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
        t!(
            msg::GRANITE_CACHE_INCOMPLETE,
            model = MODEL,
            path = folder.display()
        )
    })?;
    TextEmbedding::try_new_from_user_defined(
        model,
        InitOptionsUserDefined::new().with_max_length(MAX_TOKENS),
    )
    .map_err(|_| {
        t!(
            msg::GRANITE_ACTIVATION_FAILED,
            model = MODEL,
            path = folder.display()
        )
    })
}

/// Initialize the linked runtime once, keeping its diagnostics off protocol streams.
///
/// `OnceLock` runs the set-up a single time even if several threads ask, and every caller
/// gets the same stored result (success or the same error text).
pub(crate) fn initialize_runtime() -> Result<(), String> {
    static INITIALIZED: OnceLock<Result<(), String>> = OnceLock::new();
    INITIALIZED.get_or_init(initialize_runtime_once).clone()
}

/// The GNU Windows build loads `onnxruntime.dll` at run time: from `ORT_DYLIB_PATH` if set,
/// else from beside the executable. Other builds link the runtime in.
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
        .ok_or_else(|| t!(msg::GRANITE_RUNTIME_PATH_MISSING))?;
    ort::init_from(&path)
        .map_err(|_| t!(msg::GRANITE_RUNTIME_LOAD_FAILED, path = path.display()))?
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

/// A logger that drops all messages. The runtime would otherwise print to the terminal and
/// corrupt the output that other programs read.
fn silent_logger() -> ort::logging::LoggerFunction {
    Arc::new(|_level, _category, _id, _location, _message| {})
}

/// The repository at the pinned revision, so that every build downloads identical files.
fn export_repo() -> Repo {
    Repo::with_revision(REPOSITORY.into(), RepoType::Model, REVISION.into())
}

/// Reads the cached model files into memory. Fails if any file is missing.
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

/// Reads one cached file. The path must stay inside the cache (symbolic links that point
/// outside are refused) and must be a regular file.
fn read_cached_file(repository: &Path, snapshot: &Path, name: &str) -> std::io::Result<Vec<u8>> {
    let path = snapshot.join(name).canonicalize()?;
    if !path.starts_with(repository) || !path.is_file() {
        return Err(std::io::Error::from(std::io::ErrorKind::InvalidData));
    }
    fs::read(path)
}

/// Return the graph's pooled vectors without FastEmbed's default L2 normalization.
///
/// The model graph already produces the vectors that were benchmarked, so they are used
/// as they are. Any wrong shape or non-finite number is an error: bad vectors must never be
/// stored in the index. The error carries no detail; callers show their own message.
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
