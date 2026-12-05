//! Read and validate one immutable published skill-index snapshot.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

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
    /// Directory containing the selected index or legacy publication.
    pub index_directory: PathBuf,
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
    if let Some(snapshot) =
        load_first_existing(&default_candidates(installation_root, skills_root))?
    {
        return Ok(snapshot);
    }
    if publication_exists(skills_root)? {
        return load_snapshot(skills_root, None);
    }
    Err(crate::errors::no_index(&root_default))
}

/// Lists the default snapshot files in the order they are tried, root default first.
fn default_candidates(installation_root: &Path, skills_root: &Path) -> Vec<PathBuf> {
    let parent = installation_root.parent().unwrap_or(installation_root);
    vec![
        skills_root.join("skill-finder.index.sqlite"),
        skills_root.join("skill-index.sqlite"),
        installation_root.join("index/index.sqlite"),
        installation_root.join("index/index.json"),
        parent.join("index/index.sqlite"),
        parent.join("index/index.json"),
        skills_root.join(".index/data/index.json"),
    ]
}

/// Loads the first listed path that exists, or returns none when no listed path exists.
fn load_first_existing(paths: &[PathBuf]) -> Result<Option<Snapshot>, String> {
    for path in paths {
        if let Some(snapshot) = load_existing(path)? {
            return Ok(Some(snapshot));
        }
    }
    Ok(None)
}

/// True when the skills root holds a catalog file or a manifest file.
fn publication_exists(skills_root: &Path) -> Result<bool, String> {
    let data_dir = skills_root.join(".index/data");
    Ok(exists_checked(&data_dir.join("skills.json"))?
        || exists_checked(&data_dir.join("manifest.json"))?)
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
    if selected_index_exists(&selected)? {
        return load_selected_index(&selected, identity);
    }
    load_publication(&data_dir, identity)
}

/// Checks whether the selected index file exists. A probe failure names that file.
fn selected_index_exists(selected: &Path) -> Result<bool, String> {
    selected
        .try_exists()
        .map_err(|_| crate::errors::index_file(selected))
}

/// Loads the selected index file and compares its identity when one is requested.
fn load_selected_index(selected: &Path, identity: Option<&Value>) -> Result<Snapshot, String> {
    let snapshot = load_file(selected)?;
    check_identity(&snapshot.embedding_parameters, identity)?;
    Ok(snapshot)
}

/// Compares the index identity with the requested identity when one is given.
fn check_identity(parameters: &Value, identity: Option<&Value>) -> Result<(), String> {
    if let Some(identity) = identity {
        compare_identity(parameters, identity)?;
    }
    Ok(())
}

/// Loads a `.index/data` publication: the manifest, then the skills catalog it describes.
fn load_publication(data_dir: &Path, identity: Option<&Value>) -> Result<Snapshot, String> {
    let skills_path = data_dir.join("skills.json");
    let manifest_path = data_dir.join("manifest.json");
    check_publication_files(data_dir, &skills_path, &manifest_path)?;
    let manifest = read_manifest(&manifest_path)?;
    check_manifest_schema(&manifest, data_dir, &manifest_path)?;
    let parameters = manifest_parameters(&manifest, &manifest_path)?;
    check_identity(parameters, identity)?;
    if has_invalid_digest_paths(&manifest) {
        return Err(invalid_absolute_paths(data_dir));
    }
    validate_preprocessing(parameters)?;
    validate_manifest(&manifest).map_err(|()| crate::errors::manifest(&manifest_path))?;
    let skills_bytes = read_skills_bytes(&skills_path, data_dir, &manifest)?;
    let records = parse_skill_records(&skills_bytes, data_dir)?;
    check_record_fields_publication(&records, data_dir)?;
    validate_records(&records).map_err(|()| invalid_records(data_dir))?;
    check_publication_counts(&manifest, parameters, &records, data_dir)?;
    Ok(Snapshot {
        index_directory: data_dir.to_path_buf(),
        records,
        embedding_parameters: parameters.clone(),
        description: manifest
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_owned),
        database: None,
    })
}

/// Rejects a data folder with neither file, and a publication with only one of its two files.
fn check_publication_files(
    data_dir: &Path,
    skills_path: &Path,
    manifest_path: &Path,
) -> Result<(), String> {
    let skills_exists = skills_path.exists();
    let manifest_exists = manifest_path.exists();
    if !skills_exists && !manifest_exists {
        return Err(crate::errors::no_index(data_dir));
    }
    if skills_exists != manifest_exists {
        return Err(crate::errors::incomplete(data_dir));
    }
    Ok(())
}

/// Reads and parses the manifest file. Any failure names the manifest file.
fn read_manifest(manifest_path: &Path) -> Result<Value, String> {
    let manifest_bytes =
        fs::read(manifest_path).map_err(|_| crate::errors::manifest(manifest_path))?;
    serde_json::from_slice(&manifest_bytes).map_err(|_| crate::errors::manifest(manifest_path))
}

/// Checks that the manifest schema is an integer and equals two.
fn check_manifest_schema(
    manifest: &Value,
    data_dir: &Path,
    manifest_path: &Path,
) -> Result<(), String> {
    let schema = manifest
        .get("schema_version")
        .filter(|value| value.as_i64().is_some() || value.as_u64().is_some())
        .ok_or_else(|| crate::errors::manifest(manifest_path))?;
    if schema.as_i64() != Some(2) && schema.as_u64() != Some(2) {
        return Err(crate::errors::schema(data_dir, schema));
    }
    Ok(())
}

/// Returns the manifest's embedding parameters, which must be an object.
fn manifest_parameters<'a>(manifest: &'a Value, manifest_path: &Path) -> Result<&'a Value, String> {
    manifest
        .get("embedding_parameters")
        .filter(|value| value.is_object())
        .ok_or_else(|| crate::errors::manifest(manifest_path))
}

/// True when a digest entry names a path that is not absolute.
fn has_invalid_digest_paths(manifest: &Value) -> bool {
    manifest
        .get("file_md5")
        .and_then(Value::as_object)
        .is_some_and(|files| files.keys().any(|file| !valid_absolute_path(file)))
}

/// Reads the catalog bytes and checks them against the manifest digest.
fn read_skills_bytes(
    skills_path: &Path,
    data_dir: &Path,
    manifest: &Value,
) -> Result<Vec<u8>, String> {
    let skills_bytes = fs::read(skills_path).map_err(|_| crate::errors::incomplete(data_dir))?;
    let digest = format!("{:x}", md5::compute(&skills_bytes));
    if manifest["skills_md5"].as_str() != Some(&digest) {
        return Err(crate::errors::incomplete(data_dir));
    }
    Ok(skills_bytes)
}

/// Parses the catalog bytes into skill records.
fn parse_skill_records(skills_bytes: &[u8], data_dir: &Path) -> Result<Vec<SkillRecord>, String> {
    serde_json::from_slice(skills_bytes).map_err(|_| invalid_records(data_dir))
}

/// Checks that every record has an absolute path and a non-blank embedding text.
fn check_record_fields_publication(records: &[SkillRecord], data_dir: &Path) -> Result<(), String> {
    if records
        .iter()
        .any(|record| !valid_absolute_path(&record.file))
    {
        return Err(invalid_absolute_paths(data_dir));
    }
    if records
        .iter()
        .any(|record| record.embedding_text.trim().is_empty())
    {
        return Err(invalid_embedding_text(data_dir));
    }
    Ok(())
}

/// Checks the declared dimension and the manifest skill count against the records.
fn check_publication_counts(
    manifest: &Value,
    parameters: &Value,
    records: &[SkillRecord],
    data_dir: &Path,
) -> Result<(), String> {
    if dimensions_disagree(parameters, records)
        || manifest["skill_count"].as_u64() != Some(records.len() as u64)
    {
        return Err(invalid_records(data_dir));
    }
    Ok(())
}

/// True when the declared dimension differs from the length of the first vector.
fn dimensions_disagree(parameters: &Value, records: &[SkillRecord]) -> bool {
    parameters
        .get("dimensions")
        .and_then(Value::as_u64)
        .is_some_and(|dimension| {
            records
                .first()
                .is_some_and(|record| record.embedding.len() as u64 != dimension)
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

/// Checks a manifest's header, digest entries, embedding identity and encoder settings.
fn validate_manifest(manifest: &Value) -> Result<(), ()> {
    check_manifest_header(manifest)?;
    check_file_digests(manifest)?;
    let parameters = manifest
        .get("embedding_parameters")
        .and_then(Value::as_object)
        .ok_or(())?;
    check_identity_shape(parameters)?;
    validate_encoder(parameters)
}

/// Checks the timestamp, the description, the skill count and, for schema two, the skills digest.
fn check_manifest_header(manifest: &Value) -> Result<(), ()> {
    if !has_valid_built_at(manifest)
        || has_invalid_description(manifest)
        || !has_unsigned_skill_count(manifest)
        || !has_skills_digest_when_schema_two(manifest)
    {
        return Err(());
    }
    Ok(())
}

/// True when the manifest timestamp is a string in the strict publication format.
fn has_valid_built_at(manifest: &Value) -> bool {
    manifest
        .get("built_at")
        .and_then(Value::as_str)
        .is_some_and(valid_timestamp)
}

/// True when a present description is not a string.
fn has_invalid_description(manifest: &Value) -> bool {
    manifest
        .get("description")
        .is_some_and(|value| !value.is_string())
}

/// True when the manifest has an unsigned skill count.
fn has_unsigned_skill_count(manifest: &Value) -> bool {
    manifest
        .get("skill_count")
        .and_then(Value::as_u64)
        .is_some()
}

/// True unless the schema is two and the skills digest is missing or malformed.
fn has_skills_digest_when_schema_two(manifest: &Value) -> bool {
    manifest["schema_version"] != 2
        || manifest
            .get("skills_md5")
            .and_then(Value::as_str)
            .is_some_and(valid_md5_digest)
}

/// Checks that every digest entry has an absolute path and a well-formed MD5 value.
fn check_file_digests(manifest: &Value) -> Result<(), ()> {
    let file_md5 = manifest
        .get("file_md5")
        .and_then(Value::as_object)
        .ok_or(())?;
    if file_md5.iter().any(|(path, digest)| {
        !valid_absolute_path(path) || !digest.as_str().is_some_and(valid_md5_digest)
    }) {
        return Err(());
    }
    Ok(())
}

/// Checks the identity fields of an embedding: known keys, required strings and typed optionals.
fn check_identity_shape(parameters: &serde_json::Map<String, Value>) -> Result<(), ()> {
    if has_unknown_identity_key(parameters)
        || has_invalid_identity_scalar(parameters)
        || has_invalid_identity_parameters(parameters)
    {
        return Err(());
    }
    Ok(())
}

/// True when the identity has a key that is not an embedding identity key.
fn has_unknown_identity_key(parameters: &serde_json::Map<String, Value>) -> bool {
    parameters
        .keys()
        .any(|key| !IDENTITY_KEYS.contains(&key.as_str()))
}

/// True when a required identity string is missing or a typed scalar has the wrong type.
fn has_invalid_identity_scalar(parameters: &serde_json::Map<String, Value>) -> bool {
    parameters.get("provider").and_then(Value::as_str).is_none()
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
}

/// True when a prompt field is not a string or a role-parameter field is not an object.
fn has_invalid_identity_parameters(parameters: &serde_json::Map<String, Value>) -> bool {
    ["query_prefix", "document_prefix"]
        .iter()
        .any(|key| parameters.get(*key).is_some_and(|value| !value.is_string()))
        || ["query_parameters", "document_parameters"]
            .iter()
            .any(|key| parameters.get(*key).is_some_and(|value| !value.is_object()))
}

/// Checks the encoder settings: the provider, its endpoint rule, prompts and role parameters.
fn validate_encoder(parameters: &serde_json::Map<String, Value>) -> Result<(), ()> {
    let provider = parameters["provider"].as_str().ok_or(())?;
    check_provider_and_model(parameters, provider)?;
    validate_endpoint(parameters, provider)?;
    check_prefixes(parameters)?;
    check_role_parameters(parameters)
}

/// Checks that the provider is supported and that the model name is not blank.
fn check_provider_and_model(
    parameters: &serde_json::Map<String, Value>,
    provider: &str,
) -> Result<(), ()> {
    if !matches!(provider, "local" | "api" | "ollama" | "cli")
        || parameters["model"]
            .as_str()
            .is_none_or(|model| model.trim().is_empty())
    {
        return Err(());
    }
    Ok(())
}

/// Rejects a present query or document prefix that is not a non-empty string.
fn check_prefixes(parameters: &serde_json::Map<String, Value>) -> Result<(), ()> {
    for key in ["query_prefix", "document_prefix"] {
        if parameters
            .get(key)
            .is_some_and(|value| value.as_str().is_none_or(str::is_empty))
        {
            return Err(());
        }
    }
    Ok(())
}

/// Checks each present role-parameter object.
fn check_role_parameters(parameters: &serde_json::Map<String, Value>) -> Result<(), ()> {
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
        (Some(Value::Number(a)), Some(Value::Number(b))) => same_number(a, b),
        (Some(Value::Object(a)), Some(Value::Object(b))) => a == b,
        _ => false,
    }
}

/// Compares two JSON numbers by their signed or unsigned integer value.
fn same_number(a: &serde_json::Number, b: &serde_json::Number) -> bool {
    a.as_i64().zip(b.as_i64()).is_some_and(|(a, b)| a == b)
        || a.as_u64().zip(b.as_u64()).is_some_and(|(a, b)| a == b)
}

/// Checks that paths are unique, vectors are non-empty and finite, and all lengths agree.
pub(crate) fn validate_records(records: &[SkillRecord]) -> Result<(), ()> {
    let mut paths = HashSet::with_capacity(records.len());
    let mut dimensions = None;
    for record in records {
        check_record_entry(record, &mut paths)?;
        check_dimension(&mut dimensions, record.embedding.len())?;
    }
    Ok(())
}

/// Rejects a repeated path, an empty vector or a non-finite component.
fn check_record_entry<'a>(
    record: &'a SkillRecord,
    paths: &mut HashSet<&'a String>,
) -> Result<(), ()> {
    if !paths.insert(&record.file) || record.embedding.is_empty() {
        return Err(());
    }
    if record.embedding.iter().any(|value| !value.is_finite()) {
        return Err(());
    }
    Ok(())
}

/// Records the first vector length, then rejects any later vector of a different length.
fn check_dimension(dimensions: &mut Option<usize>, length: usize) -> Result<(), ()> {
    match *dimensions {
        Some(dimension) if dimension != length => Err(()),
        None => {
            *dimensions = Some(length);
            Ok(())
        }
        Some(_) => Ok(()),
    }
}

/// True for an absolute POSIX or drive-letter path that uses forward slashes and clean segments.
pub(crate) fn valid_absolute_path(path: &str) -> bool {
    if has_forbidden_character(path) {
        return false;
    }
    match strip_absolute_root(path) {
        Some(rest) => has_clean_segments(rest),
        None => false,
    }
}

/// True for an empty path, a backslash or a NUL character.
fn has_forbidden_character(path: &str) -> bool {
    path.is_empty() || path.contains('\\') || path.contains('\0')
}

/// Removes a leading `/` or a drive root such as `C:/`, and returns the rest of the path.
fn strip_absolute_root(path: &str) -> Option<&str> {
    if path.starts_with('/') {
        return Some(path.trim_start_matches('/'));
    }
    is_drive_root(path).then(|| &path[3..])
}

/// True when the path starts with an ASCII letter, a colon and a forward slash.
fn is_drive_root(path: &str) -> bool {
    path.len() >= 3
        && path.as_bytes()[0].is_ascii_alphabetic()
        && path.as_bytes()[1] == b':'
        && path.as_bytes()[2] == b'/'
}

/// True when the rest of a path has at least one segment and every segment is clean.
fn has_clean_segments(rest: &str) -> bool {
    !rest.is_empty() && rest.split('/').all(is_clean_segment)
}

/// True for a non-empty segment that is neither `.` nor `..`.
fn is_clean_segment(part: &str) -> bool {
    !part.is_empty() && part != "." && part != ".."
}

/// Validates the identity stored in a database, using the same rules as a manifest identity.
pub(crate) fn validate_database_identity(value: &Value) -> Result<(), ()> {
    let object = value.as_object().ok_or(())?;
    check_identity_shape(object)?;
    validate_encoder(object)
}

/// Load only the explicitly selected self-contained index file, without fallback or writes.
pub fn load_file(path: &Path) -> Result<Snapshot, String> {
    if is_sqlite_file(path) {
        return load_sqlite_file(path);
    }
    let value = read_json_index(path)?;
    check_json_schema(&value, path)?;
    validate_envelope(&value).map_err(|()| crate::errors::index_file(path))?;
    validate_manifest(&value).map_err(|()| crate::errors::index_file(path))?;
    let parameters = &value["embedding_parameters"];
    validate_preprocessing(parameters)?;
    let records = read_json_records(&value, path)?;
    check_record_fields(&records, path)?;
    check_record_counts(&value, &records, parameters, path)?;
    Ok(Snapshot {
        index_directory: index_directory(path),
        records,
        embedding_parameters: parameters.clone(),
        description: value
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_owned),
        database: None,
    })
}

/// True when the file starts with the 16-byte SQLite header.
fn is_sqlite_file(path: &Path) -> bool {
    use std::io::Read;
    let mut header = [0u8; 16];
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    file.read_exact(&mut header).is_ok() && &header == b"SQLite format 3\0"
}

/// Loads a SQLite index file through the database reader.
fn load_sqlite_file(path: &Path) -> Result<Snapshot, String> {
    let (records, embedding_parameters, database) = crate::database::open(path)?;
    let description = crate::database::read_description(&database, path)?;
    Ok(Snapshot {
        index_directory: index_directory(path),
        records,
        embedding_parameters,
        description,
        database: Some(database),
    })
}

fn index_directory(index: &Path) -> PathBuf {
    index.parent().unwrap_or(Path::new(".")).to_path_buf()
}

/// Reads and parses a standalone JSON index file. Any failure names the selected file.
fn read_json_index(path: &Path) -> Result<Value, String> {
    let bytes = fs::read(path).map_err(|_| crate::errors::selected_missing(path))?;
    serde_json::from_slice(&bytes).map_err(|_| crate::errors::index_file(path))
}

/// Checks that the standalone schema field is present and equals the supported version.
fn check_json_schema(value: &Value, path: &Path) -> Result<(), String> {
    let schema = value
        .get("schema_version")
        .ok_or_else(|| crate::errors::index_file(path))?;
    if schema.as_i64() != Some(SCHEMA_VERSION) {
        return Err(crate::errors::selected_schema(path, schema));
    }
    Ok(())
}

/// Reads the record list of a standalone index and checks the records as a set.
fn read_json_records(value: &Value, path: &Path) -> Result<Vec<SkillRecord>, String> {
    let records: Vec<SkillRecord> = serde_json::from_value(value["skills"].clone())
        .map_err(|_| crate::errors::selected_records(path))?;
    validate_records(&records).map_err(|()| crate::errors::selected_records(path))?;
    Ok(records)
}

/// Checks that every record has an absolute path and a non-blank embedding text.
fn check_record_fields(records: &[SkillRecord], path: &Path) -> Result<(), String> {
    if records
        .iter()
        .any(|record| !valid_absolute_path(&record.file) || record.embedding_text.trim().is_empty())
    {
        return Err(crate::errors::selected_records(path));
    }
    Ok(())
}

/// Checks the manifest-style skill count and the declared dimension against the records.
fn check_record_counts(
    value: &Value,
    records: &[SkillRecord],
    parameters: &Value,
    path: &Path,
) -> Result<(), String> {
    if value["skill_count"].as_u64() != Some(records.len() as u64)
        || dimensions_disagree(parameters, records)
    {
        return Err(crate::errors::selected_records(path));
    }
    Ok(())
}

/// Keys a standalone index file may contain. `description` is optional.
const ENVELOPE_KEYS: [&str; 7] = [
    "schema_version",
    "embedding_parameters",
    "built_at",
    "skill_count",
    "file_md5",
    "skills",
    "description",
];

/// Checks the standalone envelope: its keys, its record list and its digest map.
fn validate_envelope(value: &Value) -> Result<(), ()> {
    let object = value.as_object().ok_or(())?;
    check_envelope_keys(object)?;
    let records = value["skills"].as_array().ok_or(())?;
    let digests = value["file_md5"].as_object().ok_or(())?;
    check_record_digests(records, digests)
}

/// Checks the envelope key count, its key names and the type of its optional description.
fn check_envelope_keys(object: &serde_json::Map<String, Value>) -> Result<(), ()> {
    if !has_envelope_key_count(object)
        || object
            .keys()
            .any(|key| !ENVELOPE_KEYS.contains(&key.as_str()))
        || object
            .get("description")
            .is_some_and(|value| !value.is_string())
    {
        return Err(());
    }
    Ok(())
}

/// True when the envelope has either all seven keys or the six keys without `description`.
fn has_envelope_key_count(object: &serde_json::Map<String, Value>) -> bool {
    object.len() == ENVELOPE_KEYS.len() || object.len() == ENVELOPE_KEYS.len() - 1
}

/// Checks that each record names a file that has a digest, and that the two lists have equal length.
fn check_record_digests(
    records: &[Value],
    digests: &serde_json::Map<String, Value>,
) -> Result<(), ()> {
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

#[cfg(test)]
mod refactor_tests {
    use super::*;
    use serde_json::{Map, json};

    const DIGEST: &str = "0123456789abcdef0123456789abcdef";

    fn record(file: &str, embedding: Vec<f32>) -> SkillRecord {
        SkillRecord {
            name: "Sample".into(),
            description: "Description".into(),
            file: file.into(),
            embedding_text: "searchable text".into(),
            embedding,
            nested: false,
            duplicate: false,
            agent: None,
        }
    }

    fn identity_base() -> Value {
        json!({"provider": "local", "model": "demo", "preprocessing_version": 2})
    }

    fn valid_manifest() -> Value {
        json!({
            "schema_version": 2,
            "built_at": "2026-01-01T00:00:00Z",
            "skill_count": 0,
            "skills_md5": DIGEST,
            "file_md5": {},
            "embedding_parameters": identity_base()
        })
    }

    fn edited(edit: impl FnOnce(&mut Value)) -> Value {
        let mut value = valid_manifest();
        edit(&mut value);
        value
    }

    fn remove_key(value: &mut Value, key: &str) {
        value.as_object_mut().unwrap().remove(key);
    }

    fn params(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    fn with_value(key: &str, value: Value) -> Value {
        let mut identity = identity_base();
        identity[key] = value;
        identity
    }

    #[test]
    fn manifest_accepts_the_minimal_valid_publication() {
        assert!(validate_manifest(&valid_manifest()).is_ok());
    }

    #[test]
    fn manifest_requires_a_string_timestamp_in_the_strict_format() {
        assert!(validate_manifest(&edited(|m| remove_key(m, "built_at"))).is_err());
        assert!(validate_manifest(&edited(|m| m["built_at"] = json!(false))).is_err());
        assert!(validate_manifest(&edited(|m| m["built_at"] = json!("yesterday"))).is_err());
    }

    #[test]
    fn manifest_description_is_optional_but_must_be_a_string() {
        assert!(validate_manifest(&edited(|m| m["description"] = json!("text"))).is_ok());
        assert!(validate_manifest(&edited(|m| m["description"] = json!(false))).is_err());
    }

    #[test]
    fn manifest_requires_an_unsigned_skill_count() {
        assert!(validate_manifest(&edited(|m| remove_key(m, "skill_count"))).is_err());
        assert!(validate_manifest(&edited(|m| m["skill_count"] = json!("0"))).is_err());
        assert!(validate_manifest(&edited(|m| m["skill_count"] = json!(-1))).is_err());
    }

    #[test]
    fn manifest_requires_a_valid_skills_digest_only_for_schema_two() {
        assert!(validate_manifest(&edited(|m| remove_key(m, "skills_md5"))).is_err());
        assert!(validate_manifest(&edited(|m| m["skills_md5"] = json!("short"))).is_err());
        assert!(
            validate_manifest(&edited(|m| {
                m["schema_version"] = json!(3);
                remove_key(m, "skills_md5");
            }))
            .is_ok()
        );
        assert!(
            validate_manifest(&edited(|m| {
                remove_key(m, "schema_version");
                remove_key(m, "skills_md5");
            }))
            .is_ok()
        );
        assert!(
            validate_manifest(&edited(|m| {
                m["schema_version"] = json!(2.0);
                remove_key(m, "skills_md5");
            }))
            .is_ok()
        );
    }

    #[test]
    fn manifest_file_digests_need_absolute_paths_and_md5_values() {
        assert!(validate_manifest(&edited(|m| remove_key(m, "file_md5"))).is_err());
        assert!(validate_manifest(&edited(|m| m["file_md5"] = json!([]))).is_err());
        assert!(
            validate_manifest(&edited(|m| m["file_md5"] = json!({"a/SKILL.md": DIGEST}))).is_err()
        );
        assert!(
            validate_manifest(&edited(|m| m["file_md5"] = json!({"/a/SKILL.md": "short"})))
                .is_err()
        );
        assert!(validate_manifest(&edited(|m| m["file_md5"] = json!({"/a/SKILL.md": 7}))).is_err());
        assert!(
            validate_manifest(&edited(|m| m["file_md5"] = json!({"/a/SKILL.md": DIGEST}))).is_ok()
        );
    }

    #[test]
    fn manifest_parameters_must_be_an_object_with_typed_identity_fields() {
        let p = |edit: fn(&mut Value)| edited(|m| edit(&mut m["embedding_parameters"]));
        assert!(validate_manifest(&edited(|m| remove_key(m, "embedding_parameters"))).is_err());
        assert!(validate_manifest(&edited(|m| m["embedding_parameters"] = json!([]))).is_err());
        assert!(validate_manifest(&p(|v| remove_key(v, "provider"))).is_err());
        assert!(validate_manifest(&p(|v| v["provider"] = json!(1))).is_err());
        assert!(validate_manifest(&p(|v| remove_key(v, "model"))).is_err());
        assert!(validate_manifest(&p(|v| v["model"] = json!(1))).is_err());
        assert!(validate_manifest(&p(|v| remove_key(v, "preprocessing_version"))).is_err());
        assert!(validate_manifest(&p(|v| v["preprocessing_version"] = json!("2"))).is_err());
        assert!(validate_manifest(&p(|v| v["preprocessing_version"] = json!(2.5))).is_err());
        assert!(validate_manifest(&p(|v| v["endpoint"] = json!(4))).is_err());
        assert!(validate_manifest(&p(|v| v["dimensions"] = json!(0))).is_err());
        assert!(validate_manifest(&p(|v| v["dimensions"] = json!("3"))).is_err());
        assert!(validate_manifest(&p(|v| v["dimensions"] = json!(3))).is_ok());
        assert!(validate_manifest(&p(|v| v["query_prefix"] = json!(1))).is_err());
        assert!(validate_manifest(&p(|v| v["document_prefix"] = json!(1))).is_err());
        assert!(validate_manifest(&p(|v| v["query_parameters"] = json!([]))).is_err());
        assert!(validate_manifest(&p(|v| v["document_parameters"] = json!("x"))).is_err());
        assert!(validate_manifest(&p(|v| v["extra"] = json!(1))).is_err());
        assert!(validate_manifest(&p(|v| v["query_prefix"] = json!("q:"))).is_ok());
        assert!(validate_manifest(&p(|v| v["query_parameters"] = json!({"custom": 1}))).is_ok());
    }

    #[test]
    fn manifest_checks_encoder_rules_after_identity_fields() {
        assert!(
            validate_manifest(&edited(
                |m| m["embedding_parameters"]["provider"] = json!("unknown")
            ))
            .is_err()
        );
        assert!(
            validate_manifest(&edited(
                |m| m["embedding_parameters"]["provider"] = json!("api")
            ))
            .is_err()
        );
        assert!(
            validate_manifest(&edited(|m| {
                m["embedding_parameters"]["provider"] = json!("api");
                m["embedding_parameters"]["endpoint"] = json!("https://api.test");
            }))
            .is_ok()
        );
    }

    #[test]
    fn database_identity_accepts_the_minimal_identity() {
        assert!(validate_database_identity(&identity_base()).is_ok());
    }

    #[test]
    fn database_identity_must_be_an_object() {
        assert!(validate_database_identity(&json!("text")).is_err());
        assert!(validate_database_identity(&json!([])).is_err());
    }

    #[test]
    fn database_identity_rejects_unknown_keys() {
        let mut value = identity_base();
        value["extra"] = json!(1);
        assert!(validate_database_identity(&value).is_err());
    }

    #[test]
    fn database_identity_checks_each_required_and_typed_field() {
        let mut missing_provider = identity_base();
        remove_key(&mut missing_provider, "provider");
        assert!(validate_database_identity(&missing_provider).is_err());
        assert!(validate_database_identity(&with_value("provider", json!(1))).is_err());
        let mut missing_model = identity_base();
        remove_key(&mut missing_model, "model");
        assert!(validate_database_identity(&missing_model).is_err());
        assert!(validate_database_identity(&with_value("model", json!(1))).is_err());
        assert!(
            validate_database_identity(&with_value("preprocessing_version", json!("2"))).is_err()
        );
        assert!(validate_database_identity(&with_value("dimensions", json!(0))).is_err());
        assert!(validate_database_identity(&with_value("dimensions", json!(3))).is_ok());
        assert!(validate_database_identity(&with_value("endpoint", json!(1))).is_err());
        assert!(validate_database_identity(&with_value("query_prefix", json!(1))).is_err());
        assert!(validate_database_identity(&with_value("document_prefix", json!(1))).is_err());
        assert!(validate_database_identity(&with_value("query_parameters", json!(1))).is_err());
        assert!(validate_database_identity(&with_value("document_parameters", json!(1))).is_err());
    }

    #[test]
    fn database_identity_delegates_provider_rules_to_the_encoder_check() {
        assert!(validate_database_identity(&with_value("provider", json!("unknown"))).is_err());
        assert!(validate_database_identity(&with_value("provider", json!("api"))).is_err());
    }

    #[test]
    fn encoder_accepts_each_provider_with_its_endpoint_rule() {
        assert!(validate_encoder(&params(identity_base())).is_ok());
        assert!(validate_encoder(&params(json!({"provider": "cli", "model": "m"}))).is_ok());
        assert!(
            validate_encoder(&params(
                json!({"provider": "api", "model": "m", "endpoint": "https://api.test"})
            ))
            .is_ok()
        );
        assert!(
            validate_encoder(&params(
                json!({"provider": "ollama", "model": "m", "endpoint": "http://localhost:11434"})
            ))
            .is_ok()
        );
    }

    #[test]
    fn encoder_rejects_unknown_provider_and_blank_or_missing_model() {
        assert!(validate_encoder(&params(json!({"provider": "unknown", "model": "m"}))).is_err());
        assert!(validate_encoder(&params(json!({"provider": 1, "model": "m"}))).is_err());
        assert!(validate_encoder(&params(json!({"provider": "local", "model": ""}))).is_err());
        assert!(validate_encoder(&params(json!({"provider": "local", "model": "   "}))).is_err());
        assert!(validate_encoder(&params(json!({"provider": "local", "model": 1}))).is_err());
    }

    #[test]
    fn encoder_endpoint_rules_depend_on_provider() {
        let local_endpoint =
            json!({"provider": "local", "model": "m", "endpoint": "https://x.test"});
        assert!(validate_encoder(&params(local_endpoint)).is_err());
        let cli_endpoint = json!({"provider": "cli", "model": "m", "endpoint": "https://x.test"});
        assert!(validate_encoder(&params(cli_endpoint)).is_err());
        assert!(validate_encoder(&params(json!({"provider": "api", "model": "m"}))).is_err());
        let numeric = json!({"provider": "api", "model": "m", "endpoint": 1});
        assert!(validate_encoder(&params(numeric)).is_err());
        let file_scheme = json!({"provider": "api", "model": "m", "endpoint": "file:///m"});
        assert!(validate_encoder(&params(file_scheme)).is_err());
        let ftp_scheme = json!({"provider": "api", "model": "m", "endpoint": "ftp://x"});
        assert!(validate_encoder(&params(ftp_scheme)).is_err());
        let not_url = json!({"provider": "api", "model": "m", "endpoint": "not a url"});
        assert!(validate_encoder(&params(not_url)).is_err());
        let ollama = json!({"provider": "ollama", "model": "m", "endpoint": "https://x.test"});
        assert!(validate_encoder(&params(ollama)).is_ok());
    }

    #[test]
    fn encoder_prefixes_must_be_non_empty_strings_when_present() {
        for key in ["query_prefix", "document_prefix"] {
            let empty = json!({"provider": "local", "model": "m", (key): ""});
            assert!(validate_encoder(&params(empty)).is_err());
            let numeric = json!({"provider": "local", "model": "m", (key): 1});
            assert!(validate_encoder(&params(numeric)).is_err());
            let filled = json!({"provider": "local", "model": "m", (key): "q:"});
            assert!(validate_encoder(&params(filled)).is_ok());
        }
    }

    #[test]
    fn encoder_role_parameters_must_be_nonempty_objects_without_reserved_keys() {
        for key in ["query_parameters", "document_parameters"] {
            let empty = json!({"provider": "local", "model": "m", (key): {}});
            assert!(validate_encoder(&params(empty)).is_err());
            let array = json!({"provider": "local", "model": "m", (key): []});
            assert!(validate_encoder(&params(array)).is_err());
            for reserved in ["model", "input", "dimensions", "encoding_format"] {
                let reserved_key =
                    json!({"provider": "local", "model": "m", (key): {(reserved): 1}});
                assert!(validate_encoder(&params(reserved_key)).is_err());
            }
            let custom = json!({"provider": "local", "model": "m", (key): {"custom": 1}});
            assert!(validate_encoder(&params(custom)).is_ok());
        }
    }

    fn envelope() -> Value {
        json!({
            "schema_version": 3,
            "embedding_parameters": identity_base(),
            "built_at": "2026-01-01T00:00:00Z",
            "skill_count": 1,
            "file_md5": {"/a/SKILL.md": DIGEST},
            "skills": [{"file": "/a/SKILL.md"}]
        })
    }

    #[test]
    fn envelope_accepts_six_or_seven_known_keys() {
        assert!(validate_envelope(&envelope()).is_ok());
        let mut with_description = envelope();
        with_description["description"] = json!("text");
        assert!(validate_envelope(&with_description).is_ok());
        let mut bad_description = envelope();
        bad_description["description"] = json!(false);
        assert!(validate_envelope(&bad_description).is_err());
    }

    #[test]
    fn envelope_rejects_wrong_key_counts_and_unknown_keys() {
        let mut five = envelope();
        remove_key(&mut five, "built_at");
        assert!(validate_envelope(&five).is_err());
        let mut unknown = envelope();
        unknown["description"] = json!("text");
        unknown["extra"] = json!(1);
        assert!(validate_envelope(&unknown).is_err());
        let mut unknown_six = envelope();
        remove_key(&mut unknown_six, "built_at");
        unknown_six["extra"] = json!(1);
        assert!(validate_envelope(&unknown_six).is_err());
    }

    #[test]
    fn envelope_requires_skill_array_and_digest_object() {
        assert!(validate_envelope(&json!([])).is_err());
        let mut skills = envelope();
        skills["skills"] = json!("x");
        assert!(validate_envelope(&skills).is_err());
        let mut digests = envelope();
        digests["file_md5"] = json!([]);
        assert!(validate_envelope(&digests).is_err());
    }

    #[test]
    fn envelope_requires_matching_counts_and_record_files() {
        let mut extra_digest = envelope();
        extra_digest["file_md5"]["/b/SKILL.md"] = json!(DIGEST);
        assert!(validate_envelope(&extra_digest).is_err());
        let mut no_file = envelope();
        no_file["skills"] = json!([{"name": "x"}]);
        assert!(validate_envelope(&no_file).is_err());
        let mut other_file = envelope();
        other_file["skills"] = json!([{"file": "/b/SKILL.md"}]);
        assert!(validate_envelope(&other_file).is_err());
    }

    #[test]
    fn records_accept_an_empty_catalogue() {
        assert!(validate_records(&[]).is_ok());
    }

    #[test]
    fn records_reject_duplicate_paths() {
        let records = [
            record("/a/SKILL.md", vec![1.0]),
            record("/a/SKILL.md", vec![2.0]),
        ];
        assert!(validate_records(&records).is_err());
    }

    #[test]
    fn records_reject_empty_vectors() {
        assert!(validate_records(&[record("/a/SKILL.md", vec![])]).is_err());
    }

    #[test]
    fn records_reject_non_finite_components() {
        for value in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
            assert!(validate_records(&[record("/a/SKILL.md", vec![value])]).is_err());
        }
        assert!(validate_records(&[record("/a/SKILL.md", vec![0.5])]).is_ok());
    }

    #[test]
    fn records_require_one_vector_length_across_the_catalogue() {
        let mismatch = [
            record("/a/SKILL.md", vec![1.0]),
            record("/b/SKILL.md", vec![1.0, 2.0]),
        ];
        assert!(validate_records(&mismatch).is_err());
        let matching = [
            record("/a/SKILL.md", vec![1.0, 2.0]),
            record("/b/SKILL.md", vec![3.0, 4.0]),
        ];
        assert!(validate_records(&matching).is_ok());
    }

    #[test]
    fn absolute_paths_accept_each_pinned_shape() {
        for path in [
            "/a",
            "/a/b.md",
            "/a b/c",
            "/\u{e9}/x",
            "/.b/c",
            "/a/..b",
            "/a/b..",
            "///x",
            "//server/share",
            "/C:/a",
            "C:/a",
            "c:/a",
            "Z:/a/b/c.md",
        ] {
            assert!(valid_absolute_path(path), "rejected {path}");
        }
    }

    #[test]
    fn absolute_paths_reject_each_pinned_shape() {
        for path in [
            "",
            "/",
            "//",
            "///",
            "C:",
            "C:/",
            "c:",
            "C:a/b",
            "C:\\a",
            "C:/a\\b",
            "/a\\b",
            "\\\\server\\share",
            "\\a",
            "relative/path",
            "a",
            "./a",
            "../a",
            "1:/a",
            "ab:/x",
            "Ab/x",
            "ab/x",
            "C:ab/c",
            "C:a",
            "C:abc",
            "\u{c9}:/a",
            "/a//b",
            "/a/",
            "/a/./b",
            "/a/../b",
            "/.",
            "/..",
            "/a/.",
            "C:/a/./b",
            "C:/a/../b",
            "C:/a//b",
            "C:/a/",
            "C:/.",
            "/a\0b",
        ] {
            assert!(!valid_absolute_path(path), "accepted {path:?}");
        }
    }

    #[test]
    fn identity_values_compare_by_json_type_and_value() {
        let string = json!("a");
        let number = json!(3);
        let float = json!(3.0);
        let max = json!(u64::MAX);
        let object = json!({"k": 1});
        assert!(same_identity_value(None, None));
        assert!(!same_identity_value(None, Some(&string)));
        assert!(!same_identity_value(Some(&string), None));
        assert!(same_identity_value(Some(&string), Some(&json!("a"))));
        assert!(!same_identity_value(Some(&string), Some(&json!("b"))));
        assert!(same_identity_value(Some(&number), Some(&json!(3))));
        assert!(!same_identity_value(Some(&number), Some(&json!(4))));
        assert!(!same_identity_value(Some(&number), Some(&float)));
        assert!(same_identity_value(Some(&max), Some(&json!(u64::MAX))));
        assert!(same_identity_value(Some(&json!(-1)), Some(&json!(-1))));
        assert!(!same_identity_value(Some(&json!(-1)), Some(&json!(1))));
        assert!(same_identity_value(Some(&object), Some(&json!({"k": 1}))));
        assert!(!same_identity_value(Some(&object), Some(&json!({"k": 2}))));
        assert!(!same_identity_value(Some(&string), Some(&number)));
    }

    #[test]
    fn helper_forbidden_characters_are_empty_backslash_or_nul() {
        assert!(has_forbidden_character(""));
        assert!(has_forbidden_character("a\\b"));
        assert!(has_forbidden_character("a\0b"));
        assert!(!has_forbidden_character("/a/b"));
    }

    #[test]
    fn helper_strip_absolute_root_returns_the_rest_after_a_root() {
        assert_eq!(strip_absolute_root("//a/b"), Some("a/b"));
        assert_eq!(strip_absolute_root("/a/b"), Some("a/b"));
        assert_eq!(strip_absolute_root("C:/a"), Some("a"));
        assert_eq!(strip_absolute_root("relative"), None);
    }

    #[test]
    fn helper_drive_root_needs_a_letter_colon_and_slash() {
        assert!(is_drive_root("C:/a"));
        assert!(!is_drive_root("C:a"));
        assert!(!is_drive_root("1:/a"));
        assert!(!is_drive_root("C:"));
    }

    #[test]
    fn helper_clean_segments_reject_empty_and_dot_segments() {
        assert!(has_clean_segments("a/b"));
        assert!(!has_clean_segments(""));
        assert!(!has_clean_segments("a//b"));
        assert!(!has_clean_segments("a/./b"));
        assert!(!has_clean_segments("a/../b"));
        assert!(is_clean_segment("..b"));
        assert!(!is_clean_segment("."));
    }

    #[test]
    fn helper_numbers_compare_by_integer_value() {
        assert!(same_number(
            &serde_json::Number::from(3),
            &serde_json::Number::from(3)
        ));
        assert!(!same_number(
            &serde_json::Number::from(3),
            &serde_json::Number::from_f64(3.0).unwrap()
        ));
    }

    #[test]
    fn helper_record_entry_rejects_repeated_paths_empty_or_nonfinite_vectors() {
        let first = record("/a/SKILL.md", vec![1.0]);
        let second = record("/a/SKILL.md", vec![1.0]);
        let mut paths = HashSet::new();
        assert!(check_record_entry(&first, &mut paths).is_ok());
        assert!(check_record_entry(&second, &mut paths).is_err());
        assert!(check_record_entry(&record("/b/SKILL.md", vec![]), &mut HashSet::new()).is_err());
        assert!(
            check_record_entry(&record("/c/SKILL.md", vec![f32::NAN]), &mut HashSet::new())
                .is_err()
        );
    }

    #[test]
    fn helper_dimension_records_the_first_length_then_compares() {
        let mut dimensions = None;
        assert!(check_dimension(&mut dimensions, 2).is_ok());
        assert_eq!(dimensions, Some(2));
        assert!(check_dimension(&mut dimensions, 2).is_ok());
        assert!(check_dimension(&mut dimensions, 3).is_err());
    }

    #[test]
    fn helper_envelope_keys_accept_six_or_seven_known_keys() {
        let value = envelope();
        assert!(has_envelope_key_count(value.as_object().unwrap()));
        assert!(check_envelope_keys(value.as_object().unwrap()).is_ok());
        let mut bad = envelope();
        bad["description"] = json!(false);
        assert!(check_envelope_keys(bad.as_object().unwrap()).is_err());
        let mut five = envelope();
        remove_key(&mut five, "built_at");
        assert!(!has_envelope_key_count(five.as_object().unwrap()));
    }

    #[test]
    fn helper_record_digests_must_name_each_record_file() {
        let digests = json!({"/a/SKILL.md": DIGEST});
        let matching = json!([{"file": "/a/SKILL.md"}]);
        assert!(
            check_record_digests(matching.as_array().unwrap(), digests.as_object().unwrap())
                .is_ok()
        );
        let other = json!([{"file": "/b/SKILL.md"}]);
        assert!(
            check_record_digests(other.as_array().unwrap(), digests.as_object().unwrap()).is_err()
        );
    }

    #[test]
    fn helper_provider_and_model_checks_reject_unknown_provider_and_blank_model() {
        assert!(check_provider_and_model(&params(identity_base()), "local").is_ok());
        assert!(check_provider_and_model(&params(identity_base()), "unknown").is_err());
        let blank = json!({"provider": "local", "model": " "});
        assert!(check_provider_and_model(&params(blank), "local").is_err());
    }

    #[test]
    fn helper_prefixes_and_role_parameters_reject_bad_values() {
        assert!(check_prefixes(&params(json!({"query_prefix": ""}))).is_err());
        assert!(check_prefixes(&params(json!({"query_prefix": "q"}))).is_ok());
        assert!(check_role_parameters(&params(json!({"query_parameters": {}}))).is_err());
        assert!(check_role_parameters(&params(json!({"query_parameters": {"x": 1}}))).is_ok());
    }

    #[test]
    fn helper_identity_shape_splits_keys_scalars_and_parameters() {
        assert!(check_identity_shape(&params(identity_base())).is_ok());
        assert!(has_unknown_identity_key(&params(json!({"extra": 1}))));
        assert!(!has_invalid_identity_scalar(&params(identity_base())));
        assert!(has_invalid_identity_scalar(&params(
            json!({"provider": 1, "model": "m"})
        )));
        assert!(has_invalid_identity_parameters(&params(
            json!({"query_prefix": 1})
        )));
        assert!(!has_invalid_identity_parameters(&params(identity_base())));
    }

    #[test]
    fn helper_manifest_header_parts_accept_the_valid_manifest() {
        let manifest = valid_manifest();
        assert!(check_manifest_header(&manifest).is_ok());
        assert!(has_valid_built_at(&manifest));
        assert!(!has_invalid_description(&manifest));
        assert!(has_unsigned_skill_count(&manifest));
        assert!(has_skills_digest_when_schema_two(&manifest));
        assert!(check_file_digests(&manifest).is_ok());
    }

    #[test]
    fn helper_digest_path_check_flags_relative_keys() {
        assert!(!has_invalid_digest_paths(&valid_manifest()));
        let relative = json!({"file_md5": {"a/SKILL.md": DIGEST}});
        assert!(has_invalid_digest_paths(&relative));
    }

    #[test]
    fn helper_json_schema_and_envelope_readers_name_the_file() {
        let path = Path::new("index.json");
        assert!(check_json_schema(&json!({"schema_version": 3}), path).is_ok());
        assert!(check_json_schema(&json!({"schema_version": 4}), path).is_err());
        assert!(check_json_schema(&json!({}), path).is_err());
        assert!(read_json_index(Path::new("missing-index.json")).is_err());
        assert!(!is_sqlite_file(Path::new("missing-index.sqlite")));
    }

    #[test]
    fn helper_record_checks_cover_fields_counts_and_dimensions() {
        let path = Path::new("index.json");
        let good = record("/a/SKILL.md", vec![1.0, 2.0]);
        assert!(check_record_fields(std::slice::from_ref(&good), path).is_ok());
        assert!(
            check_record_counts(
                &json!({"skill_count": 1}),
                std::slice::from_ref(&good),
                &json!({}),
                path
            )
            .is_ok()
        );
        assert!(
            check_record_counts(
                &json!({"skill_count": 2}),
                std::slice::from_ref(&good),
                &json!({}),
                path
            )
            .is_err()
        );
        assert!(dimensions_disagree(
            &json!({"dimensions": 3}),
            std::slice::from_ref(&good)
        ));
        assert!(!dimensions_disagree(
            &json!({}),
            std::slice::from_ref(&good)
        ));
        assert!(
            read_json_records(&json!({"skills": []}), path)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn helper_default_candidates_are_listed_root_first() {
        let candidates = default_candidates(Path::new("install"), Path::new("skills"));
        assert_eq!(candidates.len(), 7);
        assert!(candidates[0].ends_with("skill-finder.index.sqlite"));
        assert!(candidates[6].ends_with("index.json"));
        assert!(load_first_existing(&[]).unwrap().is_none());
    }

    #[test]
    fn helper_publication_helpers_report_absence() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!publication_exists(dir.path()).unwrap());
        assert!(!selected_index_exists(&dir.path().join("index.json")).unwrap());
        assert!(check_identity(&identity_base(), None).is_ok());
        let other = with_value("model", json!("other"));
        assert!(check_identity(&identity_base(), Some(&other)).is_err());
        assert!(read_manifest(&dir.path().join("manifest.json")).is_err());
        assert!(parse_skill_records(b"[]", dir.path()).unwrap().is_empty());
        assert!(parse_skill_records(b"{}", dir.path()).is_err());
    }

    #[test]
    fn helper_publication_file_pair_and_schema_checks() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let skills = data.join("skills.json");
        let manifest = data.join("manifest.json");
        assert!(check_publication_files(data, &skills, &manifest).is_err());
        std::fs::write(&skills, b"[]").unwrap();
        assert!(check_publication_files(data, &skills, &manifest).is_err());
        assert!(check_manifest_schema(&json!({"schema_version": 2}), data, &manifest).is_ok());
        assert!(check_manifest_schema(&json!({"schema_version": 3}), data, &manifest).is_err());
        assert!(manifest_parameters(&valid_manifest(), &manifest).is_ok());
        let no_parameters = json!({});
        assert!(manifest_parameters(&no_parameters, &manifest).is_err());
    }

    #[test]
    fn helper_publication_record_and_count_checks() {
        let dir = tempfile::tempdir().unwrap();
        let good = record("/a/SKILL.md", vec![1.0]);
        let relative = record("a/SKILL.md", vec![1.0]);
        assert!(check_record_fields_publication(std::slice::from_ref(&good), dir.path()).is_ok());
        assert!(
            check_record_fields_publication(std::slice::from_ref(&relative), dir.path()).is_err()
        );
        assert!(
            check_publication_counts(
                &json!({"skill_count": 1}),
                &json!({}),
                std::slice::from_ref(&good),
                dir.path()
            )
            .is_ok()
        );
        assert!(
            check_publication_counts(
                &json!({"skill_count": 2}),
                &json!({}),
                std::slice::from_ref(&good),
                dir.path()
            )
            .is_err()
        );
    }

    #[test]
    fn helper_loaders_keep_their_signatures() {
        let _: fn(&Path, Option<&Value>) -> Result<Snapshot, String> = load_selected_index;
        let _: fn(&Path, Option<&Value>) -> Result<Snapshot, String> = load_publication;
        let _: fn(&Path) -> Result<Snapshot, String> = load_sqlite_file;
        let _: fn(&Path, &Path, &Value) -> Result<Vec<u8>, String> = read_skills_bytes;
        let _: for<'a> fn(&'a Value, &Path) -> Result<&'a Value, String> = manifest_parameters;
        let _: fn(&Path, &Path, &Path) -> Result<(), String> = check_publication_files;
        let _: fn(&Path, &Path) -> Vec<PathBuf> = default_candidates;
        let _: fn(&Value) -> bool = has_invalid_digest_paths;
    }
}
