use rusqlite::Connection;
use serde_json::{Value, json};
use skill_finder::{
    app::{self, Input},
    config::Config,
    snapshot,
};
use std::{fs, path::Path};
use tempfile::tempdir;

fn fixture(path: &Path, description: Option<Value>) {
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
            json!({"provider":"cli","model":"demo","preprocessing_version":2,"dimensions":2}),
        ),
        ("built_at", json!("2026-11-13T12:00:00Z")),
        ("skill_count", json!(1)),
        ("extension_name", json!("sqlite-vec")),
        ("extension_version", json!("0.1.9")),
        (
            "retrieval_profile",
            json!({"version":1,"representation":"dense_f32","dimensions":2,"metric":"cosine","aggregation":"single_vector","lexical_tokenizer":"unicode61","preprocessing_version":2}),
        ),
    ];
    for (key, value) in values {
        let encoded = value.to_string();
        c.execute(
            "INSERT INTO metadata VALUES(?1,?2)",
            [key, encoded.as_str()],
        )
        .unwrap();
        c.execute("INSERT INTO metadata_keys VALUES(?1,1,'fixture')", [key])
            .unwrap();
    }
    if let Some(value) = description {
        c.execute(
            "INSERT INTO metadata VALUES('description',?1)",
            [value.to_string()],
        )
        .unwrap();
        c.execute(
            "INSERT INTO metadata_keys VALUES('description',0,'Index description')",
            [],
        )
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
        [[1.0f32.to_le_bytes(), 0.0f32.to_le_bytes()].concat()],
    )
    .unwrap();
    c.execute(
        "INSERT INTO skill_fts(rowid,description) VALUES(1,'Code review')",
        [],
    )
    .unwrap();
}

fn external_config(root: &Path) -> Config {
    let binary = root.join("bin/skill-finder.exe");
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    fs::write(
        binary.parent().unwrap().join("skill-finder.toml"),
        "[embedding]\nprovider='external'\n",
    )
    .unwrap();
    Config::load(&binary, Some(root.to_str().unwrap())).unwrap()
}

fn call(config: &Config, request: Value) -> Value {
    serde_json::from_str(&app::execute_config(config, Input::Json(&request.to_string())).line)
        .unwrap()
}

#[test]
fn optional_description_loads_and_rejects_non_string_metadata() {
    // Missing metadata is None, an empty string is retained, and invalid JSON types fail before search.
    let dir = tempdir().unwrap();
    let path = dir.path().join("index.sqlite");
    fixture(&path, None);
    assert_eq!(snapshot::load_file(&path).unwrap().description, None);
    drop(Connection::open(&path).unwrap());
    fs::remove_file(&path).unwrap();
    fixture(&path, Some(json!("")));
    assert_eq!(
        snapshot::load_file(&path).unwrap().description.as_deref(),
        Some("")
    );
    drop(Connection::open(&path).unwrap());
    fs::remove_file(&path).unwrap();
    fixture(&path, Some(json!(false)));
    assert!(snapshot::load_file(&path).is_err());
}

#[test]
fn debug_description_is_added_only_to_single_and_batch_search_successes() {
    // Debug search reports selected index metadata without changing normal response fields.
    let dir = tempdir().unwrap();
    let path = dir.path().join("skill-index.sqlite");
    fixture(&path, Some(json!("Catalog overview")));
    drop(Connection::open(&path).unwrap());
    let config = external_config(dir.path());
    let prepared = call(
        &config,
        json!({"tool":"skill_prepare_query","query":"review","debug":true}),
    );
    assert_eq!(prepared["index-description"], "Catalog overview");
    let identity =
        json!({"provider":"cli","model":"demo","preprocessing_version":2,"dimensions":2});
    let normal = call(
        &config,
        json!({"query":"review","embedding":[1.0,0.0],"embedding_parameters":identity}),
    );
    assert_eq!(
        normal
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        vec!["results"]
    );
    let debug = call(
        &config,
        json!({"query":"review","debug":true,"embedding":[1.0,0.0],"embedding_parameters":identity}),
    );
    assert_eq!(debug["index-description"], "Catalog overview");
    let batch = call(
        &config,
        json!([
            {"query":"review","embedding":[1.0,0.0],"embedding_parameters":identity},
            {"query":"review","debug":true,"embedding":[1.0,0.0],"embedding_parameters":identity}
        ]),
    );
    assert_eq!(batch["index-description"], "Catalog overview");
    assert!(batch["queries"].is_array());
}

#[test]
fn debug_absent_description_is_explicit_null() {
    // Old SQLite publications without description metadata have a predictable debug value.
    let dir = tempdir().unwrap();
    fixture(&dir.path().join("skill-index.sqlite"), None);
    let config = external_config(dir.path());
    let identity =
        json!({"provider":"cli","model":"demo","preprocessing_version":2,"dimensions":2});
    let result = call(
        &config,
        json!({"query":"review","debug":true,"embedding":[1.0,0.0],"embedding_parameters":identity}),
    );
    assert!(result["index-description"].is_null());
}

#[test]
fn debug_preserves_an_empty_description() {
    // An explicitly empty metadata string remains distinguishable from missing metadata.
    let dir = tempdir().unwrap();
    fixture(&dir.path().join("skill-index.sqlite"), Some(json!("")));
    let config = external_config(dir.path());
    let identity =
        json!({"provider":"cli","model":"demo","preprocessing_version":2,"dimensions":2});
    let result = call(
        &config,
        json!({"query":"review","debug":true,"embedding":[1.0,0.0],"embedding_parameters":identity}),
    );
    assert_eq!(result["index-description"], "");
}
