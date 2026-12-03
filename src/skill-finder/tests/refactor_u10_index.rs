use skill_finder::indexing as skill_indexer;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, params};
use serde_json::json;
use skill_indexer::config::{Config, EmbeddingConfig, SkillsConfig};
use skill_indexer::embed::Embedder;
use skill_indexer::index::{PlannedSkill, preview, read_selected, rebuild, rebuild_with_stats};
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
            return Err("injected provider failure".into());
        }
        Ok(vec![self.calls as f32, 2.0])
    }
}

struct LockProbe {
    state: PathBuf,
    saw_lock_held: Option<bool>,
}

impl Embedder for LockProbe {
    fn embed(&mut self, _text: &str) -> Result<Vec<f32>, String> {
        if self.saw_lock_held.is_none() {
            let attempt = IndexLock::acquire(&self.state, Duration::from_millis(20));
            self.saw_lock_held = Some(attempt.is_err());
        }
        Ok(vec![1.0, 2.0])
    }
}

fn config(root: &TempDir) -> Config {
    Config {
        output: None,
        description: None,
        installation_root: root.path().to_path_buf(),
        skills: SkillsConfig {
            root: root.path().to_path_buf(),
            discovery_depth: 1,
            exclude_paths: Vec::new(),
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
        md5: "0123456789abcdef0123456789abcdef".into(),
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

    assert!(error.contains("is corrupt"), "{error}");
}

#[test]
fn a_default_output_prefers_its_own_file_over_a_legacy_candidate() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let cfg = config(&root);
    rebuild(&cfg, false, &mut FakeEmbedder::default()).unwrap();
    fs::copy(cfg.index_path(), root.path().join("skill-index.sqlite")).unwrap();
    write_skill(&root, "beta", "beta", "beta text");
    rebuild(&cfg, false, &mut FakeEmbedder::default()).unwrap();

    let (_, records) = read_selected(&cfg).unwrap().unwrap();

    assert_eq!(records.len(), 2);
}

#[test]
fn a_selected_output_never_reads_legacy_candidates() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let built = config(&root);
    rebuild(&built, false, &mut FakeEmbedder::default()).unwrap();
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
fn a_legacy_candidate_is_read_when_the_default_index_is_missing() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let built = config(&root);
    rebuild(&built, false, &mut FakeEmbedder::default()).unwrap();
    fs::rename(built.index_path(), root.path().join("skill-index.sqlite")).unwrap();

    let (_, records) = read_selected(&config(&root)).unwrap().unwrap();

    assert_eq!(records[0].name, "alpha");
}

#[test]
fn an_unusable_skills_root_is_reported_when_reading_the_default() {
    let root = TempDir::new().unwrap();
    let mut cfg = config(&root);
    cfg.skills.root = PathBuf::from("bad\0root");

    let error = read_selected(&cfg).unwrap_err();

    assert!(error.contains("is corrupt"), "{error}");
}

// ---- building ----

#[test]
fn rebuild_holds_the_publication_lock_while_it_embeds() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let cfg = config(&root);
    let mut probe = LockProbe {
        state: state_dir(&cfg.index_path()),
        saw_lock_held: None,
    };

    rebuild(&cfg, false, &mut probe).unwrap();

    assert_eq!(probe.saw_lock_held, Some(true));
}

#[test]
fn a_legacy_journal_blocks_a_build_that_does_not_hold_a_lock() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let legacy = root.path().join(".index/data");
    fs::create_dir_all(&legacy).unwrap();
    fs::write(legacy.join(".publication-journal"), b"journal").unwrap();

    let error = rebuild(&config(&root), false, &mut FakeEmbedder::default()).unwrap_err();

    assert!(error.contains("interrupted publication journal"), "{error}");
}

#[test]
fn an_unreadable_storage_profile_in_the_previous_index_is_rebuilt_in_full() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    write_skill(&root, "beta", "beta", "beta text");
    let cfg = config(&root);
    let mut embedder = FakeEmbedder::default();
    rebuild(&cfg, false, &mut embedder).unwrap();
    set_metadata(
        &cfg.index_path(),
        "retrieval_profile",
        json!({"version": 99}),
    );

    let result = rebuild(&cfg, false, &mut embedder).unwrap();

    assert_eq!(result.embedded, 2);
}

#[test]
fn a_consistent_profile_with_a_wrong_vector_table_stops_the_rebuild() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    write_skill(&root, "beta", "beta", "beta text");
    let cfg = config(&root);
    let mut embedder = FakeEmbedder::default();
    rebuild(&cfg, false, &mut embedder).unwrap();
    set_metadata(
        &cfg.index_path(),
        "retrieval_profile",
        json!({"version":1,"representation":"dense_f32","dimensions":3,"metric":"cosine","aggregation":"single_vector","lexical_tokenizer":"unicode61","preprocessing_version":2}),
    );

    let error = rebuild(&cfg, false, &mut embedder).unwrap_err();

    assert!(error.contains("cosine vec0 table"), "{error}");
}

#[test]
fn a_schema_four_index_does_not_reuse_its_skill_ids() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let cfg = config(&root);
    let mut embedder = FakeEmbedder::default();
    rebuild(&cfg, false, &mut embedder).unwrap();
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
    connection.pragma_update(None, "user_version", 4).unwrap();
    drop(connection);

    rebuild(&cfg, false, &mut embedder).unwrap();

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

    let built = rebuild(&config(&root), false, &mut FakeEmbedder::default()).unwrap();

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

    assert!(rebuild_with_stats(&cfg, false, &mut embedder, &mut stats).is_err());

    assert_eq!(stats.vector_length, Some(2));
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

    assert!(rebuild(&cfg, false, &mut embedder).is_err());

    let log = fs::read_to_string(state_dir(&cfg.index_path()).join("index.log")).unwrap();
    let errors: Vec<&str> = log
        .lines()
        .filter(|line| line.contains("[ERROR]") && line.ends_with(": injected provider failure"))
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
fn an_invalid_batch_size_stops_the_build_before_any_embedding() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let mut cfg = config(&root);
    cfg.embedding.options.batch_size = 0;
    let mut embedder = FakeEmbedder::default();

    let error = rebuild(&cfg, false, &mut embedder).unwrap_err();

    assert!(error.contains("batch_size"), "{error}");
    assert_eq!(embedder.calls, 0);
}

#[test]
fn an_index_file_holding_json_blocks_a_rebuild_with_a_clear_message() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let cfg = config(&root);
    fs::write(cfg.index_path(), b"  {}").unwrap();

    let error = rebuild(&cfg, false, &mut FakeEmbedder::default()).unwrap_err();

    assert!(error.contains("legacy JSON index"), "{error}");
}

#[test]
fn an_index_file_starting_with_a_bracket_blocks_a_rebuild() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let cfg = config(&root);
    fs::write(cfg.index_path(), b"[]").unwrap();

    let error = rebuild(&cfg, false, &mut FakeEmbedder::default()).unwrap_err();

    assert!(error.contains("legacy JSON index"), "{error}");
}

#[test]
fn a_fresh_build_names_the_skills_it_published() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let cfg = config(&root);
    rebuild(&cfg, false, &mut FakeEmbedder::default()).unwrap();

    assert_eq!(names(&cfg.index_path()), vec!["alpha".to_string()]);
}

#[test]
fn a_forced_build_embeds_every_skill_even_when_nothing_changed() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    write_skill(&root, "beta", "beta", "beta text");
    let cfg = config(&root);
    let mut embedder = FakeEmbedder::default();
    rebuild(&cfg, false, &mut embedder).unwrap();

    assert_eq!(rebuild(&cfg, true, &mut embedder).unwrap().embedded, 2);
}

#[test]
fn a_changed_embedding_model_embeds_every_skill_again() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    write_skill(&root, "beta", "beta", "beta text");
    let mut cfg = config(&root);
    let mut embedder = FakeEmbedder::default();
    rebuild(&cfg, false, &mut embedder).unwrap();
    cfg.embedding.model = "other-model".into();

    assert_eq!(rebuild(&cfg, false, &mut embedder).unwrap().embedded, 2);
}

#[test]
fn a_changed_skill_body_with_the_same_description_is_embedded_again() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    write_skill(&root, "beta", "beta", "beta text");
    write_skill(&root, "gamma", "gamma", "gamma text");
    let cfg = config(&root);
    let mut embedder = FakeEmbedder::default();
    rebuild(&cfg, false, &mut embedder).unwrap();
    fs::write(
        root.path().join("alpha/SKILL.md"),
        "---\nname: alpha\ndescription: alpha text\n---\nchanged body\n",
    )
    .unwrap();

    assert_eq!(rebuild(&cfg, false, &mut embedder).unwrap().embedded, 1);
}

#[test]
fn a_given_description_replaces_the_previous_one() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let mut cfg = config(&root);
    let mut embedder = FakeEmbedder::default();
    cfg.description = Some("old".into());
    rebuild(&cfg, false, &mut embedder).unwrap();
    cfg.description = Some("new".into());

    let built = rebuild(&cfg, false, &mut embedder).unwrap();

    assert_eq!(built.manifest.description.as_deref(), Some("new"));
}

#[test]
fn a_rebuild_without_a_description_keeps_the_previous_one() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let mut cfg = config(&root);
    let mut embedder = FakeEmbedder::default();
    cfg.description = Some("kept".into());
    rebuild(&cfg, false, &mut embedder).unwrap();
    cfg.description = None;

    let built = rebuild(&cfg, false, &mut embedder).unwrap();

    assert_eq!(built.manifest.description.as_deref(), Some("kept"));
}

#[test]
fn a_stored_name_that_differs_from_the_source_is_embedded_again() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let cfg = config(&root);
    let mut embedder = FakeEmbedder::default();
    rebuild(&cfg, false, &mut embedder).unwrap();
    Connection::open(cfg.index_path())
        .unwrap()
        .execute("UPDATE skills SET name = 'tampered'", [])
        .unwrap();

    let result = rebuild(&cfg, false, &mut embedder);

    assert_eq!(result.unwrap().embedded, 1);
}

/// Rewrite the built index as the schema-two file pair, optionally without embedding text.
fn to_legacy_pair(root: &TempDir, cfg: &Config, strip_text: bool) {
    let (manifest, records) = skill_indexer::index::read_snapshot(&cfg.index_path())
        .unwrap()
        .unwrap();
    let mut skills = serde_json::to_value(&records).unwrap();
    if strip_text {
        for record in skills.as_array_mut().unwrap() {
            record.as_object_mut().unwrap().remove("embedding_text");
        }
    }
    let skills_bytes = serde_json::to_vec(&skills).unwrap();
    let mut value = serde_json::to_value(&manifest).unwrap();
    value["schema_version"] = json!(2);
    value["skills_md5"] = json!(format!("{:x}", md5::compute(&skills_bytes)));
    let data = root.path().join(".index/data");
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join("skills.json"), skills_bytes).unwrap();
    fs::write(
        data.join("manifest.json"),
        serde_json::to_vec(&value).unwrap(),
    )
    .unwrap();
    fs::remove_file(cfg.index_path()).unwrap();
}

#[test]
fn a_legacy_pair_in_the_skills_folder_is_read_when_no_index_exists() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let cfg = config(&root);
    rebuild(&cfg, false, &mut FakeEmbedder::default()).unwrap();
    to_legacy_pair(&root, &cfg, false);

    let (_, records) = read_selected(&cfg).unwrap().unwrap();

    assert_eq!(records[0].name, "alpha");
}

#[test]
fn a_legacy_pair_without_embedding_text_is_rebuilt_in_full() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha text");
    let cfg = config(&root);
    rebuild(&cfg, false, &mut FakeEmbedder::default()).unwrap();
    to_legacy_pair(&root, &cfg, true);

    let built = rebuild(&cfg, false, &mut FakeEmbedder::default()).unwrap();

    assert_eq!(built.embedded, 1);
}

#[test]
fn a_build_counts_its_nested_and_duplicate_skills() {
    let root = TempDir::new().unwrap();
    write_skill(&root, "same", "same", "plain body");
    write_skill(&root, "nested/same", "same", "nested body");
    write_skill(&root, "nested/other", "other", "other body");
    let mut cfg = config(&root);
    cfg.skills.discovery_depth = 0;

    let built = rebuild(&cfg, false, &mut FakeEmbedder::default()).unwrap();

    assert_eq!(built.nested, 2);
    assert_eq!(built.duplicate, 1);
    assert_eq!(built.manifest.skill_count, 3);
}

// ---- preview ----

fn built_preview_root(root: &TempDir) -> Config {
    write_skill(root, "alpha", "alpha", "alpha text");
    write_skill(root, ".claude/beta", "beta", "beta text");
    let cfg = config(root);
    rebuild(&cfg, false, &mut FakeEmbedder::default()).unwrap();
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

    assert!(plan.full_rebuild_needed);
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
    let mut cfg = built_preview_root(&root);
    cfg.embedding.model = "other-model".into();

    let plan = preview(&cfg, &[]).unwrap();

    assert_eq!(plan.update.len(), 2);
    assert!(plan.add.is_empty() && plan.remove.is_empty());
    assert_eq!(plan.model.as_deref(), Some("test-model"));
    assert_eq!(
        plan.action,
        skill_finder::migrate::plan::IndexAction::IncrementalBuild
    );
}

#[test]
fn preview_without_skills_or_an_index_still_requests_a_build() {
    let root = TempDir::new().unwrap();
    let cfg = config(&root);

    let plan = preview(&cfg, &[]).unwrap();

    assert!(plan.full_rebuild_needed);
    assert!(plan.add.is_empty());
    assert_eq!(
        plan.action,
        skill_finder::migrate::plan::IndexAction::IncrementalBuild
    );
}
