use serde_json::{Value, json};
use skill_finder::snapshot;
use std::fs;
use tempfile::tempdir;

fn envelope(name: &str, file: &str) -> Value {
    let skill = json!({
        "name": name,
        "description": "storage routing fixture",
        "file": file,
        "embedding_text": "storage routing fixture",
        "embedding": [1.0, 0.0],
        "nested": false,
        "duplicate": false
    });
    json!({
        "schema_version": 3,
        "embedding_parameters": {"provider":"local", "model":"fixture", "preprocessing_version":2, "dimensions":2},
        "built_at": "2026-11-12T00:00:00Z",
        "skill_count": 1,
        "file_md5": {(file): "0123456789abcdef0123456789abcdef"},
        "skills": [skill]
    })
}

fn write_index(path: &std::path::Path, name: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        path,
        serde_json::to_vec(&envelope(name, "D:/skills/SKILL.md")).unwrap(),
    )
    .unwrap();
}

#[test]
fn default_load_prefers_installation_database_candidate() {
    // The first existing installation candidate has precedence over older snapshots.
    let dir = tempdir().unwrap();
    let install = dir.path().join("install");
    let skills = dir.path().join("skills");
    write_index(&install.join("index/index.sqlite"), "database");
    write_index(&install.join("index/index.json"), "install-json");
    write_index(&skills.join(".index/data/index.json"), "skills-json");

    let loaded = snapshot::load_default(&install, &skills).unwrap();

    assert_eq!(loaded.records[0].name, "database");
}

#[test]
fn default_load_prefers_database_in_selected_skills_root() {
    // The canonical root-local SQLite path wins over installation-era fallback candidates.
    let dir = tempdir().unwrap();
    let install = dir.path().join("install");
    let skills = dir.path().join("skills");
    write_index(&skills.join("skill-finder.index.sqlite"), "root-default");
    write_index(&install.join("index/index.sqlite"), "legacy-install");

    let loaded = snapshot::load_default(&install, &skills).unwrap();

    assert_eq!(loaded.records[0].name, "root-default");
}

#[test]
fn default_load_uses_previous_root_filename_before_legacy_candidates() {
    // The previous root-local default remains readable when the new filename is absent.
    let dir = tempdir().unwrap();
    let install = dir.path().join("install");
    let skills = dir.path().join("skills");
    write_index(&skills.join("skill-index.sqlite"), "previous-default");
    write_index(&install.join("index/index.sqlite"), "older-legacy");

    let loaded = snapshot::load_default(&install, &skills).unwrap();

    assert_eq!(loaded.records[0].name, "previous-default");
}

#[test]
fn invalid_previous_default_stops_before_older_candidates() {
    // A corrupt previous default is reported instead of falling through to another artifact.
    let dir = tempdir().unwrap();
    let install = dir.path().join("install");
    let skills = dir.path().join("skills");
    let previous = skills.join("skill-index.sqlite");
    fs::create_dir_all(&skills).unwrap();
    fs::write(&previous, b"corrupt").unwrap();
    write_index(&install.join("index/index.sqlite"), "older-legacy");

    let error = snapshot::load_default(&install, &skills).unwrap_err();

    assert!(error.contains(&previous.display().to_string()), "{error}");
}

#[test]
fn default_load_checks_installation_json_before_skills_snapshot() {
    // The installation legacy JSON candidate is checked before the source library snapshot.
    let dir = tempdir().unwrap();
    let install = dir.path().join("install");
    let skills = dir.path().join("skills");
    write_index(&install.join("index/index.json"), "install-json");
    write_index(&skills.join(".index/data/index.json"), "skills-json");

    let loaded = snapshot::load_default(&install, &skills).unwrap();

    assert_eq!(loaded.records[0].name, "install-json");
}

#[test]
fn default_load_fails_on_first_invalid_candidate_without_fallback() {
    // An invalid earlier candidate must be reported rather than bypassed for valid older data.
    let dir = tempdir().unwrap();
    let install = dir.path().join("install");
    let skills = dir.path().join("skills");
    let selected = install.join("index/index.sqlite");
    fs::create_dir_all(selected.parent().unwrap()).unwrap();
    fs::write(&selected, b"invalid").unwrap();
    write_index(&skills.join(".index/data/index.json"), "fallback");

    assert!(snapshot::load_default(&install, &skills).is_err());
}

#[test]
fn default_load_without_indexes_does_not_create_files() {
    // A missing default reports failure and leaves both roots untouched.
    let dir = tempdir().unwrap();
    let install = dir.path().join("install");
    let skills = dir.path().join("skills");
    fs::create_dir_all(&skills).unwrap();

    assert!(snapshot::load_default(&install, &skills).is_err());
    assert!(!install.exists());
    assert_eq!(fs::read_dir(&skills).unwrap().count(), 0);
}

#[test]
fn default_load_reads_one_legacy_skills_snapshot() {
    // The final fallback reads the source-library snapshot without creating application files.
    let dir = tempdir().unwrap();
    let install = dir.path().join("install");
    let skills = dir.path().join("skills");
    write_index(&skills.join(".index/data/index.json"), "legacy-skills");

    let loaded = snapshot::load_default(&install, &skills).unwrap();

    assert_eq!(loaded.records[0].name, "legacy-skills");
    assert!(!install.exists());
}
