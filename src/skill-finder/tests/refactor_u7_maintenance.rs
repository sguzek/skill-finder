use skill_finder::indexing as skill_indexer;
use skill_indexer::config::{Config, SkillsConfig};
use skill_indexer::embed::Embedder;
use skill_indexer::index::build;
use std::{fs, path::PathBuf, process::Command};
use tempfile::TempDir;

struct Fake;

impl Embedder for Fake {
    fn embed(&mut self, _text: &str) -> Result<Vec<f32>, String> {
        Ok(vec![2.0; 768])
    }
}

struct Library {
    _root: TempDir,
    binary: PathBuf,
    index: PathBuf,
}

fn write_skill(root: &TempDir, folder: &str, name: &str) {
    let dir = root.path().join(folder);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {name} text\n---\nbody\n"),
    )
    .unwrap();
}

impl Library {
    /// A library with a built index holding one global and one skill for each of two agents.
    fn built() -> Self {
        let library = Self::empty();
        write_skill(&library._root, "alpha", "alpha");
        write_skill(&library._root, ".claude/beta", "beta");
        write_skill(&library._root, ".codex/gamma", "gamma");
        let root = library._root.path().to_path_buf();
        let config = Config {
            output: Some(library.index.clone()),
            description: None,
            log: None,
            verbose: false,
            extra_roots: vec![],
            skills: SkillsConfig {
                root,
                discovery_depth: 1,
                exclude_paths: vec!["**/.archive/**".into()],
                include_dirs: Vec::new(),
            },
            inferred_root: false,
        };
        build(&config, &mut Fake).unwrap();
        library
    }

    /// A binary and configuration that point at an index path which does not exist yet.
    fn empty() -> Self {
        let root = TempDir::new().unwrap();
        let bin = root.path().join("bin");
        fs::create_dir(&bin).unwrap();
        let binary = bin.join(if cfg!(windows) {
            "skill-finder.exe"
        } else {
            "skill-finder"
        });
        fs::copy(env!("CARGO_BIN_EXE_skill-finder"), &binary).unwrap();
        let index = root.path().join("skill-finder.index.sqlite");
        fs::write(
            bin.join("skill-finder.toml"),
            format!(
                "[skills]\nroot='{}'\n[index]\npath='{}'\n",
                root.path().display().to_string().replace('\\', "/"),
                index.display().to_string().replace('\\', "/")
            ),
        )
        .unwrap();
        Self {
            _root: root,
            binary,
            index,
        }
    }

    fn stats(&self, args: &[&str]) -> std::process::Output {
        Command::new(&self.binary)
            .arg("stats")
            .args(args)
            .env_remove("SKILL_ROOT")
            .output()
            .unwrap()
    }
}

fn resolved_for(library: &Library) -> skill_finder::settings::Resolved {
    let installation_root = library.binary.parent().unwrap().to_path_buf();
    skill_finder::settings::Resolved {
        values: toml::Value::Table(Default::default()),
        root: library._root.path().to_path_buf(),
        index_path: library.index.clone(),
        explicit_index: true,
        log: None,
        verbose: false,
        ignored: 0,
        extra_roots: vec![],
        installation_root: installation_root.clone(),
        inferred_root: false,
        models_folder: installation_root.join("models"),
        binary_dir: installation_root,
    }
}

#[test]
fn library_stats_lists_only_indexed_agents_when_the_agent_name_is_malformed() {
    // The library entry point reports the malformed name with the agents that hold records, never counting.
    let library = Library::built();
    let error =
        skill_finder::maintenance::stats(&resolved_for(&library), Some("Bad Name")).unwrap_err();
    assert_eq!(
        error,
        skill_finder::errors::unknown_agent("Bad Name", &["claude".to_owned(), "codex".to_owned()])
    );
}

fn stdout(output: &std::process::Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

#[test]
fn stats_without_an_index_reports_the_missing_index_and_no_warnings() {
    // A missing index is a normal report that names the build command and shows zero warnings.
    let library = Library::empty();
    let output = library.stats(&[]);
    assert!(output.status.success(), "{output:?}");
    let text = stdout(&output);
    assert!(text.contains("status: no index found at "), "{text}");
    assert!(
        text.contains("Build one by running: skill-finder build"),
        "{text}"
    );
    assert!(text.contains("\nwarnings: 0\n"), "{text}");
}

#[test]
fn stats_without_an_agent_reports_the_index_manifest_count() {
    // Without an agent the skill total comes from the manifest and every populated scope is listed.
    let library = Library::built();
    let text = stdout(&library.stats(&[]));
    assert!(text.contains("\nskills: 3\n"), "{text}");
    assert!(text.contains("\nscope global: 1\n"), "{text}");
    assert!(text.contains("\nscope claude: 1\n"), "{text}");
    assert!(text.contains("\nscope codex: 1\n"), "{text}");
}

#[test]
fn stats_with_an_agent_reports_the_global_and_agent_total() {
    // With an agent, the total is the sum of the global and selected agent records only.
    let library = Library::built();
    let text = stdout(&library.stats(&["--agent", "claude"]));
    assert!(text.contains("\nskills: 2\n"), "{text}");
    assert!(text.contains("\nscope global: 1\n"), "{text}");
    assert!(text.contains("\nscope claude: 1\n"), "{text}");
    assert!(!text.contains("scope codex"), "{text}");
}

#[test]
fn stats_rejects_a_malformed_agent_name_before_reporting() {
    // A malformed agent name stops the report before any skill counts are printed.
    let library = Library::built();
    let output = library.stats(&["--agent", "Bad Name"]);
    let text = stdout(&output);
    assert!(!text.contains("skills:"), "{text}");
    assert!(!output.status.success(), "{output:?}");
}

#[test]
fn stats_reports_the_built_in_model_without_a_model_cache() {
    // Inspection reports the built-in encoder without initializing the encoder.
    let library = Library::built();
    let text = stdout(&library.stats(&[]));
    assert!(
        text.contains("\nmodel: jinaai/jina-embeddings-v5-text-nano-retrieval\n"),
        "{text}"
    );
    assert!(!text.contains("\nprovider:"), "{text}");
    assert!(!library._root.path().join("models").exists());
}
