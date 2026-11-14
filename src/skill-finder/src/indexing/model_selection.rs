//! Read-only inspection of completed registry and managed model caches.
use crate::indexing::{embed, managed_model};
use fastembed::{EmbeddingModel, TextEmbedding, UserDefinedEmbeddingModel};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

fn models(root: &Path) -> PathBuf {
    root.join("models")
}

struct CacheEntry {
    identity: String,
    display_name: String,
    folder: PathBuf,
    bytes: u64,
    details: crate::indexing::model_inspection::Details,
    pooling: String,
}

/// Print completed cache entries without initializing or acquiring models.
pub fn list(root: &Path) -> Result<(), String> {
    let entries = cache_entries(root)?;
    let location = std::path::absolute(models(root)).map_err(|_| {
        "Cannot resolve model location beside the executable. Check the installation directory."
            .to_owned()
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
            .map_err(|_| "Cannot enumerate model cache. Check access to the models directory beside the executable.".to_owned())?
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
                let details =
                    crate::indexing::model_inspection::inspect(&model, meta.output_key.as_deref());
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
            && let Ok(model) = crate::indexing::embed::cache_artifacts(&path, &info)
        {
            let bytes = model_artifact_bytes(&info.model_file, &model);
            let mut details = crate::indexing::model_inspection::inspect(&model, None);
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

fn partial_path(folder: &Path) -> PathBuf {
    let mut partial = folder.as_os_str().to_os_string();
    partial.push(".partial");
    PathBuf::from(partial)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_are_stored_beside_the_executable() {
        // All inspection uses the application cache regardless of source or index paths.
        assert_eq!(
            models(Path::new("D:/install")),
            PathBuf::from("D:/install/models")
        );
    }

    #[test]
    fn incomplete_registry_caches_are_not_listed() {
        // Empty or partial directories cannot claim to contain an available encoder.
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
    fn known_minilm_alias_folder_is_recognized() {
        // Existing non-default registry caches remain inspectable without runtime activation.
        let info = registry_for_folder(Path::new("all-MiniLM-L6-v2")).unwrap();
        assert_eq!(info.model, EmbeddingModel::AllMiniLML6V2);
    }

    #[test]
    fn duplicate_sources_keep_readable_discriminators() {
        // Older immutable identities with equal source labels must remain distinguishable.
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
            fs::write(path.join("model-bundle.json"), serde_json::json!({"identity":identity, "aliases":["owner/model"], "pooling":"cls", "quantization":"none", "model_file":"model.onnx"}).to_string()).unwrap();
        }
        let entries = cache_entries(root.path()).unwrap();
        assert_eq!(entries.len(), 2);
        assert_ne!(entries[0].display_name, entries[1].display_name);
        assert!(
            entries
                .iter()
                .all(|entry| entry.display_name.starts_with("owner/model@"))
        );
    }
}
