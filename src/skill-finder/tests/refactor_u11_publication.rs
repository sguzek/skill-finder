use skill_finder::indexing::publication::IndexLock;
use std::fs;
use tempfile::tempdir;

#[test]
fn an_unlocked_leftover_file_does_not_block() {
    // Only the OS lock is authoritative, irrespective of what the file contains.
    let dir = tempdir().unwrap();
    let data = dir.path();
    let path = data.join(".lock");
    fs::write(&path, b"leftover contents").unwrap();

    let lock = IndexLock::try_acquire(data).unwrap();
    drop(lock);
    assert_eq!(fs::read(&path).unwrap(), b"leftover contents");
}

#[test]
fn a_busy_lock_reports_the_running_rebuild_message() {
    // Contention keeps the current lock and advises retrying after its owner finishes.
    let dir = tempdir().unwrap();
    let data = dir.path();
    let _first = IndexLock::try_acquire(data).unwrap();

    let err = IndexLock::try_acquire(data).unwrap_err();
    assert_eq!(
        err.to_string(),
        format!(
            "Another skill-finder build is already running on this index (lock file {}). Nothing was changed. Wait for it to finish, then run again.",
            data.join(".lock").display()
        )
    );
}

#[test]
fn acquiring_a_lock_under_a_plain_file_reports_the_path() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("plain.txt");
    fs::write(&file, b"text").unwrap();

    let err = IndexLock::try_acquire(&file).unwrap_err();
    assert!(err.to_string().contains("plain.txt"), "{err}");
}
