//! Incremental skill-index construction and snapshot reads.

use crate::indexing::summary::RebuildStats;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::indexing::config::{Config, EmbeddingOptions};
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
    let _owned_lock = acquire_publication_lock(&state, held_lock)?;
    debug("acquired publication lock");
    let _legacy_lock = acquire_legacy_lock(config, held_lock)?;

    let logger = Logger::new(&state);
    logger.write("INFO", None, "BUILD START")?;
    let result = rebuild_locked(config, force, embedder, &data, &logger, stats);
    finish_build(&logger, result)
}

/// Take the publication lock, unless the caller already holds it.
fn acquire_publication_lock(
    state: &Path,
    held_lock: Option<&publication::IndexLock>,
) -> Result<Option<publication::IndexLock>, String> {
    if held_lock.is_none() {
        return Ok(Some(publication::IndexLock::acquire(state, LOCK_TIMEOUT)?));
    }
    Ok(None)
}

/// Check the legacy source library for an interrupted journal, unless the caller already holds the lock.
fn acquire_legacy_lock(
    config: &Config,
    held_lock: Option<&publication::IndexLock>,
) -> Result<Option<publication::IndexLock>, String> {
    if held_lock.is_none() {
        return lock_legacy(config);
    }
    Ok(None)
}

/// Write the build outcome to the log and return the result unchanged.
fn finish_build(
    logger: &Logger,
    result: Result<BuildResult, String>,
) -> Result<BuildResult, String> {
    match result {
        Ok(build) => {
            println!(
                "Done: {} indexed, {} broken, {} nested, {} duplicate",
                build.manifest.skill_count, build.broken, build.nested, build.duplicate
            );
            if let Some(warning) =
                completion_warning(logger.write("INFO", None, "BUILD COMPLETE"), &logger.path())
            {
                println!("{warning}");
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

/// The warning shown when a build is published but its completion record cannot be written.
fn completion_warning(outcome: Result<(), String>, log: &Path) -> Option<String> {
    outcome.err().map(|error| {
        format!(
            "Warning: the index was published, but completion diagnostics could not be written to {}: {error}. Close programs using the log, then check it again.",
            log.display()
        )
    })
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
    let prior_ids = read_prior_ids(data, old.is_some())?;
    let discovery = discover_skills(config, logger)?;
    let identity = config.identity();
    let stored = old.as_ref().map(|(manifest, _)| manifest);
    let full_rebuild = is_full_rebuild(force, stored, &identity);
    debug(&format!(
        "rebuild mode: {}; force={}, prior_snapshot={}",
        rebuild_mode_label(full_rebuild),
        force,
        old.is_some()
    ));
    let old_records = old_records_by_file(old.as_ref());
    let (records, file_md5, embedded) = embed_discovered(
        &discovery.skills,
        config,
        (stored, &old_records),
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
    let description = choose_description(config, stored);
    let manifest = publish_snapshot(data, records, file_md5, identity, description, &prior_ids)?;
    Ok(build_result(&discovery, manifest, embedded))
}

/// Read the skill ids of an existing SQLite index so that unchanged skills keep them.
fn read_prior_ids(data: &Path, has_previous: bool) -> Result<BTreeMap<String, i64>, String> {
    if has_previous && database_file(data)? {
        return crate::indexing::database::skill_ids(data);
    }
    Ok(BTreeMap::new())
}

/// Whether every skill must be embedded: the build is forced, there is no previous snapshot, or the identity changed.
fn is_full_rebuild(force: bool, stored: Option<&Manifest>, identity: &Value) -> bool {
    force || stored.is_none_or(|manifest| manifest.embedding_parameters != *identity)
}

/// The rebuild mode as shown in diagnostics.
fn rebuild_mode_label(full_rebuild: bool) -> &'static str {
    if full_rebuild { "full" } else { "incremental" }
}

/// The previous records keyed by their absolute file path.
fn old_records_by_file(old: Option<&(Manifest, Vec<SkillRecord>)>) -> HashMap<String, SkillRecord> {
    old.map(|(_, records)| {
        records
            .iter()
            .cloned()
            .map(|record| (record.file.clone(), record))
            .collect::<HashMap<_, _>>()
    })
    .unwrap_or_default()
}

/// The description to publish: the invocation's, else the previous one, else the default for a first build.
fn choose_description(config: &Config, previous: Option<&Manifest>) -> Option<String> {
    config
        .description
        .clone()
        .or_else(|| previous.and_then(|manifest| manifest.description.clone()))
        .or_else(|| {
            previous.is_none().then(|| {
                format!(
                    "Global repository of all skills installed at {}",
                    config.skills.root.display()
                )
            })
        })
}

/// Summarize a published build with the counts from discovery.
fn build_result(discovery: &Discovery, manifest: Manifest, embedded: usize) -> BuildResult {
    BuildResult {
        manifest,
        broken: discovery.broken.len(),
        nested: discovery.skills.iter().filter(|skill| skill.nested).count(),
        duplicate: discovery
            .skills
            .iter()
            .filter(|skill| skill.duplicate)
            .count(),
        embedded,
    }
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
    let config = &settings.embedding.options;
    config.validate()?;
    let (mut records, file_md5, pending) = collect_records(
        skills,
        &settings.skills.root,
        config,
        previous,
        full_rebuild,
    );
    stats.reused = records.len() - pending.len();
    let failures = embed_pending(&mut records, &pending, config.batch_size, embedder, stats);
    let failures = validate_embedded(&records, failures, config.dimensions);
    record_vector_stats(stats, &records, &failures);
    if !failures.is_empty() {
        return Err(embedding_failure(logger, &failures, skills.len())?);
    }
    debug(&format!("validated {} vectors", records.len()));
    Ok((records, file_md5, pending.len()))
}

/// The exact text sent to the embedding provider for one skill.
fn document_text(config: &EmbeddingOptions, skill: &DiscoveredSkill) -> String {
    format!(
        "{}{}",
        config.document_prefix,
        preprocess::skill_text(&skill.name, &skill.description, &skill.raw)
    )
}

/// Whether the stored record for this file still matches the source and its document text.
fn is_reusable(
    file: &str,
    skill: &DiscoveredSkill,
    embedding_text: &str,
    previous: (Option<&Manifest>, &HashMap<String, SkillRecord>),
) -> bool {
    let (old_manifest, old_records) = previous;
    old_records.get(file).is_some_and(|record| {
        old_manifest.is_some_and(|manifest| manifest.file_md5.get(file) == Some(&skill.md5))
            && record.name == skill.name
            && record.agent == skill.agent
            && record.description == skill.description
            && record.embedding_text == embedding_text
    })
}

/// Build one record per skill and list the indexes of the records that need a new vector.
fn collect_records(
    skills: &[DiscoveredSkill],
    root: &Path,
    config: &EmbeddingOptions,
    previous: (Option<&Manifest>, &HashMap<String, SkillRecord>),
    full_rebuild: bool,
) -> (Vec<SkillRecord>, BTreeMap<String, String>, Vec<usize>) {
    let mut records = Vec::with_capacity(skills.len());
    let mut pending = Vec::new();
    let mut file_md5 = BTreeMap::new();
    for skill in skills {
        let file = absolute_slashes(root, &skill.file);
        let embedding_text = document_text(config, skill);
        file_md5.insert(file.clone(), skill.md5.clone());
        let embedding = if !full_rebuild && is_reusable(&file, skill, &embedding_text, previous) {
            previous.1[&file].embedding.clone()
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
    (records, file_md5, pending)
}

/// Record how many skills failed and the length of the first vector that is valid.
fn record_vector_stats(
    stats: &mut RebuildStats,
    records: &[SkillRecord],
    failures: &[(String, String)],
) {
    stats.failed = failures.len();
    stats.vector_length = records
        .iter()
        .find(|record| !failures.iter().any(|(path, _)| path == &record.file))
        .map(|record| record.embedding.len());
}

/// Log every failed skill and return the message that explains why nothing was published.
fn embedding_failure(
    logger: &Logger,
    failures: &[(String, String)],
    total: usize,
) -> Result<String, String> {
    for (path, error) in failures {
        logger.write("ERROR", Some(path), error)?;
    }
    let (path, reason) = &failures[0];
    Ok(format!(
        "{} of {} skills could not be embedded, so nothing was published and the previous index was kept. The first failure was {path}: {reason}. Check that the embedding provider is running and the settings are correct, read {} for every failure, then run: skill-finder rebuild",
        failures.len(),
        total,
        logger.path().display()
    ))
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
    let Some(bytes) = read_optional_bytes(path)? else {
        return Ok(None);
    };
    if bytes.starts_with(b"SQLite format 3\0") {
        return crate::indexing::database::read(path).map(Some);
    }
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|error| corrupt(path, &error.to_string()))?;
    check_json_schema(path, &value)?;
    check_json_envelope(path, &value)?;
    let (manifest, records) = parse_json_publication(path, &value)?;
    check_json_records(path, &manifest, &records)?;
    Ok(Some((manifest, records)))
}

/// Read a file, returning `None` when it does not exist and a corrupt-index error on other failures.
fn read_optional_bytes(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(corrupt(path, &error.to_string())),
    }
}

/// Require a JSON publication to declare schema version 3.
fn check_json_schema(path: &Path, value: &Value) -> Result<(), String> {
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
    Ok(())
}

/// Require a JSON publication to contain exactly the publication fields.
fn check_json_envelope(path: &Path, value: &Value) -> Result<(), String> {
    if !valid_envelope(value) {
        return Err(corrupt(path, "unknown or missing publication fields"));
    }
    Ok(())
}

/// Parse the manifest and the records of a JSON publication.
fn parse_json_publication(
    path: &Path,
    value: &Value,
) -> Result<(Manifest, Vec<SkillRecord>), String> {
    let manifest: Manifest =
        serde_json::from_value(value.clone()).map_err(|error| corrupt(path, &error.to_string()))?;
    let records: Vec<SkillRecord> = serde_json::from_value(value["skills"].clone())
        .map_err(|error| corrupt(path, &error.to_string()))?;
    Ok((manifest, records))
}

/// Require the record count, metadata and absolute paths of a JSON publication to agree.
fn check_json_records(
    path: &Path,
    manifest: &Manifest,
    records: &[SkillRecord],
) -> Result<(), String> {
    if manifest.skill_count != records.len()
        || !valid_metadata(manifest, records)
        || !valid_absolute_snapshot(manifest, records)
    {
        return Err(corrupt(path, "invalid records or metadata"));
    }
    Ok(())
}

fn read_legacy(data: &Path) -> Result<Option<(Manifest, Vec<SkillRecord>)>, String> {
    if !legacy_pair_present(data)? {
        return Ok(None);
    }
    let manifest = read_legacy_manifest(data, &data.join("manifest.json"))?;
    let records = read_legacy_records(data, &manifest, &data.join("skills.json"))?;
    check_legacy_records(data, &manifest, &records)?;
    Ok(Some((manifest, records)))
}

/// Whether the legacy file pair exists. Exactly one file is an incomplete publication.
fn legacy_pair_present(data: &Path) -> Result<bool, String> {
    let manifest_exists = data.join("manifest.json").exists();
    let skills_exists = data.join("skills.json").exists();
    if !manifest_exists && !skills_exists {
        return Ok(false);
    }
    if !manifest_exists || !skills_exists {
        return Err(format!(
            "The index at {} is incomplete because one published file is missing. Run: skill-finder rebuild.",
            data.display()
        ));
    }
    Ok(true)
}

/// Read the legacy manifest and require schema version two.
fn read_legacy_manifest(data: &Path, manifest_path: &Path) -> Result<Manifest, String> {
    let manifest_bytes =
        fs::read(manifest_path).map_err(|error| corrupt(manifest_path, &error.to_string()))?;
    let manifest: Manifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|error| corrupt(manifest_path, &error.to_string()))?;
    if manifest.schema_version != 2 {
        return Err(format!(
            "The index at {} uses schema version {}, but this indexer writes version {}. Run: skill-finder rebuild.",
            data.display(),
            manifest.schema_version,
            SCHEMA_VERSION
        ));
    }
    Ok(manifest)
}

/// Read the legacy records and check their checksum and count against the manifest.
fn read_legacy_records(
    data: &Path,
    manifest: &Manifest,
    skills_path: &Path,
) -> Result<Vec<SkillRecord>, String> {
    let skills_bytes =
        fs::read(skills_path).map_err(|error| corrupt(skills_path, &error.to_string()))?;
    let records: Vec<SkillRecord> = serde_json::from_slice(&skills_bytes)
        .map_err(|error| corrupt(skills_path, &error.to_string()))?;
    if manifest.skills_md5 != format!("{:x}", md5::compute(&skills_bytes))
        || manifest.skill_count != records.len()
    {
        return Err(format!(
            "The published index at {} is corrupt or incomplete. Run: skill-finder rebuild.",
            data.display()
        ));
    }
    Ok(records)
}

/// Refuse legacy records that need migration and publications with invalid paths.
fn check_legacy_records(
    data: &Path,
    manifest: &Manifest,
    records: &[SkillRecord],
) -> Result<(), String> {
    if is_legacy_snapshot(manifest, records) {
        return Err(format!(
            "The index at {} uses a legacy record format with relative paths or missing embedding text. Run: skill-finder rebuild to migrate it.",
            data.display()
        ));
    }
    if !valid_absolute_snapshot(manifest, records) {
        return Err(format!(
            "The published index at {} is corrupt or incomplete. Run: skill-finder rebuild.",
            data.display()
        ));
    }
    Ok(())
}

fn snapshot_for_rebuild(config: &Config) -> Result<Option<(Manifest, Vec<SkillRecord>)>, String> {
    match read_selected(config) {
        Ok(snapshot) => Ok(snapshot),
        Err(error) if is_rebuildable_error(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Whether a stored index is an older or incompatible format that a complete rebuild replaces.
fn is_rebuildable_error(error: &str) -> bool {
    [
        "uses schema version",
        "uses a legacy record format",
        "incompatible storage profile",
    ]
    .iter()
    .any(|marker| error.contains(marker))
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

/// Whether a stored path is absolute and uses forward slashes only.
fn is_absolute_slash_path(path: &str) -> bool {
    Path::new(path).is_absolute() && !path.contains('\\')
}

/// Whether a stored path is relative and uses forward slashes only.
fn is_relative_slash_path(path: &str) -> bool {
    !Path::new(path).is_absolute() && !path.contains('\\')
}

/// Whether every record has an absolute path and non-empty embedding text.
fn records_have_absolute_paths_and_text(records: &[SkillRecord]) -> bool {
    records
        .iter()
        .all(|record| is_absolute_slash_path(&record.file) && !record.embedding_text.is_empty())
}

/// Whether every manifest key satisfies the given path rule.
fn manifest_paths_satisfy(manifest: &Manifest, rule: fn(&str) -> bool) -> bool {
    manifest.file_md5.keys().all(|path| rule(path))
}

fn valid_absolute_snapshot(manifest: &Manifest, records: &[SkillRecord]) -> bool {
    valid_records(records)
        && records_have_absolute_paths_and_text(records)
        && manifest_paths_satisfy(manifest, is_absolute_slash_path)
        && file_paths_match_manifest(manifest, records)
}

/// Whether every record and every manifest key is a relative path.
fn has_relative_paths(manifest: &Manifest, records: &[SkillRecord]) -> bool {
    records
        .iter()
        .all(|record| is_relative_slash_path(&record.file))
        && manifest_paths_satisfy(manifest, is_relative_slash_path)
}

/// Whether a record lacks embedding text while every path is absolute.
fn has_absolute_paths_without_text(manifest: &Manifest, records: &[SkillRecord]) -> bool {
    records
        .iter()
        .any(|record| record.embedding_text.is_empty())
        && records
            .iter()
            .all(|record| is_absolute_slash_path(&record.file))
        && manifest_paths_satisfy(manifest, is_absolute_slash_path)
}

fn is_legacy_snapshot(manifest: &Manifest, records: &[SkillRecord]) -> bool {
    let coherent = valid_records(records) && file_paths_match_manifest(manifest, records);
    coherent
        && (has_relative_paths(manifest, records)
            || has_absolute_paths_without_text(manifest, records))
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
    if let Some(candidate) = first_existing_legacy_candidate(config)? {
        read_file(&candidate)?;
        return Ok(None);
    }
    check_legacy_journal(config)?;
    Ok(None)
}

/// The legacy index files, in the order they are searched.
fn legacy_candidates(config: &Config) -> [PathBuf; 6] {
    [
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
    ]
}

/// The first legacy index file that exists, or an error when existence cannot be checked.
fn first_existing_legacy_candidate(config: &Config) -> Result<Option<PathBuf>, String> {
    for candidate in legacy_candidates(config) {
        if candidate
            .try_exists()
            .map_err(|error| corrupt(&candidate, &error.to_string()))?
        {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

/// Fail while the legacy source library holds an interrupted publication journal.
fn check_legacy_journal(config: &Config) -> Result<(), String> {
    let legacy = config.skills.root.join(".index/data");
    let journal = legacy.join(".publication-journal");
    if journal.exists() {
        return Err(format!(
            "The legacy index at {} has an interrupted publication journal at {}. The source library is read-only; preserve its files and inspect or restore the journaled artifacts manually, then run: skill-finder rebuild --index-path <writable-index-path>.",
            legacy.display(),
            journal.display()
        ));
    }
    Ok(())
}

/// Read the selected file, using legacy schema two only for the default location.
pub fn read_selected(config: &Config) -> Result<Option<(Manifest, Vec<SkillRecord>)>, String> {
    let path = config.index_path();
    if config.output.is_none() && !path.exists() {
        return read_legacy_selected(config);
    }
    read_file(&path)
}

/// Read the first existing legacy index, or the legacy file pair in the skills folder.
fn read_legacy_selected(config: &Config) -> Result<Option<(Manifest, Vec<SkillRecord>)>, String> {
    if let Some(candidate) = first_existing_legacy_candidate(config)? {
        return read_file(&candidate);
    }
    read_legacy(&config.skills.root.join(".index/data"))
}

fn database_file(path: &Path) -> Result<bool, String> {
    Ok(read_optional_bytes(path)?.is_some_and(|bytes| bytes.starts_with(b"SQLite format 3\0")))
}

fn reject_json_destination(path: &Path) -> Result<(), String> {
    let Some(bytes) = read_optional_bytes(path)? else {
        return Ok(());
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
    valid_identity_fields(identity)
        && valid_metadata_fields(metadata)
        && valid_embedding_options(identity, records)
        && valid_endpoint(identity)
}

/// Whether the profile, build time and source digests of a publication are acceptable.
fn valid_metadata_fields(metadata: &Manifest) -> bool {
    valid_identity_profile(&metadata.embedding_parameters)
        && valid_built_at(&metadata.built_at)
        && valid_digests(metadata)
}

/// Whether the preprocessing version, provider and model name are supported.
fn valid_identity_profile(identity: &Value) -> bool {
    matches!(identity["preprocessing_version"].as_u64(), Some(1 | 2))
        && matches!(
            identity["provider"].as_str(),
            Some("local" | "api" | "ollama" | "cli")
        )
        && identity["model"]
            .as_str()
            .is_some_and(|model| !model.trim().is_empty())
}

/// Whether the build time is an RFC 3339 timestamp.
fn valid_built_at(built_at: &str) -> bool {
    chrono::DateTime::parse_from_rfc3339(built_at).is_ok()
}

/// Whether every stored source digest is 32 hexadecimal characters.
fn valid_digests(metadata: &Manifest) -> bool {
    metadata
        .file_md5
        .values()
        .all(|digest| digest.len() == 32 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

/// Whether the identity parses and validates as embedding options and matches the first vector length.
fn valid_embedding_options(identity: &Value, records: &[SkillRecord]) -> bool {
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
    let discovery = discover(
        &config.skills.root,
        config.skills.discovery_depth,
        &config.skills.exclude_paths,
        &config.skills.include_dirs,
    )?;
    let wanted = wanted_skills(config, &discovery, planned);
    let stored = stored_index(&config.index_path())?;
    let mut plan = crate::migrate::plan::IndexPlan::default();
    fill_plan(&mut plan, config, &wanted, stored);
    plan.action = plan_action(&plan);
    Ok(plan)
}

/// Fill the plan from the stored index, or mark a full rebuild when the stored index is unusable.
fn fill_plan(
    plan: &mut crate::migrate::plan::IndexPlan,
    config: &Config,
    wanted: &BTreeMap<String, WantedSkill>,
    stored: StoredIndex,
) {
    match stored {
        StoredIndex::Unusable(reason) => mark_full_rebuild(plan, reason, wanted),
        StoredIndex::Usable(stored) => apply_stored(plan, config, wanted, &stored),
    }
}

/// Mark that the stored index cannot be used, so every wanted skill is added.
fn mark_full_rebuild(
    plan: &mut crate::migrate::plan::IndexPlan,
    reason: String,
    wanted: &BTreeMap<String, WantedSkill>,
) {
    plan.full_rebuild_needed = true;
    plan.reason = Some(reason);
    plan.add = wanted.values().map(|item| item.entry()).collect();
}

/// Record the stored model and diff the wanted skills against the stored skills.
fn apply_stored(
    plan: &mut crate::migrate::plan::IndexPlan,
    config: &Config,
    wanted: &BTreeMap<String, WantedSkill>,
    stored: &StoredSkills,
) {
    plan.model = stored.model.clone();
    let same_model = stored.model_matches(&config.identity());
    diff_index(plan, wanted, &stored.skills, same_model);
}

/// The preview action: a build is needed for a full rebuild or any change.
fn plan_action(plan: &crate::migrate::plan::IndexPlan) -> crate::migrate::plan::IndexAction {
    if plan.full_rebuild_needed || has_changes(plan) {
        crate::migrate::plan::IndexAction::IncrementalBuild
    } else {
        crate::migrate::plan::IndexAction::None
    }
}

/// Whether the plan lists any addition, update or removal.
fn has_changes(plan: &crate::migrate::plan::IndexPlan) -> bool {
    plan.add.len() + plan.update.len() + plan.remove.len() > 0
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
    classify_wanted(plan, wanted, stored, same_model);
    collect_removals(plan, wanted, stored);
    for list in [&mut plan.add, &mut plan.update, &mut plan.remove] {
        sort_entries(list);
    }
}

/// Sort the wanted skills into additions and updates, comparing them with the stored skills.
fn classify_wanted(
    plan: &mut crate::migrate::plan::IndexPlan,
    wanted: &BTreeMap<String, WantedSkill>,
    stored: &BTreeMap<String, StoredSkill>,
    same_model: bool,
) {
    for (file, skill) in wanted {
        match stored.get(file) {
            None => plan.add.push(skill.entry()),
            Some(old) if needs_update(old, skill, same_model) => plan.update.push(skill.entry()),
            Some(_) => {}
        }
    }
}

/// Whether a stored skill must be rewritten: the embedding model changed or the source digest differs.
fn needs_update(old: &StoredSkill, skill: &WantedSkill, same_model: bool) -> bool {
    !same_model || old.md5 != skill.md5
}

/// Add a removal for every stored skill whose file is no longer wanted.
fn collect_removals(
    plan: &mut crate::migrate::plan::IndexPlan,
    wanted: &BTreeMap<String, WantedSkill>,
    stored: &BTreeMap<String, StoredSkill>,
) {
    for (file, old) in stored {
        if !wanted.contains_key(file) {
            plan.remove.push(crate::migrate::plan::IndexEntry {
                name: old.name.clone(),
                agent: old.agent.clone(),
                file: file.clone(),
            });
        }
    }
}

/// Sort a change list by scope, then name, then file.
fn sort_entries(list: &mut [crate::migrate::plan::IndexEntry]) {
    list.sort_by(|a, b| (&a.agent, &a.name, &a.file).cmp(&(&b.agent, &b.name, &b.file)));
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

#[cfg(test)]
mod refactor_tests {
    use super::*;
    use crate::indexing::config::{EmbeddingConfig, SkillsConfig};
    use crate::indexing::publication::IndexLock;
    use crate::indexing::summary::RebuildStats;
    use serde_json::json;
    use std::path::PathBuf;
    use tempfile::TempDir;

    const DIGEST: &str = "0123456789abcdef0123456789abcdef";

    struct Fake;

    impl Embedder for Fake {
        fn embed(&mut self, _text: &str) -> Result<Vec<f32>, String> {
            Ok(vec![1.0, 2.0])
        }
    }

    fn config_at(root: &Path) -> Config {
        Config {
            installation_root: root.to_path_buf(),
            output: None,
            description: None,
            skills: SkillsConfig {
                root: root.to_path_buf(),
                discovery_depth: 0,
                exclude_paths: Vec::new(),
                include_dirs: Vec::new(),
            },
            embedding: EmbeddingConfig {
                provider: "local".into(),
                model: "test-model".into(),
                ollama_url: "http://localhost:11434".into(),
                ollama_model: None,
                api_url: None,
                api_key_env: None,
                options: Default::default(),
            },
            inferred_root: false,
        }
    }

    fn identity() -> Value {
        config_at(Path::new("unused")).identity()
    }

    fn abs(root: &Path, relative: &str) -> String {
        root.join(relative).to_string_lossy().replace('\\', "/")
    }

    fn record(root: &Path, name: &str) -> SkillRecord {
        SkillRecord {
            name: name.into(),
            description: format!("{name} description"),
            embedding_text: format!("{name} text"),
            file: abs(root, &format!("{name}/SKILL.md")),
            embedding: vec![1.0, 2.0],
            nested: false,
            duplicate: false,
            agent: None,
        }
    }

    fn manifest_for(records: &[SkillRecord]) -> Manifest {
        Manifest {
            schema_version: SCHEMA_VERSION,
            embedding_parameters: identity(),
            built_at: "2026-01-01T00:00:00Z".into(),
            skill_count: records.len(),
            skills_md5: String::new(),
            file_md5: records
                .iter()
                .map(|record| (record.file.clone(), DIGEST.to_string()))
                .collect(),
            description: None,
        }
    }

    fn json_publication(records: &[SkillRecord], manifest: &Manifest) -> Value {
        json!({
            "schema_version": 3,
            "embedding_parameters": manifest.embedding_parameters,
            "built_at": manifest.built_at,
            "skill_count": manifest.skill_count,
            "file_md5": manifest.file_md5,
            "skills": records,
        })
    }

    fn write_bytes(root: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let path = root.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn write_json(root: &Path, name: &str, value: &Value) -> PathBuf {
        write_bytes(root, name, &serde_json::to_vec(value).unwrap())
    }

    fn write_skill(root: &Path, folder: &str, name: &str) {
        let dir = root.join(folder);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: {name} description\n---\nbody\n"),
        )
        .unwrap();
    }

    fn write_legacy_pair(
        dir: &Path,
        records: &[SkillRecord],
        schema: u32,
        count: usize,
        md5: Option<&str>,
    ) {
        fs::create_dir_all(dir).unwrap();
        let skills = serde_json::to_vec(records).unwrap();
        let digest = md5
            .map(str::to_string)
            .unwrap_or_else(|| format!("{:x}", md5::compute(&skills)));
        let files: BTreeMap<String, &str> = records
            .iter()
            .map(|record| (record.file.clone(), DIGEST))
            .collect();
        let manifest = json!({
            "schema_version": schema,
            "embedding_parameters": identity(),
            "built_at": "2026-01-01T00:00:00Z",
            "skill_count": count,
            "skills_md5": digest,
            "file_md5": files,
        });
        fs::write(dir.join("skills.json"), skills).unwrap();
        fs::write(
            dir.join("manifest.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
    }

    fn journal_in(root: &Path) -> PathBuf {
        let legacy = root.join(".index/data");
        fs::create_dir_all(&legacy).unwrap();
        write_bytes(&legacy, ".publication-journal", b"journal")
    }

    fn with_records(records: Vec<SkillRecord>) -> (Manifest, Vec<SkillRecord>) {
        (manifest_for(&records), records)
    }

    fn vector_record(file: &str, embedding: Vec<f32>) -> SkillRecord {
        SkillRecord {
            name: file.into(),
            description: String::new(),
            embedding_text: "text".into(),
            file: file.into(),
            embedding,
            nested: false,
            duplicate: false,
            agent: None,
        }
    }

    // ---- read_file: JSON publication ----

    #[test]
    fn a_complete_json_publication_reads_back_every_record() {
        let root = TempDir::new().unwrap();
        let records = vec![record(root.path(), "alpha"), record(root.path(), "beta")];
        let path = write_json(
            root.path(),
            "index.json",
            &json_publication(&records, &manifest_for(&records)),
        );
        let (manifest, read) = read_file(&path).unwrap().unwrap();
        assert_eq!(read, records);
        assert_eq!(manifest.skill_count, 2);
    }

    #[test]
    fn a_missing_file_reads_as_no_snapshot() {
        let root = TempDir::new().unwrap();
        assert!(
            read_file(&root.path().join("absent.json"))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn a_folder_given_as_a_file_is_reported_as_corrupt() {
        let root = TempDir::new().unwrap();
        let error = read_file(root.path()).unwrap_err();
        assert!(error.contains("is corrupt"), "{error}");
    }

    #[test]
    fn text_that_is_neither_sqlite_nor_json_is_corrupt() {
        let root = TempDir::new().unwrap();
        let path = write_bytes(root.path(), "index.json", b"not json");
        let error = read_file(&path).unwrap_err();
        assert!(error.contains("is corrupt"), "{error}");
    }

    #[test]
    fn a_json_publication_without_a_schema_version_reports_the_missing_field() {
        let root = TempDir::new().unwrap();
        let path = write_json(root.path(), "index.json", &json!({"skills": []}));
        assert_eq!(
            read_file(&path).unwrap_err(),
            corrupt(&path, "missing schema version")
        );
    }

    #[test]
    fn a_json_publication_with_another_schema_names_both_versions() {
        let root = TempDir::new().unwrap();
        let path = write_json(root.path(), "index.json", &json!({"schema_version": 4}));
        assert_eq!(
            read_file(&path).unwrap_err(),
            format!(
                "The index at {} uses schema version 4, but this indexer writes version 5. Run: skill-finder rebuild.",
                path.display()
            )
        );
    }

    #[test]
    fn a_json_publication_with_an_extra_field_is_rejected_as_unknown() {
        let root = TempDir::new().unwrap();
        let records = vec![record(root.path(), "alpha")];
        let mut value = json_publication(&records, &manifest_for(&records));
        value["extra"] = json!(1);
        let path = write_json(root.path(), "index.json", &value);
        assert_eq!(
            read_file(&path).unwrap_err(),
            corrupt(&path, "unknown or missing publication fields")
        );
    }

    #[test]
    fn a_json_publication_with_a_bad_manifest_field_is_corrupt() {
        let root = TempDir::new().unwrap();
        let records = vec![record(root.path(), "alpha")];
        let mut value = json_publication(&records, &manifest_for(&records));
        value["skill_count"] = json!("many");
        let path = write_json(root.path(), "index.json", &value);
        let error = read_file(&path).unwrap_err();
        assert!(error.contains("is corrupt"), "{error}");
        assert!(!error.contains("invalid records"), "{error}");
    }

    #[test]
    fn a_json_publication_with_bad_records_is_corrupt() {
        let root = TempDir::new().unwrap();
        let records = vec![record(root.path(), "alpha")];
        let mut value = json_publication(&records, &manifest_for(&records));
        value["skills"] = json!("x");
        let path = write_json(root.path(), "index.json", &value);
        let error = read_file(&path).unwrap_err();
        assert!(error.contains("is corrupt"), "{error}");
        assert!(!error.contains("invalid records"), "{error}");
    }

    #[test]
    fn a_json_publication_whose_count_disagrees_with_its_records_is_invalid() {
        let root = TempDir::new().unwrap();
        let records = vec![record(root.path(), "alpha"), record(root.path(), "beta")];
        let mut manifest = manifest_for(&records);
        manifest.skill_count = 1;
        let path = write_json(
            root.path(),
            "index.json",
            &json_publication(&records, &manifest),
        );
        assert_eq!(
            read_file(&path).unwrap_err(),
            corrupt(&path, "invalid records or metadata")
        );
    }

    #[test]
    fn a_json_publication_with_invalid_metadata_is_invalid() {
        let root = TempDir::new().unwrap();
        let records = vec![record(root.path(), "alpha")];
        let mut manifest = manifest_for(&records);
        manifest.embedding_parameters["preprocessing_version"] = json!(9);
        let path = write_json(
            root.path(),
            "index.json",
            &json_publication(&records, &manifest),
        );
        assert_eq!(
            read_file(&path).unwrap_err(),
            corrupt(&path, "invalid records or metadata")
        );
    }

    #[test]
    fn a_json_publication_with_relative_paths_is_invalid() {
        let root = TempDir::new().unwrap();
        let records = vec![record(Path::new(""), "alpha")];
        let path = write_json(
            root.path(),
            "index.json",
            &json_publication(&records, &manifest_for(&records)),
        );
        assert_eq!(
            read_file(&path).unwrap_err(),
            corrupt(&path, "invalid records or metadata")
        );
    }

    // ---- read_legacy: schema-two file pair ----

    #[test]
    fn an_empty_folder_has_no_legacy_snapshot() {
        let root = TempDir::new().unwrap();
        assert!(read_legacy(root.path()).unwrap().is_none());
    }

    #[test]
    fn a_folder_with_only_a_manifest_is_an_incomplete_pair() {
        let root = TempDir::new().unwrap();
        write_bytes(root.path(), "manifest.json", b"{}");
        let error = read_legacy(root.path()).unwrap_err();
        assert!(
            error.contains("incomplete because one published file is missing"),
            "{error}"
        );
    }

    #[test]
    fn a_folder_with_only_skills_is_an_incomplete_pair() {
        let root = TempDir::new().unwrap();
        write_bytes(root.path(), "skills.json", b"[]");
        let error = read_legacy(root.path()).unwrap_err();
        assert!(
            error.contains("incomplete because one published file is missing"),
            "{error}"
        );
    }

    #[test]
    fn a_legacy_pair_with_schema_one_names_the_version() {
        let root = TempDir::new().unwrap();
        let records = vec![record(root.path(), "alpha")];
        write_legacy_pair(root.path(), &records, 1, 1, None);
        assert_eq!(
            read_legacy(root.path()).unwrap_err(),
            format!(
                "The index at {} uses schema version 1, but this indexer writes version 5. Run: skill-finder rebuild.",
                root.path().display()
            )
        );
    }

    #[test]
    fn a_legacy_pair_with_a_wrong_checksum_is_corrupt() {
        let root = TempDir::new().unwrap();
        let records = vec![record(root.path(), "alpha")];
        write_legacy_pair(root.path(), &records, 2, 1, Some("0"));
        assert_eq!(
            read_legacy(root.path()).unwrap_err(),
            format!(
                "The published index at {} is corrupt or incomplete. Run: skill-finder rebuild.",
                root.path().display()
            )
        );
    }

    #[test]
    fn a_legacy_pair_with_a_wrong_count_is_corrupt() {
        let root = TempDir::new().unwrap();
        let records = vec![record(root.path(), "alpha")];
        write_legacy_pair(root.path(), &records, 2, 2, None);
        assert_eq!(
            read_legacy(root.path()).unwrap_err(),
            format!(
                "The published index at {} is corrupt or incomplete. Run: skill-finder rebuild.",
                root.path().display()
            )
        );
    }

    #[test]
    fn a_legacy_pair_with_relative_paths_asks_for_a_migrating_rebuild() {
        let root = TempDir::new().unwrap();
        let records = vec![record(Path::new(""), "alpha")];
        write_legacy_pair(root.path(), &records, 2, 1, None);
        assert_eq!(
            read_legacy(root.path()).unwrap_err(),
            format!(
                "The index at {} uses a legacy record format with relative paths or missing embedding text. Run: skill-finder rebuild to migrate it.",
                root.path().display()
            )
        );
    }

    #[test]
    fn a_legacy_pair_with_absolute_paths_and_no_text_asks_for_a_migrating_rebuild() {
        let root = TempDir::new().unwrap();
        let mut records = vec![record(root.path(), "alpha")];
        records[0].embedding_text.clear();
        write_legacy_pair(root.path(), &records, 2, 1, None);
        let error = read_legacy(root.path()).unwrap_err();
        assert!(error.contains("legacy record format"), "{error}");
    }

    #[test]
    fn a_legacy_pair_with_a_backslash_path_is_corrupt() {
        let root = TempDir::new().unwrap();
        let mut records = vec![record(root.path(), "alpha")];
        records[0].file = "C:\\alpha\\SKILL.md".into();
        write_legacy_pair(root.path(), &records, 2, 1, None);
        assert_eq!(
            read_legacy(root.path()).unwrap_err(),
            format!(
                "The published index at {} is corrupt or incomplete. Run: skill-finder rebuild.",
                root.path().display()
            )
        );
    }

    #[test]
    fn a_complete_legacy_pair_with_absolute_paths_reads_back() {
        let root = TempDir::new().unwrap();
        let records = vec![record(root.path(), "alpha")];
        write_legacy_pair(root.path(), &records, 2, 1, None);
        let (_, read) = read_legacy(root.path()).unwrap().unwrap();
        assert_eq!(read, records);
    }

    // ---- is_legacy_snapshot ----

    #[test]
    fn relative_paths_with_matching_keys_are_a_legacy_snapshot() {
        let (manifest, records) = with_records(vec![record(Path::new(""), "alpha")]);
        assert!(is_legacy_snapshot(&manifest, &records));
    }

    #[test]
    fn absolute_paths_with_missing_text_are_a_legacy_snapshot() {
        let root = TempDir::new().unwrap();
        let mut records = vec![record(root.path(), "alpha")];
        records[0].embedding_text.clear();
        let (manifest, records) = with_records(records);
        assert!(is_legacy_snapshot(&manifest, &records));
    }

    #[test]
    fn absolute_paths_with_text_are_not_a_legacy_snapshot() {
        let root = TempDir::new().unwrap();
        let (manifest, records) = with_records(vec![record(root.path(), "alpha")]);
        assert!(!is_legacy_snapshot(&manifest, &records));
    }

    #[test]
    fn relative_paths_with_mismatched_keys_are_not_a_legacy_snapshot() {
        let (mut manifest, records) = with_records(vec![record(Path::new(""), "alpha")]);
        manifest.file_md5 = BTreeMap::from([("other/SKILL.md".to_string(), DIGEST.to_string())]);
        assert!(!is_legacy_snapshot(&manifest, &records));
    }

    #[test]
    fn a_missing_text_with_a_backslash_path_is_not_a_legacy_snapshot() {
        let (manifest, mut records) = with_records(vec![record(Path::new(""), "alpha")]);
        records[0].embedding_text.clear();
        records[0].file = "C:\\alpha\\SKILL.md".into();
        let manifest = Manifest {
            file_md5: BTreeMap::from([(records[0].file.clone(), DIGEST.to_string())]),
            ..manifest
        };
        assert!(!is_legacy_snapshot(&manifest, &records));
    }

    #[test]
    fn mixed_relative_and_absolute_paths_are_not_a_legacy_snapshot() {
        let root = TempDir::new().unwrap();
        let mut records = vec![record(root.path(), "alpha"), record(Path::new(""), "beta")];
        records[0].embedding_text.clear();
        let (manifest, records) = with_records(records);
        assert!(!is_legacy_snapshot(&manifest, &records));
    }

    // ---- valid_absolute_snapshot ----

    #[test]
    fn an_absolute_snapshot_with_text_is_valid() {
        let root = TempDir::new().unwrap();
        let (manifest, records) = with_records(vec![record(root.path(), "alpha")]);
        assert!(valid_absolute_snapshot(&manifest, &records));
    }

    #[test]
    fn a_relative_record_path_is_not_a_valid_absolute_snapshot() {
        let (manifest, records) = with_records(vec![record(Path::new(""), "alpha")]);
        assert!(!valid_absolute_snapshot(&manifest, &records));
    }

    #[test]
    fn a_backslash_record_path_is_not_a_valid_absolute_snapshot() {
        let (manifest, mut records) = with_records(vec![record(Path::new("C:\\x"), "alpha")]);
        records[0].file = "C:\\alpha\\SKILL.md".into();
        let manifest = Manifest {
            file_md5: BTreeMap::from([(records[0].file.clone(), DIGEST.to_string())]),
            ..manifest
        };
        assert!(!valid_absolute_snapshot(&manifest, &records));
    }

    #[test]
    fn a_record_without_text_is_not_a_valid_absolute_snapshot() {
        let root = TempDir::new().unwrap();
        let mut records = vec![record(root.path(), "alpha")];
        records[0].embedding_text.clear();
        let (manifest, records) = with_records(records);
        assert!(!valid_absolute_snapshot(&manifest, &records));
    }

    #[test]
    fn a_manifest_key_that_is_not_absolute_is_not_a_valid_absolute_snapshot() {
        let root = TempDir::new().unwrap();
        let (mut manifest, records) = with_records(vec![record(root.path(), "alpha")]);
        manifest.file_md5 = BTreeMap::from([("alpha/SKILL.md".to_string(), DIGEST.to_string())]);
        assert!(!valid_absolute_snapshot(&manifest, &records));
    }

    #[test]
    fn duplicate_record_files_are_not_a_valid_absolute_snapshot() {
        let root = TempDir::new().unwrap();
        let records = vec![record(root.path(), "alpha"), record(root.path(), "alpha")];
        let (manifest, records) = with_records(records);
        assert!(!valid_absolute_snapshot(&manifest, &records));
    }

    // ---- record and vector checks ----

    #[test]
    fn an_empty_vector_is_not_valid() {
        assert!(!valid_vector(&[]));
    }

    #[test]
    fn a_nan_or_infinite_component_is_not_valid() {
        assert!(!valid_vector(&[1.0, f32::NAN]));
        assert!(!valid_vector(&[f32::INFINITY]));
    }

    #[test]
    fn a_finite_nonempty_vector_is_valid() {
        assert!(valid_vector(&[1.0, -2.0]));
    }

    #[test]
    fn consistent_records_are_valid_including_none() {
        let root = TempDir::new().unwrap();
        assert!(valid_records(&[]));
        assert!(valid_records(&[
            record(root.path(), "alpha"),
            record(root.path(), "beta")
        ]));
    }

    #[test]
    fn duplicate_record_files_are_not_valid_records() {
        let root = TempDir::new().unwrap();
        assert!(!valid_records(&[
            record(root.path(), "alpha"),
            record(root.path(), "alpha")
        ]));
    }

    #[test]
    fn a_record_with_an_empty_vector_is_not_valid_records() {
        let root = TempDir::new().unwrap();
        let mut bad = record(root.path(), "alpha");
        bad.embedding.clear();
        assert!(!valid_records(&[bad]));
    }

    #[test]
    fn records_with_different_dimensions_are_not_valid_records() {
        let root = TempDir::new().unwrap();
        let mut other = record(root.path(), "beta");
        other.embedding = vec![1.0, 2.0, 3.0];
        assert!(!valid_records(&[record(root.path(), "alpha"), other]));
    }

    #[test]
    fn matching_keys_and_files_are_consistent_with_the_manifest() {
        let root = TempDir::new().unwrap();
        let (manifest, records) = with_records(vec![record(root.path(), "alpha")]);
        assert!(file_paths_match_manifest(&manifest, &records));
    }

    #[test]
    fn an_extra_manifest_key_is_not_consistent_with_the_manifest() {
        let root = TempDir::new().unwrap();
        let (mut manifest, records) = with_records(vec![record(root.path(), "alpha")]);
        manifest.file_md5.insert("extra".into(), DIGEST.into());
        assert!(!file_paths_match_manifest(&manifest, &records));
    }

    #[test]
    fn a_record_missing_from_the_manifest_is_not_consistent() {
        let root = TempDir::new().unwrap();
        let (mut manifest, records) = with_records(vec![record(root.path(), "alpha")]);
        manifest.file_md5 = BTreeMap::from([("other".to_string(), DIGEST.to_string())]);
        assert!(!file_paths_match_manifest(&manifest, &records));
    }

    // ---- metadata and identity ----

    fn valid_metadata_case(root: &TempDir) -> (Manifest, Vec<SkillRecord>) {
        with_records(vec![record(root.path(), "alpha")])
    }

    #[test]
    fn a_matching_identity_and_records_pass_the_metadata_check() {
        let root = TempDir::new().unwrap();
        let (manifest, records) = valid_metadata_case(&root);
        assert!(valid_metadata(&manifest, &records));
    }

    #[test]
    fn preprocessing_version_one_and_two_pass_and_others_fail() {
        let root = TempDir::new().unwrap();
        let (mut manifest, records) = valid_metadata_case(&root);
        manifest.embedding_parameters["preprocessing_version"] = json!(1);
        assert!(valid_metadata(&manifest, &records));
        manifest.embedding_parameters["preprocessing_version"] = json!(3);
        assert!(!valid_metadata(&manifest, &records));
    }

    #[test]
    fn an_unknown_provider_fails_and_cli_passes() {
        let root = TempDir::new().unwrap();
        let (mut manifest, records) = valid_metadata_case(&root);
        manifest.embedding_parameters["provider"] = json!("remote");
        assert!(!valid_metadata(&manifest, &records));
        manifest.embedding_parameters["provider"] = json!("cli");
        assert!(valid_metadata(&manifest, &records));
    }

    #[test]
    fn a_blank_or_missing_model_fails() {
        let root = TempDir::new().unwrap();
        let (mut manifest, records) = valid_metadata_case(&root);
        manifest.embedding_parameters["model"] = json!("   ");
        assert!(!valid_metadata(&manifest, &records));
        manifest.embedding_parameters = identity();
        manifest
            .embedding_parameters
            .as_object_mut()
            .unwrap()
            .remove("model");
        assert!(!valid_metadata(&manifest, &records));
    }

    #[test]
    fn an_invalid_build_time_fails() {
        let root = TempDir::new().unwrap();
        let (mut manifest, records) = valid_metadata_case(&root);
        manifest.built_at = "yesterday".into();
        assert!(!valid_metadata(&manifest, &records));
    }

    #[test]
    fn a_digest_of_the_wrong_length_fails() {
        let root = TempDir::new().unwrap();
        let (mut manifest, records) = valid_metadata_case(&root);
        manifest
            .file_md5
            .values_mut()
            .for_each(|digest| *digest = "abc".into());
        assert!(!valid_metadata(&manifest, &records));
    }

    #[test]
    fn a_digest_with_a_non_hex_character_fails() {
        let root = TempDir::new().unwrap();
        let (mut manifest, records) = valid_metadata_case(&root);
        manifest
            .file_md5
            .values_mut()
            .for_each(|digest| *digest = "g".repeat(32));
        assert!(!valid_metadata(&manifest, &records));
    }

    #[test]
    fn a_dimension_that_differs_from_the_first_record_fails() {
        let root = TempDir::new().unwrap();
        let (mut manifest, records) = valid_metadata_case(&root);
        manifest.embedding_parameters["dimensions"] = json!(3);
        assert!(!valid_metadata(&manifest, &records));
        manifest.embedding_parameters["dimensions"] = json!(2);
        assert!(valid_metadata(&manifest, &records));
    }

    #[test]
    fn a_reserved_request_parameter_fails_option_validation() {
        let root = TempDir::new().unwrap();
        let (mut manifest, records) = valid_metadata_case(&root);
        manifest.embedding_parameters["document_parameters"] = json!({"model": "x"});
        assert!(!valid_metadata(&manifest, &records));
    }

    #[test]
    fn an_api_provider_with_a_non_http_endpoint_fails_the_metadata_check() {
        let root = TempDir::new().unwrap();
        let (mut manifest, records) = valid_metadata_case(&root);
        manifest.embedding_parameters["provider"] = json!("api");
        manifest.embedding_parameters["endpoint"] = json!("ftp://example.test");
        assert!(!valid_metadata(&manifest, &records));
    }

    #[test]
    fn an_identity_with_an_unknown_field_is_not_valid() {
        assert!(!valid_identity_fields(&json!({"bogus": 1})));
    }

    #[test]
    fn a_non_object_identity_is_not_valid() {
        assert!(!valid_identity_fields(&Value::Null));
        assert!(valid_identity_fields(&json!({})));
    }

    #[test]
    fn identity_prefixes_and_endpoint_must_be_strings() {
        assert!(!valid_identity_fields(&json!({"query_prefix": 5})));
        assert!(!valid_identity_fields(&json!({"document_prefix": 5})));
        assert!(!valid_identity_fields(&json!({"endpoint": 5})));
        assert!(valid_identity_fields(&json!({"query_prefix": "q: "})));
    }

    #[test]
    fn identity_parameters_must_be_objects() {
        assert!(!valid_identity_fields(&json!({"query_parameters": "x"})));
        assert!(!valid_identity_fields(&json!({"document_parameters": 1})));
        assert!(valid_identity_fields(&json!({"document_parameters": {}})));
    }

    #[test]
    fn identity_dimensions_must_be_positive_integers_when_present() {
        assert!(!valid_identity_fields(&json!({"dimensions": 0})));
        assert!(!valid_identity_fields(&json!({"dimensions": "2"})));
        assert!(valid_identity_fields(&json!({"dimensions": 2})));
    }

    #[test]
    fn local_providers_need_no_endpoint() {
        assert!(valid_endpoint(&json!({"provider": "local"})));
    }

    #[test]
    fn an_http_or_https_endpoint_is_accepted_and_others_are_not() {
        assert!(valid_endpoint(
            &json!({"provider": "api", "endpoint": "https://example.test/v1"})
        ));
        assert!(!valid_endpoint(
            &json!({"provider": "api", "endpoint": "ftp://example.test"})
        ));
    }

    #[test]
    fn an_endpoint_that_does_not_parse_or_has_no_host_is_rejected() {
        assert!(!valid_endpoint(
            &json!({"provider": "ollama", "endpoint": "not a url"})
        ));
        assert!(!valid_endpoint(
            &json!({"provider": "ollama", "endpoint": "data:text/plain,x"})
        ));
    }

    #[test]
    fn an_ollama_or_api_provider_without_an_endpoint_is_rejected() {
        assert!(!valid_endpoint(&json!({"provider": "ollama"})));
        assert!(!valid_endpoint(&json!({"provider": "api"})));
    }

    #[test]
    fn an_envelope_needs_exactly_the_six_publication_fields() {
        let six = json!({"schema_version":3,"embedding_parameters":{},"built_at":"x","skill_count":0,"file_md5":{},"skills":[]});
        assert!(valid_envelope(&six));
        assert!(!valid_envelope(&json!([])));
        let mut missing = six.clone();
        missing.as_object_mut().unwrap().remove("skills");
        assert!(!valid_envelope(&missing));
        let mut renamed = six;
        renamed.as_object_mut().unwrap().remove("skills");
        renamed["extra"] = json!([]);
        assert!(!valid_envelope(&renamed));
    }

    // ---- reading helpers ----

    #[test]
    fn database_file_detects_only_the_sqlite_header() {
        let root = TempDir::new().unwrap();
        assert!(!database_file(&root.path().join("absent")).unwrap());
        assert!(database_file(&write_bytes(root.path(), "db", b"SQLite format 3\0rest")).unwrap());
        assert!(!database_file(&write_bytes(root.path(), "json", b"{}")).unwrap());
        assert!(
            database_file(root.path())
                .unwrap_err()
                .contains("is corrupt")
        );
    }

    #[test]
    fn a_json_destination_is_rejected_after_leading_whitespace() {
        let root = TempDir::new().unwrap();
        assert!(reject_json_destination(&root.path().join("absent")).is_ok());
        let spaced = write_bytes(root.path(), "a", b"  \n{");
        assert!(
            reject_json_destination(&spaced)
                .unwrap_err()
                .contains("legacy JSON index")
        );
        let array = write_bytes(root.path(), "b", b"[");
        assert!(
            reject_json_destination(&array)
                .unwrap_err()
                .contains("legacy JSON index")
        );
        let sqlite = write_bytes(root.path(), "c", b"SQLite format 3\0");
        assert!(reject_json_destination(&sqlite).is_ok());
        assert!(
            reject_json_destination(root.path())
                .unwrap_err()
                .contains("is corrupt")
        );
    }

    // ---- legacy candidate and journal checks ----

    #[test]
    fn an_explicit_output_skips_the_legacy_journal_check() {
        let root = TempDir::new().unwrap();
        journal_in(root.path());
        let mut config = config_at(root.path());
        config.output = Some(root.path().join("chosen.sqlite"));
        assert!(lock_legacy(&config).unwrap().is_none());
    }

    #[test]
    fn an_existing_destination_skips_the_legacy_journal_check() {
        let root = TempDir::new().unwrap();
        journal_in(root.path());
        let config = config_at(root.path());
        write_bytes(root.path(), "skill-finder.index.sqlite", b"present");
        assert!(lock_legacy(&config).unwrap().is_none());
    }

    #[test]
    fn a_legacy_journal_without_a_candidate_blocks_the_build() {
        let root = TempDir::new().unwrap();
        journal_in(root.path());
        let error = lock_legacy(&config_at(root.path())).unwrap_err();
        assert!(error.contains("interrupted publication journal"), "{error}");
        assert!(error.contains("read-only"), "{error}");
    }

    #[test]
    fn a_legacy_folder_without_a_journal_does_not_block() {
        let root = TempDir::new().unwrap();
        assert!(lock_legacy(&config_at(root.path())).unwrap().is_none());
    }

    #[test]
    fn a_valid_legacy_candidate_is_read_and_skips_the_journal_check() {
        let root = TempDir::new().unwrap();
        write_skill(root.path(), "alpha", "alpha");
        let mut built = config_at(root.path());
        built.output = Some(root.path().join("skill-index.sqlite"));
        rebuild(&built, false, &mut Fake).unwrap();
        journal_in(root.path());
        assert!(lock_legacy(&config_at(root.path())).unwrap().is_none());
    }

    #[test]
    fn a_corrupt_legacy_candidate_is_reported() {
        let root = TempDir::new().unwrap();
        write_bytes(root.path(), "skill-index.sqlite", b"garbage");
        let error = lock_legacy(&config_at(root.path())).unwrap_err();
        assert!(error.contains("is corrupt"), "{error}");
    }

    #[test]
    fn an_unusable_path_is_reported_when_checking_candidates() {
        let config = config_at(Path::new("bad\0root"));
        let error = lock_legacy(&config).unwrap_err();
        assert!(error.contains("is corrupt"), "{error}");
    }

    #[test]
    fn a_held_lock_skips_the_legacy_journal_check_during_a_rebuild() {
        let root = TempDir::new().unwrap();
        write_skill(root.path(), "alpha", "alpha");
        journal_in(root.path());
        let config = config_at(root.path());
        let state = publication::state_dir(&config.index_path());
        let lock = IndexLock::acquire(&state, Duration::from_secs(1)).unwrap();
        let mut stats = RebuildStats::default();
        let built = rebuild_with_lock(&config, false, &mut Fake, &mut stats, &lock);
        assert!(built.is_ok(), "{:?}", built.err());
    }

    // ---- embedding validation ----

    #[test]
    fn a_failure_already_recorded_is_not_reported_twice() {
        let records = vec![vector_record("a", Vec::new())];
        let failures = validate_embedded(&records, vec![("a".into(), "boom".into())], None);
        assert_eq!(failures, vec![("a".to_string(), "boom".to_string())]);
    }

    #[test]
    fn an_empty_or_non_finite_vector_is_reported() {
        let records = vec![
            vector_record("a", Vec::new()),
            vector_record("b", vec![f32::NAN]),
        ];
        let failures = validate_embedded(&records, Vec::new(), None);
        assert_eq!(failures.len(), 2);
        assert!(
            failures
                .iter()
                .all(|(_, reason)| reason.contains("empty or non-finite"))
        );
    }

    #[test]
    fn a_vector_of_another_dimension_than_the_first_is_reported() {
        let records = vec![
            vector_record("a", vec![1.0, 2.0]),
            vector_record("b", vec![1.0, 2.0, 3.0]),
        ];
        let failures = validate_embedded(&records, Vec::new(), None);
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].0, "b");
        assert!(failures[0].1.contains("different dimension"));
    }

    #[test]
    fn a_vector_is_compared_with_the_previous_vector_and_not_only_the_first() {
        let records = vec![
            vector_record("a", vec![1.0, 2.0]),
            vector_record("b", vec![1.0, 2.0]),
            vector_record("c", vec![1.0, 2.0, 3.0]),
        ];
        let failures = validate_embedded(&records, Vec::new(), None);
        let files: Vec<&str> = failures.iter().map(|(file, _)| file.as_str()).collect();
        assert_eq!(files, vec!["c"]);
    }

    #[test]
    fn a_configured_dimension_is_checked_against_every_vector() {
        let records = vec![vector_record("a", vec![1.0, 2.0])];
        let failures = validate_embedded(&records, Vec::new(), Some(3));
        assert_eq!(failures.len(), 1);
        assert!(failures[0].1.contains("different dimension"));
    }

    #[test]
    fn a_legacy_manifest_that_is_not_json_is_corrupt() {
        let root = TempDir::new().unwrap();
        write_bytes(root.path(), "manifest.json", b"x");
        write_bytes(root.path(), "skills.json", b"[]");
        let error = read_legacy(root.path()).unwrap_err();
        assert!(error.contains("is corrupt"), "{error}");
        assert!(error.contains("manifest.json"), "{error}");
    }

    #[test]
    fn a_legacy_skills_file_that_is_not_json_is_corrupt() {
        let root = TempDir::new().unwrap();
        let records = vec![record(root.path(), "alpha")];
        write_legacy_pair(root.path(), &records, 2, 1, None);
        write_bytes(root.path(), "skills.json", b"x");
        let error = read_legacy(root.path()).unwrap_err();
        assert!(error.contains("is corrupt"), "{error}");
        assert!(error.contains("skills.json"), "{error}");
    }

    #[test]
    fn one_missing_text_among_absolute_records_is_a_legacy_snapshot() {
        let root = TempDir::new().unwrap();
        let mut records = vec![record(root.path(), "alpha"), record(root.path(), "beta")];
        records[1].embedding_text.clear();
        let (manifest, records) = with_records(records);
        assert!(is_legacy_snapshot(&manifest, &records));
    }

    #[test]
    fn an_extra_absolute_manifest_key_is_not_a_valid_absolute_snapshot() {
        let root = TempDir::new().unwrap();
        let (mut manifest, records) = with_records(vec![record(root.path(), "alpha")]);
        manifest
            .file_md5
            .insert(abs(root.path(), "extra/SKILL.md"), DIGEST.into());
        assert!(!valid_absolute_snapshot(&manifest, &records));
    }

    #[test]
    fn an_absolute_slash_path_needs_an_absolute_path_without_backslashes() {
        let absolute = abs(&std::env::temp_dir(), "alpha/SKILL.md");
        assert!(is_absolute_slash_path(&absolute));
        assert!(!is_absolute_slash_path(&absolute.replace('/', "\\")));
        assert!(!is_absolute_slash_path("alpha/SKILL.md"));
    }

    #[test]
    fn a_relative_slash_path_needs_a_relative_path_without_backslashes() {
        assert!(is_relative_slash_path("alpha/SKILL.md"));
        assert!(!is_relative_slash_path("alpha\\SKILL.md"));
        assert!(!is_relative_slash_path(&abs(
            &std::env::temp_dir(),
            "alpha/SKILL.md"
        )));
    }

    #[test]
    fn records_have_absolute_paths_and_text_only_when_every_record_does() {
        let root = TempDir::new().unwrap();
        let mut records = vec![record(root.path(), "alpha"), record(root.path(), "beta")];
        assert!(records_have_absolute_paths_and_text(&records));
        records[1].embedding_text.clear();
        assert!(!records_have_absolute_paths_and_text(&records));
        assert!(!records_have_absolute_paths_and_text(&[record(
            Path::new(""),
            "alpha"
        )]));
    }

    #[test]
    fn manifest_paths_satisfy_checks_each_manifest_key() {
        let root = TempDir::new().unwrap();
        let (mut manifest, _) = with_records(vec![record(root.path(), "alpha")]);
        assert!(manifest_paths_satisfy(&manifest, is_absolute_slash_path));
        manifest.file_md5 = BTreeMap::from([("alpha/SKILL.md".to_string(), DIGEST.to_string())]);
        assert!(!manifest_paths_satisfy(&manifest, is_absolute_slash_path));
        assert!(manifest_paths_satisfy(&manifest, is_relative_slash_path));
    }

    #[test]
    fn a_relative_layout_needs_relative_records_and_keys() {
        let (manifest, records) = with_records(vec![record(Path::new(""), "alpha")]);
        assert!(has_relative_paths(&manifest, &records));
        let root = TempDir::new().unwrap();
        let (manifest, records) = with_records(vec![record(root.path(), "alpha")]);
        assert!(!has_relative_paths(&manifest, &records));
    }

    #[test]
    fn absolute_paths_without_text_need_at_least_one_missing_text() {
        let root = TempDir::new().unwrap();
        let (manifest, records) = with_records(vec![record(root.path(), "alpha")]);
        assert!(!has_absolute_paths_without_text(&manifest, &records));
        let mut records = records;
        records[0].embedding_text.clear();
        assert!(has_absolute_paths_without_text(&manifest, &records));
        let (manifest, records) = with_records(vec![record(Path::new(""), "alpha")]);
        assert!(!has_absolute_paths_without_text(&manifest, &records));
    }

    #[test]
    fn an_identity_profile_needs_a_known_version_provider_and_model() {
        let mut value = identity();
        assert!(valid_identity_profile(&value));
        value["preprocessing_version"] = json!(3);
        assert!(!valid_identity_profile(&value));
        value["preprocessing_version"] = json!(2);
        value["provider"] = json!("remote");
        assert!(!valid_identity_profile(&value));
        value["provider"] = json!("local");
        value["model"] = json!("  ");
        assert!(!valid_identity_profile(&value));
    }

    #[test]
    fn a_build_time_must_be_an_rfc3339_timestamp() {
        assert!(valid_built_at("2026-01-01T00:00:00Z"));
        assert!(!valid_built_at("yesterday"));
    }

    #[test]
    fn every_digest_must_be_thirty_two_hexadecimal_characters() {
        let root = TempDir::new().unwrap();
        let (mut manifest, _) = with_records(vec![record(root.path(), "alpha")]);
        assert!(valid_digests(&manifest));
        manifest.file_md5.insert("beta".into(), "abc".into());
        assert!(!valid_digests(&manifest));
    }

    #[test]
    fn embedding_options_must_parse_validate_and_match_the_first_vector() {
        let root = TempDir::new().unwrap();
        let records = vec![record(root.path(), "alpha")];
        let mut value = identity();
        assert!(valid_embedding_options(&value, &records));
        value["dimensions"] = json!(3);
        assert!(!valid_embedding_options(&value, &records));
        value["dimensions"] = json!(2);
        value["document_parameters"] = json!({"model": "x"});
        assert!(!valid_embedding_options(&value, &records));
    }

    #[test]
    fn metadata_fields_need_a_valid_profile_build_time_and_digests() {
        let root = TempDir::new().unwrap();
        let (mut manifest, _) = with_records(vec![record(root.path(), "alpha")]);
        assert!(valid_metadata_fields(&manifest));
        manifest.built_at = "yesterday".into();
        assert!(!valid_metadata_fields(&manifest));
    }

    #[test]
    fn an_optional_read_reports_a_missing_file_as_none() {
        let root = TempDir::new().unwrap();
        assert!(
            read_optional_bytes(&root.path().join("absent"))
                .unwrap()
                .is_none()
        );
        let path = write_bytes(root.path(), "here", b"x");
        assert_eq!(read_optional_bytes(&path).unwrap(), Some(b"x".to_vec()));
    }

    #[test]
    fn an_optional_read_of_a_folder_is_corrupt() {
        let root = TempDir::new().unwrap();
        assert!(
            read_optional_bytes(root.path())
                .unwrap_err()
                .contains("is corrupt")
        );
    }

    #[test]
    fn a_json_schema_must_be_present_and_three() {
        let root = TempDir::new().unwrap();
        let path = root.path().join("index.json");
        assert_eq!(
            check_json_schema(&path, &json!({})).unwrap_err(),
            corrupt(&path, "missing schema version")
        );
        assert!(check_json_schema(&path, &json!({"schema_version": 3})).is_ok());
        assert!(
            check_json_schema(&path, &json!({"schema_version": 4}))
                .unwrap_err()
                .contains("uses schema version 4")
        );
    }

    #[test]
    fn a_json_envelope_must_have_exactly_the_publication_fields() {
        let root = TempDir::new().unwrap();
        let path = root.path().join("index.json");
        let exact = json!({"schema_version":3,"embedding_parameters":{},"built_at":"x","skill_count":0,"file_md5":{},"skills":[]});
        assert!(check_json_envelope(&path, &exact).is_ok());
        assert_eq!(
            check_json_envelope(&path, &json!({"extra": 1})).unwrap_err(),
            corrupt(&path, "unknown or missing publication fields")
        );
    }

    #[test]
    fn a_json_publication_parses_its_manifest_and_records() {
        let root = TempDir::new().unwrap();
        let path = root.path().join("index.json");
        let records = vec![record(root.path(), "alpha")];
        let value = json_publication(&records, &manifest_for(&records));
        let (manifest, parsed) = parse_json_publication(&path, &value).unwrap();
        assert_eq!(parsed, records);
        assert_eq!(manifest.skill_count, 1);
        let mut bad = value.clone();
        bad["skills"] = json!("x");
        assert!(
            parse_json_publication(&path, &bad)
                .unwrap_err()
                .contains("is corrupt")
        );
    }

    #[test]
    fn json_records_must_match_the_count_and_metadata_and_be_absolute() {
        let root = TempDir::new().unwrap();
        let path = root.path().join("index.json");
        let records = vec![record(root.path(), "alpha")];
        let manifest = manifest_for(&records);
        assert!(check_json_records(&path, &manifest, &records).is_ok());
        let mut counted = manifest.clone();
        counted.skill_count = 2;
        assert_eq!(
            check_json_records(&path, &counted, &records).unwrap_err(),
            corrupt(&path, "invalid records or metadata")
        );
    }

    #[test]
    fn a_legacy_pair_is_absent_when_empty_and_incomplete_with_one_file() {
        let root = TempDir::new().unwrap();
        assert!(!legacy_pair_present(root.path()).unwrap());
        write_bytes(root.path(), "manifest.json", b"{}");
        assert!(
            legacy_pair_present(root.path())
                .unwrap_err()
                .contains("incomplete because one published file is missing")
        );
        write_bytes(root.path(), "skills.json", b"[]");
        assert!(legacy_pair_present(root.path()).unwrap());
    }

    #[test]
    fn a_legacy_manifest_must_be_schema_two() {
        let root = TempDir::new().unwrap();
        let manifest_path = root.path().join("manifest.json");
        let records = vec![record(root.path(), "alpha")];
        write_legacy_pair(root.path(), &records, 1, 1, None);
        assert!(
            read_legacy_manifest(root.path(), &manifest_path)
                .unwrap_err()
                .contains("uses schema version 1")
        );
        write_legacy_pair(root.path(), &records, 2, 1, None);
        let manifest = read_legacy_manifest(root.path(), &manifest_path).unwrap();
        assert_eq!(manifest.schema_version, 2);
    }

    #[test]
    fn legacy_records_must_match_the_checksum_and_count() {
        let root = TempDir::new().unwrap();
        let skills_path = root.path().join("skills.json");
        let records = vec![record(root.path(), "alpha")];
        write_legacy_pair(root.path(), &records, 2, 1, None);
        let manifest =
            read_legacy_manifest(root.path(), &root.path().join("manifest.json")).unwrap();
        assert_eq!(
            read_legacy_records(root.path(), &manifest, &skills_path).unwrap(),
            records
        );
        write_legacy_pair(root.path(), &records, 2, 1, Some("0"));
        let manifest =
            read_legacy_manifest(root.path(), &root.path().join("manifest.json")).unwrap();
        assert!(
            read_legacy_records(root.path(), &manifest, &skills_path)
                .unwrap_err()
                .contains("is corrupt or incomplete")
        );
    }

    #[test]
    fn legacy_records_with_relative_paths_need_a_migrating_rebuild() {
        let root = TempDir::new().unwrap();
        let records = vec![record(root.path(), "alpha")];
        write_legacy_pair(root.path(), &records, 2, 1, None);
        let manifest =
            read_legacy_manifest(root.path(), &root.path().join("manifest.json")).unwrap();
        assert!(check_legacy_records(root.path(), &manifest, &records).is_ok());
        let relative = vec![record(Path::new(""), "alpha")];
        write_legacy_pair(root.path(), &relative, 2, 1, None);
        let manifest =
            read_legacy_manifest(root.path(), &root.path().join("manifest.json")).unwrap();
        assert!(
            check_legacy_records(root.path(), &manifest, &relative)
                .unwrap_err()
                .contains("legacy record format")
        );
    }

    #[test]
    fn legacy_candidates_start_with_the_index_beside_the_skills_root() {
        let root = TempDir::new().unwrap();
        let candidates = legacy_candidates(&config_at(root.path()));
        assert_eq!(candidates.len(), 6);
        assert_eq!(candidates[0], root.path().join("skill-index.sqlite"));
    }

    #[test]
    fn the_first_existing_legacy_candidate_is_found_and_none_otherwise() {
        let root = TempDir::new().unwrap();
        let config = config_at(root.path());
        assert!(first_existing_legacy_candidate(&config).unwrap().is_none());
        write_bytes(root.path(), "skill-index.sqlite", b"x");
        assert_eq!(
            first_existing_legacy_candidate(&config).unwrap(),
            Some(root.path().join("skill-index.sqlite"))
        );
    }

    #[test]
    fn an_unusable_candidate_path_is_reported_during_the_search() {
        let config = config_at(Path::new("bad\0root"));
        let error = first_existing_legacy_candidate(&config).unwrap_err();
        assert!(error.contains("is corrupt"), "{error}");
    }

    #[test]
    fn the_legacy_journal_check_blocks_only_while_the_journal_exists() {
        let root = TempDir::new().unwrap();
        assert!(check_legacy_journal(&config_at(root.path())).is_ok());
        journal_in(root.path());
        assert!(
            check_legacy_journal(&config_at(root.path()))
                .unwrap_err()
                .contains("interrupted publication journal")
        );
    }

    fn discovered(name: &str, md5: &str) -> DiscoveredSkill {
        DiscoveredSkill {
            name: name.into(),
            description: format!("{name} description"),
            file: format!("{name}/SKILL.md"),
            raw: "body".into(),
            md5: md5.into(),
            nested: false,
            duplicate: false,
            canonical: None,
            agent: None,
        }
    }

    #[test]
    fn the_document_text_starts_with_the_configured_prefix() {
        let options = EmbeddingOptions {
            document_prefix: "document: ".into(),
            ..Default::default()
        };
        let text = document_text(&options, &discovered("alpha", DIGEST));
        assert!(text.starts_with("document: "), "{text}");
        assert!(text.ends_with("alpha description"), "{text}");
    }

    #[test]
    fn collection_marks_only_new_or_changed_skills_for_embedding() {
        let root = TempDir::new().unwrap();
        let options = EmbeddingOptions::default();
        let skills = vec![discovered("alpha", DIGEST), discovered("beta", DIGEST)];
        let alpha_text = document_text(&options, &skills[0]);
        let old = SkillRecord {
            name: "alpha".into(),
            description: "alpha description".into(),
            embedding_text: alpha_text,
            file: abs(root.path(), "alpha/SKILL.md"),
            embedding: vec![7.0, 8.0],
            nested: false,
            duplicate: false,
            agent: None,
        };
        let manifest = manifest_for(std::slice::from_ref(&old));
        let old_records = HashMap::from([(old.file.clone(), old)]);
        let (records, _, pending) = collect_records(
            &skills,
            root.path(),
            &options,
            (Some(&manifest), &old_records),
            false,
        );
        assert_eq!(pending, vec![1]);
        assert_eq!(records[0].embedding, vec![7.0, 8.0]);
        assert!(records[1].embedding.is_empty());
    }

    #[test]
    fn a_full_collection_marks_every_skill_for_embedding() {
        let root = TempDir::new().unwrap();
        let options = EmbeddingOptions::default();
        let skills = vec![discovered("alpha", DIGEST), discovered("beta", DIGEST)];
        let empty = HashMap::new();
        let (_, _, pending) = collect_records(&skills, root.path(), &options, (None, &empty), true);
        assert_eq!(pending, vec![0, 1]);
    }

    #[test]
    fn a_stored_record_is_reusable_only_when_every_field_still_matches() {
        let root = TempDir::new().unwrap();
        let options = EmbeddingOptions::default();
        let skill = discovered("alpha", DIGEST);
        let text = document_text(&options, &skill);
        let file = abs(root.path(), "alpha/SKILL.md");
        let stored = SkillRecord {
            name: "alpha".into(),
            description: "alpha description".into(),
            embedding_text: text.clone(),
            file: file.clone(),
            embedding: vec![1.0],
            nested: false,
            duplicate: false,
            agent: None,
        };
        let manifest = manifest_for(std::slice::from_ref(&stored));
        let old = HashMap::from([(file.clone(), stored.clone())]);
        assert!(is_reusable(&file, &skill, &text, (Some(&manifest), &old)));
        let mut renamed = stored.clone();
        renamed.name = "other".into();
        let old_renamed = HashMap::from([(file.clone(), renamed)]);
        assert!(!is_reusable(
            &file,
            &skill,
            &text,
            (Some(&manifest), &old_renamed)
        ));
        let mut changed_digest = manifest.clone();
        changed_digest.file_md5.insert(file.clone(), "f".repeat(32));
        assert!(!is_reusable(
            &file,
            &skill,
            &text,
            (Some(&changed_digest), &old)
        ));
        assert!(!is_reusable(
            &file,
            &skill,
            "other text",
            (Some(&manifest), &old)
        ));
        assert!(!is_reusable(&file, &skill, &text, (None, &old)));
    }

    #[test]
    fn vector_statistics_count_failures_and_use_the_first_valid_length() {
        let records = vec![
            vector_record("a", Vec::new()),
            vector_record("b", vec![1.0, 2.0]),
        ];
        let failures = vec![("a".to_string(), "boom".to_string())];
        let mut stats = RebuildStats::default();
        record_vector_stats(&mut stats, &records, &failures);
        assert_eq!(stats.failed, 1);
        assert_eq!(stats.vector_length, Some(2));
    }

    #[test]
    fn an_embedding_failure_logs_each_skill_and_names_the_first() {
        let root = TempDir::new().unwrap();
        let logger = Logger::new(root.path());
        let failures = vec![
            ("a".to_string(), "boom".to_string()),
            ("b".to_string(), "bang".to_string()),
        ];
        let message = embedding_failure(&logger, &failures, 3).unwrap();
        assert!(
            message.starts_with("2 of 3 skills could not be embedded"),
            "{message}"
        );
        assert!(
            message.contains("The first failure was a: boom"),
            "{message}"
        );
        let log = fs::read_to_string(logger.path()).unwrap();
        assert_eq!(
            log.lines().filter(|line| line.contains("[ERROR]")).count(),
            2
        );
    }

    #[test]
    fn the_rebuild_mode_label_names_full_and_incremental() {
        assert_eq!(rebuild_mode_label(true), "full");
        assert_eq!(rebuild_mode_label(false), "incremental");
    }

    #[test]
    fn a_rebuild_is_full_when_forced_first_or_when_the_identity_changed() {
        let root = TempDir::new().unwrap();
        let (manifest, _) = with_records(vec![record(root.path(), "alpha")]);
        let identity = identity();
        assert!(is_full_rebuild(true, Some(&manifest), &identity));
        assert!(is_full_rebuild(false, None, &identity));
        let mut changed = identity.clone();
        changed["model"] = json!("other");
        assert!(is_full_rebuild(false, Some(&manifest), &changed));
        assert!(!is_full_rebuild(false, Some(&manifest), &identity));
    }

    #[test]
    fn previous_records_are_keyed_by_their_file() {
        let root = TempDir::new().unwrap();
        let (manifest, records) = with_records(vec![record(root.path(), "alpha")]);
        let pair = (manifest, records.clone());
        let map = old_records_by_file(Some(&pair));
        assert_eq!(map.get(&records[0].file), Some(&records[0]));
        assert!(old_records_by_file(None).is_empty());
    }

    #[test]
    fn the_description_comes_from_the_config_then_the_previous_index_then_the_default() {
        let root = TempDir::new().unwrap();
        let mut config = config_at(root.path());
        let (mut manifest, _) = with_records(Vec::new());
        assert_eq!(
            choose_description(&config, None),
            Some(format!(
                "Global repository of all skills installed at {}",
                root.path().display()
            ))
        );
        manifest.description = Some("kept".into());
        assert_eq!(
            choose_description(&config, Some(&manifest)),
            Some("kept".into())
        );
        config.description = Some("given".into());
        assert_eq!(
            choose_description(&config, Some(&manifest)),
            Some("given".into())
        );
        manifest.description = None;
        config.description = None;
        assert_eq!(choose_description(&config, Some(&manifest)), None);
    }

    #[test]
    fn prior_ids_are_read_only_from_an_existing_sqlite_index_with_a_previous_snapshot() {
        let root = TempDir::new().unwrap();
        let missing = root.path().join("absent.sqlite");
        assert!(read_prior_ids(&missing, false).unwrap().is_empty());
        assert!(read_prior_ids(&missing, true).unwrap().is_empty());
        let json = write_bytes(root.path(), "index.json", b"{}");
        assert!(read_prior_ids(&json, true).unwrap().is_empty());
    }

    #[test]
    fn a_build_result_counts_nested_duplicate_and_broken_skills() {
        let mut nested = discovered("alpha", DIGEST);
        nested.nested = true;
        let mut duplicate = discovered("beta", DIGEST);
        duplicate.duplicate = true;
        let discovery = Discovery {
            skills: vec![nested, duplicate],
            broken: Vec::new(),
            warnings: Vec::new(),
        };
        let (manifest, _) = with_records(Vec::new());
        let result = build_result(&discovery, manifest, 3);
        assert_eq!(
            (
                result.nested,
                result.duplicate,
                result.broken,
                result.embedded
            ),
            (1, 1, 0, 3)
        );
    }

    fn wanted_entry(name: &str, agent: Option<&str>, md5: &str) -> WantedSkill {
        WantedSkill {
            name: name.into(),
            agent: agent.map(str::to_string),
            file: format!("/root/{name}/SKILL.md"),
            md5: md5.into(),
        }
    }

    fn stored_entry(name: &str, agent: Option<&str>, md5: &str) -> StoredSkill {
        StoredSkill {
            name: name.into(),
            agent: agent.map(str::to_string),
            md5: md5.into(),
        }
    }

    #[test]
    fn a_stored_skill_needs_an_update_when_the_model_or_the_digest_changed() {
        let skill = wanted_entry("alpha", None, DIGEST);
        let same = stored_entry("alpha", None, DIGEST);
        assert!(!needs_update(&same, &skill, true));
        assert!(needs_update(&same, &skill, false));
        let changed = stored_entry("alpha", None, &"f".repeat(32));
        assert!(needs_update(&changed, &skill, true));
    }

    #[test]
    fn wanted_skills_are_sorted_into_additions_updates_and_unchanged() {
        let mut plan = crate::migrate::plan::IndexPlan::default();
        let wanted = BTreeMap::from([
            (
                "/root/alpha/SKILL.md".to_string(),
                wanted_entry("alpha", None, DIGEST),
            ),
            (
                "/root/beta/SKILL.md".to_string(),
                wanted_entry("beta", None, DIGEST),
            ),
            (
                "/root/gamma/SKILL.md".to_string(),
                wanted_entry("gamma", None, DIGEST),
            ),
        ]);
        let stored = BTreeMap::from([
            (
                "/root/beta/SKILL.md".to_string(),
                stored_entry("beta", None, &"f".repeat(32)),
            ),
            (
                "/root/gamma/SKILL.md".to_string(),
                stored_entry("gamma", None, DIGEST),
            ),
        ]);
        classify_wanted(&mut plan, &wanted, &stored, true);
        let added: Vec<&str> = plan.add.iter().map(|entry| entry.name.as_str()).collect();
        let updated: Vec<&str> = plan
            .update
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(added, vec!["alpha"]);
        assert_eq!(updated, vec!["beta"]);
        assert!(plan.remove.is_empty());
    }

    #[test]
    fn stored_skills_that_are_no_longer_wanted_are_removals() {
        let mut plan = crate::migrate::plan::IndexPlan::default();
        let wanted = BTreeMap::from([(
            "/root/alpha/SKILL.md".to_string(),
            wanted_entry("alpha", None, DIGEST),
        )]);
        let stored = BTreeMap::from([
            (
                "/root/alpha/SKILL.md".to_string(),
                stored_entry("alpha", None, DIGEST),
            ),
            (
                "/root/old/SKILL.md".to_string(),
                stored_entry("old", Some("codex"), DIGEST),
            ),
        ]);
        collect_removals(&mut plan, &wanted, &stored);
        assert_eq!(plan.remove.len(), 1);
        assert_eq!(plan.remove[0].name, "old");
        assert_eq!(plan.remove[0].agent.as_deref(), Some("codex"));
        assert_eq!(plan.remove[0].file, "/root/old/SKILL.md");
    }

    #[test]
    fn change_lists_sort_by_scope_then_name_then_file() {
        let entry = |agent: Option<&str>, name: &str| crate::migrate::plan::IndexEntry {
            name: name.into(),
            agent: agent.map(str::to_string),
            file: format!("/root/{name}"),
        };
        let mut list = vec![
            entry(Some("codex"), "alpha"),
            entry(None, "zeta"),
            entry(None, "alpha"),
        ];
        sort_entries(&mut list);
        let order: Vec<(Option<String>, String)> = list
            .iter()
            .map(|item| (item.agent.clone(), item.name.clone()))
            .collect();
        assert_eq!(
            order,
            vec![
                (None, "alpha".to_string()),
                (None, "zeta".to_string()),
                (Some("codex".to_string()), "alpha".to_string()),
            ]
        );
    }

    #[test]
    fn only_older_or_incompatible_stored_formats_are_replaced_by_a_rebuild() {
        assert!(is_rebuildable_error(
            "The index at x uses schema version 4, but this indexer writes version 5."
        ));
        assert!(is_rebuildable_error(
            "The index at x uses a legacy record format with relative paths."
        ));
        assert!(is_rebuildable_error(
            "The index x uses an incompatible storage profile"
        ));
        assert!(!is_rebuildable_error(
            "The index file x is corrupt (detail)."
        ));
    }

    #[test]
    fn the_publication_lock_is_taken_only_when_the_caller_holds_none() {
        let root = TempDir::new().unwrap();
        let state = root.path().join("state");
        let taken = acquire_publication_lock(&state, None).unwrap();
        assert!(taken.is_some());
        drop(taken);
        let held = IndexLock::acquire(&state, Duration::from_secs(1)).unwrap();
        assert!(
            acquire_publication_lock(&state, Some(&held))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn the_legacy_lock_check_runs_only_when_the_caller_holds_no_lock() {
        let root = TempDir::new().unwrap();
        journal_in(root.path());
        let config = config_at(root.path());
        let held = IndexLock::acquire(
            &publication::state_dir(&config.index_path()),
            Duration::from_secs(1),
        )
        .unwrap();
        assert!(acquire_legacy_lock(&config, Some(&held)).unwrap().is_none());
        assert!(acquire_legacy_lock(&config, None).is_err());
    }

    #[test]
    fn a_failed_build_is_logged_and_its_error_is_returned() {
        let root = TempDir::new().unwrap();
        let logger = Logger::new(root.path());
        let error = finish_build(&logger, Err("boom".into())).unwrap_err();
        assert_eq!(error, "boom");
        let log = fs::read_to_string(logger.path()).unwrap();
        assert!(log.contains("[ERROR] boom"), "{log}");
        assert!(log.contains("[INFO] BUILD FAILED"), "{log}");
    }

    #[test]
    fn a_completed_build_is_logged_and_returned_unchanged() {
        let root = TempDir::new().unwrap();
        let logger = Logger::new(root.path());
        let (manifest, _) = with_records(Vec::new());
        let discovery = Discovery {
            skills: Vec::new(),
            broken: Vec::new(),
            warnings: Vec::new(),
        };
        let built = finish_build(&logger, Ok(build_result(&discovery, manifest, 2))).unwrap();
        assert_eq!(built.embedded, 2);
        let log = fs::read_to_string(logger.path()).unwrap();
        assert!(log.contains("[INFO] BUILD COMPLETE"), "{log}");
    }

    #[test]
    fn a_completion_log_failure_becomes_a_warning_with_the_log_path() {
        let log = Path::new("index.log");
        assert!(completion_warning(Ok(()), log).is_none());
        let message = completion_warning(Err("locked".into()), log).unwrap();
        assert!(
            message.starts_with("Warning: the index was published, but completion diagnostics could not be written to index.log: locked. Close programs"),
            "{message}"
        );
    }

    #[test]
    fn the_plan_action_is_a_build_for_a_full_rebuild_or_any_change() {
        let mut plan = crate::migrate::plan::IndexPlan::default();
        assert_eq!(plan_action(&plan), crate::migrate::plan::IndexAction::None);
        plan.full_rebuild_needed = true;
        assert_eq!(
            plan_action(&plan),
            crate::migrate::plan::IndexAction::IncrementalBuild
        );
    }

    #[test]
    fn changes_are_counted_across_additions_updates_and_removals() {
        let entry = || crate::migrate::plan::IndexEntry {
            name: "alpha".into(),
            agent: None,
            file: "/root/alpha/SKILL.md".into(),
        };
        let mut plan = crate::migrate::plan::IndexPlan::default();
        assert!(!has_changes(&plan));
        plan.add.push(entry());
        assert!(has_changes(&plan));
        let mut plan = crate::migrate::plan::IndexPlan::default();
        plan.update.push(entry());
        assert!(has_changes(&plan));
        let mut plan = crate::migrate::plan::IndexPlan::default();
        plan.remove.push(entry());
        assert!(has_changes(&plan));
    }

    #[test]
    fn a_missing_index_marks_a_full_rebuild_with_its_reason() {
        let mut plan = crate::migrate::plan::IndexPlan::default();
        let wanted = BTreeMap::from([(
            "/root/alpha/SKILL.md".to_string(),
            wanted_entry("alpha", None, DIGEST),
        )]);
        mark_full_rebuild(&mut plan, "no index".into(), &wanted);
        assert!(plan.full_rebuild_needed);
        assert_eq!(plan.reason.as_deref(), Some("no index"));
        assert_eq!(plan.add.len(), 1);
    }

    #[test]
    fn a_usable_index_records_its_model_and_diffs_the_skills() {
        let root = TempDir::new().unwrap();
        let config = config_at(root.path());
        let stored = StoredSkills {
            skills: BTreeMap::new(),
            identity: Some(identity()),
            model: Some("test-model".into()),
        };
        let wanted = BTreeMap::from([(
            "/root/alpha/SKILL.md".to_string(),
            wanted_entry("alpha", None, DIGEST),
        )]);
        let mut plan = crate::migrate::plan::IndexPlan::default();
        fill_plan(&mut plan, &config, &wanted, StoredIndex::Usable(stored));
        assert_eq!(plan.model.as_deref(), Some("test-model"));
        assert_eq!(plan.add.len(), 1);
        assert!(!plan.full_rebuild_needed);
    }

    #[test]
    fn an_unusable_index_fills_the_plan_as_a_full_rebuild() {
        let root = TempDir::new().unwrap();
        let config = config_at(root.path());
        let wanted = BTreeMap::from([(
            "/root/alpha/SKILL.md".to_string(),
            wanted_entry("alpha", None, DIGEST),
        )]);
        let mut plan = crate::migrate::plan::IndexPlan::default();
        fill_plan(
            &mut plan,
            &config,
            &wanted,
            StoredIndex::Unusable("no index".into()),
        );
        assert!(plan.full_rebuild_needed);
        assert_eq!(plan.reason.as_deref(), Some("no index"));
        assert_eq!(plan.add.len(), 1);
    }

    #[test]
    fn a_legacy_manifest_that_cannot_be_read_is_corrupt() {
        let root = TempDir::new().unwrap();
        fs::create_dir_all(root.path().join("manifest.json")).unwrap();
        write_bytes(root.path(), "skills.json", b"[]");
        let error = read_legacy(root.path()).unwrap_err();
        assert!(error.contains("is corrupt"), "{error}");
        assert!(error.contains("manifest.json"), "{error}");
    }

    #[test]
    fn a_relative_path_with_a_backslash_is_not_a_legacy_snapshot() {
        let (manifest, mut records) = with_records(vec![record(Path::new(""), "alpha")]);
        records[0].file = "alpha\\SKILL.md".into();
        let manifest = Manifest {
            file_md5: BTreeMap::from([(records[0].file.clone(), DIGEST.to_string())]),
            ..manifest
        };
        assert!(!is_legacy_snapshot(&manifest, &records));
    }

    #[test]
    fn valid_consistent_vectors_produce_no_failures() {
        let records = vec![
            vector_record("a", vec![1.0, 2.0]),
            vector_record("b", vec![3.0, 4.0]),
        ];
        assert!(validate_embedded(&records, Vec::new(), Some(2)).is_empty());
    }
}
