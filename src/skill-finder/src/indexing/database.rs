//! Writes and reads the index file: one self-contained SQLite database.
//!
//! The database holds the skill rows, one vector per skill (in a `sqlite-vec` table) and a small
//! metadata table. The search side reads the same file, so the layout here is a contract. It is
//! described in the shared data contract and the SQLite storage contract of the specification.
//!
//! The reader is strict on purpose. It checks the header, the schema, the metadata and every row,
//! and it rejects the file at the first doubt. A damaged or foreign file then never reaches
//! search, and a build never reuses vectors from a file it cannot trust. The writer uses the
//! rollback journal and one transaction, so the finished file stands alone with no `-wal` or
//! `-shm` side files.
//!
//! This module must not decide which skills to index or how to embed them. It stores and checks.

use crate::encoder;
use crate::i18n::{msg, t};
use crate::indexing::index::{Manifest, SCHEMA_VERSION, SkillRecord};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Pinned version of the vector extension. The file records it, and a reader with another
/// version rejects the file, because the stored vector format could differ.
const EXTENSION_VERSION: &str = "0.1.9";
/// Metadata keys every valid index must have.
const MANDATORY: [&str; 6] = [
    "embedding_parameters",
    "built_at",
    "skill_count",
    "extension_name",
    "extension_version",
    "retrieval_profile",
];

/// Wrap a reason into the standard database error, with the path and the usual remedy.
fn fail(path: &Path, message: &str) -> String {
    t!(
        msg::INDEXING_DATABASE_FAILURE,
        path = path,
        reason = message,
        remedy = t!(msg::INDEXING_DATABASE_BUILD_REMEDY)
    )
}

/// Give read errors from the index-only command a remedy that can recreate the index.
pub(crate) fn build_remedy(path: &Path, error: &str) -> String {
    let remedy = format!(" {}", t!(msg::INDEXING_DATABASE_BUILD_REMEDY));
    let reason = error.strip_suffix(&remedy).unwrap_or(error);
    t!(
        msg::INDEXING_DATABASE_INDEX_PATH_REMEDY,
        reason = reason,
        path = path
    )
}

/// The "retrieval profile" stored in the metadata. It tells a reader how to compare vectors
/// (cosine distance on one dense `f32` vector per skill), so search never has to guess.
fn profile(dimensions: usize, preprocessing: u64) -> Value {
    json!({"version":1,"representation":"dense_f32","dimensions":dimensions,"metric":"cosine","aggregation":"single_vector","preprocessing_version":preprocessing})
}

/// Vector as bytes, 4 per number, little-endian. The byte order is fixed so that the file reads
/// the same on every computer.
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
    ("retrieval_profile", "Resolved dense retrieval profile"),
];

/// Create a complete schema-1 SQLite snapshot at the caller's working path.
///
/// The path is the temporary working file, never the published file. The caller swaps it into
/// place only after this function has written it and read it back successfully.
pub fn write(
    path: &Path,
    manifest: &Manifest,
    records: &[SkillRecord],
    prior_ids: &BTreeMap<String, i64>,
) -> Result<(), String> {
    write_reusing(path, manifest, records, prior_ids, &BTreeMap::new(), &[])
}

/// Write the snapshot: new vectors from the records, and reused vectors copied byte for byte.
///
/// The last step reads the finished file back with the full reader. A file the reader would
/// reject is therefore never published.
pub(crate) fn write_reusing(
    path: &Path,
    manifest: &Manifest,
    records: &[SkillRecord],
    prior_ids: &BTreeMap<String, i64>,
    reused: &BTreeMap<String, Vec<u8>>,
    roots: &[std::path::PathBuf],
) -> Result<(), String> {
    // The vector extension must be loaded before any `vec0` table can be created or read.
    crate::database::register_vec(path)?;
    let dimensions = check_input(path, manifest, records, reused)?;
    write_checked(
        path, manifest, records, prior_ids, reused, roots, dimensions,
    )
}
/// Only removal of the last transferred skill may publish an empty index.
pub(crate) fn write_empty(
    path: &Path,
    manifest: &Manifest,
    roots: &[PathBuf],
) -> Result<(), String> {
    crate::database::register_vec(path)?;
    check_manifest_counts(path, manifest, &[])?;
    let dimensions = manifest.embedding_parameters["dimensions"]
        .as_u64()
        .unwrap_or_default() as usize;
    check_db_metadata(manifest, dimensions, path)?;
    write_checked(
        path,
        manifest,
        &[],
        &BTreeMap::new(),
        &BTreeMap::new(),
        roots,
        dimensions,
    )
}
fn write_checked(
    path: &Path,
    manifest: &Manifest,
    records: &[SkillRecord],
    prior_ids: &BTreeMap<String, i64>,
    reused: &BTreeMap<String, Vec<u8>>,
    roots: &[PathBuf],
    dimensions: usize,
) -> Result<(), String> {
    let connection = open_writer(path)?;
    create_schema(&connection, path, dimensions)?;
    // One transaction: either every row is written, or none is.
    let tx = begin_transaction(&connection, path)?;
    insert_skills(&tx, path, records, prior_ids, reused)?;
    insert_dictionary(&tx, path, manifest)?;
    insert_metadata(&tx, path, manifest, records.len(), dimensions)?;
    write_roots(&tx, path, roots)?;
    set_user_version(&tx, path)?;
    commit_transaction(tx, path)?;
    close_writer(connection, path)?;
    read(path).map(|_| ())
}

/// Check the manifest and vectors before any file is created.
fn check_input(
    path: &Path,
    manifest: &Manifest,
    records: &[SkillRecord],
    reused: &BTreeMap<String, Vec<u8>>,
) -> Result<usize, String> {
    check_manifest_counts(path, manifest, records)?;
    let dimensions = check_vectors(path, records, reused)?;
    check_db_metadata(manifest, dimensions, path)?;
    Ok(dimensions)
}

/// Reject a manifest whose schema version or skill count does not match the records.
fn check_manifest_counts(
    path: &Path,
    manifest: &Manifest,
    records: &[SkillRecord],
) -> Result<(), String> {
    if manifest.schema_version != SCHEMA_VERSION || manifest.skill_count != records.len() {
        return Err(fail(
            path,
            &t!(msg::INDEXING_DATABASE_REASON_INCONSISTENT_VERSION_COUNT),
        ));
    }
    Ok(())
}

/// Reject an empty or inconsistent vector set; return the shared vector dimension.
fn check_vectors(
    path: &Path,
    records: &[SkillRecord],
    reused: &BTreeMap<String, Vec<u8>>,
) -> Result<usize, String> {
    let dimensions = records.first().map_or(0, |record| {
        reused
            .get(&record.file)
            .map_or(record.embedding.len(), |bytes| bytes.len() / 4)
    });
    if dimensions == 0
        || !records.iter().all(|record| {
            reused.get(&record.file).map_or_else(
                || vector_is_valid(record, dimensions),
                |bytes| valid_vector_bytes(bytes, dimensions),
            )
        })
    {
        return Err(fail(path, &t!(msg::INDEXING_DATABASE_REASON_BAD_VECTORS)));
    }
    Ok(dimensions)
}

/// Report whether a vector has the shared dimension and only finite values.
fn vector_is_valid(record: &SkillRecord, dimensions: usize) -> bool {
    record.embedding.len() == dimensions && record.embedding.iter().all(|value| value.is_finite())
}

/// Check copied vectors without decoding them into floats.
fn valid_vector_bytes(bytes: &[u8], dimensions: usize) -> bool {
    dimensions.checked_mul(4) == Some(bytes.len())
        && bytes
            .as_chunks::<4>()
            .0
            .iter()
            .all(|chunk| u32::from_le_bytes(*chunk) & 0x7f80_0000 != 0x7f80_0000)
}

/// Create the SQLite file and switch it to the rollback journal mode.
///
/// The default write-ahead mode would leave `-wal` and `-shm` files beside the index. The
/// published index must be one file that can be copied or replaced alone.
fn open_writer(path: &Path) -> Result<Connection, String> {
    let connection = Connection::open(path).map_err(|error| {
        fail(
            path,
            &t!(
                msg::INDEXING_DATABASE_REASON_CREATE_FAILED,
                error = error.to_string()
            ),
        )
    })?;
    connection
        .query_row("PRAGMA journal_mode=DELETE", [], |_| Ok(()))
        .map_err(|error| {
            fail(
                path,
                &t!(
                    msg::INDEXING_DATABASE_REASON_JOURNAL_MODE_FAILED,
                    error = error.to_string()
                ),
            )
        })?;
    Ok(connection)
}

/// Create the fixed tables and the vector table sized to the embedding dimension.
///
/// The checks in the schema (`CHECK`, `UNIQUE`) stop bad rows even if the code has a bug.
/// `file` is unique because the absolute source path identifies a skill.
fn create_schema(connection: &Connection, path: &Path, dimensions: usize) -> Result<(), String> {
    connection.execute_batch("PRAGMA foreign_keys=ON;
        CREATE TABLE metadata(key TEXT PRIMARY KEY REFERENCES metadata_keys(key),value TEXT NOT NULL);
        CREATE TABLE metadata_keys(key TEXT PRIMARY KEY,mandatory INTEGER NOT NULL CHECK(mandatory IN (0,1)),description TEXT NOT NULL);
        CREATE TABLE skills(skill_id INTEGER PRIMARY KEY,name TEXT NOT NULL,description TEXT NOT NULL,file TEXT NOT NULL UNIQUE,embedding_text TEXT NOT NULL,nested INTEGER NOT NULL CHECK(nested IN (0,1)),duplicate INTEGER NOT NULL CHECK(duplicate IN (0,1)),agent TEXT);")
        .and_then(|_| connection.execute_batch(&format!("CREATE VIRTUAL TABLE skill_vectors USING vec0(skill_id INTEGER PRIMARY KEY,embedding float[{dimensions}] distance_metric=cosine);")))
        .map_err(|error| fail(path, &t!(msg::INDEXING_DATABASE_REASON_SCHEMA_FAILED, error = error.to_string())))
}

/// Start the one transaction that holds every row of the snapshot.
fn begin_transaction<'a>(
    connection: &'a Connection,
    path: &Path,
) -> Result<rusqlite::Transaction<'a>, String> {
    connection.unchecked_transaction().map_err(|error| {
        fail(
            path,
            &t!(
                msg::INDEXING_DATABASE_REASON_TRANSACTION_FAILED,
                error = error.to_string()
            ),
        )
    })
}

/// Insert every record with its stable ID and vector.
///
/// A skill that was in the old index keeps its numeric ID. New skills get the next free ones.
fn insert_skills(
    tx: &Connection,
    path: &Path,
    records: &[SkillRecord],
    prior_ids: &BTreeMap<String, i64>,
    reused: &BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let mut used = HashSet::new();
    let mut next_id = first_new_id(prior_ids);
    for record in records {
        let id = stable_id(prior_ids, &record.file, &mut next_id);
        claim_id(&mut used, id, path)?;
        insert_skill(tx, path, id, record)?;
        // Reused vectors are copied as bytes. This keeps them identical and avoids decoding.
        let blob = match reused.get(&record.file) {
            Some(bytes) => std::borrow::Cow::Borrowed(bytes.as_slice()),
            None => std::borrow::Cow::Owned(vector_bytes(&record.embedding)),
        };
        insert_vector(tx, path, id, &blob)?;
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
        return Err(fail(
            path,
            &t!(msg::INDEXING_DATABASE_REASON_DUPLICATE_SKILL_IDS),
        ));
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
    .map_err(|error| fail(path, &t!(msg::INDEXING_DATABASE_REASON_SKILL_INSERT_FAILED, error = error.to_string())))?;
    Ok(())
}

/// Insert the vector of one skill.
fn insert_vector(tx: &Connection, path: &Path, id: i64, embedding: &[u8]) -> Result<(), String> {
    tx.execute(
        "INSERT INTO skill_vectors(skill_id,embedding) VALUES(?1,?2)",
        params![id, embedding],
    )
    .map_err(|error| {
        fail(
            path,
            &t!(
                msg::INDEXING_DATABASE_REASON_VECTOR_INSERT_FAILED,
                error = error.to_string()
            ),
        )
    })?;
    Ok(())
}

/// Insert the dictionary rows: the mandatory keys, then the optional description key.
///
/// The dictionary documents every metadata key in the file itself. A reader rejects a value
/// that has no dictionary row.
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
        (
            "retrieval_profile",
            profile(dimensions, preprocessing(&manifest.embedding_parameters)),
        ),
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
///
/// A reader can then reject a file of another version before it reads any table.
fn set_user_version(tx: &Connection, path: &Path) -> Result<(), String> {
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)
        .map_err(|error| fail(path, &error.to_string()))
}

/// Commit the transaction so that every row becomes visible at once.
fn commit_transaction(tx: rusqlite::Transaction<'_>, path: &Path) -> Result<(), String> {
    tx.commit().map_err(|error| {
        fail(
            path,
            &t!(
                msg::INDEXING_DATABASE_REASON_COMMIT_FAILED,
                error = error.to_string()
            ),
        )
    })
}

/// Close the writer connection and report an error if SQLite cannot close it.
fn close_writer(connection: Connection, path: &Path) -> Result<(), String> {
    connection.close().map_err(|(_, error)| {
        fail(
            path,
            &t!(
                msg::INDEXING_DATABASE_REASON_CLOSE_FAILED,
                error = error.to_string()
            ),
        )
    })
}

/// Read and validate a self-contained schema-1 SQLite snapshot.
///
/// Any problem gives an error that names the file and says how to rebuild it.
pub fn read(path: &Path) -> Result<(Manifest, Vec<SkillRecord>), String> {
    let (_, manifest, records) = read_snapshot(path, true)?;
    Ok((manifest, records))
}

/// Read recorded metadata and skill fields without decoding any old vectors.
///
/// A rebuild reuses most vectors unchanged, so it needs no decoded copy of them. The open
/// connection is returned so that the caller can read single vectors as bytes later.
pub(crate) fn read_for_rebuild(
    path: &Path,
) -> Result<(Connection, Manifest, Vec<SkillRecord>), String> {
    read_snapshot(path, false)
}

/// The shared reader. It runs every check in a fixed order, cheap file checks first, and
/// returns the open connection with the manifest and records.
///
/// With `with_vectors` false, vectors are skipped.
fn read_snapshot(
    path: &Path,
    with_vectors: bool,
) -> Result<(Connection, Manifest, Vec<SkillRecord>), String> {
    crate::database::register_vec(path)?;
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
    let records = read_records(&connection, path, dimensions, with_vectors)?;
    let skill_count = count_rows(&connection, "skills", path)?;
    check_skill_counts(records.len(), skill_count, count, path)?;
    check_orphan_counts(&connection, path, count)?;
    saved_roots(&connection, path)?;
    let manifest = build_manifest(&values, count);
    check_db_metadata(&manifest, dimensions, path)?;
    Ok((connection, manifest, records))
}

/// Reject a path that is not a regular file, has a sidecar, or has a bad header.
///
/// These checks run before SQLite opens the file, so SQLite never touches a suspect file.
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
    Err(fail(path, &t!(msg::INDEXING_DATABASE_REASON_NOT_A_FILE)))
}

/// Check whether the selected file exists without treating an access error as missing.
pub(crate) fn index_exists(path: &Path) -> Result<bool, String> {
    path.try_exists()
        .map_err(|error| fail(path, &error.to_string()))
}

/// Check that an existing destination is a readable file before considering replacement.
pub(crate) fn check_readable_file(path: &Path) -> Result<(), String> {
    check_is_file(path)?;
    File::open(path)
        .map(|_| ())
        .map_err(|error| fail(path, &error.to_string()))
}

/// A snapshot with SQLite sidecars cannot be read or safely replaced.
///
/// A `-wal` or `-journal` file may hold changes that the main file does not have yet, so the
/// main file alone could show old data. Replacing the main file under it could mix old and
/// new data.
pub(crate) fn check_no_sidecars(path: &Path) -> Result<(), String> {
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut full_path = path.as_os_str().to_owned();
        full_path.push(suffix);
        if index_exists(Path::new(&full_path))? {
            return Err(fail(path, &t!(msg::INDEXING_DATABASE_REASON_SIDECAR)));
        }
    }
    Ok(())
}

/// Reject a file whose header does not mark a standalone rollback-journal database.
///
/// Bytes 18 and 19 of a SQLite file are the write and read format versions. Value 1 means
/// rollback journal. Value 2 means write-ahead log, which needs side files.
fn check_header(path: &Path) -> Result<(), String> {
    let mut header = [0; 20];
    let mut file = File::open(path).map_err(|error| fail(path, &error.to_string()))?;
    if file.read_exact(&mut header).is_err() || header[18] != 1 || header[19] != 1 {
        return Err(fail(
            path,
            &t!(msg::INDEXING_DATABASE_REASON_NOT_ROLLBACK_JOURNAL),
        ));
    }
    Ok(())
}

/// Open the snapshot read-only and start a consistent read transaction.
///
/// Read-only means a check can never change the index. The transaction means all reads see one
/// state of the file.
fn open_snapshot(path: &Path) -> Result<Connection, String> {
    let connection =
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|error| {
            fail(
                path,
                &t!(
                    msg::INDEXING_DATABASE_REASON_OPEN_FAILED,
                    error = error.to_string()
                ),
            )
        })?;
    connection
        .execute_batch("BEGIN DEFERRED")
        .map_err(|error| {
            fail(
                path,
                &t!(
                    msg::INDEXING_DATABASE_REASON_READ_START_FAILED,
                    error = error.to_string()
                ),
            )
        })?;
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
        &t!(
            msg::INDEXING_DATABASE_REASON_SCHEMA_VERSION,
            version = u64::from(version),
            schema_version = u64::from(SCHEMA_VERSION)
        ),
    ))
}

/// Reject a snapshot built with another sqlite-vec version.
fn check_extension_version(connection: &Connection, path: &Path) -> Result<(), String> {
    let extension: String = connection
        .query_row("SELECT vec_version()", [], |row| row.get(0))
        .map_err(|error| {
            fail(
                path,
                &t!(
                    msg::INDEXING_DATABASE_REASON_VEC_UNAVAILABLE,
                    error = error.to_string()
                ),
            )
        })?;
    if extension.trim_start_matches('v') != EXTENSION_VERSION {
        return Err(fail(path, &t!(msg::INDEXING_DATABASE_REASON_VEC_VERSION)));
    }
    Ok(())
}

/// Reject a snapshot that fails SQLite's structural integrity check (a damaged file).
fn check_integrity(connection: &Connection, path: &Path) -> Result<(), String> {
    let integrity: String = connection
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|error| fail(path, &error.to_string()))?;
    if integrity != "ok" {
        return Err(fail(path, &t!(msg::INDEXING_DATABASE_REASON_INTEGRITY)));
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
            return Err(fail(
                path,
                &t!(msg::INDEXING_DATABASE_REASON_DUPLICATE_METADATA_KEYS),
            ));
        }
        values.insert(
            key,
            serde_json::from_str(&value).map_err(|error| {
                fail(
                    path,
                    &t!(
                        msg::INDEXING_DATABASE_REASON_INVALID_JSON_METADATA,
                        error = error.to_string()
                    ),
                )
            })?,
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
            &t!(msg::INDEXING_DATABASE_REASON_MISSING_METADATA),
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
        return Err(fail(
            path,
            &t!(msg::INDEXING_DATABASE_REASON_DESCRIPTION_TYPE),
        ));
    }
    Ok(())
}

/// Read the vector dimension recorded in the retrieval profile; zero when absent.
fn storage_dimensions(values: &BTreeMap<String, Value>) -> usize {
    values["retrieval_profile"]["dimensions"]
        .as_u64()
        .and_then(|dimensions| usize::try_from(dimensions).ok())
        .unwrap_or(0)
}

/// Reject a storage profile that is empty or differs from the expected profile.
fn check_storage_profile(
    values: &BTreeMap<String, Value>,
    dimensions: usize,
    path: &Path,
) -> Result<(), String> {
    let identity = &values["embedding_parameters"];
    if dimensions == 0
        || values["retrieval_profile"] != profile(dimensions, preprocessing(identity))
    {
        return Err(fail(
            path,
            &t!(msg::INDEXING_DATABASE_REASON_STORAGE_PROFILE),
        ));
    }
    Ok(())
}

/// Version of the text preparation rules recorded in the identity. Zero when it is missing.
fn preprocessing(identity: &Value) -> u64 {
    identity["preprocessing_version"]
        .as_u64()
        .unwrap_or_default()
}

/// One skill row as read from SQLite, before validation.
///
/// The two flags stay as raw numbers here, so a value that is not 0 or 1 can be detected.
struct RawSkill {
    skill_id: i64,
    record: SkillRecord,
    nested: i64,
    duplicate: i64,
}

/// Read every validated skill row, optionally decoding its vector.
///
/// Rows come in `file` order, so the result is stable.
fn read_records(
    connection: &Connection,
    path: &Path,
    dimensions: usize,
    with_vectors: bool,
) -> Result<Vec<SkillRecord>, String> {
    let mut records = Vec::new();
    let mut statement = connection
        .prepare(
            "SELECT s.skill_id,s.name,s.description,s.file,s.embedding_text,s.nested,s.duplicate,
         CASE WHEN ?1 THEN v.embedding END,s.agent
         FROM skills s JOIN skill_vectors v USING(skill_id)
         ORDER BY s.file",
        )
        .map_err(|error| fail(path, &error.to_string()))?;
    let rows = statement
        .query_map([with_vectors], raw_skill)
        .map_err(|error| fail(path, &error.to_string()))?;
    for row in rows {
        let raw = row.map_err(|error| fail(path, &error.to_string()))?;
        check_raw_skill(&raw, with_vectors.then_some(dimensions), path)?;
        records.push(into_record(raw));
    }
    Ok(records)
}

/// Read a supported snapshot's reusable vector as its original bytes.
pub(crate) fn read_vector_bytes(
    connection: &Connection,
    path: &Path,
    id: i64,
) -> Result<Vec<u8>, String> {
    connection
        .query_row(
            "SELECT embedding FROM skill_vectors WHERE skill_id=?1",
            [id],
            |row| row.get(0),
        )
        .map_err(|error| fail(path, &error.to_string()))
}

/// Turn one SQL row into a `RawSkill`.
fn raw_skill(row: &rusqlite::Row<'_>) -> rusqlite::Result<RawSkill> {
    let skill_id: i64 = row.get(0)?;
    let record = SkillRecord {
        name: row.get(1)?,
        description: row.get(2)?,
        file: row.get(3)?,
        embedding_text: row.get(4)?,
        nested: false,
        duplicate: false,
        agent: row.get(8)?,
        embedding: row
            .get::<_, Option<Vec<u8>>>(7)?
            .map(|bytes| decode_embedding(&bytes))
            .transpose()?
            .unwrap_or_default(),
    };
    Ok(RawSkill {
        skill_id,
        record,
        nested: row.get(5)?,
        duplicate: row.get(6)?,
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

/// Run the per-row checks. The first failure stops the read.
fn check_raw_skill(raw: &RawSkill, dimensions: Option<usize>, path: &Path) -> Result<(), String> {
    check_skill_id(raw.skill_id, path)?;
    check_flags(raw.nested, raw.duplicate, path)?;
    check_agent(&raw.record, path)?;
    check_vector(&raw.record, dimensions, path)?;
    check_text_and_path(&raw.record, path)
}

/// Reject a skill ID that is zero or negative.
fn check_skill_id(skill_id: i64, path: &Path) -> Result<(), String> {
    if skill_id <= 0 {
        return Err(fail(path, &t!(msg::INDEXING_DATABASE_REASON_SKILL_ID)));
    }
    Ok(())
}

/// Reject classification flags that are not exactly zero or one.
fn check_flags(nested: i64, duplicate: i64, path: &Path) -> Result<(), String> {
    if !(0..=1).contains(&nested) || !(0..=1).contains(&duplicate) {
        return Err(fail(path, &t!(msg::INDEXING_DATABASE_REASON_FLAGS)));
    }
    Ok(())
}

/// Reject an agent name that is not a valid agent name.
fn check_agent(record: &SkillRecord, path: &Path) -> Result<(), String> {
    if record
        .agent
        .as_deref()
        .is_some_and(|agent| !crate::agent::is_valid_name(agent))
    {
        return Err(fail(path, &t!(msg::INDEXING_DATABASE_REASON_AGENT_NAME)));
    }
    Ok(())
}

/// Reject vector data of the wrong size or not finite.
fn check_vector(
    record: &SkillRecord,
    dimensions: Option<usize>,
    path: &Path,
) -> Result<(), String> {
    if dimensions.is_some_and(|size| !vector_is_valid(record, size)) {
        return Err(fail(path, &t!(msg::INDEXING_DATABASE_REASON_VECTOR_DATA)));
    }
    Ok(())
}

/// Reject a blank name or description, or a source path that is not an absolute skill path.
fn check_text_and_path(record: &SkillRecord, path: &Path) -> Result<(), String> {
    if record.name.trim().is_empty()
        || record.description.trim().is_empty()
        || !valid_skill_path(&record.file)
    {
        return Err(fail(path, &t!(msg::INDEXING_DATABASE_REASON_NAME_PATH)));
    }
    Ok(())
}

/// Apply the stored nested and duplicate flags.
fn into_record(raw: RawSkill) -> SkillRecord {
    let mut record = raw.record;
    record.nested = raw.nested == 1;
    record.duplicate = raw.duplicate == 1;
    record
}

/// Count the rows of one table.
fn count_rows(connection: &Connection, table: &str, path: &Path) -> Result<usize, String> {
    connection
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .map_err(|error| fail(path, &error.to_string()))
}

/// Reject a skill count that differs from the records or the skills table.
fn check_skill_counts(
    records: usize,
    skill_count: usize,
    count: usize,
    path: &Path,
) -> Result<(), String> {
    if records != count || skill_count != count {
        return Err(fail(path, &t!(msg::INDEXING_DATABASE_REASON_ROW_COUNTS)));
    }
    Ok(())
}

/// Reject vector rows that have no matching skill.
fn check_orphan_counts(connection: &Connection, path: &Path, count: usize) -> Result<(), String> {
    if count_rows(connection, "skill_vectors", path)? != count {
        return Err(fail(path, &t!(msg::INDEXING_DATABASE_REASON_ORPHAN_ROWS)));
    }
    Ok(())
}

/// Build the manifest from the validated metadata.
fn build_manifest(values: &BTreeMap<String, Value>, count: usize) -> Manifest {
    Manifest {
        schema_version: SCHEMA_VERSION,
        embedding_parameters: values["embedding_parameters"].clone(),
        built_at: values["built_at"].as_str().unwrap_or_default().to_owned(),
        skill_count: count,
        description: values
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_owned),
    }
}

/// Reject a snapshot whose build time or embedding identity is invalid.
fn check_db_metadata(manifest: &Manifest, dimensions: usize, path: &Path) -> Result<(), String> {
    if valid_identity_shape(manifest, dimensions) {
        return Ok(());
    }
    Err(fail(
        path,
        &t!(msg::INDEXING_DATABASE_REASON_BUILD_IDENTITY),
    ))
}

/// The expected text of the `skills` table definition, with spaces and quotes removed and in
/// lower case. It must match what `create_schema` writes.
///
/// A file with another table layout is rejected, because search would read the wrong columns.
const SKILLS_DDL: &str = "createtableskills(skill_idintegerprimarykey,nametextnotnull,descriptiontextnotnull,filetextnotnullunique,embedding_texttextnotnull,nestedintegernotnullcheck(nestedin(0,1)),duplicateintegernotnullcheck(duplicatein(0,1)),agenttext)";

/// Check that the table definitions are exactly the expected ones, including the vector size.
fn validate_tables(connection: &Connection, path: &Path, dimensions: usize) -> Result<(), String> {
    let skills = table_sql(connection, "skills", path)?;
    if normalize_sql(&skills) != SKILLS_DDL {
        return Err(fail(path, &t!(msg::INDEXING_DATABASE_REASON_SKILLS_TABLE)));
    }
    let vectors = table_sql(connection, "skill_vectors", path)?;
    let normalized = normalize_sql(&vectors);
    let expected = format!(
        "createvirtualtableskill_vectorsusingvec0(skill_idintegerprimarykey,embeddingfloat[{dimensions}]distance_metric=cosine)"
    );
    if normalized != expected {
        return Err(fail(path, &t!(msg::INDEXING_DATABASE_REASON_VEC_TABLE)));
    }
    Ok(())
}

/// The stored `CREATE` text of a table. A missing table is an error.
fn table_sql(connection: &Connection, name: &str, path: &Path) -> Result<String, String> {
    connection
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type='table' AND name=?1",
            [name],
            |row| row.get(0),
        )
        .map_err(|error| {
            fail(
                path,
                &t!(
                    msg::INDEXING_DATABASE_REASON_MISSING_TABLE,
                    name = name,
                    error = error.to_string()
                ),
            )
        })
}

/// Remove spaces, quotes and letter case, so that a harmless difference in formatting is not
/// taken as a different schema.
fn normalize_sql(sql: &str) -> String {
    sql.chars()
        .filter(|character| !character.is_whitespace() && *character != '"' && *character != '`')
        .flat_map(char::to_lowercase)
        .collect()
}

/// Check the metadata dictionary: every row is well formed and documents the stored values.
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
        return Err(fail(path, &t!(msg::INDEXING_DATABASE_REASON_DICTIONARY)));
    }
    if mandatory == 1 && !MANDATORY.contains(&key) {
        return Err(fail(
            path,
            &t!(msg::INDEXING_DATABASE_REASON_UNSUPPORTED_KEY),
        ));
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
        return Err(fail(path, &t!(msg::INDEXING_DATABASE_REASON_UNDOCUMENTED)));
    }
    Ok(())
}

/// Validate the full stored identity, its vector count, and the publication timestamp.
fn valid_identity_shape(manifest: &Manifest, dimensions: usize) -> bool {
    let identity = &manifest.embedding_parameters;
    encoder::valid_identity(identity)
        && identity["dimensions"].as_u64() == Some(dimensions as u64)
        && valid_build_time(&manifest.built_at)
}

/// Check that a build time parses as RFC 3339 and is expressed in UTC.
fn valid_build_time(built_at: &str) -> bool {
    chrono::DateTime::parse_from_rfc3339(built_at)
        .is_ok_and(|time| time.offset().local_minus_utc() == 0)
}

/// Whether a stored source path is absolute, uses `/` only, ends with `/SKILL.md` and has no
/// empty, `.` or `..` part. Search returns these paths to its caller, so a path that is
/// relative or climbs out of a folder is rejected.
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
///
/// A new build passes these to the writer so that a skill keeps its ID across builds.
pub fn skill_ids(path: &Path) -> Result<BTreeMap<String, i64>, String> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|error| fail(path, &error.to_string()))?;
    read_skill_ids(&connection, path)
}

/// Read the stable IDs from an already-open snapshot.
pub(crate) fn read_skill_ids(
    connection: &Connection,
    path: &Path,
) -> Result<BTreeMap<String, i64>, String> {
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

#[derive(serde::Serialize, serde::Deserialize)]
struct Repository {
    path: String,
    skill_ids: Vec<i64>,
}

/// The deepest selected root owns each path. No source access is required.
pub(crate) fn owner(roots: &[PathBuf], file: &str) -> usize {
    roots
        .iter()
        .enumerate()
        .filter(|(_, r)| Path::new(file).starts_with(r))
        .max_by_key(|(_, r)| r.components().count())
        .map_or(0, |(i, _)| i)
}

fn write_roots(db: &Connection, path: &Path, roots: &[PathBuf]) -> Result<(), String> {
    if roots.is_empty() {
        return Ok(());
    }
    let mut list: Vec<_> = roots
        .iter()
        .map(|root| Repository {
            path: root.to_string_lossy().replace('\\', "/"),
            skill_ids: vec![],
        })
        .collect();
    for (file, id) in read_skill_ids(db, path)? {
        list[owner(roots, &file)].skill_ids.push(id);
    }
    let value = serde_json::to_string(&list).map_err(|e| fail(path, &e.to_string()))?;
    db.execute("INSERT INTO metadata_keys VALUES('skill_roots',0,'Repository paths and record identifiers in build order')",[])
 .and_then(|_|db.execute("INSERT INTO metadata VALUES('skill_roots',?1)",[value])).map_err(|e|fail(path,&e.to_string()))?;
    Ok(())
}

/// Read and validate optional repository ownership against this same snapshot.
pub(crate) fn saved_roots(db: &Connection, path: &Path) -> Result<Vec<PathBuf>, String> {
    let raw: Option<String> = db
        .query_row(
            "SELECT value FROM metadata WHERE key='skill_roots'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| fail(path, &e.to_string()))?;
    let Some(raw) = raw else { return Ok(vec![]) };
    let invalid = || fail(path, &t!(msg::SETTINGS_INVALID_ROOTS));
    let list: Vec<Repository> = serde_json::from_str(&raw).map_err(|_| invalid())?;
    let roots: Vec<PathBuf> = list.iter().map(|r| PathBuf::from(&r.path)).collect();
    if roots.is_empty() || roots.iter().collect::<HashSet<_>>().len() != roots.len() {
        return Err(invalid());
    }
    let mut ids = BTreeMap::new();
    for (i, r) in list.iter().enumerate() {
        if r.path.contains('\\') || strip_root(&r.path).is_none() {
            return Err(invalid());
        }
        for id in &r.skill_ids {
            if ids.insert(*id, i).is_some() {
                return Err(invalid());
            }
        }
    }
    for (file, id) in read_skill_ids(db, path)? {
        let index = owner(&roots, &file);
        if ids.remove(&id) != Some(index) || !Path::new(&file).starts_with(&roots[index]) {
            return Err(invalid());
        }
    }
    if !ids.is_empty() {
        return Err(invalid());
    }
    Ok(roots)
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
        assert!(check_skill_counts(2, 2, 2, at()).is_ok());
        assert_eq!(
            check_skill_counts(2, 3, 2, at()),
            Err(fail(at(), "has inconsistent skill or vector row counts"))
        );
    }

    #[test]
    fn check_orphan_counts_rejects_mismatched_vector_row_count() {
        let connection = schema_in_memory();
        assert!(insert_skill(&connection, at(), 1, &skill("a", vec![1.0, 2.0])).is_ok());
        assert!(check_orphan_counts(&connection, at(), 1).is_err());
        assert_eq!(
            check_orphan_counts(&connection, at(), 1),
            Err(fail(at(), "contains orphan vector rows"))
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
            embedding_parameters: json!({"model":"test-model","dimensions":2,"preprocessing_version":2}),
            built_at: "2026-01-01T00:00:00Z".into(),
            skill_count: files.len(),
            description: None,
        }
    }

    fn schema_in_memory() -> Connection {
        crate::database::register_vec(at()).unwrap();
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
        assert_eq!(
            check_vectors(at(), &[skill("a", vec![1.0, 2.0])], &BTreeMap::new()),
            Ok(2)
        );
        assert!(check_vectors(at(), &[], &BTreeMap::new()).is_err());
        assert!(
            check_vectors(
                at(),
                &[skill("a", vec![1.0]), skill("b", vec![1.0, 2.0])],
                &BTreeMap::new()
            )
            .is_err()
        );
    }

    #[test]
    fn check_manifest_counts_requires_schema_one_and_matching_counts() {
        assert_eq!(SCHEMA_VERSION, 1);
        let one = [skill("a", vec![1.0])];
        assert!(check_manifest_counts(at(), &manifest_with(&["a"]), &one).is_ok());
        let mut wrong_schema = manifest_with(&["a"]);
        wrong_schema.schema_version = 5;
        assert!(check_manifest_counts(at(), &wrong_schema, &one).is_err());
        let mut wrong_count = manifest_with(&["a"]);
        wrong_count.skill_count = 2;
        assert!(check_manifest_counts(at(), &wrong_count, &one).is_err());
    }

    #[test]
    fn check_input_returns_the_dimension_of_a_valid_manifest() {
        let one = [skill("a", vec![1.0, 2.0])];
        assert_eq!(
            check_input(at(), &manifest_with(&["a"]), &one, &BTreeMap::new()),
            Ok(2)
        );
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
        assert_eq!(entries[5].1, profile(2, 2));
        assert_eq!(
            entries[5].1,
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
                "SELECT count(*) FROM sqlite_master WHERE name IN ('metadata','metadata_keys','skills','skill_vectors')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(tables, 4);
        let fts: i64 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE lower(name) LIKE '%fts%'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(fts, 0);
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
        assert!(insert_vector(&connection, at(), 1, &vector_bytes(&[1.0, 2.0])).is_ok());
        let skill_rows: i64 = connection
            .query_row("SELECT count(*) FROM skills", [], |row| row.get(0))
            .unwrap();
        assert_eq!(skill_rows, 1);
        let vector_rows: i64 = connection
            .query_row("SELECT count(*) FROM skill_vectors", [], |row| row.get(0))
            .unwrap();
        assert_eq!(vector_rows, 1);
    }

    #[test]
    fn insert_skills_writes_every_record_with_its_stable_id() {
        let connection = schema_in_memory();
        let records = [skill("a", vec![1.0, 2.0])];
        assert!(
            insert_skills(
                &connection,
                at(),
                &records,
                &BTreeMap::new(),
                &BTreeMap::new()
            )
            .is_ok()
        );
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
