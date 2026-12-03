//! Pinned behavior of the strict read-only database reader (refactor unit U5).
mod agent_support;

use agent_support::{Row, identity, write, write_with_version};
use rusqlite::Connection;
use serde_json::{Value, json};
use skill_finder::{database, errors};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::{TempDir, tempdir};

const DIGEST: &str = "0123456789abcdef0123456789abcdef";

fn fixture() -> (TempDir, PathBuf) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("index.sqlite");
    write(&path, &[Row::global("review", vec![1.0, 0.0])]);
    (dir, path)
}

fn connection(path: &Path) -> Connection {
    let connection = Connection::open(path).unwrap();
    connection
        .pragma_update(None, "foreign_keys", "OFF")
        .unwrap();
    connection
}

fn run_sql(path: &Path, sql: &str) {
    connection(path).execute_batch(sql).unwrap();
}

fn set_metadata(path: &Path, key: &str, value: &str) {
    connection(path)
        .execute("UPDATE metadata SET value=?2 WHERE key=?1", [key, value])
        .unwrap();
}

fn open_error(path: &Path) -> String {
    match database::open(path) {
        Ok(_) => panic!("the database must be rejected"),
        Err(error) => error,
    }
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut text = path.as_os_str().to_os_string();
    text.push(suffix);
    PathBuf::from(text)
}

fn vector_blob(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// Adds a digest whose skill does not exist, which fails the integrity check.
fn orphan_digest(path: &Path) {
    run_sql(
        path,
        &format!("INSERT INTO source_digests VALUES(99,'{DIGEST}')"),
    );
}

fn base_profile() -> Value {
    json!({"version":1,"representation":"dense_f32","dimensions":2,"metric":"cosine","aggregation":"single_vector","lexical_tokenizer":"unicode61","preprocessing_version":2})
}

fn base_parameters() -> Value {
    identity(2)
}

// ---- file header and sidecar files ----

#[test]
fn missing_file_is_reported_as_selected_missing() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("missing.sqlite");
    assert_eq!(open_error(&path), errors::selected_missing(&path));
}

#[test]
fn file_shorter_than_the_header_is_reported_as_recovery() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("short.sqlite");
    fs::write(&path, b"SQLite format 3\0").unwrap();
    assert_eq!(open_error(&path), errors::recovery(&path));
}

#[test]
fn file_without_the_sqlite_magic_is_reported_as_recovery() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("text.sqlite");
    fs::write(&path, vec![b'x'; 100]).unwrap();
    assert_eq!(open_error(&path), errors::recovery(&path));
}

#[test]
fn write_version_byte_other_than_one_is_reported_as_recovery() {
    let (_dir, path) = fixture();
    let mut bytes = fs::read(&path).unwrap();
    bytes[18] = 2;
    fs::write(&path, bytes).unwrap();
    assert_eq!(open_error(&path), errors::recovery(&path));
}

#[test]
fn read_version_byte_other_than_one_is_reported_as_recovery() {
    let (_dir, path) = fixture();
    let mut bytes = fs::read(&path).unwrap();
    bytes[19] = 2;
    fs::write(&path, bytes).unwrap();
    assert_eq!(open_error(&path), errors::recovery(&path));
}

#[test]
fn damaged_magic_text_with_valid_header_bytes_is_reported_as_recovery() {
    let (_dir, path) = fixture();
    let mut bytes = fs::read(&path).unwrap();
    bytes[0] = b'X';
    fs::write(&path, bytes).unwrap();
    assert_eq!(open_error(&path), errors::recovery(&path));
}

#[test]
fn wal_sidecar_is_reported_as_recovery() {
    let (_dir, path) = fixture();
    fs::write(with_suffix(&path, "-wal"), b"").unwrap();
    assert_eq!(open_error(&path), errors::recovery(&path));
}

#[test]
fn shared_memory_sidecar_is_reported_as_recovery() {
    let (_dir, path) = fixture();
    fs::write(with_suffix(&path, "-shm"), b"").unwrap();
    assert_eq!(open_error(&path), errors::recovery(&path));
}

#[test]
fn journal_sidecar_is_reported_as_recovery() {
    let (_dir, path) = fixture();
    fs::write(with_suffix(&path, "-journal"), b"").unwrap();
    assert_eq!(open_error(&path), errors::recovery(&path));
}

// ---- schema version ----

#[test]
fn schema_four_is_reported_with_the_exact_version_message() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("index.sqlite");
    write_with_version(&path, &[Row::global("review", vec![1.0, 0.0])], 4);
    assert_eq!(
        open_error(&path),
        errors::selected_database_schema(&path, 4)
    );
}

#[test]
fn schema_six_is_reported_with_the_exact_version_message() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("index.sqlite");
    write_with_version(&path, &[Row::global("review", vec![1.0, 0.0])], 6);
    assert_eq!(
        open_error(&path),
        errors::selected_database_schema(&path, 6)
    );
}

// ---- structure ----

#[test]
fn each_required_table_missing_is_reported_as_index_file() {
    for table in [
        "metadata",
        "metadata_keys",
        "skills",
        "source_digests",
        "skill_vectors",
        "skill_fts",
    ] {
        let (_dir, path) = fixture();
        run_sql(&path, &format!("DROP TABLE {table}"));
        assert_eq!(
            open_error(&path),
            errors::index_file(&path),
            "table {table}"
        );
    }
}

#[test]
fn metadata_that_is_a_view_instead_of_a_table_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    run_sql(
        &path,
        "DROP TABLE metadata; CREATE VIEW metadata AS SELECT 'built_at' AS key, '1' AS value;",
    );
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn skill_vectors_that_is_a_plain_table_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    run_sql(
        &path,
        "DROP TABLE skill_vectors; CREATE TABLE skill_vectors(skill_id INTEGER PRIMARY KEY, embedding BLOB);",
    );
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn skill_vectors_without_cosine_distance_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    run_sql(
        &path,
        "DROP TABLE skill_vectors; CREATE VIRTUAL TABLE skill_vectors USING vec0(skill_id INTEGER PRIMARY KEY, embedding float[2]);",
    );
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn skill_vectors_without_float_storage_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    run_sql(
        &path,
        "DROP TABLE skill_vectors; CREATE VIRTUAL TABLE skill_vectors USING vec0(skill_id INTEGER PRIMARY KEY, embedding int8[2] distance_metric=cosine);",
    );
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn skill_fts_that_is_a_plain_table_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    run_sql(
        &path,
        "DROP TABLE skill_fts; CREATE TABLE skill_fts(rowid INTEGER PRIMARY KEY, description TEXT);",
    );
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn skill_fts_without_unicode61_tokenizer_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    run_sql(
        &path,
        "DROP TABLE skill_fts; CREATE VIRTUAL TABLE skill_fts USING fts5(description, tokenize='porter');",
    );
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn skill_fts_with_an_extra_option_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    run_sql(
        &path,
        "DROP TABLE skill_fts; CREATE VIRTUAL TABLE skill_fts USING fts5(description, tokenize='unicode61', prefix='2'); INSERT INTO skill_fts(rowid,description) VALUES(1,'Fixture description');",
    );
    assert_eq!(open_error(&path), errors::index_file(&path));
}

// ---- dictionary ----

#[test]
fn required_key_marked_as_optional_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    orphan_digest(&path);
    run_sql(
        &path,
        "UPDATE metadata_keys SET mandatory=0 WHERE key='built_at'",
    );
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn mandatory_flag_other_than_zero_or_one_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    orphan_digest(&path);
    run_sql(
        &path,
        "UPDATE metadata_keys SET mandatory=2 WHERE key='built_at'",
    );
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn unknown_key_marked_as_mandatory_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    run_sql(
        &path,
        "INSERT INTO metadata_keys VALUES('note',1,'x'); INSERT INTO metadata VALUES('note','\"v\"');",
    );
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn mandatory_key_without_a_stored_value_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    orphan_digest(&path);
    run_sql(&path, "DELETE FROM metadata WHERE key='built_at'");
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn required_key_missing_from_the_dictionary_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    orphan_digest(&path);
    run_sql(
        &path,
        "DELETE FROM metadata_keys WHERE key='built_at'; DELETE FROM metadata WHERE key='built_at';",
    );
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn blank_dictionary_description_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    orphan_digest(&path);
    run_sql(
        &path,
        "UPDATE metadata_keys SET description='   ' WHERE key='built_at'",
    );
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn optional_key_with_mandatory_flag_two_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    run_sql(&path, "INSERT INTO metadata_keys VALUES('note',2,'x')");
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn metadata_view_over_a_real_table_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    run_sql(
        &path,
        "ALTER TABLE metadata RENAME TO metadata_base; CREATE VIEW metadata AS SELECT key, value FROM metadata_base;",
    );
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn metadata_row_without_a_dictionary_key_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    run_sql(&path, "INSERT INTO metadata VALUES('orphan','1')");
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn optional_key_without_a_value_is_accepted() {
    let (_dir, path) = fixture();
    run_sql(&path, "INSERT INTO metadata_keys VALUES('note',0,'x')");
    assert!(database::open(&path).is_ok());
}

#[test]
fn optional_key_with_text_that_is_not_json_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    run_sql(
        &path,
        "INSERT INTO metadata_keys VALUES('note',0,'x'); INSERT INTO metadata VALUES('note','{');",
    );
    assert_eq!(open_error(&path), errors::index_file(&path));
}

// ---- integrity ----

#[test]
fn skill_without_a_digest_is_reported_as_selected_records() {
    let (_dir, path) = fixture();
    run_sql(&path, "DELETE FROM source_digests WHERE skill_id=1");
    assert_eq!(open_error(&path), errors::selected_records(&path));
}

#[test]
fn digest_without_a_skill_is_reported_as_selected_records() {
    let (_dir, path) = fixture();
    orphan_digest(&path);
    assert_eq!(open_error(&path), errors::selected_records(&path));
}

#[test]
fn skill_without_a_vector_is_reported_as_selected_records() {
    let (_dir, path) = fixture();
    run_sql(&path, "DELETE FROM skill_vectors WHERE skill_id=1");
    assert_eq!(open_error(&path), errors::selected_records(&path));
}

#[test]
fn vector_without_a_skill_is_reported_as_selected_records() {
    let (_dir, path) = fixture();
    connection(&path)
        .execute(
            "INSERT INTO skill_vectors(skill_id,embedding) VALUES(99,?1)",
            [vector_blob(&[0.0, 1.0])],
        )
        .unwrap();
    assert_eq!(open_error(&path), errors::selected_records(&path));
}

#[test]
fn skill_without_a_lexical_row_is_reported_as_selected_records() {
    let (_dir, path) = fixture();
    run_sql(&path, "DELETE FROM skill_fts WHERE rowid=1");
    assert_eq!(open_error(&path), errors::selected_records(&path));
}

#[test]
fn lexical_row_without_a_skill_is_reported_as_selected_records() {
    let (_dir, path) = fixture();
    run_sql(
        &path,
        "INSERT INTO skill_fts(rowid,description) VALUES(99,'Other')",
    );
    assert_eq!(open_error(&path), errors::selected_records(&path));
}

// ---- identity metadata and extension ----

#[test]
fn parameters_that_are_not_an_object_are_reported_as_index_file() {
    let (_dir, path) = fixture();
    set_metadata(&path, "embedding_parameters", "[]");
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn built_at_that_is_not_a_timestamp_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    set_metadata(&path, "built_at", "\"not a time\"");
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn built_at_that_is_not_text_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    set_metadata(&path, "built_at", "5");
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn skill_count_that_is_text_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    set_metadata(&path, "skill_count", "\"1\"");
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn negative_skill_count_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    set_metadata(&path, "skill_count", "-1");
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn skill_count_that_differs_from_the_rows_is_reported_as_selected_records() {
    let (_dir, path) = fixture();
    set_metadata(&path, "skill_count", "2");
    assert_eq!(open_error(&path), errors::selected_records(&path));
}

#[test]
fn extension_version_that_is_not_text_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    set_metadata(&path, "extension_version", "5");
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn extension_name_other_than_sqlite_vec_is_a_vector_version_error() {
    let (_dir, path) = fixture();
    set_metadata(&path, "extension_name", "\"other\"");
    assert_eq!(
        open_error(&path),
        errors::vector_version(&path, "0.1.9", "0.1.9")
    );
}

#[test]
fn extension_version_mismatch_is_a_vector_version_error() {
    let (_dir, path) = fixture();
    set_metadata(&path, "extension_version", "\"0.1.8\"");
    assert_eq!(
        open_error(&path),
        errors::vector_version(&path, "0.1.8", "0.1.9")
    );
}

#[test]
fn extension_version_with_a_v_prefix_is_compared_literally() {
    let (_dir, path) = fixture();
    set_metadata(&path, "extension_version", "\"v0.1.9\"");
    assert_eq!(
        open_error(&path),
        errors::vector_version(&path, "v0.1.9", "0.1.9")
    );
}

// ---- retrieval profile and parameters ----

#[test]
fn retrieval_profile_fields_are_checked_one_by_one() {
    let mut cases: Vec<(&str, Value)> = Vec::new();
    let mut zero = base_profile();
    zero["dimensions"] = json!(0);
    cases.push(("dimensions zero", zero));
    let mut missing_dimensions = base_profile();
    missing_dimensions
        .as_object_mut()
        .unwrap()
        .remove("dimensions");
    cases.push(("dimensions missing", missing_dimensions));
    let mut version = base_profile();
    version["version"] = json!(2);
    cases.push(("version two", version));
    let mut representation = base_profile();
    representation["representation"] = json!("dense_i8");
    cases.push(("representation", representation));
    let mut metric = base_profile();
    metric["metric"] = json!("dot");
    cases.push(("metric", metric));
    let mut aggregation = base_profile();
    aggregation["aggregation"] = json!("max");
    cases.push(("aggregation", aggregation));
    let mut tokenizer = base_profile();
    tokenizer["lexical_tokenizer"] = json!("porter");
    cases.push(("tokenizer", tokenizer));
    let mut profile_preprocessing = base_profile();
    profile_preprocessing["preprocessing_version"] = json!(1);
    cases.push(("profile preprocessing", profile_preprocessing));
    let mut extra_field = base_profile();
    extra_field["extra"] = json!(true);
    cases.push(("extra field", extra_field));
    let mut missing_field = base_profile();
    missing_field.as_object_mut().unwrap().remove("metric");
    cases.push(("missing field", missing_field));
    cases.push(("not an object", json!("text")));
    for (label, profile) in cases {
        let (_dir, path) = fixture();
        set_metadata(&path, "retrieval_profile", &profile.to_string());
        assert_eq!(open_error(&path), errors::index_file(&path), "{label}");
    }
}

#[test]
fn parameters_dimensions_that_differ_from_the_profile_are_reported_as_index_file() {
    let (_dir, path) = fixture();
    set_metadata(&path, "embedding_parameters", &identity(3).to_string());
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn parameters_preprocessing_version_other_than_two_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    let mut parameters = base_parameters();
    parameters["preprocessing_version"] = json!(1);
    set_metadata(&path, "embedding_parameters", &parameters.to_string());
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn parameters_with_an_unknown_key_fail_identity_validation() {
    let (_dir, path) = fixture();
    let mut parameters = base_parameters();
    parameters["bogus"] = json!(1);
    set_metadata(&path, "embedding_parameters", &parameters.to_string());
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn vector_column_with_other_dimensions_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    run_sql(
        &path,
        "DROP TABLE skill_vectors; CREATE VIRTUAL TABLE skill_vectors USING vec0(skill_id INTEGER PRIMARY KEY, embedding float[3] distance_metric=cosine);",
    );
    connection(&path)
        .execute(
            "INSERT INTO skill_vectors(skill_id,embedding) VALUES(1,?1)",
            [vector_blob(&[1.0, 0.0, 0.0])],
        )
        .unwrap();
    assert_eq!(open_error(&path), errors::index_file(&path));
}

// ---- skill records ----

#[test]
fn blank_skill_name_is_reported_as_selected_records() {
    let (_dir, path) = fixture();
    run_sql(&path, "UPDATE skills SET name='   '");
    assert_eq!(open_error(&path), errors::selected_records(&path));
}

#[test]
fn blank_skill_description_is_reported_as_selected_records() {
    let (_dir, path) = fixture();
    run_sql(
        &path,
        "UPDATE skills SET description='   '; UPDATE skill_fts SET description='   ' WHERE rowid=1;",
    );
    assert_eq!(open_error(&path), errors::selected_records(&path));
}

#[test]
fn vector_with_a_wrong_byte_length_cannot_be_stored() {
    let (_dir, path) = fixture();
    run_sql(&path, "DELETE FROM skill_vectors WHERE skill_id=1");
    let stored = connection(&path).execute(
        "INSERT INTO skill_vectors(skill_id,embedding) VALUES(1,?1)",
        [vector_blob(&[1.0, 0.0, 0.0])],
    );
    assert!(
        stored.is_err(),
        "sqlite-vec must refuse a vector of the wrong size"
    );
}

#[test]
fn relative_skill_file_is_reported_as_selected_records() {
    let (_dir, path) = fixture();
    run_sql(&path, "UPDATE skills SET file='relative/SKILL.md'");
    assert_eq!(open_error(&path), errors::selected_records(&path));
}

#[test]
fn malformed_digest_is_reported_as_selected_records() {
    let (_dir, path) = fixture();
    run_sql(&path, "UPDATE source_digests SET md5='xyz'");
    assert_eq!(open_error(&path), errors::selected_records(&path));
}

#[test]
fn nested_flag_other_than_zero_or_one_is_reported_as_selected_records() {
    let (_dir, path) = fixture();
    run_sql(&path, "UPDATE skills SET nested=2");
    assert_eq!(open_error(&path), errors::selected_records(&path));
}

#[test]
fn duplicate_flag_other_than_zero_or_one_is_reported_as_selected_records() {
    let (_dir, path) = fixture();
    run_sql(&path, "UPDATE skills SET duplicate=2");
    assert_eq!(open_error(&path), errors::selected_records(&path));
}

#[test]
fn invalid_agent_name_is_reported_as_selected_records() {
    let (_dir, path) = fixture();
    run_sql(&path, "UPDATE skills SET agent='Bad Name'");
    assert_eq!(open_error(&path), errors::selected_records(&path));
}

#[test]
fn stored_non_finite_embedding_is_reported_as_selected_records() {
    let (_dir, path) = fixture();
    run_sql(&path, "DELETE FROM skill_vectors WHERE skill_id=1");
    connection(&path)
        .execute(
            "INSERT INTO skill_vectors(skill_id,embedding) VALUES(1,?1)",
            [vector_blob(&[f32::NAN, 1.0])],
        )
        .unwrap();
    assert_eq!(open_error(&path), errors::selected_records(&path));
}

#[test]
fn zero_skill_id_is_reported_as_selected_records() {
    let (_dir, path) = fixture();
    run_sql(
        &path,
        &format!(
            "DELETE FROM skill_fts; DELETE FROM skill_vectors; DELETE FROM source_digests; UPDATE skills SET skill_id=0; INSERT INTO source_digests VALUES(0,'{DIGEST}'); INSERT INTO skill_fts(rowid,description) VALUES(0,'Fixture description');"
        ),
    );
    connection(&path)
        .execute(
            "INSERT INTO skill_vectors(skill_id,embedding) VALUES(0,?1)",
            [vector_blob(&[1.0, 0.0])],
        )
        .unwrap();
    assert_eq!(open_error(&path), errors::selected_records(&path));
}

#[test]
fn text_in_a_flag_column_is_reported_as_index_file() {
    let (_dir, path) = fixture();
    run_sql(&path, "UPDATE skills SET nested='x'");
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn lexical_row_that_differs_from_the_description_is_reported_as_selected_records() {
    let (_dir, path) = fixture();
    run_sql(
        &path,
        "UPDATE skill_fts SET description='other' WHERE rowid=1",
    );
    assert_eq!(open_error(&path), errors::selected_records(&path));
}

// ---- earlier check wins when two checks fail ----

#[test]
fn sidecar_file_is_reported_before_a_wrong_schema_version() {
    let (_dir, path) = fixture();
    run_sql(&path, "PRAGMA user_version=4");
    fs::write(with_suffix(&path, "-wal"), b"").unwrap();
    assert_eq!(open_error(&path), errors::recovery(&path));
}

#[test]
fn wrong_schema_version_is_reported_before_a_missing_table() {
    let (_dir, path) = fixture();
    run_sql(&path, "PRAGMA user_version=4; DROP TABLE skills;");
    assert_eq!(
        open_error(&path),
        errors::selected_database_schema(&path, 4)
    );
}

#[test]
fn dictionary_problem_is_reported_before_an_integrity_problem() {
    let (_dir, path) = fixture();
    orphan_digest(&path);
    run_sql(
        &path,
        "UPDATE metadata_keys SET mandatory=2 WHERE key='built_at'",
    );
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn missing_required_key_is_reported_before_an_integrity_problem() {
    let (_dir, path) = fixture();
    orphan_digest(&path);
    run_sql(
        &path,
        "DELETE FROM metadata_keys WHERE key='built_at'; DELETE FROM metadata WHERE key='built_at';",
    );
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn integrity_problem_is_reported_before_an_identity_problem() {
    let (_dir, path) = fixture();
    run_sql(&path, "DELETE FROM source_digests WHERE skill_id=1");
    set_metadata(&path, "embedding_parameters", "[]");
    assert_eq!(open_error(&path), errors::selected_records(&path));
}

#[test]
fn identity_problem_is_reported_before_an_extension_problem() {
    let (_dir, path) = fixture();
    set_metadata(&path, "embedding_parameters", "[]");
    set_metadata(&path, "extension_name", "\"other\"");
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn extension_version_type_is_reported_before_the_vector_version_check() {
    let (_dir, path) = fixture();
    set_metadata(&path, "extension_version", "5");
    set_metadata(&path, "extension_name", "\"other\"");
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn vector_version_problem_is_reported_before_a_profile_problem() {
    let (_dir, path) = fixture();
    set_metadata(&path, "extension_name", "\"other\"");
    let mut profile = base_profile();
    profile["dimensions"] = json!(0);
    set_metadata(&path, "retrieval_profile", &profile.to_string());
    assert_eq!(
        open_error(&path),
        errors::vector_version(&path, "0.1.9", "0.1.9")
    );
}

#[test]
fn profile_problem_is_reported_before_a_record_problem() {
    let (_dir, path) = fixture();
    run_sql(&path, "UPDATE skills SET name='   '");
    let mut profile = base_profile();
    profile["version"] = json!(2);
    set_metadata(&path, "retrieval_profile", &profile.to_string());
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn vector_table_problem_is_reported_before_a_record_problem() {
    let (_dir, path) = fixture();
    run_sql(
        &path,
        "DROP TABLE skill_vectors; CREATE VIRTUAL TABLE skill_vectors USING vec0(skill_id INTEGER PRIMARY KEY, embedding float[3] distance_metric=cosine);",
    );
    connection(&path)
        .execute(
            "INSERT INTO skill_vectors(skill_id,embedding) VALUES(1,?1)",
            [vector_blob(&[1.0, 0.0, 0.0])],
        )
        .unwrap();
    run_sql(&path, "UPDATE skills SET name='   '");
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn lexical_table_problem_is_reported_before_a_record_problem() {
    let (_dir, path) = fixture();
    run_sql(
        &path,
        "DROP TABLE skill_fts; CREATE VIRTUAL TABLE skill_fts USING fts5(description, tokenize='unicode61', prefix='2'); INSERT INTO skill_fts(rowid,description) VALUES(1,'Fixture description');",
    );
    run_sql(&path, "UPDATE skills SET name='   '");
    assert_eq!(open_error(&path), errors::index_file(&path));
}

#[test]
fn valid_database_with_base_profile_and_parameters_opens() {
    let (_dir, path) = fixture();
    assert!(database::open(&path).is_ok());
}
