//! Recovery from a failed final source publication must never repeat a move.
use ring::digest::{SHA256, digest};
use skill_finder::indexing::{
    database,
    index::{Manifest, SkillRecord},
};
use skill_finder::{indexing::publication::state_dir, migrate::transfer::recover};
use std::fs;

/// A restored source folder or changed prior file blocks the same staged replacement.
#[test]
fn recover_only_unchanged_source() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("index.sqlite");
    let folder = dir.path().join("notes");
    let manifest = Manifest {
        schema_version: 1,
        embedding_parameters: serde_json::json!({"model":"test-model","dimensions":768,"preprocessing_version":2}),
        built_at: "2026-01-01T00:00:00Z".into(),
        skill_count: 1,
        description: None,
    };
    let mut row = SkillRecord {
        name: "notes".into(),
        description: "A test".into(),
        file: String::new(),
        embedding_text: "notes A test".into(),
        embedding: vec![1.; 768],
        nested: false,
        duplicate: false,
        agent: None,
    };
    row.file = folder.join("SKILL.md").to_string_lossy().replace('\\', "/");
    database::write(&source, &manifest, &[row], &Default::default()).unwrap();
    let before = fs::read(&source).unwrap();
    let sha: String = digest(&SHA256, &before)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let state = state_dir(&source);
    fs::create_dir(&state).unwrap();
    let pending = state.join(format!("pending-empty-{sha}.sqlite"));
    fs::copy(&source, &pending).unwrap();
    rusqlite::Connection::open(&pending).unwrap().execute_batch("DELETE FROM skill_vectors;DELETE FROM skills;UPDATE metadata SET value='0' WHERE key='skill_count';").unwrap();
    let expected = fs::read(&pending).unwrap();
    fs::create_dir(&folder).unwrap();
    assert!(recover(&source).is_err());
    assert_eq!(fs::read(&source).unwrap(), before);
    fs::remove_dir(&folder).unwrap();
    fs::write(&source, b"changed").unwrap();
    assert!(recover(&source).is_err());
    assert_eq!(fs::read(&source).unwrap(), b"changed");
    fs::write(&source, before).unwrap();
    assert!(recover(&source).unwrap());
    assert_eq!(fs::read(&source).unwrap(), expected);
    assert!(!pending.exists());
    assert!(!recover(&source).unwrap());
}
