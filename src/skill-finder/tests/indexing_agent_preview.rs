use skill_finder::indexing as skill_indexer;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use skill_finder::migrate::plan::IndexAction;
use skill_indexer::config::{Config, SkillsConfig};
use skill_indexer::embed::Embedder;
use skill_indexer::index::{PlannedSkill, build, preview};
use tempfile::TempDir;

struct Fake;

impl Embedder for Fake {
    fn embed(&mut self, _text: &str) -> Result<Vec<f32>, String> {
        Ok(vec![2.0; 768])
    }
}

struct PanicEmbedder;

impl Embedder for PanicEmbedder {
    fn embed(&mut self, _text: &str) -> Result<Vec<f32>, String> {
        panic!("no embedding is expected");
    }
}

fn config(root: &TempDir) -> Config {
    Config {
        output: Some(root.path().join("index/skill-finder.index.sqlite")),
        description: None,
        log: None,
        verbose: false,
        extra_roots: vec![],
        skills: SkillsConfig {
            root: root.path().to_path_buf(),
            discovery_depth: 1,
            exclude_paths: vec!["index".into()],
            include_dirs: Vec::new(),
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

fn abs(root: &TempDir, relative: &str) -> String {
    root.path()
        .join(relative)
        .to_string_lossy()
        .replace('\\', "/")
}

fn snapshot_of(root: &Path) -> BTreeMap<PathBuf, Option<String>> {
    let mut found = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                found.insert(path.clone(), None);
                stack.push(path);
            } else {
                let hash = format!("{:x}", md5::compute(fs::read(&path).unwrap()));
                found.insert(path, Some(hash));
            }
        }
    }
    found
}

fn planned(root: &TempDir, agent: Option<&str>, name: &str) -> PlannedSkill {
    let relative = match agent {
        Some(agent) => format!(".{agent}/{name}/SKILL.md"),
        None => format!("{name}/SKILL.md"),
    };
    PlannedSkill {
        name: name.into(),
        agent: agent.map(str::to_string),
        file: abs(root, &relative),
        embedding_text: format!("{name} text"),
    }
}

fn built(root: &TempDir) -> Config {
    write_skill(root, "alpha", "alpha", "alpha text");
    write_skill(root, ".claude/beta", "beta", "beta text");
    let config = config(root);
    build(&config, &mut Fake).unwrap();
    config
}

fn set_unsupported_schema_version(config: &Config) {
    Connection::open(config.index_path())
        .unwrap()
        .pragma_update(None, "user_version", 5)
        .unwrap();
}

#[test]
fn preview_of_an_up_to_date_index_does_nothing() {
    let root = TempDir::new().unwrap();
    let config = built(&root);

    let plan = preview(&config, &[]).unwrap();

    assert_eq!(plan.action, IndexAction::None);
    assert!(!plan.index_missing);
    assert!(plan.add.is_empty() && plan.update.is_empty() && plan.remove.is_empty());
    assert_eq!(
        plan.model.as_deref(),
        Some("jinaai/jina-embeddings-v5-text-nano-retrieval")
    );
}

#[test]
fn preview_lists_a_planned_skill_as_an_addition_with_its_scope() {
    let root = TempDir::new().unwrap();
    let config = built(&root);

    let plan = preview(&config, &[planned(&root, Some("codex"), "gamma")]).unwrap();

    assert_eq!(plan.action, IndexAction::IncrementalBuild);
    assert_eq!(plan.add.len(), 1);
    assert_eq!(plan.add[0].name, "gamma");
    assert_eq!(plan.add[0].agent.as_deref(), Some("codex"));
    assert_eq!(plan.add[0].file, abs(&root, ".codex/gamma/SKILL.md"));
}

#[test]
fn preview_lists_a_changed_prepared_description_as_an_update() {
    let root = TempDir::new().unwrap();
    let config = built(&root);
    write_skill(&root, "alpha", "alpha", "changed text");

    let plan = preview(&config, &[]).unwrap();

    assert_eq!(plan.update.len(), 1);
    assert_eq!(plan.update[0].name, "alpha");
    assert_eq!(plan.update[0].agent, None);
    assert!(plan.add.is_empty() && plan.remove.is_empty());
}

#[test]
fn preview_lists_a_planned_skill_with_a_different_description_as_an_update() {
    let root = TempDir::new().unwrap();
    let config = built(&root);
    let mut skill = planned(&root, None, "alpha");
    skill.embedding_text = "replacement text".into();

    let plan = preview(&config, &[skill]).unwrap();

    assert_eq!(plan.update.len(), 1);
}

#[test]
fn preview_lists_a_deleted_skill_as_a_removal() {
    let root = TempDir::new().unwrap();
    let config = built(&root);
    fs::remove_dir_all(root.path().join(".claude/beta")).unwrap();

    let plan = preview(&config, &[]).unwrap();

    assert_eq!(plan.remove.len(), 1);
    assert_eq!(plan.remove[0].name, "beta");
    assert_eq!(plan.remove[0].agent.as_deref(), Some("claude"));
    assert_eq!(plan.action, IndexAction::IncrementalBuild);
}

#[test]
fn preview_reports_a_move_between_global_and_scope_as_one_removal_and_one_addition() {
    let root = TempDir::new().unwrap();
    let config = built(&root);
    fs::rename(root.path().join("alpha"), root.path().join(".claude/alpha")).unwrap();

    let plan = preview(&config, &[]).unwrap();

    assert_eq!(plan.remove.len(), 1);
    assert_eq!(plan.remove[0].agent, None);
    assert_eq!(plan.add.len(), 1);
    assert_eq!(plan.add[0].agent.as_deref(), Some("claude"));
}

#[test]
fn preview_reports_a_missing_index_and_adds_everything() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    write_skill(&root, ".claude/beta", "beta", "beta text");
    let config = config(&root);

    let plan = preview(&config, &[planned(&root, None, "gamma")]).unwrap();

    assert!(plan.index_missing);
    assert!(
        plan.reason
            .as_ref()
            .map(ToString::to_string)
            .as_deref()
            .unwrap()
            .contains("No index")
    );
    assert_eq!(plan.add.len(), 3);
    assert_eq!(plan.action, IndexAction::IncrementalBuild);
    assert_eq!(plan.model, None);
}

#[test]
fn preview_replaces_unsupported_schema_without_marking_the_index_missing() {
    let root = TempDir::new().unwrap();
    let config = built(&root);
    set_unsupported_schema_version(&config);

    let plan = preview(&config, &[]).unwrap();

    assert!(!plan.index_missing);
    assert!(
        plan.reason
            .as_ref()
            .map(ToString::to_string)
            .as_deref()
            .unwrap()
            .contains("schema version 5")
    );
    assert_eq!(plan.add.len(), 2);
    assert_eq!(plan.action, IndexAction::IncrementalBuild);
}

#[test]
fn preview_changes_no_byte_under_the_root_with_a_current_index() {
    let root = TempDir::new().unwrap();
    let config = built(&root);
    write_skill(&root, "alpha", "alpha", "changed text");
    let before = snapshot_of(root.path());

    preview(&config, &[planned(&root, Some("codex"), "gamma")]).unwrap();

    assert_eq!(snapshot_of(root.path()), before);
}

#[test]
fn preview_changes_no_byte_when_the_index_is_missing() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let config = config(&root);
    let before = snapshot_of(root.path());

    preview(&config, &[]).unwrap();

    assert_eq!(snapshot_of(root.path()), before);
    assert!(!config.index_path().exists());
}

#[test]
fn preview_changes_no_byte_when_the_index_has_unsupported_schema() {
    let root = TempDir::new().unwrap();
    let config = built(&root);
    set_unsupported_schema_version(&config);
    let before = snapshot_of(root.path());

    preview(&config, &[]).unwrap();

    assert_eq!(snapshot_of(root.path()), before);
}

#[test]
fn a_build_after_a_preview_embeds_nothing_when_nothing_changed() {
    let root = TempDir::new().unwrap();
    let config = built(&root);
    preview(&config, &[]).unwrap();

    let result = build(&config, &mut PanicEmbedder).unwrap();

    assert_eq!(result.embedded, 0);
}
