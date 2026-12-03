//! Read and validate the current SQLite publication format.
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::Value;
use std::{path::Path, rc::Rc};

/// Opens a published database without granting SQLite any write capability.
pub fn open(
    path: &Path,
) -> Result<(Vec<super::snapshot::SkillRecord>, Value, Rc<Connection>), String> {
    reject_sidecars_or_wal(path)?;
    register_vec(path)?;
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| crate::errors::selected_missing(path))?;
    connection
        .execute_batch("PRAGMA query_only=ON; BEGIN DEFERRED;")
        .map_err(|_| crate::errors::recovery(path))?;
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(|_| crate::errors::index_file(path))?;
    if version != 5 {
        return Err(crate::errors::selected_database_schema(path, version));
    }
    validate_structure(&connection, path)?;
    validate_dictionary(&connection, path)?;
    validate_integrity(&connection, path)?;
    let meta = |key: &str| -> Result<Value, String> {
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
    };
    let parameters = meta("embedding_parameters")?;
    let built_at = meta("built_at")?;
    let count = meta("skill_count")?;
    if !parameters.is_object()
        || !built_at
            .as_str()
            .is_some_and(crate::snapshot::valid_timestamp)
        || !count.as_u64().is_some()
    {
        return Err(crate::errors::index_file(path));
    }
    let required_extension = meta("extension_version")?
        .as_str()
        .ok_or_else(|| crate::errors::index_file(path))?
        .to_owned();
    let available_extension: String = connection
        .query_row("SELECT vec_version()", [], |r| r.get(0))
        .map_err(|_| crate::errors::capability(path, "sqlite-vec 0.1.9"))?;
    if meta("extension_name")?.as_str() != Some("sqlite-vec")
        || required_extension != available_extension.trim_start_matches('v')
    {
        return Err(crate::errors::vector_version(
            path,
            &required_extension,
            available_extension.trim_start_matches('v'),
        ));
    }
    let profile = meta("retrieval_profile")?;
    let dims = profile["dimensions"]
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or_else(|| crate::errors::index_file(path))?;
    if profile.as_object().is_none_or(|m| m.len() != 7)
        || profile["version"] != 1
        || profile["representation"] != "dense_f32"
        || profile["metric"] != "cosine"
        || profile["aggregation"] != "single_vector"
        || profile["lexical_tokenizer"] != "unicode61"
        || profile["preprocessing_version"] != 2
        || parameters
            .get("dimensions")
            .and_then(Value::as_u64)
            .is_some_and(|n| n != dims)
        || parameters["preprocessing_version"].as_i64() != Some(2)
    {
        return Err(crate::errors::index_file(path));
    }
    crate::snapshot::validate_database_identity(&parameters)
        .map_err(|_| crate::errors::index_file(path))?;
    let vector_sql: String = connection
        .query_row(
            "SELECT sql FROM sqlite_master WHERE name='skill_vectors'",
            [],
            |r| r.get(0),
        )
        .map_err(|_| crate::errors::index_file(path))?;
    if !vector_sql
        .to_ascii_lowercase()
        .contains(&format!("float[{dims}]"))
    {
        return Err(crate::errors::index_file(path));
    }
    let fts_sql: String = connection
        .query_row(
            "SELECT sql FROM sqlite_master WHERE name='skill_fts'",
            [],
            |r| r.get(0),
        )
        .map_err(|_| crate::errors::index_file(path))?;
    let normalized = fts_sql.to_ascii_lowercase().replace(' ', "");
    if !normalized.contains("usingfts5(description,tokenize='unicode61')") {
        return Err(crate::errors::index_file(path));
    }
    let records = read_records(
        &connection,
        path,
        dims as usize,
        count.as_u64().unwrap() as usize,
    )?;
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

fn reject_sidecars_or_wal(path: &Path) -> Result<(), String> {
    let mut file = std::fs::File::open(path).map_err(|_| crate::errors::selected_missing(path))?;
    let mut header = [0u8; 20];
    use std::io::Read;
    if file.read_exact(&mut header).is_err()
        || &header[..16] != b"SQLite format 3\0"
        || header[18] != 1
        || header[19] != 1
    {
        return Err(crate::errors::recovery(path));
    }
    let base = path.as_os_str().to_os_string();
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut candidate = base.clone();
        candidate.push(suffix);
        if Path::new(&candidate).exists() {
            return Err(crate::errors::recovery(path));
        }
    }
    Ok(())
}

fn register_vec(path: &Path) -> Result<(), String> {
    // Register the bundled trusted implementation before opening this connection.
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
            "source_digests",
            "SELECT skill_id,md5 FROM source_digests LIMIT 0",
        ),
        (
            "skill_vectors",
            "SELECT skill_id,embedding FROM skill_vectors LIMIT 0",
        ),
        (
            "skill_fts",
            "SELECT rowid,description FROM skill_fts LIMIT 0",
        ),
    ] {
        c.prepare(sql).map_err(|_| crate::errors::index_file(p))?;
        let declaration: Option<String> = c
            .query_row("SELECT sql FROM sqlite_master WHERE name=?1", [name], |r| {
                r.get(0)
            })
            .optional()
            .map_err(|_| crate::errors::index_file(p))?;
        let declaration = declaration
            .ok_or_else(|| crate::errors::index_file(p))?
            .to_ascii_lowercase();
        let required = match name {
            "skill_vectors" => "using vec0",
            "skill_fts" => "using fts5",
            _ => "create table",
        };
        if !declaration.contains(required) {
            return Err(crate::errors::index_file(p));
        }
        if name == "skill_vectors"
            && (!declaration.contains("float[") || !declaration.contains("distance_metric=cosine"))
        {
            return Err(crate::errors::index_file(p));
        }
        if name == "skill_fts" && !declaration.contains("unicode61") {
            return Err(crate::errors::index_file(p));
        }
    }
    Ok(())
}

fn validate_dictionary(c: &Connection, p: &Path) -> Result<(), String> {
    const REQUIRED: [&str; 6] = [
        "embedding_parameters",
        "built_at",
        "skill_count",
        "extension_name",
        "extension_version",
        "retrieval_profile",
    ];
    let mut stmt=c.prepare("SELECT k.key,k.mandatory,m.key IS NOT NULL,k.description FROM metadata_keys k LEFT JOIN metadata m USING(key)").map_err(|_|crate::errors::index_file(p))?;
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
        let (key, mandatory, has_value, description) =
            row.map_err(|_| crate::errors::index_file(p))?;
        if !keys.insert(key.clone())
            || !matches!(mandatory, 0 | 1)
            || (!has_value && mandatory == 1)
            || (!REQUIRED.contains(&key.as_str()) && mandatory == 1)
            || (REQUIRED.contains(&key.as_str()) && mandatory != 1)
            || description.trim().is_empty()
        {
            return Err(crate::errors::index_file(p));
        }
    }
    if REQUIRED.iter().any(|key| !keys.contains(*key)) {
        return Err(crate::errors::index_file(p));
    }
    let extra:i64=c.query_row("SELECT count(*) FROM metadata m LEFT JOIN metadata_keys k USING(key) WHERE k.key IS NULL",[],|r|r.get(0)).map_err(|_|crate::errors::index_file(p))?;
    if extra != 0 {
        return Err(crate::errors::index_file(p));
    }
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
fn validate_integrity(c: &Connection, p: &Path) -> Result<(), String> {
    let check: String = c
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(|_| crate::errors::index_file(p))?;
    if check != "ok" {
        return Err(crate::errors::index_file(p));
    }
    for sql in [
        "SELECT count(*) FROM skills s LEFT JOIN source_digests d USING(skill_id) WHERE d.skill_id IS NULL",
        "SELECT count(*) FROM source_digests d LEFT JOIN skills s USING(skill_id) WHERE s.skill_id IS NULL",
        "SELECT count(*) FROM skills s LEFT JOIN skill_vectors v USING(skill_id) WHERE v.skill_id IS NULL",
        "SELECT count(*) FROM skill_vectors v LEFT JOIN skills s USING(skill_id) WHERE s.skill_id IS NULL",
        "SELECT count(*) FROM skills s LEFT JOIN skill_fts f ON f.rowid=s.skill_id WHERE f.rowid IS NULL",
        "SELECT count(*) FROM skill_fts f LEFT JOIN skills s ON s.skill_id=f.rowid WHERE s.skill_id IS NULL",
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

fn read_records(
    c: &Connection,
    p: &Path,
    dims: usize,
    expected: usize,
) -> Result<Vec<super::snapshot::SkillRecord>, String> {
    let mut stmt = c.prepare("SELECT s.skill_id,s.name,s.description,s.file,s.embedding_text,s.nested,s.duplicate,s.agent,d.md5 FROM skills s JOIN source_digests d USING(skill_id) ORDER BY s.skill_id").map_err(|_| crate::errors::index_file(p))?;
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
                r.get::<_, String>(8)?,
            ))
        })
        .map_err(|_| crate::errors::index_file(p))?;
    let mut out = Vec::new();
    for row in rows {
        let (id, name, description, file, embedding_text, nested, duplicate, agent, digest) =
            row.map_err(|_| crate::errors::index_file(p))?;
        if !valid_row(
            id,
            &name,
            &description,
            &file,
            nested,
            duplicate,
            agent.as_deref(),
            &digest,
        ) {
            return Err(crate::errors::selected_records(p));
        }
        let blob: Vec<u8> = c
            .query_row(
                "SELECT embedding FROM skill_vectors WHERE skill_id=?1",
                [id],
                |r| r.get(0),
            )
            .map_err(|_| crate::errors::selected_records(p))?;
        if blob.len() != dims * 4 {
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
        let lexical: String = c
            .query_row(
                "SELECT description FROM skill_fts WHERE rowid=?1",
                [id],
                |r| r.get(0),
            )
            .map_err(|_| crate::errors::selected_records(p))?;
        if lexical != description {
            return Err(crate::errors::selected_records(p));
        }
        out.push(super::snapshot::SkillRecord {
            name,
            description,
            file,
            embedding_text,
            embedding,
            nested: nested == 1,
            duplicate: duplicate == 1,
            agent,
        });
    }
    if out.len() != expected {
        return Err(crate::errors::selected_records(p));
    }
    Ok(out)
}
fn valid_path(s: &str) -> bool {
    super::snapshot::valid_absolute_path(s)
}
fn valid_md5(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[allow(clippy::too_many_arguments)]
fn valid_row(
    id: i64,
    name: &str,
    description: &str,
    file: &str,
    nested: i64,
    duplicate: i64,
    agent: Option<&str>,
    digest: &str,
) -> bool {
    id > 0
        && !name.trim().is_empty()
        && !description.trim().is_empty()
        && valid_path(file)
        && valid_md5(digest)
        && matches!(nested, 0 | 1)
        && matches!(duplicate, 0 | 1)
        && agent.is_none_or(crate::search::valid_agent_name)
}
