//! The built-in local encoder used by index writers.

use std::{
    fs,
    path::{Path, PathBuf},
};

use fastembed::TextEmbedding;

use crate::{
    granite,
    indexing::{
        logging::Logger,
        publication::{self, IndexLock, LockError},
    },
};

/// Produces vectors for the supplied prepared skill descriptions.
pub trait Embedder {
    /// Prepare model state before discovery or publication work.
    fn start(&mut self, _logger: &Logger) -> Result<(), String> {
        Ok(())
    }

    /// Ensure a reusable index can still be searched when its model cache is absent.
    fn ensure_available(&mut self) -> Result<(), String> {
        Ok(())
    }

    /// Embed one skill description.
    fn embed(&mut self, text: &str) -> Result<Vec<f32>, String>;

    /// Embed a batch in input order, with one result per description.
    fn embed_batch(&mut self, texts: &[String]) -> Vec<Result<Vec<f32>, String>> {
        texts.iter().map(|text| self.embed(text)).collect()
    }
}

/// Use the cached Granite encoder or acquire it under the shared model lock.
pub fn create(index_directory: &Path) -> Result<Box<dyn Embedder>, String> {
    prepare(index_directory, None)?.load()
}

/// Model state prepared for one build or rebuild.
pub(crate) struct ModelCache {
    folder: PathBuf,
    acquisition: Option<IndexLock>,
}

/// Clear leftover downloads under the shared model lock before any encoder work.
pub(crate) fn prepare(
    index_directory: &Path,
    logger: Option<&Logger>,
) -> Result<ModelCache, String> {
    let lock = publication::model_lock(index_directory).map_err(|error| {
        let severity = if matches!(error, LockError::Busy(_)) {
            "WARN"
        } else {
            "ERROR"
        };
        log_prepare_failure(logger, severity, error.to_string())
    })?;
    let folder = granite::model_folder(index_directory);
    clear_partial_cache(&folder.with_extension("partial"))
        .map_err(|message| log_prepare_failure(logger, "ERROR", message))?;
    // A completed cache is read-only. Keep the lock only until a missing cache is acquired.
    let acquisition = (!folder.exists()).then_some(lock);
    Ok(ModelCache {
        folder,
        acquisition,
    })
}

fn log_prepare_failure(logger: Option<&Logger>, severity: &str, message: String) -> String {
    if let Some(logger) = logger {
        let _ = logger.write(severity, None, &message);
    }
    message
}

impl ModelCache {
    /// Load the completed cache or finish acquiring it before releasing the model lock.
    pub(crate) fn load(self) -> Result<Box<dyn Embedder>, String> {
        granite::initialize_runtime()?;
        let model = if let Some(_lock) = self.acquisition {
            acquire_model(&self.folder, &self.folder.with_extension("partial"))?
        } else {
            granite::load(&self.folder)?
        };
        Ok(Box::new(LocalEmbedder(model)))
    }
}

fn clear_partial_cache(partial: &Path) -> Result<(), String> {
    match fs::remove_dir_all(partial) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "The incomplete local model cache at {} could not be removed: {error}. Check access to the models directory beside the selected index.",
            partial.display()
        )),
    }
}

fn acquire_model(folder: &Path, partial: &Path) -> Result<TextEmbedding, String> {
    fs::create_dir_all(partial).map_err(|error| {
        format!(
            "The model download directory at {} could not be created: {error}. Check access to the models directory beside the selected index.",
            partial.display()
        )
    })?;
    println!(
        "Download starting: {} ({})",
        granite::MODEL,
        granite::REPOSITORY
    );
    granite::acquire(partial)?;
    let model = granite::load(partial)?;
    fs::rename(partial, folder).map_err(|error| {
        format!(
            "The model download could not be moved to {}: {error}. Check access to the models directory beside the selected index.",
            folder.display()
        )
    })?;
    println!(
        "Download completed: {}; cache: {}",
        granite::MODEL,
        folder.display()
    );
    Ok(model)
}

const EMBEDDING_FAILURE: &str = "The local model could not embed the skill descriptions. Check the cached model files in the models directory beside the selected index.";

struct LocalEmbedder(TextEmbedding);

impl Embedder for LocalEmbedder {
    fn embed(&mut self, text: &str) -> Result<Vec<f32>, String> {
        granite::embed(&mut self.0, &[text])
            .ok()
            .and_then(|vectors| vectors.into_iter().next())
            .ok_or_else(|| EMBEDDING_FAILURE.to_owned())
    }

    fn embed_batch(&mut self, texts: &[String]) -> Vec<Result<Vec<f32>, String>> {
        if texts.is_empty() {
            return Vec::new();
        }
        match granite::embed(&mut self.0, texts) {
            Ok(vectors) => vectors.into_iter().map(Ok).collect(),
            Err(()) => texts
                .iter()
                .map(|_| Err(EMBEDDING_FAILURE.to_owned()))
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preparing_a_completed_cache_keeps_it_and_releases_the_lock() {
        // Leftover cleanup preserves a complete cache and does not serialize inference.
        let root = tempfile::tempdir().unwrap();
        let folder = granite::model_folder(root.path());
        let partial = folder.with_extension("partial");
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir_all(&partial).unwrap();
        fs::write(folder.join("sentinel"), b"complete cache").unwrap();
        fs::write(partial.join("sentinel"), b"incomplete cache").unwrap();

        let _cache = prepare(root.path(), None).unwrap();

        assert!(!partial.exists());
        assert_eq!(
            fs::read(folder.join("sentinel")).unwrap(),
            b"complete cache"
        );
        assert!(publication::model_lock(root.path()).is_ok());
    }

    #[test]
    fn model_preparation_failures_are_logged() {
        // File system failures before encoder work still produce an error diagnostic.
        for blocking_partial in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let folder = granite::model_folder(root.path());
            let models = folder.parent().unwrap();
            let blocker = if blocking_partial {
                fs::create_dir_all(models).unwrap();
                folder.with_extension("partial")
            } else {
                models.to_path_buf()
            };
            fs::write(blocker, b"blocking file").unwrap();
            let logger = Logger::new(&root.path().join("diagnostics"));

            let message = prepare(root.path(), Some(&logger)).err().unwrap();
            let log = fs::read_to_string(logger.path()).unwrap();

            assert_eq!(
                log.trim_end().split_once(' ').unwrap().1,
                format!("[ERROR] {message}")
            );
        }
    }

    #[test]
    fn preparing_a_missing_cache_owns_the_lock_until_dropped() {
        // A future download stays exclusive even before the encoder is loaded.
        let root = tempfile::tempdir().unwrap();
        let cache = prepare(root.path(), None).unwrap();

        assert!(matches!(
            publication::model_lock(root.path()),
            Err(LockError::Busy(_))
        ));
        drop(cache);
        assert!(publication::model_lock(root.path()).is_ok());
    }
}
