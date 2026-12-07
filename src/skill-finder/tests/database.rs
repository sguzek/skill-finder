use rusqlite::Connection;
use serde_json::json;
use skill_finder::{database, errors};
use std::fs;
use tempfile::tempdir;

fn fixture(path: &std::path::Path) {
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
    c.execute_batch("PRAGMA user_version=1; CREATE TABLE metadata(key TEXT PRIMARY KEY,value TEXT NOT NULL); CREATE TABLE metadata_keys(key TEXT PRIMARY KEY,mandatory INTEGER NOT NULL,description TEXT NOT NULL); CREATE TABLE skills(skill_id INTEGER PRIMARY KEY,name TEXT NOT NULL,description TEXT NOT NULL,file TEXT UNIQUE NOT NULL,embedding_text TEXT NOT NULL,nested INTEGER NOT NULL,duplicate INTEGER NOT NULL,agent TEXT); CREATE VIRTUAL TABLE skill_vectors USING vec0(skill_id INTEGER PRIMARY KEY,embedding float[2] distance_metric=cosine);").unwrap();
    let values = [
        (
            "embedding_parameters",
            json!({"model":"fixture","preprocessing_version":2,"dimensions":2}),
        ),
        ("built_at", json!("2026-11-12T12:00:00Z")),
        ("skill_count", json!(1)),
        ("extension_name", json!("sqlite-vec")),
        ("extension_version", json!("0.1.9")),
        (
            "retrieval_profile",
            json!({"version":1,"representation":"dense_f32","dimensions":2,"metric":"cosine","aggregation":"single_vector","preprocessing_version":2}),
        ),
    ];
    for (k, v) in values {
        let text = v.to_string();
        c.execute("INSERT INTO metadata VALUES(?1,?2)", [k, text.as_str()])
            .unwrap();
        c.execute("INSERT INTO metadata_keys VALUES(?1,1,'fixture')", [k])
            .unwrap();
    }
    c.execute("INSERT INTO skills VALUES(1,'review','Code review','D:/skills/review/SKILL.md','Code review',0,0,NULL)",[]).unwrap();
    c.execute(
        "INSERT INTO skill_vectors(skill_id,embedding) VALUES(1,?1)",
        [[0.0f32.to_le_bytes(), 1.0f32.to_le_bytes()].concat()],
    )
    .unwrap();
}

#[test]
fn missing_database_is_not_created() {
    // Opening a missing publication never grants SQLite CREATE access.
    let dir = tempdir().unwrap();
    let path = dir.path().join("missing.sqlite");
    assert!(database::open(&path).is_err());
    assert!(!path.exists());
}

#[test]
fn malformed_sqlite_file_is_reported_without_mutation() {
    // Invalid selected bytes remain byte-identical after the failed read.
    let dir = tempdir().unwrap();
    let path = dir.path().join("index.sqlite");
    fs::write(&path, b"SQLite format 3\0not a database").unwrap();
    let before = fs::read(&path).unwrap();
    assert!(database::open(&path).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn valid_snapshot_opens_read_only_and_has_no_companion_files() {
    // A valid published database stays unchanged and rejects writes through the reader connection.
    let dir = tempdir().unwrap();
    let path = dir.path().join("index.sqlite");
    fixture(&path);
    drop(Connection::open(&path).unwrap());
    let before = fs::read(&path).unwrap();
    let (records, _, connection) = database::open(&path).unwrap();
    assert_eq!(records[0].name, "review");
    connection.pragma_update(None, "query_only", "OFF").unwrap();
    assert!(connection.execute("DELETE FROM skills", []).is_err());
    drop(connection);
    assert_eq!(fs::read(&path).unwrap(), before);
    assert!(!path.with_extension("sqlite-wal").exists());
    assert!(!path.with_extension("sqlite-shm").exists());
}

#[test]
fn optional_description_uses_the_open_read_only_connection() {
    // Description metadata is read from the existing validated snapshot connection.
    let dir = tempdir().unwrap();
    let path = dir.path().join("index.sqlite");
    fixture(&path);
    let writer = Connection::open(&path).unwrap();
    writer
        .execute(
            "INSERT INTO metadata VALUES('description','\"Index overview\"')",
            [],
        )
        .unwrap();
    writer
        .execute(
            "INSERT INTO metadata_keys VALUES('description',0,'Index description')",
            [],
        )
        .unwrap();
    drop(writer);
    let (_, _, reader) = database::open(&path).unwrap();
    assert_eq!(
        database::read_description(&reader, &path)
            .unwrap()
            .as_deref(),
        Some("Index overview")
    );
    assert!(reader.execute("DELETE FROM skills", []).is_err());
}

#[test]
fn wal_mode_publication_is_rejected_before_open_and_creates_no_sidecars() {
    // WAL mode can require shared-memory access, so the reader rejects it from the header.
    let dir = tempdir().unwrap();
    let path = dir.path().join("wal.sqlite");
    fixture(&path);
    let c = Connection::open(&path).unwrap();
    let mode: String = c
        .query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    drop(c);
    assert!(database::open(&path).is_err());
    let mut wal = path.as_os_str().to_os_string();
    wal.push("-wal");
    let mut shm = path.as_os_str().to_os_string();
    shm.push("-shm");
    assert!(!std::path::Path::new(&wal).exists());
    assert!(!std::path::Path::new(&shm).exists());
}

#[test]
fn unsupported_profile_is_rejected_before_records_are_read() {
    // An unsupported aggregation cannot be used even when relational rows look complete.
    let dir = tempdir().unwrap();
    let path = dir.path().join("profile.sqlite");
    fixture(&path);
    let c = Connection::open(&path).unwrap();
    c.execute("UPDATE metadata SET value=?1 WHERE key='retrieval_profile'",[json!({"version":1,"representation":"dense_f32","dimensions":2,"metric":"cosine","aggregation":"windows","preprocessing_version":2}).to_string()]).unwrap();
    drop(c);
    assert_eq!(
        database::open(&path).unwrap_err(),
        errors::index_file(&path)
    );
}

#[test]
fn orphan_vector_record_is_rejected() {
    // Every vector row must map to exactly one skill row.
    let dir = tempdir().unwrap();
    let path = dir.path().join("orphan.sqlite");
    fixture(&path);
    let c = Connection::open(&path).unwrap();
    c.execute(
        "INSERT INTO skill_vectors(skill_id,embedding) VALUES(2,?1)",
        [[0.0f32.to_le_bytes(), 1.0f32.to_le_bytes()].concat()],
    )
    .unwrap();
    drop(c);
    assert_eq!(
        database::open(&path).unwrap_err(),
        errors::selected_records(&path)
    );
}

#[test]
fn missing_vector_record_is_rejected() {
    // Every skill row must have a matching vector row.
    let dir = tempdir().unwrap();
    let path = dir.path().join("missing-vec.sqlite");
    fixture(&path);
    let c = Connection::open(&path).unwrap();
    c.execute_batch(
        "INSERT INTO skills VALUES(2,'other','Other skill','D:/skills/other/SKILL.md','Other skill',0,0,NULL);
         UPDATE metadata SET value='2' WHERE key='skill_count';",
    )
    .unwrap();
    drop(c);
    assert_eq!(
        database::open(&path).unwrap_err(),
        errors::selected_records(&path)
    );
}

#[test]
fn unknown_mandatory_metadata_key_is_rejected() {
    // Dictionary flags cannot make an unknown required value silently acceptable.
    let dir = tempdir().unwrap();
    let path = dir.path().join("metadata.sqlite");
    fixture(&path);
    let c = Connection::open(&path).unwrap();
    c.execute(
        "INSERT INTO metadata_keys VALUES('future_required',1,'future')",
        [],
    )
    .unwrap();
    c.execute("INSERT INTO metadata VALUES('future_required','null')", [])
        .unwrap();
    drop(c);
    assert!(database::open(&path).is_err());
}

#[test]
fn required_dictionary_flag_cannot_be_cleared() {
    // Readers enforce requiredness even if a database changes its dictionary flag.
    let dir = tempdir().unwrap();
    let path = dir.path().join("flag.sqlite");
    fixture(&path);
    let c = Connection::open(&path).unwrap();
    c.execute(
        "UPDATE metadata_keys SET mandatory=0 WHERE key='skill_count'",
        [],
    )
    .unwrap();
    drop(c);
    assert!(database::open(&path).is_err());
}

#[test]
fn duplicate_source_paths_are_rejected() {
    // Distinct IDs cannot disguise duplicate source files in a malformed ordinary table.
    let dir = tempdir().unwrap();
    let path = dir.path().join("duplicate.sqlite");
    fixture(&path);
    let c = Connection::open(&path).unwrap();
    c.execute_batch("PRAGMA foreign_keys=OFF;
        CREATE TABLE replacement AS SELECT * FROM skills;
        DROP TABLE skills;
        ALTER TABLE replacement RENAME TO skills;
        INSERT INTO skills SELECT 2,name,description,file,embedding_text,nested,duplicate,agent FROM skills WHERE skill_id=1;
        INSERT INTO skill_vectors(skill_id,embedding) SELECT 2,embedding FROM skill_vectors WHERE skill_id=1;
        UPDATE metadata SET value='2' WHERE key='skill_count';").unwrap();
    drop(c);
    assert!(database::open(&path).is_err());
}

#[test]
fn empty_description_is_rejected() {
    // Indexed source descriptions are required even when normalized embedding text may be empty.
    let dir = tempdir().unwrap();
    let path = dir.path().join("description.sqlite");
    fixture(&path);
    let c = Connection::open(&path).unwrap();
    c.execute_batch("UPDATE skills SET description='';")
        .unwrap();
    drop(c);
    assert!(database::open(&path).is_err());
}

#[test]
fn unsupported_schema_version_five_is_rejected_before_table_checks() {
    // Discarded version 5 databases are rejected before any tables or records are inspected.
    let dir = tempdir().unwrap();
    let path = dir.path().join("v5.sqlite");
    let c = Connection::open(&path).unwrap();
    c.execute_batch("PRAGMA user_version=5; CREATE TABLE dummy(id INTEGER PRIMARY KEY);")
        .unwrap();
    drop(c);
    let error = database::open(&path).unwrap_err();
    let expected = errors::selected_database_schema(&path, 5);
    assert_eq!(error, expected);
    assert!(error.contains("uses application schema version 5, but this finder requires version 1. Rebuild it by running: skill-finder build --index-path"));
    assert!(!error.contains("If the database schema is newer"));
}

#[test]
fn seven_field_retrieval_profile_is_rejected() {
    // Legacy seven-field retrieval_profile containing lexical_tokenizer fails metadata validation.
    let dir = tempdir().unwrap();
    let path = dir.path().join("old-profile.sqlite");
    fixture(&path);
    let c = Connection::open(&path).unwrap();
    c.execute(
        "UPDATE metadata SET value=?1 WHERE key='retrieval_profile'",
        [json!({"version":1,"representation":"dense_f32","dimensions":2,"metric":"cosine","aggregation":"single_vector","lexical_tokenizer":"unicode61","preprocessing_version":2}).to_string()],
    )
    .unwrap();
    drop(c);
    assert_eq!(
        database::open(&path).unwrap_err(),
        errors::index_file(&path)
    );
}

#[test]
fn missing_required_metadata_is_rejected() {
    // Missing a required metadata row fails with the index_file error.
    let dir = tempdir().unwrap();
    let path = dir.path().join("missing-meta.sqlite");
    fixture(&path);
    let c = Connection::open(&path).unwrap();
    c.execute("DELETE FROM metadata WHERE key='built_at'", [])
        .unwrap();
    drop(c);
    assert_eq!(
        database::open(&path).unwrap_err(),
        errors::index_file(&path)
    );
}

#[test]
fn malformed_metadata_json_is_rejected() {
    // Non-JSON metadata values fail with the index_file error.
    let dir = tempdir().unwrap();
    let path = dir.path().join("bad-meta.sqlite");
    fixture(&path);
    let c = Connection::open(&path).unwrap();
    c.execute(
        "UPDATE metadata SET value='{not json' WHERE key='built_at'",
        [],
    )
    .unwrap();
    drop(c);
    assert_eq!(
        database::open(&path).unwrap_err(),
        errors::index_file(&path)
    );
}

#[test]
fn non_finite_vector_bytes_are_rejected() {
    // Stored NaN/Inf embeddings fail with the selected_records error.
    let dir = tempdir().unwrap();
    let path = dir.path().join("nan-vec.sqlite");
    fixture(&path);
    let c = Connection::open(&path).unwrap();
    c.execute(
        "UPDATE skill_vectors SET embedding=?1 WHERE skill_id=1",
        [[f32::NAN.to_le_bytes(), f32::INFINITY.to_le_bytes()].concat()],
    )
    .unwrap();
    drop(c);
    assert_eq!(
        database::open(&path).unwrap_err(),
        errors::selected_records(&path)
    );
}

#[test]
fn vector_table_dimension_mismatch_is_rejected() {
    // A vec0 table whose declared dimensions disagree with retrieval_profile fails metadata validation.
    let dir = tempdir().unwrap();
    let path = dir.path().join("bad-vec.sqlite");
    fixture(&path);
    let c = Connection::open(&path).unwrap();
    c.execute_batch(
        "DROP TABLE skill_vectors;
         CREATE VIRTUAL TABLE skill_vectors USING vec0(skill_id INTEGER PRIMARY KEY,embedding float[3] distance_metric=cosine);",
    )
    .unwrap();
    let three_floats: Vec<u8> = [0.0f32; 3].into_iter().flat_map(f32::to_le_bytes).collect();
    c.execute(
        "INSERT INTO skill_vectors(skill_id,embedding) VALUES(1,?1)",
        [three_floats],
    )
    .unwrap();
    drop(c);
    assert_eq!(
        database::open(&path).unwrap_err(),
        errors::index_file(&path)
    );
}

#[test]
fn capability_error_formats_without_fts5() {
    // Capability error references sqlite-vec 0.1.9 without requiring FTS5.
    let dir = tempdir().unwrap();
    let path = dir.path().join("cap.sqlite");
    let message = errors::capability(&path, "sqlite-vec 0.1.9");
    assert!(!message.contains("FTS5 and "));
    assert!(message.contains("sqlite-vec 0.1.9"));
    assert!(
        message
            .contains("Install a compatible skill-finder build with sqlite-vec 0.1.9, then retry.")
    );
}
