//! Human-facing index build and inspection operations.
//!
//! These are the functions behind the `build`, `rebuild` and `stats` commands. They connect
//! the settings to the index code in the `indexing` module and print progress and reports for
//! a person. The real work (discovery, embedding, publishing) is not done here. The model is
//! loaded lazily, so a command that needs no vectors (such as `stats`) never touches it.
//! Every printed text comes from the message catalogue.

use crate::i18n::{msg, t};
use crate::{
    indexing::{
        config::{Config, Overrides},
        embed::{self, Embedder},
        index,
        logging::{self, Logger},
        publication,
        summary::RebuildStats,
    },
    settings::Resolved,
};
use chrono::{DateTime, Utc};
use std::path::{Path, PathBuf};

/// Discover skills and incrementally build the selected index.
///
/// Uses already-resolved locations and caller-supplied build overrides; only a
/// successful complete publication replaces the selected database.
pub fn build(resolved: &Resolved, overrides: &Overrides, summary: bool) -> Result<i32, String> {
    let config = Config::from_settings(resolved, overrides)?;
    println!(
        "{}",
        t!(msg::MAINTENANCE_USING_MODEL, model = crate::granite::MODEL)
    );
    print_index_location(&config)?;
    let data = config.index_path();
    if config.inferred_root {
        println!(
            "{}",
            t!(
                msg::MAINTENANCE_INFERRED_ROOT,
                path = config.skills.root.display()
            )
        );
    }
    let mut embedder = LazyEmbedder::new(&data);
    logging::debug("starting build");
    let mut stats = RebuildStats::default();
    let result = index::build_with_stats(&config, &mut embedder, &mut stats);
    if summary {
        print!("{}", stats.render());
    }
    Ok(i32::from(result.is_err()))
}

/// Refresh the selected current index from its recorded source files.
///
/// It embeds the recorded skills again with the current model. It does not discover new
/// skills; that is the job of [`build`].
pub fn rebuild(
    resolved: &Resolved,
    description: Option<&str>,
    summary: bool,
) -> Result<i32, String> {
    let config = Config::for_rebuild(resolved, description);
    println!(
        "{}",
        t!(msg::MAINTENANCE_USING_MODEL, model = crate::granite::MODEL)
    );
    print_index_location(&config)?;
    let mut embedder = LazyEmbedder::new(&config.index_path());
    let mut stats = RebuildStats::default();
    let result = index::reembed_existing(&config, &mut embedder, &mut stats);
    if let Err(error) = &result {
        println!("{}", t!(msg::MAINTENANCE_FAILED, error = error.as_str()));
    }
    if summary {
        print!("{}", stats.render());
    }
    Ok(i32::from(result.is_err()))
}

/// Report the selected index without loading the model or creating model state.
///
pub fn stats(resolved: &Resolved, agent: Option<&str>) -> Result<i32, String> {
    let config = Config::for_inspection(resolved)?;
    print_index_location(&config)?;
    let data = config.index_path();
    let logger = Logger::new(&publication::state_dir(&data));
    let Some((manifest, records)) = index::read_selected(&config)? else {
        print_missing_index(&data, &logger);
        return Ok(0);
    };
    let configured = crate::config::configured_agents(&resolved.values);
    check_agent_filter(agent, &records, &configured)?;
    let counts = scope_counts(records.iter().map(|r| r.agent.as_deref()), agent);
    let total = selected_total(agent, &counts, manifest.skill_count);
    println!("{}", t!(msg::MAINTENANCE_SKILLS_TOTAL, total = total));
    for (scope, count) in counts {
        println!(
            "{}",
            t!(msg::MAINTENANCE_SCOPE_COUNT, scope = scope, count = count)
        );
    }
    print_manifest_details(&manifest, &logger, &data)?;
    Ok(0)
}

/// Print the report for an index that has not been built.
fn print_missing_index(data: &Path, logger: &Logger) {
    println!("{}", t!(msg::MAINTENANCE_NO_INDEX, path = data.display()));
    println!("{}", t!(msg::MAINTENANCE_WARNINGS, count = 0_i64));
    println!(
        "{}",
        t!(msg::MAINTENANCE_LOG, path = logger.path().display())
    );
}

/// Reject an agent that is neither configured nor holds records, listing the indexed agents.
fn check_agent_filter(
    agent: Option<&str>,
    records: &[index::SkillRecord],
    configured: &[String],
) -> Result<(), String> {
    let Some(agent) = agent else {
        return Ok(());
    };
    let names = scope_counts(records.iter().map(|r| r.agent.as_deref()), None)
        .into_iter()
        .map(|(name, _)| name)
        .filter(|name| name != "global")
        .collect::<Vec<_>>();
    crate::search::check_agent_among(agent, &names, configured)
}

/// The skill total: the sum of the selected scopes, or the manifest count without an agent.
fn selected_total(agent: Option<&str>, counts: &[(String, usize)], skill_count: usize) -> usize {
    if agent.is_some() {
        return counts.iter().map(|(_, count)| *count).sum();
    }
    skill_count
}

/// Print the manifest lines that follow the scope counts.
fn print_manifest_details(
    manifest: &index::Manifest,
    logger: &Logger,
    path: &Path,
) -> Result<(), String> {
    let description = manifest
        .description
        .clone()
        .unwrap_or_else(|| t!(msg::MAINTENANCE_DESCRIPTION_UNSET));
    println!(
        "{}",
        t!(
            msg::MAINTENANCE_DESCRIPTION,
            text = description.replace('\r', "\\r").replace('\n', "\\n")
        )
    );
    println!(
        "{}",
        t!(msg::MAINTENANCE_BUILT, built = manifest.built_at.as_str())
    );
    println!(
        "{}",
        t!(msg::MAINTENANCE_AGE, age = age(&manifest.built_at))
    );
    let model = manifest.embedding_parameters["model"]
        .as_str()
        .unwrap_or_default();
    println!("{}", t!(msg::MAINTENANCE_MODEL, model = model));
    if manifest.embedding_parameters != crate::granite::identity() {
        println!("{}", crate::errors::stats_identity_warning(path));
    }
    println!(
        "{}",
        t!(
            msg::MAINTENANCE_WARNINGS,
            count = logger.completed_warnings()?
        )
    );
    println!(
        "{}",
        t!(msg::MAINTENANCE_LOG, path = logger.path().display())
    );
    Ok(())
}

/// Count records per scope. Global comes first, then agents in name order.
///
/// Without a selection every scope that holds records is listed. With a selection
/// only the global scope and the selected agent are listed, each even when it is empty.
pub fn scope_counts<'a>(
    agents: impl IntoIterator<Item = Option<&'a str>>,
    selected: Option<&str>,
) -> Vec<(String, usize)> {
    let mut global = 0;
    let mut per_agent = std::collections::BTreeMap::<&str, usize>::new();
    for agent in agents {
        match agent {
            None => global += 1,
            Some(name) => *per_agent.entry(name).or_default() += 1,
        }
    }
    let Some(selected) = selected else {
        let first = (global > 0).then(|| ("global".to_owned(), global));
        let rest = per_agent.into_iter().map(|(n, c)| (n.to_owned(), c));
        return first.into_iter().chain(rest).collect();
    };
    let count = per_agent.get(selected).copied().unwrap_or(0);
    vec![("global".to_owned(), global), (selected.to_owned(), count)]
}

/// Prints the index file name and its absolute folder, so the user can see which index a
/// command used (the path may come from several settings).
fn print_index_location(config: &Config) -> Result<(), String> {
    let path = config.index_path();
    let filename = path
        .file_name()
        .ok_or_else(|| t!(msg::MAINTENANCE_NO_FILENAME, path = path.display()))?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let location = std::path::absolute(parent).map_err(|error| {
        t!(
            msg::MAINTENANCE_CANNOT_RESOLVE_LOCATION,
            path = parent.display(),
            error = error.to_string()
        )
    })?;
    println!(
        "{}",
        t!(
            msg::MAINTENANCE_INDEX_FILE,
            name = filename.to_string_lossy().to_string()
        )
    );
    println!(
        "{}",
        t!(msg::MAINTENANCE_INDEX_LOCATION, path = location.display())
    );
    Ok(())
}

/// A human-readable age such as "5 minutes ago", from a stored timestamp.
fn age(timestamp: &str) -> String {
    let (amount, id) = age_unit(elapsed_seconds(timestamp));
    crate::i18n::render(id, &[("amount", crate::i18n::Arg::from(amount))])
}

/// Whole seconds since the timestamp, never negative; unreadable input counts as zero.
fn elapsed_seconds(timestamp: &str) -> i64 {
    DateTime::parse_from_rfc3339(timestamp)
        .map(|built| {
            Utc::now()
                .signed_duration_since(built.with_timezone(&Utc))
                .num_seconds()
                .max(0)
        })
        .unwrap_or(0)
}

/// The largest whole unit (second, minute, hour or day) that fits the elapsed seconds,
/// with its message id.
fn age_unit(elapsed: i64) -> (i64, &'static str) {
    if elapsed < 60 {
        return (elapsed, msg::MAINTENANCE_AGE_SECONDS);
    }
    if elapsed < 3_600 {
        return (elapsed / 60, msg::MAINTENANCE_AGE_MINUTES);
    }
    if elapsed < 86_400 {
        return (elapsed / 3_600, msg::MAINTENANCE_AGE_HOURS);
    }
    (elapsed / 86_400, msg::MAINTENANCE_AGE_DAYS)
}

/// A model holder that loads the model only on first use.
///
/// A build with nothing new to embed should not pay for the download or the load of a large
/// model. The first load result (success or failure) is kept, so a failure is not retried
/// for every batch.
struct LazyEmbedder {
    directory: PathBuf,
    cache: Option<embed::ModelCache>,
    encoder: Option<Result<Box<dyn Embedder>, String>>,
}

impl LazyEmbedder {
    fn new(index: &Path) -> Self {
        let directory = index
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        Self {
            directory: directory.to_path_buf(),
            cache: None,
            encoder: None,
        }
    }

    /// Loads the model on the first call and returns it on later calls.
    fn encoder(&mut self) -> Result<&mut (dyn Embedder + 'static), String> {
        // A failed model acquisition applies to all batches in this invocation.
        let encoder = self.encoder.get_or_insert_with(|| {
            self.cache
                .take()
                .expect("index writes prepare the model cache before embedding")
                .load()
        });
        encoder.as_deref_mut().map_err(|error| error.clone())
    }
}

impl Embedder for LazyEmbedder {
    fn start(&mut self, logger: &Logger) -> Result<(), String> {
        self.cache = Some(embed::prepare(&self.directory, Some(logger))?);
        Ok(())
    }

    fn ensure_available(&mut self) -> Result<(), String> {
        let folder = crate::granite::model_folder(&self.directory);
        if !folder.is_dir() {
            self.encoder()?;
        }
        Ok(())
    }

    fn embed_batch(&mut self, texts: &[String]) -> Vec<Result<Vec<f32>, String>> {
        match self.encoder() {
            Ok(encoder) => encoder.embed_batch(texts),
            Err(error) => texts.iter().map(|_| Err(error.clone())).collect(),
        }
    }

    fn embed(&mut self, text: &str) -> Result<Vec<f32>, String> {
        self.encoder()?.embed(text)
    }
}

#[cfg(test)]
mod refactor_tests {
    use super::*;

    /// A timestamp `seconds` old plus half a second, so the whole-second age is exact.
    fn built_ago(seconds: i64) -> String {
        (Utc::now() - chrono::TimeDelta::milliseconds(seconds * 1000 + 500)).to_rfc3339()
    }

    #[test]
    fn age_of_one_second_uses_the_singular_unit() {
        assert_eq!(age(&built_ago(1)), "1 second ago");
    }

    #[test]
    fn age_of_two_seconds_uses_the_plural_unit() {
        assert_eq!(age(&built_ago(2)), "2 seconds ago");
    }

    #[test]
    fn age_just_below_a_minute_is_still_in_seconds() {
        assert_eq!(age(&built_ago(59)), "59 seconds ago");
    }

    #[test]
    fn age_of_a_minute_switches_to_minutes() {
        assert_eq!(age(&built_ago(60)), "1 minute ago");
    }

    #[test]
    fn age_just_below_an_hour_is_still_in_minutes() {
        assert_eq!(age(&built_ago(3599)), "59 minutes ago");
    }

    #[test]
    fn age_of_an_hour_switches_to_hours() {
        assert_eq!(age(&built_ago(3600)), "1 hour ago");
    }

    #[test]
    fn age_just_below_a_day_is_still_in_hours() {
        assert_eq!(age(&built_ago(86_399)), "23 hours ago");
    }

    #[test]
    fn age_of_a_day_switches_to_days_with_the_singular_unit() {
        assert_eq!(age(&built_ago(86_400)), "1 day ago");
    }

    #[test]
    fn age_of_two_days_uses_the_plural_day_unit() {
        assert_eq!(age(&built_ago(172_800)), "2 days ago");
    }

    #[test]
    fn age_of_a_future_timestamp_is_zero_seconds() {
        let future = (Utc::now() + chrono::TimeDelta::hours(1)).to_rfc3339();
        assert_eq!(age(&future), "0 seconds ago");
    }

    #[test]
    fn age_of_an_unparseable_timestamp_is_zero_seconds() {
        assert_eq!(age("not a timestamp"), "0 seconds ago");
    }
}
