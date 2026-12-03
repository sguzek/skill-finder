//! Pinned behaviour of snapshot loading: each check, its exact error text and the order of checks.

use serde_json::{Value, json};
use skill_finder::{errors, snapshot};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::{TempDir, tempdir};

const DIGEST: &str = "0123456789abcdef0123456789abcdef";

fn identity() -> Value {
    json!({"provider": "local", "model": "demo", "preprocessing_version": 2})
}

fn identity_with_dimensions(dimensions: u64) -> Value {
    let mut value = identity();
    value["dimensions"] = json!(dimensions);
    value
}

fn absolute(root: &Path, relative: &str) -> String {
    root.join(relative).to_string_lossy().replace('\\', "/")
}

fn named_row(root: &Path, relative: &str, name: &str) -> Value {
    json!({"name": name, "description": "Description", "file": absolute(root, relative),
        "embedding_text": "searchable text", "embedding": [1.0, 0.0], "nested": false, "duplicate": false})
}

fn row(root: &Path, relative: &str) -> Value {
    named_row(root, relative, "Sample")
}

fn is_absolute(path: &str) -> bool {
    path.starts_with('/')
        || (path.len() >= 3
            && path.as_bytes()[0].is_ascii_alphabetic()
            && path.as_bytes()[1] == b':'
            && path.as_bytes()[2] == b'/')
}

fn file_md5(rows: &Value) -> Value {
    let files = rows
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|record| record.get("file").and_then(Value::as_str))
        .filter(|file| is_absolute(file));
    let digests: serde_json::Map<String, Value> =
        files.map(|file| (file.to_owned(), json!(DIGEST))).collect();
    Value::Object(digests)
}

fn data_dir(root: &Path) -> PathBuf {
    root.join(".index").join("data")
}

fn manifest_path(root: &Path) -> PathBuf {
    data_dir(root).join("manifest.json")
}

fn skills_path(root: &Path) -> PathBuf {
    data_dir(root).join("skills.json")
}

fn manifest_document(rows: &Value, bytes: &[u8], parameters: &Value) -> Value {
    json!({"schema_version": 2, "embedding_parameters": parameters, "built_at": "2026-01-01T00:00:00Z",
        "skill_count": rows.as_array().unwrap().len(),
        "skills_md5": format!("{:x}", md5::compute(bytes)), "file_md5": file_md5(rows)})
}

fn publish(root: &Path, rows: &Value, parameters: &Value) {
    fs::create_dir_all(data_dir(root)).unwrap();
    let bytes = serde_json::to_vec(rows).unwrap();
    fs::write(skills_path(root), &bytes).unwrap();
    save_manifest(root, &manifest_document(rows, &bytes, parameters));
}

fn save_manifest(root: &Path, manifest: &Value) {
    fs::create_dir_all(data_dir(root)).unwrap();
    fs::write(manifest_path(root), serde_json::to_vec(manifest).unwrap()).unwrap();
}

fn edit_manifest(root: &Path, edit: impl FnOnce(&mut Value)) {
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(manifest_path(root)).unwrap()).unwrap();
    edit(&mut manifest);
    save_manifest(root, &manifest);
}

fn edit_parameters(root: &Path, edit: impl FnOnce(&mut Value)) {
    edit_manifest(root, |manifest| edit(&mut manifest["embedding_parameters"]));
}

fn replace_skills(root: &Path, bytes: &[u8]) {
    fs::write(skills_path(root), bytes).unwrap();
    let digest = format!("{:x}", md5::compute(bytes));
    edit_manifest(root, |manifest| manifest["skills_md5"] = json!(digest));
}

fn standalone_document(rows: &Value, parameters: &Value) -> Value {
    json!({"schema_version": 3, "embedding_parameters": parameters, "built_at": "2026-01-01T00:00:00Z",
        "skill_count": rows.as_array().unwrap().len(), "file_md5": file_md5(rows), "skills": rows})
}

fn write_json(path: &Path, value: &Value) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, value.to_string()).unwrap();
}

fn standalone(path: &Path, rows: &Value, parameters: &Value) {
    write_json(path, &standalone_document(rows, parameters));
}

fn invalid_records(dir: &Path) -> String {
    format!(
        "The skill index at {} contains invalid skill records. Rebuild it by running: skill-finder rebuild",
        dir.display()
    )
}

fn invalid_paths(dir: &Path) -> String {
    format!(
        "The skill index at {} contains skill paths that are not absolute forward-slash paths. Rebuild it by running: skill-finder rebuild",
        dir.display()
    )
}

fn invalid_text(dir: &Path) -> String {
    format!(
        "The skill index at {} is missing the embedding text used for debug-token search. Rebuild it by running: skill-finder rebuild",
        dir.display()
    )
}

fn preprocessing(version: &str) -> String {
    format!(
        "The selected index uses unsupported preprocessing version {version}. Rebuild it with a compatible skill-finder release."
    )
}

fn identity_error(model: &str) -> String {
    errors::identity("model", Some(&json!(model)), Some(&json!("demo")))
}

fn load_error(root: &Path) -> String {
    snapshot::load(root, &identity()).unwrap_err()
}

fn temp_root() -> TempDir {
    tempdir().unwrap()
}

#[test]
fn selected_index_probe_failure_names_the_selected_index_file() {
    let root = Path::new("bad\0root");
    let selected = root.join(".index").join("data").join("index.json");
    assert_eq!(load_error(root), errors::index_file(&selected));
}

#[test]
fn selected_index_file_wins_over_a_broken_publication() {
    let dir = temp_root();
    standalone(
        &data_dir(dir.path()).join("index.json"),
        &json!([row(dir.path(), "a/SKILL.md")]),
        &identity(),
    );
    fs::write(skills_path(dir.path()), b"not json").unwrap();
    let loaded = snapshot::load(dir.path(), &identity()).unwrap();
    assert_eq!(loaded.records[0].name, "Sample");
}

#[test]
fn selected_index_file_identity_mismatch_uses_the_identity_error() {
    let dir = temp_root();
    let mut other = identity();
    other["model"] = json!("other");
    standalone(
        &data_dir(dir.path()).join("index.json"),
        &json!([row(dir.path(), "a/SKILL.md")]),
        &other,
    );
    assert_eq!(load_error(dir.path()), identity_error("other"));
}

#[test]
fn selected_index_file_skips_identity_when_none_is_requested() {
    let dir = temp_root();
    let mut other = identity();
    other["model"] = json!("other");
    standalone(
        &data_dir(dir.path()).join("index.json"),
        &json!([row(dir.path(), "a/SKILL.md")]),
        &other,
    );
    assert!(snapshot::load_for_session(dir.path()).is_ok());
}

#[test]
fn empty_data_directory_is_reported_as_no_index() {
    let dir = temp_root();
    assert_eq!(
        load_error(dir.path()),
        errors::no_index(&data_dir(dir.path()))
    );
}

#[test]
fn skills_without_manifest_is_incomplete() {
    let dir = temp_root();
    fs::create_dir_all(data_dir(dir.path())).unwrap();
    fs::write(skills_path(dir.path()), b"[]").unwrap();
    assert_eq!(
        load_error(dir.path()),
        errors::incomplete(&data_dir(dir.path()))
    );
}

#[test]
fn manifest_without_skills_is_incomplete() {
    let dir = temp_root();
    publish(dir.path(), &json!([]), &identity());
    fs::remove_file(skills_path(dir.path())).unwrap();
    assert_eq!(
        load_error(dir.path()),
        errors::incomplete(&data_dir(dir.path()))
    );
}

#[test]
fn manifest_directory_reports_the_manifest_error() {
    let dir = temp_root();
    fs::create_dir_all(manifest_path(dir.path())).unwrap();
    fs::write(skills_path(dir.path()), b"[]").unwrap();
    assert_eq!(
        load_error(dir.path()),
        errors::manifest(&manifest_path(dir.path()))
    );
}

#[test]
fn manifest_that_is_not_json_reports_the_manifest_error() {
    let dir = temp_root();
    fs::create_dir_all(data_dir(dir.path())).unwrap();
    fs::write(manifest_path(dir.path()), b"{").unwrap();
    fs::write(skills_path(dir.path()), b"[]").unwrap();
    assert_eq!(
        load_error(dir.path()),
        errors::manifest(&manifest_path(dir.path()))
    );
}

#[test]
fn manifest_schema_version_must_be_an_integer() {
    let dir = temp_root();
    publish(dir.path(), &json!([]), &identity());
    for value in [None, Some(json!("2")), Some(json!(2.0))] {
        edit_manifest(dir.path(), |manifest| match &value {
            None => {
                manifest.as_object_mut().unwrap().remove("schema_version");
            }
            Some(value) => manifest["schema_version"] = value.clone(),
        });
        assert_eq!(
            load_error(dir.path()),
            errors::manifest(&manifest_path(dir.path()))
        );
    }
}

#[test]
fn manifest_schema_other_than_two_reports_the_schema() {
    let dir = temp_root();
    publish(dir.path(), &json!([]), &identity());
    for version in [json!(1), json!(-2), json!(3), json!(u64::MAX)] {
        edit_manifest(dir.path(), |manifest| {
            manifest["schema_version"] = version.clone()
        });
        assert_eq!(
            load_error(dir.path()),
            errors::schema(&data_dir(dir.path()), &version)
        );
    }
}

#[test]
fn manifest_parameters_must_be_an_object() {
    let dir = temp_root();
    publish(dir.path(), &json!([]), &identity());
    for value in [None, Some(json!([])), Some(json!("x"))] {
        edit_manifest(dir.path(), |manifest| match &value {
            None => {
                manifest
                    .as_object_mut()
                    .unwrap()
                    .remove("embedding_parameters");
            }
            Some(value) => manifest["embedding_parameters"] = value.clone(),
        });
        assert_eq!(
            load_error(dir.path()),
            errors::manifest(&manifest_path(dir.path()))
        );
    }
}

#[test]
fn manifest_identity_mismatch_uses_the_identity_error() {
    let dir = temp_root();
    let mut other = identity();
    other["model"] = json!("other");
    publish(dir.path(), &json!([]), &other);
    assert_eq!(
        load_error(dir.path()),
        errors::identity("model", Some(&json!("other")), Some(&json!("demo")))
    );
}

#[test]
fn identity_mismatch_wins_over_invalid_digest_paths() {
    let dir = temp_root();
    let mut other = identity();
    other["model"] = json!("other");
    publish(dir.path(), &json!([]), &other);
    edit_manifest(dir.path(), |manifest| {
        manifest["file_md5"] = json!({"a/SKILL.md": DIGEST});
    });
    assert_eq!(load_error(dir.path()), identity_error("other"));
}

#[test]
fn publication_without_identity_skips_the_identity_comparison() {
    let dir = temp_root();
    let mut other = identity();
    other["model"] = json!("other");
    publish(dir.path(), &json!([]), &other);
    assert!(snapshot::load_for_session(dir.path()).is_ok());
}

#[test]
fn relative_digest_paths_report_invalid_absolute_paths() {
    let dir = temp_root();
    publish(dir.path(), &json!([]), &identity());
    edit_manifest(dir.path(), |manifest| {
        manifest["file_md5"] = json!({"a/SKILL.md": DIGEST});
    });
    assert_eq!(load_error(dir.path()), invalid_paths(&data_dir(dir.path())));
}

#[test]
fn relative_digest_paths_win_over_unsupported_preprocessing() {
    let dir = temp_root();
    let mut old = identity();
    old["preprocessing_version"] = json!(1);
    publish(dir.path(), &json!([]), &old);
    edit_manifest(dir.path(), |manifest| {
        manifest["file_md5"] = json!({"a/SKILL.md": DIGEST});
    });
    let error = snapshot::load_for_session(dir.path()).unwrap_err();
    assert_eq!(error, invalid_paths(&data_dir(dir.path())));
}

#[test]
fn unsupported_preprocessing_reports_the_version() {
    let dir = temp_root();
    let mut old = identity();
    old["preprocessing_version"] = json!(1);
    publish(dir.path(), &json!([]), &old);
    let error = snapshot::load_for_session(dir.path()).unwrap_err();
    assert_eq!(error, preprocessing("1"));
}

#[test]
fn unsupported_preprocessing_wins_over_manifest_format_errors() {
    let dir = temp_root();
    let mut old = identity();
    old["preprocessing_version"] = json!(1);
    publish(dir.path(), &json!([]), &old);
    edit_manifest(dir.path(), |manifest| manifest["built_at"] = json!(false));
    let error = snapshot::load_for_session(dir.path()).unwrap_err();
    assert_eq!(error, preprocessing("1"));
}

#[test]
fn missing_preprocessing_version_reports_null() {
    let dir = temp_root();
    publish(dir.path(), &json!([]), &identity());
    edit_parameters(dir.path(), |parameters| {
        parameters
            .as_object_mut()
            .unwrap()
            .remove("preprocessing_version");
    });
    let error = snapshot::load_for_session(dir.path()).unwrap_err();
    assert_eq!(error, preprocessing("null"));
}

#[test]
fn file_digest_map_must_be_an_object_in_the_manifest() {
    let dir = temp_root();
    publish(dir.path(), &json!([]), &identity());
    for value in [None, Some(json!([]))] {
        edit_manifest(dir.path(), |manifest| match &value {
            None => {
                manifest.as_object_mut().unwrap().remove("file_md5");
            }
            Some(value) => manifest["file_md5"] = value.clone(),
        });
        assert_eq!(
            load_error(dir.path()),
            errors::manifest(&manifest_path(dir.path()))
        );
    }
}

#[test]
fn invalid_built_at_in_the_manifest_reports_the_manifest_error() {
    let dir = temp_root();
    publish(dir.path(), &json!([]), &identity());
    edit_manifest(dir.path(), |manifest| {
        manifest["built_at"] = json!("yesterday")
    });
    assert_eq!(
        load_error(dir.path()),
        errors::manifest(&manifest_path(dir.path()))
    );
}

#[test]
fn unreadable_skills_file_is_incomplete() {
    let dir = temp_root();
    publish(dir.path(), &json!([]), &identity());
    fs::remove_file(skills_path(dir.path())).unwrap();
    fs::create_dir(skills_path(dir.path())).unwrap();
    assert_eq!(
        load_error(dir.path()),
        errors::incomplete(&data_dir(dir.path()))
    );
}

#[test]
fn skills_bytes_that_drift_from_the_manifest_digest_are_incomplete() {
    let dir = temp_root();
    publish(
        dir.path(),
        &json!([row(dir.path(), "a/SKILL.md")]),
        &identity(),
    );
    fs::write(skills_path(dir.path()), b"[]").unwrap();
    assert_eq!(
        load_error(dir.path()),
        errors::incomplete(&data_dir(dir.path()))
    );
}

#[test]
fn skills_that_are_not_records_report_invalid_records() {
    let dir = temp_root();
    publish(dir.path(), &json!([]), &identity());
    replace_skills(dir.path(), b"{\"a\":1}");
    assert_eq!(
        load_error(dir.path()),
        invalid_records(&data_dir(dir.path()))
    );
    let mut extra = row(dir.path(), "a/SKILL.md");
    extra["extra"] = json!(true);
    replace_skills(
        dir.path(),
        serde_json::to_vec(&json!([extra])).unwrap().as_slice(),
    );
    assert_eq!(
        load_error(dir.path()),
        invalid_records(&data_dir(dir.path()))
    );
}

#[test]
fn relative_record_paths_report_invalid_paths_before_empty_text() {
    let dir = temp_root();
    let mut bad = named_row(dir.path(), "a/SKILL.md", "Bad");
    bad["file"] = json!("legacy/SKILL.md");
    bad["embedding_text"] = json!("");
    publish(dir.path(), &json!([bad]), &identity());
    assert_eq!(load_error(dir.path()), invalid_paths(&data_dir(dir.path())));
}

#[test]
fn missing_empty_or_blank_embedding_text_reports_the_text_error() {
    let dir = temp_root();
    for text in [None, Some(json!("")), Some(json!("   "))] {
        let mut record = row(dir.path(), "a/SKILL.md");
        match &text {
            None => {
                record.as_object_mut().unwrap().remove("embedding_text");
            }
            Some(value) => record["embedding_text"] = value.clone(),
        }
        publish(dir.path(), &json!([record]), &identity());
        assert_eq!(load_error(dir.path()), invalid_text(&data_dir(dir.path())));
    }
}

#[test]
fn empty_embedding_text_wins_over_invalid_vectors() {
    let dir = temp_root();
    let mut record = row(dir.path(), "a/SKILL.md");
    record["embedding_text"] = json!("");
    record["embedding"] = json!([]);
    publish(dir.path(), &json!([record]), &identity());
    assert_eq!(load_error(dir.path()), invalid_text(&data_dir(dir.path())));
}

#[test]
fn empty_vectors_report_invalid_records() {
    let dir = temp_root();
    let mut record = row(dir.path(), "a/SKILL.md");
    record["embedding"] = json!([]);
    publish(dir.path(), &json!([record]), &identity());
    assert_eq!(
        load_error(dir.path()),
        invalid_records(&data_dir(dir.path()))
    );
}

#[test]
fn duplicate_record_paths_report_invalid_records() {
    let dir = temp_root();
    let rows = json!([row(dir.path(), "a/SKILL.md"), row(dir.path(), "a/SKILL.md")]);
    publish(dir.path(), &rows, &identity());
    assert_eq!(
        load_error(dir.path()),
        invalid_records(&data_dir(dir.path()))
    );
}

#[test]
fn inconsistent_vector_lengths_report_invalid_records() {
    let dir = temp_root();
    let mut short = row(dir.path(), "b/SKILL.md");
    short["embedding"] = json!([1.0]);
    let rows = json!([row(dir.path(), "a/SKILL.md"), short]);
    publish(dir.path(), &rows, &identity());
    assert_eq!(
        load_error(dir.path()),
        invalid_records(&data_dir(dir.path()))
    );
}

#[test]
fn declared_dimensions_must_match_the_first_vector() {
    let dir = temp_root();
    publish(
        dir.path(),
        &json!([row(dir.path(), "a/SKILL.md")]),
        &identity_with_dimensions(3),
    );
    let error = snapshot::load(dir.path(), &identity_with_dimensions(3)).unwrap_err();
    assert_eq!(error, invalid_records(&data_dir(dir.path())));
}

#[test]
fn empty_catalogue_with_declared_dimensions_loads() {
    let dir = temp_root();
    publish(dir.path(), &json!([]), &identity_with_dimensions(3));
    let loaded = snapshot::load(dir.path(), &identity_with_dimensions(3)).unwrap();
    assert!(loaded.records.is_empty());
}

#[test]
fn skill_count_must_match_the_loaded_records() {
    let dir = temp_root();
    publish(
        dir.path(),
        &json!([row(dir.path(), "a/SKILL.md")]),
        &identity(),
    );
    edit_manifest(dir.path(), |manifest| manifest["skill_count"] = json!(2));
    assert_eq!(
        load_error(dir.path()),
        invalid_records(&data_dir(dir.path()))
    );
    edit_manifest(dir.path(), |manifest| manifest["skill_count"] = json!(1));
    assert!(snapshot::load(dir.path(), &identity()).is_ok());
}

#[test]
fn manifest_description_is_returned_when_it_is_a_string() {
    let dir = temp_root();
    publish(dir.path(), &json!([]), &identity());
    edit_manifest(dir.path(), |manifest| {
        manifest["description"] = json!("text")
    });
    let loaded = snapshot::load(dir.path(), &identity()).unwrap();
    assert_eq!(loaded.description.as_deref(), Some("text"));
}

#[test]
fn default_candidates_are_used_in_the_pinned_order() {
    let dir = temp_root();
    let skills = dir.path().join("skills");
    let install = dir.path().join("install");
    let candidates = [
        (skills.join("skill-finder.index.sqlite"), "root-default"),
        (skills.join("skill-index.sqlite"), "skills-legacy"),
        (install.join("index/index.sqlite"), "install-sqlite"),
        (install.join("index/index.json"), "install-json"),
        (dir.path().join("index/index.sqlite"), "parent-sqlite"),
        (dir.path().join("index/index.json"), "parent-json"),
        (skills.join(".index/data/index.json"), "skills-data-index"),
    ];
    for (path, name) in &candidates {
        let rows = json!([named_row(&skills, "a/SKILL.md", name)]);
        standalone(path, &rows, &identity());
    }
    for (index, (path, name)) in candidates.iter().enumerate() {
        let loaded = snapshot::load_default(&install, &skills).unwrap();
        assert_eq!(loaded.records[0].name, *name, "candidate {index}");
        fs::remove_file(path).unwrap();
    }
    publish(
        &skills,
        &json!([named_row(&skills, "b/SKILL.md", "publication")]),
        &identity(),
    );
    let loaded = snapshot::load_default(&install, &skills).unwrap();
    assert_eq!(loaded.records[0].name, "publication");
}

#[test]
fn default_manifest_only_publication_is_incomplete() {
    let dir = temp_root();
    let skills = dir.path().join("skills");
    let install = dir.path().join("install");
    fs::create_dir_all(data_dir(&skills)).unwrap();
    fs::write(manifest_path(&skills), b"{}").unwrap();
    let error = snapshot::load_default(&install, &skills).unwrap_err();
    assert_eq!(error, errors::incomplete(&data_dir(&skills)));
}

#[test]
fn default_with_nothing_names_the_root_default_file() {
    let dir = temp_root();
    let skills = dir.path().join("skills");
    let install = dir.path().join("install");
    let error = snapshot::load_default(&install, &skills).unwrap_err();
    assert_eq!(
        error,
        errors::no_index(&skills.join("skill-finder.index.sqlite"))
    );
}

#[test]
fn default_probe_failure_names_the_root_default_file() {
    let install = Path::new("install");
    let skills = Path::new("bad\0skills");
    let error = snapshot::load_default(install, skills).unwrap_err();
    assert_eq!(
        error,
        errors::selected_missing(&skills.join("skill-finder.index.sqlite"))
    );
}

#[test]
fn default_installation_probe_failure_names_that_candidate() {
    let dir = temp_root();
    let install = PathBuf::from("bad\0install");
    let error = snapshot::load_default(&install, dir.path()).unwrap_err();
    assert_eq!(
        error,
        errors::selected_missing(&install.join("index/index.sqlite"))
    );
}

#[test]
fn session_load_prefers_the_current_file_then_legacy_then_publication() {
    let dir = temp_root();
    let root = dir.path();
    let rows = |name: &str| json!([named_row(root, "a/SKILL.md", name)]);
    standalone(
        &root.join("skill-finder.index.sqlite"),
        &rows("current"),
        &identity(),
    );
    standalone(
        &root.join("skill-index.sqlite"),
        &rows("legacy"),
        &identity(),
    );
    publish(root, &rows("publication"), &identity());
    assert_eq!(
        snapshot::load_for_session(root).unwrap().records[0].name,
        "current"
    );
    fs::remove_file(root.join("skill-finder.index.sqlite")).unwrap();
    assert_eq!(
        snapshot::load_for_session(root).unwrap().records[0].name,
        "legacy"
    );
    fs::remove_file(root.join("skill-index.sqlite")).unwrap();
    assert_eq!(
        snapshot::load_for_session(root).unwrap().records[0].name,
        "publication"
    );
}

#[test]
fn default_skills_only_publication_is_incomplete() {
    let dir = temp_root();
    let skills = dir.path().join("skills");
    fs::create_dir_all(data_dir(&skills)).unwrap();
    fs::write(skills_path(&skills), b"[]").unwrap();
    let error = snapshot::load_default(&dir.path().join("install"), &skills).unwrap_err();
    assert_eq!(error, errors::incomplete(&data_dir(&skills)));
}

#[test]
fn default_publication_skips_the_identity_comparison() {
    let dir = temp_root();
    let skills = dir.path().join("skills");
    let mut other = identity();
    other["model"] = json!("other");
    publish(&skills, &json!([row(&skills, "a/SKILL.md")]), &other);
    let loaded = snapshot::load_default(&dir.path().join("install"), &skills).unwrap();
    assert_eq!(loaded.records.len(), 1);
}

fn sqlite_fixture(path: &Path) {
    use rusqlite::Connection;
    type ExtensionInit = unsafe extern "C" fn(
        *mut rusqlite::ffi::sqlite3,
        *mut *mut std::ffi::c_char,
        *const rusqlite::ffi::sqlite3_api_routines,
    ) -> std::ffi::c_int;
    let init: ExtensionInit =
        unsafe { std::mem::transmute(sqlite_vec::sqlite3_vec_init as *const ()) };
    unsafe {
        rusqlite::ffi::sqlite3_auto_extension(Some(init));
    }
    let c = Connection::open(path).unwrap();
    c.execute_batch("PRAGMA user_version=5; CREATE TABLE metadata(key TEXT PRIMARY KEY,value TEXT NOT NULL); CREATE TABLE metadata_keys(key TEXT PRIMARY KEY,mandatory INTEGER NOT NULL,description TEXT NOT NULL); CREATE TABLE skills(skill_id INTEGER PRIMARY KEY,name TEXT NOT NULL,description TEXT NOT NULL,file TEXT UNIQUE NOT NULL,embedding_text TEXT NOT NULL,nested INTEGER NOT NULL,duplicate INTEGER NOT NULL,agent TEXT); CREATE TABLE source_digests(skill_id INTEGER PRIMARY KEY REFERENCES skills(skill_id),md5 TEXT NOT NULL); CREATE VIRTUAL TABLE skill_vectors USING vec0(skill_id INTEGER PRIMARY KEY,embedding float[2] distance_metric=cosine); CREATE VIRTUAL TABLE skill_fts USING fts5(description,tokenize='unicode61');").unwrap();
    let values = [
        (
            "embedding_parameters",
            json!({"provider":"local","model":"fixture","preprocessing_version":2,"dimensions":2}),
        ),
        ("built_at", json!("2026-11-12T12:00:00Z")),
        ("skill_count", json!(1)),
        ("extension_name", json!("sqlite-vec")),
        ("extension_version", json!("0.1.9")),
        (
            "retrieval_profile",
            json!({"version":1,"representation":"dense_f32","dimensions":2,"metric":"cosine","aggregation":"single_vector","lexical_tokenizer":"unicode61","preprocessing_version":2}),
        ),
    ];
    for (k, v) in values {
        let text = v.to_string();
        c.execute("INSERT INTO metadata VALUES(?1,?2)", [k, text.as_str()])
            .unwrap();
        c.execute("INSERT INTO metadata_keys VALUES(?1,1,'fixture')", [k])
            .unwrap();
    }
    c.execute("INSERT INTO skills VALUES(1,'review','Code review','D:/skills/review/SKILL.md','Code review',0,0,NULL)", []).unwrap();
    c.execute(
        "INSERT INTO source_digests VALUES(1,'0123456789abcdef0123456789abcdef')",
        [],
    )
    .unwrap();
    c.execute(
        "INSERT INTO skill_vectors(skill_id,embedding) VALUES(1,?1)",
        [[0.0f32.to_le_bytes(), 1.0f32.to_le_bytes()].concat()],
    )
    .unwrap();
    c.execute(
        "INSERT INTO skill_fts(rowid,description) VALUES(1,'Code review')",
        [],
    )
    .unwrap();
}

#[test]
fn sqlite_header_loads_a_complete_database_through_the_reader() {
    let dir = temp_root();
    let path = dir.path().join("index.sqlite");
    sqlite_fixture(&path);
    let loaded = snapshot::load_file(&path).unwrap();
    assert_eq!(loaded.records[0].name, "review");
    assert!(loaded.database.is_some());
}

fn file_path(dir: &TempDir) -> PathBuf {
    dir.path().join("standalone.json")
}

#[test]
fn sqlite_header_routes_to_the_database_reader() {
    let dir = temp_root();
    let path = file_path(&dir);
    let mut bytes = b"SQLite format 3\0".to_vec();
    bytes.extend_from_slice(b"garbage that is not a database");
    fs::write(&path, bytes).unwrap();
    let error = snapshot::load_file(&path).unwrap_err();
    assert_ne!(error, errors::index_file(&path));
}

#[test]
fn short_non_json_file_reports_the_index_file_error() {
    let dir = temp_root();
    let path = file_path(&dir);
    fs::write(&path, b"SQLite").unwrap();
    let error = snapshot::load_file(&path).unwrap_err();
    assert_eq!(error, errors::index_file(&path));
}

#[test]
fn missing_file_reports_the_selected_missing_error() {
    let dir = temp_root();
    let path = file_path(&dir);
    let error = snapshot::load_file(&path).unwrap_err();
    assert_eq!(error, errors::selected_missing(&path));
}

#[test]
fn json_without_schema_version_reports_the_index_file_error() {
    let dir = temp_root();
    let path = file_path(&dir);
    fs::write(&path, b"{\"skills\":[]}").unwrap();
    assert_eq!(
        snapshot::load_file(&path).unwrap_err(),
        errors::index_file(&path)
    );
    fs::write(&path, b"[]").unwrap();
    assert_eq!(
        snapshot::load_file(&path).unwrap_err(),
        errors::index_file(&path)
    );
}

#[test]
fn json_schema_other_than_three_reports_the_selected_schema() {
    let dir = temp_root();
    let path = file_path(&dir);
    let rows = json!([row(dir.path(), "a/SKILL.md")]);
    for version in [json!(4), json!("3")] {
        let mut document = standalone_document(&rows, &identity());
        document["schema_version"] = version.clone();
        write_json(&path, &document);
        assert_eq!(
            snapshot::load_file(&path).unwrap_err(),
            errors::selected_schema(&path, &version)
        );
    }
}

#[test]
fn standalone_envelope_failures_report_the_index_file_error() {
    let dir = temp_root();
    let path = file_path(&dir);
    let rows = json!([row(dir.path(), "a/SKILL.md")]);
    let base = standalone_document(&rows, &identity());
    let mut short = base.clone();
    short.as_object_mut().unwrap().remove("built_at");
    let mut unknown = base.clone();
    unknown["extra"] = json!(1);
    unknown["description"] = json!("text");
    let mut bad_description = base.clone();
    bad_description["description"] = json!(false);
    let mut skills_not_array = base.clone();
    skills_not_array["skills"] = json!("x");
    for document in [short, unknown, bad_description, skills_not_array] {
        write_json(&path, &document);
        assert_eq!(
            snapshot::load_file(&path).unwrap_err(),
            errors::index_file(&path)
        );
    }
}

#[test]
fn standalone_manifest_failures_report_the_index_file_error() {
    let dir = temp_root();
    let path = file_path(&dir);
    let rows = json!([row(dir.path(), "a/SKILL.md")]);
    let mut document = standalone_document(&rows, &identity());
    document["built_at"] = json!("yesterday");
    write_json(&path, &document);
    assert_eq!(
        snapshot::load_file(&path).unwrap_err(),
        errors::index_file(&path)
    );
}

#[test]
fn standalone_manifest_failures_precede_preprocessing_errors() {
    let dir = temp_root();
    let path = file_path(&dir);
    let mut old = identity();
    old["preprocessing_version"] = json!(1);
    let mut document = standalone_document(&json!([row(dir.path(), "a/SKILL.md")]), &old);
    document["built_at"] = json!("yesterday");
    write_json(&path, &document);
    assert_eq!(
        snapshot::load_file(&path).unwrap_err(),
        errors::index_file(&path)
    );
}

#[test]
fn standalone_unsupported_preprocessing_reports_the_version() {
    let dir = temp_root();
    let path = file_path(&dir);
    let mut old = identity();
    old["preprocessing_version"] = json!(1);
    standalone(&path, &json!([row(dir.path(), "a/SKILL.md")]), &old);
    assert_eq!(snapshot::load_file(&path).unwrap_err(), preprocessing("1"));
}

#[test]
fn standalone_preprocessing_precedes_record_errors() {
    let dir = temp_root();
    let path = file_path(&dir);
    let mut old = identity();
    old["preprocessing_version"] = json!(1);
    let mut record = row(dir.path(), "a/SKILL.md");
    record["embedding"] = json!([]);
    standalone(&path, &json!([record]), &old);
    assert_eq!(snapshot::load_file(&path).unwrap_err(), preprocessing("1"));
}

#[test]
fn standalone_unknown_record_fields_report_selected_records() {
    let dir = temp_root();
    let path = file_path(&dir);
    let mut record = row(dir.path(), "a/SKILL.md");
    record["extra"] = json!(true);
    standalone(&path, &json!([record]), &identity());
    assert_eq!(
        snapshot::load_file(&path).unwrap_err(),
        errors::selected_records(&path)
    );
}

#[test]
fn standalone_empty_or_mixed_vectors_report_selected_records() {
    let dir = temp_root();
    let path = file_path(&dir);
    let mut empty = row(dir.path(), "a/SKILL.md");
    empty["embedding"] = json!([]);
    standalone(&path, &json!([empty]), &identity());
    assert_eq!(
        snapshot::load_file(&path).unwrap_err(),
        errors::selected_records(&path)
    );
    let mut short = row(dir.path(), "b/SKILL.md");
    short["embedding"] = json!([1.0]);
    standalone(
        &path,
        &json!([row(dir.path(), "a/SKILL.md"), short]),
        &identity(),
    );
    assert_eq!(
        snapshot::load_file(&path).unwrap_err(),
        errors::selected_records(&path)
    );
}

#[test]
fn standalone_empty_embedding_text_reports_selected_records() {
    let dir = temp_root();
    let path = file_path(&dir);
    for text in ["", "   "] {
        let mut record = row(dir.path(), "a/SKILL.md");
        record["embedding_text"] = json!(text);
        standalone(&path, &json!([record]), &identity());
        assert_eq!(
            snapshot::load_file(&path).unwrap_err(),
            errors::selected_records(&path)
        );
    }
}

#[test]
fn standalone_skill_count_mismatch_reports_selected_records() {
    let dir = temp_root();
    let path = file_path(&dir);
    let mut document = standalone_document(&json!([row(dir.path(), "a/SKILL.md")]), &identity());
    document["skill_count"] = json!(2);
    write_json(&path, &document);
    assert_eq!(
        snapshot::load_file(&path).unwrap_err(),
        errors::selected_records(&path)
    );
}

#[test]
fn standalone_declared_dimensions_must_match_the_records() {
    let dir = temp_root();
    let path = file_path(&dir);
    standalone(
        &path,
        &json!([row(dir.path(), "a/SKILL.md")]),
        &identity_with_dimensions(3),
    );
    assert_eq!(
        snapshot::load_file(&path).unwrap_err(),
        errors::selected_records(&path)
    );
}

#[test]
fn standalone_description_is_returned_when_present() {
    let dir = temp_root();
    let path = file_path(&dir);
    let mut document = standalone_document(&json!([row(dir.path(), "a/SKILL.md")]), &identity());
    document["description"] = json!("text");
    write_json(&path, &document);
    let loaded = snapshot::load_file(&path).unwrap();
    assert_eq!(loaded.description.as_deref(), Some("text"));
}
