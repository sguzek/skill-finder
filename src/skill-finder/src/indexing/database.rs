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

/// Create a complete schema-5 SQLite snapshot at the caller's working path.
pub fn write(
    path: &Path,
    manifest: &Manifest,
    records: &[SkillRecord],
    prior_ids: &BTreeMap<String, i64>,
) -> Result<(), String> {
    register_extension();
    if manifest.schema_version != SCHEMA_VERSION || manifest.skill_count != records.len() {
        return Err(fail(path, "has inconsistent schema version or skill count"));
    }
    let dimensions = records.first().map_or(0, |record| record.embedding.len());
    if dimensions == 0
        || records.iter().any(|record| {
            record.embedding.len() != dimensions
                || record.embedding.iter().any(|value| !value.is_finite())
        })
    {
        return Err(fail(
            path,
            "contains empty, non-finite, or inconsistent vectors",
        ));
    }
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
    connection.execute_batch("PRAGMA foreign_keys=ON;
        CREATE TABLE metadata(key TEXT PRIMARY KEY REFERENCES metadata_keys(key),value TEXT NOT NULL);
        CREATE TABLE metadata_keys(key TEXT PRIMARY KEY,mandatory INTEGER NOT NULL CHECK(mandatory IN (0,1)),description TEXT NOT NULL);
        CREATE TABLE skills(skill_id INTEGER PRIMARY KEY,name TEXT NOT NULL,description TEXT NOT NULL,file TEXT NOT NULL UNIQUE,embedding_text TEXT NOT NULL,nested INTEGER NOT NULL CHECK(nested IN (0,1)),duplicate INTEGER NOT NULL CHECK(duplicate IN (0,1)),agent TEXT);
        CREATE TABLE source_digests(skill_id INTEGER PRIMARY KEY REFERENCES skills(skill_id),md5 TEXT NOT NULL);
        CREATE VIRTUAL TABLE skill_fts USING fts5(description,tokenize='unicode61');")
        .and_then(|_| connection.execute_batch(&format!("CREATE VIRTUAL TABLE skill_vectors USING vec0(skill_id INTEGER PRIMARY KEY,embedding float[{dimensions}] distance_metric=cosine);")))
        .map_err(|error| fail(path, &format!("schema creation failed: {error}")))?;
    let tx = connection
        .unchecked_transaction()
        .map_err(|error| fail(path, &format!("transaction failed: {error}")))?;
    let mut used = HashSet::new();
    let mut next_id = prior_ids
        .values()
        .copied()
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    for record in records {
        let id = if let Some(id) = prior_ids.get(&record.file) {
            *id
        } else {
            let id = next_id;
            next_id = next_id.saturating_add(1);
            id
        };
        if id <= 0 || !used.insert(id) {
            return Err(fail(path, "contains duplicate or invalid stable skill IDs"));
        }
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
        tx.execute(
            "INSERT INTO source_digests VALUES(?1,?2)",
            params![id, manifest.file_md5[&record.file]],
        )
        .map_err(|error| fail(path, &format!("digest insertion failed: {error}")))?;
        tx.execute(
            "INSERT INTO skill_vectors(skill_id,embedding) VALUES(?1,?2)",
            params![id, vector_bytes(&record.embedding)],
        )
        .map_err(|error| fail(path, &format!("vector insertion failed: {error}")))?;
        tx.execute(
            "INSERT INTO skill_fts(rowid,description) VALUES(?1,?2)",
            params![id, record.description],
        )
        .map_err(|error| fail(path, &format!("lexical insertion failed: {error}")))?;
    }
    for key in MANDATORY {
        let description = match key {
            "embedding_parameters" => "Embedding identity used to build this snapshot",
            "built_at" => "Snapshot build time in RFC3339 UTC",
            "skill_count" => "Number of skill records",
            "extension_name" => "Required SQLite vector extension",
            "extension_version" => "Pinned SQLite vector extension version",
            _ => "Resolved dense retrieval and lexical profile",
        };
        tx.execute(
            "INSERT INTO metadata_keys VALUES(?1,1,?2)",
            params![key, description],
        )
        .map_err(|error| fail(path, &error.to_string()))?;
    }
    if manifest.description.is_some() {
        tx.execute(
            "INSERT INTO metadata_keys VALUES('description',0,'Human description of the indexed skill repository')",
            [],
        )
        .map_err(|error| fail(path, &error.to_string()))?;
    }
    let entries = [
        (
            "embedding_parameters",
            manifest.embedding_parameters.clone(),
        ),
        ("built_at", json!(manifest.built_at)),
        ("skill_count", json!(records.len())),
        ("extension_name", json!("sqlite-vec")),
        ("extension_version", json!(EXTENSION_VERSION)),
        ("retrieval_profile", profile(dimensions)),
    ];
    for (key, value) in entries {
        tx.execute(
            "INSERT INTO metadata VALUES(?1,?2)",
            params![key, value.to_string()],
        )
        .map_err(|error| fail(path, &error.to_string()))?;
    }
    if let Some(description) = &manifest.description {
        tx.execute(
            "INSERT INTO metadata VALUES('description',?1)",
            [json!(description).to_string()],
        )
        .map_err(|error| fail(path, &error.to_string()))?;
    }
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)
        .map_err(|error| fail(path, &error.to_string()))?;
    tx.commit()
        .map_err(|error| fail(path, &format!("commit failed: {error}")))?;
    connection.close().map_err(|(_, error)| {
        fail(
            path,
            &format!("writer connection could not be closed: {error}"),
        )
    })?;
    read(path).map(|_| ())
}

/// Read and validate a self-contained schema-5 SQLite snapshot.
pub fn read(path: &Path) -> Result<(Manifest, Vec<SkillRecord>), String> {
    register_extension();
    if !path.is_file() {
        return Err(fail(path, "does not exist or is not a file"));
    }
    for suffix in ["-wal", "-shm", "-journal"] {
        if path
            .with_file_name(format!(
                "{}{}",
                path.file_name().unwrap_or_default().to_string_lossy(),
                suffix
            ))
            .exists()
        {
            return Err(fail(
                path,
                "has a SQLite sidecar and is not a standalone snapshot",
            ));
        }
    }
    let header = std::fs::read(path).map_err(|error| fail(path, &error.to_string()))?;
    if header.len() < 20 || header[18] != 1 || header[19] != 1 {
        return Err(fail(path, "is not a standalone rollback-journal database"));
    }
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|error| fail(path, &format!("could not be opened read-only: {error}")))?;
    connection
        .execute_batch("BEGIN DEFERRED")
        .map_err(|error| fail(path, &format!("could not start a consistent read: {error}")))?;
    let version: u32 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|error| fail(path, &error.to_string()))?;
    if version != SCHEMA_VERSION {
        return Err(fail(
            path,
            &format!(
                "uses schema version {version}, but this writer needs version {SCHEMA_VERSION} (agent scopes)"
            ),
        ));
    }
    let extension: String = connection
        .query_row("SELECT vec_version()", [], |row| row.get(0))
        .map_err(|error| fail(path, &format!("sqlite-vec is unavailable: {error}")))?;
    if extension.trim_start_matches('v') != EXTENSION_VERSION {
        return Err(fail(path, "uses an incompatible sqlite-vec version"));
    }
    let integrity: String = connection
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|error| fail(path, &error.to_string()))?;
    if integrity != "ok" {
        return Err(fail(path, "failed SQLite structural integrity validation"));
    }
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
    if MANDATORY.iter().any(|key| !values.contains_key(*key))
        || values["extension_name"] != "sqlite-vec"
        || values["extension_version"] != EXTENSION_VERSION
    {
        return Err(fail(
            path,
            "is missing required metadata or has an incompatible extension identity",
        ));
    }
    validate_dictionary(&connection, &values, path)?;
    if values
        .get("description")
        .is_some_and(|description| !description.is_string())
    {
        return Err(fail(path, "contains a non-string index description"));
    }
    let dimensions = values["retrieval_profile"]["dimensions"]
        .as_u64()
        .unwrap_or(0) as usize;
    if dimensions == 0 || values["retrieval_profile"] != profile(dimensions) {
        return Err(fail(path, "uses an incompatible storage profile"));
    }
    validate_tables(&connection, path, dimensions)?;
    let count = values["skill_count"].as_u64().unwrap_or(u64::MAX) as usize;
    let mut records = Vec::new();
    let mut digests = BTreeMap::new();
    let mut stmt = connection.prepare("SELECT s.skill_id,s.name,s.description,s.file,s.embedding_text,s.nested,s.duplicate,d.md5,v.embedding,f.description,s.agent FROM skills s JOIN source_digests d USING(skill_id) JOIN skill_vectors v USING(skill_id) JOIN skill_fts f ON f.rowid=s.skill_id ORDER BY s.file").map_err(|error| fail(path, &error.to_string()))?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                SkillRecord {
                    name: row.get(1)?,
                    description: row.get(2)?,
                    file: row.get(3)?,
                    embedding_text: row.get(4)?,
                    nested: false,
                    duplicate: false,
                    agent: row.get(10)?,
                    embedding: {
                        let bytes: Vec<u8> = row.get(8)?;
                        if !bytes.len().is_multiple_of(4) {
                            return Err(rusqlite::Error::InvalidQuery);
                        }
                        bytes
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|chunk| f32::from_le_bytes(*chunk))
                            .collect()
                    },
                },
                row.get::<_, i64>(5)?,
                row.get::<_, i64>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(9)?,
            ))
        })
        .map_err(|error| fail(path, &error.to_string()))?;
    for row in rows {
        let (skill_id, mut record, nested, duplicate, digest, lexical) =
            row.map_err(|error| fail(path, &error.to_string()))?;
        if skill_id <= 0 {
            return Err(fail(path, "contains a non-positive skill ID"));
        }
        if !(0..=1).contains(&nested) || !(0..=1).contains(&duplicate) {
            return Err(fail(
                path,
                "contains non-boolean skill classification flags",
            ));
        }
        if record
            .agent
            .as_deref()
            .is_some_and(|agent| !valid_agent(agent))
        {
            return Err(fail(path, "contains an invalid agent name"));
        }
        record.nested = nested == 1;
        record.duplicate = duplicate == 1;
        if lexical != record.description
            || record.embedding.len() != dimensions
            || record.embedding.iter().any(|v| !v.is_finite())
        {
            return Err(fail(
                path,
                "contains inconsistent lexical content or invalid vector data",
            ));
        }
        if record.name.trim().is_empty()
            || record.description.trim().is_empty()
            || !valid_skill_path(&record.file)
        {
            return Err(fail(
                path,
                "contains an invalid skill name, description, or source path",
            ));
        }
        if digest.len() != 32 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(fail(path, "contains an invalid source digest"));
        }
        digests.insert(record.file.clone(), digest);
        records.push(record);
    }
    let skill_count: usize = connection
        .query_row("SELECT count(*) FROM skills", [], |row| row.get(0))
        .map_err(|error| fail(path, &error.to_string()))?;
    if records.len() != count || digests.len() != count || skill_count != count {
        return Err(fail(
            path,
            "has inconsistent skill, vector, or digest row counts",
        ));
    }
    let fts_count: usize = connection
        .query_row("SELECT count(*) FROM skill_fts", [], |row| row.get(0))
        .map_err(|error| fail(path, &error.to_string()))?;
    let vector_count: usize = connection
        .query_row("SELECT count(*) FROM skill_vectors", [], |row| row.get(0))
        .map_err(|error| fail(path, &error.to_string()))?;
    let digest_count: usize = connection
        .query_row("SELECT count(*) FROM source_digests", [], |row| row.get(0))
        .map_err(|error| fail(path, &error.to_string()))?;
    if [fts_count, vector_count, digest_count] != [count, count, count] {
        return Err(fail(
            path,
            "contains orphan lexical, vector, or digest rows",
        ));
    }
    let built_at = values["built_at"].as_str().unwrap_or_default().to_owned();
    let manifest = Manifest {
        schema_version: SCHEMA_VERSION,
        embedding_parameters: values["embedding_parameters"].clone(),
        built_at,
        skill_count: count,
        skills_md5: String::new(),
        file_md5: digests,
        description: values
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_owned),
    };
    if !valid_db_metadata(&manifest, &records, dimensions) {
        return Err(fail(
            path,
            "contains invalid build time or embedding identity",
        ));
    }
    Ok((manifest, records))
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
        if !(0..=1).contains(&mandatory) || description.trim().is_empty() {
            return Err(fail(
                path,
                "contains an invalid metadata dictionary definition",
            ));
        }
        if mandatory == 1 && !MANDATORY.contains(&key.as_str()) {
            return Err(fail(path, "requires an unsupported metadata key"));
        }
        definitions.insert(key, mandatory == 1);
    }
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
    let identity = &manifest.embedding_parameters;
    let endpoint_valid = if matches!(identity["provider"].as_str(), Some("local" | "cli")) {
        identity.get("endpoint").is_none()
    } else {
        identity.get("endpoint").is_some()
    };
    let utc = chrono::DateTime::parse_from_rfc3339(&manifest.built_at)
        .is_ok_and(|time| time.offset().local_minus_utc() == 0);
    utc && endpoint_valid
        && identity["preprocessing_version"].as_u64() == Some(2)
        && identity["dimensions"]
            .as_u64()
            .is_none_or(|size| size as usize == dimensions)
        && records.iter().all(|record| valid_skill_path(&record.file))
        && index::valid_metadata(manifest, records)
}

fn valid_skill_path(path: &str) -> bool {
    if path.contains('\\') || !path.ends_with("/SKILL.md") {
        return false;
    }
    let relative = if let Some(path) = path.strip_prefix('/') {
        path
    } else if path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && path.as_bytes().get(1) == Some(&b':')
        && path.as_bytes().get(2) == Some(&b'/')
    {
        &path[3..]
    } else {
        return false;
    };
    relative
        .split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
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
