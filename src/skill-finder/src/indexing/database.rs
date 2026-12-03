//! SQLite snapshot serialization and validation for the indexer.

use crate::indexing::index::{self, Manifest, SkillRecord};
use rusqlite::{Connection, OpenFlags, params};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

const EXTENSION_VERSION: &str = "0.1.9";
const SCHEMA_VERSION: u32 = 5;
const MANDATORY: [&str; 6] = [
    "embedding_parameters",
    "built_at",
    "skill_count",
    "extension_name",
    "extension_version",
    "retrieval_profile",
];

fn register_extension() {
    use rusqlite::ffi::sqlite3_auto_extension;
    unsafe {
        sqlite3_auto_extension(Some(std::mem::transmute::<
            *const (),
            unsafe extern "C" fn(
                *mut rusqlite::ffi::sqlite3,
                *mut *mut i8,
                *const rusqlite::ffi::sqlite3_api_routines,
            ) -> i32,
        >(sqlite_vec::sqlite3_vec_init as *const ())))
    };
}

fn fail(path: &Path, message: &str) -> String {
    format!(
        "SQLite index {} {message}. Rebuild the index with skill-finder rebuild.",
        path.display()
    )
}

fn profile(dimensions: usize) -> Value {
    json!({"version":1,"representation":"dense_f32","dimensions":dimensions,"metric":"cosine","aggregation":"single_vector","lexical_tokenizer":"unicode61","preprocessing_version":2})
}

fn vector_bytes(vector: &[f32]) -> Vec<u8> {
    vector
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

/// Descriptions of the mandatory metadata keys, in the order they are stored.
const MANDATORY_DESCRIPTIONS: [(&str, &str); 6] = [
    (
        "embedding_parameters",
        "Embedding identity used to build this snapshot",
    ),
    ("built_at", "Snapshot build time in RFC3339 UTC"),
    ("skill_count", "Number of skill records"),
    ("extension_name", "Required SQLite vector extension"),
    (
        "extension_version",
        "Pinned SQLite vector extension version",
    ),
    (
        "retrieval_profile",
        "Resolved dense retrieval and lexical profile",
    ),
];

/// Create a complete schema-5 SQLite snapshot at the caller's working path.
pub fn write(
    path: &Path,
    manifest: &Manifest,
    records: &[SkillRecord],
    prior_ids: &BTreeMap<String, i64>,
) -> Result<(), String> {
    register_extension();
    let dimensions = check_input(path, manifest, records)?;
    let connection = open_writer(path)?;
    create_schema(&connection, path, dimensions)?;
    let tx = begin_transaction(&connection, path)?;
    insert_skills(&tx, path, manifest, records, prior_ids)?;
    insert_dictionary(&tx, path, manifest)?;
    insert_metadata(&tx, path, manifest, records.len(), dimensions)?;
    set_user_version(&tx, path)?;
    commit_transaction(tx, path)?;
    close_writer(connection, path)?;
    read(path).map(|_| ())
}

/// Check the manifest, the vectors and the digests, in that order, before any file is created.
fn check_input(path: &Path, manifest: &Manifest, records: &[SkillRecord]) -> Result<usize, String> {
    check_manifest_counts(path, manifest, records)?;
    let dimensions = check_vectors(path, records)?;
    check_digests(path, manifest, records)?;
    Ok(dimensions)
}

/// Reject a manifest whose schema version or skill count does not match the records.
fn check_manifest_counts(
    path: &Path,
    manifest: &Manifest,
    records: &[SkillRecord],
) -> Result<(), String> {
    if manifest.schema_version != SCHEMA_VERSION || manifest.skill_count != records.len() {
        return Err(fail(path, "has inconsistent schema version or skill count"));
    }
    Ok(())
}

/// Reject an empty or inconsistent vector set; return the shared vector dimension.
fn check_vectors(path: &Path, records: &[SkillRecord]) -> Result<usize, String> {
    let dimensions = records.first().map_or(0, |record| record.embedding.len());
    if dimensions == 0
        || !records
            .iter()
            .all(|record| vector_is_valid(record, dimensions))
    {
        return Err(fail(
            path,
            "contains empty, non-finite, or inconsistent vectors",
        ));
    }
    Ok(dimensions)
}

/// Report whether a vector has the shared dimension and only finite values.
fn vector_is_valid(record: &SkillRecord, dimensions: usize) -> bool {
    record.embedding.len() == dimensions && record.embedding.iter().all(|value| value.is_finite())
}

/// Reject a digest map that does not hold exactly one digest for each record path.
fn check_digests(path: &Path, manifest: &Manifest, records: &[SkillRecord]) -> Result<(), String> {
    if manifest.file_md5.len() != records.len()
        || records
            .iter()
            .any(|record| !manifest.file_md5.contains_key(&record.file))
    {
        return Err(fail(
            path,
            "has source digests that do not match its skills",
        ));
    }
    Ok(())
}

/// Create the SQLite file and switch it to the rollback journal mode.
fn open_writer(path: &Path) -> Result<Connection, String> {
    let connection = Connection::open(path)
        .map_err(|error| fail(path, &format!("could not be created: {error}")))?;
    connection
        .query_row("PRAGMA journal_mode=DELETE", [], |_| Ok(()))
        .map_err(|error| {
            fail(
                path,
                &format!("could not set rollback journal mode: {error}"),
            )
        })?;
    Ok(connection)
}

/// Create the fixed tables and the vector table sized to the embedding dimension.
fn create_schema(connection: &Connection, path: &Path, dimensions: usize) -> Result<(), String> {
    connection.execute_batch("PRAGMA foreign_keys=ON;
        CREATE TABLE metadata(key TEXT PRIMARY KEY REFERENCES metadata_keys(key),value TEXT NOT NULL);
        CREATE TABLE metadata_keys(key TEXT PRIMARY KEY,mandatory INTEGER NOT NULL CHECK(mandatory IN (0,1)),description TEXT NOT NULL);
        CREATE TABLE skills(skill_id INTEGER PRIMARY KEY,name TEXT NOT NULL,description TEXT NOT NULL,file TEXT NOT NULL UNIQUE,embedding_text TEXT NOT NULL,nested INTEGER NOT NULL CHECK(nested IN (0,1)),duplicate INTEGER NOT NULL CHECK(duplicate IN (0,1)),agent TEXT);
        CREATE TABLE source_digests(skill_id INTEGER PRIMARY KEY REFERENCES skills(skill_id),md5 TEXT NOT NULL);
        CREATE VIRTUAL TABLE skill_fts USING fts5(description,tokenize='unicode61');")
        .and_then(|_| connection.execute_batch(&format!("CREATE VIRTUAL TABLE skill_vectors USING vec0(skill_id INTEGER PRIMARY KEY,embedding float[{dimensions}] distance_metric=cosine);")))
        .map_err(|error| fail(path, &format!("schema creation failed: {error}")))
}

/// Start the one transaction that holds every row of the snapshot.
fn begin_transaction<'a>(
    connection: &'a Connection,
    path: &Path,
) -> Result<rusqlite::Transaction<'a>, String> {
    connection
        .unchecked_transaction()
        .map_err(|error| fail(path, &format!("transaction failed: {error}")))
}

/// Insert every record with its stable ID, digest, vector and full-text row.
fn insert_skills(
    tx: &Connection,
    path: &Path,
    manifest: &Manifest,
    records: &[SkillRecord],
    prior_ids: &BTreeMap<String, i64>,
) -> Result<(), String> {
    let mut used = HashSet::new();
    let mut next_id = first_new_id(prior_ids);
    for record in records {
        let id = stable_id(prior_ids, &record.file, &mut next_id);
        claim_id(&mut used, id, path)?;
        insert_skill(tx, path, id, record)?;
        insert_digest(tx, path, id, &manifest.file_md5[&record.file])?;
        insert_vector(tx, path, id, &record.embedding)?;
        insert_lexical(tx, path, id, &record.description)?;
    }
    Ok(())
}

/// Return the first ID for a new skill: the highest prior ID plus one.
fn first_new_id(prior_ids: &BTreeMap<String, i64>) -> i64 {
    prior_ids
        .values()
        .copied()
        .max()
        .unwrap_or(0)
        .saturating_add(1)
}

/// Return the prior ID of a known skill, or take the next new ID and advance the counter.
fn stable_id(prior_ids: &BTreeMap<String, i64>, file: &str, next_id: &mut i64) -> i64 {
    if let Some(id) = prior_ids.get(file) {
        return *id;
    }
    let id = *next_id;
    *next_id = next_id.saturating_add(1);
    id
}

/// Reserve a stable ID; reject zero, a negative value or an ID that is already used.
fn claim_id(used: &mut HashSet<i64>, id: i64, path: &Path) -> Result<(), String> {
    if id <= 0 || !used.insert(id) {
        return Err(fail(path, "contains duplicate or invalid stable skill IDs"));
    }
    Ok(())
}

/// Insert one skill row.
fn insert_skill(tx: &Connection, path: &Path, id: i64, record: &SkillRecord) -> Result<(), String> {
    tx.execute(
        "INSERT INTO skills(skill_id,name,description,file,embedding_text,nested,duplicate,agent) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![
            id,
            record.name,
            record.description,
            record.file,
            record.embedding_text,
            record.nested,
            record.duplicate,
            record.agent
        ],
    )
    .map_err(|error| fail(path, &format!("skill insertion failed: {error}")))?;
    Ok(())
}

/// Insert the source digest of one skill.
fn insert_digest(tx: &Connection, path: &Path, id: i64, md5: &str) -> Result<(), String> {
    tx.execute("INSERT INTO source_digests VALUES(?1,?2)", params![id, md5])
        .map_err(|error| fail(path, &format!("digest insertion failed: {error}")))?;
    Ok(())
}

/// Insert the vector of one skill.
fn insert_vector(tx: &Connection, path: &Path, id: i64, embedding: &[f32]) -> Result<(), String> {
    tx.execute(
        "INSERT INTO skill_vectors(skill_id,embedding) VALUES(?1,?2)",
        params![id, vector_bytes(embedding)],
    )
    .map_err(|error| fail(path, &format!("vector insertion failed: {error}")))?;
    Ok(())
}

/// Insert the full-text row of one skill.
fn insert_lexical(tx: &Connection, path: &Path, id: i64, description: &str) -> Result<(), String> {
    tx.execute(
        "INSERT INTO skill_fts(rowid,description) VALUES(?1,?2)",
        params![id, description],
    )
    .map_err(|error| fail(path, &format!("lexical insertion failed: {error}")))?;
    Ok(())
}

/// Insert the dictionary rows: the mandatory keys, then the optional description key.
fn insert_dictionary(tx: &Connection, path: &Path, manifest: &Manifest) -> Result<(), String> {
    insert_mandatory_keys(tx, path)?;
    insert_description_key(tx, path, manifest)
}

/// Insert the dictionary rows of the mandatory metadata keys.
fn insert_mandatory_keys(tx: &Connection, path: &Path) -> Result<(), String> {
    for (key, description) in MANDATORY_DESCRIPTIONS {
        tx.execute(
            "INSERT INTO metadata_keys VALUES(?1,1,?2)",
            params![key, description],
        )
        .map_err(|error| fail(path, &error.to_string()))?;
    }
    Ok(())
}

/// Insert the optional description dictionary row when the manifest has a description.
fn insert_description_key(tx: &Connection, path: &Path, manifest: &Manifest) -> Result<(), String> {
    if manifest.description.is_none() {
        return Ok(());
    }
    tx.execute(
        "INSERT INTO metadata_keys VALUES('description',0,'Human description of the indexed skill repository')",
        [],
    )
    .map_err(|error| fail(path, &error.to_string()))?;
    Ok(())
}

/// Insert the metadata rows, then the optional description value.
fn insert_metadata(
    tx: &Connection,
    path: &Path,
    manifest: &Manifest,
    count: usize,
    dimensions: usize,
) -> Result<(), String> {
    for (key, value) in metadata_entries(manifest, count, dimensions) {
        tx.execute(
            "INSERT INTO metadata VALUES(?1,?2)",
            params![key, value.to_string()],
        )
        .map_err(|error| fail(path, &error.to_string()))?;
    }
    insert_description_value(tx, path, manifest)
}

/// Build the fixed metadata rows in the order they are stored.
fn metadata_entries(
    manifest: &Manifest,
    count: usize,
    dimensions: usize,
) -> [(&'static str, Value); 6] {
    [
        (
            "embedding_parameters",
            manifest.embedding_parameters.clone(),
        ),
        ("built_at", json!(manifest.built_at)),
        ("skill_count", json!(count)),
        ("extension_name", json!("sqlite-vec")),
        ("extension_version", json!(EXTENSION_VERSION)),
        ("retrieval_profile", profile(dimensions)),
    ]
}

/// Insert the description metadata value as a JSON string, when the manifest has one.
fn insert_description_value(
    tx: &Connection,
    path: &Path,
    manifest: &Manifest,
) -> Result<(), String> {
    if let Some(description) = &manifest.description {
        tx.execute(
            "INSERT INTO metadata VALUES('description',?1)",
            [json!(description).to_string()],
        )
        .map_err(|error| fail(path, &error.to_string()))?;
    }
    Ok(())
}

/// Record the schema version in the database header.
fn set_user_version(tx: &Connection, path: &Path) -> Result<(), String> {
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)
        .map_err(|error| fail(path, &error.to_string()))
}

/// Commit the transaction so that every row becomes visible at once.
fn commit_transaction(tx: rusqlite::Transaction<'_>, path: &Path) -> Result<(), String> {
    tx.commit()
        .map_err(|error| fail(path, &format!("commit failed: {error}")))
}

/// Close the writer connection and report an error if SQLite cannot close it.
fn close_writer(connection: Connection, path: &Path) -> Result<(), String> {
    connection.close().map_err(|(_, error)| {
        fail(
            path,
            &format!("writer connection could not be closed: {error}"),
        )
    })
}

/// Read and validate a self-contained schema-5 SQLite snapshot.
pub fn read(path: &Path) -> Result<(Manifest, Vec<SkillRecord>), String> {
    register_extension();
    check_snapshot_file(path)?;
    let connection = open_snapshot(path)?;
    check_schema_version(&connection, path)?;
    check_extension_version(&connection, path)?;
    check_integrity(&connection, path)?;
    let values = read_metadata(&connection, path)?;
    check_metadata_identity(&values, path)?;
    validate_dictionary(&connection, &values, path)?;
    check_description_type(&values, path)?;
    let dimensions = storage_dimensions(&values);
    check_storage_profile(&values, dimensions, path)?;
    validate_tables(&connection, path, dimensions)?;
    let count = values["skill_count"].as_u64().unwrap_or(u64::MAX) as usize;
    let (records, digests) = read_records(&connection, path, dimensions)?;
    let skill_count = count_rows(&connection, "skills", path)?;
    check_skill_counts(records.len(), digests.len(), skill_count, count, path)?;
    check_orphan_counts(&connection, path, count)?;
    let manifest = build_manifest(&values, digests, count);
    check_db_metadata(&manifest, &records, dimensions, path)?;
    Ok((manifest, records))
}

/// Reject a path that is not a regular file, has a sidecar, or has a bad header.
fn check_snapshot_file(path: &Path) -> Result<(), String> {
    check_is_file(path)?;
    check_no_sidecars(path)?;
    check_header(path)
}

/// Reject a path that is not an existing regular file.
fn check_is_file(path: &Path) -> Result<(), String> {
    if path.is_file() {
        return Ok(());
    }
    Err(fail(path, "does not exist or is not a file"))
}

/// Reject a snapshot that has a SQLite -wal, -shm or -journal sidecar file.
fn check_no_sidecars(path: &Path) -> Result<(), String> {
    for suffix in ["-wal", "-shm", "-journal"] {
        if sidecar_exists(path, suffix) {
            return Err(fail(
                path,
                "has a SQLite sidecar and is not a standalone snapshot",
            ));
        }
    }
    Ok(())
}

/// Report whether the snapshot folder holds the named sidecar file.
fn sidecar_exists(path: &Path, suffix: &str) -> bool {
    path.with_file_name(format!(
        "{}{}",
        path.file_name().unwrap_or_default().to_string_lossy(),
        suffix
    ))
    .exists()
}

/// Reject a file whose header does not mark a standalone rollback-journal database.
fn check_header(path: &Path) -> Result<(), String> {
    let header = std::fs::read(path).map_err(|error| fail(path, &error.to_string()))?;
    if header.len() < 20 || header[18] != 1 || header[19] != 1 {
        return Err(fail(path, "is not a standalone rollback-journal database"));
    }
    Ok(())
}

/// Open the snapshot read-only and start a consistent read transaction.
fn open_snapshot(path: &Path) -> Result<Connection, String> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|error| fail(path, &format!("could not be opened read-only: {error}")))?;
    connection
        .execute_batch("BEGIN DEFERRED")
        .map_err(|error| fail(path, &format!("could not start a consistent read: {error}")))?;
    Ok(connection)
}

/// Reject a snapshot whose user_version is not the current schema version.
fn check_schema_version(connection: &Connection, path: &Path) -> Result<(), String> {
    let version: u32 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|error| fail(path, &error.to_string()))?;
    if version == SCHEMA_VERSION {
        return Ok(());
    }
    Err(fail(
        path,
        &format!(
            "uses schema version {version}, but this writer needs version {SCHEMA_VERSION} (agent scopes)"
        ),
    ))
}

/// Reject a snapshot built with another sqlite-vec version.
fn check_extension_version(connection: &Connection, path: &Path) -> Result<(), String> {
    let extension: String = connection
        .query_row("SELECT vec_version()", [], |row| row.get(0))
        .map_err(|error| fail(path, &format!("sqlite-vec is unavailable: {error}")))?;
    if extension.trim_start_matches('v') != EXTENSION_VERSION {
        return Err(fail(path, "uses an incompatible sqlite-vec version"));
    }
    Ok(())
}

/// Reject a snapshot that fails SQLite's structural integrity check.
fn check_integrity(connection: &Connection, path: &Path) -> Result<(), String> {
    let integrity: String = connection
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|error| fail(path, &error.to_string()))?;
    if integrity != "ok" {
        return Err(fail(path, "failed SQLite structural integrity validation"));
    }
    Ok(())
}

/// Read every metadata row, rejecting duplicate keys and invalid JSON values.
fn read_metadata(connection: &Connection, path: &Path) -> Result<BTreeMap<String, Value>, String> {
    let mut values = BTreeMap::<String, Value>::new();
    let mut statement = connection
        .prepare("SELECT key,value FROM metadata")
        .map_err(|error| fail(path, &error.to_string()))?;
    for row in statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|error| fail(path, &error.to_string()))?
    {
        let (key, value) = row.map_err(|error| fail(path, &error.to_string()))?;
        if values.contains_key(&key) {
            return Err(fail(path, "contains duplicate metadata keys"));
        }
        values.insert(
            key,
            serde_json::from_str(&value)
                .map_err(|error| fail(path, &format!("has invalid JSON metadata: {error}")))?,
        );
    }
    Ok(values)
}

/// Check that every mandatory key exists and the extension identity matches.
fn check_metadata_identity(values: &BTreeMap<String, Value>, path: &Path) -> Result<(), String> {
    if MANDATORY.iter().any(|key| !values.contains_key(*key))
        || values["extension_name"] != "sqlite-vec"
        || values["extension_version"] != EXTENSION_VERSION
    {
        return Err(fail(
            path,
            "is missing required metadata or has an incompatible extension identity",
        ));
    }
    Ok(())
}

/// Reject a non-string index description.
fn check_description_type(values: &BTreeMap<String, Value>, path: &Path) -> Result<(), String> {
    if values
        .get("description")
        .is_some_and(|description| !description.is_string())
    {
        return Err(fail(path, "contains a non-string index description"));
    }
    Ok(())
}

/// Read the vector dimension recorded in the retrieval profile; zero when absent.
fn storage_dimensions(values: &BTreeMap<String, Value>) -> usize {
    values["retrieval_profile"]["dimensions"]
        .as_u64()
        .unwrap_or(0) as usize
}

/// Reject a storage profile that is empty or differs from the expected profile.
fn check_storage_profile(
    values: &BTreeMap<String, Value>,
    dimensions: usize,
    path: &Path,
) -> Result<(), String> {
    if dimensions == 0 || values["retrieval_profile"] != profile(dimensions) {
        return Err(fail(path, "uses an incompatible storage profile"));
    }
    Ok(())
}

/// One skill row as read from SQLite, before validation.
struct RawSkill {
    skill_id: i64,
    record: SkillRecord,
    nested: i64,
    duplicate: i64,
    digest: String,
    lexical: String,
}

/// Read and validate every skill row; return the records and their digests keyed by file.
fn read_records(
    connection: &Connection,
    path: &Path,
    dimensions: usize,
) -> Result<(Vec<SkillRecord>, BTreeMap<String, String>), String> {
    let mut records = Vec::new();
    let mut digests = BTreeMap::new();
    let mut statement = connection.prepare("SELECT s.skill_id,s.name,s.description,s.file,s.embedding_text,s.nested,s.duplicate,d.md5,v.embedding,f.description,s.agent FROM skills s JOIN source_digests d USING(skill_id) JOIN skill_vectors v USING(skill_id) JOIN skill_fts f ON f.rowid=s.skill_id ORDER BY s.file").map_err(|error| fail(path, &error.to_string()))?;
    let rows = statement
        .query_map([], raw_skill)
        .map_err(|error| fail(path, &error.to_string()))?;
    for row in rows {
        let raw = row.map_err(|error| fail(path, &error.to_string()))?;
        check_raw_skill(&raw, dimensions, path)?;
        let (digest, record) = into_record(raw);
        digests.insert(record.file.clone(), digest);
        records.push(record);
    }
    Ok((records, digests))
}

/// Map one skill row, reading the columns in the order the reader always used.
fn raw_skill(row: &rusqlite::Row<'_>) -> rusqlite::Result<RawSkill> {
    let skill_id: i64 = row.get(0)?;
    let record = SkillRecord {
        name: row.get(1)?,
        description: row.get(2)?,
        file: row.get(3)?,
        embedding_text: row.get(4)?,
        nested: false,
        duplicate: false,
        agent: row.get(10)?,
        embedding: decode_embedding(&row.get::<_, Vec<u8>>(8)?)?,
    };
    Ok(RawSkill {
        skill_id,
        record,
        nested: row.get(5)?,
        duplicate: row.get(6)?,
        digest: row.get(7)?,
        lexical: row.get(9)?,
    })
}

/// Decode little-endian f32 values; a byte count that is not a multiple of four is invalid.
fn decode_embedding(bytes: &[u8]) -> rusqlite::Result<Vec<f32>> {
    if !bytes.len().is_multiple_of(4) {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| f32::from_le_bytes(*chunk))
        .collect())
}

/// Run the per-row checks in their original order.
fn check_raw_skill(raw: &RawSkill, dimensions: usize, path: &Path) -> Result<(), String> {
    check_skill_id(raw.skill_id, path)?;
    check_flags(raw.nested, raw.duplicate, path)?;
    check_agent(&raw.record, path)?;
    check_vector_and_lexical(&raw.record, &raw.lexical, dimensions, path)?;
    check_text_and_path(&raw.record, path)?;
    check_digest(&raw.digest, path)
}

/// Reject a skill ID that is zero or negative.
fn check_skill_id(skill_id: i64, path: &Path) -> Result<(), String> {
    if skill_id <= 0 {
        return Err(fail(path, "contains a non-positive skill ID"));
    }
    Ok(())
}

/// Reject classification flags that are not exactly zero or one.
fn check_flags(nested: i64, duplicate: i64, path: &Path) -> Result<(), String> {
    if !(0..=1).contains(&nested) || !(0..=1).contains(&duplicate) {
        return Err(fail(
            path,
            "contains non-boolean skill classification flags",
        ));
    }
    Ok(())
}

/// Reject an agent name that is not a valid agent name.
fn check_agent(record: &SkillRecord, path: &Path) -> Result<(), String> {
    if record
        .agent
        .as_deref()
        .is_some_and(|agent| !valid_agent(agent))
    {
        return Err(fail(path, "contains an invalid agent name"));
    }
    Ok(())
}

/// Reject lexical text that differs from the description, or vector data of the wrong size or not finite.
fn check_vector_and_lexical(
    record: &SkillRecord,
    lexical: &str,
    dimensions: usize,
    path: &Path,
) -> Result<(), String> {
    if lexical != record.description
        || record.embedding.len() != dimensions
        || record.embedding.iter().any(|value| !value.is_finite())
    {
        return Err(fail(
            path,
            "contains inconsistent lexical content or invalid vector data",
        ));
    }
    Ok(())
}

/// Reject a blank name or description, or a source path that is not an absolute skill path.
fn check_text_and_path(record: &SkillRecord, path: &Path) -> Result<(), String> {
    if record.name.trim().is_empty()
        || record.description.trim().is_empty()
        || !valid_skill_path(&record.file)
    {
        return Err(fail(
            path,
            "contains an invalid skill name, description, or source path",
        ));
    }
    Ok(())
}

/// Reject a source digest that is not 32 hexadecimal characters.
fn check_digest(digest: &str, path: &Path) -> Result<(), String> {
    if digest.len() != 32 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(fail(path, "contains an invalid source digest"));
    }
    Ok(())
}

/// Apply the stored nested and duplicate flags, and split off the digest.
fn into_record(raw: RawSkill) -> (String, SkillRecord) {
    let mut record = raw.record;
    record.nested = raw.nested == 1;
    record.duplicate = raw.duplicate == 1;
    (raw.digest, record)
}

/// Count the rows of one table.
fn count_rows(connection: &Connection, table: &str, path: &Path) -> Result<usize, String> {
    connection
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .map_err(|error| fail(path, &error.to_string()))
}

/// Reject a skill count that differs from the records, the digests or the skills table.
fn check_skill_counts(
    records: usize,
    digests: usize,
    skill_count: usize,
    count: usize,
    path: &Path,
) -> Result<(), String> {
    if records != count || digests != count || skill_count != count {
        return Err(fail(
            path,
            "has inconsistent skill, vector, or digest row counts",
        ));
    }
    Ok(())
}

/// Reject lexical, vector or digest rows that have no matching skill.
fn check_orphan_counts(connection: &Connection, path: &Path, count: usize) -> Result<(), String> {
    let counts = [
        count_rows(connection, "skill_fts", path)?,
        count_rows(connection, "skill_vectors", path)?,
        count_rows(connection, "source_digests", path)?,
    ];
    if counts != [count, count, count] {
        return Err(fail(
            path,
            "contains orphan lexical, vector, or digest rows",
        ));
    }
    Ok(())
}

/// Build the manifest from the validated metadata and digests.
fn build_manifest(
    values: &BTreeMap<String, Value>,
    digests: BTreeMap<String, String>,
    count: usize,
) -> Manifest {
    Manifest {
        schema_version: SCHEMA_VERSION,
        embedding_parameters: values["embedding_parameters"].clone(),
        built_at: values["built_at"].as_str().unwrap_or_default().to_owned(),
        skill_count: count,
        skills_md5: String::new(),
        file_md5: digests,
        description: values
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_owned),
    }
}

/// Reject a snapshot whose build time or embedding identity is invalid.
fn check_db_metadata(
    manifest: &Manifest,
    records: &[SkillRecord],
    dimensions: usize,
    path: &Path,
) -> Result<(), String> {
    if valid_db_metadata(manifest, records, dimensions) {
        return Ok(());
    }
    Err(fail(
        path,
        "contains invalid build time or embedding identity",
    ))
}

const SKILLS_DDL: &str = "createtableskills(skill_idintegerprimarykey,nametextnotnull,descriptiontextnotnull,filetextnotnullunique,embedding_texttextnotnull,nestedintegernotnullcheck(nestedin(0,1)),duplicateintegernotnullcheck(duplicatein(0,1)),agenttext)";

fn valid_agent(agent: &str) -> bool {
    let mut chars = agent.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn validate_tables(connection: &Connection, path: &Path, dimensions: usize) -> Result<(), String> {
    let skills = table_sql(connection, "skills", path)?;
    if normalize_sql(&skills) != SKILLS_DDL {
        return Err(fail(
            path,
            "does not contain the required skills table with its nullable agent column",
        ));
    }
    let fts = table_sql(connection, "skill_fts", path)?;
    if normalize_sql(&fts)
        != "createvirtualtableskill_ftsusingfts5(description,tokenize='unicode61')"
    {
        return Err(fail(
            path,
            "does not contain the required FTS5 unicode61 table",
        ));
    }
    let vectors = table_sql(connection, "skill_vectors", path)?;
    let normalized = normalize_sql(&vectors);
    let expected = format!(
        "createvirtualtableskill_vectorsusingvec0(skill_idintegerprimarykey,embeddingfloat[{dimensions}]distance_metric=cosine)"
    );
    if normalized != expected {
        return Err(fail(
            path,
            "does not contain the required cosine vec0 table",
        ));
    }
    Ok(())
}

fn table_sql(connection: &Connection, name: &str, path: &Path) -> Result<String, String> {
    connection
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type='table' AND name=?1",
            [name],
            |row| row.get(0),
        )
        .map_err(|error| fail(path, &format!("is missing table {name}: {error}")))
}

fn normalize_sql(sql: &str) -> String {
    sql.chars()
        .filter(|character| !character.is_whitespace() && *character != '"' && *character != '`')
        .flat_map(char::to_lowercase)
        .collect()
}

fn validate_dictionary(
    connection: &Connection,
    values: &BTreeMap<String, Value>,
    path: &Path,
) -> Result<(), String> {
    let mut statement = connection
        .prepare("SELECT key,mandatory,description FROM metadata_keys")
        .map_err(|error| fail(path, &error.to_string()))?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(|error| fail(path, &error.to_string()))?;
    let mut definitions = BTreeMap::new();
    for row in rows {
        let (key, mandatory, description) = row.map_err(|error| fail(path, &error.to_string()))?;
        check_dictionary_row(&key, mandatory, &description, path)?;
        definitions.insert(key, mandatory == 1);
    }
    check_documented(values, &definitions, path)
}

/// Check one dictionary row: a valid flag, a nonblank description and a supported required key.
fn check_dictionary_row(
    key: &str,
    mandatory: i64,
    description: &str,
    path: &Path,
) -> Result<(), String> {
    if !(0..=1).contains(&mandatory) || description.trim().is_empty() {
        return Err(fail(
            path,
            "contains an invalid metadata dictionary definition",
        ));
    }
    if mandatory == 1 && !MANDATORY.contains(&key) {
        return Err(fail(path, "requires an unsupported metadata key"));
    }
    Ok(())
}

/// Check that every stored value is documented and every required key is documented as required.
fn check_documented(
    values: &BTreeMap<String, Value>,
    definitions: &BTreeMap<String, bool>,
    path: &Path,
) -> Result<(), String> {
    if values.keys().any(|key| !definitions.contains_key(key))
        || MANDATORY
            .iter()
            .any(|key| !values.contains_key(*key) || definitions.get(*key) != Some(&true))
    {
        return Err(fail(
            path,
            "has undocumented values or invalid required metadata",
        ));
    }
    Ok(())
}

fn valid_db_metadata(manifest: &Manifest, records: &[SkillRecord], dimensions: usize) -> bool {
    valid_identity_shape(manifest, dimensions)
        && records.iter().all(|record| valid_skill_path(&record.file))
        && index::valid_metadata(manifest, records)
}

/// Check the endpoint rule, the UTC build time, the preprocessing version and the identity dimension.
fn valid_identity_shape(manifest: &Manifest, dimensions: usize) -> bool {
    let identity = &manifest.embedding_parameters;
    valid_endpoint(identity)
        && valid_build_time(&manifest.built_at)
        && identity["preprocessing_version"].as_u64() == Some(2)
        && identity["dimensions"]
            .as_u64()
            .is_none_or(|size| size as usize == dimensions)
}

/// Local and CLI identities carry no endpoint; every other provider must carry one.
fn valid_endpoint(identity: &Value) -> bool {
    if matches!(identity["provider"].as_str(), Some("local" | "cli")) {
        identity.get("endpoint").is_none()
    } else {
        identity.get("endpoint").is_some()
    }
}

/// Check that a build time parses as RFC 3339 and is expressed in UTC.
fn valid_build_time(built_at: &str) -> bool {
    chrono::DateTime::parse_from_rfc3339(built_at)
        .is_ok_and(|time| time.offset().local_minus_utc() == 0)
}

fn valid_skill_path(path: &str) -> bool {
    if path.contains('\\') || !path.ends_with("/SKILL.md") {
        return false;
    }
    strip_root(path).is_some_and(|relative| relative.split('/').all(valid_part))
}

/// Strip the root from an absolute skill path: a leading slash or a drive prefix.
fn strip_root(path: &str) -> Option<&str> {
    if let Some(relative) = path.strip_prefix('/') {
        return Some(relative);
    }
    if has_drive_prefix(path) {
        return Some(&path[3..]);
    }
    None
}

/// Report whether the text starts with a drive letter, a colon and a slash.
fn has_drive_prefix(path: &str) -> bool {
    path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && path.as_bytes().get(1) == Some(&b':')
        && path.as_bytes().get(2) == Some(&b'/')
}

/// Report whether a path segment is a real name, not empty, `.` or `..`.
fn valid_part(part: &str) -> bool {
    !part.is_empty() && part != "." && part != ".."
}

/// Return stable skill IDs keyed by absolute skill file path.
pub fn skill_ids(path: &Path) -> Result<BTreeMap<String, i64>, String> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|error| fail(path, &error.to_string()))?;
    let mut result = BTreeMap::new();
    let mut statement = connection
        .prepare("SELECT file,skill_id FROM skills")
        .map_err(|error| fail(path, &error.to_string()))?;
    for row in statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(|error| fail(path, &error.to_string()))?
    {
        let (file, id) = row.map_err(|error| fail(path, &error.to_string()))?;
        result.insert(file, id);
    }
    Ok(result)
}

#[cfg(test)]
mod refactor_tests {
    use super::*;

    fn at() -> &'static Path {
        Path::new("index.db")
    }

    #[test]
    fn check_skill_id_accepts_positive_ids_and_rejects_zero() {
        assert!(check_skill_id(1, at()).is_ok());
        assert_eq!(
            check_skill_id(0, at()),
            Err(fail(at(), "contains a non-positive skill ID"))
        );
    }

    #[test]
    fn check_flags_accepts_zero_or_one_and_rejects_other_values() {
        assert!(check_flags(0, 1, at()).is_ok());
        assert!(check_flags(2, 0, at()).is_err());
        assert!(check_flags(0, -1, at()).is_err());
    }

    #[test]
    fn check_digest_accepts_32_hex_digits_and_rejects_other_text() {
        assert!(check_digest("d41d8cd98f00b204e9800998ecf8427e", at()).is_ok());
        assert!(check_digest("d41d8cd98f00b204e9800998ecf8427", at()).is_err());
        assert!(check_digest("g41d8cd98f00b204e9800998ecf8427e", at()).is_err());
    }

    #[test]
    fn valid_part_rejects_empty_dot_and_dot_dot_segments() {
        assert!(valid_part("demo"));
        assert!(!valid_part(""));
        assert!(!valid_part("."));
        assert!(!valid_part(".."));
    }

    #[test]
    fn strip_root_removes_a_slash_or_drive_prefix_and_rejects_relative_paths() {
        assert_eq!(strip_root("/a/SKILL.md"), Some("a/SKILL.md"));
        assert_eq!(strip_root("D:/a/SKILL.md"), Some("a/SKILL.md"));
        assert_eq!(strip_root("relative/SKILL.md"), None);
        assert_eq!(strip_root("1:/a/SKILL.md"), None);
    }

    #[test]
    fn has_drive_prefix_requires_a_letter_colon_and_slash() {
        assert!(has_drive_prefix("d:/a"));
        assert!(!has_drive_prefix("d:a"));
        assert!(!has_drive_prefix("1:/a"));
        assert!(!has_drive_prefix("d"));
    }

    #[test]
    fn valid_endpoint_forbids_an_endpoint_for_local_and_cli_identities() {
        assert!(valid_endpoint(&json!({"provider":"local"})));
        assert!(valid_endpoint(&json!({"provider":"cli"})));
        assert!(!valid_endpoint(&json!({"provider":"local","endpoint":"x"})));
        assert!(valid_endpoint(&json!({"provider":"api","endpoint":"x"})));
        assert!(!valid_endpoint(&json!({"provider":"api"})));
    }

    #[test]
    fn valid_build_time_requires_utc_rfc3339_text() {
        assert!(valid_build_time("2026-11-13T12:00:00Z"));
        assert!(!valid_build_time("2026-11-13T13:00:00+01:00"));
        assert!(!valid_build_time("yesterday"));
    }

    #[test]
    fn decode_embedding_reads_little_endian_floats_and_rejects_partial_floats() {
        let mut bytes = 0.5_f32.to_le_bytes().to_vec();
        bytes.extend_from_slice(&(-2.0_f32).to_le_bytes());
        assert_eq!(decode_embedding(&bytes).unwrap(), vec![0.5, -2.0]);
        assert!(matches!(
            decode_embedding(&[0, 0, 0]),
            Err(rusqlite::Error::InvalidQuery)
        ));
    }

    #[test]
    fn check_dictionary_row_checks_flag_description_and_supported_required_keys() {
        assert!(check_dictionary_row("built_at", 1, "Build time", at()).is_ok());
        assert!(check_dictionary_row("future", 0, "Optional", at()).is_ok());
        assert_eq!(
            check_dictionary_row("built_at", 2, "Build time", at()),
            Err(fail(
                at(),
                "contains an invalid metadata dictionary definition"
            ))
        );
        assert_eq!(
            check_dictionary_row("built_at", 1, "  ", at()),
            Err(fail(
                at(),
                "contains an invalid metadata dictionary definition"
            ))
        );
        assert_eq!(
            check_dictionary_row("future", 1, "Future", at()),
            Err(fail(at(), "requires an unsupported metadata key"))
        );
    }

    #[test]
    fn check_skill_counts_requires_every_count_to_match() {
        assert!(check_skill_counts(2, 2, 2, 2, at()).is_ok());
        assert_eq!(
            check_skill_counts(2, 2, 3, 2, at()),
            Err(fail(
                at(),
                "has inconsistent skill, vector, or digest row counts"
            ))
        );
    }

    #[test]
    fn storage_dimensions_reads_the_profile_and_defaults_to_zero() {
        let values = BTreeMap::from([("retrieval_profile".to_owned(), json!({"dimensions": 3}))]);
        assert_eq!(storage_dimensions(&values), 3);
        assert_eq!(
            storage_dimensions(&BTreeMap::from([(
                "retrieval_profile".to_owned(),
                json!({})
            )])),
            0
        );
    }

    fn skill(file: &str, embedding: Vec<f32>) -> SkillRecord {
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

    fn manifest_with(files: &[&str]) -> Manifest {
        Manifest {
            schema_version: SCHEMA_VERSION,
            embedding_parameters: json!({}),
            built_at: String::new(),
            skill_count: files.len(),
            skills_md5: String::new(),
            file_md5: files
                .iter()
                .map(|file| {
                    (
                        (*file).to_owned(),
                        "d41d8cd98f00b204e9800998ecf8427e".to_owned(),
                    )
                })
                .collect(),
            description: None,
        }
    }

    fn schema_in_memory() -> Connection {
        register_extension();
        let connection = Connection::open_in_memory().unwrap();
        create_schema(&connection, at(), 2).unwrap();
        connection
    }

    #[test]
    fn first_new_id_follows_the_highest_prior_id_and_starts_at_one() {
        assert_eq!(first_new_id(&BTreeMap::new()), 1);
        assert_eq!(
            first_new_id(&BTreeMap::from([("a".to_owned(), 7), ("b".to_owned(), 3)])),
            8
        );
    }

    #[test]
    fn stable_id_keeps_a_known_id_and_hands_out_new_ids_in_turn() {
        let prior = BTreeMap::from([("known".to_owned(), 5)]);
        let mut next = 6;
        assert_eq!(stable_id(&prior, "known", &mut next), 5);
        assert_eq!(next, 6);
        assert_eq!(stable_id(&prior, "new", &mut next), 6);
        assert_eq!(next, 7);
    }

    #[test]
    fn claim_id_rejects_zero_negative_and_repeated_ids() {
        let mut used = HashSet::new();
        assert!(claim_id(&mut used, 1, at()).is_ok());
        assert_eq!(
            claim_id(&mut used, 1, at()),
            Err(fail(at(), "contains duplicate or invalid stable skill IDs"))
        );
        assert!(claim_id(&mut used, 0, at()).is_err());
        assert!(claim_id(&mut used, -2, at()).is_err());
    }

    #[test]
    fn vector_is_valid_requires_the_shared_dimension_and_finite_values() {
        assert!(vector_is_valid(&skill("a", vec![0.5, 1.0]), 2));
        assert!(!vector_is_valid(&skill("a", vec![0.5]), 2));
        assert!(!vector_is_valid(&skill("a", vec![0.5, f32::INFINITY]), 2));
    }

    #[test]
    fn check_vectors_returns_the_dimension_or_rejects_empty_and_mixed_vectors() {
        assert_eq!(check_vectors(at(), &[skill("a", vec![1.0, 2.0])]), Ok(2));
        assert!(check_vectors(at(), &[]).is_err());
        assert!(check_vectors(at(), &[skill("a", vec![1.0]), skill("b", vec![1.0, 2.0])]).is_err());
    }

    #[test]
    fn check_manifest_counts_requires_schema_five_and_matching_counts() {
        let one = [skill("a", vec![1.0])];
        assert!(check_manifest_counts(at(), &manifest_with(&["a"]), &one).is_ok());
        let mut wrong_schema = manifest_with(&["a"]);
        wrong_schema.schema_version = 4;
        assert!(check_manifest_counts(at(), &wrong_schema, &one).is_err());
        let mut wrong_count = manifest_with(&["a"]);
        wrong_count.skill_count = 2;
        assert!(check_manifest_counts(at(), &wrong_count, &one).is_err());
    }

    #[test]
    fn check_digests_requires_one_digest_per_record() {
        let one = [skill("a", vec![1.0])];
        assert!(check_digests(at(), &manifest_with(&["a"]), &one).is_ok());
        assert!(check_digests(at(), &manifest_with(&["a", "b"]), &one).is_err());
        assert!(check_digests(at(), &manifest_with(&["b"]), &one).is_err());
    }

    #[test]
    fn check_input_returns_the_dimension_of_a_valid_manifest() {
        let one = [skill("a", vec![1.0, 2.0])];
        assert_eq!(check_input(at(), &manifest_with(&["a"]), &one), Ok(2));
    }

    #[test]
    fn mandatory_descriptions_list_the_mandatory_keys_in_order() {
        let keys: Vec<&str> = MANDATORY_DESCRIPTIONS.iter().map(|(key, _)| *key).collect();
        assert_eq!(keys, MANDATORY);
    }

    #[test]
    fn metadata_entries_keep_the_stored_order_and_values() {
        let entries = metadata_entries(&manifest_with(&["a"]), 1, 2);
        let keys: Vec<&str> = entries.iter().map(|(key, _)| *key).collect();
        assert_eq!(
            keys,
            [
                "embedding_parameters",
                "built_at",
                "skill_count",
                "extension_name",
                "extension_version",
                "retrieval_profile"
            ]
        );
        assert_eq!(entries[2].1, json!(1));
        assert_eq!(entries[5].1, profile(2));
    }

    #[test]
    fn open_writer_creates_a_file_and_rejects_a_missing_folder() {
        let dir = tempfile::tempdir().unwrap();
        assert!(open_writer(&dir.path().join("index.db")).is_ok());
        assert!(open_writer(&dir.path().join("missing").join("index.db")).is_err());
    }

    #[test]
    fn create_schema_makes_the_fixed_tables_and_the_vector_table() {
        let connection = schema_in_memory();
        let tables: i64 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name IN ('metadata','metadata_keys','skills','source_digests','skill_fts','skill_vectors')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(tables, 6);
    }

    #[test]
    fn transaction_helpers_begin_and_commit_without_error() {
        let connection = schema_in_memory();
        let tx = begin_transaction(&connection, at()).unwrap();
        assert!(commit_transaction(tx, at()).is_ok());
        assert!(set_user_version(&connection, at()).is_ok());
        assert!(close_writer(connection, at()).is_ok());
    }

    #[test]
    fn insert_helpers_write_one_row_each_to_their_tables() {
        let connection = schema_in_memory();
        assert!(insert_skill(&connection, at(), 1, &skill("a", vec![1.0, 2.0])).is_ok());
        assert!(insert_digest(&connection, at(), 1, "d41d8cd98f00b204e9800998ecf8427e").is_ok());
        assert!(insert_vector(&connection, at(), 1, &[1.0, 2.0]).is_ok());
        assert!(insert_lexical(&connection, at(), 1, "A demo skill").is_ok());
        let rows: i64 = connection
            .query_row("SELECT count(*) FROM skill_fts", [], |row| row.get(0))
            .unwrap();
        assert_eq!(rows, 1);
    }

    #[test]
    fn insert_skills_writes_every_record_with_its_stable_id() {
        let connection = schema_in_memory();
        let manifest = manifest_with(&["a"]);
        let records = [skill("a", vec![1.0, 2.0])];
        assert!(insert_skills(&connection, at(), &manifest, &records, &BTreeMap::new()).is_ok());
        let id: i64 = connection
            .query_row("SELECT skill_id FROM skills", [], |row| row.get(0))
            .unwrap();
        assert_eq!(id, 1);
    }

    #[test]
    fn dictionary_and_metadata_helpers_fill_the_metadata_tables() {
        let connection = schema_in_memory();
        let mut manifest = manifest_with(&["a"]);
        manifest.description = Some("Demo".into());
        assert!(insert_mandatory_keys(&connection, at()).is_ok());
        assert!(insert_description_key(&connection, at(), &manifest).is_ok());
        assert!(insert_metadata(&connection, at(), &manifest, 1, 2).is_ok());
        let keys: i64 = connection
            .query_row("SELECT count(*) FROM metadata_keys", [], |row| row.get(0))
            .unwrap();
        assert_eq!(keys, 7);
        let values: i64 = connection
            .query_row("SELECT count(*) FROM metadata", [], |row| row.get(0))
            .unwrap();
        assert_eq!(values, 7);
    }
}
