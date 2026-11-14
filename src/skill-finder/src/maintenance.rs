//! Human-facing index build and inspection operations.

use crate::{
    indexing::{
        self,
        config::{Config, Overrides},
        embed::{self, Embedder},
        index,
        logging::{self, Logger},
        publication::{self, IndexLock},
        summary::RebuildStats,
    },
    settings::Resolved,
};
use chrono::{DateTime, Utc};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

const LOCK_TIMEOUT: Duration = Duration::from_secs(30);

/// Incrementally build or fully recompute the selected index.
///
/// Uses already-resolved locations and caller-supplied build overrides; only a
/// successful complete publication replaces the selected database.
pub fn build(
    resolved: &Resolved,
    overrides: &Overrides,
    force: bool,
    summary: bool,
) -> Result<i32, String> {
    let config = Config::from_settings(resolved, overrides)?;
    println!("using: {}", display_model(&config));
    print_index_location(&config)?;
    let data = config.index_path();
    let selected_lock = IndexLock::acquire(&publication::state_dir(&data), LOCK_TIMEOUT)?;
    let _legacy_lock = index::lock_legacy(&config)?;
    if config.inferred_root {
        println!(
            "Using inferred skills root: {}",
            config.skills.root.display()
        );
    }
    let root = config.installation_root.clone();
    let mut embedder = LazyEmbedder::new(&root, &data, config.embedding.clone());
    logging::debug("starting build");
    let mut stats = RebuildStats::default();
    let result =
        index::rebuild_with_lock(&config, force, &mut embedder, &mut stats, &selected_lock);
    if summary {
        let mut settings = config.embedding.clone();
        settings.model = display_model(&config);
        print!("{}", stats.render(&settings, embedder.retry_stats()));
    }
    Ok(i32::from(result.is_err()))
}

/// Report the selected index without loading providers or creating model state.
pub fn stats(resolved: &Resolved) -> Result<i32, String> {
    let config = Config::for_inspection(resolved)?;
    print_index_location(&config)?;
    let data = config.index_path();
    let logger = Logger::new(&publication::state_dir(&data));
    let Some((manifest, _records)) = index::read_selected(&config)? else {
        println!(
            "status: no index found at {}. Build one by running: skill-finder build",
            data.display()
        );
        println!("warnings: 0");
        println!("log: {}", logger.path().display());
        return Ok(0);
    };
    let provider = manifest.embedding_parameters["provider"]
        .as_str()
        .unwrap_or("unknown");
    let identity = manifest.embedding_parameters["model"]
        .as_str()
        .unwrap_or("unknown");
    let model = if provider == "local" {
        indexing::model_selection::display_model(&config.installation_root, identity)
    } else {
        identity.to_owned()
    };
    println!("skills: {}", manifest.skill_count);
    let description = manifest.description.as_deref().unwrap_or("(not set)");
    println!(
        "description: {}",
        description.replace('\r', "\\r").replace('\n', "\\n")
    );
    println!("built: {}", manifest.built_at);
    println!("age: {}", age(&manifest.built_at));
    println!("provider: {provider}");
    println!("model: {model}");
    println!("warnings: {}", logger.completed_warnings()?);
    println!("log: {}", logger.path().display());
    Ok(0)
}

/// List completed models in the one resolved application cache.
pub fn list_models(resolved: &Resolved) -> Result<i32, String> {
    indexing::model_selection::list(&resolved.installation_root)?;
    Ok(0)
}

fn print_index_location(config: &Config) -> Result<(), String> {
    let path = config.index_path();
    let filename = path.file_name().ok_or_else(|| {
        format!(
            "The selected index path {} has no filename. Supply an index file path with --index-path or index.path in skill-finder.toml.",
            path.display()
        )
    })?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let location = std::path::absolute(parent).map_err(|error| {
        format!(
            "Cannot resolve the selected index location {}: {error}. Check that directory and supply a usable path with --index-path or index.path.",
            parent.display()
        )
    })?;
    println!("index file: {}", filename.to_string_lossy());
    println!("index location: {}", location.display());
    Ok(())
}

fn display_model(config: &Config) -> String {
    if config.embedding.provider == "local" {
        indexing::model_selection::display_model(
            &config.installation_root,
            config.embedding.model_name(),
        )
    } else {
        config.embedding.model_name().to_owned()
    }
}

fn age(timestamp: &str) -> String {
    let elapsed = DateTime::parse_from_rfc3339(timestamp)
        .map(|built| {
            Utc::now()
                .signed_duration_since(built.with_timezone(&Utc))
                .num_seconds()
                .max(0)
        })
        .unwrap_or(0);
    let (amount, unit) = if elapsed < 60 {
        (elapsed, "second")
    } else if elapsed < 3_600 {
        (elapsed / 60, "minute")
    } else if elapsed < 86_400 {
        (elapsed / 3_600, "hour")
    } else {
        (elapsed / 86_400, "day")
    };
    format!("{amount} {unit}{} ago", if amount == 1 { "" } else { "s" })
}

struct LazyEmbedder {
    root: PathBuf,
    output: PathBuf,
    settings: indexing::config::EmbeddingConfig,
    inner: Option<Box<dyn Embedder>>,
}

impl LazyEmbedder {
    fn new(root: &Path, output: &Path, settings: indexing::config::EmbeddingConfig) -> Self {
        Self {
            root: root.to_path_buf(),
            output: output.to_path_buf(),
            settings,
            inner: None,
        }
    }
}

impl Embedder for LazyEmbedder {
    fn retry_stats(&self) -> embed::RetryStats {
        self.inner
            .as_ref()
            .map_or_else(embed::RetryStats::default, |provider| {
                provider.retry_stats()
            })
    }

    fn embed_batch(&mut self, texts: &[String]) -> Vec<Result<Vec<f32>, String>> {
        if self.inner.is_none() {
            match embed::create_at(&self.root, &self.output, &self.settings) {
                Ok(provider) => self.inner = Some(provider),
                Err(error) => return texts.iter().map(|_| Err(error.clone())).collect(),
            }
        }
        self.inner
            .as_mut()
            .expect("provider initialized above")
            .embed_batch(texts)
    }

    fn embed(&mut self, text: &str) -> Result<Vec<f32>, String> {
        if self.inner.is_none() {
            self.inner = Some(embed::create_at(&self.root, &self.output, &self.settings)?);
        }
        self.inner
            .as_mut()
            .expect("provider initialized above")
            .embed(text)
    }
}
