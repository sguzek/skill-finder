//! Read-only query encoding with the built-in local model.

use crate::{errors, granite};
use fastembed::TextEmbedding;
use std::path::Path;

/// A local query encoder loaded from the selected index directory.
pub struct LocalEmbedder {
    model: TextEmbedding,
}

/// Open only the completed model cache beside the selected index.
pub fn create(index_directory: &Path) -> Result<LocalEmbedder, String> {
    let model = open_model(index_directory, granite::initialize_runtime, granite::load)?;
    Ok(LocalEmbedder { model })
}

fn open_model<T>(
    index_directory: &Path,
    initialize: impl FnOnce() -> Result<(), String>,
    load: impl FnOnce(&Path) -> Result<T, String>,
) -> Result<T, String> {
    let folder = granite::model_folder(index_directory);
    let missing = || errors::missing_model(granite::MODEL, &folder);
    if !folder.is_dir() {
        return Err(missing());
    }
    initialize()?;
    load(&folder).map_err(|_| missing())
}

impl LocalEmbedder {
    /// Encode prepared query text in the built-in model's embedding space.
    pub fn embed(&mut self, text: &str) -> Result<Vec<f32>, String> {
        let error = || {
            "The local model failed to embed the query. Check the cached model files in the models directory beside the selected index.".to_owned()
        };
        let vectors = granite::embed(&mut self.model, &[text]).map_err(|_| error())?;
        vectors
            .into_iter()
            .next()
            .filter(|vector| vector.iter().all(|value| value.is_finite()))
            .ok_or_else(error)
    }

    /// Return tokens in input order, including special tokens and model truncation.
    pub fn tokens(&self, text: &str) -> Result<Vec<String>, String> {
        self.model
            .tokenizer
            .encode(text, true)
            .map(|encoding| encoding.get_tokens().to_vec())
            .map_err(|_| {
                "The local tokenizer could not process the query. Check the cached model files in the models directory beside the selected index."
                    .to_owned()
            })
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
        let folder = granite::model_folder(root.path());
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
