use skill_finder::indexing as skill_indexer;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use rusqlite::Connection;
use skill_indexer::config::{Config, EmbeddingConfig, SkillsConfig};
use skill_indexer::embed::Embedder;
use skill_indexer::index::{SCHEMA_VERSION, read_snapshot, rebuild};
use tempfile::TempDir;

#[derive(Default)]
struct Fake {
    calls: usize,
    fail: bool,
}

impl Embedder for Fake {
    fn embed(&mut self, _text: &str) -> Result<Vec<f32>, String> {
        self.calls += 1;
        if self.fail {
            return Err("injected provider failure".into());
        }
        Ok(vec![self.calls as f32, 2.0])
    }
}

fn config(root: &TempDir) -> Config {
    Config {
        output: Some(root.path().join("skill-finder.index.sqlite")),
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
    }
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

fn agents(path: &Path) -> BTreeMap<String, Option<String>> {
    let (_, records) = read_snapshot(path).unwrap().unwrap();
    records
        .into_iter()
        .map(|record| (record.file, record.agent))
        .collect()
}

#[test]
fn the_published_index_is_schema_five_with_a_nullable_agent_column() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "review", "review", "global review");
    write_skill(&root, ".claude/review", "review", "claude review");
    let config = config(&root);

    rebuild(&config, false, &mut Fake::default()).unwrap();

    assert_eq!(SCHEMA_VERSION, 5);
    let connection = Connection::open(config.index_path()).unwrap();
    let version: u32 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 5);
    let mut statement = connection
        .prepare("SELECT agent FROM skills ORDER BY file")
        .unwrap();
    let values: Vec<Option<String>> = statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(values, vec![Some("claude".to_string()), None]);
}

#[test]
fn the_same_name_is_stored_once_per_scope_and_read_back_with_its_agent() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "review", "review", "global review");
    write_skill(&root, ".claude/review", "review", "claude review");
    write_skill(&root, ".codex/review", "review", "codex review");
    let config = config(&root);

    rebuild(&config, false, &mut Fake::default()).unwrap();

    let found = agents(&config.index_path());
    assert_eq!(found.len(), 3);
    assert!(found.values().any(|agent| agent.is_none()));
    assert!(
        found
            .values()
            .any(|agent| agent.as_deref() == Some("codex"))
    );
    let (_, records) = read_snapshot(&config.index_path()).unwrap().unwrap();
    assert!(records.iter().all(|record| !record.duplicate));
}

#[test]
fn an_index_older_than_schema_five_is_rejected_with_a_rebuild_instruction() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "review", "review", "global review");
    let config = config(&root);
    rebuild(&config, false, &mut Fake::default()).unwrap();
    Connection::open(config.index_path())
        .unwrap()
        .pragma_update(None, "user_version", 4)
        .unwrap();

    let error = read_snapshot(&config.index_path()).unwrap_err();

    assert!(error.contains("schema version 4"), "{error}");
    assert!(error.contains("skill-finder rebuild"), "{error}");
}

#[test]
fn a_schema_four_index_is_replaced_by_a_full_schema_five_build() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "review", "review", "global review");
    let config = config(&root);
    let mut fake = Fake::default();
    rebuild(&config, false, &mut fake).unwrap();
    Connection::open(config.index_path())
        .unwrap()
        .pragma_update(None, "user_version", 4)
        .unwrap();

    let result = rebuild(&config, false, &mut fake).unwrap();

    assert_eq!(result.embedded, 1);
    assert!(read_snapshot(&config.index_path()).is_ok());
}

#[test]
fn an_unchanged_scope_skill_is_reused_without_embedding() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    write_skill(&root, ".claude/beta", "beta", "beta text");
    let config = config(&root);
    let mut fake = Fake::default();
    rebuild(&config, false, &mut fake).unwrap();
    let calls = fake.calls;

    let result = rebuild(&config, false, &mut fake).unwrap();

    assert_eq!(result.embedded, 0);
    assert_eq!(fake.calls, calls);
}

#[test]
fn a_skill_moved_from_global_to_a_scope_is_one_removal_and_one_addition() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    write_skill(&root, "beta", "beta", "beta text");
    let config = config(&root);
    let mut fake = Fake::default();
    rebuild(&config, false, &mut fake).unwrap();
    let before = agents(&config.index_path());
    fs::create_dir_all(root.path().join(".claude")).unwrap();
    fs::rename(root.path().join("beta"), root.path().join(".claude/beta")).unwrap();

    let result = rebuild(&config, false, &mut fake).unwrap();

    assert_eq!(result.embedded, 1);
    let after = agents(&config.index_path());
    assert_eq!(before.len(), 2);
    assert_eq!(after.len(), 2);
    let moved: Vec<_> = after
        .iter()
        .filter(|(file, _)| file.ends_with("/.claude/beta/SKILL.md"))
        .collect();
    assert_eq!(moved.len(), 1);
    assert_eq!(moved[0].1.as_deref(), Some("claude"));
    assert!(
        !after
            .keys()
            .any(|file| file.ends_with("/beta/SKILL.md") && !file.contains(".claude"))
    );
}

#[test]
fn a_failed_build_keeps_the_schema_five_index_with_scopes_usable() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    write_skill(&root, ".claude/beta", "beta", "beta text");
    let config = config(&root);
    let mut fake = Fake::default();
    rebuild(&config, false, &mut fake).unwrap();
    let published = fs::read(config.index_path()).unwrap();
    write_skill(&root, ".claude/gamma", "gamma", "gamma text");
    fake.fail = true;

    let error = rebuild(&config, false, &mut fake).unwrap_err();

    assert!(error.contains("previous index was kept"), "{error}");
    assert_eq!(fs::read(config.index_path()).unwrap(), published);
    assert_eq!(agents(&config.index_path()).len(), 2);
}

#[test]
fn a_failed_first_build_leaves_no_index_file() {
    let root = TempDir::new().unwrap();
    write_skill(&root, ".claude/beta", "beta", "beta text");
    let config = config(&root);
    let mut fake = Fake {
        fail: true,
        ..Default::default()
    };

    assert!(rebuild(&config, false, &mut fake).is_err());

    assert!(!config.index_path().exists());
}
