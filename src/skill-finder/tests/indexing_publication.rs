#[path = "../src/indexing/publication.rs"]
#[allow(dead_code)]
mod publication;

use publication::{IndexLock, publish, recover};
use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;
use tempfile::tempdir;

fn put_pair(data: &Path, skills: &[u8], manifest: &[u8]) {
    fs::create_dir_all(data).unwrap();
    fs::write(data.join("skills.json"), skills).unwrap();
    fs::write(data.join("manifest.json"), manifest).unwrap();
}

#[test]
fn model_lock_uses_installation_models_cache() {
    // Shared model acquisition is locked inside the executable-adjacent model directory.
    let dir = tempdir().unwrap();
    let root = dir.path();
    let _lock = publication::model_lock(root).unwrap();
    assert!(root.join("models/.lock").exists());
}

#[test]
fn successful_publish_replaces_both_files_and_keeps_them_consistent() {
    let dir = tempdir().unwrap();
    let data = dir.path();
    put_pair(data, b"old skills", b"old manifest");
    let _lock = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();

    publish(data, b"new skills", b"new manifest").unwrap();

    assert_eq!(fs::read(data.join("skills.json")).unwrap(), b"new skills");
    assert_eq!(
        fs::read(data.join("manifest.json")).unwrap(),
        b"new manifest"
    );
}

#[test]
fn second_rename_failure_restores_previous_pair_byte_for_byte() {
    let dir = tempdir().unwrap();
    let data = dir.path();
    put_pair(data, b"prior\0skills", b"prior\nmanifest");
    let _lock = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();
    let mut replacements = 0;

    let err = publication::publish_with(data, b"new skills", b"new manifest", |from, to| {
        replacements += 1;
        if replacements == 2 {
            Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "injected second rename failure",
            ))
        } else {
            fs::rename(from, to)
        }
    })
    .unwrap_err();

    assert!(err.contains("manifest.json"));
    assert_eq!(
        fs::read(data.join("skills.json")).unwrap(),
        b"prior\0skills"
    );
    assert_eq!(
        fs::read(data.join("manifest.json")).unwrap(),
        b"prior\nmanifest"
    );
}

#[test]
fn first_publish_failure_leaves_no_partial_published_pair() {
    let dir = tempdir().unwrap();
    let data = dir.path();
    let _lock = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();
    let mut replacements = 0;

    let _ = publication::publish_with(data, b"new skills", b"new manifest", |from, to| {
        replacements += 1;
        if replacements == 2 {
            Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "injected second rename failure",
            ))
        } else {
            fs::rename(from, to)
        }
    });

    assert!(!data.join("skills.json").exists());
    assert!(!data.join("manifest.json").exists());
}

#[test]
fn recover_restores_previous_pair_after_process_style_half_publish() {
    let dir = tempdir().unwrap();
    let data = dir.path();
    put_pair(data, b"old skills", b"old manifest");
    let _lock = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();
    publication::prepare(data, b"new skills", b"new manifest").unwrap();
    fs::rename(data.join("skills.json.tmp"), data.join("skills.json")).unwrap();
    drop(_lock);

    let _lock = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();
    recover(data).unwrap();

    assert_eq!(fs::read(data.join("skills.json")).unwrap(), b"old skills");
    assert_eq!(
        fs::read(data.join("manifest.json")).unwrap(),
        b"old manifest"
    );
}

#[test]
fn lock_times_out_while_another_owner_holds_it() {
    let dir = tempdir().unwrap();
    let data = dir.path();
    let _first = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();

    let err = IndexLock::acquire(data, Duration::from_millis(15)).unwrap_err();

    assert!(err.contains(".lock"));
    assert!(data.join(".lock").exists());
}

#[cfg(windows)]
#[test]
fn active_lock_cannot_be_deleted_and_is_removed_when_owner_drops() {
    let dir = tempdir().unwrap();
    let data = dir.path();
    let first = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();

    assert!(fs::remove_file(data.join(".lock")).is_err());
    assert!(IndexLock::acquire(data, Duration::from_millis(15)).is_err());
    drop(first);
    assert!(!data.join(".lock").exists());

    let second = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();
    assert!(data.join(".lock").exists());
    drop(second);
    assert!(!data.join(".lock").exists());
}

#[cfg(windows)]
#[test]
fn held_published_file_reports_open_file_remedy_and_preserves_pair() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempdir().unwrap();
    let data = dir.path();
    put_pair(data, b"old skills", b"old manifest");
    let _lock = IndexLock::acquire(data, Duration::from_millis(20)).unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(data.join("skills.json"))
        .unwrap();

    let err = publish(data, b"new skills", b"new manifest").unwrap_err();

    assert!(
        err.contains("Cannot replace skills.json because another program has it open"),
        "unexpected held-file error: {err}"
    );
    drop(held);
    assert_eq!(fs::read(data.join("skills.json")).unwrap(), b"old skills");
    assert_eq!(
        fs::read(data.join("manifest.json")).unwrap(),
        b"old manifest"
    );
}
