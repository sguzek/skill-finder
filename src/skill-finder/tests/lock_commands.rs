use skill_finder::indexing::{
    config::{Config, SkillsConfig},
    embed::Embedder,
    index,
};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const UNSEEDED_CONFIG: &str = "# fixture with no registry seed\n";

struct Run {
    root: tempfile::TempDir,
    config: PathBuf,
    index: PathBuf,
    state: PathBuf,
}

impl Run {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let config = root.path().join("config.toml");
        fs::write(&config, UNSEEDED_CONFIG).unwrap();
        let index = root.path().join("index.sqlite");
        let state = root.path().join("index.sqlite.state");
        fs::write(&index, b"previous index").unwrap();
        Self {
            root,
            config,
            index,
            state,
        }
    }

    fn command(&self, operation: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_skill-finder"))
            .env("SKILL_FINDER_LANG", "en")
            .arg(operation)
            .arg("--config")
            .arg(&self.config)
            .arg("--index-path")
            .arg(&self.index)
            .current_dir(self.root.path())
            .env("SKILL_ROOT", self.root.path())
            .output()
            .unwrap()
    }

    fn model_siblings(&self) -> (PathBuf, PathBuf) {
        let folder = self
            .root
            .path()
            .join("models/ibm-granite_granite-embedding-small-english-r2");
        let partial = folder.with_extension("partial");
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir(&partial).unwrap();
        fs::write(folder.join("sentinel"), b"complete").unwrap();
        fs::write(partial.join("sentinel"), b"incomplete").unwrap();
        (folder, partial)
    }
}

struct FixtureEmbedder;

impl Embedder for FixtureEmbedder {
    fn embed(&mut self, _text: &str) -> Result<Vec<f32>, String> {
        Ok(vec![1.0; 384])
    }
}

fn hold(path: &Path) -> File {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let file = File::create(path).unwrap();
    file.try_lock().unwrap();
    file
}

fn assert_backoff(run: &Run, operation: &str, message: &str) {
    let output = run.command(operation);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        stdout.lines().last(),
        Some(format!("Failed: {message}").as_str())
    );
    let log = fs::read_to_string(run.state.join("index.log")).unwrap();
    let records: Vec<_> = log
        .lines()
        .map(|line| line.split_once(' ').unwrap().1)
        .collect();
    assert_eq!(records, [format!("[WARN] {message}")]);
    assert_eq!(fs::read(&run.index).unwrap(), b"previous index");
    assert_eq!(fs::read_to_string(&run.config).unwrap(), UNSEEDED_CONFIG);
}

#[test]
fn write_commands_back_off_when_the_index_is_locked() {
    // A second writer leaves the index and its configuration alone and logs one warning.
    for operation in ["build", "rebuild"] {
        let run = Run::new();
        let lock_path = run.state.join(".lock");
        let _holder = hold(&lock_path);
        let message = format!(
            "Another skill-finder build is already running on this index (lock file {}). Nothing was changed. Wait for it to finish, then run again.",
            lock_path.display()
        );
        assert_backoff(&run, operation, &message);
    }
}

#[test]
fn write_commands_back_off_before_cleaning_when_the_model_is_locked() {
    // A held model lock takes precedence over discovery, index validation and leftover cleanup.
    for operation in ["build", "rebuild"] {
        let run = Run::new();
        let lock_path = run.root.path().join("models").join(".lock");
        let _holder = hold(&lock_path);
        let leftover = run.state.join(".publication-TEST1234");
        fs::create_dir_all(&leftover).unwrap();
        let message = format!(
            "Another skill-finder build is downloading the model (lock file {}). Nothing was changed. Wait for it to finish, then run again.",
            lock_path.display()
        );
        assert_backoff(&run, operation, &message);
        assert!(leftover.is_dir());
    }
}

#[test]
fn write_commands_clean_partial_caches_before_reading_the_index() {
    // A run that fails before using the encoder still removes the incomplete sibling.
    for operation in ["build", "rebuild"] {
        let run = Run::new();
        let (folder, partial) = run.model_siblings();

        assert_eq!(run.command(operation).status.code(), Some(1));
        assert!(!partial.exists());
        assert_eq!(fs::read(folder.join("sentinel")).unwrap(), b"complete");
        assert_eq!(fs::read(&run.index).unwrap(), b"previous index");
    }
}

#[test]
fn write_commands_reuse_an_unchanged_index_with_a_stray_partial_cache() {
    // The completed cache is kept and an unchanged index never needs to load the encoder.
    let run = Run::new();
    let skill = run.root.path().join("review");
    fs::create_dir(&skill).unwrap();
    fs::write(
        skill.join("SKILL.md"),
        "---\nname: review\ndescription: Review Rust code\n---\n",
    )
    .unwrap();
    let config = Config {
        output: Some(run.index.clone()),
        description: None,
        skills: SkillsConfig {
            root: run.root.path().to_path_buf(),
            discovery_depth: 1,
            exclude_paths: vec![],
            include_dirs: vec![],
        },
        inferred_root: false,
    };
    index::build(&config, &mut FixtureEmbedder).unwrap();

    for operation in ["build", "rebuild"] {
        let (folder, partial) = run.model_siblings();
        let output = run.command(operation);
        assert!(output.status.success(), "{output:?}");
        assert!(!partial.exists());
        assert_eq!(fs::read(folder.join("sentinel")).unwrap(), b"complete");
    }
}
