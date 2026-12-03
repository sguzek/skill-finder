//! Independently loadable, validated managed ONNX bundles.
use fastembed::{
    Pooling, QuantizationMode, TextEmbedding, TokenizerFiles, UserDefinedEmbeddingModel,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Artifact metadata stored beside a managed model.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Descriptor {
    /// Published stable identity.
    #[serde(default)]
    pub identity: String,
    /// Human-readable source and accepted aliases.
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Original repository for display, independent of immutable encoder identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_repository: Option<String>,
    /// ONNX filename relative to this bundle.
    #[serde(default)]
    pub model_file: String,
    /// Explicit pooling method: cls or mean.
    pub pooling: String,
    /// Quantization mode: none, static or dynamic.
    pub quantization: String,
    /// Additional ONNX initializer files.
    #[serde(default)]
    pub additional_files: Vec<String>,
    /// Query preparation known for this encoder.
    #[serde(default)]
    pub query_prefix: String,
    /// Optional supported ONNX output tensor name.
    #[serde(default)]
    pub output_key: Option<String>,
    /// Checksums for managed immutable artifacts.
    #[serde(default)]
    pub checksums: std::collections::BTreeMap<String, String>,
    /// Snapshot fingerprint binds encoder settings to the acquired artifacts.
    #[serde(default)]
    pub content_hash: Option<String>,
}

impl Descriptor {
    /// Prefer recorded source metadata, retaining identity for unnamed imports.
    pub fn display_name(&self) -> &str {
        self.source_repository
            .as_deref()
            .filter(|name| repository_name(name))
            .or_else(|| {
                self.aliases
                    .iter()
                    .find(|name| repository_name(name))
                    .map(String::as_str)
            })
            .unwrap_or(&self.identity)
    }
}

fn repository_name(name: &str) -> bool {
    let parts: Vec<_> = name.split('/').collect();
    parts.len() == 2
        && parts
            .iter()
            .all(|part| !part.is_empty() && *part != "." && *part != "..")
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '/' | '-' | '_' | '.'))
}

/// Resolve immutable descriptor identity independently of its portable cache folder.
pub fn folder(root: &Path, identity: &str) -> Result<PathBuf, String> {
    let base = root.join("models");
    let direct = base.join(crate::indexing::embed::sanitise_model_name(identity));
    if direct.join("model-bundle.json").exists() || !base.exists() {
        return Ok(direct);
    }
    let mut matches = Vec::new();
    for entry in fs::read_dir(&base)
        .map_err(|_| "Cannot read model cache. Check permissions on the models directory beside the executable.".to_owned())?
    {
        let path = entry
            .map_err(|_| "Cannot enumerate model cache. Check access to the models directory beside the executable.".to_owned())?
            .path();
        if !completed_folder(&path) {
            continue;
        }
        if descriptor(&path).is_ok_and(|meta| meta.identity == identity) {
            matches.push(path);
        }
    }
    if matches.len() > 1 {
        return Err(format!(
            "Multiple cache folders claim model {identity}. Keep one verified complete bundle and move duplicate folders aside."
        ));
    }
    Ok(matches.pop().unwrap_or(direct))
}

fn completed_folder(path: &Path) -> bool {
    let mut partial = path.as_os_str().to_os_string();
    partial.push(".partial");
    path.is_dir()
        && !path.to_string_lossy().ends_with(".partial")
        && !PathBuf::from(partial).exists()
}

/// Read a bundle descriptor without loading ONNX or accessing the network.
pub fn descriptor(folder: &Path) -> Result<Descriptor, String> {
    let file = folder.join("model-bundle.json");
    serde_json::from_slice(&fs::read(&file).map_err(|_| {
        format!(
            "Cannot read model descriptor {}. Restore the complete original bundle in this model-cache folder.",
            file.display()
        )
    })?)
    .map_err(|error| {
        format!(
            "Invalid model descriptor {}: {error}. Restore the original model-bundle.json with valid pooling, quantization and JSON metadata.",
            file.display()
        )
    })
}

fn artifact(folder: &Path, name: &str) -> Result<Vec<u8>, String> {
    let root = folder
        .canonicalize()
        .map_err(|_| "Cannot open managed model folder. Check access to the models directory beside the executable.".to_owned())?;
    let file = folder.join(name).canonicalize().map_err(|_| format!("Missing model artifact {name}. Restore the complete original ONNX/tokenizer bundle in the model-cache folder."))?;
    if !file.starts_with(root) || !file.is_file() {
        return Err(format!(
            "Unsafe model artifact {name}. Supply files within the model bundle."
        ));
    }
    fs::read(&file)
        .map_err(|_| format!("Cannot read model artifact {name}. Check bundle permissions."))
}

/// Validate required files and construct the runtime model without network use.
pub fn load(folder: &Path, meta: &Descriptor) -> Result<UserDefinedEmbeddingModel, String> {
    for (name, expected) in &meta.checksums {
        if format!("{:x}", md5::compute(artifact(folder, name)?)) != *expected {
            return Err(format!(
                "Model artifact {name} changed after acquisition. Restore the original verified artifact in the model-cache folder."
            ));
        }
    }
    let tokens = TokenizerFiles {
        tokenizer_file: artifact(folder, "tokenizer.json")?,
        config_file: artifact(folder, "config.json")?,
        special_tokens_map_file: artifact(folder, "special_tokens_map.json")?,
        tokenizer_config_file: artifact(folder, "tokenizer_config.json")?,
    };
    for bytes in [
        &tokens.tokenizer_file,
        &tokens.config_file,
        &tokens.special_tokens_map_file,
        &tokens.tokenizer_config_file,
    ] {
        serde_json::from_slice::<serde_json::Value>(bytes).map_err(|_| "Invalid JSON model companion. Restore the original valid tokenizer and configuration JSON files in the model-cache folder.".to_owned())?;
    }
    let pooling = match meta.pooling.as_str() {
        "cls" => Pooling::Cls,
        "mean" => Pooling::Mean,
        _ => return Err(
            "Unsupported model pooling metadata. Supply cls or mean pooling in model-bundle.json."
                .into(),
        ),
    };
    let quantization = match meta.quantization.as_str() {
        "none" => QuantizationMode::None,
        "static" => QuantizationMode::Static,
        "dynamic" => QuantizationMode::Dynamic,
        _ => return Err("Unsupported model quantization metadata. Supply none, static, or dynamic in model-bundle.json.".into()),
    };
    let mut model = UserDefinedEmbeddingModel::new(artifact(folder, &meta.model_file)?, tokens)
        .with_pooling(pooling)
        .with_quantization(quantization);
    model.output_key = match meta.output_key.as_deref() {
        None => None,
        Some("last_hidden_state") => Some(fastembed::OutputKey::ByName("last_hidden_state")),
        Some("sentence_embedding") => Some(fastembed::OutputKey::ByName("sentence_embedding")),
        Some("token_embeddings") => Some(fastembed::OutputKey::ByName("token_embeddings")),
        Some(_) => return Err("Unsupported ONNX output key. Supply last_hidden_state, sentence_embedding or token_embeddings in model-bundle.json.".into()),
    };
    for file in &meta.additional_files {
        model = model.with_external_initializer(file.clone(), artifact(folder, file)?);
    }
    let actual = fingerprint(meta, &model)?;
    if meta
        .content_hash
        .as_ref()
        .is_some_and(|expected| expected != &actual)
        || (meta.identity.starts_with("bundle-") && meta.identity != format!("bundle-{actual}"))
    {
        return Err("Model contents or encoder metadata no longer match the published identity. Restore the complete original bundle in the model-cache folder.".into());
    }
    Ok(model)
}

/// Fingerprint all vector-affecting bundle settings and loaded artifact bytes.
pub fn fingerprint(meta: &Descriptor, model: &UserDefinedEmbeddingModel) -> Result<String, String> {
    let mut settings = meta.clone();
    settings.source_repository = None;
    settings.identity.clear();
    settings.model_file.clear();
    settings.aliases.clear();
    settings.checksums.clear();
    settings.content_hash = None;
    let mut hash = md5::Context::new();
    hash.consume(
        serde_json::to_vec(&settings).map_err(|_| {
            "Cannot fingerprint encoder metadata. Check model-bundle.json.".to_owned()
        })?,
    );
    hash.consume(&model.onnx_file);
    for bytes in [
        &model.tokenizer_files.tokenizer_file,
        &model.tokenizer_files.config_file,
        &model.tokenizer_files.special_tokens_map_file,
        &model.tokenizer_files.tokenizer_config_file,
    ] {
        hash.consume(bytes);
    }
    for external in &model.external_initializers {
        hash.consume(&external.buffer);
    }
    Ok(format!("{:x}", hash.finalize()))
}

/// Load and validate an independently managed bundle for local inference.
pub fn activate(folder: &Path) -> Result<TextEmbedding, String> {
    let meta = descriptor(folder)?;
    TextEmbedding::try_new_from_user_defined(load(folder, &meta)?, fastembed::InitOptionsUserDefined::new())
        .map_err(|_| format!("Cannot activate ONNX bundle {}. Check ONNX compatibility and tokenizer/pooling metadata.", folder.display()))
}

/// Resolve a stored managed identity to its display name, preserving other identities.
pub fn display_model(root: &Path, identity: &str) -> String {
    folder(root, identity)
        .ok()
        .and_then(|folder| descriptor(&folder).ok())
        .map(|meta| meta.display_name().to_owned())
        .unwrap_or_else(|| identity.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (Descriptor, UserDefinedEmbeddingModel) {
        let meta = Descriptor {
            identity: String::new(),
            aliases: vec![],
            source_repository: None,
            model_file: "first.onnx".into(),
            pooling: "cls".into(),
            quantization: "none".into(),
            additional_files: vec![],
            query_prefix: String::new(),
            output_key: None,
            checksums: Default::default(),
            content_hash: None,
        };
        let tokens = TokenizerFiles {
            tokenizer_file: b"{}".to_vec(),
            config_file: b"{}".to_vec(),
            special_tokens_map_file: b"{}".to_vec(),
            tokenizer_config_file: b"{}".to_vec(),
        };
        (meta, UserDefinedEmbeddingModel::new(vec![1, 2, 3], tokens))
    }

    #[test]
    fn identity_ignores_source_filename() {
        // Moving identical artifacts must preserve identity independently of an import path.
        let (mut meta, model) = fixture();
        let first = fingerprint(&meta, &model).unwrap();
        meta.model_file = "renamed.onnx".into();
        meta.aliases.push("different/source/path".into());
        meta.source_repository = Some("different/model".into());
        assert_eq!(first, fingerprint(&meta, &model).unwrap());
        meta.pooling = "mean".into();
        assert_ne!(first, fingerprint(&meta, &model).unwrap());
    }

    #[test]
    fn identity_tracks_tokenizer_and_model_bytes() {
        // A replacement encoder or tokenizer cannot reuse a published content identity.
        let (meta, mut model) = fixture();
        let first = fingerprint(&meta, &model).unwrap();
        model.tokenizer_files.tokenizer_file.push(b' ');
        assert_ne!(first, fingerprint(&meta, &model).unwrap());
        model.tokenizer_files.tokenizer_file.pop();
        model.onnx_file.push(4);
        assert_ne!(first, fingerprint(&meta, &model).unwrap());
    }
    #[test]
    fn legacy_source_names_are_recovered() {
        // Legacy aliases preserve the repository without guessing from a lossy folder name.
        let (mut meta, _) = fixture();
        meta.identity = "hf-owner_model-revision".into();
        meta.aliases = vec!["model".into(), "owner/model".into()];
        assert_eq!(meta.display_name(), "owner/model");
    }

    #[test]
    fn clean_folders_resolve_immutable_ids() {
        // Both loaders resolve clean folders by descriptor while ignoring incomplete siblings.
        let root = tempfile::tempdir().unwrap();
        let clean = root.path().join("models/owner_model");
        fs::create_dir_all(&clean).unwrap();
        let (mut meta, _) = fixture();
        meta.identity = "hf-owner_model-revision".into();
        fs::write(
            clean.join("model-bundle.json"),
            serde_json::to_vec(&meta).unwrap(),
        )
        .unwrap();
        assert_eq!(folder(root.path(), &meta.identity).unwrap(), clean);
        let mut partial = clean.as_os_str().to_os_string();
        partial.push(".partial");
        fs::create_dir_all(PathBuf::from(partial)).unwrap();
        assert_ne!(folder(root.path(), &meta.identity).unwrap(), clean);
    }

    #[test]
    fn legacy_fingerprint_bytes_are_stable() {
        // Optional display metadata must not alter pre-existing serialized hash inputs.
        let (mut meta, model) = fixture();
        let old_json = serde_json::json!({"identity":"", "aliases":[], "model_file":"", "pooling":"cls", "quantization":"none", "additional_files":[], "query_prefix":"", "output_key":null, "checksums":{}, "content_hash":null});
        meta.model_file.clear();
        let serialized = serde_json::to_vec(&meta).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&serialized).unwrap(),
            old_json
        );
        let first = fingerprint(&meta, &model).unwrap();
        meta.source_repository = Some("owner/model".into());
        assert_eq!(fingerprint(&meta, &model).unwrap(), first);
        assert_eq!(meta.display_name(), "owner/model");
        meta.source_repository = None;
        meta.aliases = vec!["unreliable_basename".into()];
        assert_eq!(meta.display_name(), meta.identity);
    }
}
