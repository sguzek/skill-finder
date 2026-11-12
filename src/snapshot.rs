//! Read and validate one immutable published skill-index snapshot.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashSet, fs, path::Path};

const SCHEMA_VERSION: i64 = 2;
const IDENTITY_KEYS: [&str; 9] = [
    "provider",
    "model",
    "endpoint",
    "preprocessing_version",
    "dimensions",
    "query_prefix",
    "document_prefix",
    "document_parameters",
    "query_parameters",
];

/// One indexed skill, including its source metadata and semantic vector.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillRecord {
    /// Skill's display name.
    pub name: String,
    /// Short searchable description.
    pub description: String,
    /// Absolute forward-slash path to the source skill file.
    pub file: String,
    /// Exact normalized text that was embedded during indexing.
    #[serde(default)]
    pub embedding_text: String,
    /// Semantic embedding produced by the indexer's configured provider.
    pub embedding: Vec<f32>,
    /// Whether the skill is nested below the skills root.
    pub nested: bool,
    /// Whether another record was selected as canonical for this name.
    pub duplicate: bool,
}

/// A validated collection of skill records from a matching publication.
#[derive(Debug, Clone)]
pub struct Snapshot {
    /// All valid records, including nested and duplicate skills.
    pub records: Vec<SkillRecord>,
    /// Embedding-space identity from the validated publication.
    pub embedding_parameters: Value,
}

/// Loads a compatible index rooted at `root` and compares its embedding identity.
pub fn load(root: &Path, identity: &Value) -> Result<Snapshot, String> {
    load_snapshot(root, Some(identity))
}

/// Load a complete snapshot for a host-managed embedding session.
pub fn load_for_session(root: &Path) -> Result<Snapshot, String> {
    load_snapshot(root, None)
}

fn load_snapshot(root: &Path, identity: Option<&Value>) -> Result<Snapshot, String> {
    let data_dir = root.join(".index").join("data");
    let skills_path = data_dir.join("skills.json");
    let manifest_path = data_dir.join("manifest.json");
    let skills_exists = skills_path.exists();
    let manifest_exists = manifest_path.exists();
    if !skills_exists && !manifest_exists {
        return Err(crate::errors::no_index(&data_dir));
    }
    if skills_exists != manifest_exists {
        return Err(crate::errors::incomplete(&data_dir));
    }

    let manifest_bytes =
        fs::read(&manifest_path).map_err(|_| crate::errors::manifest(&manifest_path))?;
    let manifest: Value = serde_json::from_slice(&manifest_bytes)
        .map_err(|_| crate::errors::manifest(&manifest_path))?;
    let schema = manifest
        .get("schema_version")
        .filter(|value| value.as_i64().is_some() || value.as_u64().is_some())
        .ok_or_else(|| crate::errors::manifest(&manifest_path))?;
    if schema.as_i64() != Some(SCHEMA_VERSION) && schema.as_u64() != Some(SCHEMA_VERSION as u64) {
        return Err(crate::errors::schema(&data_dir, schema));
    }
    let parameters = manifest
        .get("embedding_parameters")
        .filter(|value| value.is_object())
        .ok_or_else(|| crate::errors::manifest(&manifest_path))?;
    if let Some(identity) = identity {
        compare_identity(parameters, identity)?;
    }
    if manifest
        .get("file_md5")
        .and_then(Value::as_object)
        .is_some_and(|files| files.keys().any(|file| !valid_absolute_path(file)))
    {
        return Err(invalid_absolute_paths(&data_dir));
    }
    validate_manifest(&manifest).map_err(|()| crate::errors::manifest(&manifest_path))?;

    let skills_bytes = fs::read(&skills_path).map_err(|_| crate::errors::incomplete(&data_dir))?;
    let digest = format!("{:x}", md5::compute(&skills_bytes));
    if manifest["skills_md5"].as_str() != Some(&digest) {
        return Err(crate::errors::incomplete(&data_dir));
    }
    let records: Vec<SkillRecord> =
        serde_json::from_slice(&skills_bytes).map_err(|_| invalid_records(&data_dir))?;
    if records
        .iter()
        .any(|record| !valid_absolute_path(&record.file))
    {
        return Err(invalid_absolute_paths(&data_dir));
    }
    if records
        .iter()
        .any(|record| record.embedding_text.trim().is_empty())
    {
        return Err(invalid_embedding_text(&data_dir));
    }
    validate_records(&records).map_err(|()| invalid_records(&data_dir))?;
    if parameters
        .get("dimensions")
        .and_then(Value::as_u64)
        .is_some_and(|dimension| {
            records
                .first()
                .is_some_and(|record| record.embedding.len() as u64 != dimension)
        })
    {
        return Err(invalid_records(&data_dir));
    }
    if manifest["skill_count"].as_u64() != Some(records.len() as u64) {
        return Err(invalid_records(&data_dir));
    }
    Ok(Snapshot {
        records,
        embedding_parameters: parameters.clone(),
    })
}

fn invalid_records(path: &Path) -> String {
    format!(
        "The skill index at {} contains invalid skill records. Rebuild it by running: skill-indexer rebuild",
        path.display()
    )
}

fn invalid_absolute_paths(path: &Path) -> String {
    format!(
        "The skill index at {} contains skill paths that are not absolute forward-slash paths. Rebuild it by running: skill-indexer rebuild",
        path.display()
    )
}

fn invalid_embedding_text(path: &Path) -> String {
    format!(
        "The skill index at {} is missing the embedding text used for debug-token search. Rebuild it by running: skill-indexer rebuild",
        path.display()
    )
}

fn validate_manifest(manifest: &Value) -> Result<(), ()> {
    if manifest.get("built_at").and_then(Value::as_str).is_none()
        || manifest
            .get("skill_count")
            .and_then(Value::as_u64)
            .is_none()
        || !manifest
            .get("skills_md5")
            .and_then(Value::as_str)
            .is_some_and(valid_md5_digest)
    {
        return Err(());
    }
    let file_md5 = manifest
        .get("file_md5")
        .and_then(Value::as_object)
        .ok_or(())?;
    if file_md5.iter().any(|(path, digest)| {
        !valid_absolute_path(path) || !digest.as_str().is_some_and(valid_md5_digest)
    }) {
        return Err(());
    }
    let parameters = manifest
        .get("embedding_parameters")
        .and_then(Value::as_object)
        .ok_or(())?;
    if parameters.get("provider").and_then(Value::as_str).is_none()
        || parameters.get("model").and_then(Value::as_str).is_none()
        || parameters
            .get("preprocessing_version")
            .and_then(Value::as_i64)
            .is_none()
        || parameters
            .get("endpoint")
            .is_some_and(|value| !value.is_string())
        || parameters
            .get("dimensions")
            .is_some_and(|value| value.as_u64().is_none_or(|n| n == 0))
        || ["query_prefix", "document_prefix"]
            .iter()
            .any(|key| parameters.get(*key).is_some_and(|value| !value.is_string()))
        || ["query_parameters", "document_parameters"]
            .iter()
            .any(|key| parameters.get(*key).is_some_and(|value| !value.is_object()))
        || parameters
            .keys()
            .any(|key| !IDENTITY_KEYS.contains(&key.as_str()))
    {
        return Err(());
    }
    Ok(())
}

fn valid_md5_digest(digest: &str) -> bool {
    digest.len() == 32 && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn compare_identity(index: &Value, finder: &Value) -> Result<(), String> {
    for key in IDENTITY_KEYS {
        let index_value = index.get(key);
        let finder_value = finder.get(key);
        if !same_identity_value(index_value, finder_value) {
            return Err(crate::errors::identity(key, index_value, finder_value));
        }
    }
    Ok(())
}

fn same_identity_value(left: Option<&Value>, right: Option<&Value>) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(Value::String(a)), Some(Value::String(b))) => a == b,
        (Some(Value::Number(a)), Some(Value::Number(b))) => {
            a.as_i64().zip(b.as_i64()).is_some_and(|(a, b)| a == b)
                || a.as_u64().zip(b.as_u64()).is_some_and(|(a, b)| a == b)
        }
        (Some(Value::Object(a)), Some(Value::Object(b))) => a == b,
        _ => false,
    }
}

fn validate_records(records: &[SkillRecord]) -> Result<(), ()> {
    let mut paths = HashSet::with_capacity(records.len());
    let mut dimensions = None;
    for record in records {
        if !paths.insert(&record.file) || record.embedding.is_empty() {
            return Err(());
        }
        if record.embedding.iter().any(|value| !value.is_finite()) {
            return Err(());
        }
        match dimensions {
            Some(dimension) if dimension != record.embedding.len() => return Err(()),
            None => dimensions = Some(record.embedding.len()),
            _ => {}
        }
    }
    Ok(())
}

fn valid_absolute_path(path: &str) -> bool {
    if path.is_empty() || path.contains('\\') || path.contains('\0') {
        return false;
    }
    let rest = if path.starts_with('/') {
        path.trim_start_matches('/')
    } else if path.len() >= 3
        && path.as_bytes()[0].is_ascii_alphabetic()
        && path.as_bytes()[1] == b':'
        && path.as_bytes()[2] == b'/'
    {
        &path[3..]
    } else {
        return false;
    };
    !rest.is_empty()
        && rest
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}
