mod agent_support;

use agent_support::{Row, identity, write};
use skill_finder::{errors, snapshot};
use std::{fs, path::Path};
use tempfile::tempdir;

#[test]
fn default_loads_only_the_root_local_index() {
    // A valid index at a former location cannot mask the missing default.
    let dir = tempdir().unwrap();
    let old = dir.path().join("skill-index.sqlite");
    write(&old, &[Row::global("decoy", vec![1.0, 0.0])]);
    let before = fs::read(&old).unwrap();
    let current = dir.path().join("skill-finder.index.sqlite");
    assert_eq!(
        snapshot_error(snapshot::load_default(dir.path())),
        errors::no_index(&current)
    );
    assert_eq!(fs::read(&old).unwrap(), before);
    assert!(!current.exists());

    write(&current, &[Row::global("current", vec![2.0, 0.0])]);
    let snapshot = snapshot::load_default(dir.path()).unwrap();
    assert_eq!(snapshot.records[0].name, "current");
    assert_eq!(snapshot.embedding_parameters, identity(2));
}

#[test]
fn selected_index_reports_missing_and_unreadable_files() {
    // Reading an explicit selection leaves absent or damaged files untouched.
    let dir = tempdir().unwrap();
    let path = dir.path().join("selected.sqlite");
    assert_eq!(
        snapshot_error(snapshot::load_file(&path)),
        errors::selected_missing(&path)
    );
    assert!(!path.exists());

    let damaged = b"not a database";
    fs::write(&path, damaged).unwrap();
    let error = snapshot_error(snapshot::load_file(&path));
    assert!(error.contains(&path.display().to_string()), "{error}");
    assert!(error.contains("skill-finder build"), "{error}");
    assert_eq!(fs::read(&path).unwrap(), damaged);
}

#[test]
fn current_schema_loads_absolute_paths_and_raw_vectors() {
    // Snapshot validation accepts absolute paths independent of the current platform.
    let dir = tempdir().unwrap();
    let path = dir.path().join("valid.sqlite");
    let mut unix = Row::global("unix", vec![8.0, 0.0]);
    unix.file = "/skills/unix/SKILL.md".into();
    let windows = Row::global("windows", vec![0.0, 3.0]);
    write(&path, &[unix.clone(), windows.clone()]);

    let snapshot = snapshot::load_file(&path).unwrap();
    for row in [unix, windows] {
        let record = snapshot
            .records
            .iter()
            .find(|record| record.name == row.name)
            .unwrap();
        assert_eq!(record.file, row.file);
        assert_eq!(record.embedding, row.embedding);
    }
    assert_no_sidecars(&path);
}

fn snapshot_error(result: Result<snapshot::Snapshot, String>) -> String {
    result.expect_err("index must not load")
}

fn assert_no_sidecars(path: &Path) {
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        assert!(!Path::new(&name).exists());
    }
}
