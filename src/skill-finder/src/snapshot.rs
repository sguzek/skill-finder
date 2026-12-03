//! Read and validate one immutable published skill-index snapshot.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashSet, fs, path::Path, rc::Rc};

const SCHEMA_VERSION: i64 = 3;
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
#[serde(deny_unknown_fields)]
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
    /// Agent scope of the skill; `None` for global skills.
    #[serde(default)]
    pub agent: Option<String>,
}

/// A validated collection of skill records from a matching publication.
#[derive(Debug, Clone)]
pub struct Snapshot {
    /// All valid records, including nested and duplicate skills.
    pub records: Vec<SkillRecord>,
    /// Embedding-space identity from the validated publication.
    pub embedding_parameters: Value,
    /// Optional description published as SQLite index metadata.
    pub description: Option<String>,
    /// Kept open to preserve the selected SQLite snapshot for this invocation.
    pub database: Option<Rc<Connection>>,
}

/// Loads a compatible index rooted at `root` and compares its embedding identity.
pub fn load(root: &Path, identity: &Value) -> Result<Snapshot, String> {
    load_snapshot(root, Some(identity))
}

/// Load a skills-root snapshot without inferring an installation cache location.
pub fn load_for_session(root: &Path) -> Result<Snapshot, String> {
    if let Some(snapshot) = load_existing(&root.join("skill-finder.index.sqlite"))? {
        return Ok(snapshot);
    }
    if let Some(snapshot) = load_existing(&root.join("skill-index.sqlite"))? {
        return Ok(snapshot);
    }
    load_snapshot(root, None)
}

/// Load the skills-root default before read-only legacy locations.
pub fn load_default(installation_root: &Path, skills_root: &Path) -> Result<Snapshot, String> {
    let root_default = skills_root.join("skill-finder.index.sqlite");
    let candidates = [
        skills_root.join("skill-index.sqlite"),
        installation_root.join("index/index.sqlite"),
        installation_root.join("index/index.json"),
        installation_root
            .parent()
            .unwrap_or(installation_root)
            .join("index/index.sqlite"),
        installation_root
            .parent()
            .unwrap_or(installation_root)
            .join("index/index.json"),
        skills_root.join(".index/data/index.json"),
    ];
    if let Some(snapshot) = load_existing(&root_default)? {
        return Ok(snapshot);
    }
    for path in &candidates {
        if let Some(snapshot) = load_existing(path)? {
            return Ok(snapshot);
        }
    }
    let data_dir = skills_root.join(".index/data");
    let skills_path = data_dir.join("skills.json");
    let manifest_path = data_dir.join("manifest.json");
    if exists_checked(&skills_path)? || exists_checked(&manifest_path)? {
        return load_snapshot(skills_root, None);
    }
    Err(crate::errors::no_index(&root_default))
}

fn load_existing(path: &Path) -> Result<Option<Snapshot>, String> {
    if exists_checked(path)? {
        return load_file(path).map(Some);
    }
    Ok(None)
}

fn exists_checked(path: &Path) -> Result<bool, String> {
    path.try_exists()
        .map_err(|_| crate::errors::selected_missing(path))
}

fn load_snapshot(root: &Path, identity: Option<&Value>) -> Result<Snapshot, String> {
    let data_dir = root.join(".index").join("data");
    let selected = data_dir.join("index.json");
    if selected
        .try_exists()
        .map_err(|_| crate::errors::index_file(&selected))?
    {
        let snapshot = load_file(&selected)?;
        if let Some(identity) = identity {
            compare_identity(&snapshot.embedding_parameters, identity)?;
        }
        return Ok(snapshot);
    }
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
    if schema.as_i64() != Some(2) && schema.as_u64() != Some(2) {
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
    validate_preprocessing(parameters)?;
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
        description: manifest
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_owned),
        database: None,
    })
}

fn invalid_records(path: &Path) -> String {
    format!(
        "The skill index at {} contains invalid skill records. Rebuild it by running: skill-finder rebuild",
        path.display()
    )
}

fn invalid_absolute_paths(path: &Path) -> String {
    format!(
        "The skill index at {} contains skill paths that are not absolute forward-slash paths. Rebuild it by running: skill-finder rebuild",
        path.display()
    )
}

fn invalid_embedding_text(path: &Path) -> String {
    format!(
        "The skill index at {} is missing the embedding text used for debug-token search. Rebuild it by running: skill-finder rebuild",
        path.display()
    )
}

fn validate_manifest(manifest: &Value) -> Result<(), ()> {
    if !manifest
        .get("built_at")
        .and_then(Value::as_str)
        .is_some_and(valid_timestamp)
        || manifest
            .get("description")
            .is_some_and(|value| !value.is_string())
        || manifest
            .get("skill_count")
            .and_then(Value::as_u64)
            .is_none()
        || (manifest["schema_version"] == 2
            && !manifest
                .get("skills_md5")
                .and_then(Value::as_str)
                .is_some_and(valid_md5_digest))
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
    validate_encoder(parameters)
}

fn validate_encoder(parameters: &serde_json::Map<String, Value>) -> Result<(), ()> {
    let provider = parameters["provider"].as_str().ok_or(())?;
    if !matches!(provider, "local" | "api" | "ollama" | "cli")
        || parameters["model"]
            .as_str()
            .is_none_or(|model| model.trim().is_empty())
    {
        return Err(());
    }
    validate_endpoint(parameters, provider)?;
    for key in ["query_prefix", "document_prefix"] {
        if parameters
            .get(key)
            .is_some_and(|value| value.as_str().is_none_or(str::is_empty))
        {
            return Err(());
        }
    }
    for key in ["query_parameters", "document_parameters"] {
        if let Some(value) = parameters.get(key) {
            validate_role_parameters(value)?;
        }
    }
    Ok(())
}

fn validate_endpoint(
    parameters: &serde_json::Map<String, Value>,
    provider: &str,
) -> Result<(), ()> {
    if !matches!(provider, "api" | "ollama") {
        return if parameters.contains_key("endpoint") {
            Err(())
        } else {
            Ok(())
        };
    }
    let endpoint = parameters
        .get("endpoint")
        .and_then(Value::as_str)
        .ok_or(())?;
    let url = reqwest::Url::parse(endpoint).map_err(|_| ())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(());
    }
    Ok(())
}

fn validate_role_parameters(value: &Value) -> Result<(), ()> {
    let parameters = value
        .as_object()
        .filter(|parameters| !parameters.is_empty())
        .ok_or(())?;
    if parameters.keys().any(|key| {
        matches!(
            key.as_str(),
            "model" | "input" | "dimensions" | "encoding_format"
        )
    }) {
        return Err(());
    }
    Ok(())
}

pub(crate) fn valid_timestamp(value: &str) -> bool {
    static TIMESTAMP: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let pattern = TIMESTAMP.get_or_init(|| regex::Regex::new(r"^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])T([01][0-9]|2[0-3]):[0-5][0-9]:([0-5][0-9]|60)(\.[0-9]+)?(Z|\+00:00)$").expect("static timestamp pattern"));
    if !pattern.is_match(value) {
        return false;
    }
    let year: u32 = value[..4].parse().unwrap_or_default();
    let month: usize = value[5..7].parse().unwrap_or_default();
    let day: u32 = value[8..10].parse().unwrap_or_default();
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = [
        31,
        28 + u32::from(leap),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    day <= days[month - 1]
}

fn valid_md5_digest(digest: &str) -> bool {
    digest.len() == 32 && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(crate) fn compare_identity(index: &Value, finder: &Value) -> Result<(), String> {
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

pub(crate) fn validate_records(records: &[SkillRecord]) -> Result<(), ()> {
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

pub(crate) fn valid_absolute_path(path: &str) -> bool {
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

pub(crate) fn validate_database_identity(value: &Value) -> Result<(), ()> {
    let object = value.as_object().ok_or(())?;
    if object
        .keys()
        .any(|key| !IDENTITY_KEYS.contains(&key.as_str()))
    {
        return Err(());
    }
    if object.get("provider").and_then(Value::as_str).is_none()
        || object.get("model").and_then(Value::as_str).is_none()
        || object
            .get("preprocessing_version")
            .and_then(Value::as_i64)
            .is_none()
        || object
            .get("dimensions")
            .is_some_and(|v| v.as_u64().is_none_or(|n| n == 0))
        || object.get("endpoint").is_some_and(|v| !v.is_string())
        || ["query_prefix", "document_prefix"]
            .iter()
            .any(|k| object.get(*k).is_some_and(|v| !v.is_string()))
        || ["query_parameters", "document_parameters"]
            .iter()
            .any(|k| object.get(*k).is_some_and(|v| !v.is_object()))
    {
        return Err(());
    }
    validate_encoder(object)
}

/// Load only the explicitly selected self-contained index file, without fallback or writes.
pub fn load_file(path: &Path) -> Result<Snapshot, String> {
    let mut header = [0u8; 16];
    if let Ok(mut file) = fs::File::open(path) {
        use std::io::Read;
        if file.read_exact(&mut header).is_ok() && &header == b"SQLite format 3\0" {
            let (records, embedding_parameters, database) = crate::database::open(path)?;
            let description = crate::database::read_description(&database, path)?;
            return Ok(Snapshot {
                records,
                embedding_parameters,
                description,
                database: Some(database),
            });
        }
    }
    let bytes = fs::read(path).map_err(|_| crate::errors::selected_missing(path))?;
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|_| crate::errors::index_file(path))?;
    let schema = value
        .get("schema_version")
        .ok_or_else(|| crate::errors::index_file(path))?;
    if schema.as_i64() != Some(SCHEMA_VERSION) {
        return Err(crate::errors::selected_schema(path, schema));
    }
    validate_envelope(&value).map_err(|()| crate::errors::index_file(path))?;
    validate_manifest(&value).map_err(|()| crate::errors::index_file(path))?;
    let parameters = &value["embedding_parameters"];
    validate_preprocessing(parameters)?;
    let records: Vec<SkillRecord> = serde_json::from_value(value["skills"].clone())
        .map_err(|_| crate::errors::selected_records(path))?;
    validate_records(&records).map_err(|()| crate::errors::selected_records(path))?;
    if records
        .iter()
        .any(|record| !valid_absolute_path(&record.file) || record.embedding_text.trim().is_empty())
    {
        return Err(crate::errors::selected_records(path));
    }
    if value["skill_count"].as_u64() != Some(records.len() as u64)
        || parameters
            .get("dimensions")
            .and_then(Value::as_u64)
            .is_some_and(|n| {
                records
                    .first()
                    .is_some_and(|r| r.embedding.len() as u64 != n)
            })
    {
        return Err(crate::errors::selected_records(path));
    }
    Ok(Snapshot {
        records,
        embedding_parameters: parameters.clone(),
        description: value
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_owned),
        database: None,
    })
}

fn validate_envelope(value: &Value) -> Result<(), ()> {
    let object = value.as_object().ok_or(())?;
    const KEYS: [&str; 7] = [
        "schema_version",
        "embedding_parameters",
        "built_at",
        "skill_count",
        "file_md5",
        "skills",
        "description",
    ];
    if !(object.len() == KEYS.len() || object.len() == KEYS.len() - 1)
        || object.keys().any(|key| !KEYS.contains(&key.as_str()))
        || object
            .get("description")
            .is_some_and(|value| !value.is_string())
    {
        return Err(());
    }
    let records = value["skills"].as_array().ok_or(())?;
    let digests = value["file_md5"].as_object().ok_or(())?;
    if records.len() != digests.len()
        || records.iter().any(|record| {
            record["file"]
                .as_str()
                .is_none_or(|file| !digests.contains_key(file))
        })
    {
        return Err(());
    }
    Ok(())
}

fn validate_preprocessing(identity: &Value) -> Result<(), String> {
    if identity["preprocessing_version"].as_i64() != Some(2) {
        return Err(format!(
            "The selected index uses unsupported preprocessing version {}. Rebuild it with a compatible skill-finder release.",
            identity["preprocessing_version"]
        ));
    }
    Ok(())
}
