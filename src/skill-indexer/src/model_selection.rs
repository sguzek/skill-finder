//! Explicit local model resolution and atomic managed acquisition.
use crate::{
    config::Config,
    embed, index,
    managed_model::{self, Descriptor},
};
use fastembed::{EmbeddingModel, TextEmbedding, UserDefinedEmbeddingModel};
use reqwest::blocking::Client;
use serde_json::Value;
use std::{
    collections::BTreeSet,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

fn models(root: &Path) -> PathBuf {
    root.join(".index/models")
}

struct CacheEntry {
    identity: String,
    display_name: String,
    folder: PathBuf,
    bytes: u64,
    details: crate::model_inspection::Details,
    pooling: String,
}

/// Print completed cache entries without initializing or acquiring models.
pub fn list(root: &Path) -> Result<(), String> {
    let entries = cache_entries(root)?;
    let location = std::path::absolute(models(root)).map_err(|_| {
        "Cannot resolve model location. Check the configured skills root.".to_owned()
    })?;
    println!("model location: {}", location.display());
    if entries.is_empty() {
        println!("No downloaded models");
    }
    for entry in entries {
        print_entry(entry);
    }
    Ok(())
}

fn print_entry(entry: CacheEntry) {
    let stats = entry.details;
    let parameters = stats
        .parameters
        .map(|n| format!("{n} (stored ONNX initializer values)"))
        .unwrap_or_else(|| "unknown".into());
    let dimensions = stats
        .dimensions
        .map(|n| n.to_string())
        .unwrap_or_else(|| "unknown".into());
    let tokens = stats
        .tokens
        .map(|n| format!("{n} (metadata)"))
        .unwrap_or_else(|| "unknown".into());
    println!(
        "{}:\n  size: {:.2} MB\n  number of parameters: {parameters}\n  precision: {}\n  output dimensions: {dimensions}\n  maximum tokens: {tokens}\n  pooling: {}",
        entry.display_name,
        entry.bytes as f64 / 1_000_000.0,
        stats.precision.as_deref().unwrap_or("unknown"),
        entry.pooling
    );
}

fn cache_entries(root: &Path) -> Result<Vec<CacheEntry>, String> {
    let base = models(root);
    if !base.exists() {
        return Ok(Vec::new());
    }
    let mut entries = Vec::new();
    for entry in fs::read_dir(&base).map_err(|_| {
        format!(
            "Cannot read model cache {}. Check folder permissions.",
            base.display()
        )
    })? {
        let path = entry
            .map_err(|_| "Cannot enumerate model cache. Check .index/models access.".to_owned())?
            .path();
        if !path.is_dir()
            || path.to_string_lossy().ends_with(".partial")
            || partial_path(&path).exists()
        {
            continue;
        }
        if let Ok(meta) = managed_model::descriptor(&path) {
            if let Ok(model) = managed_model::load(&path, &meta) {
                let bytes = model_artifact_bytes(&meta.model_file, &model);
                let details = crate::model_inspection::inspect(&model, meta.output_key.as_deref());
                entries.push(CacheEntry {
                    display_name: meta.display_name().to_owned(),
                    identity: meta.identity,
                    folder: path,
                    bytes,
                    details,
                    pooling: meta.pooling,
                });
            }
            continue;
        }
        if let Some(info) = registry_for_folder(&path)
            && let Ok(model) = crate::embed::cache_artifacts(&path, &info)
        {
            let bytes = model_artifact_bytes(&info.model_file, &model);
            let mut details = crate::model_inspection::inspect(&model, None);
            details.dimensions = Some(info.dim as u64);
            let pooling = match TextEmbedding::get_default_pooling_method(&info.model) {
                Some(fastembed::Pooling::Cls) => "cls",
                Some(fastembed::Pooling::Mean) => "mean",
                _ => "unknown",
            }
            .into();
            entries.push(CacheEntry {
                identity: canonical(&info.model),
                display_name: canonical(&info.model),
                folder: path,
                bytes,
                details,
                pooling,
            });
        }
    }
    entries.sort_by(|a, b| (&a.display_name, &a.folder).cmp(&(&b.display_name, &b.folder)));
    disambiguate_entries(&mut entries);
    Ok(entries)
}

fn disambiguate_entries(entries: &mut [CacheEntry]) {
    let names: Vec<_> = entries
        .iter()
        .map(|entry| entry.display_name.clone())
        .collect();
    for entry in entries {
        if names
            .iter()
            .filter(|name| **name == entry.display_name)
            .count()
            > 1
        {
            let tag = format!("{:x}", md5::compute(&entry.identity));
            entry.display_name.push_str(&format!("@{}", &tag[..8]));
        }
    }
}

/// Read a friendly local encoder name without loading or acquiring the model.
pub fn display_model(root: &Path, identity: &str) -> String {
    managed_model::folder(root, identity)
        .ok()
        .and_then(|folder| managed_model::descriptor(&folder).ok())
        .map(|meta| meta.display_name().to_owned())
        .unwrap_or_else(|| identity.to_owned())
}

fn model_artifact_bytes(primary: &str, model: &UserDefinedEmbeddingModel) -> u64 {
    let mut names = BTreeSet::from([primary]);
    let mut bytes = model.onnx_file.len() as u64;
    for file in &model.external_initializers {
        if names.insert(file.file_name.as_str()) {
            bytes += file.buffer.len() as u64;
        }
    }
    bytes
}

fn registry_for_folder(path: &Path) -> Option<fastembed::ModelInfo<EmbeddingModel>> {
    let folder = path.file_name()?.to_str()?;
    TextEmbedding::list_supported_models()
        .into_iter()
        .find(|info| {
            folder == embed::sanitise_model_name(&info.model_code)
                || folder == embed::sanitise_model_name(&canonical(&info.model))
                || folder.eq_ignore_ascii_case(&format!("{:?}", info.model))
                || (info.model == EmbeddingModel::AllMiniLML6V2
                    && matches!(
                        folder,
                        "all-MiniLM-L6-v2" | "sentence-transformers_all-MiniLM-L6-v2"
                    ))
        })
}

fn canonical(model: &EmbeddingModel) -> String {
    if *model == EmbeddingModel::BGESmallENV15Q {
        return "BAAI/bge-small-en-v1.5".into();
    }
    TextEmbedding::list_supported_models()
        .into_iter()
        .find(|info| info.model == *model)
        .expect("registry model exists")
        .model_code
}

fn path_selector(value: &str) -> bool {
    value.contains('\\')
        || Path::new(value).is_file()
        || Path::new(value).is_absolute()
        || value.starts_with(['.', '\\'])
        || value.as_bytes().get(1) == Some(&b':')
        || value.to_ascii_lowercase().ends_with(".onnx")
}

/// Resolve and guard the invocation, then acquire and activate its local encoder.
pub fn select(config: &mut Config, selector: &str, force: bool) -> Result<(), String> {
    let _cache_lock = crate::publication::model_lock(&config.skills.root)?;
    if selector.trim().is_empty() {
        return Err(identifier_error(selector, "The --model selector is empty."));
    }
    if path_selector(selector) {
        return import(config, selector, force);
    }
    println!("Cache lookup: {selector}");
    let matches = matching_cache(&config.skills.root, selector)?;
    if matches.len() > 1 {
        return Err(identifier_error(
            selector,
            &format!(
                "Model name is ambiguous: {}. Use one of these exact cache directory names.",
                matches
                    .iter()
                    .map(|(_, path)| path.file_name().unwrap().to_str().unwrap_or("unknown"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    }
    if let Some((identity, folder)) = matches.into_iter().next() {
        config.embedding.model = identity;
        apply_prefix(config, &folder)?;
        guard(config, force)?;
        println!("Cache hit: {}; download skipped", folder.display());
        return validate_activation(&folder, &config.embedding.model);
    }
    println!("Cache miss: {selector}");
    let info = embed::resolve_model(selector);
    if let Some(model) = info {
        config.embedding.model = canonical(&model);
        guard(config, force)?;
        println!("Hugging Face registry resolved: {}", config.embedding.model);
        println!("Download starting: {}", config.embedding.model);
        acquire_registry(config, &model)?;
        println!(
            "Download completed; validated and activated: {}",
            config.embedding.model
        );
        return Ok(());
    }
    download(config, selector, force).map_err(|error| identifier_error(selector, &error))
}

fn acquire_registry(config: &Config, selected: &EmbeddingModel) -> Result<(), String> {
    let info = TextEmbedding::list_supported_models()
        .into_iter()
        .find(|info| &info.model == selected)
        .expect("registry model exists");
    let client = client()?;
    println!("Hugging Face metadata lookup: {}", info.model_code);
    let details = metadata(
        &client,
        &format!("https://huggingface.co/api/models/{}", info.model_code),
    )?;
    let revision = details["sha"].as_str().ok_or(
        "Hugging Face model has no revision. Check repository availability and retry --rebuild.",
    )?;
    safe_name(revision)?;
    let destination =
        models(&config.skills.root).join(embed::sanitise_model_name(&config.embedding.model));
    let partial = prepare_partial(&destination)?;
    let repository = partial.join(format!("models--{}", info.model_code.replace('/', "--")));
    let snapshot = repository.join("snapshots").join(revision);
    let mut files = vec![
        info.model_file.clone(),
        "tokenizer.json".into(),
        "config.json".into(),
        "special_tokens_map.json".into(),
        "tokenizer_config.json".into(),
    ];
    files.extend(info.additional_files);
    println!(
        "Hugging Face repository found: {}@{revision}; compatible registry artifacts selected",
        info.model_code
    );
    for name in files {
        fetch_artifact(&client, &info.model_code, revision, &name, &snapshot)?;
    }
    fs::create_dir_all(repository.join("refs"))
        .map_err(|_| "Cannot create model reference. Check cache permissions.".to_owned())?;
    fs::write(repository.join("refs/main"), revision)
        .map_err(|_| "Cannot write model reference. Check cache permissions.".to_owned())?;
    let mut encoder = crate::embed::validate_cache(&partial, &config.embedding.model)?;
    validate_vector(&mut encoder, Some(info.dim))?;
    fs::rename(partial, destination).map_err(|_| "Cannot finalize downloaded registry model. Check cache permissions and retry --rebuild.".to_owned())?;
    Ok(())
}

fn matching_cache(root: &Path, selector: &str) -> Result<Vec<(String, PathBuf)>, String> {
    let direct = models(root).join(embed::sanitise_model_name(selector));
    if direct.join("model-bundle.json").exists() && !partial_path(&direct).exists() {
        let meta = managed_model::descriptor(&direct)?;
        managed_model::load(&direct, &meta)?;
    }
    let selected = embed::resolve_model(selector);
    Ok(cache_entries(root)?
        .into_iter()
        .filter(|entry| {
            entry.identity.eq_ignore_ascii_case(selector)
                || entry.display_name.eq_ignore_ascii_case(selector)
                || entry
                    .folder
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(selector))
                || managed_model::descriptor(&entry.folder).is_ok_and(|meta| {
                    meta.aliases
                        .iter()
                        .any(|alias| alias.eq_ignore_ascii_case(selector))
                        || meta.display_name().eq_ignore_ascii_case(selector)
                        || meta
                            .display_name()
                            .rsplit('/')
                            .next()
                            .is_some_and(|name| name.eq_ignore_ascii_case(selector))
                })
                || selected.as_ref().is_some_and(|model| {
                    embed::resolve_model(&entry.identity).as_ref() == Some(model)
                })
        })
        .map(|entry| (entry.identity, entry.folder))
        .collect())
}

fn guard(config: &mut Config, force: bool) -> Result<(), String> {
    if force {
        println!("Compatibility: full rebuild requested");
        return Ok(());
    }
    let old = index::read_selected(config).ok().flatten();
    if let Some((manifest, _)) = old {
        // Preserve established registry spelling when it identifies the same local export.
        let old_id = &manifest.embedding_parameters;
        if old_id["provider"] == "local"
            && let Some(old_model) = old_id["model"].as_str()
        {
            let selected = embed::resolve_model(&config.embedding.model);
            if selected.is_some() && selected == embed::resolve_model(old_model) {
                config.embedding.model = old_model.to_owned();
            }
        }
        if old_id == &config.identity() {
            println!("Compatibility: existing index matches; incremental rebuild allowed");
            return Ok(());
        }
    }
    Err(format!(
        "The selected local model {} does not match an existing valid index. Add --rebuild to acquire and rebuild with this model.",
        config.embedding.model
    ))
}

fn apply_prefix(config: &mut Config, folder: &Path) -> Result<(), String> {
    if folder.join("model-bundle.json").exists() {
        let meta = managed_model::descriptor(folder)?;
        if config.embedding.options.query_prefix.is_none() {
            config.embedding.options.query_prefix = Some(meta.query_prefix);
        }
    }
    Ok(())
}

fn validate_activation(folder: &Path, model_name: &str) -> Result<(), String> {
    println!("Validating model artifacts: {}", folder.display());
    if folder.join("model-bundle.json").exists() {
        embed::initialize_runtime()?;
        let mut model = managed_model::activate(folder)?;
        validate_vector(&mut model, registry_dimension(model_name))?;
    } else {
        // Registry activation uses the indexer's independent offline loader.
        let mut encoder = crate::embed::validate_cache(folder, model_name)?;
        validate_vector(&mut encoder, registry_dimension(model_name))?;
    }
    let display = managed_model::descriptor(folder)
        .map(|meta| meta.display_name().to_owned())
        .unwrap_or_else(|_| model_name.to_owned());
    println!("Activated local model: {display}");
    Ok(())
}

fn validate_vector(model: &mut TextEmbedding, expected: Option<usize>) -> Result<(), String> {
    let vectors = model.embed(["Embedding compatibility validation"], None).map_err(|_| "ONNX model is not compatible with embedding inference. Supply an ONNX text encoder with compatible outputs and pooling metadata.".to_owned())?;
    if vectors.len() != 1
        || vectors[0].is_empty()
        || vectors[0].iter().any(|value| !value.is_finite())
        || expected.is_some_and(|dimension| vectors[0].len() != dimension)
    {
        return Err("ONNX model produced an invalid validation vector. Supply a compatible embedding encoder and pooling metadata.".into());
    }
    Ok(())
}

fn registry_dimension(model: &str) -> Option<usize> {
    let selected = embed::resolve_model(model)?;
    TextEmbedding::list_supported_models()
        .into_iter()
        .find(|info| info.model == selected)
        .map(|info| info.dim)
}

fn import(config: &mut Config, selector: &str, force: bool) -> Result<(), String> {
    println!("Model path lookup: {selector}");
    let file = Path::new(selector).canonicalize().map_err(|_| {
        format!(
            "Cannot read model file {selector}. Check the path, file existence and permissions."
        )
    })?;
    if !file.is_file() {
        return Err(format!(
            "Cannot read model file {selector}. Supply a regular ONNX model file."
        ));
    }
    if file
        .extension()
        .is_none_or(|extension| !extension.eq_ignore_ascii_case("onnx"))
    {
        return Err(format!(
            "Unsupported model artifact {selector}. Supply an ONNX model and its tokenizer/configuration companions."
        ));
    }
    let source = file.parent().expect("file parent exists");
    let mut meta = import_metadata(source, &file)?;
    let user_model = managed_model::load(source, &meta)?;
    let fingerprint = managed_model::fingerprint(&meta, &user_model)?;
    meta.identity = format!("bundle-{fingerprint}");
    meta.content_hash = Some(fingerprint);
    meta.aliases.push(selector.to_owned());
    config.embedding.model = meta.identity.clone();
    if config.embedding.options.query_prefix.is_none() {
        config.embedding.options.query_prefix = Some(meta.query_prefix.clone());
    }
    guard(config, force)?;
    let destination = models(&config.skills.root).join(&meta.identity);
    if destination.is_dir() && !partial_path(&destination).exists() {
        println!(
            "Cache hit: {}; import and download skipped",
            destination.display()
        );
        return validate_activation(&destination, &meta.identity);
    }
    let partial = prepare_partial(&destination)?;
    println!("Import starting: {selector}");
    let mut files = vec![
        meta.model_file.clone(),
        "tokenizer.json".into(),
        "config.json".into(),
        "special_tokens_map.json".into(),
        "tokenizer_config.json".into(),
    ];
    files.extend(meta.additional_files.iter().cloned());
    for name in files {
        copy_artifact(source, &partial, &name)?;
        println!("Imported: {name}");
    }
    if managed_model::load(&partial, &meta)? != user_model {
        return Err("Source model changed during import. Keep the original bundle unchanged and retry --rebuild.".into());
    }
    write_descriptor(&partial, &meta)?;
    finish_bundle(&partial, &destination, &meta.identity)
}

fn import_metadata(source: &Path, file: &Path) -> Result<Descriptor, String> {
    let filename = file
        .strip_prefix(source)
        .map_err(|_| {
            "Model file is outside its companion folder. Supply a complete ONNX bundle.".to_owned()
        })?
        .to_string_lossy()
        .replace('\\', "/");
    if source.join("model-bundle.json").exists() {
        let mut meta = managed_model::descriptor(source)?;
        meta.identity.clear();
        meta.aliases.clear();
        meta.checksums.clear();
        meta.content_hash = None;
        meta.model_file = filename;
        return Ok(meta);
    }
    let config: Value =
        serde_json::from_slice(&fs::read(source.join("config.json")).map_err(|_| {
            "Missing model companion config.json. Supply it beside the ONNX file.".to_owned()
        })?)
        .map_err(|_| "Invalid model config.json. Supply valid encoder configuration.".to_owned())?;
    let name = config["_name_or_path"].as_str().unwrap_or("");
    let known = embed::resolve_model(name);
    let pooling = if let Some(model) = &known {
        match TextEmbedding::get_default_pooling_method(model) {
            Some(fastembed::Pooling::Mean) => "mean",
            _ => "cls",
        }
    } else {
        let pooling: Value = serde_json::from_slice(&fs::read(source.join("1_Pooling/config.json")).map_err(|_| "Missing pooling metadata 1_Pooling/config.json. Supply sentence-transformers pooling configuration or model-bundle.json with pooling and quantization.".to_owned())?).map_err(|_| "Invalid pooling metadata. Correct 1_Pooling/config.json.".to_owned())?;
        match (pooling["pooling_mode_cls_token"].as_bool(), pooling["pooling_mode_mean_tokens"].as_bool()) { (Some(true), Some(false)) => "cls", (Some(false), Some(true)) => "mean", _ => return Err("Unsupported pooling configuration. Supply exactly one supported cls or mean pooling mode.".into()) }
    };
    let quantization = if filename.contains("quantized") || filename.contains("_q") {
        "dynamic"
    } else if known.as_ref().is_some_and(|model| {
        TextEmbedding::get_quantization_mode(model) == fastembed::QuantizationMode::Static
    }) {
        "static"
    } else {
        "none"
    };
    Ok(Descriptor {
        identity: String::new(),
        aliases: vec![],
        source_repository: None,
        model_file: filename,
        pooling: pooling.into(),
        quantization: quantization.into(),
        additional_files: vec![],
        output_key: None,
        content_hash: None,
        checksums: Default::default(),
        query_prefix: crate::config::EmbeddingOptions::default()
            .effective_query_prefix(name)
            .into(),
    })
}

fn partial_path(folder: &Path) -> PathBuf {
    let mut value = folder.as_os_str().to_os_string();
    value.push(".partial");
    PathBuf::from(value)
}
fn prepare_partial(folder: &Path) -> Result<PathBuf, String> {
    let partial = partial_path(folder);
    if partial.exists() {
        fs::remove_dir_all(&partial).map_err(|_| {
            format!(
                "Cannot remove incomplete cache {}. Check folder permissions.",
                partial.display()
            )
        })?;
    }
    fs::create_dir_all(&partial).map_err(|_| {
        format!(
            "Cannot create model cache {}. Check folder permissions.",
            partial.display()
        )
    })?;
    Ok(partial)
}
fn copy_artifact(source: &Path, target: &Path, name: &str) -> Result<(), String> {
    safe_name(name)?;
    let destination = target.join(name);
    fs::create_dir_all(destination.parent().expect("artifact parent exists"))
        .map_err(|_| "Cannot create model artifact folder. Check cache permissions.".to_owned())?;
    fs::copy(source.join(name), destination).map_err(|_| {
        format!("Cannot import model artifact {name}. Check companion files and cache permissions.")
    })?;
    Ok(())
}
fn safe_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || Path::new(name).is_absolute()
        || name.contains(['\\', ':'])
        || name.split('/').any(|part| part == ".." || part == ".")
    {
        return Err(format!(
            "Unsafe model artifact path {name}. Supply repository-relative artifact paths."
        ));
    }
    Ok(())
}
fn write_descriptor(folder: &Path, meta: &Descriptor) -> Result<(), String> {
    let mut meta = meta.clone();
    let mut files = vec![
        meta.model_file.clone(),
        "tokenizer.json".into(),
        "config.json".into(),
        "special_tokens_map.json".into(),
        "tokenizer_config.json".into(),
    ];
    files.extend(meta.additional_files.iter().cloned());
    for file in files {
        let bytes = fs::read(folder.join(&file)).map_err(|_| {
            format!("Cannot checksum model artifact {file}. Check cache permissions.")
        })?;
        meta.checksums
            .insert(file, format!("{:x}", md5::compute(bytes)));
    }
    fs::write(
        folder.join("model-bundle.json"),
        serde_json::to_vec_pretty(&meta)
            .map_err(|_| "Cannot serialize model descriptor. Check model metadata.".to_owned())?,
    )
    .map_err(|_| "Cannot write model descriptor. Check model cache permissions.".into())
}
fn finish_bundle(partial: &Path, folder: &Path, model: &str) -> Result<(), String> {
    validate_activation(partial, model)?;
    if folder.exists() {
        return Err(format!(
            "Model cache {} already exists but is incomplete. Move it aside and retry --rebuild.",
            folder.display()
        ));
    }
    fs::rename(partial, folder).map_err(|_| {
        format!(
            "Cannot finalize model cache {}. Check folder permissions and retry.",
            folder.display()
        )
    })?;
    println!("Model cache finalized: {}", folder.display());
    Ok(())
}

fn client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|_| "Cannot initialize Hugging Face connection. Check TLS configuration.".into())
}
fn metadata(client: &Client, url: &str) -> Result<Value, String> {
    let response = client.get(url).send().map_err(|_| {
        "Hugging Face network lookup failed. Check connectivity and retry.".to_owned()
    })?;
    let status = response.status();
    if status.as_u16() == 404 {
        return Err(
            "Hugging Face model not found. Check the exact repository ID or model name.".into(),
        );
    }
    if matches!(status.as_u16(), 401 | 403) {
        return Err(
            "Hugging Face access denied. Choose a publicly accessible ONNX model repository."
                .into(),
        );
    }
    if !status.is_success() {
        return Err(format!(
            "Hugging Face metadata lookup failed with HTTP {}. Check the service and retry.",
            status.as_u16()
        ));
    }
    response
        .json()
        .map_err(|_| "Invalid Hugging Face model metadata. Check the repository and retry.".into())
}
fn download(config: &mut Config, selector: &str, force: bool) -> Result<(), String> {
    println!("Hugging Face metadata lookup: {selector}");
    let client = client()?;
    let repository = resolve_repository(&client, selector)?;
    let details = metadata(
        &client,
        &format!("https://huggingface.co/api/models/{repository}"),
    )?;
    let revision = details["sha"].as_str().ok_or("Hugging Face repository has no immutable revision. Choose a repository with a published ONNX revision.")?;
    safe_name(revision)?;
    let (files, model_file) = embedding_artifacts(&details, &repository)?;
    config.embedding.model = repository_identity(&repository, revision);
    guard(config, force).map_err(|error| error.replace(&config.embedding.model, &repository))?;
    let destination = download_folder(&config.skills.root, &repository, &config.embedding.model)?;
    let partial = prepare_partial(&destination)?;
    println!("Resolved repository: {repository}@{revision}");
    let mut needed = vec![
        model_file.clone(),
        "tokenizer.json".into(),
        "config.json".into(),
        "special_tokens_map.json".into(),
        "tokenizer_config.json".into(),
    ];
    needed.extend(
        files
            .iter()
            .filter(|file| matches!(file.as_str(), "1_Pooling/config.json" | "model-bundle.json"))
            .cloned(),
    );
    needed.extend(
        files
            .iter()
            .filter(|file| file.ends_with(".onnx_data") || file.ends_with(".onnx.data"))
            .cloned(),
    );
    for name in &needed {
        fetch_artifact(&client, &repository, revision, name, &partial)?;
    }
    if partial.join("model-bundle.json").exists() {
        let descriptor = managed_model::descriptor(&partial)?;
        for name in descriptor.additional_files {
            if !needed.contains(&name) {
                fetch_artifact(&client, &repository, revision, &name, &partial)?;
                needed.push(name);
            }
        }
    }
    let mut meta = import_metadata(&partial, &partial.join(&model_file))?;
    meta.identity = config.embedding.model.clone();
    meta.source_repository = Some(repository.clone());
    meta.aliases = vec![selector.into(), repository];
    meta.additional_files.extend(
        needed
            .into_iter()
            .filter(|file| file.ends_with(".onnx_data") || file.ends_with(".onnx.data")),
    );
    meta.additional_files.sort();
    meta.additional_files.dedup();
    meta.content_hash = Some(managed_model::fingerprint(
        &meta,
        &managed_model::load(&partial, &meta)?,
    )?);
    write_descriptor(&partial, &meta)?;
    apply_prefix(config, &partial)?;
    finish_bundle(&partial, &destination, &meta.identity)
}
fn embedding_artifacts(details: &Value, repository: &str) -> Result<(Vec<String>, String), String> {
    let files: Vec<String> = details["siblings"]
        .as_array()
        .ok_or("Hugging Face repository has no file listing. Choose a compatible ONNX repository.")?
        .iter()
        .filter_map(|file| file["rfilename"].as_str().map(str::to_owned))
        .collect();
    let onnx: Vec<_> = files
        .iter()
        .filter(|file| file.ends_with(".onnx"))
        .collect();
    if onnx.len() != 1 {
        return Err(format!(
            "Repository {repository} has {} ONNX choices. Download the intended model bundle and select its explicit .onnx path.",
            onnx.len()
        ));
    }
    for companion in [
        "tokenizer.json",
        "config.json",
        "special_tokens_map.json",
        "tokenizer_config.json",
    ] {
        if !files.iter().any(|file| file == companion) {
            return Err(format!(
                "Repository {repository} lacks required embedding artifact {companion}. Choose a complete ONNX embedding export or import a bundle with explicit metadata."
            ));
        }
    }
    let model_file = onnx[0].clone();
    Ok((files, model_file))
}

fn identifier_error(selector: &str, reason: &str) -> String {
    if reason.starts_with("Model identifier ") {
        return reason.to_owned();
    }
    format!(
        "Model identifier {selector:?}: {reason} Use owner/model, for example BAAI/bge-base-en-v1.5; a short name must be an exact unambiguous match. Repository URLs are not identifiers; use their owner/model portion. A literal local .onnx path or known cache folder name is also accepted. List downloaded models with skill-indexer --model '?'. Example: skill-indexer rebuild --model BAAI/bge-base-en-v1.5 --rebuild"
    )
}

fn repository_identity(repository: &str, revision: &str) -> String {
    format!(
        "hf-{}-{:x}-{revision}",
        embed::sanitise_model_name(repository),
        md5::compute(repository)
    )
}

fn download_folder(root: &Path, repository: &str, identity: &str) -> Result<PathBuf, String> {
    let clean = models(root).join(embed::sanitise_model_name(repository));
    if !clean.exists() {
        return Ok(clean);
    }
    let suffix = identity.rsplit('-').next().unwrap_or(identity);
    let folder = models(root).join(format!(
        "{}-{suffix}-{:x}",
        embed::sanitise_model_name(repository),
        md5::compute(identity)
    ));
    if folder.exists() {
        return Err(format!(
            "Model cache {} is already occupied. Select its cache directory explicitly or move an incomplete entry aside before retrying --rebuild.",
            folder.display()
        ));
    }
    println!(
        "Cache name collision: {}; using {}",
        clean.display(),
        folder.display()
    );
    Ok(folder)
}

fn resolve_repository(client: &Client, selector: &str) -> Result<String, String> {
    if !selector.chars().all(|character| {
        character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.' | '/')
    }) {
        return Err(identifier_error(
            selector,
            "Invalid Hugging Face model identifier. Use letters, digits, dots, underscores and hyphens.",
        ));
    }
    if selector.contains('/') {
        if selector.split('/').count() != 2 || selector.split('/').any(str::is_empty) {
            return Err(identifier_error(
                selector,
                "Invalid Hugging Face repository ID.",
            ));
        }
        safe_name(selector)?;
        return Ok(selector.into());
    }
    let url = reqwest::Url::parse_with_params(
        "https://huggingface.co/api/models",
        &[("search", selector), ("limit", "100")],
    )
    .map_err(|_| "Cannot form Hugging Face lookup. Supply a valid exact model name.".to_owned())?;
    let result = metadata(client, url.as_str())?;
    exact_repository(&result, selector)
}

fn exact_repository(result: &Value, selector: &str) -> Result<String, String> {
    let entries = result
        .as_array()
        .ok_or("Invalid Hugging Face search response. Retry using an exact owner/repository ID.")?;
    if entries.len() >= 100 {
        return Err("Hugging Face search results are incomplete. Supply the exact owner/repository ID to avoid ambiguous selection.".into());
    }
    let matches: Vec<_> = result
        .as_array()
        .ok_or("Invalid Hugging Face search response. Retry using an exact owner/repository ID.")?
        .iter()
        .filter_map(|item| item["id"].as_str())
        .filter(|id| id.rsplit('/').next() == Some(selector))
        .collect();
    match matches.as_slice() {
        [id] => Ok((*id).into()),
        [] => Err(identifier_error(selector, "Hugging Face model not found.")),
        _ => Err(identifier_error(
            selector,
            &format!("Hugging Face model is ambiguous: {}.", matches.join(", ")),
        )),
    }
}
fn fetch_artifact(
    client: &Client,
    repository: &str,
    revision: &str,
    name: &str,
    folder: &Path,
) -> Result<(), String> {
    safe_name(name)?;
    println!("Downloading: {name}");
    let mut response = client
        .get(format!(
            "https://huggingface.co/{repository}/resolve/{revision}/{name}"
        ))
        .send()
        .map_err(|_| {
            format!("Model download failed for {name}. Check connectivity and retry --rebuild.")
        })?;
    if !response.status().is_success() {
        return Err(format!(
            "Model download {name} returned HTTP {}. Check repository access and retry --rebuild.",
            response.status().as_u16()
        ));
    }
    let destination = folder.join(name);
    fs::create_dir_all(destination.parent().expect("artifact parent exists"))
        .map_err(|_| "Cannot create download folder. Check cache permissions.".to_owned())?;
    let mut file = fs::File::create(destination)
        .map_err(|_| "Cannot write downloaded model. Check cache permissions.".to_owned())?;
    let mut buffer = [0u8; 65536];
    let mut total = 0u64;
    let mut progress = 0u64;
    loop {
        let count = response.read(&mut buffer).map_err(|_| format!("Model download interrupted for {name}. Retry --rebuild to discard the partial download."))?;
        if count == 0 {
            break;
        }
        file.write_all(&buffer[..count]).map_err(|_| {
            "Cannot store model download. Check disk space and cache permissions.".to_owned()
        })?;
        total += count as u64;
        if total - progress >= 8 * 1024 * 1024 {
            println!("Download progress: {name}: {total} bytes");
            progress = total;
        }
    }
    println!("Download completed: {name}: {total} bytes");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{net::TcpListener, thread};

    #[test]
    fn compatibility_guard_uses_selected_file() {
        // A matching default cannot authorize a different output's embedding space.
        let root = tempfile::tempdir().unwrap();
        let binary = root.path().join("bin/indexer.exe");
        fs::create_dir(binary.parent().unwrap()).unwrap();
        let mut config = Config::load(
            &binary,
            Some(root.path().to_str().unwrap()),
            &Default::default(),
        )
        .unwrap();
        let default = config.index_path();
        let mut value = json!({"schema_version":3,"embedding_parameters":config.identity(),"built_at":"2026-11-12T00:00:00Z","skill_count":0,"file_md5":{},"skills":[]});
        fs::create_dir_all(default.parent().unwrap()).unwrap();
        fs::write(default, value.to_string()).unwrap();
        assert!(guard(&mut config, false).is_ok());
        let selected = root.path().join("selected.json");
        config.output = Some(selected.clone());
        value["embedding_parameters"]["model"] = json!("another-model");
        fs::write(&selected, value.to_string()).unwrap();
        assert!(guard(&mut config, false).unwrap_err().contains("--rebuild"));
        value["embedding_parameters"] = config.identity();
        fs::write(selected, value.to_string()).unwrap();
        assert!(guard(&mut config, false).is_ok());
    }

    #[test]
    fn exact_hub_names_reject_ambiguity() {
        // Only an exact unambiguous basename may resolve to a repository.
        assert_eq!(
            exact_repository(&json!([{"id":"owner/encoder"}]), "encoder").unwrap(),
            "owner/encoder"
        );
        assert!(
            exact_repository(&json!([{"id":"a/encoder"},{"id":"b/encoder"}]), "encoder")
                .unwrap_err()
                .contains("ambiguous")
        );
        assert!(
            exact_repository(&json!([{"id":"a/encoder-large"}]), "encoder")
                .unwrap_err()
                .contains("not found")
        );
        let page = json!(
            (0..100)
                .map(|index| json!({"id":format!("owner{index}/encoder")}))
                .collect::<Vec<_>>()
        );
        assert!(
            exact_repository(&page, "encoder")
                .unwrap_err()
                .contains("incomplete")
        );
    }

    #[test]
    fn explicit_paths_never_become_hub_names() {
        // Filesystem syntax remains a local failure, while owner/repository stays a hub ID.
        for value in [
            "./absent.bin",
            "../absent.bin",
            r"C:\models\absent.bin",
            r"models\absent.bin",
            "missing.onnx",
        ] {
            assert!(path_selector(value), "{value}");
        }
        assert!(!path_selector("owner/repository"));
    }

    #[test]
    fn repository_ids_reject_url_metacharacters() {
        // A supposed exact repository must not alter URL path/query/fragment semantics.
        let client = client().unwrap();
        for value in [
            "owner/repo?x=1",
            "owner/repo#fragment",
            "owner/repo%2ffile",
            "owner//repo",
            "/repo",
        ] {
            assert!(resolve_repository(&client, value).is_err(), "{value}");
        }
    }

    #[test]
    fn hub_metadata_failures_are_distinct() {
        // Mock responses identify absent, private and unavailable repositories without echoing bodies.
        for (status, expected) in [
            (404, "not found"),
            (403, "access denied"),
            (503, "HTTP 503"),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let server = thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buffer = [0u8; 4096];
                assert!(stream.read(&mut buffer).unwrap() > 0);
                write!(stream, "HTTP/1.1 {status} Error\r\nContent-Length: 16\r\nConnection: close\r\n\r\nsensitive-secret").unwrap();
            });
            let error = metadata(&client().unwrap(), &url).unwrap_err();
            assert!(error.contains(expected), "{error}");
            assert!(!error.contains("sensitive-secret"));
            server.join().unwrap();
        }
    }

    #[test]
    fn incomplete_registry_caches_are_not_listed() {
        // A named empty or partial directory does not claim a downloaded encoder.
        let root = tempfile::tempdir().unwrap();
        for name in [
            "BAAI_bge-small-en-v1.5",
            "all-MiniLM-L6-v2",
            "bundle-incomplete.partial",
        ] {
            fs::create_dir_all(models(root.path()).join(name)).unwrap();
        }
        assert!(cache_entries(root.path()).unwrap().is_empty());
    }

    #[test]
    fn hub_artifacts_require_embedding_bundle() {
        // Metadata can reject language-model-only or ambiguous repositories before downloading.
        let missing = json!({"siblings":[{"rfilename":"model.safetensors"}]});
        assert!(
            embedding_artifacts(&missing, "owner/model")
                .unwrap_err()
                .contains("0 ONNX choices")
        );
        let incomplete = json!({"siblings":[{"rfilename":"onnx/model.onnx"}]});
        assert!(
            embedding_artifacts(&incomplete, "owner/model")
                .unwrap_err()
                .contains("tokenizer.json")
        );
        let names = [
            "onnx/model.onnx",
            "tokenizer.json",
            "config.json",
            "special_tokens_map.json",
            "tokenizer_config.json",
            "1_Pooling/config.json",
        ];
        let complete = json!({"siblings":names.into_iter().map(|name| json!({"rfilename":name})).collect::<Vec<_>>()});
        assert_eq!(
            embedding_artifacts(&complete, "owner/model").unwrap().1,
            "onnx/model.onnx"
        );
    }

    #[test]
    fn known_minilm_alias_folder_is_recognized() {
        // Established alias cache paths must remain discoverable after adding canonical selection.
        let info = registry_for_folder(Path::new("all-MiniLM-L6-v2")).unwrap();
        assert_eq!(info.model, EmbeddingModel::AllMiniLML6V2);
    }
    #[test]
    fn clean_cache_names_preserve_collisions() {
        // A distinct repository or revision cannot replace an occupied portable source folder.
        let root = tempfile::tempdir().unwrap();
        let clean = models(root.path()).join("BAAI_bge-base-en-v1.5");
        assert_eq!(
            download_folder(root.path(), "BAAI/bge-base-en-v1.5", "hf-first").unwrap(),
            clean
        );
        fs::create_dir_all(&clean).unwrap();
        fs::write(clean.join("retained"), "original").unwrap();
        let collision = download_folder(root.path(), "BAAI/bge-base-en-v1.5", "hf-second").unwrap();
        assert_ne!(clean, collision);
        assert_eq!(
            fs::read_to_string(clean.join("retained")).unwrap(),
            "original"
        );
    }

    #[test]
    fn identifier_errors_include_usage() {
        // Failed names show a usable full command and all accepted selector formats.
        let error = exact_repository(&json!([]), "unknown").unwrap_err();
        for expected in [
            "unknown",
            "owner/model",
            "BAAI/bge-base-en-v1.5",
            "unambiguous",
            ".onnx",
            "--model '?'",
            "--rebuild",
        ] {
            assert!(error.contains(expected), "{expected}: {error}");
        }
    }
    #[test]
    fn duplicate_sources_are_selectable() {
        // Friendly collision discriminators select precisely one revision without hiding either cache.
        let root = tempfile::tempdir().unwrap();
        for identity in ["hf-owner_model-first", "hf-owner_model-second"] {
            let path = models(root.path()).join(identity);
            fs::create_dir_all(&path).unwrap();
            for name in [
                "tokenizer.json",
                "config.json",
                "special_tokens_map.json",
                "tokenizer_config.json",
            ] {
                fs::write(path.join(name), "{}").unwrap();
            }
            fs::write(path.join("model.onnx"), [1, 2, 3]).unwrap();
            fs::write(path.join("model-bundle.json"), json!({"identity":identity, "aliases":["owner/model"], "pooling":"cls", "quantization":"none", "model_file":"model.onnx"}).to_string()).unwrap();
        }
        let entries = cache_entries(root.path()).unwrap();
        assert_eq!(entries.len(), 2);
        assert_ne!(entries[0].display_name, entries[1].display_name);
        assert!(
            entries
                .iter()
                .all(|entry| entry.display_name.starts_with("owner/model@"))
        );
        assert_eq!(matching_cache(root.path(), "owner/model").unwrap().len(), 2);
        assert_eq!(
            matching_cache(root.path(), &entries[0].display_name)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(matching_cache(root.path(), "model").unwrap().len(), 2);
    }
    #[test]
    fn repository_identity_preserves_ownership() {
        // Repositories with the same sanitized folder name must never share an encoder identity.
        assert_eq!(
            embed::sanitise_model_name("a_b/c"),
            embed::sanitise_model_name("a/b_c")
        );
        assert_ne!(
            repository_identity("a_b/c", "same-revision"),
            repository_identity("a/b_c", "same-revision")
        );
    }
}
