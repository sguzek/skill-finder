#[path = "../src/indexing/publication.rs"]
#[allow(dead_code)]
mod publication;

use publication::{IndexLock, publish, publish_with};
use std::fs;
use std::io;
use std::path::Path;
use std::thread;
use std::time::Duration;
use tempfile::tempdir;

fn put_pair(data: &Path, skills: &[u8], manifest: &[u8]) {
    fs::create_dir_all(data).unwrap();
    fs::write(data.join("skills.json"), skills).unwrap();
    fs::write(data.join("manifest.json"), manifest).unwrap();
}

fn injected(message: &str) -> io::Error {
    io::Error::other(message.to_string())
}

/// Replaces a file with a folder that holds one file, so that removing the file fails.
fn turn_into_blocking_folder(path: &Path) {
    let _ = fs::remove_file(path);
    fs::create_dir_all(path).unwrap();
    fs::write(path.join("child.txt"), b"blocking").unwrap();
}

#[test]
fn a_first_move_failure_reports_the_skills_file_and_keeps_the_previous_pair() {
    let dir = tempdir().unwrap();
    let data = dir.path();
    put_pair(data, b"old skills", b"old manifest");
    let _lock = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();

    let err = publish_with(data, b"new skills", b"new manifest", |_, _| {
        Err(injected("injected first rename failure"))
    })
    .unwrap_err();

    assert_eq!(
        err,
        "Cannot replace skills.json: injected first rename failure. The previous index was kept."
    );
    assert_eq!(fs::read(data.join("skills.json")).unwrap(), b"old skills");
    assert_eq!(
        fs::read(data.join("manifest.json")).unwrap(),
        b"old manifest"
    );
}

#[test]
fn a_second_move_failure_reports_the_manifest_file_exactly() {
    let dir = tempdir().unwrap();
    let data = dir.path();
    put_pair(data, b"old skills", b"old manifest");
    let _lock = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();
    let mut replacements = 0;

    let err = publish_with(data, b"new skills", b"new manifest", |from, to| {
        replacements += 1;
        if replacements == 2 {
            Err(injected("injected second rename failure"))
        } else {
            fs::rename(from, to)
        }
    })
    .unwrap_err();

    assert_eq!(
        err,
        "Cannot replace manifest.json: injected second rename failure. The previous index was kept."
    );
    assert_eq!(fs::read(data.join("skills.json")).unwrap(), b"old skills");
}

#[test]
fn a_first_move_failure_whose_journal_cannot_be_removed_reports_the_journal() {
    let dir = tempdir().unwrap();
    let data = dir.path();
    put_pair(data, b"old skills", b"old manifest");
    let _lock = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();

    let err = publish_with(data, b"new skills", b"new manifest", |_, _| {
        turn_into_blocking_folder(&data.join(".publication-journal"));
        Err(injected("injected first rename failure"))
    })
    .unwrap_err();

    assert!(err.contains(".publication-journal"), "{err}");
    assert!(!err.contains("Cannot replace skills.json"), "{err}");
}

#[test]
fn a_first_move_failure_whose_temporary_file_cannot_be_removed_reports_cleanup() {
    let dir = tempdir().unwrap();
    let data = dir.path();
    put_pair(data, b"old skills", b"old manifest");
    let _lock = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();

    let err = publish_with(data, b"new skills", b"new manifest", |from, _| {
        turn_into_blocking_folder(from);
        Err(injected("injected first rename failure"))
    })
    .unwrap_err();

    assert!(
        err.starts_with("Cannot replace skills.json: injected first rename failure."),
        "{err}"
    );
    assert!(err.contains(" Cleanup failed: "), "{err}");
}

#[test]
fn a_second_move_failure_with_no_skills_backup_reports_the_rollback_failure() {
    let dir = tempdir().unwrap();
    let data = dir.path();
    put_pair(data, b"old skills", b"old manifest");
    let _lock = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();
    let mut replacements = 0;

    let err = publish_with(data, b"new skills", b"new manifest", |from, to| {
        replacements += 1;
        if replacements == 2 {
            let _ = fs::remove_file(data.join(".skills.json.backup"));
            Err(injected("injected second rename failure"))
        } else {
            fs::rename(from, to)
        }
    })
    .unwrap_err();

    assert!(
        err.starts_with("Cannot replace manifest.json: injected second rename failure."),
        "{err}"
    );
    assert!(err.contains(" Rollback failed: "), "{err}");
}

#[test]
fn a_second_move_failure_whose_journal_cannot_be_removed_reports_partial_rollback() {
    let dir = tempdir().unwrap();
    let data = dir.path();
    put_pair(data, b"old skills", b"old manifest");
    let _lock = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();
    let mut replacements = 0;

    let err = publish_with(data, b"new skills", b"new manifest", |from, to| {
        replacements += 1;
        if replacements == 2 {
            turn_into_blocking_folder(&data.join(".publication-journal"));
            Err(injected("injected second rename failure"))
        } else {
            fs::rename(from, to)
        }
    })
    .unwrap_err();

    assert!(
        err.contains(" Rollback succeeded but cleanup failed: "),
        "{err}"
    );
    assert_eq!(fs::read(data.join("skills.json")).unwrap(), b"old skills");
}

#[test]
fn a_second_move_failure_whose_manifest_temporary_file_cannot_be_removed_reports_cleanup() {
    let dir = tempdir().unwrap();
    let data = dir.path();
    put_pair(data, b"old skills", b"old manifest");
    let _lock = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();
    let mut replacements = 0;

    let err = publish_with(data, b"new skills", b"new manifest", |from, to| {
        replacements += 1;
        if replacements == 2 {
            turn_into_blocking_folder(from);
            Err(injected("injected second rename failure"))
        } else {
            fs::rename(from, to)
        }
    })
    .unwrap_err();

    assert!(
        err.starts_with("Cannot replace manifest.json: injected second rename failure."),
        "{err}"
    );
    assert!(err.contains(" Cleanup failed: "), "{err}");
}

#[test]
fn a_journal_that_cannot_be_removed_after_success_reports_the_rollback_failure() {
    let dir = tempdir().unwrap();
    let data = dir.path();
    put_pair(data, b"old skills", b"old manifest");
    let _lock = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();
    let mut replacements = 0;

    let err = publish_with(data, b"new skills", b"new manifest", |from, to| {
        replacements += 1;
        if replacements == 2 {
            turn_into_blocking_folder(&data.join(".publication-journal"));
        }
        fs::rename(from, to)
    })
    .unwrap_err();

    assert!(err.contains("; rollback failed: "), "{err}");
}

#[test]
fn a_lock_waits_for_an_owner_that_releases_it_before_the_timeout() {
    let dir = tempdir().unwrap();
    let data = dir.path();
    let first = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();
    let releaser = thread::spawn(move || {
        thread::sleep(Duration::from_millis(60));
        drop(first);
    });

    let second = IndexLock::acquire(data, Duration::from_secs(10));
    releaser.join().unwrap();

    assert!(second.is_ok());
}

#[test]
fn a_busy_lock_reports_the_running_rebuild_message() {
    let dir = tempdir().unwrap();
    let data = dir.path();
    let _first = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();

    let err = IndexLock::acquire(data, Duration::from_millis(15)).unwrap_err();

    assert!(
        err.starts_with("Another skill-finder rebuild is running (lock file "),
        "{err}"
    );
    assert!(
        err.ends_with(". If no other rebuild is running, delete that lock file and run again."),
        "{err}"
    );
}

#[test]
fn preparing_with_a_blocked_journal_reports_the_journal() {
    let dir = tempdir().unwrap();
    let data = dir.path();
    put_pair(data, b"old skills", b"old manifest");
    let _lock = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();
    turn_into_blocking_folder(&data.join(".publication-journal"));

    let err = publication::prepare(data, b"new skills", b"new manifest").unwrap_err();

    assert!(err.contains(".publication-journal"), "{err}");
}

#[test]
fn preparing_with_a_blocked_temporary_file_reports_it() {
    let dir = tempdir().unwrap();
    let data = dir.path();
    put_pair(data, b"old skills", b"old manifest");
    let _lock = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();
    turn_into_blocking_folder(&data.join("skills.json.tmp"));

    let err = publication::prepare(data, b"new skills", b"new manifest").unwrap_err();

    assert!(err.contains("skills.json.tmp"), "{err}");
    assert!(!err.contains("cleanup failed"), "{err}");
}

#[test]
fn acquiring_a_lock_under_a_plain_file_reports_the_path() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("plain.txt");
    fs::write(&file, b"text").unwrap();

    let err = IndexLock::acquire(&file, Duration::from_millis(20)).unwrap_err();

    assert!(err.contains("plain.txt"), "{err}");
}

#[test]
fn publish_still_replaces_the_pair_with_no_fault() {
    let dir = tempdir().unwrap();
    let data = dir.path();
    put_pair(data, b"old skills", b"old manifest");
    let _lock = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();

    publish(data, b"new skills", b"new manifest").unwrap();

    assert_eq!(
        fs::read(data.join("manifest.json")).unwrap(),
        b"new manifest"
    );
}
