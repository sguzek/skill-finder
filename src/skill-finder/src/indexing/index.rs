//! Incremental skill-index construction and snapshot reads.

use crate::indexing::summary::RebuildStats;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::indexing::config::Config;
use crate::indexing::discovery::{DiscoveredSkill, Discovery, discover};
use crate::indexing::embed::Embedder;
use crate::indexing::logging::{Logger, debug};
use crate::indexing::{preprocess, publication};

/// Published skill-index format version.
pub const SCHEMA_VERSION: u32 = 5;
const LOCK_TIMEOUT: Duration = Duration::from_secs(30);

/// One valid discovered skill and its semantic vector.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SkillRecord {
    /// Skill folder name.
    pub name: String,
    /// Short description from the skill frontmatter.
    pub description: String,
    /// Exact text supplied to the embedding provider.
    #[serde(default)]
    pub embedding_text: String,
    /// Absolute path to `SKILL.md`, with forward slashes.
    pub file: String,
    /// Embedding produced from the skill text.
    pub embedding: Vec<f32>,
    /// Whether the skill folder is deeper than one level below the root.
    pub nested: bool,
    /// Whether this record lost canonical-name selection to another record.
    pub duplicate: bool,
    /// Agent scope of the skill (`.<agent>` folder in the root); `None` for global skills.
    #[serde(default)]
    pub agent: Option<String>,
}

/// Metadata describing the matching published skill snapshot.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Manifest {
    /// Index data-contract schema version.
    pub schema_version: u32,
    /// Provider, model, endpoint, and preprocessing identity.
    pub embedding_parameters: Value,
    /// UTC time when this snapshot was built.
    pub built_at: String,
    /// Number of skill records in the publication.
    pub skill_count: usize,
    /// Legacy schema-two pair checksum; omitted from schema-three publications.
    #[serde(default)]
    pub skills_md5: String,
    /// MD5 digests keyed by included absolute skill path with forward slashes.
    pub file_md5: BTreeMap<String, String>,
    /// Optional human description of the indexed skill repository.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Summary of a successfully published rebuild.
#[derive(Clone, Debug)]
pub struct BuildResult {
    /// Metadata for the newly published snapshot.
    pub manifest: Manifest,
    /// Number of discovered but invalid skills.
    pub broken: usize,
    /// Number of valid nested skills.
    pub nested: usize,
    /// Number of valid duplicate skills.
    pub duplicate: usize,
    /// Number of embeddings generated during this run.
    pub embedded: usize,
}

/// Build and atomically publish the complete discovered index.
pub fn rebuild(
    config: &Config,
    force: bool,
    embedder: &mut dyn Embedder,
) -> Result<BuildResult, String> {
    rebuild_with_stats(config, force, embedder, &mut RebuildStats::default())
}

/// Build with current-run measurements, retained even when publication fails.
pub fn rebuild_with_stats(
    config: &Config,
    force: bool,
    embedder: &mut dyn Embedder,
    stats: &mut RebuildStats,
) -> Result<BuildResult, String> {
    rebuild_measured(config, force, embedder, stats, None)
}

/// Rebuild while the caller retains the publication lock acquired before model selection.
pub(crate) fn rebuild_with_lock(
    config: &Config,
    force: bool,
    embedder: &mut dyn Embedder,
    stats: &mut RebuildStats,
    lock: &publication::IndexLock,
) -> Result<BuildResult, String> {
    rebuild_measured(config, force, embedder, stats, Some(lock))
}

fn rebuild_measured(
    config: &Config,
    force: bool,
    embedder: &mut dyn Embedder,
    stats: &mut RebuildStats,
    held_lock: Option<&publication::IndexLock>,
) -> Result<BuildResult, String> {
    *stats = RebuildStats::default();
    match run_rebuild(config, force, embedder, stats, held_lock) {
        Ok(build) => Ok(build),
        Err(error) => {
            println!("Failed: {error}");
            Err(error)
        }
    }
}

fn run_rebuild(
    config: &Config,
    force: bool,
    embedder: &mut dyn Embedder,
    stats: &mut RebuildStats,
    held_lock: Option<&publication::IndexLock>,
) -> Result<BuildResult, String> {
    let data = config.index_path();
    let state = publication::state_dir(&data);
    let _owned_lock = if held_lock.is_none() {
        Some(publication::IndexLock::acquire(&state, LOCK_TIMEOUT)?)
    } else {
        None
    };
    debug("acquired publication lock");
    let _legacy_lock = if held_lock.is_none() {
        lock_legacy(config)?
    } else {
        None
    };

    let logger = Logger::new(&state);
    logger.write("INFO", None, "BUILD START")?;
    let result = rebuild_locked(config, force, embedder, &data, &logger, stats);
    match result {
        Ok(build) => {
            println!(
                "Done: {} indexed, {} broken, {} nested, {} duplicate",
                build.manifest.skill_count, build.broken, build.nested, build.duplicate
            );
            if let Err(error) = logger.write("INFO", None, "BUILD COMPLETE") {
                println!(
                    "Warning: the index was published, but completion diagnostics could not be written to {}: {error}. Close programs using the log, then check it again.",
                    logger.path().display()
                );
                return Ok(build);
            }
            Ok(build)
        }
        Err(error) => {
            let _ = logger.write("ERROR", None, &error);
            let _ = logger.write("INFO", None, "BUILD FAILED");
            Err(error)
        }
    }
}

fn rebuild_locked(
    config: &Config,
    force: bool,
    embedder: &mut dyn Embedder,
    data: &Path,
    logger: &Logger,
    stats: &mut RebuildStats,
) -> Result<BuildResult, String> {
    reject_json_destination(data)?;
    let old = snapshot_for_rebuild(config)?;
    let prior_ids = if old.is_some() && database_file(data)? {
        crate::indexing::database::skill_ids(data)?
    } else {
        BTreeMap::new()
    };
    let discovery = discover_skills(config, logger)?;
    let identity = config.identity();
    let full_rebuild = force
        || old
            .as_ref()
            .is_none_or(|(manifest, _)| manifest.embedding_parameters != identity);
    debug(&format!(
        "rebuild mode: {}; force={}, prior_snapshot={}",
        if full_rebuild { "full" } else { "incremental" },
        force,
        old.is_some()
    ));
    let old_records = old
        .as_ref()
        .map(|(_, records)| {
            records
                .iter()
                .cloned()
                .map(|record| (record.file.clone(), record))
                .collect::<HashMap<_, _>>()
        })
        .unwrap_or_default();
    let (records, file_md5, embedded) = embed_discovered(
        &discovery.skills,
        config,
        (old.as_ref().map(|(manifest, _)| manifest), &old_records),
        full_rebuild,
        embedder,
        logger,
        stats,
    )?;
    debug(&format!(
        "embedding complete: {} embedded, {} reused",
        embedded,
        records.len().saturating_sub(embedded)
    ));
    println!(
        "Embedding: {}/{} skills",
        records.len(),
        discovery.skills.len()
    );
    let description = config
        .description
        .clone()
        .or_else(|| {
            old.as_ref()
                .and_then(|(manifest, _)| manifest.description.clone())
        })
        .or_else(|| {
            old.is_none().then(|| {
                format!(
                    "Global repository of all skills installed at {}",
                    config.skills.root.display()
                )
            })
        });
    let manifest = publish_snapshot(data, records, file_md5, identity, description, &prior_ids)?;
    Ok(BuildResult {
        manifest,
        broken: discovery.broken.len(),
        nested: discovery.skills.iter().filter(|skill| skill.nested).count(),
        duplicate: discovery
            .skills
            .iter()
            .filter(|skill| skill.duplicate)
            .count(),
        embedded,
    })
}

fn discover_skills(config: &Config, logger: &Logger) -> Result<Discovery, String> {
    let discovery = discover(
        &config.skills.root,
        config.skills.discovery_depth,
        &config.skills.exclude_paths,
        &config.skills.include_dirs,
    )?;
    for warning in &discovery.warnings {
        logger.write("WARN", Some(&warning.file), &warning.message)?;
    }
    debug(&format!(
        "discovery found {} valid and {} broken skills",
        discovery.skills.len(),
        discovery.broken.len()
    ));
    println!("Discovery: {} skills found", discovery.skills.len());
    if discovery.skills.is_empty() {
        return Err(format!(
            "No valid skills were found under {}. Possible causes: the folder is empty, every SKILL.md is invalid, or exclude_paths hides them. Inspect the validation details in {}. The previous index was kept.",
            config.skills.root.display(),
            logger.path().display()
        ));
    }
    Ok(discovery)
}

type EmbeddedRecords = (Vec<SkillRecord>, BTreeMap<String, String>, usize);

fn embed_discovered(
    skills: &[DiscoveredSkill],
    settings: &Config,
    previous: (Option<&Manifest>, &HashMap<String, SkillRecord>),
    full_rebuild: bool,
    embedder: &mut dyn Embedder,
    logger: &Logger,
    stats: &mut RebuildStats,
) -> Result<EmbeddedRecords, String> {
    let (old_manifest, old_records) = previous;
    let root = &settings.skills.root;
    let config = &settings.embedding.options;
    config.validate()?;
    let mut records = Vec::with_capacity(skills.len());
    let mut pending = Vec::new();
    let mut file_md5 = BTreeMap::new();
    for skill in skills {
        let file = absolute_slashes(root, &skill.file);
        let embedding_text = format!(
            "{}{}",
            config.document_prefix,
            preprocess::skill_text(&skill.name, &skill.description, &skill.raw)
        );
        file_md5.insert(file.clone(), skill.md5.clone());
        let reusable = !full_rebuild
            && old_records.get(&file).is_some_and(|record| {
                old_manifest
                    .is_some_and(|manifest| manifest.file_md5.get(&file) == Some(&skill.md5))
                    && record.name == skill.name
                    && record.agent == skill.agent
                    && record.description == skill.description
                    && record.embedding_text == embedding_text
            });
        let embedding = if reusable {
            old_records[&file].embedding.clone()
        } else {
            pending.push(records.len());
            Vec::new()
        };
        records.push(SkillRecord {
            name: skill.name.clone(),
            description: skill.description.clone(),
            embedding_text,
            file,
            embedding,
            nested: skill.nested,
            duplicate: skill.duplicate,
            agent: skill.agent.clone(),
        });
    }
    stats.reused = records.len() - pending.len();
    let failures = embed_pending(&mut records, &pending, config.batch_size, embedder, stats);
    let failures = validate_embedded(&records, failures, config.dimensions);
    stats.failed = failures.len();
    stats.vector_length = records
        .iter()
        .find(|record| !failures.iter().any(|(path, _)| path == &record.file))
        .map(|record| record.embedding.len());
    if !failures.is_empty() {
        for (path, error) in &failures {
            logger.write("ERROR", Some(path), error)?;
        }
        let (path, reason) = &failures[0];
        return Err(format!(
            "{} of {} skills could not be embedded, so nothing was published and the previous index was kept. The first failure was {path}: {reason}. Check that the embedding provider is running and the settings are correct, read {} for every failure, then run: skill-finder rebuild",
            failures.len(),
            skills.len(),
            logger.path().display()
        ));
    }
    debug(&format!("validated {} vectors", records.len()));
    Ok((records, file_md5, pending.len()))
}

fn embed_pending(
    records: &mut [SkillRecord],
    pending: &[usize],
    batch_size: usize,
    embedder: &mut dyn Embedder,
    stats: &mut RebuildStats,
) -> Vec<(String, String)> {
    let mut failures = Vec::new();
    for chunk in pending.chunks(batch_size) {
        let texts: Vec<_> = chunk
            .iter()
            .map(|index| records[*index].embedding_text.clone())
            .collect();
        let started = Instant::now();
        let responses = embedder.embed_batch(&texts);
        stats.record_batch(started.elapsed(), texts.len());
        if responses.len() != chunk.len() {
            failures.extend(chunk.iter().map(|index| (records[*index].file.clone(), "The embedding batch returned the wrong number of vectors. Correct the provider's input/output correspondence.".into())));
            continue;
        }
        for (index, response) in chunk.iter().zip(responses) {
            match response {
                Ok(vector) => records[*index].embedding = vector,
                Err(error) => failures.push((records[*index].file.clone(), error)),
            }
        }
    }
    failures
}

fn validate_embedded(
    records: &[SkillRecord],
    mut failures: Vec<(String, String)>,
    mut dimension: Option<usize>,
) -> Vec<(String, String)> {
    for record in records {
        if failures.iter().any(|(path, _)| path == &record.file) {
            continue;
        }
        if !valid_vector(&record.embedding) {
            failures.push((record.file.clone(), "The embedding provider returned an empty or non-finite vector. Check the encoder output.".into()));
            continue;
        }
        if dimension.is_some_and(|expected| expected != record.embedding.len()) {
            failures.push((record.file.clone(), "The embedding provider returned a vector with a different dimension. Check that the configured model is consistent.".into()));
            continue;
        }
        dimension = Some(record.embedding.len());
    }
    failures
}

fn publish_snapshot(
    data: &Path,
    records: Vec<SkillRecord>,
    file_md5: BTreeMap<String, String>,
    identity: Value,
    description: Option<String>,
    prior_ids: &BTreeMap<String, i64>,
) -> Result<Manifest, String> {
    let mut records = records;
    records.sort_by(|left, right| left.file.cmp(&right.file));
    let manifest = Manifest {
        schema_version: SCHEMA_VERSION,
        embedding_parameters: identity,
        built_at: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
        skill_count: records.len(),
        skills_md5: String::new(),
        file_md5,
        description,
    };
    let state = publication::state_dir(data);
    fs::create_dir_all(&state).map_err(|error| corrupt(data, &error.to_string()))?;
    let working = tempfile::NamedTempFile::new_in(&state)
        .map_err(|error| corrupt(data, &error.to_string()))?;
    crate::indexing::database::write(working.path(), &manifest, &records, prior_ids)?;
    let bytes = fs::read(working.path()).map_err(|error| corrupt(data, &error.to_string()))?;
    publication::publish_file(data, &bytes)?;
    debug("published standalone SQLite database");
    Ok(manifest)
}

/// Read and validate the currently published snapshot, if one exists.
pub fn read_snapshot(data: &Path) -> Result<Option<(Manifest, Vec<SkillRecord>)>, String> {
    if data.is_dir() {
        let database = data.join("index.sqlite");
        if database.exists() {
            return read_file(&database);
        }
        let selected = data.join("index.json");
        if selected.exists() {
            return read_file(&selected);
        }
        return read_legacy(data);
    }
    read_file(data)
}

fn read_file(path: &Path) -> Result<Option<(Manifest, Vec<SkillRecord>)>, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(None);
        }
        Err(error) => return Err(corrupt(path, &error.to_string())),
    };
    if bytes.starts_with(b"SQLite format 3\0") {
        return crate::indexing::database::read(path).map(Some);
    }
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|error| corrupt(path, &error.to_string()))?;
    let schema = value
        .get("schema_version")
        .and_then(Value::as_u64)
        .ok_or_else(|| corrupt(path, "missing schema version"))?;
    if schema != 3 {
        return Err(format!(
            "The index at {} uses schema version {}, but this indexer writes version {}. Run: skill-finder rebuild.",
            path.display(),
            schema,
            SCHEMA_VERSION
        ));
    }
    if !valid_envelope(&value) {
        return Err(corrupt(path, "unknown or missing publication fields"));
    }
    let manifest: Manifest =
        serde_json::from_value(value.clone()).map_err(|error| corrupt(path, &error.to_string()))?;
    let records: Vec<SkillRecord> = serde_json::from_value(value["skills"].clone())
        .map_err(|error| corrupt(path, &error.to_string()))?;
    if manifest.skill_count != records.len()
        || !valid_metadata(&manifest, &records)
        || !valid_absolute_snapshot(&manifest, &records)
    {
        return Err(corrupt(path, "invalid records or metadata"));
    }
    Ok(Some((manifest, records)))
}

fn read_legacy(data: &Path) -> Result<Option<(Manifest, Vec<SkillRecord>)>, String> {
    let manifest_path = data.join("manifest.json");
    let skills_path = data.join("skills.json");
    let manifest_exists = manifest_path.exists();
    let skills_exists = skills_path.exists();
    if !manifest_exists && !skills_exists {
        return Ok(None);
    }
    if !manifest_exists || !skills_exists {
        return Err(format!(
            "The index at {} is incomplete because one published file is missing. Run: skill-finder rebuild.",
            data.display()
        ));
    }
    let manifest_bytes =
        fs::read(&manifest_path).map_err(|error| corrupt(&manifest_path, &error.to_string()))?;
    let manifest: Manifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|error| corrupt(&manifest_path, &error.to_string()))?;
    if manifest.schema_version != 2 {
        return Err(format!(
            "The index at {} uses schema version {}, but this indexer writes version {}. Run: skill-finder rebuild.",
            data.display(),
            manifest.schema_version,
            SCHEMA_VERSION
        ));
    }
    let skills_bytes =
        fs::read(&skills_path).map_err(|error| corrupt(&skills_path, &error.to_string()))?;
    let records: Vec<SkillRecord> = serde_json::from_slice(&skills_bytes)
        .map_err(|error| corrupt(&skills_path, &error.to_string()))?;
    if manifest.skills_md5 != format!("{:x}", md5::compute(&skills_bytes))
        || manifest.skill_count != records.len()
    {
        return Err(format!(
            "The published index at {} is corrupt or incomplete. Run: skill-finder rebuild.",
            data.display()
        ));
    }
    if is_legacy_snapshot(&manifest, &records) {
        return Err(format!(
            "The index at {} uses a legacy record format with relative paths or missing embedding text. Run: skill-finder rebuild to migrate it.",
            data.display()
        ));
    }
    if !valid_absolute_snapshot(&manifest, &records) {
        return Err(format!(
            "The published index at {} is corrupt or incomplete. Run: skill-finder rebuild.",
            data.display()
        ));
    }
    Ok(Some((manifest, records)))
}

fn snapshot_for_rebuild(config: &Config) -> Result<Option<(Manifest, Vec<SkillRecord>)>, String> {
    match read_selected(config) {
        Ok(snapshot) => Ok(snapshot),
        Err(error) if error.contains("uses schema version") => Ok(None),
        Err(error) if error.contains("uses a legacy record format") => Ok(None),
        Err(error) if error.contains("incompatible storage profile") => Ok(None),
        Err(error) => Err(error),
    }
}

fn valid_vector(vector: &[f32]) -> bool {
    !vector.is_empty() && vector.iter().all(|value| value.is_finite())
}

fn absolute_slashes(root: &Path, relative: &str) -> String {
    root.join(relative).to_string_lossy().replace('\\', "/")
}

fn valid_records(records: &[SkillRecord]) -> bool {
    let mut files = HashSet::new();
    let mut dimension = None;
    for record in records {
        if !files.insert(record.file.as_str()) || !valid_vector(&record.embedding) {
            return false;
        }
        if dimension.is_some_and(|expected| expected != record.embedding.len()) {
            return false;
        }
        dimension = Some(record.embedding.len());
    }
    true
}

fn valid_absolute_snapshot(manifest: &Manifest, records: &[SkillRecord]) -> bool {
    valid_records(records)
        && records.iter().all(|record| {
            Path::new(&record.file).is_absolute()
                && !record.file.contains('\\')
                && !record.embedding_text.is_empty()
        })
        && manifest
            .file_md5
            .keys()
            .all(|path| Path::new(path).is_absolute() && !path.contains('\\'))
        && file_paths_match_manifest(manifest, records)
}

fn is_legacy_snapshot(manifest: &Manifest, records: &[SkillRecord]) -> bool {
    let coherent = valid_records(records) && file_paths_match_manifest(manifest, records);
    let relative_paths = records
        .iter()
        .all(|record| !Path::new(&record.file).is_absolute() && !record.file.contains('\\'))
        && manifest
            .file_md5
            .keys()
            .all(|path| !Path::new(path).is_absolute() && !path.contains('\\'));
    let absolute_paths_missing_text = records
        .iter()
        .any(|record| record.embedding_text.is_empty())
        && records
            .iter()
            .all(|record| Path::new(&record.file).is_absolute() && !record.file.contains('\\'))
        && manifest
            .file_md5
            .keys()
            .all(|path| Path::new(path).is_absolute() && !path.contains('\\'));
    coherent && (relative_paths || absolute_paths_missing_text)
}

fn file_paths_match_manifest(manifest: &Manifest, records: &[SkillRecord]) -> bool {
    records.len() == manifest.file_md5.len()
        && records
            .iter()
            .all(|record| manifest.file_md5.contains_key(&record.file))
}

fn corrupt(path: &Path, detail: &str) -> String {
    format!(
        "The index file {} is corrupt ({detail}). Check or remove the damaged index, then run: skill-finder rebuild.",
        path.display()
    )
}

/// Refuse to recover a legacy publication journal in the source library.
pub(crate) fn lock_legacy(config: &Config) -> Result<Option<publication::IndexLock>, String> {
    if config.output.is_some() || config.index_path().exists() {
        return Ok(None);
    }
    for candidate in [
        config.skills.root.join("skill-index.sqlite"),
        config.installation_root.join("index/index.sqlite"),
        config.installation_root.join("index/index.json"),
        config
            .installation_root
            .parent()
            .unwrap_or(&config.installation_root)
            .join("index/index.sqlite"),
        config
            .installation_root
            .parent()
            .unwrap_or(&config.installation_root)
            .join("index/index.json"),
        config.skills.root.join(".index/data/index.json"),
    ] {
        if candidate
            .try_exists()
            .map_err(|error| corrupt(&candidate, &error.to_string()))?
        {
            read_file(&candidate)?;
            return Ok(None);
        }
    }
    let legacy = config.skills.root.join(".index/data");
    let journal = legacy.join(".publication-journal");
    if journal.exists() {
        return Err(format!(
            "The legacy index at {} has an interrupted publication journal at {}. The source library is read-only; preserve its files and inspect or restore the journaled artifacts manually, then run: skill-finder rebuild --index-path <writable-index-path>.",
            legacy.display(),
            journal.display()
        ));
    }
    Ok(None)
}

/// Read the selected file, using legacy schema two only for the default location.
pub fn read_selected(config: &Config) -> Result<Option<(Manifest, Vec<SkillRecord>)>, String> {
    let path = config.index_path();
    if config.output.is_none() && !path.exists() {
        for candidate in [
            config.skills.root.join("skill-index.sqlite"),
            config.installation_root.join("index/index.sqlite"),
            config.installation_root.join("index/index.json"),
            config
                .installation_root
                .parent()
                .unwrap_or(&config.installation_root)
                .join("index/index.sqlite"),
            config
                .installation_root
                .parent()
                .unwrap_or(&config.installation_root)
                .join("index/index.json"),
            config.skills.root.join(".index/data/index.json"),
        ] {
            if candidate
                .try_exists()
                .map_err(|error| corrupt(&candidate, &error.to_string()))?
            {
                return read_file(&candidate);
            }
        }
        return read_legacy(&config.skills.root.join(".index/data"));
    }
    read_file(&path)
}

fn database_file(path: &Path) -> Result<bool, String> {
    match fs::read(path) {
        Ok(bytes) => Ok(bytes.starts_with(b"SQLite format 3\0")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(corrupt(path, &error.to_string())),
    }
}

fn reject_json_destination(path: &Path) -> Result<(), String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(corrupt(path, &error.to_string())),
    };
    if bytes
        .iter()
        .find(|byte| !byte.is_ascii_whitespace())
        .is_some_and(|byte| matches!(byte, b'{' | b'['))
    {
        return Err(format!(
            "The selected destination {} contains a legacy JSON index. Preserve that file and select a distinct SQLite destination by running: skill-finder rebuild --index-path NEW.sqlite",
            path.display()
        ));
    }
    Ok(())
}

pub(crate) fn valid_metadata(metadata: &Manifest, records: &[SkillRecord]) -> bool {
    let identity = &metadata.embedding_parameters;
    if !valid_identity_fields(identity) {
        return false;
    }
    if !matches!(identity["preprocessing_version"].as_u64(), Some(1 | 2))
        || !matches!(
            identity["provider"].as_str(),
            Some("local" | "api" | "ollama" | "cli")
        )
        || identity["model"]
            .as_str()
            .is_none_or(|model| model.trim().is_empty())
        || chrono::DateTime::parse_from_rfc3339(&metadata.built_at).is_err()
        || metadata.file_md5.values().any(|digest| {
            digest.len() != 32 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
    {
        return false;
    }
    let Ok(options) =
        serde_json::from_value::<crate::indexing::config::EmbeddingOptions>(identity.clone())
    else {
        return false;
    };
    options.validate().is_ok()
        && options.dimensions.is_none_or(|n| {
            records
                .first()
                .is_none_or(|record| record.embedding.len() == n)
        })
        && valid_endpoint(identity)
}

fn valid_endpoint(identity: &Value) -> bool {
    if !matches!(identity["provider"].as_str(), Some("api" | "ollama")) {
        return true;
    }
    identity["endpoint"].as_str().is_some_and(|endpoint| {
        reqwest::Url::parse(endpoint)
            .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some())
    })
}

fn valid_envelope(value: &Value) -> bool {
    const FIELDS: [&str; 6] = [
        "schema_version",
        "embedding_parameters",
        "built_at",
        "skill_count",
        "file_md5",
        "skills",
    ];
    value.as_object().is_some_and(|object| {
        object.len() == FIELDS.len() && object.keys().all(|key| FIELDS.contains(&key.as_str()))
    })
}

fn valid_identity_fields(value: &Value) -> bool {
    const FIELDS: [&str; 9] = [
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
    let Some(object) = value.as_object() else {
        return false;
    };
    if object.keys().any(|key| !FIELDS.contains(&key.as_str())) {
        return false;
    }
    let prefixes = ["query_prefix", "document_prefix", "endpoint"]
        .iter()
        .all(|key| object.get(*key).is_none_or(Value::is_string));
    let parameters = ["query_parameters", "document_parameters"]
        .iter()
        .all(|key| object.get(*key).is_none_or(Value::is_object));
    prefixes
        && parameters
        && object
            .get("dimensions")
            .is_none_or(|n| n.as_u64().is_some_and(|n| n > 0))
}

/// A skill that a pending operation will add to the skills root, for index previews.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlannedSkill {
    /// Skill name.
    pub name: String,
    /// Scope agent, or `None` for a global skill.
    pub agent: Option<String>,
    /// Absolute destination `SKILL.md` path with forward slashes.
    pub file: String,
    /// Source digest of the skill file, as [`skill_md5`] computes it.
    pub md5: String,
}

/// Preview what an incremental build would add, update and remove, without embedding, locks,
/// writes or model access. `planned` lists skills that do not exist in the root yet.
pub fn preview(
    config: &Config,
    planned: &[PlannedSkill],
) -> Result<crate::migrate::plan::IndexPlan, String> {
    use crate::migrate::plan::{IndexAction, IndexPlan};
    let discovery = discover(
        &config.skills.root,
        config.skills.discovery_depth,
        &config.skills.exclude_paths,
        &config.skills.include_dirs,
    )?;
    let wanted = wanted_skills(config, &discovery, planned);
    let stored = stored_index(&config.index_path())?;
    let mut plan = IndexPlan::default();
    match stored {
        StoredIndex::Unusable(reason) => {
            plan.full_rebuild_needed = true;
            plan.reason = Some(reason);
            plan.add = wanted.values().map(|item| item.entry()).collect();
        }
        StoredIndex::Usable(stored) => {
            plan.model = stored.model.clone();
            let same_model = stored.model_matches(&config.identity());
            diff_index(&mut plan, &wanted, &stored.skills, same_model);
        }
    }
    plan.action = if plan.full_rebuild_needed
        || !(plan.add.is_empty() && plan.update.is_empty() && plan.remove.is_empty())
    {
        IndexAction::IncrementalBuild
    } else {
        IndexAction::None
    };
    Ok(plan)
}

/// A skill the closing build will hold, keyed by absolute file path.
struct WantedSkill {
    name: String,
    agent: Option<String>,
    file: String,
    md5: String,
}

impl WantedSkill {
    fn entry(&self) -> crate::migrate::plan::IndexEntry {
        crate::migrate::plan::IndexEntry {
            name: self.name.clone(),
            agent: self.agent.clone(),
            file: self.file.clone(),
        }
    }
}

fn wanted_skills(
    config: &Config,
    discovery: &Discovery,
    planned: &[PlannedSkill],
) -> BTreeMap<String, WantedSkill> {
    let mut wanted = BTreeMap::new();
    for skill in &discovery.skills {
        let file = absolute_slashes(&config.skills.root, &skill.file);
        wanted.insert(
            file.clone(),
            WantedSkill {
                name: skill.name.clone(),
                agent: skill.agent.clone(),
                file,
                md5: skill.md5.clone(),
            },
        );
    }
    for skill in planned {
        wanted.insert(
            skill.file.clone(),
            WantedSkill {
                name: skill.name.clone(),
                agent: skill.agent.clone(),
                file: skill.file.clone(),
                md5: skill.md5.clone(),
            },
        );
    }
    wanted
}

struct StoredSkill {
    name: String,
    agent: Option<String>,
    md5: String,
}

struct StoredSkills {
    skills: BTreeMap<String, StoredSkill>,
    identity: Option<Value>,
    model: Option<String>,
}

impl StoredSkills {
    fn model_matches(&self, identity: &Value) -> bool {
        self.identity
            .as_ref()
            .is_none_or(|stored| stored == identity)
    }
}

enum StoredIndex {
    Usable(StoredSkills),
    Unusable(String),
}

fn diff_index(
    plan: &mut crate::migrate::plan::IndexPlan,
    wanted: &BTreeMap<String, WantedSkill>,
    stored: &BTreeMap<String, StoredSkill>,
    same_model: bool,
) {
    for (file, skill) in wanted {
        match stored.get(file) {
            None => plan.add.push(skill.entry()),
            Some(old) if !same_model || old.md5 != skill.md5 => plan.update.push(skill.entry()),
            Some(_) => {}
        }
    }
    for (file, old) in stored {
        if !wanted.contains_key(file) {
            plan.remove.push(crate::migrate::plan::IndexEntry {
                name: old.name.clone(),
                agent: old.agent.clone(),
                file: file.clone(),
            });
        }
    }
    for list in [&mut plan.add, &mut plan.update, &mut plan.remove] {
        list.sort_by(|a, b| (&a.agent, &a.name, &a.file).cmp(&(&b.agent, &b.name, &b.file)));
    }
}

const REBUILD_HINT: &str = "Run skill-finder rebuild.";

/// Read the stored digests without failing on an old index and without any write.
fn stored_index(path: &Path) -> Result<StoredIndex, String> {
    use rusqlite::{Connection, OpenFlags};
    if !path.is_file() {
        return Ok(StoredIndex::Unusable(format!(
            "no index exists at {}. {REBUILD_HINT}",
            path.display()
        )));
    }
    let Ok(connection) = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        return Err(format!(
            "The index {} could not be opened read-only. Check it, then run: skill-finder rebuild.",
            path.display()
        ));
    };
    let version: Result<u32, _> = connection.pragma_query_value(None, "user_version", |r| r.get(0));
    match version {
        Ok(5) => read_stored(&connection, path).map(StoredIndex::Usable),
        Ok(found) => Ok(StoredIndex::Unusable(format!(
            "the index uses schema {found}, older than schema 5. {REBUILD_HINT}"
        ))),
        Err(_) => Ok(StoredIndex::Unusable(format!(
            "the index at {} is not a SQLite index of this version. {REBUILD_HINT}",
            path.display()
        ))),
    }
}

fn read_stored(connection: &rusqlite::Connection, path: &Path) -> Result<StoredSkills, String> {
    let bad = |error: rusqlite::Error| {
        format!(
            "The index {} could not be read ({error}). Check it, then run: skill-finder rebuild.",
            path.display()
        )
    };
    let mut statement = connection
        .prepare("SELECT s.file,s.name,s.agent,d.md5 FROM skills s JOIN source_digests d USING(skill_id)")
        .map_err(bad)?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                StoredSkill {
                    name: row.get(1)?,
                    agent: row.get(2)?,
                    md5: row.get(3)?,
                },
            ))
        })
        .map_err(bad)?;
    let mut skills = BTreeMap::new();
    for row in rows {
        let (file, skill) = row.map_err(bad)?;
        skills.insert(file, skill);
    }
    let identity: Option<Value> = connection
        .query_row(
            "SELECT value FROM metadata WHERE key='embedding_parameters'",
            [],
            |row| row.get::<_, String>(0),
        )
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok());
    let model = identity
        .as_ref()
        .and_then(|value| value["model"].as_str())
        .map(str::to_string);
    Ok(StoredSkills {
        skills,
        identity,
        model,
    })
}

/// Source digest of one skill file, identical to the digest incremental builds compare.
pub fn skill_md5(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    Ok(crate::indexing::discovery::digest(&bytes))
}
