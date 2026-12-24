use skill_finder::indexing as skill_indexer;

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};
use serde_json::json;
use skill_indexer::config::{Config, SkillsConfig};
use skill_indexer::embed::Embedder;
use skill_indexer::index::{PlannedSkill, build, build_with_stats, preview, read_selected};
use skill_indexer::publication::{IndexLock, state_dir};
use skill_indexer::summary::RebuildStats;
use tempfile::TempDir;

#[derive(Default)]
struct FakeEmbedder {
    calls: usize,
    fail_on: Option<String>,
}

impl Embedder for FakeEmbedder {
    fn embed(&mut self, text: &str) -> Result<Vec<f32>, String> {
        self.calls += 1;
        if self
            .fail_on
            .as_ref()
            .is_some_and(|value| text.contains(value))
        {
            return Err("injected encoder failure".into());
        }
        Ok(vec![self.calls as f32; 768])
    }
}

struct LockProbe {
    state: PathBuf,
    saw_lock_held: Option<bool>,
}

impl Embedder for LockProbe {
    fn embed(&mut self, _text: &str) -> Result<Vec<f32>, String> {
        if self.saw_lock_held.is_none() {
            let attempt = IndexLock::try_acquire(&self.state);
            self.saw_lock_held = Some(attempt.is_err());
        }
        Ok(vec![2.0; 768])
    }
}

fn config(root: &TempDir) -> Config {
    Config {
        output: None,
        description: None,
        log: Some(
            root.path()
                .join("skill-finder.index.sqlite.state/index.log"),
        ),
        verbose: false,
        extra_roots: vec![],
        skills: SkillsConfig {
            root: root.path().to_path_buf(),
            discovery_depth: 1,
            exclude_paths: Vec::new(),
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

fn set_metadata(path: &Path, key: &str, value: serde_json::Value) {
    Connection::open(path)
        .unwrap()
        .execute(
            "UPDATE metadata SET value = ?1 WHERE key = ?2",
            params![value.to_string(), key],
        )
        .unwrap();
}

fn names(path: &Path) -> Vec<String> {
    let (_, records) = skill_indexer::index::read_snapshot(path).unwrap().unwrap();
    records.into_iter().map(|record| record.name).collect()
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

// ---- reading the selected index ----

#[test]
fn a_missing_selected_output_reads_as_no_snapshot() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let mut cfg = config(&root);
    cfg.output = Some(root.path().join("chosen.sqlite"));

    assert!(read_selected(&cfg).unwrap().is_none());
}

#[test]
fn a_selected_output_that_is_a_folder_is_reported_as_corrupt() {
    let root = TempDir::new().unwrap();
    let folder = root.path().join("chosen.sqlite");
    fs::create_dir_all(&folder).unwrap();
    let mut cfg = config(&root);
    cfg.output = Some(folder);

    let error = read_selected(&cfg).unwrap_err();

    assert!(error.contains("is not a file"), "{error}");
}

#[test]
fn a_selected_output_never_reads_legacy_candidates() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let built = config(&root);
    build(&built, &mut FakeEmbedder::default()).unwrap();
    fs::copy(built.index_path(), root.path().join("skill-index.sqlite")).unwrap();
    let mut cfg = config(&root);
    cfg.output = Some(root.path().join("chosen.sqlite"));

    assert!(read_selected(&cfg).unwrap().is_none());
}

#[test]
fn a_default_output_without_any_index_reads_nothing() {
    let root = TempDir::new().unwrap();
    assert!(read_selected(&config(&root)).unwrap().is_none());
}

#[test]
fn an_unusable_skills_root_is_reported_when_reading_the_default() {
    let root = TempDir::new().unwrap();
    let mut cfg = config(&root);
    cfg.skills.root = PathBuf::from("bad\0root");

    let error = read_selected(&cfg).unwrap_err();

    assert!(error.contains("Run skill-finder build"), "{error}");
}

// ---- building ----

#[test]
fn build_holds_the_publication_lock_while_it_embeds() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let cfg = config(&root);
    let mut probe = LockProbe {
        state: state_dir(&cfg.index_path()),
        saw_lock_held: None,
    };

    build(&cfg, &mut probe).unwrap();

    assert_eq!(probe.saw_lock_held, Some(true));
}

#[test]
fn an_unreadable_storage_profile_in_the_previous_index_is_rebuilt_in_full() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    write_skill(&root, "beta", "beta", "beta text");
    let cfg = config(&root);
    let mut embedder = FakeEmbedder::default();
    build(&cfg, &mut embedder).unwrap();
    set_metadata(
        &cfg.index_path(),
        "retrieval_profile",
        json!({"version": 99}),
    );

    let result = build(&cfg, &mut embedder).unwrap();

    assert_eq!(result.embedded, 2);
}

#[test]
fn a_profile_with_wrong_dimensions_is_replaced_by_build() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    write_skill(&root, "beta", "beta", "beta text");
    let cfg = config(&root);
    let mut embedder = FakeEmbedder::default();
    build(&cfg, &mut embedder).unwrap();
    set_metadata(
        &cfg.index_path(),
        "retrieval_profile",
        json!({"version":1,"representation":"dense_f32","dimensions":3,"metric":"cosine","aggregation":"single_vector","preprocessing_version":2}),
    );

    let result = build(&cfg, &mut embedder).unwrap();

    assert_eq!(result.embedded, 2);
}

#[test]
fn an_unsupported_schema_index_does_not_reuse_its_skill_ids() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let cfg = config(&root);
    let mut embedder = FakeEmbedder::default();
    build(&cfg, &mut embedder).unwrap();
    let path = cfg.index_path();
    let fresh_id: i64 = Connection::open(&path)
        .unwrap()
        .query_row("SELECT skill_id FROM skills", [], |row| row.get(0))
        .unwrap();
    let connection = Connection::open(&path).unwrap();
    connection.pragma_update(None, "foreign_keys", 0).unwrap();
    connection
        .execute("UPDATE skills SET skill_id = 42", [])
        .unwrap();
    connection.pragma_update(None, "user_version", 5).unwrap();
    drop(connection);

    build(&cfg, &mut embedder).unwrap();

    let id: i64 = Connection::open(&path)
        .unwrap()
        .query_row("SELECT skill_id FROM skills", [], |row| row.get(0))
        .unwrap();
    assert_eq!(id, fresh_id);
}

#[test]
fn a_build_without_a_previous_index_describes_the_skills_root() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");

    let built = build(&config(&root), &mut FakeEmbedder::default()).unwrap();

    assert_eq!(
        built.manifest.description,
        Some(format!(
            "Global repository of all skills installed at {}",
            root.path().display()
        ))
    );
}

#[test]
fn a_failed_vector_run_reports_the_length_of_a_good_vector() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    write_skill(&root, "beta", "beta", "beta text");
    let cfg = config(&root);
    let mut embedder = FakeEmbedder {
        fail_on: Some("beta text".into()),
        ..Default::default()
    };
    let mut stats = RebuildStats::default();

    assert!(build_with_stats(&cfg, &mut embedder, &mut stats).is_err());

    assert_eq!(stats.vector_length, Some(768));
}

#[test]
fn every_failed_skill_writes_one_error_line_to_the_log() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    write_skill(&root, "beta", "beta", "beta text");
    let cfg = config(&root);
    let mut embedder = FakeEmbedder {
        fail_on: Some(String::new()),
        ..Default::default()
    };

    assert!(build(&cfg, &mut embedder).is_err());

    let log = fs::read_to_string(state_dir(&cfg.index_path()).join("index.log")).unwrap();
    let errors: Vec<&str> = log
        .lines()
        .filter(|line| line.contains("[ERROR]") && line.ends_with(": injected encoder failure"))
        .collect();
    assert_eq!(errors.len(), 2, "{log}");
    assert!(log.contains(&abs(&root, "alpha/SKILL.md")), "{log}");
    assert!(log.contains(&abs(&root, "beta/SKILL.md")), "{log}");
    assert!(
        log.contains("[ERROR] 2 of 2 skills could not be embedded"),
        "{log}"
    );
    assert!(log.contains("[INFO] BUILD START"), "{log}");
    assert!(log.contains("[INFO] BUILD FAILED"), "{log}");
}

#[test]
fn a_fresh_build_names_the_skills_it_published() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let cfg = config(&root);
    build(&cfg, &mut FakeEmbedder::default()).unwrap();

    assert_eq!(names(&cfg.index_path()), vec!["alpha".to_string()]);
}

#[test]
fn a_changed_skill_body_keeps_the_same_description_vector() {
    // The body is outside the prepared description, so every vector is reusable.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    write_skill(&root, "beta", "beta", "beta text");
    write_skill(&root, "gamma", "gamma", "gamma text");
    let cfg = config(&root);
    let mut embedder = FakeEmbedder::default();
    build(&cfg, &mut embedder).unwrap();
    fs::write(
        root.path().join("alpha/SKILL.md"),
        "---\nname: alpha\ndescription: alpha text\n---\nchanged body\n",
    )
    .unwrap();

    assert_eq!(build(&cfg, &mut embedder).unwrap().embedded, 0);
}

#[test]
fn a_given_description_replaces_the_previous_one() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let mut cfg = config(&root);
    let mut embedder = FakeEmbedder::default();
    cfg.description = Some("old".into());
    build(&cfg, &mut embedder).unwrap();
    cfg.description = Some("new".into());

    let built = build(&cfg, &mut embedder).unwrap();

    assert_eq!(built.manifest.description.as_deref(), Some("new"));
}

#[test]
fn a_build_without_a_description_keeps_the_previous_one() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let mut cfg = config(&root);
    let mut embedder = FakeEmbedder::default();
    cfg.description = Some("kept".into());
    build(&cfg, &mut embedder).unwrap();
    cfg.description = None;

    let built = build(&cfg, &mut embedder).unwrap();

    assert_eq!(built.manifest.description.as_deref(), Some("kept"));
}

#[test]
fn build_repairs_a_stale_name_without_reembedding_unchanged_text() {
    // A matching digest and normalized description keep the vector reusable.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let cfg = config(&root);
    let mut embedder = FakeEmbedder::default();
    build(&cfg, &mut embedder).unwrap();
    Connection::open(cfg.index_path())
        .unwrap()
        .execute("UPDATE skills SET name = 'tampered'", [])
        .unwrap();

    let result = build(&cfg, &mut embedder);

    assert_eq!(result.unwrap().embedded, 0);
    assert_eq!(names(&cfg.index_path()), ["alpha"]);
}

#[test]
fn a_build_counts_its_nested_and_duplicate_skills() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "same", "same", "plain body");
    write_skill(&root, "nested/same", "same", "nested body");
    write_skill(&root, "nested/other", "other", "other body");
    let mut cfg = config(&root);
    cfg.skills.discovery_depth = 0;

    let built = build(&cfg, &mut FakeEmbedder::default()).unwrap();

    assert_eq!(built.nested, 2);
    assert_eq!(built.duplicate, 1);
    assert_eq!(built.manifest.skill_count, 3);
}

// ---- preview ----

fn built_preview_root(root: &TempDir) -> Config {
    write_skill(root, "alpha", "alpha", "alpha text");
    write_skill(root, ".claude/beta", "beta", "beta text");
    let cfg = config(root);
    build(&cfg, &mut FakeEmbedder::default()).unwrap();
    cfg
}

#[test]
fn preview_lists_a_changed_skill_file_as_an_update_only() {
    let root = TempDir::new().unwrap();
    let cfg = built_preview_root(&root);
    write_skill(&root, "alpha", "alpha", "changed text");

    let plan = preview(&cfg, &[]).unwrap();

    assert_eq!(plan.update.len(), 1);
    assert_eq!(plan.update[0].name, "alpha");
    assert!(plan.add.is_empty() && plan.remove.is_empty());
    assert_eq!(
        plan.action,
        skill_finder::migrate::plan::IndexAction::IncrementalBuild
    );
}

#[test]
fn preview_lists_a_deleted_skill_as_a_removal_only() {
    let root = TempDir::new().unwrap();
    let cfg = built_preview_root(&root);
    fs::remove_dir_all(root.path().join(".claude/beta")).unwrap();

    let plan = preview(&cfg, &[]).unwrap();

    assert_eq!(plan.remove.len(), 1);
    assert_eq!(plan.remove[0].name, "beta");
    assert!(plan.add.is_empty() && plan.update.is_empty());
}

#[test]
fn preview_of_a_missing_index_adds_every_wanted_skill() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    write_skill(&root, ".claude/beta", "beta", "beta text");
    let cfg = config(&root);

    let plan = preview(&cfg, &[]).unwrap();

    assert!(plan.index_missing);
    assert_eq!(plan.add.len(), 2);
    assert!(plan.update.is_empty() && plan.remove.is_empty());
    assert_eq!(plan.model, None);
}

#[test]
fn preview_lists_additions_ordered_by_scope_then_name() {
    let root = TempDir::new().unwrap();
    let cfg = built_preview_root(&root);

    let plan = preview(
        &cfg,
        &[
            planned(&root, None, "zeta"),
            planned(&root, Some("codex"), "alpha"),
        ],
    )
    .unwrap();

    assert_eq!(plan.add.len(), 2);
    assert_eq!(plan.add[0].name, "zeta");
    assert_eq!(plan.add[0].agent, None);
    assert_eq!(plan.add[1].name, "alpha");
    assert_eq!(plan.add[1].agent.as_deref(), Some("codex"));
    assert!(plan.update.is_empty() && plan.remove.is_empty());
}

#[test]
fn preview_with_another_embedding_model_lists_every_skill_as_an_update() {
    let root = TempDir::new().unwrap();
    let cfg = built_preview_root(&root);
    let mut identity = cfg.identity();
    identity["model"] = json!("other-model");
    set_metadata(&cfg.index_path(), "embedding_parameters", identity);

    let plan = preview(&cfg, &[]).unwrap();

    assert_eq!(plan.update.len(), 2);
    assert!(plan.add.is_empty() && plan.remove.is_empty());
    assert_eq!(plan.model.as_deref(), Some("other-model"));
    assert_eq!(
        plan.action,
        skill_finder::migrate::plan::IndexAction::IncrementalBuild
    );
}

#[test]
fn preview_without_skills_or_an_index_has_no_closing_build() {
    let root = TempDir::new().unwrap();
    let cfg = config(&root);

    let plan = preview(&cfg, &[]).unwrap();

    assert!(!plan.index_missing);
    assert!(plan.add.is_empty());
    assert_eq!(plan.action, skill_finder::migrate::plan::IndexAction::None);
}
