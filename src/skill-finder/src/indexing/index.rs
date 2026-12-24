//! The build and rebuild steps. They connect discovery, embedding, the database and publication.
//!
//! A build runs in this order: take the lock, read the index that exists now, find the skills,
//! reuse the stored vector of every skill whose text did not change, embed the rest, write a
//! complete new index to a working file, and swap it into place. Reuse matters because embedding
//! is the slow step. If anything fails before the swap, nothing is published and the previous
//! index stays readable. A partial index is never published.
//!
//! `build` discovers skills. `reembed_existing` (rebuild) only re-reads the skills already in the
//! index. The preview functions at the end let `migrate` show what a build would change. They
//! must not embed, lock or write.

use crate::indexing::summary::RebuildStats;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::Instant;

use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::encoder::{BATCH_SIZE, DIMENSIONS};
use crate::i18n::{msg, t};
use crate::indexing::config::Config;
use crate::indexing::discovery::{
    DiscoveredSkill, Discovery, SkillCheck, describe_validation, read_recorded_skill,
};
use crate::indexing::embed::Embedder;
use crate::indexing::logging::{Logger, debug};
use crate::indexing::{database, preprocess, publication};

/// Published skill-index format version.
pub const SCHEMA_VERSION: u32 = 1;

/// One valid discovered skill and its semantic vector.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SkillRecord {
    /// Skill folder name.
    pub name: String,
    /// Short description from the skill frontmatter.
    pub description: String,
    /// Exact text supplied to the model. Its change key decides whether the vector is reused.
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
    /// Model name, dimensions, and preprocessing version.
    pub embedding_parameters: Value,
    /// UTC time when this snapshot was built.
    pub built_at: String,
    /// Number of skill records in the publication.
    pub skill_count: usize,
    /// Optional human description of the indexed skill repository.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Summary of a successfully published index.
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
    /// Number of embeddings generated during this run. Reused vectors are not counted.
    pub embedded: usize,
    /// The `Scopes:` summary, present when any agent-scope skill was indexed.
    pub scopes: Option<String>,
}

/// Discover skills and atomically publish a complete index.
///
/// This is the `build` command. It returns an error, and leaves the old index in place, when no
/// valid skill exists or when any skill cannot be embedded.
pub fn build(config: &Config, embedder: &mut dyn Embedder) -> Result<BuildResult, String> {
    build_with_stats(config, embedder, &mut RebuildStats::default())
}

/// Build with current-run measurements retained even when publication fails.
///
/// The caller owns `stats`, so it can still show timings after a failed run.
pub fn build_with_stats(
    config: &Config,
    embedder: &mut dyn Embedder,
    stats: &mut RebuildStats,
) -> Result<BuildResult, String> {
    *stats = RebuildStats::default();
    let result = run_build(config, embedder, stats);
    if let Err(error) = &result {
        println!("{}", t!(msg::INDEXING_INDEX_FAILED, error = error.as_str()));
    }
    result
}

/// Refresh a current SQLite snapshot from its recorded sources without discovery.
///
/// This is the `rebuild` command. It never adds a skill. It uses the same lock, working file
/// and publication steps as `build`.
pub fn reembed_existing(
    config: &Config,
    embedder: &mut dyn Embedder,
    stats: &mut RebuildStats,
) -> Result<(), String> {
    *stats = RebuildStats::default();
    let data = config.index_path();
    let state = publication::state_dir(&data);
    let (_lock, logger) = start_write(&state, embedder, config.log.as_deref())?;
    finish_reembedding(config, &data, embedder, &logger, stats)
}

/// Run the rebuild between the log markers `BUILD START` and the outcome marker.
fn finish_reembedding(
    config: &Config,
    data: &Path,
    embedder: &mut dyn Embedder,
    logger: &Logger,
    stats: &mut RebuildStats,
) -> Result<(), String> {
    logger.write("INFO", None, "BUILD START")?;
    finish_build(
        logger,
        reembed_locked(config, data, embedder, logger, stats),
    )
    .map(|_| ())
}

/// The rebuild work itself. The caller holds the lock.
///
/// The old database is read and closed before anything is published. The stored vectors of
/// reusable skills are copied into the new file as raw bytes, so they are not decoded again.
pub(crate) fn reembed_locked(
    config: &Config,
    path: &Path,
    embedder: &mut dyn Embedder,
    logger: &Logger,
    stats: &mut RebuildStats,
) -> Result<BuildResult, String> {
    let (connection, prior, records) =
        database::read_for_rebuild(path).map_err(|error| database::build_remedy(path, &error))?;
    let prior_ids = database::read_skill_ids(&connection, path)
        .map_err(|error| database::build_remedy(path, &error))?;
    let roots = database::saved_roots(&connection, path)?;
    let mut refresh = refresh_recorded(
        records,
        prior.embedding_parameters == config.identity(),
        logger,
    )?;
    let reused = refresh.read_reused_vectors(&connection, path, &prior_ids)?;
    drop(connection);
    stats.reused = reused.len();
    let result = embed_records(
        &mut refresh.records,
        &refresh.pending,
        &reused,
        embedder,
        logger,
        stats,
    );
    let display_roots = if roots.is_empty() {
        std::iter::once(config.skills.root.clone())
            .chain(config.extra_roots.clone())
            .collect()
    } else {
        roots.clone()
    };
    report_skills(config, &display_roots, &refresh.records, stats);
    result?;
    if refresh.pending.is_empty() {
        embedder.ensure_available()?;
    }
    println!(
        "{}",
        t!(
            msg::INDEXING_INDEX_EMBEDDING_PROGRESS,
            done = refresh.records.len(),
            total = refresh.records.len()
        )
    );
    let scopes = scope_summary(&refresh.records);
    let nested = refresh
        .records
        .iter()
        .filter(|record| record.nested)
        .count();
    let duplicate = refresh
        .records
        .iter()
        .filter(|record| record.duplicate)
        .count();
    let description = choose_description(config, Some(&prior));
    let manifest = publish_snapshot(
        path,
        refresh.records,
        config.identity(),
        description,
        &prior_ids,
        &reused,
        &roots,
    )?;
    let build = BuildResult {
        manifest,
        broken: refresh.removed,
        nested,
        duplicate,
        embedded: refresh.pending.len(),
        scopes,
    };
    Ok(build)
}

/// Records re-read during a rebuild, split by what must happen to each.
#[derive(Default)]
struct RefreshedRecords {
    /// Records that are still valid, with fresh text.
    records: Vec<SkillRecord>,
    /// Positions in `records` that need a new vector.
    pending: Vec<usize>,
    /// Source paths whose stored vector is kept.
    reused: Vec<String>,
    /// Number of recorded skills dropped because their file is gone or no longer valid.
    removed: usize,
}

impl RefreshedRecords {
    /// Load the stored vector bytes of every reused skill from the old database.
    fn read_reused_vectors(
        &self,
        connection: &rusqlite::Connection,
        path: &Path,
        prior_ids: &BTreeMap<String, i64>,
    ) -> Result<BTreeMap<String, Vec<u8>>, String> {
        self.reused
            .iter()
            .map(|file| {
                database::read_vector_bytes(connection, path, prior_ids[file])
                    .map(|bytes| (file.clone(), bytes))
            })
            .collect()
    }
}

/// Re-read every recorded skill and decide for each: drop it, reuse its vector, or embed it.
///
/// A vector is reused only when the model identity is the same and the change key of the new
/// text equals the stored one. If no skill remains, the run fails, so a rebuild cannot publish
/// an empty index.
fn refresh_recorded(
    records: Vec<SkillRecord>,
    same_identity: bool,
    logger: &Logger,
) -> Result<RefreshedRecords, String> {
    let mut refresh = RefreshedRecords::default();
    for record in records {
        let Some((record, same_key)) = refresh_one(record, logger)? else {
            refresh.removed += 1;
            continue;
        };
        if same_key && same_identity {
            refresh.reused.push(record.file.clone());
        } else {
            refresh.pending.push(refresh.records.len());
        }
        refresh.records.push(record);
    }
    if refresh.records.is_empty() {
        return Err(crate::errors::no_valid_rebuild_skills());
    }
    Ok(refresh)
}

/// Re-read one recorded skill. Returns the updated record and whether its change key is the
/// same. Returns `None` and logs a warning when the skill must be removed.
fn refresh_one(
    mut record: SkillRecord,
    logger: &Logger,
) -> Result<Option<(SkillRecord, bool)>, String> {
    let message = match read_recorded_skill(Path::new(&record.file))? {
        Some(SkillCheck::Valid { name, description }) => {
            let embedding_text = preprocess::normalize(&description);
            let same_key = preprocess::change_key(&embedding_text)
                == preprocess::change_key(&record.embedding_text);
            record.name = name;
            record.description = description;
            record.embedding_text = embedding_text;
            return Ok(Some((record, same_key)));
        }
        Some(SkillCheck::Broken(codes)) => crate::errors::rebuild_invalid_source(
            &record.name,
            &record.file,
            &describe_validation(&codes),
        ),
        None => crate::errors::rebuild_missing_source(&record.name, &record.file),
    };
    println!("{message}");
    logger.write("WARN", None, &message)?;
    Ok(None)
}

/// The `Scopes:` summary of the records, or `None` when all of them are global.
fn scope_summary(records: &[SkillRecord]) -> Option<String> {
    let mut counts = BTreeMap::from([(None, 0)]);
    for record in records {
        *counts.entry(record.agent.as_deref()).or_default() += 1;
    }
    (counts.len() > 1).then(|| {
        counts
            .into_iter()
            .map(|(agent, count)| scope_entry(agent, count))
            .collect::<Vec<_>>()
            .join(", ")
    })
}

/// One `scope: count` item of the summary.
fn scope_entry(agent: Option<&str>, count: usize) -> String {
    let scope = agent.map_or_else(|| t!(msg::INDEXING_INDEX_SCOPE_GLOBAL), str::to_owned);
    t!(
        msg::INDEXING_INDEX_SCOPE_ENTRY,
        scope = scope,
        count = count
    )
}

/// Take the lock, run the build, and always write the outcome to the log.
///
/// The lock guard `_lock` lives until this function ends, so it is held for the whole build.
/// Rust releases it automatically when the guard goes out of scope, even after an error.
fn run_build(
    config: &Config,
    embedder: &mut dyn Embedder,
    stats: &mut RebuildStats,
) -> Result<BuildResult, String> {
    let data = config.index_path();
    let state = publication::state_dir(&data);
    let (_lock, logger) = start_write(&state, embedder, config.log.as_deref())?;
    debug("acquired publication lock");
    logger.write("INFO", None, "BUILD START")?;
    let result = build_locked(config, embedder, &data, &logger, stats);
    finish_build(&logger, result)
}

/// Steps every writing command does first: take the lock, prepare the model, clear junk.
///
/// The order matters. The lock comes first, because the cleanup deletes files that a running
/// build would still need. When another build holds the lock, a warning goes to the log and the
/// command stops without changing anything.
fn start_write(
    state: &Path,
    embedder: &mut dyn Embedder,
    log: Option<&Path>,
) -> Result<(publication::IndexLock, Logger), String> {
    let logger = Logger::selected(log);
    let lock = publication::IndexLock::try_acquire(state).map_err(|error| {
        if let publication::LockError::Busy(message) = &error {
            logger.write_lock_warning(message);
        }
        error.to_string()
    })?;
    embedder.start(&logger)?;
    publication::clean_working_dirs(state)?;
    Ok((lock, logger))
}

/// Write the build outcome to the log and return the result unchanged.
fn finish_build(
    logger: &Logger,
    result: Result<BuildResult, String>,
) -> Result<BuildResult, String> {
    match result {
        Ok(build) => {
            println!(
                "{}",
                t!(
                    msg::INDEXING_INDEX_DONE,
                    indexed = build.manifest.skill_count,
                    broken = build.broken,
                    nested = build.nested,
                    duplicate = build.duplicate
                )
            );
            if let Some(scopes) = &build.scopes {
                println!(
                    "{}",
                    t!(msg::INDEXING_INDEX_SCOPES, scopes = scopes.as_str())
                );
            }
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
        t!(
            msg::INDEXING_INDEX_COMPLETION_WARNING,
            path = log.display(),
            error = error.as_str()
        )
    })
}

/// The build work itself. The caller holds the lock.
pub(crate) fn build_locked(
    config: &Config,
    embedder: &mut dyn Embedder,
    data: &Path,
    logger: &Logger,
    stats: &mut RebuildStats,
) -> Result<BuildResult, String> {
    let old = snapshot_for_build(data, logger)?;
    let prior_ids = if old.is_some() {
        database::skill_ids(data)?
    } else {
        BTreeMap::new()
    };
    let discovery = discover_skills(config, logger)?;
    let identity = config.identity();
    // Old vectors are valid only if the model, vector size and text rules are the same.
    let reusable = old
        .as_ref()
        .filter(|(manifest, _)| manifest.embedding_parameters == identity);
    let (mut records, pending) = collect_records(&discovery.skills, &config.skills.root, reusable);
    stats.reused = records.len() - pending.len();
    let reused = BTreeMap::new();
    let result = embed_records(&mut records, &pending, &reused, embedder, logger, stats);
    report_skills(config, &config.roots(), &records, stats);
    result?;
    if pending.is_empty() {
        // A copied index may have reusable vectors even when its cache is absent.
        embedder.ensure_available()?;
    }
    println!(
        "{}",
        t!(
            msg::INDEXING_INDEX_EMBEDDING_PROGRESS,
            done = records.len(),
            total = discovery.skills.len()
        )
    );
    let description = choose_description(config, old.as_ref().map(|(manifest, _)| manifest));
    let scopes = scope_summary(&records);
    let manifest = publish_snapshot(
        data,
        records,
        identity,
        description,
        &prior_ids,
        &reused,
        &config.roots(),
    )?;
    Ok(build_result(&discovery, manifest, pending.len(), scopes))
}

/// The description to publish: the invocation's, else the previous one, else the default for a
/// first build.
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
fn build_result(
    discovery: &Discovery,
    manifest: Manifest,
    embedded: usize,
    scopes: Option<String>,
) -> BuildResult {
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
        scopes,
    }
}

/// Run discovery, log every warning, and fail when there is no valid skill to index.
fn discover_skills(config: &Config, logger: &Logger) -> Result<Discovery, String> {
    let discovery = crate::indexing::discovery::combined(config, true)?;
    for warning in &discovery.warnings {
        logger.write("WARN", Some(&warning.file), &warning.message)?;
    }
    debug(&format!(
        "discovery found {} valid and {} broken skills",
        discovery.skills.len(),
        discovery.broken.len()
    ));
    println!(
        "{}",
        t!(
            msg::INDEXING_INDEX_DISCOVERY_FOUND,
            count = discovery.skills.len()
        )
    );
    if discovery.skills.is_empty() && !logger.enabled() {
        return Err(t!(
            msg::SETTINGS_NO_SKILLS,
            root = config.skills.root.display()
        ));
    }
    if discovery.skills.is_empty() {
        return Err(t!(
            msg::INDEXING_INDEX_NO_VALID_SKILLS,
            root = config.skills.root.display(),
            log = logger.path().display()
        ));
    }
    Ok(discovery)
}

/// Embed the pending rows and validate that all records can be published together.
fn embed_records(
    records: &mut [SkillRecord],
    pending: &[usize],
    reused: &BTreeMap<String, Vec<u8>>,
    embedder: &mut dyn Embedder,
    logger: &Logger,
    stats: &mut RebuildStats,
) -> Result<(), String> {
    let failures = embed_pending(records, pending, embedder, stats);
    let failures = validate_embedded(records, reused, failures);
    record_vector_stats(stats, records, &failures);
    if !failures.is_empty() {
        return Err(embedding_failure(logger, &failures, records.len())?);
    }
    debug(&format!("validated {} vectors", records.len()));
    Ok(())
}

/// Build one record per skill and identify which rows need new vectors.
///
/// `previous` is the old index. A record reuses an old vector when the change key matches.
fn collect_records(
    skills: &[DiscoveredSkill],
    root: &Path,
    previous: Option<&Snapshot>,
) -> (Vec<SkillRecord>, Vec<usize>) {
    let mut records: Vec<_> = skills
        .iter()
        .map(|skill| SkillRecord {
            name: skill.name.clone(),
            description: skill.description.clone(),
            embedding_text: preprocess::normalize(&skill.description),
            file: absolute_slashes(root, &skill.file),
            embedding: Vec::new(),
            nested: skill.nested,
            duplicate: skill.duplicate,
            agent: skill.agent.clone(),
        })
        .collect();
    let vectors = reusable_vectors(previous, &records);
    let mut pending = Vec::new();
    for (index, record) in records.iter_mut().enumerate() {
        match vectors.get(record) {
            Some(embedding) => record.embedding = embedding.to_vec(),
            None => pending.push(index),
        }
    }
    (records, pending)
}

/// Old records whose vectors may be reused, looked up in two ways.
#[derive(Default)]
struct ReusableVectors<'a> {
    /// Old records whose source path is still wanted, by path.
    existing: HashMap<&'a str, &'a SkillRecord>,
    /// Old records whose path is gone, by change key. A skill that moved keeps its vector.
    removed: HashMap<String, &'a SkillRecord>,
}

impl ReusableVectors<'_> {
    /// The reusable vector for a current record, if its text has the same change key.
    fn get(&self, current: &SkillRecord) -> Option<&[f32]> {
        let key = preprocess::change_key(&current.embedding_text);
        let record = match self.existing.get(current.file.as_str()) {
            Some(old) => (preprocess::change_key(&old.embedding_text) == key).then_some(*old),
            None => self.removed.get(&key).copied(),
        };
        record.map(|record| record.embedding.as_slice())
    }
}

/// Match vectors by source path first, then by prepared content for a moved source.
fn reusable_vectors<'a>(
    previous: Option<&'a Snapshot>,
    records: &[SkillRecord],
) -> ReusableVectors<'a> {
    let mut vectors = ReusableVectors::default();
    let Some((_, previous)) = previous else {
        return vectors;
    };
    let current: std::collections::HashSet<_> =
        records.iter().map(|record| record.file.as_str()).collect();
    for record in previous {
        if current.contains(record.file.as_str()) {
            vectors.existing.insert(&record.file, record);
        } else {
            vectors
                .removed
                .insert(preprocess::change_key(&record.embedding_text), record);
        }
    }
    vectors
}

/// Record the length of the first valid vector, if there is one.
fn record_vector_stats(
    stats: &mut RebuildStats,
    records: &[SkillRecord],
    failures: &[(String, String)],
) {
    stats.vector_length = records
        .iter()
        .find(|record| !failures.iter().any(|(path, _)| path == &record.file))
        .map(|record| {
            if record.embedding.is_empty() {
                DIMENSIONS
            } else {
                record.embedding.len()
            }
        });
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
    let reason = reason.trim_end_matches('.');
    if !logger.enabled() {
        return Ok(t!(
            msg::SETTINGS_EMBED_FAILED,
            failed = failures.len(),
            total = total,
            path = path.as_str(),
            reason = reason
        ));
    }
    Ok(t!(
        msg::INDEXING_INDEX_EMBEDDING_FAILURES,
        failed = failures.len(),
        total = total,
        path = path.as_str(),
        reason = reason,
        log = logger.path().display()
    ))
}

fn timed_batch(
    embedder: &mut dyn Embedder,
    texts: &[String],
    stats: &mut RebuildStats,
    chunk: &[usize],
    records: &[SkillRecord],
) -> Vec<Result<Vec<f32>, String>> {
    let started = Instant::now();
    let init = embedder.prepare_batch();
    let encoding = Instant::now();
    let responses = match init {
        Ok(()) => embedder.embed_batch(texts),
        Err(error) => vec![Err(error); texts.len()],
    };
    let seconds = encoding.elapsed().as_secs_f64() / texts.len() as f64;
    stats.record_batch(started.elapsed(), texts.len());
    for i in chunk {
        stats.seconds.insert(records[*i].file.clone(), seconds);
    }
    responses
}
/// Embed the records that need it, in batches, and collect `(path, error)` for each failure.
///
/// Failures are collected so the log lists every failed skill.
fn embed_pending(
    records: &mut [SkillRecord],
    pending: &[usize],
    embedder: &mut dyn Embedder,
    stats: &mut RebuildStats,
) -> Vec<(String, String)> {
    let mut failures = Vec::new();
    for chunk in pending.chunks(BATCH_SIZE) {
        let texts: Vec<_> = chunk
            .iter()
            .map(|index| records[*index].embedding_text.clone())
            .collect();
        let responses = timed_batch(embedder, &texts, stats, chunk, records);
        if responses.len() != chunk.len() {
            failures.extend(chunk.iter().map(|index| {
                (
                    records[*index].file.clone(),
                    t!(msg::INDEXING_INDEX_WRONG_VECTOR_COUNT),
                )
            }));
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

/// Check every new vector: it must have the expected length and only finite numbers.
///
/// A bad vector would give wrong search results without any error later, so it fails the
/// build here. Reused vectors were checked when they were first stored.
fn validate_embedded(
    records: &[SkillRecord],
    reused: &BTreeMap<String, Vec<u8>>,
    mut failures: Vec<(String, String)>,
) -> Vec<(String, String)> {
    for record in records {
        if reused.contains_key(&record.file)
            || failures.iter().any(|(path, _)| path == &record.file)
        {
            continue;
        }
        if record.embedding.len() != DIMENSIONS
            || record.embedding.iter().any(|value| !value.is_finite())
        {
            failures.push((
                record.file.clone(),
                t!(msg::INDEXING_INDEX_BAD_VECTOR, dimensions = DIMENSIONS),
            ));
        }
    }
    failures
}

/// Write the new index to a working file, then swap it into place.
///
/// Building in a separate file means readers never see a half-written index. Records are
/// sorted by path, so the same skills always give the same file order.
fn publish_snapshot(
    data: &Path,
    records: Vec<SkillRecord>,
    identity: Value,
    description: Option<String>,
    prior_ids: &BTreeMap<String, i64>,
    reused: &BTreeMap<String, Vec<u8>>,
    roots: &[std::path::PathBuf],
) -> Result<Manifest, String> {
    let mut records = records;
    records.sort_by(|left, right| left.file.cmp(&right.file));
    let manifest = Manifest {
        schema_version: SCHEMA_VERSION,
        embedding_parameters: identity,
        built_at: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
        skill_count: records.len(),
        description,
    };
    let working = publication::working_dir(data)?;
    let staged = working.path().join("index.sqlite");
    database::write_reusing(&staged, &manifest, &records, prior_ids, reused, roots)?;
    // A leftover journal file next to the index could be applied to the new file by SQLite.
    database::check_no_sidecars(data)?;
    publication::publish_file(data, &staged)?;
    debug("published standalone SQLite database");
    Ok(manifest)
}

/// The metadata and all records of one published index.
type Snapshot = (Manifest, Vec<SkillRecord>);

/// Read and validate the exact selected SQLite snapshot, if one exists.
pub fn read_snapshot(path: &Path) -> Result<Option<Snapshot>, String> {
    if !database::index_exists(path)? {
        return Ok(None);
    }
    database::read(path).map(Some)
}

/// Read the selected index without making its model a condition of inspection.
///
/// Inspection commands such as `stats` work even when the model is not downloaded.
pub fn read_selected(config: &Config) -> Result<Option<Snapshot>, String> {
    read_snapshot(&config.index_path())
}

/// The old index to reuse vectors from. A damaged old index is logged and ignored, because a
/// build can replace it. A file that cannot be accessed is still an error.
fn snapshot_for_build(path: &Path, logger: &Logger) -> Result<Option<Snapshot>, String> {
    let snapshot = load_for_build(path)?;
    match snapshot {
        BuildInput::Missing => Ok(None),
        BuildInput::Invalid(reason) => {
            logger.write(
                "WARN",
                None,
                &t!(msg::INDEXING_INDEX_INVALID_SNAPSHOT, reason = reason),
            )?;
            Ok(None)
        }
        BuildInput::Ready(snapshot) => Ok(Some(snapshot)),
    }
}

/// What a build finds at the index path.
enum BuildInput {
    /// No index file exists.
    Missing,
    /// The file exists but cannot be read as an index; the text says why.
    Invalid(String),
    /// A valid index.
    Ready(Snapshot),
}

/// Distinguish corrupt contents from a file that cannot safely be accessed or replaced.
fn load_for_build(path: &Path) -> Result<BuildInput, String> {
    database::check_no_sidecars(path)?;
    if !database::index_exists(path)? {
        return Ok(BuildInput::Missing);
    }
    database::check_readable_file(path)?;
    Ok(match database::read(path) {
        Ok(snapshot) => BuildInput::Ready(snapshot),
        Err(error) => BuildInput::Invalid(error),
    })
}

/// The stored form of a source path: absolute, with `/` on every system.
fn absolute_slashes(root: &Path, relative: &str) -> String {
    root.join(relative).to_string_lossy().replace('\\', "/")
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
    /// Prepared description of the source skill.
    pub embedding_text: String,
}

/// Preview what an incremental build would add, update and remove, without embedding, locks,
/// writes or model access. `planned` lists skills that do not exist in the root yet.
pub fn preview(
    config: &Config,
    planned: &[PlannedSkill],
) -> Result<crate::migrate::plan::IndexPlan, String> {
    let discovery = crate::indexing::discovery::combined(config, false)?;
    let wanted = wanted_skills(&config.skills.root, &discovery.skills, planned);
    Ok(preview_wanted(&config.index_path(), &wanted))
}

/// Preview migration into a destination that will only exist after the moves start.
pub(crate) fn preview_new_root(
    root: &Path,
    path: &Path,
    planned: &[PlannedSkill],
) -> crate::migrate::plan::IndexPlan {
    let wanted = wanted_skills(root, &[], planned);
    preview_wanted(path, &wanted)
}

/// Compare the skills a build would hold with the index on disk. Read-only.
fn preview_wanted(
    path: &Path,
    wanted: &BTreeMap<String, WantedSkill>,
) -> crate::migrate::plan::IndexPlan {
    let input = migrate_build_input(path);
    let mut plan = index_availability(path, &input);
    match input {
        BuildInput::Missing => {
            plan.index_missing = !wanted.is_empty();
            if wanted.is_empty() {
                plan.reason = Some(crate::migrate::plan::IndexReason::NoIndexOrSkills);
            }
            mark_all_added(&mut plan, wanted);
        }
        BuildInput::Invalid(_) => mark_all_added(&mut plan, wanted),
        BuildInput::Ready((_, records)) => apply_stored(&mut plan, wanted, records),
    }
    plan.action = plan_action(&plan);
    plan
}

/// Inspect the selected file when migration has no closing build to preview.
pub(crate) fn inspect_for_migrate(path: &Path) -> crate::migrate::plan::IndexPlan {
    let input = migrate_build_input(path);
    index_availability(path, &input)
}

/// Like `load_for_build`, but an unreadable file becomes `Invalid`, because a preview must not
/// fail on it.
fn migrate_build_input(path: &Path) -> BuildInput {
    load_for_build(path).unwrap_or_else(BuildInput::Invalid)
}

/// The part of a preview that depends only on the file: missing, damaged, or from another model.
fn index_availability(path: &Path, input: &BuildInput) -> crate::migrate::plan::IndexPlan {
    use crate::migrate::plan::{IndexPlan, IndexReason};
    match input {
        BuildInput::Missing => IndexPlan {
            reason: Some(IndexReason::missing(path)),
            ..Default::default()
        },
        BuildInput::Invalid(reason) => IndexPlan {
            reason: Some(IndexReason::Other(reason.clone())),
            ..Default::default()
        },
        BuildInput::Ready((manifest, _)) => {
            let rebuild_first = manifest.embedding_parameters != crate::encoder::identity();
            IndexPlan {
                model: manifest.embedding_parameters["model"]
                    .as_str()
                    .map(str::to_owned),
                rebuild_first,
                reason: rebuild_first.then_some(IndexReason::DifferentEncoder),
                ..Default::default()
            }
        }
    }
}

/// With no usable index, every wanted skill counts as an addition.
fn mark_all_added(
    plan: &mut crate::migrate::plan::IndexPlan,
    wanted: &BTreeMap<String, WantedSkill>,
) {
    plan.add = wanted.values().map(WantedSkill::entry).collect();
    sort_entries(&mut plan.add);
}

/// Compare the wanted skills with a readable snapshot.
fn apply_stored(
    plan: &mut crate::migrate::plan::IndexPlan,
    wanted: &BTreeMap<String, WantedSkill>,
    records: Vec<SkillRecord>,
) {
    let same_identity = !plan.rebuild_first;
    let stored = records
        .into_iter()
        .map(|record| {
            (
                record.file,
                StoredSkill {
                    name: record.name,
                    agent: record.agent,
                    embedding_text: record.embedding_text,
                },
            )
        })
        .collect();
    diff_index(plan, wanted, &stored, same_identity);
}

/// The closing build is needed when the preview identified work to do.
fn plan_action(plan: &crate::migrate::plan::IndexPlan) -> crate::migrate::plan::IndexAction {
    if has_changes(plan) {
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
    embedding_text: String,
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

/// The skills the closing build would hold: those found on disk, plus the planned ones.
/// A planned skill replaces a found one with the same path.
fn wanted_skills(
    root: &Path,
    discovered: &[DiscoveredSkill],
    planned: &[PlannedSkill],
) -> BTreeMap<String, WantedSkill> {
    let mut wanted = BTreeMap::new();
    for skill in discovered {
        let file = absolute_slashes(root, &skill.file);
        wanted.insert(
            file.clone(),
            WantedSkill {
                name: skill.name.clone(),
                agent: skill.agent.clone(),
                file,
                embedding_text: preprocess::normalize(&skill.description),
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
                embedding_text: skill.embedding_text.clone(),
            },
        );
    }
    wanted
}

/// The facts about an indexed skill that a preview compares.
struct StoredSkill {
    name: String,
    agent: Option<String>,
    embedding_text: String,
}

/// Fill the plan's add, update and remove lists, each sorted so the output is stable.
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

/// Whether a stored skill must be rewritten: the model identity or prepared description changed.
fn needs_update(old: &StoredSkill, skill: &WantedSkill, same_model: bool) -> bool {
    !same_model
        || preprocess::change_key(&old.embedding_text)
            != preprocess::change_key(&skill.embedding_text)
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

/// Prepare an explicit move source's description using current discovery rules.
pub(crate) fn planned_embedding_text(path: &Path) -> Option<String> {
    let Some(SkillCheck::Valid { description, .. }) = read_recorded_skill(path).ok()? else {
        return None;
    };
    Some(preprocess::normalize(&description))
}

fn report_skills(
    config: &Config,
    roots: &[std::path::PathBuf],
    records: &[SkillRecord],
    stats: &RebuildStats,
) {
    if !config.verbose {
        return;
    }
    for (i, root) in roots.iter().enumerate() {
        println!(
            "{}",
            t!(
                msg::SETTINGS_REPOSITORY,
                path = root.to_string_lossy().replace('\\', "/")
            )
        );
        for record in records
            .iter()
            .filter(|r| database::owner(roots, &r.file) == i)
        {
            let folder = Path::new(&record.file).parent().unwrap_or(root);
            let relative = relative_folder(folder, root);
            let seconds = stats.seconds.get(&record.file).copied().unwrap_or_default();
            println!("{relative}\t{seconds:.6} s");
        }
    }
}
fn relative_folder(folder: &Path, root: &Path) -> String {
    for (n, ancestor) in root.ancestors().enumerate() {
        if let Ok(tail) = folder.strip_prefix(ancestor) {
            let path = Path::new(&"../".repeat(n)).join(tail);
            return path.to_string_lossy().replace('\\', "/");
        }
    }
    folder.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use std::fs;

    const SAMPLE_TEXT: &str = "review rust code";
    use super::*;
    use crate::indexing::config::Overrides;
    use tempfile::TempDir;

    #[derive(Default)]
    struct FakeEmbedder(Vec<String>);

    impl Embedder for FakeEmbedder {
        fn embed(&mut self, text: &str) -> Result<Vec<f32>, String> {
            self.0.push(text.to_owned());
            Ok(vec![1.0; DIMENSIONS])
        }
    }

    fn config_at(root: &Path) -> Config {
        Config::load(&root.join("finder.exe"), None, &Overrides::default()).unwrap()
    }

    fn with_records(records: Vec<SkillRecord>) -> Snapshot {
        (
            Manifest {
                schema_version: SCHEMA_VERSION,
                embedding_parameters: crate::encoder::identity(),
                built_at: "2026-01-01T00:00:00Z".into(),
                skill_count: records.len(),
                description: None,
            },
            records,
        )
    }

    #[test]
    fn build_replaces_corrupt_contents_but_preserves_them_on_failure() {
        let root = TempDir::new().unwrap();
        let config = config_at(root.path());
        let path = config.index_path();
        let damaged = b"damaged SQLite index";
        fs::write(&path, damaged).unwrap();
        let mut embedder = FakeEmbedder::default();
        assert!(build(&config, &mut embedder).is_err());
        assert_eq!(fs::read(&path).unwrap(), damaged);
        write_skill(root.path(), "alpha", "alpha");
        let result = build(&config, &mut embedder).unwrap();
        assert_eq!(result.embedded, 1);
        assert_eq!(read_snapshot(&path).unwrap().unwrap().1[0].name, "alpha");
    }

    #[test]
    fn build_recomputes_unchanged_sources_after_identity_change() {
        let root = TempDir::new().unwrap();
        let config = config_at(root.path());
        write_skill(root.path(), "alpha", "alpha");
        let mut embedder = FakeEmbedder::default();
        assert_eq!(build(&config, &mut embedder).unwrap().embedded, 1);
        assert_eq!(build(&config, &mut embedder).unwrap().embedded, 0);
        let path = config.index_path();
        let conn = rusqlite::Connection::open(&path).unwrap();
        let mut identity = config.identity();
        identity["model"] = serde_json::json!("different-encoder");
        conn.execute(
            "UPDATE metadata SET value=?1 WHERE key='embedding_parameters'",
            [identity.to_string()],
        )
        .unwrap();
        drop(conn);
        let result = build(&config, &mut embedder).unwrap();
        assert_eq!(result.embedded, 1);
        assert_eq!(result.manifest.embedding_parameters, config.identity());
    }

    #[test]
    fn build_reuses_content_moved_to_an_agent_scope() {
        let root = TempDir::new().unwrap();
        let config = config_at(root.path());
        write_skill(root.path(), "alpha", "alpha");
        let mut embedder = FakeEmbedder::default();
        assert_eq!(build(&config, &mut embedder).unwrap().embedded, 1);
        let scope = root.path().join(".claude");
        fs::create_dir(&scope).unwrap();
        fs::rename(root.path().join("alpha"), scope.join("alpha")).unwrap();
        let result = build(&config, &mut embedder).unwrap();
        assert_eq!(result.embedded, 0);
        let (_, records) = read_snapshot(&config.index_path()).unwrap().unwrap();
        assert_eq!(records[0].agent.as_deref(), Some("claude"));
    }

    #[test]
    fn build_preserves_a_destination_with_a_sqlite_sidecar() {
        let root = TempDir::new().unwrap();
        let config = config_at(root.path());
        write_skill(root.path(), "alpha", "alpha");
        let path = config.index_path();
        let mut embedder = FakeEmbedder::default();
        build(&config, &mut embedder).unwrap();
        let snapshot = fs::read(&path).unwrap();
        let mut journal = path.as_os_str().to_owned();
        journal.push("-journal");
        fs::write(&journal, b"working SQLite journal").unwrap();

        let error = build(&config, &mut embedder).unwrap_err();
        assert!(error.contains("sidecar"), "{error}");
        assert_eq!(fs::read(path).unwrap(), snapshot);
        assert_eq!(fs::read(journal).unwrap(), b"working SQLite journal");
    }

    #[test]
    fn migration_preview_distinguishes_missing_and_corrupt_index() {
        let root = TempDir::new().unwrap();
        let config = config_at(root.path());
        write_skill(root.path(), "alpha", "alpha");
        let path = config.index_path();
        let absent = preview(&config, &[]).unwrap();
        assert!(absent.index_missing);
        assert_eq!(
            absent.action,
            crate::migrate::plan::IndexAction::IncrementalBuild
        );
        assert!(!path.exists());

        fs::write(&path, b"corrupt index").unwrap();
        let corrupt = preview(&config, &[]).unwrap();
        assert!(!corrupt.index_missing);
        assert_eq!(corrupt.action, absent.action);
        assert_eq!(corrupt.add, absent.add);
        assert_eq!(fs::read(path).unwrap(), b"corrupt index");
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

    #[test]
    fn vector_statistics_use_the_first_valid_length() {
        let records = vec![
            vector_record("a", Vec::new()),
            vector_record("b", vec![1.0, 2.0]),
        ];
        let failures = vec![("a".to_string(), "boom".to_string())];
        let mut stats = RebuildStats::default();
        record_vector_stats(&mut stats, &records, &failures);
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

    fn wanted_entry(name: &str, agent: Option<&str>, text: &str) -> WantedSkill {
        WantedSkill {
            name: name.into(),
            agent: agent.map(str::to_string),
            file: format!("/root/{name}/SKILL.md"),
            embedding_text: text.into(),
        }
    }

    fn stored_entry(name: &str, agent: Option<&str>, text: &str) -> StoredSkill {
        StoredSkill {
            name: name.into(),
            agent: agent.map(str::to_string),
            embedding_text: text.into(),
        }
    }

    #[test]
    fn a_stored_skill_needs_an_update_when_the_encoder_or_change_key_changes() {
        let skill = wanted_entry("alpha", None, SAMPLE_TEXT);
        let same = stored_entry("alpha", None, SAMPLE_TEXT);
        assert!(!needs_update(&same, &skill, true));
        assert!(needs_update(&same, &skill, false));
        let changed = stored_entry("alpha", None, "audit rust code");
        assert!(needs_update(&changed, &skill, true));
    }

    #[test]
    fn wanted_skills_are_sorted_into_additions_updates_and_unchanged() {
        let mut plan = crate::migrate::plan::IndexPlan::default();
        let wanted = BTreeMap::from([
            (
                "/root/alpha/SKILL.md".to_string(),
                wanted_entry("alpha", None, SAMPLE_TEXT),
            ),
            (
                "/root/beta/SKILL.md".to_string(),
                wanted_entry("beta", None, SAMPLE_TEXT),
            ),
            (
                "/root/gamma/SKILL.md".to_string(),
                wanted_entry("gamma", None, SAMPLE_TEXT),
            ),
        ]);
        let stored = BTreeMap::from([
            (
                "/root/beta/SKILL.md".to_string(),
                stored_entry("beta", None, "audit rust code"),
            ),
            (
                "/root/gamma/SKILL.md".to_string(),
                stored_entry("gamma", None, SAMPLE_TEXT),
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
            wanted_entry("alpha", None, SAMPLE_TEXT),
        )]);
        let stored = BTreeMap::from([
            (
                "/root/alpha/SKILL.md".to_string(),
                stored_entry("alpha", None, SAMPLE_TEXT),
            ),
            (
                "/root/old/SKILL.md".to_string(),
                stored_entry("old", Some("codex"), SAMPLE_TEXT),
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
        let built = finish_build(&logger, Ok(build_result(&discovery, manifest, 2, None))).unwrap();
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
}
