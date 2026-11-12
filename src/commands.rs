//! Noninteractive command-line interface for building and inspecting the index.

use std::{
    env,
    path::{Path, PathBuf},
    time::Duration,
};

use chrono::{DateTime, Utc};

use crate::{
    config::{Config, Overrides},
    discovery,
    embed::{self, Embedder},
    index,
    logging::{self, Logger},
    publication::{self, IndexLock},
};

const LOCK_TIMEOUT: Duration = Duration::from_secs(30);
const HELP: &str = "skill-indexer - build and inspect the skill index\n\nUSAGE:\n  skill-indexer rebuild [OPTIONS]\n  skill-indexer validate [OPTIONS]\n  skill-indexer status\n  skill-indexer --model '?' [--skills-root PATH]\n\nOPTIONS:\n  --skills-root PATH       Override the skills repository root\n  --discovery-depth N      Scan N levels; 0 means unlimited\n  --exclude-path GLOB      Exclude a relative path glob (repeatable)\n  --rebuild                Re-embed every valid skill (rebuild only)\n  --summary                Show detailed run statistics (rebuild only)\n  --model SELECTOR         Local cached/Hugging Face model or ONNX path; ? lists cache\n  -h, --help               Show this help\n\nLong options accept unique prefixes (for example --sum).\n";

#[derive(Debug)]
enum Command {
    Rebuild(Overrides, bool, bool),
    Validate(Overrides),
    Status(Overrides),
    Help,
}

/// Parses and runs one command, returning its process exit code.
pub fn run(args: impl IntoIterator<Item = String>) -> i32 {
    match parse(args.into_iter().collect()) {
        Ok(Command::Help) => {
            print!("{HELP}");
            0
        }
        Ok(command) => {
            let result = match command {
                Command::Rebuild(overrides, force, summary) => rebuild(overrides, force, summary),
                Command::Validate(overrides) => validate(overrides),
                Command::Status(overrides) => status(overrides),
                Command::Help => unreachable!(),
            };
            match result {
                Ok(code) => code,
                Err(message) => {
                    println!("Failed: {message}");
                    1
                }
            }
        }
        Err(message) => {
            println!("Failed: {message}\n\n{HELP}");
            2
        }
    }
}

fn parse(args: Vec<String>) -> Result<Command, String> {
    if args.is_empty() {
        return Ok(Command::Help);
    }
    let (args, help) = expand_options(args)?;
    if help {
        return Ok(Command::Help);
    }
    let command = args[0].as_str();
    if command.starts_with('-') {
        return parse_model_listing(&args);
    }
    if command == "status" {
        let mut overrides = Overrides::default();
        let mut index = 1;
        while index < args.len() {
            if args[index] != "--skills-root" {
                return Err(format!(
                    "The status command does not accept {:?}. Run skill-indexer --help to see supported commands.",
                    args[index]
                ));
            }
            overrides.skills_root = Some(PathBuf::from(option_value(
                &args,
                &mut index,
                "--skills-root",
            )?));
            index += 1;
        }
        return Ok(Command::Status(overrides));
    }
    if !matches!(command, "rebuild" | "validate") {
        return Err(format!(
            "Unknown command {command:?}. Run skill-indexer --help to see supported commands."
        ));
    }
    parse_scan_command(command, &args[1..])
}

fn parse_model_listing(args: &[String]) -> Result<Command, String> {
    let mut overrides = Overrides::default();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--skills-root" => {
                overrides.skills_root = Some(PathBuf::from(option_value(
                    args,
                    &mut index,
                    "--skills-root",
                )?));
            }
            "--model" => {
                overrides.model = Some(option_value(args, &mut index, "--model")?.to_owned());
            }
            argument => {
                return Err(format!(
                    "Standalone model listing does not accept {argument:?}. Run skill-indexer --model '?' with an optional --skills-root PATH."
                ));
            }
        }
        index += 1;
    }
    if overrides.model.as_deref() != Some("?") {
        return Err("Standalone --model only supports '?'. To select a model, run skill-indexer rebuild --model SELECTOR --rebuild; to list cached models, run skill-indexer --model '?'.".into());
    }
    // Use the same early read-only path as the existing rebuild listing syntax.
    Ok(Command::Rebuild(overrides, false, false))
}

// Resolve names before command validation; option values must stay literal.
fn expand_options(mut args: Vec<String>) -> Result<(Vec<String>, bool), String> {
    let mut takes_value = false;
    let mut help = false;
    for (position, argument) in args.iter_mut().enumerate() {
        if position == 0 && !argument.starts_with('-') {
            continue;
        }
        if takes_value {
            takes_value = false;
            continue;
        }
        *argument = expand_option(argument)?;
        help |= matches!(argument.as_str(), "-h" | "--help");
        takes_value = matches!(
            argument.as_str(),
            "--skills-root" | "--discovery-depth" | "--exclude-path" | "--model"
        );
    }
    Ok((args, help))
}

fn expand_option(argument: &str) -> Result<String, String> {
    const OPTIONS: [&str; 7] = [
        "--skills-root",
        "--discovery-depth",
        "--exclude-path",
        "--rebuild",
        "--summary",
        "--model",
        "--help",
    ];
    if !argument.starts_with("--") || OPTIONS.contains(&argument) || argument == "--all" {
        return Ok(argument.to_owned());
    }
    let matches: Vec<_> = OPTIONS
        .iter()
        .copied()
        .filter(|option| option.starts_with(argument))
        .collect();
    match matches.as_slice() {
        [option] => Ok((*option).to_owned()),
        [] => Err(format!(
            "Unknown option {argument:?}. Run skill-indexer --help to see supported options."
        )),
        _ => Err(format!(
            "Option {argument:?} is ambiguous: {}. Use a longer unique prefix or the complete option name.",
            matches.join(", ")
        )),
    }
}

fn parse_scan_command(command: &str, args: &[String]) -> Result<Command, String> {
    let mut overrides = Overrides::default();
    let mut force = false;
    let mut summary = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--skills-root" => {
                let value = option_value(args, &mut index, "--skills-root")?;
                overrides.skills_root = Some(PathBuf::from(value));
            }
            "--discovery-depth" => {
                let value = option_value(args, &mut index, "--discovery-depth")?;
                overrides.discovery_depth = Some(value.parse().map_err(|_| {
                    "The --discovery-depth value must be a nonnegative integer. Run skill-indexer --help for usage.".to_owned()
                })?);
            }
            "--exclude-path" => {
                overrides.exclude_paths.push(option_value(args, &mut index, "--exclude-path")?.to_owned());
            }
            "--model" if command == "rebuild" => overrides.model = Some(option_value(args, &mut index, "--model")?.to_owned()),
            "--rebuild" if command == "rebuild" => force = true,
            "--summary" if command == "rebuild" => summary = true,
            "--all" => return Err("The --all flag is not supported. Run skill-indexer rebuild to refresh the configured discovery scope, or skill-indexer rebuild --rebuild to re-embed every skill.".into()),
            flag if flag.starts_with('-') => return Err(format!("Unknown option {flag:?}. Run skill-indexer --help to see supported options.")),
            value => return Err(format!("Unexpected argument {value:?}. Run skill-indexer --help to see supported syntax.")),
        }
        index += 1;
    }
    Ok(if command == "rebuild" {
        Command::Rebuild(overrides, force, summary)
    } else {
        Command::Validate(overrides)
    })
}

fn option_value<'a>(args: &'a [String], index: &mut usize, flag: &str) -> Result<&'a str, String> {
    let value = args.get(*index + 1).filter(|value| !value.starts_with('-'));
    let Some(value) = value else {
        return Err(format!(
            "The {flag} option requires a value. Run skill-indexer --help for usage."
        ));
    };
    *index += 1;
    Ok(value)
}

fn config(overrides: &Overrides) -> Result<Config, String> {
    let binary = env::current_exe().map_err(|error| {
        format!("Cannot determine the running indexer path: {error}. Check executable access and retry the command.")
    })?;
    let config = Config::load(&binary, env::var("SKILLS_ROOT").ok().as_deref(), overrides)?;
    if overrides.model.as_deref() != Some("?") && overrides.model.is_some() {
        println!("using: {}", display_model(&config));
    }
    Ok(config)
}

fn rebuild(overrides: Overrides, force: bool, summary: bool) -> Result<i32, String> {
    let mut config = config(&overrides)?;
    if overrides.model.as_deref() == Some("?") {
        return crate::model_selection::list(&config.skills.root).map(|()| 0);
    }
    // The encoder guard and acquisition must see the same snapshot that is published below.
    let selection_lock = if overrides.model.is_some() {
        let data = config.skills.root.join(".index/data");
        let lock = IndexLock::acquire(&data, LOCK_TIMEOUT)?;
        publication::recover(&data)?;
        Some(lock)
    } else {
        None
    };
    if let Some(selector) = &overrides.model {
        crate::model_selection::select(&mut config, selector, force)?;
    } else {
        println!("using: {}", display_model(&config));
    }
    if config.inferred_root {
        println!(
            "Using inferred skills root: {}",
            config.skills.root.display()
        );
    }
    let root = config.skills.root.clone();
    let mut embedder = LazyEmbedder::new(&root, config.embedding.clone());
    logging::debug("starting rebuild");
    let mut stats = crate::summary::RebuildStats::default();
    let result = match selection_lock.as_ref() {
        Some(lock) => index::rebuild_with_lock(&config, force, &mut embedder, &mut stats, lock),
        None => index::rebuild_with_stats(&config, force, &mut embedder, &mut stats),
    };
    if summary {
        let mut settings = config.embedding.clone();
        settings.model = display_model(&config);
        print!("{}", stats.render(&settings, embedder.retry_stats()));
    }
    // The lifecycle module owns rebuild phase output, including failures.
    Ok(i32::from(result.is_err()))
}

fn display_model(config: &Config) -> String {
    if config.embedding.provider == "local" {
        crate::model_selection::display_model(&config.skills.root, config.embedding.model_name())
    } else {
        config.embedding.model_name().to_owned()
    }
}

fn validate(overrides: Overrides) -> Result<i32, String> {
    let config = config(&overrides)?;
    let root = &config.skills.root;
    let data = root.join(".index/data");
    let _lock = IndexLock::acquire(&data, LOCK_TIMEOUT)?;
    publication::recover(&data)?;
    logging::debug("validating discovery scope");
    let result = discovery::discover(
        root,
        config.skills.discovery_depth,
        &config.skills.exclude_paths,
        &config.skills.include_dirs,
    )?;
    let logger = Logger::new(&data);
    for skill in &result.skills {
        println!("VALID {}", skill.file);
        if skill.nested {
            println!("NESTED {}", skill.file);
        }
        if skill.duplicate {
            println!(
                "DUPLICATE {} (shadows {})",
                skill.file,
                skill.canonical.as_deref().unwrap_or("unknown")
            );
        }
    }
    for broken in &result.broken {
        println!("BROKEN {}: {}", broken.file, broken.codes.join(", "));
    }
    for warning in &result.warnings {
        logger.write("WARN", Some(&warning.file), &warning.message)?;
    }
    println!(
        "Summary: {} valid, {} broken, {} nested, {} duplicate",
        result.skills.len(),
        result.broken.len(),
        result.skills.iter().filter(|skill| skill.nested).count(),
        result.skills.iter().filter(|skill| skill.duplicate).count()
    );
    Ok(i32::from(!result.broken.is_empty()))
}

fn status(overrides: Overrides) -> Result<i32, String> {
    logging::debug("command parsed");
    let config = config(&overrides)?;
    let data = config.skills.root.join(".index/data");
    if !data.exists() {
        print_no_index(&data);
        return Ok(0);
    }
    if data.join(".publication-journal").exists() {
        let _lock = IndexLock::acquire(&data, LOCK_TIMEOUT)?;
        publication::recover(&data)?;
    }
    let manifest_path = data.join("manifest.json");
    if !manifest_path.exists() && !data.join("skills.json").exists() {
        print_no_index(&data);
        return Ok(0);
    }
    let raw = std::fs::read(&manifest_path).map_err(|error| {
        format!("Cannot read index manifest {}: {error}. Check the index files or run: skill-indexer rebuild.", manifest_path.display())
    })?;
    let value: serde_json::Value = serde_json::from_slice(&raw).map_err(|_| {
        format!("The index manifest {} is corrupt. Inspect or remove the damaged index, then run: skill-indexer rebuild.", manifest_path.display())
    })?;
    if let Some(version) = value
        .get("schema_version")
        .and_then(serde_json::Value::as_u64)
        && version != u64::from(index::SCHEMA_VERSION)
    {
        println!(
            "status: the index at {} uses schema version {}, but this indexer writes version {}. Run: skill-indexer rebuild",
            data.display(),
            version,
            index::SCHEMA_VERSION
        );
        return Ok(1);
    }
    let Some((manifest, _skills)) = index::read_snapshot(&data)? else {
        print_no_index(&data);
        return Ok(0);
    };
    let logger = Logger::new(&data);
    let warnings = logger.completed_warnings()?;
    println!("skills: {}", manifest.skill_count);
    println!("built: {}", manifest.built_at);
    println!("age: {}", age(&manifest.built_at));
    println!(
        "provider: {}",
        manifest.embedding_parameters["provider"]
            .as_str()
            .unwrap_or("unknown")
    );
    println!(
        "model: {}",
        if manifest.embedding_parameters["provider"] == "local" {
            crate::model_selection::display_model(
                &config.skills.root,
                manifest.embedding_parameters["model"]
                    .as_str()
                    .unwrap_or("unknown"),
            )
        } else {
            manifest.embedding_parameters["model"]
                .as_str()
                .unwrap_or("unknown")
                .to_owned()
        }
    );
    println!("warnings: {warnings}");
    println!("log: {}", logger.path().display());
    Ok(0)
}

fn print_no_index(data: &Path) {
    println!(
        "status: no index found at {}. Build one by running: skill-indexer rebuild",
        data.display()
    );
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
    settings: crate::config::EmbeddingConfig,
    inner: Option<Box<dyn Embedder>>,
}

impl LazyEmbedder {
    fn new(root: &Path, settings: crate::config::EmbeddingConfig) -> Self {
        Self {
            root: root.to_path_buf(),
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
            match embed::create(&self.root, &self.settings) {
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
            self.inner = Some(embed::create(&self.root, &self.settings)?);
        }
        self.inner
            .as_mut()
            .expect("embedder initialized above")
            .embed(text)
    }
}
