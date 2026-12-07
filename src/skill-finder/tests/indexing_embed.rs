use skill_finder::indexing::embed;
use std::fs;

#[test]
fn local_encoder_reports_an_unusable_models_directory() {
    // A file in the place of the models folder fails before inference or download. The message
    // names the setting and the path.
    let dir = tempfile::tempdir().unwrap();
    let models = dir.path().join("models");
    fs::write(&models, b"existing file").unwrap();

    let error = embed::create(&models).err().unwrap();
    assert!(error.contains("model.location"), "{error}");
    assert!(error.contains(&models.display().to_string()), "{error}");
    assert_eq!(fs::read(&models).unwrap(), b"existing file");
}
