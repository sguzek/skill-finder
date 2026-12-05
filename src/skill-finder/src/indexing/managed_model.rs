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
    has_two_segments(name) && segments_are_plain(name) && only_repository_characters(name)
}

/// Report whether a name has exactly one slash.
fn has_two_segments(name: &str) -> bool {
    name.split('/').count() == 2
}

/// Report whether no segment of a name is empty, "." or "..".
fn segments_are_plain(name: &str) -> bool {
    name.split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Report whether a name uses only letters, digits, slash, hyphen, underscore and dot.
fn only_repository_characters(name: &str) -> bool {
    name.chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '/' | '-' | '_' | '.'))
}

/// Resolve immutable descriptor identity independently of its portable cache folder.
pub fn folder(root: &Path, identity: &str) -> Result<PathBuf, String> {
    let base = root.join("models");
    let direct = base.join(crate::indexing::embed::sanitise_model_name(identity));
    if use_direct_folder(&base, &direct) {
        return Ok(direct);
    }
    let mut matches = claiming_folders(&base, identity)?;
    ensure_single_claimant(identity, &matches)?;
    Ok(matches.pop().unwrap_or(direct))
}

/// Report whether the direct folder is used without scanning the cache.
fn use_direct_folder(base: &Path, direct: &Path) -> bool {
    direct.join("model-bundle.json").exists() || !base.exists()
}

/// List the complete cache folders whose descriptor names the identity.
fn claiming_folders(base: &Path, identity: &str) -> Result<Vec<PathBuf>, String> {
    let mut matches = Vec::new();
    for entry in fs::read_dir(base).map_err(|_| {
        "Cannot read model cache. Check permissions on the resolved models directory.".to_owned()
    })? {
        let path = entry
            .map_err(|_| {
                "Cannot enumerate model cache. Check access to the resolved models directory."
                    .to_owned()
            })?
            .path();
        if completed_folder(&path) && claims_identity(&path, identity) {
            matches.push(path);
        }
    }
    Ok(matches)
}

/// Report whether a folder has a readable descriptor with this identity.
fn claims_identity(path: &Path, identity: &str) -> bool {
    descriptor(path).is_ok_and(|meta| meta.identity == identity)
}

/// Fail when more than one folder claims the identity.
fn ensure_single_claimant(identity: &str, matches: &[PathBuf]) -> Result<(), String> {
    if matches.len() > 1 {
        return Err(format!(
            "Multiple cache folders claim model {identity}. Keep one verified complete bundle and move duplicate folders aside."
        ));
    }
    Ok(())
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
    let root = folder.canonicalize().map_err(|_| {
        "Cannot open managed model folder. Check access to the resolved models directory."
            .to_owned()
    })?;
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
    verify_checksums(folder, meta)?;
    let tokens = read_tokenizer_files(folder)?;
    check_json_companions(&tokens)?;
    let pooling = parse_pooling(&meta.pooling)?;
    let quantization = parse_quantization(&meta.quantization)?;
    let mut model = UserDefinedEmbeddingModel::new(artifact(folder, &meta.model_file)?, tokens)
        .with_pooling(pooling)
        .with_quantization(quantization);
    model.output_key = parse_output_key(meta.output_key.as_deref())?;
    let model = attach_additional_files(folder, meta, model)?;
    check_published_identity(meta, &model)?;
    Ok(model)
}

/// Check every recorded artifact digest.
fn verify_checksums(folder: &Path, meta: &Descriptor) -> Result<(), String> {
    for (name, expected) in &meta.checksums {
        verify_checksum(folder, name, expected)?;
    }
    Ok(())
}

/// Check one artifact digest against its recorded value.
fn verify_checksum(folder: &Path, name: &str, expected: &str) -> Result<(), String> {
    if format!("{:x}", md5::compute(artifact(folder, name)?)) != expected {
        return Err(format!(
            "Model artifact {name} changed after acquisition. Restore the original verified artifact in the model-cache folder."
        ));
    }
    Ok(())
}

/// Read the four tokenizer and configuration files in their fixed order.
fn read_tokenizer_files(folder: &Path) -> Result<TokenizerFiles, String> {
    Ok(TokenizerFiles {
        tokenizer_file: artifact(folder, "tokenizer.json")?,
        config_file: artifact(folder, "config.json")?,
        special_tokens_map_file: artifact(folder, "special_tokens_map.json")?,
        tokenizer_config_file: artifact(folder, "tokenizer_config.json")?,
    })
}

/// Check that each tokenizer and configuration file parses as JSON.
fn check_json_companions(tokens: &TokenizerFiles) -> Result<(), String> {
    for bytes in [
        &tokens.tokenizer_file,
        &tokens.config_file,
        &tokens.special_tokens_map_file,
        &tokens.tokenizer_config_file,
    ] {
        serde_json::from_slice::<serde_json::Value>(bytes).map_err(|_| "Invalid JSON model companion. Restore the original valid tokenizer and configuration JSON files in the model-cache folder.".to_owned())?;
    }
    Ok(())
}

/// Map the stored pooling name to the runtime pooling method.
fn parse_pooling(name: &str) -> Result<Pooling, String> {
    match name {
        "cls" => Ok(Pooling::Cls),
        "mean" => Ok(Pooling::Mean),
        _ => Err(
            "Unsupported model pooling metadata. Supply cls or mean pooling in model-bundle.json."
                .into(),
        ),
    }
}

/// Map the stored quantization name to the runtime quantization mode.
fn parse_quantization(name: &str) -> Result<QuantizationMode, String> {
    match name {
        "none" => Ok(QuantizationMode::None),
        "static" => Ok(QuantizationMode::Static),
        "dynamic" => Ok(QuantizationMode::Dynamic),
        _ => Err("Unsupported model quantization metadata. Supply none, static, or dynamic in model-bundle.json.".into()),
    }
}

/// Map the optional ONNX output tensor name to the runtime output key.
fn parse_output_key(name: Option<&str>) -> Result<Option<fastembed::OutputKey>, String> {
    match name {
        None => Ok(None),
        Some("last_hidden_state") => Ok(Some(fastembed::OutputKey::ByName("last_hidden_state"))),
        Some("sentence_embedding") => Ok(Some(fastembed::OutputKey::ByName("sentence_embedding"))),
        Some("token_embeddings") => Ok(Some(fastembed::OutputKey::ByName("token_embeddings"))),
        Some(_) => Err("Unsupported ONNX output key. Supply last_hidden_state, sentence_embedding or token_embeddings in model-bundle.json.".into()),
    }
}

/// Attach each listed additional ONNX file to the model.
fn attach_additional_files(
    folder: &Path,
    meta: &Descriptor,
    mut model: UserDefinedEmbeddingModel,
) -> Result<UserDefinedEmbeddingModel, String> {
    for file in &meta.additional_files {
        model = model.with_external_initializer(file.clone(), artifact(folder, file)?);
    }
    Ok(model)
}

/// Check the recorded content hash and bundle identity against the loaded contents.
fn check_published_identity(
    meta: &Descriptor,
    model: &UserDefinedEmbeddingModel,
) -> Result<(), String> {
    let actual = fingerprint(meta, model)?;
    if content_hash_differs(meta, &actual) || bundle_identity_differs(meta, &actual) {
        return Err("Model contents or encoder metadata no longer match the published identity. Restore the complete original bundle in the model-cache folder.".into());
    }
    Ok(())
}

/// Report whether a recorded content hash differs from the actual fingerprint.
fn content_hash_differs(meta: &Descriptor, actual: &str) -> bool {
    meta.content_hash
        .as_ref()
        .is_some_and(|expected| expected.as_str() != actual)
}

/// Report whether a bundle-prefixed identity differs from the actual fingerprint.
fn bundle_identity_differs(meta: &Descriptor, actual: &str) -> bool {
    meta.identity.starts_with("bundle-") && meta.identity != format!("bundle-{actual}")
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

    const ID: &str = "hf-owner_model-revision";
    const TOKENIZER_FILES: [&str; 4] = [
        "tokenizer.json",
        "config.json",
        "special_tokens_map.json",
        "tokenizer_config.json",
    ];

    fn cache_folder(root: &Path, name: &str, identity: &str) -> PathBuf {
        let folder = root.join("models").join(name);
        fs::create_dir_all(&folder).unwrap();
        let (mut meta, _) = fixture();
        meta.identity = identity.into();
        fs::write(
            folder.join("model-bundle.json"),
            serde_json::to_vec(&meta).unwrap(),
        )
        .unwrap();
        folder
    }

    fn direct_path(root: &Path) -> PathBuf {
        root.join("models")
            .join(crate::indexing::embed::sanitise_model_name(ID))
    }

    fn bundle(root: &Path) -> (PathBuf, Descriptor) {
        let folder = root.join("bundle");
        fs::create_dir_all(&folder).unwrap();
        for name in TOKENIZER_FILES {
            fs::write(folder.join(name), "{}").unwrap();
        }
        fs::write(folder.join("first.onnx"), [1u8, 2, 3]).unwrap();
        (folder, fixture().0)
    }

    fn load_error(folder: &Path, meta: &Descriptor) -> String {
        match load(folder, meta) {
            Ok(_) => panic!("load should fail"),
            Err(error) => error,
        }
    }

    fn actual_fingerprint(folder: &Path, meta: &Descriptor) -> String {
        let model = load(folder, meta).unwrap();
        fingerprint(meta, &model).unwrap()
    }

    #[test]
    fn folder_returns_direct_path_when_models_folder_is_missing() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(folder(root.path(), ID).unwrap(), direct_path(root.path()));
    }

    #[test]
    fn folder_returns_direct_path_when_its_descriptor_exists_beside_a_claimant() {
        // An existing direct bundle wins before the cache is scanned for other claimants.
        let root = tempfile::tempdir().unwrap();
        let direct = direct_path(root.path());
        fs::create_dir_all(&direct).unwrap();
        fs::write(direct.join("model-bundle.json"), "{}").unwrap();
        cache_folder(root.path(), "owner_model", ID);
        assert_eq!(folder(root.path(), ID).unwrap(), direct);
    }

    #[test]
    fn folder_reports_unreadable_cache_when_models_path_is_a_file() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("models"), "not a folder").unwrap();
        assert_eq!(
            folder(root.path(), ID).unwrap_err(),
            "Cannot read model cache. Check permissions on the resolved models directory."
        );
    }

    #[test]
    fn folder_ignores_folders_named_as_partial_downloads() {
        let root = tempfile::tempdir().unwrap();
        cache_folder(root.path(), "owner_model.partial", ID);
        assert_eq!(folder(root.path(), ID).unwrap(), direct_path(root.path()));
    }

    #[test]
    fn folder_ignores_claimants_that_have_a_partial_sibling() {
        let root = tempfile::tempdir().unwrap();
        cache_folder(root.path(), "owner_model", ID);
        fs::create_dir_all(root.path().join("models").join("owner_model.partial")).unwrap();
        assert_eq!(folder(root.path(), ID).unwrap(), direct_path(root.path()));
    }

    #[test]
    fn folder_ignores_claimants_with_another_identity() {
        let root = tempfile::tempdir().unwrap();
        cache_folder(root.path(), "owner_model", "hf-other_model-revision");
        assert_eq!(folder(root.path(), ID).unwrap(), direct_path(root.path()));
    }

    #[test]
    fn folder_ignores_folders_with_unreadable_descriptors() {
        let root = tempfile::tempdir().unwrap();
        let broken = root.path().join("models").join("owner_model");
        fs::create_dir_all(&broken).unwrap();
        fs::write(broken.join("model-bundle.json"), "broken descriptor").unwrap();
        assert_eq!(folder(root.path(), ID).unwrap(), direct_path(root.path()));
    }

    #[test]
    fn folder_returns_the_single_claimant_folder() {
        let root = tempfile::tempdir().unwrap();
        let claimed = cache_folder(root.path(), "owner_model", ID);
        assert_eq!(folder(root.path(), ID).unwrap(), claimed);
    }

    #[test]
    fn folder_reports_duplicate_claimants_as_an_error() {
        let root = tempfile::tempdir().unwrap();
        cache_folder(root.path(), "owner_model", ID);
        cache_folder(root.path(), "owner_copy", ID);
        assert_eq!(
            folder(root.path(), ID).unwrap_err(),
            format!(
                "Multiple cache folders claim model {ID}. Keep one verified complete bundle and move duplicate folders aside."
            )
        );
    }

    #[test]
    fn folder_prefers_a_direct_bundle_over_duplicate_claimants() {
        let root = tempfile::tempdir().unwrap();
        let direct = direct_path(root.path());
        fs::create_dir_all(&direct).unwrap();
        fs::write(direct.join("model-bundle.json"), "{}").unwrap();
        cache_folder(root.path(), "owner_model", ID);
        cache_folder(root.path(), "owner_copy", ID);
        assert_eq!(folder(root.path(), ID).unwrap(), direct);
    }

    #[test]
    fn repository_name_accepts_owner_and_model_segments() {
        assert!(repository_name("owner/model"));
        assert!(repository_name("Owner/mod-el_1.2"));
    }

    #[test]
    fn repository_name_rejects_names_without_exactly_two_segments() {
        assert!(!repository_name("model"));
        assert!(!repository_name("owner/model/extra"));
    }

    #[test]
    fn repository_name_rejects_empty_or_dot_segments() {
        for name in [
            "/model", "owner/", "./model", "owner/.", "../model", "owner/..",
        ] {
            assert!(!repository_name(name), "{name} should be rejected");
        }
    }

    #[test]
    fn repository_name_rejects_characters_outside_the_allowed_set() {
        for name in ["owner/mo del", "owner/mod:el", "owner/mod+el"] {
            assert!(!repository_name(name), "{name} should be rejected");
        }
    }

    #[test]
    fn load_accepts_a_complete_bundle() {
        let root = tempfile::tempdir().unwrap();
        let (folder, meta) = bundle(root.path());
        let model = load(&folder, &meta).unwrap();
        assert_eq!(model.pooling, Some(Pooling::Cls));
        assert_eq!(model.quantization, QuantizationMode::None);
        assert_eq!(model.output_key, None);
        assert!(model.external_initializers.is_empty());
    }

    #[test]
    fn load_reports_missing_checksum_artifact_by_name() {
        let root = tempfile::tempdir().unwrap();
        let (folder, mut meta) = bundle(root.path());
        meta.checksums.insert("missing.bin".into(), "00".into());
        assert_eq!(
            load_error(&folder, &meta),
            "Missing model artifact missing.bin. Restore the complete original ONNX/tokenizer bundle in the model-cache folder."
        );
    }

    #[test]
    fn load_rejects_a_checksum_that_does_not_match() {
        let root = tempfile::tempdir().unwrap();
        let (folder, mut meta) = bundle(root.path());
        meta.checksums.insert("first.onnx".into(), "00".into());
        assert_eq!(
            load_error(&folder, &meta),
            "Model artifact first.onnx changed after acquisition. Restore the original verified artifact in the model-cache folder."
        );
    }

    #[test]
    fn load_accepts_checksums_that_match() {
        let root = tempfile::tempdir().unwrap();
        let (folder, mut meta) = bundle(root.path());
        meta.checksums.insert(
            "first.onnx".into(),
            format!("{:x}", md5::compute([1u8, 2, 3])),
        );
        assert!(load(&folder, &meta).is_ok());
    }

    #[test]
    fn load_checks_checksums_before_tokenizer_files() {
        let root = tempfile::tempdir().unwrap();
        let (folder, mut meta) = bundle(root.path());
        meta.checksums.insert("first.onnx".into(), "00".into());
        fs::remove_file(folder.join("tokenizer.json")).unwrap();
        assert_eq!(
            load_error(&folder, &meta),
            "Model artifact first.onnx changed after acquisition. Restore the original verified artifact in the model-cache folder."
        );
    }

    #[test]
    fn load_reports_each_missing_tokenizer_file_by_name() {
        for missing in TOKENIZER_FILES {
            let root = tempfile::tempdir().unwrap();
            let (folder, meta) = bundle(root.path());
            fs::remove_file(folder.join(missing)).unwrap();
            assert_eq!(
                load_error(&folder, &meta),
                format!(
                    "Missing model artifact {missing}. Restore the complete original ONNX/tokenizer bundle in the model-cache folder."
                )
            );
        }
    }

    #[test]
    fn load_rejects_each_invalid_json_companion() {
        for name in TOKENIZER_FILES {
            let root = tempfile::tempdir().unwrap();
            let (folder, meta) = bundle(root.path());
            fs::write(folder.join(name), "not json").unwrap();
            assert_eq!(
                load_error(&folder, &meta),
                "Invalid JSON model companion. Restore the original valid tokenizer and configuration JSON files in the model-cache folder."
            );
        }
    }

    #[test]
    fn load_reports_invalid_json_before_unsupported_pooling() {
        let root = tempfile::tempdir().unwrap();
        let (folder, mut meta) = bundle(root.path());
        fs::write(folder.join("config.json"), "not json").unwrap();
        meta.pooling = "bogus".into();
        assert_eq!(
            load_error(&folder, &meta),
            "Invalid JSON model companion. Restore the original valid tokenizer and configuration JSON files in the model-cache folder."
        );
    }

    #[test]
    fn load_maps_mean_pooling() {
        let root = tempfile::tempdir().unwrap();
        let (folder, mut meta) = bundle(root.path());
        meta.pooling = "mean".into();
        assert_eq!(load(&folder, &meta).unwrap().pooling, Some(Pooling::Mean));
    }

    #[test]
    fn load_rejects_unknown_pooling() {
        let root = tempfile::tempdir().unwrap();
        let (folder, mut meta) = bundle(root.path());
        meta.pooling = "bogus".into();
        assert_eq!(
            load_error(&folder, &meta),
            "Unsupported model pooling metadata. Supply cls or mean pooling in model-bundle.json."
        );
    }

    #[test]
    fn load_reports_pooling_before_quantization() {
        let root = tempfile::tempdir().unwrap();
        let (folder, mut meta) = bundle(root.path());
        meta.pooling = "bogus".into();
        meta.quantization = "bogus".into();
        assert_eq!(
            load_error(&folder, &meta),
            "Unsupported model pooling metadata. Supply cls or mean pooling in model-bundle.json."
        );
    }

    #[test]
    fn load_maps_each_quantization_mode() {
        for (name, expected) in [
            ("none", QuantizationMode::None),
            ("static", QuantizationMode::Static),
            ("dynamic", QuantizationMode::Dynamic),
        ] {
            let root = tempfile::tempdir().unwrap();
            let (folder, mut meta) = bundle(root.path());
            meta.quantization = name.into();
            assert_eq!(load(&folder, &meta).unwrap().quantization, expected);
        }
    }

    #[test]
    fn load_rejects_unknown_quantization() {
        let root = tempfile::tempdir().unwrap();
        let (folder, mut meta) = bundle(root.path());
        meta.quantization = "bogus".into();
        assert_eq!(
            load_error(&folder, &meta),
            "Unsupported model quantization metadata. Supply none, static, or dynamic in model-bundle.json."
        );
    }

    #[test]
    fn load_reports_quantization_before_missing_model_file() {
        let root = tempfile::tempdir().unwrap();
        let (folder, mut meta) = bundle(root.path());
        meta.quantization = "bogus".into();
        fs::remove_file(folder.join("first.onnx")).unwrap();
        assert_eq!(
            load_error(&folder, &meta),
            "Unsupported model quantization metadata. Supply none, static, or dynamic in model-bundle.json."
        );
    }

    #[test]
    fn load_reports_missing_model_file_by_name() {
        let root = tempfile::tempdir().unwrap();
        let (folder, meta) = bundle(root.path());
        fs::remove_file(folder.join("first.onnx")).unwrap();
        assert_eq!(
            load_error(&folder, &meta),
            "Missing model artifact first.onnx. Restore the complete original ONNX/tokenizer bundle in the model-cache folder."
        );
    }

    #[test]
    fn load_maps_each_output_key() {
        for name in [
            "last_hidden_state",
            "sentence_embedding",
            "token_embeddings",
        ] {
            let root = tempfile::tempdir().unwrap();
            let (folder, mut meta) = bundle(root.path());
            meta.output_key = Some(name.into());
            assert_eq!(
                load(&folder, &meta).unwrap().output_key,
                Some(fastembed::OutputKey::ByName(name))
            );
        }
    }

    #[test]
    fn load_rejects_unknown_output_key() {
        let root = tempfile::tempdir().unwrap();
        let (folder, mut meta) = bundle(root.path());
        meta.output_key = Some("bogus".into());
        assert_eq!(
            load_error(&folder, &meta),
            "Unsupported ONNX output key. Supply last_hidden_state, sentence_embedding or token_embeddings in model-bundle.json."
        );
    }

    #[test]
    fn load_reports_output_key_before_missing_additional_file() {
        let root = tempfile::tempdir().unwrap();
        let (folder, mut meta) = bundle(root.path());
        meta.output_key = Some("bogus".into());
        meta.additional_files = vec!["extra.bin".into()];
        assert_eq!(
            load_error(&folder, &meta),
            "Unsupported ONNX output key. Supply last_hidden_state, sentence_embedding or token_embeddings in model-bundle.json."
        );
    }

    #[test]
    fn load_attaches_each_additional_file() {
        let root = tempfile::tempdir().unwrap();
        let (folder, mut meta) = bundle(root.path());
        fs::write(folder.join("extra.bin"), [9u8]).unwrap();
        meta.additional_files = vec!["extra.bin".into()];
        let model = load(&folder, &meta).unwrap();
        assert_eq!(model.external_initializers.len(), 1);
        assert_eq!(model.external_initializers[0].file_name, "extra.bin");
        assert_eq!(model.external_initializers[0].buffer, vec![9]);
    }

    #[test]
    fn load_reports_missing_additional_file_by_name() {
        let root = tempfile::tempdir().unwrap();
        let (folder, mut meta) = bundle(root.path());
        meta.additional_files = vec!["extra.bin".into()];
        assert_eq!(
            load_error(&folder, &meta),
            "Missing model artifact extra.bin. Restore the complete original ONNX/tokenizer bundle in the model-cache folder."
        );
    }

    #[test]
    fn load_reports_missing_additional_file_before_identity_mismatch() {
        let root = tempfile::tempdir().unwrap();
        let (folder, mut meta) = bundle(root.path());
        meta.additional_files = vec!["extra.bin".into()];
        meta.identity = "bundle-00".into();
        assert_eq!(
            load_error(&folder, &meta),
            "Missing model artifact extra.bin. Restore the complete original ONNX/tokenizer bundle in the model-cache folder."
        );
    }

    #[test]
    fn load_rejects_content_hash_that_differs_from_contents() {
        let root = tempfile::tempdir().unwrap();
        let (folder, mut meta) = bundle(root.path());
        meta.content_hash = Some("00".into());
        assert_eq!(
            load_error(&folder, &meta),
            "Model contents or encoder metadata no longer match the published identity. Restore the complete original bundle in the model-cache folder."
        );
    }

    #[test]
    fn load_accepts_content_hash_that_matches_contents() {
        let root = tempfile::tempdir().unwrap();
        let (folder, mut meta) = bundle(root.path());
        meta.content_hash = Some(actual_fingerprint(&folder, &meta));
        assert!(load(&folder, &meta).is_ok());
    }

    #[test]
    fn load_rejects_bundle_identity_that_differs_from_contents() {
        let root = tempfile::tempdir().unwrap();
        let (folder, mut meta) = bundle(root.path());
        meta.identity = "bundle-00".into();
        assert_eq!(
            load_error(&folder, &meta),
            "Model contents or encoder metadata no longer match the published identity. Restore the complete original bundle in the model-cache folder."
        );
    }

    #[test]
    fn load_accepts_bundle_identity_that_matches_contents() {
        let root = tempfile::tempdir().unwrap();
        let (folder, mut meta) = bundle(root.path());
        meta.identity = format!("bundle-{}", actual_fingerprint(&folder, &meta));
        assert!(load(&folder, &meta).is_ok());
    }

    #[test]
    fn load_ignores_identity_without_bundle_prefix() {
        let root = tempfile::tempdir().unwrap();
        let (folder, mut meta) = bundle(root.path());
        meta.identity = "hf-other".into();
        assert!(load(&folder, &meta).is_ok());
    }

    #[test]
    fn has_two_segments_counts_slashes() {
        assert!(has_two_segments("owner/model"));
        assert!(!has_two_segments("model"));
        assert!(!has_two_segments("a/b/c"));
    }

    #[test]
    fn segments_are_plain_rejects_empty_dot_and_dotdot_segments() {
        assert!(segments_are_plain("owner/model"));
        assert!(!segments_are_plain("owner/."));
        assert!(!segments_are_plain("owner/.."));
        assert!(!segments_are_plain("/model"));
    }

    #[test]
    fn only_repository_characters_allows_the_documented_set() {
        assert!(only_repository_characters("Az09/-_."));
        assert!(!only_repository_characters("a b"));
    }

    #[test]
    fn use_direct_folder_checks_the_direct_descriptor_or_missing_base() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().join("models");
        let direct = base.join("direct");
        assert!(use_direct_folder(&base, &direct));
        fs::create_dir_all(&direct).unwrap();
        assert!(!use_direct_folder(&base, &direct));
        fs::write(direct.join("model-bundle.json"), "{}").unwrap();
        assert!(use_direct_folder(&base, &direct));
    }

    #[test]
    fn claiming_folders_lists_only_completed_claimants() {
        let root = tempfile::tempdir().unwrap();
        let claimed = cache_folder(root.path(), "owner_model", ID);
        cache_folder(root.path(), "owner_copy.partial", ID);
        cache_folder(root.path(), "other_model", "hf-other_model-revision");
        let base = root.path().join("models");
        assert_eq!(claiming_folders(&base, ID).unwrap(), vec![claimed]);
    }

    #[test]
    fn claims_identity_reads_only_readable_matching_descriptors() {
        let root = tempfile::tempdir().unwrap();
        let claimed = cache_folder(root.path(), "owner_model", ID);
        assert!(claims_identity(&claimed, ID));
        assert!(!claims_identity(&claimed, "hf-other_model-revision"));
        fs::write(claimed.join("model-bundle.json"), "broken").unwrap();
        assert!(!claims_identity(&claimed, ID));
    }

    #[test]
    fn ensure_single_claimant_rejects_more_than_one_folder() {
        let folder = PathBuf::from("a");
        assert!(ensure_single_claimant(ID, &[]).is_ok());
        assert!(ensure_single_claimant(ID, std::slice::from_ref(&folder)).is_ok());
        assert_eq!(
            ensure_single_claimant(ID, &[folder.clone(), folder]).unwrap_err(),
            format!(
                "Multiple cache folders claim model {ID}. Keep one verified complete bundle and move duplicate folders aside."
            )
        );
    }

    #[test]
    fn verify_checksum_compares_one_named_artifact_digest() {
        let root = tempfile::tempdir().unwrap();
        let (folder, _) = bundle(root.path());
        let digest = format!("{:x}", md5::compute([1u8, 2, 3]));
        assert!(verify_checksum(&folder, "first.onnx", &digest).is_ok());
        assert_eq!(
            verify_checksum(&folder, "first.onnx", "00").unwrap_err(),
            "Model artifact first.onnx changed after acquisition. Restore the original verified artifact in the model-cache folder."
        );
    }

    #[test]
    fn verify_checksums_passes_when_no_checksums_are_recorded() {
        let root = tempfile::tempdir().unwrap();
        let (folder, meta) = bundle(root.path());
        assert!(verify_checksums(&folder, &meta).is_ok());
    }

    #[test]
    fn read_tokenizer_files_reads_the_four_companions() {
        let root = tempfile::tempdir().unwrap();
        let (folder, _) = bundle(root.path());
        let tokens = read_tokenizer_files(&folder).unwrap();
        assert_eq!(tokens.tokenizer_file, b"{}".to_vec());
        assert_eq!(tokens.tokenizer_config_file, b"{}".to_vec());
    }

    #[test]
    fn check_json_companions_accepts_valid_json_only() {
        let (_, model) = fixture();
        let mut tokens = model.tokenizer_files;
        assert!(check_json_companions(&tokens).is_ok());
        tokens.config_file = b"not json".to_vec();
        assert!(check_json_companions(&tokens).is_err());
    }

    #[test]
    fn parse_pooling_maps_only_cls_and_mean() {
        assert_eq!(parse_pooling("cls"), Ok(Pooling::Cls));
        assert_eq!(parse_pooling("mean"), Ok(Pooling::Mean));
        assert!(parse_pooling("max").is_err());
    }

    #[test]
    fn parse_quantization_maps_only_none_static_and_dynamic() {
        assert_eq!(parse_quantization("none"), Ok(QuantizationMode::None));
        assert_eq!(parse_quantization("static"), Ok(QuantizationMode::Static));
        assert_eq!(parse_quantization("dynamic"), Ok(QuantizationMode::Dynamic));
        assert!(parse_quantization("int8").is_err());
    }

    #[test]
    fn parse_output_key_maps_absent_and_known_names() {
        assert_eq!(parse_output_key(None), Ok(None));
        assert_eq!(
            parse_output_key(Some("sentence_embedding")),
            Ok(Some(fastembed::OutputKey::ByName("sentence_embedding")))
        );
        assert!(parse_output_key(Some("logits")).is_err());
    }

    #[test]
    fn attach_additional_files_keeps_the_model_when_none_are_listed() {
        let root = tempfile::tempdir().unwrap();
        let (folder, meta) = bundle(root.path());
        let (_, model) = fixture();
        let model = attach_additional_files(&folder, &meta, model).unwrap();
        assert!(model.external_initializers.is_empty());
    }

    #[test]
    fn check_published_identity_accepts_a_fresh_bundle() {
        let root = tempfile::tempdir().unwrap();
        let (folder, meta) = bundle(root.path());
        let model = load(&folder, &meta).unwrap();
        assert!(check_published_identity(&meta, &model).is_ok());
    }

    #[test]
    fn content_hash_differs_ignores_a_missing_hash() {
        let (mut meta, _) = fixture();
        assert!(!content_hash_differs(&meta, "abc"));
        meta.content_hash = Some("abc".into());
        assert!(!content_hash_differs(&meta, "abc"));
        assert!(content_hash_differs(&meta, "xyz"));
    }

    #[test]
    fn bundle_identity_differs_ignores_other_prefixes() {
        let (mut meta, _) = fixture();
        meta.identity = "hf-anything".into();
        assert!(!bundle_identity_differs(&meta, "abc"));
        meta.identity = "bundle-abc".into();
        assert!(!bundle_identity_differs(&meta, "abc"));
        assert!(bundle_identity_differs(&meta, "xyz"));
    }
}

#[cfg(test)]
mod artifact_safety_tests {
    use super::*;

    fn bundle_with_outside_file() -> (tempfile::TempDir, std::path::PathBuf) {
        let outer = tempfile::tempdir().unwrap();
        let bundle = outer.path().join("bundle");
        std::fs::create_dir(&bundle).unwrap();
        std::fs::write(outer.path().join("secret.txt"), b"outside").unwrap();
        (outer, bundle)
    }

    #[test]
    fn an_artifact_name_that_leaves_the_model_folder_is_rejected_even_when_it_is_a_real_file() {
        let (_outer, bundle) = bundle_with_outside_file();
        let error = artifact(&bundle, "../secret.txt").unwrap_err();
        assert!(error.starts_with("Unsafe model artifact"), "{error}");
    }

    #[test]
    fn an_artifact_inside_the_model_folder_is_read() {
        let (_outer, bundle) = bundle_with_outside_file();
        std::fs::write(bundle.join("model.onnx"), b"inside").unwrap();
        assert_eq!(artifact(&bundle, "model.onnx").unwrap(), b"inside");
    }

    #[test]
    fn a_folder_where_an_artifact_file_is_expected_is_rejected() {
        let (_outer, bundle) = bundle_with_outside_file();
        std::fs::create_dir(bundle.join("model.onnx")).unwrap();
        let error = artifact(&bundle, "model.onnx").unwrap_err();
        assert!(error.starts_with("Unsafe model artifact"), "{error}");
    }

    #[test]
    fn a_missing_artifact_is_reported_by_name() {
        let (_outer, bundle) = bundle_with_outside_file();
        let error = artifact(&bundle, "absent.onnx").unwrap_err();
        assert!(
            error.starts_with("Missing model artifact absent.onnx"),
            "{error}"
        );
    }
}
