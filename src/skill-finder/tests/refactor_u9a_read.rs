//! Pins every check of the strict snapshot reader `database::read` with exact error text.

use rusqlite::Connection;
use serde_json::json;
use skill_finder::indexing as skill_indexer;
use skill_indexer::database;
use skill_indexer::index::{Manifest, SkillRecord};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const FILE: &str = "D:/skills/demo/SKILL.md";
const MISSING_KEY: &str = "is missing required metadata or has an incompatible extension identity";
const DICTIONARY: &str = "contains an invalid metadata dictionary definition";
const UNDOCUMENTED: &str = "has undocumented values or invalid required metadata";
const PROFILE: &str = "uses an incompatible storage profile";
const COUNTS: &str = "has inconsistent skill, vector, or digest row counts";
const ORPHANS: &str = "contains orphan lexical, vector, or digest rows";
const ROW: &str = "contains an invalid skill name, description, or source path";
const LEXICAL: &str = "contains inconsistent lexical content or invalid vector data";
const IDENTITY: &str = "contains invalid build time or embedding identity";

fn manifest(description: Option<&str>) -> Manifest {
    Manifest {
        schema_version: 5,
        embedding_parameters: json!({"provider":"api","model":"embed-v1","endpoint":"https://example.test/v1/embeddings","dimensions":2,"preprocessing_version":2}),
        built_at: "2026-11-13T12:00:00Z".into(),
        skill_count: 1,
        skills_md5: String::new(),
        file_md5: BTreeMap::from([(FILE.to_owned(), "d41d8cd98f00b204e9800998ecf8427e".into())]),
        description: description.map(str::to_owned),
    }
}

fn records() -> Vec<SkillRecord> {
    vec![SkillRecord {
        name: "demo".into(),
        description: "A demo skill".into(),
        embedding_text: String::new(),
        file: FILE.to_owned(),
        embedding: vec![0.6, 0.8],
        nested: false,
        duplicate: false,
        agent: None,
    }]
}

/// Write a valid schema-5 snapshot named index.db in a fresh folder.
fn write_snapshot(description: Option<&str>) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("index.db");
    database::write(&path, &manifest(description), &records(), &BTreeMap::new()).unwrap();
    (dir, path)
}

fn expected(path: &Path, message: &str) -> String {
    format!(
        "SQLite index {} {message}. Rebuild the index with skill-finder rebuild.",
        path.display()
    )
}

fn read_error(path: &Path) -> String {
    match database::read(path) {
        Ok(_) => panic!("read should reject {}", path.display()),
        Err(error) => error,
    }
}

/// Damage a fresh snapshot with SQL, then assert the exact rejection text.
fn rejected<F: FnOnce(&Connection)>(description: Option<&str>, message: &str, mutate: F) {
    let (_dir, path) = write_snapshot(description);
    let connection = Connection::open(&path).unwrap();
    mutate(&connection);
    drop(connection);
    assert_eq!(read_error(&path), expected(&path, message));
}

/// Damage a fresh snapshot with SQL, then assert that the reader accepts it.
fn accepted<F: FnOnce(&Connection)>(mutate: F) {
    let (_dir, path) = write_snapshot(None);
    let connection = Connection::open(&path).unwrap();
    mutate(&connection);
    drop(connection);
    assert!(
        database::read(&path).is_ok(),
        "read should accept {}",
        path.display()
    );
}

fn sql(statement: &'static str) -> impl FnOnce(&Connection) {
    move |connection| connection.execute_batch(statement).unwrap()
}

fn patch_byte(path: &Path, offset: usize, value: u8) {
    let mut bytes = std::fs::read(path).unwrap();
    bytes[offset] = value;
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn read_reports_missing_file_as_not_existing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("missing.db");
    assert_eq!(
        read_error(&path),
        expected(&path, "does not exist or is not a file")
    );
}

#[test]
fn read_reports_a_directory_as_not_a_file() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        read_error(dir.path()),
        expected(dir.path(), "does not exist or is not a file")
    );
}

#[test]
fn read_rejects_each_sqlite_sidecar_file_next_to_the_snapshot() {
    for suffix in ["-wal", "-shm", "-journal"] {
        let (_dir, path) = write_snapshot(None);
        std::fs::write(path.with_file_name(format!("index.db{suffix}")), b"x").unwrap();
        assert_eq!(
            read_error(&path),
            expected(
                &path,
                "has a SQLite sidecar and is not a standalone snapshot"
            ),
            "sidecar {suffix}"
        );
    }
}

#[test]
fn read_reports_a_sidecar_before_a_bad_header() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("index.db");
    std::fs::write(&path, b"short").unwrap();
    std::fs::write(path.with_file_name("index.db-wal"), b"x").unwrap();
    assert_eq!(
        read_error(&path),
        expected(
            &path,
            "has a SQLite sidecar and is not a standalone snapshot"
        )
    );
}

#[test]
fn read_reports_a_file_shorter_than_a_header_as_not_rollback_journal() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("index.db");
    std::fs::write(&path, b"short").unwrap();
    assert_eq!(
        read_error(&path),
        expected(&path, "is not a standalone rollback-journal database")
    );
}

#[test]
fn read_reports_wal_file_format_read_version_as_not_rollback_journal() {
    let (_dir, path) = write_snapshot(None);
    patch_byte(&path, 18, 2);
    assert_eq!(
        read_error(&path),
        expected(&path, "is not a standalone rollback-journal database")
    );
}

#[test]
fn read_reports_wal_file_format_write_version_as_not_rollback_journal() {
    let (_dir, path) = write_snapshot(None);
    patch_byte(&path, 19, 2);
    assert_eq!(
        read_error(&path),
        expected(&path, "is not a standalone rollback-journal database")
    );
}

#[test]
fn read_reports_non_database_bytes_with_a_valid_header_as_not_a_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("index.db");
    let mut bytes = vec![0xFF_u8; 100];
    bytes[..16].copy_from_slice(b"SQLite format 3\0");
    bytes[16] = 0x10;
    bytes[17] = 0x00;
    bytes[18] = 1;
    bytes[19] = 1;
    std::fs::write(&path, bytes).unwrap();
    assert_eq!(read_error(&path), expected(&path, "file is not a database"));
}

#[test]
fn read_rejects_a_snapshot_whose_skill_index_page_is_damaged() {
    let (_dir, path) = write_snapshot(None);
    let connection = Connection::open(&path).unwrap();
    let page: i64 = connection
        .query_row(
            "SELECT rootpage FROM sqlite_master WHERE name='sqlite_autoindex_skills_1'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let page_size: i64 = connection
        .pragma_query_value(None, "page_size", |row| row.get(0))
        .unwrap();
    drop(connection);
    let offset = usize::try_from((page - 1) * page_size).unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[offset] = 0x00;
    std::fs::write(&path, bytes).unwrap();
    assert_eq!(
        read_error(&path),
        expected(&path, "failed SQLite structural integrity validation")
    );
}

#[test]
fn read_reports_schema_version_before_a_damaged_page() {
    let (_dir, path) = write_snapshot(None);
    let connection = Connection::open(&path).unwrap();
    connection.execute_batch("PRAGMA user_version=4").unwrap();
    let page: i64 = connection
        .query_row(
            "SELECT rootpage FROM sqlite_master WHERE name='sqlite_autoindex_skills_1'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    drop(connection);
    let offset = usize::try_from((page - 1) * 4096).unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[offset] = 0x00;
    std::fs::write(&path, bytes).unwrap();
    assert_eq!(
        read_error(&path),
        expected(
            &path,
            "uses schema version 4, but this writer needs version 5 (agent scopes)"
        )
    );
}

#[test]
fn read_accepts_a_local_identity_without_an_endpoint() {
    accepted(sql(
        "UPDATE metadata SET value=json_set(json_remove(value,'$.endpoint'),'$.provider','local') WHERE key='embedding_parameters'",
    ));
}

#[test]
fn read_accepts_a_cli_identity_without_an_endpoint() {
    accepted(sql(
        "UPDATE metadata SET value=json_set(json_remove(value,'$.endpoint'),'$.provider','cli') WHERE key='embedding_parameters'",
    ));
}

#[test]
fn read_rejects_an_endpoint_on_a_cli_identity() {
    rejected(
        None,
        IDENTITY,
        sql(
            "UPDATE metadata SET value=json_set(value,'$.provider','cli') WHERE key='embedding_parameters'",
        ),
    );
}

#[test]
fn read_rejects_a_snapshot_with_a_duplicate_metadata_key() {
    rejected(
        None,
        "contains duplicate metadata keys",
        sql(
            "PRAGMA foreign_keys=OFF; CREATE TABLE metadata_copy(key TEXT NOT NULL REFERENCES metadata_keys(key), value TEXT NOT NULL); INSERT INTO metadata_copy SELECT key,value FROM metadata; DROP TABLE metadata; ALTER TABLE metadata_copy RENAME TO metadata; INSERT INTO metadata VALUES('built_at','\"2026-11-13T12:00:00Z\"');",
        ),
    );
}

#[test]
fn read_rejects_a_skill_with_a_non_positive_id() {
    rejected(
        None,
        "contains a non-positive skill ID",
        sql(
            "PRAGMA foreign_keys=OFF; UPDATE skills SET skill_id=0; UPDATE source_digests SET skill_id=0; UPDATE skill_fts SET rowid=0; DELETE FROM skill_vectors WHERE skill_id=1; INSERT INTO skill_vectors(skill_id,embedding) VALUES(0,X'0000000000000000');",
        ),
    );
}

#[test]
fn read_rejects_a_non_finite_vector_value() {
    let mut blob = Vec::new();
    blob.extend_from_slice(&f32::NAN.to_le_bytes());
    blob.extend_from_slice(&f32::NAN.to_le_bytes());
    rejected(None, LEXICAL, |connection| {
        connection
            .execute(
                "UPDATE skill_vectors SET embedding=?1 WHERE skill_id=1",
                [blob],
            )
            .unwrap();
    });
}

#[test]
fn read_rejects_an_older_schema_and_names_the_rebuild_command() {
    rejected(
        None,
        "uses schema version 4, but this writer needs version 5 (agent scopes)",
        sql("PRAGMA user_version=4"),
    );
}

#[test]
fn read_rejects_a_newer_schema_version() {
    rejected(
        None,
        "uses schema version 6, but this writer needs version 5 (agent scopes)",
        sql("PRAGMA user_version=6"),
    );
}

#[test]
fn read_reports_schema_version_before_metadata_problems() {
    rejected(
        None,
        "uses schema version 4, but this writer needs version 5 (agent scopes)",
        |connection| {
            connection
                .execute_batch("PRAGMA user_version=4; DELETE FROM metadata WHERE key='built_at';")
                .unwrap();
        },
    );
}

#[test]
fn read_rejects_each_missing_mandatory_metadata_key() {
    for key in [
        "embedding_parameters",
        "built_at",
        "skill_count",
        "extension_name",
        "extension_version",
        "retrieval_profile",
    ] {
        rejected(None, MISSING_KEY, |connection| {
            connection
                .execute("DELETE FROM metadata WHERE key=?1", [key])
                .unwrap();
        });
    }
}

#[test]
fn read_rejects_an_unexpected_extension_name() {
    rejected(
        None,
        MISSING_KEY,
        sql("UPDATE metadata SET value='\"other-vec\"' WHERE key='extension_name'"),
    );
}

#[test]
fn read_rejects_an_unexpected_extension_version() {
    rejected(
        None,
        MISSING_KEY,
        sql("UPDATE metadata SET value='\"0.0.1\"' WHERE key='extension_version'"),
    );
}

#[test]
fn read_reports_invalid_json_metadata_with_the_parser_message() {
    let parser = serde_json::from_str::<serde_json::Value>("{").unwrap_err();
    rejected(
        None,
        &format!("has invalid JSON metadata: {parser}"),
        sql("UPDATE metadata SET value='{' WHERE key='built_at'"),
    );
}

#[test]
fn read_reports_invalid_json_before_a_missing_mandatory_key() {
    let parser = serde_json::from_str::<serde_json::Value>("{").unwrap_err();
    rejected(
        None,
        &format!("has invalid JSON metadata: {parser}"),
        |connection| {
            connection
            .execute_batch(
                "UPDATE metadata SET value='{' WHERE key='built_at'; DELETE FROM metadata WHERE key='extension_name';",
            )
            .unwrap();
        },
    );
}

#[test]
fn read_rejects_a_dictionary_entry_with_a_non_boolean_mandatory_flag() {
    rejected(
        None,
        DICTIONARY,
        sql(
            "PRAGMA ignore_check_constraints=ON; UPDATE metadata_keys SET mandatory=2 WHERE key='built_at'",
        ),
    );
}

#[test]
fn read_rejects_an_empty_dictionary_description() {
    rejected(
        None,
        DICTIONARY,
        sql("UPDATE metadata_keys SET description='  ' WHERE key='built_at'"),
    );
}

#[test]
fn read_reports_an_invalid_dictionary_row_before_an_unsupported_required_key() {
    rejected(
        None,
        DICTIONARY,
        sql(
            "PRAGMA ignore_check_constraints=ON; INSERT INTO metadata_keys VALUES('future_required',1,'  ')",
        ),
    );
}

#[test]
fn read_rejects_an_unsupported_required_dictionary_key() {
    rejected(
        None,
        "requires an unsupported metadata key",
        sql("INSERT INTO metadata_keys VALUES('future_required',1,'Future key')"),
    );
}

#[test]
fn read_accepts_an_unsupported_optional_dictionary_key() {
    accepted(sql(
        "INSERT INTO metadata_keys VALUES('future_optional',0,'Future optional key')",
    ));
}

#[test]
fn read_accepts_documented_optional_metadata() {
    accepted(|connection| {
        connection
            .execute_batch(
                "INSERT INTO metadata_keys VALUES('optional_note',0,'Optional diagnostic note'); INSERT INTO metadata VALUES('optional_note','\"kept\"');",
            )
            .unwrap();
    });
}

#[test]
fn read_rejects_undocumented_metadata_values() {
    rejected(
        None,
        UNDOCUMENTED,
        sql("PRAGMA foreign_keys=OFF; INSERT INTO metadata VALUES('undocumented','true')"),
    );
}

#[test]
fn read_rejects_a_required_key_whose_dictionary_flag_is_cleared() {
    rejected(
        None,
        UNDOCUMENTED,
        sql("UPDATE metadata_keys SET mandatory=0 WHERE key='embedding_parameters'"),
    );
}

#[test]
fn read_rejects_a_stored_value_whose_dictionary_entry_is_missing() {
    rejected(
        None,
        UNDOCUMENTED,
        sql("PRAGMA foreign_keys=OFF; DELETE FROM metadata_keys WHERE key='built_at'"),
    );
}

#[test]
fn read_rejects_a_non_string_index_description() {
    rejected(
        Some("demo repository"),
        "contains a non-string index description",
        sql("UPDATE metadata SET value='5' WHERE key='description'"),
    );
}

#[test]
fn read_reports_an_undocumented_description_before_a_non_string_one() {
    rejected(Some("demo repository"), UNDOCUMENTED, |connection| {
        connection
            .execute_batch(
                "PRAGMA foreign_keys=OFF; UPDATE metadata SET value='5' WHERE key='description'; DELETE FROM metadata_keys WHERE key='description';",
            )
            .unwrap();
    });
}

#[test]
fn read_accepts_a_string_index_description() {
    let (_dir, path) = write_snapshot(Some("demo repository"));
    let (manifest, _) = database::read(&path).unwrap();
    assert_eq!(manifest.description.as_deref(), Some("demo repository"));
}

#[test]
fn read_rejects_a_storage_profile_with_another_metric() {
    rejected(
        None,
        PROFILE,
        sql(
            "UPDATE metadata SET value=json_set(value,'$.metric','euclidean') WHERE key='retrieval_profile'",
        ),
    );
}

#[test]
fn read_rejects_a_storage_profile_with_zero_dimensions() {
    rejected(
        None,
        PROFILE,
        sql(
            "UPDATE metadata SET value=json_set(value,'$.dimensions',0) WHERE key='retrieval_profile'",
        ),
    );
}

#[test]
fn read_reports_a_storage_profile_before_a_missing_vector_table() {
    rejected(None, PROFILE, |connection| {
        connection
            .execute_batch(
                "UPDATE metadata SET value=json_set(value,'$.metric','euclidean') WHERE key='retrieval_profile'; DROP TABLE skill_vectors;",
            )
            .unwrap();
    });
}

#[test]
fn read_rejects_a_skills_table_with_an_extra_column() {
    rejected(
        None,
        "does not contain the required skills table with its nullable agent column",
        sql("ALTER TABLE skills ADD COLUMN extra TEXT"),
    );
}

#[test]
fn read_rejects_a_lexical_table_that_is_not_fts5_unicode61() {
    rejected(
        None,
        "does not contain the required FTS5 unicode61 table",
        sql("DROP TABLE skill_fts; CREATE TABLE skill_fts(description TEXT);"),
    );
}

#[test]
fn read_rejects_a_vector_table_that_is_not_vec0_cosine() {
    rejected(
        None,
        "does not contain the required cosine vec0 table",
        sql(
            "DROP TABLE skill_vectors; CREATE TABLE skill_vectors(skill_id INTEGER PRIMARY KEY, embedding BLOB);",
        ),
    );
}

#[test]
fn read_rejects_a_vector_table_with_wrong_dimensions() {
    rejected(
        None,
        "does not contain the required cosine vec0 table",
        sql(
            "DROP TABLE skill_vectors; CREATE VIRTUAL TABLE skill_vectors USING vec0(skill_id INTEGER PRIMARY KEY,embedding float[3] distance_metric=cosine);",
        ),
    );
}

#[test]
fn read_rejects_a_missing_vector_table_with_the_table_name() {
    rejected(
        None,
        "is missing table skill_vectors: Query returned no rows",
        sql("DROP TABLE skill_vectors"),
    );
}

#[test]
fn read_reports_the_skills_table_before_the_lexical_table() {
    rejected(
        None,
        "does not contain the required skills table with its nullable agent column",
        sql(
            "ALTER TABLE skills ADD COLUMN extra TEXT; DROP TABLE skill_fts; CREATE TABLE skill_fts(description TEXT);",
        ),
    );
}

#[test]
fn read_reports_the_lexical_table_before_the_vector_table() {
    rejected(
        None,
        "does not contain the required FTS5 unicode61 table",
        sql(
            "DROP TABLE skill_fts; CREATE TABLE skill_fts(description TEXT); DROP TABLE skill_vectors;",
        ),
    );
}

#[test]
fn read_reports_a_count_string_as_an_inconsistent_count() {
    rejected(
        None,
        COUNTS,
        sql("UPDATE metadata SET value='\"1\"' WHERE key='skill_count'"),
    );
}

#[test]
fn read_reports_a_metadata_count_that_differs_from_the_rows() {
    rejected(
        None,
        COUNTS,
        sql("UPDATE metadata SET value='2' WHERE key='skill_count'"),
    );
}

#[test]
fn read_reports_an_extra_skill_row_without_a_digest_as_a_count_mismatch() {
    rejected(
        None,
        COUNTS,
        sql(
            "INSERT INTO skills(skill_id,name,description,file,embedding_text,nested,duplicate,agent) VALUES(2,'other','Other skill','D:/skills/other/SKILL.md','',0,0,NULL)",
        ),
    );
}

#[test]
fn read_reports_a_skill_without_a_digest_as_a_count_mismatch() {
    rejected(None, COUNTS, sql("DELETE FROM source_digests"));
}

#[test]
fn read_reports_an_orphan_digest_row() {
    rejected(
        None,
        ORPHANS,
        sql(
            "PRAGMA foreign_keys=OFF; INSERT INTO source_digests VALUES(99,'d41d8cd98f00b204e9800998ecf8427e')",
        ),
    );
}

#[test]
fn read_reports_an_orphan_lexical_row() {
    rejected(
        None,
        ORPHANS,
        sql("INSERT INTO skill_fts(rowid,description) VALUES(99,'x')"),
    );
}

#[test]
fn read_reports_an_orphan_vector_row() {
    rejected(
        None,
        ORPHANS,
        sql("INSERT INTO skill_vectors(skill_id,embedding) VALUES(99,X'0000000000000000')"),
    );
}

#[test]
fn read_reports_flags_outside_zero_and_one_for_nested() {
    rejected(
        None,
        "contains non-boolean skill classification flags",
        sql("PRAGMA ignore_check_constraints=ON; UPDATE skills SET nested=2"),
    );
}

#[test]
fn read_reports_flags_outside_zero_and_one_for_duplicate() {
    rejected(
        None,
        "contains non-boolean skill classification flags",
        sql("PRAGMA ignore_check_constraints=ON; UPDATE skills SET duplicate=-1"),
    );
}

#[test]
fn read_rejects_each_invalid_agent_name() {
    for agent in ["Bad", "-leading", "under_score", ""] {
        rejected(None, "contains an invalid agent name", |connection| {
            connection
                .execute("UPDATE skills SET agent=?1", [agent])
                .unwrap();
        });
    }
}

#[test]
fn read_accepts_each_valid_agent_name() {
    for agent in ["a1-b", "9x", "codex"] {
        accepted(|connection| {
            connection
                .execute("UPDATE skills SET agent=?1", [agent])
                .unwrap();
        });
    }
}

#[test]
fn read_rejects_lexical_text_that_differs_from_the_skill_description() {
    rejected(
        None,
        LEXICAL,
        sql("UPDATE skill_fts SET description='other' WHERE rowid=1"),
    );
}

#[test]
fn read_rejects_a_blank_skill_name() {
    rejected(None, ROW, sql("UPDATE skills SET name='  '"));
}

#[test]
fn read_rejects_a_blank_description_in_both_tables() {
    rejected(
        None,
        ROW,
        sql("UPDATE skills SET description='  '; UPDATE skill_fts SET description='  '"),
    );
}

#[test]
fn read_reports_a_skill_description_that_differs_from_lexical_text_before_blank_text() {
    rejected(None, LEXICAL, sql("UPDATE skills SET description='  '"));
}

#[test]
fn read_rejects_each_invalid_skill_source_path() {
    for path in [
        r"D:\bad\SKILL.md",
        "D:/skills/demo/README.md",
        "relative/SKILL.md",
        "D:/skills//SKILL.md",
        "D:/skills/./demo/SKILL.md",
        "D:/skills/../bad/SKILL.md",
        "1:/x/SKILL.md",
        "D:x/SKILL.md",
        "D:xdemo/SKILL.md",
        r"D:\skills/demo/SKILL.md",
        r"D:/skills\demo/SKILL.md",
    ] {
        rejected(None, ROW, |connection| {
            connection
                .execute("UPDATE skills SET file=?1", [path])
                .unwrap();
        });
    }
}

#[test]
fn read_accepts_each_valid_skill_source_path_spelling() {
    for path in ["/unix/demo/SKILL.md", "d:/x/SKILL.md", "D:/SKILL.md"] {
        accepted(|connection| {
            connection
                .execute("UPDATE skills SET file=?1", [path])
                .unwrap();
        });
    }
}

#[test]
fn read_rejects_a_source_digest_that_is_not_32_characters() {
    rejected(
        None,
        "contains an invalid source digest",
        sql("UPDATE source_digests SET md5='xyz'"),
    );
}

#[test]
fn read_rejects_a_source_digest_with_non_hex_characters() {
    rejected(
        None,
        "contains an invalid source digest",
        sql("UPDATE source_digests SET md5='gggggggggggggggggggggggggggggggg'"),
    );
}

#[test]
fn read_rejects_hex_source_digests_of_the_wrong_length() {
    for digest in [
        "d41d8cd98f00b204e9800998ecf8427",
        "d41d8cd98f00b204e9800998ecf8427e0",
    ] {
        rejected(None, "contains an invalid source digest", |connection| {
            connection
                .execute("UPDATE source_digests SET md5=?1", [digest])
                .unwrap();
        });
    }
}

#[test]
fn read_rejects_a_string_skill_count_even_without_any_skills() {
    rejected(
        None,
        COUNTS,
        sql(
            "PRAGMA foreign_keys=OFF; DELETE FROM source_digests; DELETE FROM skill_fts; DELETE FROM skill_vectors; DELETE FROM skills; UPDATE metadata SET value='\"0\"' WHERE key='skill_count';",
        ),
    );
}

#[test]
fn read_accepts_an_uppercase_hex_source_digest() {
    accepted(sql(
        "UPDATE source_digests SET md5='D41D8CD98F00B204E9800998ECF8427E'",
    ));
}

#[test]
fn read_reports_an_invalid_skill_row_before_a_count_mismatch() {
    rejected(
        None,
        ROW,
        sql("UPDATE skills SET name='  '; UPDATE metadata SET value='2' WHERE key='skill_count'"),
    );
}

#[test]
fn read_reports_an_invalid_skill_row_before_an_orphan_lexical_row() {
    rejected(
        None,
        ROW,
        sql("UPDATE skills SET name='  '; INSERT INTO skill_fts(rowid,description) VALUES(99,'x')"),
    );
}

#[test]
fn read_reports_a_bad_skill_count_string_as_counts_before_orphans() {
    rejected(
        None,
        COUNTS,
        sql(
            "UPDATE metadata SET value='\"1\"' WHERE key='skill_count'; INSERT INTO skill_fts(rowid,description) VALUES(99,'x')",
        ),
    );
}

#[test]
fn read_rejects_an_unsupported_provider_identity() {
    rejected(
        None,
        IDENTITY,
        sql(
            "UPDATE metadata SET value=json_set(value,'$.provider','mystery') WHERE key='embedding_parameters'",
        ),
    );
}

#[test]
fn read_rejects_unknown_identity_fields() {
    rejected(
        None,
        IDENTITY,
        sql(
            "UPDATE metadata SET value=json_set(value,'$.unexpected','value') WHERE key='embedding_parameters'",
        ),
    );
}

#[test]
fn read_rejects_an_api_identity_without_an_endpoint() {
    rejected(
        None,
        IDENTITY,
        sql(
            "UPDATE metadata SET value=json_remove(value,'$.endpoint') WHERE key='embedding_parameters'",
        ),
    );
}

#[test]
fn read_rejects_an_endpoint_on_a_local_identity() {
    rejected(
        None,
        IDENTITY,
        sql(
            "UPDATE metadata SET value=json_set(value,'$.provider','local') WHERE key='embedding_parameters'",
        ),
    );
}

#[test]
fn read_rejects_a_non_utc_build_time() {
    rejected(
        None,
        IDENTITY,
        sql("UPDATE metadata SET value='\"2026-11-13T13:00:00+01:00\"' WHERE key='built_at'"),
    );
}

#[test]
fn read_rejects_a_build_time_that_is_not_rfc3339() {
    rejected(
        None,
        IDENTITY,
        sql("UPDATE metadata SET value='\"yesterday\"' WHERE key='built_at'"),
    );
}

#[test]
fn read_rejects_a_build_time_that_is_not_a_string() {
    rejected(
        None,
        IDENTITY,
        sql("UPDATE metadata SET value='5' WHERE key='built_at'"),
    );
}

#[test]
fn read_rejects_a_preprocessing_version_other_than_two() {
    rejected(
        None,
        IDENTITY,
        sql(
            "UPDATE metadata SET value=json_set(value,'$.preprocessing_version',1) WHERE key='embedding_parameters'",
        ),
    );
}

#[test]
fn read_rejects_an_identity_dimension_that_differs_from_the_vectors() {
    rejected(
        None,
        IDENTITY,
        sql(
            "UPDATE metadata SET value=json_set(value,'$.dimensions',3) WHERE key='embedding_parameters'",
        ),
    );
}

#[test]
fn read_accepts_an_identity_without_a_dimension_field() {
    accepted(sql(
        "UPDATE metadata SET value=json_remove(value,'$.dimensions') WHERE key='embedding_parameters'",
    ));
}

#[test]
fn read_reports_a_dictionary_problem_before_a_bad_build_time() {
    rejected(
        None,
        DICTIONARY,
        sql(
            "UPDATE metadata SET value='\"yesterday\"' WHERE key='built_at'; UPDATE metadata_keys SET description='  ' WHERE key='built_at'",
        ),
    );
}

#[test]
fn read_reports_a_dictionary_problem_before_a_storage_profile_problem() {
    rejected(
        None,
        DICTIONARY,
        sql(
            "UPDATE metadata_keys SET description='  ' WHERE key='built_at'; UPDATE metadata SET value=json_set(value,'$.metric','euclidean') WHERE key='retrieval_profile'",
        ),
    );
}

#[test]
fn read_reports_a_metadata_problem_before_a_table_problem() {
    rejected(
        None,
        MISSING_KEY,
        sql("DELETE FROM metadata WHERE key='extension_name'; DROP TABLE skill_vectors"),
    );
}

#[test]
fn read_round_trips_a_snapshot_with_description_and_agent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("index.db");
    let mut manifest = manifest(Some("demo repository"));
    let mut records = records();
    records[0].agent = Some("codex".into());
    manifest.description = Some("demo repository".into());
    database::write(&path, &manifest, &records, &BTreeMap::new()).unwrap();
    let (read_manifest, read_records) = database::read(&path).unwrap();
    assert_eq!(
        read_manifest.description.as_deref(),
        Some("demo repository")
    );
    assert_eq!(read_records[0].agent.as_deref(), Some("codex"));
}
