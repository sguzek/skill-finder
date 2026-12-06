use skill_finder::indexing::embed;
use std::fs;

#[test]
fn local_encoder_reports_an_unusable_models_directory() {
    // A file blocking the index-local model cache fails before inference or download.
    let dir = tempfile::tempdir().unwrap();
    let models = dir.path().join("models");
    fs::write(&models, b"existing file").unwrap();

    let error = embed::create(dir.path()).err().unwrap();
    assert!(error.contains("models"), "{error}");
    assert_eq!(fs::read(&models).unwrap(), b"existing file");
}
