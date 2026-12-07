use skill_finder::indexing as skill_indexer;

use rusqlite::Connection;
use serde_json::json;
use skill_indexer::database;
use skill_indexer::index::{Manifest, SkillRecord};
use std::collections::BTreeMap;

fn sample() -> (Manifest, Vec<SkillRecord>) {
    let file = "D:/skills/demo/SKILL.md".to_owned();
    (
        Manifest {
            schema_version: 1,
            embedding_parameters: json!({"model":"embed-v1","dimensions":2,"preprocessing_version":2}),
            built_at: "2026-11-13T12:00:00Z".into(),
            skill_count: 1,
            description: None,
        },
        vec![SkillRecord {
            name: "demo".into(),
            description: "A demo skill".into(),
            embedding_text: String::new(),
            file,
            embedding: vec![0.6, 0.8],
            nested: false,
            duplicate: false,
            agent: None,
        }],
    )
}

fn mutate_snapshot<F>(mutate: F) -> Result<(), String>
where
    F: FnOnce(&Connection),
{
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("index.db");
    let (manifest, records) = sample();
    database::write(&path, &manifest, &records, &BTreeMap::new()).unwrap();
    let connection = Connection::open(&path).unwrap();
    mutate(&connection);
    drop(connection);
    database::read(&path).map(|_| ())
}

#[test]
fn read_rejects_an_empty_identity_model() {
    // A recorded identity needs a nonempty model identifier.
    assert!(mutate_snapshot(|connection| {
        connection.execute("UPDATE metadata SET value=json_set(value,'$.model','') WHERE key='embedding_parameters'", []).unwrap();
    }).is_err());
}

#[test]
fn read_rejects_identity_preprocessing_mismatch() {
    // The dense profile and immutable embedding identity must agree.
    assert!(mutate_snapshot(|connection| {
        connection.execute("UPDATE metadata SET value=json_set(value,'$.preprocessing_version',1) WHERE key='embedding_parameters'", []).unwrap();
    }).is_err());
}

#[test]
fn read_rejects_unknown_identity_fields() {
    // Embedding identity is a closed contract with no executable extension keys.
    assert!(mutate_snapshot(|connection| {
        connection.execute("UPDATE metadata SET value=json_set(value,'$.unexpected','value') WHERE key='embedding_parameters'", []).unwrap();
    }).is_err());
}

#[test]
fn read_rejects_identity_dimension_mismatch() {
    // The recorded dimensions must agree with the stored vector dimension.
    assert!(mutate_snapshot(|connection| {
        connection.execute("UPDATE metadata SET value=json_set(value,'$.dimensions',3) WHERE key='embedding_parameters'", []).unwrap();
    }).is_err());
}

#[test]
fn read_rejects_undocumented_metadata_keys() {
    // Every metadata value must have a documented dictionary definition.
    assert!(
        mutate_snapshot(|connection| {
            connection
                .execute_batch("PRAGMA foreign_keys=OFF;")
                .unwrap();
            connection
                .execute("INSERT INTO metadata VALUES('undocumented','true')", [])
                .unwrap();
        })
        .is_err()
    );
}

#[test]
fn read_accepts_optional_documented_metadata() {
    // Documented optional metadata can be retained without changing reader behavior.
    assert!(
        mutate_snapshot(|connection| {
            connection
            .execute(
                "INSERT INTO metadata_keys VALUES('optional_note',0,'Optional diagnostic note')",
                [],
            )
            .unwrap();
            connection
                .execute(
                    "INSERT INTO metadata VALUES('optional_note','\"kept\"')",
                    [],
                )
                .unwrap();
        })
        .is_ok()
    );
}

#[test]
fn read_rejects_empty_dictionary_description() {
    // Every dictionary key needs a nonempty documentation string.
    assert!(
        mutate_snapshot(|connection| {
            connection
                .execute(
                    "UPDATE metadata_keys SET description='  ' WHERE key='embedding_parameters'",
                    [],
                )
                .unwrap();
        })
        .is_err()
    );
}

#[test]
fn read_rejects_non_boolean_skill_flags() {
    // SQLite classification fields must be encoded as exactly zero or one.
    assert!(
        mutate_snapshot(|connection| {
            connection
                .execute_batch("PRAGMA ignore_check_constraints=ON;")
                .unwrap();
            connection
                .execute("UPDATE skills SET nested=2", [])
                .unwrap();
        })
        .is_err()
    );
}

#[test]
fn read_rejects_backslash_skill_paths() {
    // Published skill paths use absolute forward-slash spelling on every platform.
    assert!(
        mutate_snapshot(|connection| {
            connection
                .execute("UPDATE skills SET file=?1", [r"D:\bad\SKILL.md"])
                .unwrap();
        })
        .is_err()
    );
}

#[test]
fn read_rejects_dot_segments_in_skill_paths() {
    // Absolute source paths cannot escape their normalized directory spelling.
    assert!(
        mutate_snapshot(|connection| {
            connection
                .execute("UPDATE skills SET file=?1", ["D:/skills/../bad/SKILL.md"])
                .unwrap();
        })
        .is_err()
    );
}

#[test]
fn read_rejects_empty_skill_text_fields() {
    // Names and frontmatter descriptions remain required even when embedding text is empty.
    assert!(
        mutate_snapshot(|connection| {
            connection
                .execute("UPDATE skills SET description='  '", [])
                .unwrap();
        })
        .is_err()
    );
}

#[test]
fn read_rejects_non_utc_build_times() {
    // Build timestamps must express UTC, not merely parse as RFC3339.
    assert!(
        mutate_snapshot(|connection| {
            connection
            .execute(
                "UPDATE metadata SET value='\"2026-11-13T13:00:00+01:00\"' WHERE key='built_at'",
                [],
            )
            .unwrap();
        })
        .is_err()
    );
}

#[test]
fn read_rejects_invalid_mandatory_dictionary_entries() {
    // Required values are checked independently of mutable dictionary flags.
    assert!(
        mutate_snapshot(|connection| {
            connection
                .execute(
                    "UPDATE metadata_keys SET mandatory=0 WHERE key='embedding_parameters'",
                    [],
                )
                .unwrap();
        })
        .is_err()
    );
}

#[test]
fn read_rejects_unknown_required_dictionary_keys() {
    // Readers cannot accept required keys they do not understand.
    assert!(
        mutate_snapshot(|connection| {
            connection
                .execute(
                    "INSERT INTO metadata_keys VALUES('future_required',1,'Future key')",
                    [],
                )
                .unwrap();
        })
        .is_err()
    );
}

#[test]
fn read_rejects_non_virtual_vector_table() {
    // A regular table cannot substitute for sqlite-vec vec0.
    assert!(mutate_snapshot(|connection| {
        connection.execute_batch("DROP TABLE skill_vectors; CREATE TABLE skill_vectors(skill_id INTEGER PRIMARY KEY, embedding BLOB);").unwrap();
    }).is_err());
}

#[test]
fn read_rejects_wrong_vector_table_dimensions() {
    // vec0 dimensions must match the resolved retrieval profile.
    assert!(mutate_snapshot(|connection| {
        connection.execute_batch("DROP TABLE skill_vectors; CREATE VIRTUAL TABLE skill_vectors USING vec0(skill_id INTEGER PRIMARY KEY,embedding float[3] distance_metric=cosine);").unwrap();
    }).is_err());
}

#[test]
fn read_rejects_missing_vector_row_for_skill() {
    // Every skill row must have a matching dense vector row.
    let error = mutate_snapshot(|connection| {
        connection.execute("DELETE FROM skill_vectors", []).unwrap();
    })
    .unwrap_err();
    assert!(
        error.contains("has inconsistent skill or vector row counts"),
        "{error}"
    );
}

#[test]
fn read_rejects_orphan_vector_row() {
    // Orphan vector rows without a corresponding skill row are rejected.
    let bytes: Vec<u8> = [0.6_f32, 0.8_f32]
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    let error = mutate_snapshot(|connection| {
        connection
            .execute(
                "INSERT INTO skill_vectors(skill_id,embedding) VALUES(99,?1)",
                [bytes],
            )
            .unwrap();
    })
    .unwrap_err();
    assert!(error.contains("contains orphan vector rows"), "{error}");
}

#[test]
fn write_stores_schema_version_one_with_dense_only_profile() {
    // Published schema-1 snapshots set user_version=1, omit FTS, and store a 6-key dense profile.
    assert_eq!(skill_indexer::index::SCHEMA_VERSION, 1);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("index.db");
    let (manifest, records) = sample();
    database::write(&path, &manifest, &records, &BTreeMap::new()).unwrap();
    let connection = Connection::open(&path).unwrap();
    let user_version: u32 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(user_version, 1);
    let fts_objects: i64 = connection
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE lower(name) LIKE '%fts%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(fts_objects, 0);
    let raw_profile: String = connection
        .query_row(
            "SELECT value FROM metadata WHERE key='retrieval_profile'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let profile: serde_json::Value = serde_json::from_str(&raw_profile).unwrap();
    let object = profile.as_object().unwrap();
    assert_eq!(object.len(), 6);
    assert!(!object.contains_key("lexical_tokenizer"));
    assert_eq!(
        profile,
        json!({
            "version": 1,
            "representation": "dense_f32",
            "dimensions": 2,
            "metric": "cosine",
            "aggregation": "single_vector",
            "preprocessing_version": 2
        })
    );
}

#[test]
fn write_round_trips_manifest_and_records() {
    // A copied SQLite snapshot must retain all logical data and dense vectors.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("index.db");
    let (manifest, records) = sample();
    database::write(&path, &manifest, &records, &BTreeMap::new()).unwrap();
    let (actual_manifest, actual_records) = database::read(&path).unwrap();
    assert_eq!(manifest, actual_manifest);
    assert_eq!(records, actual_records);
}

#[test]
fn write_preserves_existing_skill_ids() {
    // Existing file identities keep their database-local IDs between builds.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("index.db");
    let (manifest, records) = sample();
    let prior = BTreeMap::from([(records[0].file.clone(), 41)]);
    database::write(&path, &manifest, &records, &prior).unwrap();
    assert_eq!(database::skill_ids(&path).unwrap()[&records[0].file], 41);
}

#[test]
fn read_does_not_create_a_missing_database() {
    // Finder-style reads must fail without creating a selected path.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("missing.db");
    assert!(database::read(&path).is_err());
    assert!(!path.exists());
}
