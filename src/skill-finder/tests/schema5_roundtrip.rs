//! Cross-check: an index published by the writer (index build) is read correctly by the
//! search-side reader through the real binary. The two sides share no code on purpose.

use skill_finder::indexing as skill_indexer;
use skill_indexer::config::{Config, EmbeddingConfig, SkillsConfig};
use skill_indexer::embed::Embedder;
use skill_indexer::index::rebuild;
use std::{fs, path::PathBuf, process::Command};
use tempfile::TempDir;

struct Fake;

impl Embedder for Fake {
    fn embed(&mut self, _text: &str) -> Result<Vec<f32>, String> {
        Ok(vec![1.0, 0.0])
    }
}

struct Library {
    _root: TempDir,
    binary: PathBuf,
}

fn write_skill(root: &TempDir, folder: &str, name: &str, text: &str) {
    let dir = root.path().join(folder);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {text}\n---\nbody\n"),
    )
    .unwrap();
}

fn library() -> Library {
    let root = TempDir::new().unwrap();
    write_skill(&root, "review", "review", "global review");
    write_skill(&root, ".claude/review", "review", "claude review");
    write_skill(&root, ".codex/notes", "notes", "codex notes");
    let index = root.path().join("skill-finder.index.sqlite");
    let config = Config {
        output: Some(index.clone()),
        description: None,
        installation_root: root.path().to_path_buf(),
        skills: SkillsConfig {
            root: root.path().to_path_buf(),
            discovery_depth: 1,
            exclude_paths: vec!["**/.archive/**".into()],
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
    };
    rebuild(&config, false, &mut Fake).unwrap();
    let bin = root.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let binary = bin.join(if cfg!(windows) {
        "skill-finder.exe"
    } else {
        "skill-finder"
    });
    fs::copy(env!("CARGO_BIN_EXE_skill-finder"), &binary).unwrap();
    fs::write(
        bin.join("skill-finder.toml"),
        format!(
            "[skills]\nroot='{}'\n[index]\npath='{}'\n",
            root.path().display().to_string().replace('\\', "/"),
            index.display().to_string().replace('\\', "/")
        ),
    )
    .unwrap();
    Library {
        _root: root,
        binary,
    }
}

fn run(library: &Library, args: &[&str]) -> String {
    let output = Command::new(&library.binary).args(args).output().unwrap();
    assert!(output.status.success(), "{args:?}: {output:?}");
    assert!(output.stderr.is_empty(), "{args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn list_without_an_agent_shows_only_global_skills_from_a_written_index() {
    let library = library();
    assert_eq!(run(&library, &["list", "--all"]), "review\n");
}

#[test]
fn an_agent_skill_hides_the_global_skill_of_the_same_name() {
    let library = library();
    let verbose = run(
        &library,
        &["list", "--all", "--verbose", "--agent", "claude"],
    );
    let rows: Vec<&str> = verbose.lines().skip(1).collect();
    assert_eq!(rows.len(), 1, "{verbose}");
    assert!(rows[0].starts_with("review\tclaude review"), "{verbose}");
    assert!(rows[0].ends_with("\tclaude"), "{verbose}");
}

#[test]
fn an_agent_scope_adds_its_own_skills_to_the_global_ones() {
    let library = library();
    assert_eq!(
        run(&library, &["list", "--all", "--agent", "codex"]),
        "notes\nreview\n"
    );
}

#[test]
fn stats_counts_global_and_scoped_skills_of_a_written_index() {
    let library = library();
    let stats = run(&library, &["stats"]);
    assert!(stats.contains("scope global: 1"), "{stats}");
    assert!(stats.contains("scope claude: 1"), "{stats}");
    assert!(stats.contains("scope codex: 1"), "{stats}");
}
