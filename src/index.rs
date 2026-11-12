//! Incremental skill-index construction and snapshot reads.

use crate::summary::RebuildStats;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::Config;
use crate::discovery::{DiscoveredSkill, Discovery, discover};
use crate::embed::Embedder;
use crate::logging::{Logger, debug};
use crate::{preprocess, publication};

/// Published skill-index format version.
pub const SCHEMA_VERSION: u32 = 2;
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
    /// Number of records in `skills.json`.
    pub skill_count: usize,
    /// MD5 digest of the exact `skills.json` bytes.
    pub skills_md5: String,
    /// MD5 digests keyed by included absolute skill path with forward slashes.
    pub file_md5: BTreeMap<String, String>,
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
    let data = config.skills.root.join(".index").join("data");
    let _owned_lock = if held_lock.is_none() {
        Some(publication::IndexLock::acquire(&data, LOCK_TIMEOUT)?)
    } else {
        None
    };
    debug("acquired publication lock");
    publication::recover(&data)?;
    debug("checked and recovered previous publication");
    clean_temps(&data)?;

    let logger = Logger::new(&data);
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
    let old = snapshot_for_rebuild(data)?;
    let discovery = discover_skills(config, logger)?;
    let identity = config.identity();
    let full_rebuild = force
        || old.as_ref().is_none_or(|(manifest, _)| {
            manifest.schema_version != SCHEMA_VERSION || manifest.embedding_parameters != identity
        });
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
    let manifest = publish_snapshot(data, logger, records, file_md5, identity)?;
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
            "No valid skills were found under {}. Possible causes: the folder is empty, every SKILL.md is invalid, or exclude_paths hides them. Run \"skill-indexer validate\" to see each problem, or read {}. The previous index was kept.",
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
            "{} of {} skills could not be embedded, so nothing was published and the previous index was kept. The first failure was {path}: {reason}. Check that the embedding provider is running and the settings are correct, read {} for every failure, then run: skill-indexer rebuild",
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
    logger: &Logger,
    records: Vec<SkillRecord>,
    file_md5: BTreeMap<String, String>,
    identity: Value,
) -> Result<Manifest, String> {
    let mut records = records;
    records.sort_by(|left, right| left.file.cmp(&right.file));
    let skills_bytes = serde_json::to_vec_pretty(&records).map_err(|error| {
        format!(
            "Cannot serialize skills.json: {error}. Check the index data and retry the rebuild."
        )
    })?;
    let manifest = Manifest {
        schema_version: SCHEMA_VERSION,
        embedding_parameters: identity,
        built_at: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
        skill_count: records.len(),
        skills_md5: format!("{:x}", md5::compute(&skills_bytes)),
        file_md5,
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest).map_err(|error| {
        format!(
            "Cannot serialize manifest.json: {error}. Check the index data and retry the rebuild."
        )
    })?;
    let graph = data.join("graph.json");
    if graph.exists()
        && let Err(error) = fs::remove_file(&graph)
    {
        let message = format!(
            "Cannot remove obsolete graph file {}: {error}. The previous index was kept. Close programs using that file, then run: skill-indexer rebuild.",
            graph.display()
        );
        let _ = logger.write("ERROR", Some("graph.json"), &message);
        return Err(message);
    }
    debug("staging skills.json and manifest.json for atomic publication");
    if let Err(error) = publication::publish(data, &skills_bytes, &manifest_bytes) {
        debug(&format!("publication failed: {error}"));
        return Err(error);
    }
    debug("published skills.json and manifest.json");
    Ok(manifest)
}

/// Read and validate the currently published snapshot, if one exists.
pub fn read_snapshot(data: &Path) -> Result<Option<(Manifest, Vec<SkillRecord>)>, String> {
    let manifest_path = data.join("manifest.json");
    let skills_path = data.join("skills.json");
    let manifest_exists = manifest_path.exists();
    let skills_exists = skills_path.exists();
    if !manifest_exists && !skills_exists {
        return Ok(None);
    }
    if !manifest_exists || !skills_exists {
        return Err(format!(
            "The index at {} is incomplete because one published file is missing. Run: skill-indexer rebuild.",
            data.display()
        ));
    }
    let manifest_bytes =
        fs::read(&manifest_path).map_err(|error| corrupt(&manifest_path, &error.to_string()))?;
    let manifest: Manifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|error| corrupt(&manifest_path, &error.to_string()))?;
    if manifest.schema_version != SCHEMA_VERSION {
        return Err(format!(
            "The index at {} uses schema version {}, but this indexer writes version {}. Run: skill-indexer rebuild.",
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
            "The published index at {} is corrupt or incomplete. Run: skill-indexer rebuild.",
            data.display()
        ));
    }
    if is_legacy_snapshot(&manifest, &records) {
        return Err(format!(
            "The index at {} uses a legacy record format with relative paths or missing embedding text. Run: skill-indexer rebuild to migrate it.",
            data.display()
        ));
    }
    if !valid_absolute_snapshot(&manifest, &records) {
        return Err(format!(
            "The published index at {} is corrupt or incomplete. Run: skill-indexer rebuild.",
            data.display()
        ));
    }
    Ok(Some((manifest, records)))
}

fn snapshot_for_rebuild(data: &Path) -> Result<Option<(Manifest, Vec<SkillRecord>)>, String> {
    let manifest_path = data.join("manifest.json");
    if !manifest_path.exists() {
        return Ok(None);
    }
    match read_snapshot(data) {
        Ok(snapshot) => Ok(snapshot),
        Err(error) if error.contains("uses schema version") => Ok(None),
        Err(error) if error.contains("uses a legacy record format") => Ok(None),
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

fn clean_temps(data: &Path) -> Result<(), String> {
    let entries = fs::read_dir(data).map_err(|error| format!(
        "Cannot inspect index directory {}: {error}; check folder permissions and retry the rebuild.", data.display()
    ))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("Cannot inspect index directory {}: {error}; check folder permissions and retry the rebuild.", data.display()))?;
        if entry
            .path()
            .extension()
            .is_some_and(|extension| extension == "tmp")
        {
            fs::remove_file(entry.path()).map_err(|error| format!(
                "Cannot remove leftover temporary file {}: {error}; close programs using it and retry the rebuild.", entry.path().display()
            ))?;
        }
    }
    Ok(())
}

fn corrupt(path: &Path, detail: &str) -> String {
    format!(
        "The index file {} is corrupt ({detail}). Check or remove the damaged index, then run: skill-indexer rebuild.",
        path.display()
    )
}
