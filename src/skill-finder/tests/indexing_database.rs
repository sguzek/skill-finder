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
            schema_version: 5,
            embedding_parameters: json!({"provider":"api","model":"embed-v1","endpoint":"https://example.test/v1/embeddings","dimensions":2,"preprocessing_version":2}),
            built_at: "2026-11-13T12:00:00Z".into(),
            skill_count: 1,
            skills_md5: String::new(),
            file_md5: BTreeMap::from([(file.clone(), "d41d8cd98f00b204e9800998ecf8427e".into())]),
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
fn read_rejects_unsupported_embedding_identity() {
    // Provider identity must be independently supported by the reader.
    assert!(mutate_snapshot(|connection| {
        connection.execute("UPDATE metadata SET value=json_set(value,'$.provider','mystery') WHERE key='embedding_parameters'", []).unwrap();
    }).is_err());
}

#[test]
fn read_rejects_wrong_identity_preprocessing_version() {
    // The dense profile and immutable embedding identity must use preprocessing v2.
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
fn read_rejects_api_identity_without_endpoint() {
    // API identities require the endpoint actually used for indexing.
    assert!(mutate_snapshot(|connection| {
        connection.execute("UPDATE metadata SET value=json_remove(value,'$.endpoint') WHERE key='embedding_parameters'", []).unwrap();
    }).is_err());
}

#[test]
fn read_rejects_endpoint_for_local_identity() {
    // Local identities omit provider endpoints from their stable identity.
    assert!(mutate_snapshot(|connection| {
        connection.execute("UPDATE metadata SET value=json_set(value,'$.provider','local') WHERE key='embedding_parameters'", []).unwrap();
    }).is_err());
}

#[test]
fn read_rejects_identity_dimension_mismatch() {
    // Optional identity dimensions must agree with the stored vector dimension.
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
fn read_rejects_non_fts_lexical_table() {
    // A regular table cannot substitute for the configured FTS5 tokenizer.
    assert!(mutate_snapshot(|connection| {
        connection.execute_batch("DROP TABLE skill_fts; CREATE TABLE skill_fts(rowid INTEGER PRIMARY KEY, description TEXT);").unwrap();
    }).is_err());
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
