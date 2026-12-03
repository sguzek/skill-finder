//! Pins every decision, error text and stored row of the snapshot writer `database::write`.

use rusqlite::{Connection, types::ValueRef};
use serde_json::json;
use skill_finder::indexing as skill_indexer;
use skill_indexer::database;
use skill_indexer::index::{Manifest, SkillRecord};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const FILE: &str = "D:/skills/demo/SKILL.md";
const OTHER: &str = "D:/skills/tools/nested/SKILL.md";
const MD5: &str = "d41d8cd98f00b204e9800998ecf8427e";
const OTHER_MD5: &str = "0cc175b9c0f1b6a831c399e269772661";

const EXPECTED: &str = r#"master index sqlite_autoindex_metadata_1 NULL
master index sqlite_autoindex_metadata_keys_1 NULL
master index sqlite_autoindex_skill_vectors_info_1 NULL
master index sqlite_autoindex_skill_vectors_vector_chunks00_1 NULL
master index sqlite_autoindex_skills_1 NULL
master table metadata CREATE TABLE metadata(key TEXT PRIMARY KEY REFERENCES metadata_keys(key),value TEXT NOT NULL)
master table metadata_keys CREATE TABLE metadata_keys(key TEXT PRIMARY KEY,mandatory INTEGER NOT NULL CHECK(mandatory IN (0,1)),description TEXT NOT NULL)
master table skill_fts CREATE VIRTUAL TABLE skill_fts USING fts5(description,tokenize='unicode61')
master table skill_fts_config CREATE TABLE 'skill_fts_config'(k PRIMARY KEY, v) WITHOUT ROWID
master table skill_fts_content CREATE TABLE 'skill_fts_content'(id INTEGER PRIMARY KEY, c0)
master table skill_fts_data CREATE TABLE 'skill_fts_data'(id INTEGER PRIMARY KEY, block BLOB)
master table skill_fts_docsize CREATE TABLE 'skill_fts_docsize'(id INTEGER PRIMARY KEY, sz BLOB)
master table skill_fts_idx CREATE TABLE 'skill_fts_idx'(segid, term, pgno, PRIMARY KEY(segid, term)) WITHOUT ROWID
master table skill_vectors CREATE VIRTUAL TABLE skill_vectors USING vec0(skill_id INTEGER PRIMARY KEY,embedding float[2] distance_metric=cosine)
master table skill_vectors_chunks CREATE TABLE "skill_vectors_chunks"(chunk_id INTEGER PRIMARY KEY AUTOINCREMENT,size INTEGER NOT NULL,validity BLOB NOT NULL,rowids BLOB NOT NULL)
master table skill_vectors_info CREATE TABLE "skill_vectors_info" (key text primary key, value any)
master table skill_vectors_rowids CREATE TABLE "skill_vectors_rowids"(rowid INTEGER PRIMARY KEY AUTOINCREMENT,id,chunk_id INTEGER,chunk_offset INTEGER)
master table skill_vectors_vector_chunks00 CREATE TABLE "skill_vectors_vector_chunks00"(rowid PRIMARY KEY,vectors BLOB NOT NULL)
master table skills CREATE TABLE skills(skill_id INTEGER PRIMARY KEY,name TEXT NOT NULL,description TEXT NOT NULL,file TEXT NOT NULL UNIQUE,embedding_text TEXT NOT NULL,nested INTEGER NOT NULL CHECK(nested IN (0,1)),duplicate INTEGER NOT NULL CHECK(duplicate IN (0,1)),agent TEXT)
master table source_digests CREATE TABLE source_digests(skill_id INTEGER PRIMARY KEY REFERENCES skills(skill_id),md5 TEXT NOT NULL)
master table sqlite_sequence CREATE TABLE sqlite_sequence(name,seq)
row metadata: embedding_parameters | {"dimensions":2,"endpoint":"https://example.test/v1/embeddings","model":"embed-v1","preprocessing_version":2,"provider":"api"}
row metadata: built_at | "2026-11-13T12:00:00Z"
row metadata: skill_count | 2
row metadata: extension_name | "sqlite-vec"
row metadata: extension_version | "0.1.9"
row metadata: retrieval_profile | {"aggregation":"single_vector","dimensions":2,"lexical_tokenizer":"unicode61","metric":"cosine","preprocessing_version":2,"representation":"dense_f32","version":1}
row metadata: description | "Demo repository"
row metadata_keys: embedding_parameters | 1 | Embedding identity used to build this snapshot
row metadata_keys: built_at | 1 | Snapshot build time in RFC3339 UTC
row metadata_keys: skill_count | 1 | Number of skill records
row metadata_keys: extension_name | 1 | Required SQLite vector extension
row metadata_keys: extension_version | 1 | Pinned SQLite vector extension version
row metadata_keys: retrieval_profile | 1 | Resolved dense retrieval and lexical profile
row metadata_keys: description | 0 | Human description of the indexed skill repository
row skill_fts: Nested tool
row skill_fts: A demo skill
row skill_fts_config: version | 4
row skill_fts_content: 9 | Nested tool
row skill_fts_content: 10 | A demo skill
row skill_fts_data: 1 | 0205
row skill_fts_data: 10 | 000000000102020002010101020101
row skill_fts_data: 137438953473 | blob(32)
row skill_fts_data: 274877906945 | blob(26)
row skill_fts_docsize: 9 | 02
row skill_fts_docsize: 10 | 03
row skill_fts_idx: 1 |  | 2
row skill_fts_idx: 2 |  | 2
row skill_vectors: 10 | 9a99193fcdcc4c3f
row skill_vectors: 9 | cdcccc3dcdcc4c3e
row skill_vectors_chunks: 1 | 1024 | blob(128) | blob(8192)
row skill_vectors_info: CREATE_VERSION | v0.1.9
row skill_vectors_info: CREATE_VERSION_MAJOR | 0
row skill_vectors_info: CREATE_VERSION_MINOR | 1
row skill_vectors_info: CREATE_VERSION_PATCH | 9
row skill_vectors_rowids: 9 | NULL | 1 | 1
row skill_vectors_rowids: 10 | NULL | 1 | 0
row skill_vectors_vector_chunks00: 1 | blob(8192)
row skills: 9 | tool | Nested tool | D:/skills/tools/nested/SKILL.md | tool text | 1 | 1 | codex
row skills: 10 | demo | A demo skill | D:/skills/demo/SKILL.md |  | 0 | 0 | NULL
row source_digests: 9 | 0cc175b9c0f1b6a831c399e269772661
row source_digests: 10 | d41d8cd98f00b204e9800998ecf8427e
row sqlite_sequence: skill_vectors_rowids | 10
row sqlite_sequence: skill_vectors_chunks | 1"#;

fn manifest() -> Manifest {
    Manifest {
        schema_version: 5,
        embedding_parameters: json!({"provider":"api","model":"embed-v1","endpoint":"https://example.test/v1/embeddings","dimensions":2,"preprocessing_version":2}),
        built_at: "2026-11-13T12:00:00Z".into(),
        skill_count: 1,
        skills_md5: String::new(),
        file_md5: BTreeMap::from([(FILE.to_owned(), MD5.into())]),
        description: None,
    }
}

fn record(file: &str, embedding: Vec<f32>) -> SkillRecord {
    SkillRecord {
        name: "demo".into(),
        description: "A demo skill".into(),
        embedding_text: String::new(),
        file: file.to_owned(),
        embedding,
        nested: false,
        duplicate: false,
        agent: None,
    }
}

fn records() -> Vec<SkillRecord> {
    vec![record(FILE, vec![0.6, 0.8])]
}

fn temp_path() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("index.db");
    (dir, path)
}

fn expected(path: &Path, message: &str) -> String {
    format!(
        "SQLite index {} {message}. Rebuild the index with skill-finder rebuild.",
        path.display()
    )
}

fn write_error(
    path: &Path,
    manifest: &Manifest,
    records: &[SkillRecord],
    prior: &BTreeMap<String, i64>,
) -> String {
    match database::write(path, manifest, records, prior) {
        Ok(()) => panic!("write should reject {}", path.display()),
        Err(error) => error,
    }
}

fn count_rows(path: &Path, sql: &str) -> i64 {
    Connection::open(path)
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

fn vector_message() -> &'static str {
    "contains empty, non-finite, or inconsistent vectors"
}

#[test]
fn write_rejects_a_manifest_whose_schema_version_is_not_five() {
    // The first input check compares the schema version before anything is created.
    let (_dir, path) = temp_path();
    let mut manifest = manifest();
    manifest.schema_version = 4;
    assert_eq!(
        write_error(&path, &manifest, &records(), &BTreeMap::new()),
        expected(&path, "has inconsistent schema version or skill count")
    );
}

#[test]
fn write_rejects_a_manifest_whose_skill_count_differs_from_the_records() {
    // The second half of the first input check compares the skill count.
    let (_dir, path) = temp_path();
    let mut manifest = manifest();
    manifest.skill_count = 2;
    assert_eq!(
        write_error(&path, &manifest, &records(), &BTreeMap::new()),
        expected(&path, "has inconsistent schema version or skill count")
    );
}

#[test]
fn write_rejects_an_empty_record_list() {
    // With no records there is no vector dimension, so the vector check fails.
    let (_dir, path) = temp_path();
    let mut manifest = manifest();
    manifest.skill_count = 0;
    manifest.file_md5.clear();
    assert_eq!(
        write_error(&path, &manifest, &[], &BTreeMap::new()),
        expected(&path, vector_message())
    );
}

#[test]
fn write_rejects_a_zero_length_vector() {
    // A vector with no dimensions is not a storable embedding.
    let (_dir, path) = temp_path();
    assert_eq!(
        write_error(
            &path,
            &manifest(),
            &[record(FILE, Vec::new())],
            &BTreeMap::new()
        ),
        expected(&path, vector_message())
    );
}

#[test]
fn write_rejects_a_vector_with_a_value_that_is_not_finite() {
    // Every stored value must be a finite number.
    let (_dir, path) = temp_path();
    assert_eq!(
        write_error(
            &path,
            &manifest(),
            &[record(FILE, vec![f32::NAN, 0.8])],
            &BTreeMap::new()
        ),
        expected(&path, vector_message())
    );
}

#[test]
fn write_rejects_vectors_of_different_lengths() {
    // All vectors of one index must have the same dimension.
    let (_dir, path) = temp_path();
    let mut manifest = manifest();
    manifest.skill_count = 2;
    manifest.file_md5.insert(OTHER.to_owned(), OTHER_MD5.into());
    let records = vec![
        record(FILE, vec![0.6, 0.8]),
        record(OTHER, vec![0.1, 0.2, 0.3]),
    ];
    assert_eq!(
        write_error(&path, &manifest, &records, &BTreeMap::new()),
        expected(&path, vector_message())
    );
}

#[test]
fn write_rejects_a_digest_for_a_path_that_is_not_a_record() {
    // The digest map must have exactly one entry per record.
    let (_dir, path) = temp_path();
    let mut manifest = manifest();
    manifest.file_md5.insert(OTHER.to_owned(), OTHER_MD5.into());
    assert_eq!(
        write_error(&path, &manifest, &records(), &BTreeMap::new()),
        expected(&path, "has source digests that do not match its skills")
    );
}

#[test]
fn write_rejects_a_record_without_its_own_digest() {
    // Every record path must have a digest, even when the count matches.
    let (_dir, path) = temp_path();
    let mut manifest = manifest();
    manifest.file_md5 = BTreeMap::from([(OTHER.to_owned(), OTHER_MD5.into())]);
    assert_eq!(
        write_error(&path, &manifest, &records(), &BTreeMap::new()),
        expected(&path, "has source digests that do not match its skills")
    );
}

#[test]
fn write_rejects_a_prior_skill_id_that_is_zero_or_negative() {
    // A stable skill ID must be a positive number.
    let zero = BTreeMap::from([(FILE.to_owned(), 0)]);
    let negative = BTreeMap::from([(FILE.to_owned(), -3)]);
    let (_dir, zero_path) = temp_path();
    let (_other_dir, negative_path) = temp_path();
    assert_eq!(
        write_error(&zero_path, &manifest(), &records(), &zero),
        expected(&zero_path, "contains duplicate or invalid stable skill IDs")
    );
    assert_eq!(
        write_error(&negative_path, &manifest(), &records(), &negative),
        expected(
            &negative_path,
            "contains duplicate or invalid stable skill IDs"
        )
    );
}

#[test]
fn write_rejects_two_skills_that_share_one_prior_skill_id() {
    // Each stable skill ID may be used by only one skill.
    let (_dir, path) = temp_path();
    let mut manifest = manifest();
    manifest.skill_count = 2;
    manifest.file_md5.insert(OTHER.to_owned(), OTHER_MD5.into());
    let records = vec![record(FILE, vec![0.6, 0.8]), record(OTHER, vec![0.1, 0.2])];
    let prior = BTreeMap::from([(FILE.to_owned(), 4), (OTHER.to_owned(), 4)]);
    assert_eq!(
        write_error(&path, &manifest, &records, &prior),
        expected(&path, "contains duplicate or invalid stable skill IDs")
    );
}

#[test]
fn write_keeps_the_prior_skill_id_of_a_known_skill() {
    // A skill that existed before keeps the ID it had.
    let (_dir, path) = temp_path();
    let prior = BTreeMap::from([(FILE.to_owned(), 7)]);
    database::write(&path, &manifest(), &records(), &prior).unwrap();
    assert_eq!(
        database::skill_ids(&path).unwrap(),
        BTreeMap::from([(FILE.to_owned(), 7)])
    );
}

#[test]
fn write_gives_a_new_skill_the_id_after_the_highest_prior_id() {
    // A new skill gets the highest prior ID plus one, even when that prior skill is gone.
    let (_dir, path) = temp_path();
    let prior = BTreeMap::from([(OTHER.to_owned(), 7)]);
    database::write(&path, &manifest(), &records(), &prior).unwrap();
    assert_eq!(
        database::skill_ids(&path).unwrap(),
        BTreeMap::from([(FILE.to_owned(), 8)])
    );
}

#[test]
fn write_rejects_a_duplicate_source_path_and_commits_no_skill() {
    // A failed insert stops the write, and the transaction leaves no skill row behind.
    let (_dir, path) = temp_path();
    let mut manifest = manifest();
    manifest.skill_count = 2;
    manifest.file_md5.insert(OTHER.to_owned(), OTHER_MD5.into());
    let records = vec![record(FILE, vec![0.6, 0.8]), record(FILE, vec![0.1, 0.2])];
    assert_eq!(
        write_error(&path, &manifest, &records, &BTreeMap::new()),
        expected(
            &path,
            "skill insertion failed: UNIQUE constraint failed: skills.file"
        )
    );
    assert_eq!(count_rows(&path, "SELECT count(*) FROM skills"), 0);
    assert_eq!(count_rows(&path, "SELECT count(*) FROM metadata"), 0);
}

#[test]
fn write_reports_a_failed_schema_creation_when_a_table_already_exists() {
    // A file that already holds a metadata table cannot receive the schema.
    let (_dir, path) = temp_path();
    Connection::open(&path)
        .unwrap()
        .execute_batch("CREATE TABLE metadata(x INTEGER);")
        .unwrap();
    let error = write_error(&path, &manifest(), &records(), &BTreeMap::new());
    assert!(error.starts_with(&format!(
        "SQLite index {} schema creation failed: table metadata already exists",
        path.display()
    )));
}

#[test]
fn write_reports_a_path_in_a_missing_folder_as_not_created() {
    // The writer cannot create a file in a folder that does not exist.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("missing").join("index.db");
    assert_eq!(
        write_error(&path, &manifest(), &records(), &BTreeMap::new()),
        format!(
            "SQLite index {} could not be created: unable to open database file: {}. Rebuild the index with skill-finder rebuild.",
            path.display(),
            path.display()
        )
    );
}

#[test]
fn write_rejects_a_build_time_that_the_final_read_refuses() {
    // The snapshot is read back at the end, so the reader's build-time rule also applies.
    let (_dir, path) = temp_path();
    let mut manifest = manifest();
    manifest.built_at = "yesterday".into();
    assert_eq!(
        write_error(&path, &manifest, &records(), &BTreeMap::new()),
        expected(&path, "contains invalid build time or embedding identity")
    );
}

#[test]
fn write_stores_no_description_entries_when_the_manifest_has_no_description() {
    // Without a description, neither the dictionary nor the values hold a description key.
    let (_dir, path) = temp_path();
    database::write(&path, &manifest(), &records(), &BTreeMap::new()).unwrap();
    assert_eq!(
        count_rows(
            &path,
            "SELECT count(*) FROM metadata_keys WHERE key='description'"
        ),
        0
    );
    assert_eq!(
        count_rows(
            &path,
            "SELECT count(*) FROM metadata WHERE key='description'"
        ),
        0
    );
}

/// Two skills, one with a description and one nested agent skill, with one prior ID.
fn two_skill_snapshot() -> (Manifest, Vec<SkillRecord>, BTreeMap<String, i64>) {
    let mut manifest = manifest();
    manifest.skill_count = 2;
    manifest.description = Some("Demo repository".into());
    manifest.file_md5.insert(OTHER.to_owned(), OTHER_MD5.into());
    let second = SkillRecord {
        name: "tool".into(),
        description: "Nested tool".into(),
        embedding_text: "tool text".into(),
        file: OTHER.to_owned(),
        embedding: vec![0.1, 0.2],
        nested: true,
        duplicate: true,
        agent: Some("codex".into()),
    };
    let prior = BTreeMap::from([(OTHER.to_owned(), 9)]);
    (manifest, vec![record(FILE, vec![0.6, 0.8]), second], prior)
}

fn cell_text(value: ValueRef<'_>) -> String {
    match value {
        ValueRef::Null => "NULL".to_owned(),
        ValueRef::Integer(number) => number.to_string(),
        ValueRef::Real(number) => number.to_string(),
        ValueRef::Text(text) => String::from_utf8_lossy(text).into_owned(),
        ValueRef::Blob(bytes) if bytes.len() <= 16 => {
            bytes.iter().map(|byte| format!("{byte:02x}")).collect()
        }
        ValueRef::Blob(bytes) => format!("blob({})", bytes.len()),
    }
}

fn table_rows(connection: &Connection, name: &str) -> Vec<String> {
    let mut statement = connection
        .prepare(&format!("SELECT * FROM \"{name}\""))
        .unwrap();
    let columns = statement.column_count();
    let mut rows = statement.query([]).unwrap();
    let mut lines = Vec::new();
    while let Some(row) = rows.next().unwrap() {
        let cells: Vec<String> = (0..columns)
            .map(|index| cell_text(row.get_ref(index).unwrap()))
            .collect();
        lines.push(format!("row {name}: {}", cells.join(" | ")));
    }
    lines
}

/// List every schema object, then every row of every table, in a fixed order.
fn dump(connection: &Connection) -> Vec<String> {
    let mut statement = connection
        .prepare("SELECT type,name,sql FROM sqlite_master ORDER BY type,name")
        .unwrap();
    let objects: Vec<(String, String, Option<String>)> = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let mut lines: Vec<String> = objects
        .iter()
        .map(|(kind, name, sql)| {
            format!("master {kind} {name} {}", sql.as_deref().unwrap_or("NULL"))
        })
        .collect();
    for (kind, name, _) in &objects {
        if kind == "table" {
            lines.extend(table_rows(connection, name));
        }
    }
    lines
}

#[test]
fn write_stores_exactly_the_expected_schema_and_rows() {
    // Any change to the stored SQL, the dictionary, the metadata or the rows is detected here.
    let (_dir, path) = temp_path();
    let (manifest, records, prior) = two_skill_snapshot();
    database::write(&path, &manifest, &records, &prior).unwrap();
    let actual = dump(&Connection::open(&path).unwrap()).join("\n");
    assert_eq!(actual, EXPECTED);
}
