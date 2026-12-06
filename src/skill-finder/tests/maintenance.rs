use skill_finder::{maintenance, settings};

#[test]
fn stats_of_a_missing_index_creates_no_storage() {
    // Inspection is read-only and needs neither the skills library nor a model cache.
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("skill-finder.exe");
    let root = dir.path().join("unavailable");
    let settings = settings::load(&bin, root.to_str(), None, None).unwrap();

    assert_eq!(maintenance::stats(&settings, None).unwrap(), 0);
    assert!(!settings.index_path.exists());
    assert!(!root.exists());
    assert!(!dir.path().join("models").exists());
}
