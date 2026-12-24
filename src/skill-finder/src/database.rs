//! Read and validate the current SQLite publication format.
//!
//! The index is one SQLite file. A search trusts it completely once it is loaded, so this file
//! is the gate: it checks the file header, the schema version, the table layout, the metadata
//! dictionary, the integrity of the data and every skill row and vector. Any doubt gives an
//! error that tells the user to rebuild the index. It must open the file read-only and must
//! never repair, migrate or write to it. Writing the index is the job of the `indexing` module.
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::Value;
use std::{path::Path, rc::Rc};

/// Metadata keys that every current publication must contain. The same keys must be marked
/// mandatory in the dictionary table, and no other key may be.
const REQUIRED_KEYS: [&str; 6] = [
    "embedding_parameters",
    "built_at",
    "skill_count",
    "extension_name",
    "extension_version",
    "retrieval_profile",
];

/// One skill row, as read from the database: id, name, description, file, embedding text,
/// nested flag, duplicate flag and agent. Flags are stored as 0 or 1.
type SkillRow = (
    i64,
    String,
    String,
    String,
    String,
    i64,
    i64,
    Option<String>,
);

/// One dictionary row: key, mandatory flag, whether a value exists, description.
type DictionaryRow = (String, i64, bool, String);

/// Opens a published database without granting SQLite any write capability.
///
/// The checks run from cheap to expensive and stop at the first failure: file shape, schema
/// version, structure, dictionary, integrity, identity metadata, vector extension, retrieval
/// profile, vector table, then the records. The open connection is returned so that the
/// snapshot keeps reading one consistent state of the file.
pub fn open(
    path: &Path,
) -> Result<(Vec<super::snapshot::SkillRecord>, Value, Rc<Connection>), String> {
    // The file is checked before SQLite opens it, because opening could create or replay
    // journal files and change what the user published.
    reject_sidecars_or_wal(path)?;
    register_vec(path)?;
    let connection = open_read_only(path)?;
    let version = read_schema_version(&connection, path)?;
    check_schema_version(version, path)?;
    validate_structure(&connection, path)?;
    validate_dictionary(&connection, path)?;
    validate_integrity(&connection, path)?;
    let parameters = read_metadata(&connection, path, "embedding_parameters")?;
    let built_at = read_metadata(&connection, path, "built_at")?;
    let count = read_metadata(&connection, path, "skill_count")?;
    check_identity_metadata(&parameters, &built_at, &count, path)?;
    let required_extension = read_required_extension(&connection, path)?;
    let available_extension = read_available_extension(&connection, path)?;
    check_vector_extension(
        &connection,
        path,
        &required_extension,
        available_extension.trim_start_matches('v'),
    )?;
    let profile = read_metadata(&connection, path, "retrieval_profile")?;
    let dims = profile_dimensions(&profile, path)?;
    check_profile(&profile, &parameters, dims, path)?;
    check_vector_table(&connection, path, dims)?;
    let expected = count
        .as_u64()
        .ok_or_else(|| crate::errors::index_file(path))?;
    crate::indexing::database::saved_roots(&connection, path)?;
    let records = read_records(&connection, path, dims as usize, expected as usize)?;
    crate::snapshot::validate_records(&records)
        .map_err(|()| crate::errors::selected_records(path))?;
    Ok((records, parameters, Rc::new(connection)))
}

/// Read the optional index description from the already-open snapshot connection.
pub fn read_description(connection: &Connection, path: &Path) -> Result<Option<String>, String> {
    let raw: Option<String> = connection
        .query_row(
            "SELECT value FROM metadata WHERE key='description'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| crate::errors::index_file(path))?;
    raw.map(|raw| {
        let value: Value =
            serde_json::from_str(&raw).map_err(|_| crate::errors::index_file(path))?;
        value
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| crate::errors::index_file(path))
    })
    .transpose()
}

/// Opens the file read-only and turns on query-only mode.
///
/// The open transaction is deferred and kept, so every later read sees the same state even
/// if another program replaces the file. Two safeguards (open flag and pragma) are used on
/// purpose: a search must not be able to change the index.
fn open_read_only(path: &Path) -> Result<Connection, String> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| crate::errors::selected_missing(path))?;
    connection
        .execute_batch("PRAGMA query_only=ON; BEGIN DEFERRED;")
        .map_err(|_| crate::errors::recovery(path))?;
    Ok(connection)
}

/// Reads the application schema version stored in the file header (`user_version`).
fn read_schema_version(connection: &Connection, path: &Path) -> Result<i64, String> {
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(|_| crate::errors::index_file(path))?;
    Ok(version)
}

/// Accepts only the current application schema version.
fn check_schema_version(version: i64, path: &Path) -> Result<(), String> {
    if version != i64::from(crate::indexing::index::SCHEMA_VERSION) {
        return Err(crate::errors::selected_database_schema(path, version));
    }
    Ok(())
}

/// Reads one metadata value and parses it as JSON.
fn read_metadata(connection: &Connection, path: &Path, key: &str) -> Result<Value, String> {
    let raw: Option<String> = connection
        .query_row("SELECT value FROM metadata WHERE key=?1", [key], |r| {
            r.get(0)
        })
        .optional()
        .map_err(|_| crate::errors::index_file(path))?;
    serde_json::from_str(
        raw.as_deref()
            .ok_or_else(|| crate::errors::index_file(path))?,
    )
    .map_err(|_| crate::errors::index_file(path))
}

/// Checks the parameter object, the build timestamp and the record count.
fn check_identity_metadata(
    parameters: &Value,
    built_at: &Value,
    count: &Value,
    path: &Path,
) -> Result<(), String> {
    if !crate::encoder::valid_identity(parameters)
        || !built_at
            .as_str()
            .is_some_and(crate::snapshot::valid_timestamp)
        || !count.as_u64().is_some()
    {
        return Err(crate::errors::index_file(path));
    }
    Ok(())
}

/// Reads the sqlite-vec version that the publication was built with.
fn read_required_extension(connection: &Connection, path: &Path) -> Result<String, String> {
    read_metadata(connection, path, "extension_version")?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| crate::errors::index_file(path))
}

/// Reads the sqlite-vec version that this finder provides.
/// The extension does the vector storage. A different version could read the table in a
/// different way, so the versions must match.
fn read_available_extension(connection: &Connection, path: &Path) -> Result<String, String> {
    connection
        .query_row("SELECT vec_version()", [], |r| r.get(0))
        .map_err(|_| crate::errors::capability(path, "sqlite-vec 0.1.9"))
}

/// Checks that the stored extension name and version match this finder.
fn check_vector_extension(
    connection: &Connection,
    path: &Path,
    required: &str,
    available: &str,
) -> Result<(), String> {
    let name = read_metadata(connection, path, "extension_name")?;
    if name.as_str() != Some("sqlite-vec") || required != available {
        return Err(crate::errors::vector_version(path, required, available));
    }
    Ok(())
}

/// Reads the vector dimensions from the retrieval profile, which must be positive.
fn profile_dimensions(profile: &Value, path: &Path) -> Result<u64, String> {
    profile["dimensions"]
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or_else(|| crate::errors::index_file(path))
}

/// Checks the retrieval profile and the parameters that must agree with it.
///
/// The profile says how vectors were made and compared (dense, one vector per skill, cosine).
/// Search implements exactly that, so any other profile is refused.
fn check_profile(
    profile: &Value,
    parameters: &Value,
    dims: u64,
    path: &Path,
) -> Result<(), String> {
    if !profile_has_six_fields(profile)
        || !profile_identity_matches(profile)
        || !profile_search_matches(profile)
        || !parameters_match_profile(parameters, profile, dims)
    {
        return Err(crate::errors::index_file(path));
    }
    Ok(())
}

/// Checks that the retrieval profile has exactly six fields.
fn profile_has_six_fields(profile: &Value) -> bool {
    profile.as_object().is_some_and(|m| m.len() == 6)
}

/// Checks the version, representation and metric of the retrieval profile.
fn profile_identity_matches(profile: &Value) -> bool {
    profile["version"] == 1
        && profile["representation"] == "dense_f32"
        && profile["metric"] == "cosine"
}

/// Checks the aggregation of the profile.
fn profile_search_matches(profile: &Value) -> bool {
    profile["aggregation"] == "single_vector"
}

/// Checks that the stored parameters agree with the profile dimensions and preprocessing.
fn parameters_match_profile(parameters: &Value, profile: &Value, dims: u64) -> bool {
    parameters["dimensions"].as_u64() == Some(dims)
        && parameters["preprocessing_version"] == profile["preprocessing_version"]
}

/// Checks that the stored vector table declares the profile dimensions.
fn check_vector_table(connection: &Connection, path: &Path, dims: u64) -> Result<(), String> {
    let sql: String = connection
        .query_row(
            "SELECT sql FROM sqlite_master WHERE name='skill_vectors'",
            [],
            |r| r.get(0),
        )
        .map_err(|_| crate::errors::index_file(path))?;
    if !sql.to_ascii_lowercase().contains(&format!("float[{dims}]")) {
        return Err(crate::errors::index_file(path));
    }
    Ok(())
}

/// Rejects a file that is not a plain SQLite database, or that has companion files.
///
/// A journal, write-ahead log or shared-memory file means that a build was interrupted or is
/// running. The main file alone may then be incomplete, so the user must recover first.
fn reject_sidecars_or_wal(path: &Path) -> Result<(), String> {
    check_plain_header(path)?;
    check_no_sidecars(path)
}

/// Checks the SQLite header bytes that show a rollback-journal database.
/// Bytes 18 and 19 are the file format versions. Value 1 means rollback journal. Value 2
/// means write-ahead log mode, which needs companion files that a published index must not have.
fn check_plain_header(path: &Path) -> Result<(), String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|_| crate::errors::selected_missing(path))?;
    if !file.metadata().is_ok_and(|metadata| metadata.is_file()) {
        return Err(crate::errors::selected_missing(path));
    }
    let mut header = [0u8; 20];
    if file.read_exact(&mut header).is_err() || &header[..16] != b"SQLite format 3\0" {
        return Err(crate::errors::index_file(path));
    }
    if header[18..20] != [1, 1] {
        return Err(crate::errors::recovery(path));
    }
    Ok(())
}

/// Rejects a journal, write-ahead log or shared-memory file next to the database.
fn check_no_sidecars(path: &Path) -> Result<(), String> {
    let base = path.as_os_str().to_os_string();
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut candidate = base.clone();
        candidate.push(suffix);
        if Path::new(&candidate)
            .try_exists()
            .map_err(|_| crate::errors::recovery(path))?
        {
            return Err(crate::errors::recovery(path));
        }
    }
    Ok(())
}

/// Registers the bundled sqlite-vec extension once per process. Both the reader and the
/// indexer use it.
///
/// `OnceLock` makes the registration happen one time only, and keeps its result.
pub(crate) fn register_vec(path: &Path) -> Result<(), String> {
    // Register the bundled trusted implementation before opening this connection.
    // `unsafe` is needed because SQLite's registration function takes a raw C function
    // pointer. The `sqlite_vec` crate exports its entry point with a plain pointer type, so a
    // cast to the expected C signature is required. It is safe here because that entry point
    // really has this signature and is compiled into this program itself.
    static REGISTERED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let ok = *REGISTERED.get_or_init(|| unsafe {
        type ExtensionInit = unsafe extern "C" fn(
            *mut rusqlite::ffi::sqlite3,
            *mut *mut std::ffi::c_char,
            *const rusqlite::ffi::sqlite3_api_routines,
        ) -> std::ffi::c_int;
        let init: ExtensionInit = std::mem::transmute(sqlite_vec::sqlite3_vec_init as *const ());
        rusqlite::ffi::sqlite3_auto_extension(Some(init)) == rusqlite::ffi::SQLITE_OK
    });
    if ok {
        Ok(())
    } else {
        Err(crate::errors::capability(path, "sqlite-vec 0.1.9"))
    }
}

/// Checks that each required table exists with the expected storage declaration.
/// The `LIMIT 0` queries return zero rows. They only prove that the expected columns exist.
fn validate_structure(c: &Connection, p: &Path) -> Result<(), String> {
    for (name, sql) in [
        ("metadata", "SELECT key,value FROM metadata LIMIT 0"),
        (
            "metadata_keys",
            "SELECT key,mandatory,description FROM metadata_keys LIMIT 0",
        ),
        (
            "skills",
            "SELECT skill_id,name,description,file,embedding_text,nested,duplicate,agent FROM skills LIMIT 0",
        ),
        (
            "skill_vectors",
            "SELECT skill_id,embedding FROM skill_vectors LIMIT 0",
        ),
    ] {
        check_table(c, p, name, sql)?;
    }
    Ok(())
}

/// Checks one table: it must prepare, declare its storage kind and carry its options.
fn check_table(c: &Connection, p: &Path, name: &str, sql: &str) -> Result<(), String> {
    c.prepare(sql).map_err(|_| crate::errors::index_file(p))?;
    let declaration = read_declaration(c, p, name)?;
    if !declaration.contains(required_keyword(name)) {
        return Err(crate::errors::index_file(p));
    }
    if !has_required_options(name, &declaration) {
        return Err(crate::errors::index_file(p));
    }
    Ok(())
}

/// Reads the lowercase schema declaration of one table.
fn read_declaration(c: &Connection, p: &Path, name: &str) -> Result<String, String> {
    let declaration: Option<String> = c
        .query_row("SELECT sql FROM sqlite_master WHERE name=?1", [name], |r| {
            r.get(0)
        })
        .optional()
        .map_err(|_| crate::errors::index_file(p))?;
    let declaration = declaration
        .ok_or_else(|| crate::errors::index_file(p))?
        .to_ascii_lowercase();
    Ok(declaration)
}

/// Returns the keyword that a declaration of this table must contain.
fn required_keyword(name: &str) -> &'static str {
    match name {
        "skill_vectors" => "using vec0",
        _ => "create table",
    }
}

/// Checks the options that a vector table declaration must contain.
fn has_required_options(name: &str, declaration: &str) -> bool {
    match name {
        "skill_vectors" => {
            declaration.contains("float[") && declaration.contains("distance_metric=cosine")
        }
        _ => true,
    }
}

/// Checks the metadata dictionary: its keys, flags, descriptions and stored values.
fn validate_dictionary(c: &Connection, p: &Path) -> Result<(), String> {
    let keys = read_dictionary_keys(c, p)?;
    if REQUIRED_KEYS.iter().any(|key| !keys.contains(*key)) {
        return Err(crate::errors::index_file(p));
    }
    check_no_extra_metadata(c, p)?;
    check_metadata_is_json(c, p)
}

/// Reads every dictionary row, checks each one and returns the set of keys.
fn read_dictionary_keys(
    c: &Connection,
    p: &Path,
) -> Result<std::collections::HashSet<String>, String> {
    let mut stmt = c.prepare("SELECT k.key,k.mandatory,m.key IS NOT NULL,k.description FROM metadata_keys k LEFT JOIN metadata m USING(key)").map_err(|_|crate::errors::index_file(p))?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, bool>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .map_err(|_| crate::errors::index_file(p))?;
    let mut keys = std::collections::HashSet::new();
    for row in rows {
        let row: DictionaryRow = row.map_err(|_| crate::errors::index_file(p))?;
        check_dictionary_row(&mut keys, row, p)?;
    }
    Ok(keys)
}

/// Checks one dictionary row: a new key, a valid flag and a non-blank description.
fn check_dictionary_row(
    keys: &mut std::collections::HashSet<String>,
    row: DictionaryRow,
    p: &Path,
) -> Result<(), String> {
    let (key, mandatory, has_value, description) = row;
    if !keys.insert(key.clone())
        || !dictionary_flags_match(&key, mandatory, has_value)
        || description.trim().is_empty()
    {
        return Err(crate::errors::index_file(p));
    }
    Ok(())
}

/// Checks that a mandatory flag is 0 or 1, that a mandatory key has a value, and
/// that exactly the required keys are mandatory.
fn dictionary_flags_match(key: &str, mandatory: i64, has_value: bool) -> bool {
    matches!(mandatory, 0 | 1)
        && (has_value || mandatory != 1)
        && (REQUIRED_KEYS.contains(&key) == (mandatory == 1))
}

/// Checks that every stored metadata key is listed in the dictionary.
fn check_no_extra_metadata(c: &Connection, p: &Path) -> Result<(), String> {
    let extra: i64 = c
        .query_row("SELECT count(*) FROM metadata m LEFT JOIN metadata_keys k USING(key) WHERE k.key IS NULL",[],|r|r.get(0))
        .map_err(|_| crate::errors::index_file(p))?;
    if extra != 0 {
        return Err(crate::errors::index_file(p));
    }
    Ok(())
}

/// Checks that every stored metadata value is valid JSON.
fn check_metadata_is_json(c: &Connection, p: &Path) -> Result<(), String> {
    let mut values = c
        .prepare("SELECT value FROM metadata")
        .map_err(|_| crate::errors::index_file(p))?;
    let rows = values
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|_| crate::errors::index_file(p))?;
    for row in rows {
        let text = row.map_err(|_| crate::errors::index_file(p))?;
        serde_json::from_str::<Value>(&text).map_err(|_| crate::errors::index_file(p))?;
    }
    Ok(())
}

/// Runs SQLite's own quick integrity check, then checks that every skill row has exactly one
/// vector row and every vector row has a skill row. The two tables are separate, so only
/// this check ties them together.
fn validate_integrity(c: &Connection, p: &Path) -> Result<(), String> {
    let check: String = c
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(|_| crate::errors::index_file(p))?;
    if check != "ok" {
        return Err(crate::errors::index_file(p));
    }
    for sql in [
        "SELECT count(*) FROM skills s LEFT JOIN skill_vectors v USING(skill_id) WHERE v.skill_id IS NULL",
        "SELECT count(*) FROM skill_vectors v LEFT JOIN skills s USING(skill_id) WHERE s.skill_id IS NULL",
    ] {
        let n: i64 = c
            .query_row(sql, [], |r| r.get(0))
            .map_err(|_| crate::errors::index_file(p))?;
        if n != 0 {
            return Err(crate::errors::selected_records(p));
        }
    }
    Ok(())
}

/// Reads every skill row and returns the records, which must match the expected count.
fn read_records(
    c: &Connection,
    p: &Path,
    dims: usize,
    expected: usize,
) -> Result<Vec<super::snapshot::SkillRecord>, String> {
    let mut stmt = c.prepare("SELECT s.skill_id,s.name,s.description,s.file,s.embedding_text,s.nested,s.duplicate,s.agent FROM skills s ORDER BY s.skill_id").map_err(|_| crate::errors::index_file(p))?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, Option<String>>(7)?,
            ))
        })
        .map_err(|_| crate::errors::index_file(p))?;
    let mut out = Vec::new();
    for row in rows {
        let row: SkillRow = row.map_err(|_| crate::errors::index_file(p))?;
        out.push(build_record(c, p, dims, row)?);
    }
    if out.len() != expected {
        return Err(crate::errors::selected_records(p));
    }
    Ok(out)
}

/// Checks one skill row, then reads its vector into a record.
fn build_record(
    c: &Connection,
    p: &Path,
    dims: usize,
    row: SkillRow,
) -> Result<super::snapshot::SkillRecord, String> {
    let (id, name, description, file, embedding_text, nested, duplicate, agent) = row;
    if embedding_text.trim().is_empty()
        || !valid_row(
            id,
            &name,
            &description,
            &file,
            nested,
            duplicate,
            agent.as_deref(),
        )
    {
        return Err(crate::errors::selected_records(p));
    }
    let embedding = read_embedding(c, p, id, dims)?;
    Ok(super::snapshot::SkillRecord {
        name,
        description,
        file,
        embedding_text,
        embedding,
        nested: nested == 1,
        duplicate: duplicate == 1,
        agent,
    })
}

/// Reads one stored vector and checks its byte length and its values.
/// A vector is stored as little-endian 32-bit floats, so its length must be `dims` times 4.
fn read_embedding(c: &Connection, p: &Path, id: i64, dims: usize) -> Result<Vec<f32>, String> {
    let blob: Vec<u8> = c
        .query_row(
            "SELECT embedding FROM skill_vectors WHERE skill_id=?1",
            [id],
            |r| r.get(0),
        )
        .map_err(|_| crate::errors::selected_records(p))?;
    if dims.checked_mul(4) != Some(blob.len()) {
        return Err(crate::errors::selected_records(p));
    }
    let (parts, remainder) = blob.as_chunks::<4>();
    if !remainder.is_empty() {
        return Err(crate::errors::selected_records(p));
    }
    let embedding: Vec<f32> = parts.iter().map(|b| f32::from_le_bytes(*b)).collect();
    if embedding.iter().any(|v| !v.is_finite()) {
        return Err(crate::errors::selected_records(p));
    }
    Ok(embedding)
}

/// A stored file path must follow the portable path rule of the snapshot.
fn valid_path(s: &str) -> bool {
    super::snapshot::valid_absolute_path(s)
}
/// Checks the text columns of one skill row.
fn valid_texts(name: &str, description: &str, file: &str) -> bool {
    !name.trim().is_empty() && !description.trim().is_empty() && valid_path(file)
}

/// Checks one skill row: positive id, non-blank texts, 0 or 1 flags and a valid agent name.
#[allow(clippy::too_many_arguments)]
fn valid_row(
    id: i64,
    name: &str,
    description: &str,
    file: &str,
    nested: i64,
    duplicate: i64,
    agent: Option<&str>,
) -> bool {
    id > 0
        && valid_texts(name, description, file)
        && matches!(nested, 0 | 1)
        && matches!(duplicate, 0 | 1)
        && agent.is_none_or(crate::agent::is_valid_name)
}
