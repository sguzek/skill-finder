//! Schema 1 database fixtures written directly with rusqlite and sqlite-vec.
#![allow(dead_code)]

use rusqlite::Connection;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// One skill row of a fixture index.
#[derive(Clone)]
pub struct Row {
    pub name: &'static str,
    pub description: &'static str,
    pub file: String,
    pub nested: bool,
    pub agent: Option<&'static str>,
    pub embedding: Vec<f32>,
}

impl Row {
    pub fn global(name: &'static str, embedding: Vec<f32>) -> Self {
        Self::new(name, None, false, embedding)
    }

    pub fn agent(name: &'static str, agent: &'static str, embedding: Vec<f32>) -> Self {
        Self::new(name, Some(agent), false, embedding)
    }

    pub fn new(
        name: &'static str,
        agent: Option<&'static str>,
        nested: bool,
        embedding: Vec<f32>,
    ) -> Self {
        let scope = agent.map_or("global".to_owned(), |a| format!(".{a}"));
        Self {
            name,
            description: "Fixture description",
            file: format!("D:/skills/{scope}/{name}/SKILL.md"),
            nested,
            agent,
            embedding,
        }
    }

    pub fn nested(mut self) -> Self {
        self.nested = true;
        self
    }
}

pub const MODEL: &str = "ibm-granite/granite-embedding-small-english-r2";
pub const DIMENSIONS: usize = 384;

/// Complete identity for fixture indexes, with an optionally different embedding dimension.
pub fn identity(dimensions: usize) -> Value {
    json!({"model":MODEL,"preprocessing_version":2,"dimensions":dimensions})
}

fn register_vec() {
    type ExtensionInit = unsafe extern "C" fn(
        *mut rusqlite::ffi::sqlite3,
        *mut *mut std::ffi::c_char,
        *const rusqlite::ffi::sqlite3_api_routines,
    ) -> std::ffi::c_int;
    let init: ExtensionInit =
        unsafe { std::mem::transmute(sqlite_vec::sqlite3_vec_init as *const ()) };
    unsafe {
        rusqlite::ffi::sqlite3_auto_extension(Some(init));
    }
}

fn write_schema(path: &Path, rows: &[Row], version: i64, with_agent: bool) {
    register_vec();
    let dims = rows.first().map_or(DIMENSIONS, |row| row.embedding.len());
    let c = Connection::open(path).unwrap();
    let agent_column = if with_agent { ",agent TEXT" } else { "" };
    c.execute_batch(&format!(
        "PRAGMA user_version={version}; CREATE TABLE metadata(key TEXT PRIMARY KEY,value TEXT NOT NULL); CREATE TABLE metadata_keys(key TEXT PRIMARY KEY,mandatory INTEGER NOT NULL,description TEXT NOT NULL); CREATE TABLE skills(skill_id INTEGER PRIMARY KEY,name TEXT NOT NULL,description TEXT NOT NULL,file TEXT UNIQUE NOT NULL,embedding_text TEXT NOT NULL,nested INTEGER NOT NULL,duplicate INTEGER NOT NULL{agent_column}); CREATE VIRTUAL TABLE skill_vectors USING vec0(skill_id INTEGER PRIMARY KEY,embedding float[{dims}] distance_metric=cosine);"
    ))
    .unwrap();
    let values = [
        ("embedding_parameters", identity(dims), "fixture"),
        ("built_at", json!("2026-11-12T12:00:00Z"), "fixture"),
        ("skill_count", json!(rows.len()), "fixture"),
        ("extension_name", json!("sqlite-vec"), "fixture"),
        ("extension_version", json!("0.1.9"), "fixture"),
        (
            "retrieval_profile",
            json!({"version":1,"representation":"dense_f32","dimensions":dims,"metric":"cosine","aggregation":"single_vector","preprocessing_version":2}),
            "Resolved dense retrieval profile",
        ),
    ];
    for (k, v, description) in values {
        let text = v.to_string();
        c.execute("INSERT INTO metadata VALUES(?1,?2)", [k, text.as_str()])
            .unwrap();
        c.execute(
            "INSERT INTO metadata_keys VALUES(?1,1,?2)",
            [k, description],
        )
        .unwrap();
    }
    for (i, row) in rows.iter().enumerate() {
        let id = i as i64 + 1;
        if with_agent {
            c.execute(
                "INSERT INTO skills(skill_id,name,description,file,embedding_text,nested,duplicate,agent) VALUES(?1,?2,?3,?4,?3,?5,0,?6)",
                rusqlite::params![id, row.name, row.description, row.file, row.nested as i64, row.agent],
            )
            .unwrap();
        } else {
            c.execute(
                "INSERT INTO skills(skill_id,name,description,file,embedding_text,nested,duplicate) VALUES(?1,?2,?3,?4,?3,?5,0)",
                rusqlite::params![id, row.name, row.description, row.file, row.nested as i64],
            )
            .unwrap();
        }
        let blob: Vec<u8> = row.embedding.iter().flat_map(|v| v.to_le_bytes()).collect();
        c.execute(
            "INSERT INTO skill_vectors(skill_id,embedding) VALUES(?1,?2)",
            rusqlite::params![id, blob],
        )
        .unwrap();
    }
}

/// Write a schema 1 index with the given application version.
pub fn write_with_version(path: &Path, rows: &[Row], version: i64) {
    write_schema(path, rows, version, true);
}

/// Write a malformed schema 1 index whose `skills` table omits the `agent` column.
pub fn write_without_agent_column(path: &Path, rows: &[Row]) {
    write_schema(path, rows, 1, false);
}

/// Write a current (schema 1) index.
pub fn write(path: &Path, rows: &[Row]) {
    write_with_version(path, rows, 1);
}

/// Extend a short test vector to the application's embedding dimension.
pub fn granite_vector(values: &[f32]) -> Vec<f32> {
    let mut vector = values.to_vec();
    vector.resize(DIMENSIONS, 0.0);
    vector
}

/// Locate the built-in cache next to the selected index.
pub fn model_path(index_directory: &Path) -> PathBuf {
    index_directory
        .join("models")
        .join("ibm-granite_granite-embedding-small-english-r2")
}

/// Place model artifacts in an isolated test cache for opt-in inference checks.
pub fn install_cached_model(index_directory: &Path) {
    let root = std::env::var_os("SKILL_FINDER_GRANITE_SMOKE_ROOT")
        .expect("set SKILL_FINDER_GRANITE_SMOKE_ROOT to a directory containing models/");
    let source = model_path(Path::new(&root));
    link_cache(&source, &model_path(index_directory));
}

fn link_cache(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let source = entry.path();
        let destination = destination.join(entry.file_name());
        if source.is_dir() {
            link_cache(&source, &destination);
        } else {
            let source = source.canonicalize().unwrap();
            if fs::hard_link(&source, &destination).is_err() {
                fs::copy(source, destination).unwrap();
            }
        }
    }
}
