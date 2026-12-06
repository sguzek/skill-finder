use skill_finder::{errors, snapshot};
use std::fs;
use tempfile::tempdir;

#[test]
fn missing_default_does_not_fall_back_or_create_files() {
    // Only the skills-root default can satisfy an implicit index selection.
    let dir = tempdir().unwrap();
    let root = dir.path();
    let unrelated = root.join("skill-index.sqlite");
    fs::write(&unrelated, b"unrelated file").unwrap();
    let selected = root.join("skill-finder.index.sqlite");

    let result = snapshot::load_default(root).err().unwrap();

    assert_eq!(result, errors::no_index(&selected));
    assert_eq!(fs::read(&unrelated).unwrap(), b"unrelated file");
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
}

#[test]
fn corrupt_default_reports_its_own_path() {
    // The index reader identifies the invalid selected artifact without changing it.
    let dir = tempdir().unwrap();
    let selected = dir.path().join("skill-finder.index.sqlite");
    fs::write(&selected, b"corrupt").unwrap();

    let result = snapshot::load_default(dir.path()).err().unwrap();

    assert_eq!(result, errors::index_file(&selected));
    assert_eq!(fs::read(&selected).unwrap(), b"corrupt");
}
