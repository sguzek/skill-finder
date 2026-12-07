//! Read-only query embedding with the built-in local model.
//!
//! A search turns the user's query into a vector so it can be compared with the stored skill
//! vectors. This file does that for one query. It sits between `search.rs` and `encoder.rs`
//! (which owns the model). It must never download or repair a model: a search is read-only, so
//! a missing model is an error that tells the user to build the index first.

use crate::i18n::{msg, t};
use crate::{encoder, errors};
use fastembed::TextEmbedding;
use std::path::Path;

/// A loaded local model that turns query text into a vector.
pub struct LocalEmbedder {
    model: TextEmbedding,
}

/// Open only the completed model folder inside the models folder. A `.partial` sibling folder
/// (an unfinished download) is ignored, so a broken build never affects a search.
pub fn create(models_folder: &Path) -> Result<LocalEmbedder, String> {
    let model = open_model(models_folder, encoder::initialize_runtime, encoder::load)?;
    Ok(LocalEmbedder { model })
}

/// Checks that the model folder exists, starts the runtime, then loads the model.
/// The two steps are passed in as functions so a test can replace them with fakes (the real
/// model is large). Every load failure is reported as "model missing" because the user's
/// fix is the same: build the index again.
fn open_model<T>(
    models_folder: &Path,
    initialize: impl FnOnce() -> Result<(), String>,
    load: impl FnOnce(&Path) -> Result<T, String>,
) -> Result<T, String> {
    let folder = encoder::model_folder(models_folder);
    let missing = || errors::missing_model(encoder::MODEL, &folder);
    if !folder.is_dir() {
        return Err(missing());
    }
    initialize()?;
    load(&folder).map_err(|_| missing())
}

impl LocalEmbedder {
    /// Turn prepared query text into one vector in the built-in model's embedding space.
    /// A vector with a non-finite number is rejected, because it would make every score
    /// meaningless.
    pub fn embed(&mut self, text: &str) -> Result<Vec<f32>, String> {
        let error = || t!(msg::EMBED_QUERY_FAILED);
        let vectors =
            encoder::embed(&mut self.model, &[text], encoder::Role::Query).map_err(|_| error())?;
        vectors
            .into_iter()
            .next()
            .filter(|vector| vector.iter().all(|value| value.is_finite()))
            .ok_or_else(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn completed_model_remains_usable_with_a_partial_sibling() {
        // Load the complete cache through a fake, preserving both cache directories.
        let root = tempfile::tempdir().unwrap();
        let folder = encoder::model_folder(root.path());
        let partial = folder.with_extension("partial");
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir_all(&partial).unwrap();
        fs::write(folder.join("sentinel"), b"complete cache").unwrap();
        fs::write(partial.join("sentinel"), b"incomplete cache").unwrap();

        let model = open_model(
            root.path(),
            || Ok(()),
            |selected| fs::read(selected.join("sentinel")).map_err(|error| error.to_string()),
        );
        assert_eq!(model, Ok(b"complete cache".to_vec()));
        assert_eq!(
            fs::read(folder.join("sentinel")).unwrap(),
            b"complete cache"
        );
        assert_eq!(
            fs::read(partial.join("sentinel")).unwrap(),
            b"incomplete cache"
        );
        assert!(!folder.parent().unwrap().join(".lock").exists());
    }
}
