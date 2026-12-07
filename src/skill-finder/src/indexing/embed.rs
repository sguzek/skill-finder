//! The built-in local model that turns skill text into vectors, and its download.
//!
//! The index stores one vector per skill. Search compares a query vector with these. The
//! indexer is the only part of the program that may download the model or change its files.
//! Search must never download it (the specification requires this), so no search code calls
//! the download path here.
//!
//! The rest of the indexer talks to the `Embedder` trait, not to the model library. Tests can
//! then use a small fake embedder, and this file is the only place that needs the real model.

use std::{
    fs,
    path::{Path, PathBuf},
};

use fastembed::TextEmbedding;

use crate::i18n::{msg, t};

use crate::{
    granite,
    indexing::{
        logging::Logger,
        publication::{self, IndexLock, LockError},
    },
};

/// Produces vectors for the supplied prepared skill descriptions.
///
/// A trait (a shared set of methods) lets the build code run with the real model or a test fake.
/// Every input must give one vector of the same length, or one error.
pub trait Embedder {
    /// Prepare model state before discovery or publication work.
    ///
    /// The default does nothing. Fakes and already-ready embedders need no preparation.
    fn start(&mut self, _logger: &Logger) -> Result<(), String> {
        Ok(())
    }

    /// Ensure a reusable index can still be searched when its model cache is absent.
    ///
    /// A build may reuse every stored vector and embed nothing. The model is still needed for
    /// search later, so a missing model is fetched now.
    fn ensure_available(&mut self) -> Result<(), String> {
        Ok(())
    }

    /// Embed one skill description.
    fn embed(&mut self, text: &str) -> Result<Vec<f32>, String>;

    /// Embed a batch in input order, with one result per description.
    ///
    /// The default calls `embed` for each text. The real model overrides it, because one call
    /// for many texts is faster than many calls.
    fn embed_batch(&mut self, texts: &[String]) -> Vec<Result<Vec<f32>, String>> {
        texts.iter().map(|text| self.embed(text)).collect()
    }
}

/// Load the cached Granite model, or download it first under the shared model lock.
pub fn create(index_directory: &Path) -> Result<Box<dyn Embedder>, String> {
    prepare(index_directory, None)?.load()
}

/// Model state prepared for one build or rebuild.
///
/// It can carry the model lock. Then the lock stays held until the download is complete, so no
/// other build can start the same download.
pub(crate) struct ModelCache {
    /// Final folder of the model files. It exists only when the download is complete.
    folder: PathBuf,
    /// The model lock, kept only when the model is missing and must be downloaded.
    acquisition: Option<IndexLock>,
}

/// Take the model lock and delete the leftover half-finished download of an earlier run.
///
/// A folder with the final name is always complete, because the download goes to a `.partial`
/// folder and is renamed only at the end. A `.partial` folder is therefore always junk.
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

/// Write the failure to the log when a logger exists, then return the text for the caller.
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

/// Delete the `.partial` folder. A folder that does not exist is fine.
fn clear_partial_cache(partial: &Path) -> Result<(), String> {
    match fs::remove_dir_all(partial) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(t!(
            msg::INDEXING_EMBED_PARTIAL_CACHE_FAILED,
            path = partial.display(),
            error = error.to_string()
        )),
    }
}

/// Download the model into the `.partial` folder, check that it loads, then rename it.
///
/// The rename is the last step on purpose. If the program stops earlier, no folder with the
/// final name exists, so no later run mistakes a broken download for a complete model.
fn acquire_model(folder: &Path, partial: &Path) -> Result<TextEmbedding, String> {
    fs::create_dir_all(partial).map_err(|error| {
        t!(
            msg::INDEXING_EMBED_DOWNLOAD_DIR_FAILED,
            path = partial.display(),
            error = error.to_string()
        )
    })?;
    println!(
        "{}",
        t!(
            msg::INDEXING_EMBED_DOWNLOAD_STARTING,
            model = granite::MODEL,
            repository = granite::REPOSITORY
        )
    );
    granite::acquire(partial)?;
    let model = granite::load(partial)?;
    fs::rename(partial, folder).map_err(|error| {
        t!(
            msg::INDEXING_EMBED_DOWNLOAD_MOVE_FAILED,
            path = folder.display(),
            error = error.to_string()
        )
    })?;
    println!(
        "{}",
        t!(
            msg::INDEXING_EMBED_DOWNLOAD_COMPLETED,
            model = granite::MODEL,
            path = folder.display()
        )
    );
    Ok(model)
}

/// One shared message for every embedding failure, so the user sees the same text each time.
fn embedding_failure() -> String {
    t!(msg::INDEXING_EMBED_FAILURE)
}

/// The real `Embedder`, backed by the model library.
struct LocalEmbedder(TextEmbedding);

impl Embedder for LocalEmbedder {
    fn embed(&mut self, text: &str) -> Result<Vec<f32>, String> {
        granite::embed(&mut self.0, &[text])
            .ok()
            .and_then(|vectors| vectors.into_iter().next())
            .ok_or_else(embedding_failure)
    }

    fn embed_batch(&mut self, texts: &[String]) -> Vec<Result<Vec<f32>, String>> {
        // Nothing to embed, so do not start a model call.
        if texts.is_empty() {
            return Vec::new();
        }
        match granite::embed(&mut self.0, texts) {
            Ok(vectors) => vectors.into_iter().map(Ok).collect(),
            Err(()) => texts.iter().map(|_| Err(embedding_failure())).collect(),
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
