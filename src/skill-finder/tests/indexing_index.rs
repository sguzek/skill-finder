use skill_finder::indexing as skill_indexer;

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use rusqlite::{Connection, params};
use serde_json::json;
use skill_indexer::config::{Config, EmbeddingConfig, SkillsConfig};
use skill_indexer::embed::Embedder;
use skill_indexer::index::{SCHEMA_VERSION, read_selected, read_snapshot, rebuild};
use tempfile::TempDir;

#[test]
fn invalid_vectors_have_no_reported_size() {
    // A rejected provider vector is not an available vector for summary dimensions.
    struct InvalidVector;
    impl Embedder for InvalidVector {
        fn embed(&mut self, _: &str) -> Result<Vec<f32>, String> {
            Ok(vec![f32::NAN])
        }
    }
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "body");
    let mut stats = skill_indexer::summary::RebuildStats::default();
    assert!(
        skill_indexer::index::rebuild_with_stats(
            &config(&root),
            false,
            &mut InvalidVector,
            &mut stats
        )
        .is_err()
    );
    assert_eq!(stats.attempted, 1);
    assert_eq!(stats.failed, 1);
    assert_eq!(stats.vector_length, None);
}

#[test]
fn rebuild_stats_reset_between_runs() {
    // Reusing a measurements object must not carry failed attempts or old timing into later runs.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "body");
    let cfg = config(&root);
    let mut provider = FakeEmbedder {
        fail_on: Some("alpha".into()),
        ..Default::default()
    };
    let mut stats = skill_indexer::summary::RebuildStats::default();
    assert!(
        skill_indexer::index::rebuild_with_stats(&cfg, false, &mut provider, &mut stats).is_err()
    );
    assert_eq!((stats.attempted, stats.failed, stats.reused), (1, 1, 0));
    provider.fail_on = None;
    skill_indexer::index::rebuild_with_stats(&cfg, false, &mut provider, &mut stats).unwrap();
    assert_eq!((stats.attempted, stats.failed, stats.reused), (1, 0, 0));
    assert_eq!(stats.vector_length, Some(2));
    let calls = provider.calls;
    skill_indexer::index::rebuild_with_stats(&cfg, false, &mut provider, &mut stats).unwrap();
    assert_eq!((stats.attempted, stats.failed, stats.reused), (0, 0, 1));
    assert_eq!(provider.calls, calls);
    assert!(
        stats
            .render(&cfg.embedding, provider.retry_stats())
            .contains("n/a (no skills embedded)")
    );
}

#[test]
fn default_reads_the_installation_sqlite_before_legacy_fallbacks() {
    // The installation's completed SQLite default must be visible to stats and search.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "body");
    let mut cfg = config(&root);
    let mut provider = FakeEmbedder::default();
    rebuild(&cfg, false, &mut provider).unwrap();

    let installed = root.path().join("index/index.sqlite");
    fs::create_dir_all(installed.parent().unwrap()).unwrap();
    fs::copy(cfg.index_path(), &installed).unwrap();
    cfg.output = None;

    let (_, records) = read_selected(&cfg).unwrap().unwrap();

    assert_eq!(records[0].name, "alpha");
    fs::write(&installed, b"invalid sqlite database").unwrap();
    let error = read_selected(&cfg).unwrap_err();
    assert!(error.contains(&installed.display().to_string()), "{error}");
}

#[test]
fn previous_default_is_migrated_to_new_default_with_metadata_and_vectors_reused() {
    // Incremental build publishes the renamed default while preserving the old file and reusable data.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "body");
    let mut cfg = config(&root);
    cfg.output = None;
    cfg.description = Some("preserved description".into());
    let mut provider = FakeEmbedder::default();
    rebuild(&cfg, false, &mut provider).unwrap();

    let current = root.path().join("skill-finder.index.sqlite");
    let previous = root.path().join("skill-index.sqlite");
    fs::copy(&current, &previous).unwrap();
    fs::remove_file(&current).unwrap();
    let previous_bytes = fs::read(&previous).unwrap();
    cfg.description = None;
    let before_calls = provider.calls;

    rebuild(&cfg, false, &mut provider).unwrap();

    assert_eq!(provider.calls, before_calls);
    assert_eq!(fs::read(&previous).unwrap(), previous_bytes);
    let (manifest, records) = read_selected(&cfg).unwrap().unwrap();
    assert_eq!(
        manifest.description.as_deref(),
        Some("preserved description")
    );
    assert_eq!(records[0].name, "alpha");
    assert!(current.exists());
}

#[derive(Default)]
struct FakeEmbedder {
    calls: usize,
    inputs: Vec<String>,
    fail_on: Option<String>,
    lock_path: Option<PathBuf>,
    lock_on_call: Option<usize>,
    locked_file: Option<fs::File>,
}

impl Embedder for FakeEmbedder {
    fn embed(&mut self, text: &str) -> Result<Vec<f32>, String> {
        self.calls += 1;
        self.inputs.push(text.to_string());
        if self.lock_on_call == Some(self.calls) {
            self.lock_open_file();
        }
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

impl FakeEmbedder {
    #[cfg(windows)]
    fn lock_open_file(&mut self) {
        use std::os::windows::fs::OpenOptionsExt;
        let path = self.lock_path.as_ref().unwrap();
        self.locked_file = Some(
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .share_mode(0)
                .open(path)
                .unwrap(),
        );
    }

    #[cfg(not(windows))]
    fn lock_open_file(&mut self) {}
}

fn config(root: &TempDir) -> Config {
    Config {
        output: Some(root.path().join(".index/data/index.sqlite")),
        description: None,
        installation_root: root.path().to_path_buf(),
        skills: SkillsConfig {
            root: root.path().to_path_buf(),
            discovery_depth: 0,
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

fn write_skill(root: &TempDir, folder: &str, name: &str, body: &str) {
    let dir = root.path().join(folder);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {name} description\n---\n{body}\n"),
    )
    .unwrap();
}

fn data(root: &TempDir) -> std::path::PathBuf {
    root.path().join(".index/data")
}

fn set_metadata(path: &std::path::Path, key: &str, value: serde_json::Value) {
    let connection = Connection::open(path).unwrap();
    connection
        .execute(
            "UPDATE metadata SET value = ?1 WHERE key = ?2",
            params![value.to_string(), key],
        )
        .unwrap();
}

fn snapshot(
    path: &std::path::Path,
) -> (
    skill_indexer::index::Manifest,
    Vec<skill_indexer::index::SkillRecord>,
) {
    read_snapshot(path).unwrap().unwrap()
}

fn absolute_skill_path(root: &TempDir, relative: &str) -> String {
    root.path()
        .join(relative)
        .to_string_lossy()
        .replace('\\', "/")
}

#[test]
fn changed_skills_use_batches_and_unchanged_records_skip_the_provider() {
    // A batch provider must be called once per configured chunk, never once per skill.
    struct BatchOnly {
        calls: usize,
    }
    impl Embedder for BatchOnly {
        fn embed(&mut self, _: &str) -> Result<Vec<f32>, String> {
            panic!("single embedding was used")
        }
        fn embed_batch(&mut self, texts: &[String]) -> Vec<Result<Vec<f32>, String>> {
            self.calls += 1;
            assert!(texts.iter().all(|text| text.starts_with("document: ")));
            texts.iter().map(|_| Ok(vec![1.0, 2.0])).collect()
        }
    }
    let root = TempDir::new().unwrap();
    for name in ["alpha", "beta", "gamma"] {
        write_skill(&root, name, name, "body");
    }
    let mut cfg = config(&root);
    cfg.embedding.options.batch_size = 2;
    cfg.embedding.options.document_prefix = "document: ".into();
    let mut provider = BatchOnly { calls: 0 };
    assert_eq!(rebuild(&cfg, false, &mut provider).unwrap().embedded, 3);
    assert_eq!(provider.calls, 2);
    assert_eq!(rebuild(&cfg, false, &mut provider).unwrap().embedded, 0);
    assert_eq!(provider.calls, 2);
    let (_, records) = read_snapshot(&data(&root)).unwrap().unwrap();
    assert!(
        records
            .iter()
            .all(|record| record.embedding_text.starts_with("document: "))
    );
}

#[test]
fn published_paths_and_digest_keys_are_absolute_and_reuse_unchanged_vectors() {
    // Persist absolute slash-normalized paths consistently and use them for incremental reuse.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha body");
    write_skill(&root, "nested/beta", "beta", "beta body");
    let config = config(&root);
    let mut embedder = FakeEmbedder::default();

    let built = rebuild(&config, false, &mut embedder).unwrap();
    let (_, records) = read_snapshot(&data(&root)).unwrap().unwrap();
    let paths = records
        .iter()
        .map(|record| record.file.clone())
        .collect::<std::collections::BTreeSet<_>>();
    let expected = [
        absolute_skill_path(&root, "alpha/SKILL.md"),
        absolute_skill_path(&root, "nested/beta/SKILL.md"),
    ]
    .into_iter()
    .collect::<std::collections::BTreeSet<_>>();

    assert_eq!(paths, expected);
    assert_eq!(
        built
            .manifest
            .file_md5
            .keys()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>(),
        expected
    );
    assert_eq!(rebuild(&config, false, &mut embedder).unwrap().embedded, 0);
}

#[test]
fn embedding_input_is_persisted_exactly_and_retained_on_reuse() {
    // A single configured prefix and normalized description are the complete provider input.
    let root = TempDir::new().unwrap();
    fs::create_dir_all(root.path().join("alpha")).unwrap();
    fs::write(
        root.path().join("alpha/SKILL.md"),
        "---\nname: alpha\ndescription: Review Rust **code**\n---\nBody must not appear.\n",
    )
    .unwrap();
    let mut config = config(&root);
    config.embedding.options.document_prefix = "document: ".into();
    let mut embedder = FakeEmbedder::default();
    rebuild(&config, false, &mut embedder).unwrap();
    let expected = "document: review rust code";
    let (_, first) = snapshot(&config.index_path());

    assert_eq!(embedder.inputs, vec![expected.to_owned()]);
    assert_eq!(first[0].embedding_text, expected);
    assert_eq!(rebuild(&config, false, &mut embedder).unwrap().embedded, 0);
    let (_, reused) = snapshot(&config.index_path());
    assert_eq!(reused[0].embedding_text, embedder.inputs[0]);
    assert_eq!(embedder.inputs.len(), 1);
}

#[test]
fn version_one_snapshot_forces_full_rebuild_with_unchanged_digests() {
    // Version-one vectors cannot be reused after the description-only input change.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha body");
    write_skill(&root, "beta", "beta", "beta body");
    let config = config(&root);
    let mut embedder = FakeEmbedder::default();
    rebuild(&config, false, &mut embedder).unwrap();
    let path = config.index_path();
    assert_eq!(
        read_snapshot(&path)
            .unwrap()
            .unwrap()
            .0
            .embedding_parameters["preprocessing_version"],
        2
    );
    let prior_digests = snapshot(&path).0.file_md5;
    legacy_pair(&root);
    let manifest_path = data(&root).join("manifest.json");
    let mut legacy_manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    let mut identity = legacy_manifest["embedding_parameters"].clone();
    identity["preprocessing_version"] = json!(1);
    legacy_manifest["embedding_parameters"] = identity;
    fs::write(
        &manifest_path,
        serde_json::to_vec(&legacy_manifest).unwrap(),
    )
    .unwrap();
    assert_eq!(
        read_snapshot(&data(&root))
            .unwrap()
            .unwrap()
            .0
            .embedding_parameters["preprocessing_version"],
        1
    );
    let mut config = config;
    config.output = None;

    let upgraded = rebuild(&config, false, &mut embedder).unwrap();

    assert_eq!(upgraded.embedded, 2);
    assert_eq!(embedder.inputs.len(), 4);
    assert_eq!(
        upgraded.manifest.embedding_parameters["preprocessing_version"],
        2
    );
    assert_eq!(upgraded.manifest.file_md5, prior_digests);
}

#[test]
fn rebuild_reuses_unchanged_vectors_and_tracks_source_changes_and_removals() {
    // Only new or byte-changed skill files are embedded on an incremental build.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha body");
    write_skill(&root, "beta", "beta", "beta body");
    let config = config(&root);
    let mut embedder = FakeEmbedder::default();

    let first = rebuild(&config, false, &mut embedder).unwrap();
    assert_eq!(first.embedded, 2);
    assert_eq!(embedder.calls, 2);
    let alpha_md = root.path().join("alpha/SKILL.md");
    fs::write(&alpha_md, fs::read(&alpha_md).unwrap()).unwrap();
    let timestamp = SystemTime::now() + Duration::from_secs(180);
    fs::File::options()
        .write(true)
        .open(&alpha_md)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(timestamp))
        .unwrap();
    assert_eq!(rebuild(&config, false, &mut embedder).unwrap().embedded, 0);
    assert_eq!(embedder.calls, 2);

    write_skill(&root, "alpha", "alpha", "changed body");
    fs::remove_dir_all(root.path().join("beta")).unwrap();
    let third = rebuild(&config, false, &mut embedder).unwrap();
    assert_eq!(third.embedded, 1);
    let (_, records) = read_snapshot(&data(&root)).unwrap().unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].file,
        absolute_skill_path(&root, "alpha/SKILL.md")
    );
    assert!(
        !third
            .manifest
            .file_md5
            .contains_key(&absolute_skill_path(&root, "beta/SKILL.md"))
    );
}

#[test]
fn force_and_embedding_identity_changes_recompute_every_skill() {
    // A force flag or changed provider identity invalidates every cached vector.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha body");
    write_skill(&root, "beta", "beta", "beta body");
    let mut config = config(&root);
    let mut embedder = FakeEmbedder::default();
    rebuild(&config, false, &mut embedder).unwrap();
    assert_eq!(rebuild(&config, true, &mut embedder).unwrap().embedded, 2);
    config.embedding.model = "changed-model".into();
    assert_eq!(rebuild(&config, false, &mut embedder).unwrap().embedded, 2);
}

#[test]
fn embedding_failure_preserves_previous_index() {
    // A single failed vector aborts publication and preserves the prior self-contained file.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha body");
    let config = config(&root);
    let mut embedder = FakeEmbedder::default();
    rebuild(&config, false, &mut embedder).unwrap();
    let old_index = fs::read(config.index_path()).unwrap();
    fs::write(
        root.path().join("alpha/SKILL.md"),
        "---\nname: alpha\ndescription: failure description\n---\nBody is irrelevant.\n",
    )
    .unwrap();
    embedder.fail_on = Some("failure".into());

    let error = rebuild(&config, false, &mut embedder).unwrap_err();

    assert!(error.contains("1 of 1 skills could not be embedded"));
    assert_eq!(fs::read(config.index_path()).unwrap(), old_index);
}

#[test]
fn empty_or_all_invalid_discovery_fails_without_replacing_existing_index() {
    // No valid skills is a hard failure that preserves any prior complete index.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha body");
    let config = config(&root);
    let mut embedder = FakeEmbedder::default();
    rebuild(&config, false, &mut embedder).unwrap();
    let prior = fs::read(config.index_path()).unwrap();
    fs::remove_dir_all(root.path().join("alpha")).unwrap();

    let error = rebuild(&config, false, &mut embedder).unwrap_err();

    assert!(error.contains("No valid skills were found under"));
    assert_eq!(fs::read(config.index_path()).unwrap(), prior);
}

#[test]
fn excluded_skills_are_removed_and_classifications_are_published() {
    // Valid nested and duplicate records remain visible, while excluded paths disappear.
    let root = TempDir::new().unwrap();
    write_skill(&root, "same", "same", "plain body");
    write_skill(&root, "nested/same", "same", "nested body");
    write_skill(&root, "excluded", "excluded", "excluded body");
    let mut config = config(&root);
    config.skills.exclude_paths = vec!["excluded/**".into()];
    let mut embedder = FakeEmbedder::default();

    let build = rebuild(&config, false, &mut embedder).unwrap();
    let (_, records) = read_snapshot(&data(&root)).unwrap().unwrap();

    assert_eq!(build.nested, 1);
    assert_eq!(build.duplicate, 1);
    assert_eq!(records.len(), 2);
    assert!(
        records
            .iter()
            .any(|record| record.nested && record.duplicate)
    );
    assert!(
        !records
            .iter()
            .any(|record| record.file == absolute_skill_path(&root, "excluded/SKILL.md"))
    );
}

#[test]
fn snapshot_rejects_corrupt_data_and_rebuild_recovers_schema_mismatch() {
    // Corrupt current-schema data is rejected; an older schema triggers a complete rebuild.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha body");
    let config = config(&root);
    let mut embedder = FakeEmbedder::default();
    rebuild(&config, false, &mut embedder).unwrap();
    let manifest_path = config.index_path();
    Connection::open(&manifest_path)
        .unwrap()
        .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
    assert!(
        read_snapshot(&data(&root))
            .unwrap_err()
            .contains("schema version")
    );
    assert_eq!(rebuild(&config, false, &mut embedder).unwrap().embedded, 1);

    Connection::open(&manifest_path)
        .unwrap()
        .execute("UPDATE skills SET description = 'tampered'", [])
        .unwrap();
    assert!(read_snapshot(&data(&root)).is_err());
    let bad_index = fs::read(&manifest_path).unwrap();
    assert!(rebuild(&config, false, &mut embedder).is_err());
    assert_eq!(fs::read(&manifest_path).unwrap(), bad_index);
}

#[cfg(windows)]
#[test]
fn completion_log_failure_after_publication_returns_success_with_snapshot() {
    // A locked log after commit must not report the successfully published rebuild as failed.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "initial body");
    let config = config(&root);
    let mut embedder = FakeEmbedder::default();
    rebuild(&config, false, &mut embedder).unwrap();
    fs::write(
        root.path().join("alpha/SKILL.md"),
        "---\nname: alpha\ndescription: changed description\n---\nBody is irrelevant.\n",
    )
    .unwrap();
    embedder.lock_path =
        Some(skill_indexer::publication::state_dir(&config.index_path()).join("index.log"));
    embedder.lock_on_call = Some(embedder.calls + 1);

    let result = rebuild(&config, false, &mut embedder);

    assert!(result.is_ok());
    let (_, records) = read_snapshot(&data(&root)).unwrap().unwrap();
    assert!(records[0].embedding[0] > 1.0);
}

#[cfg(windows)]
#[test]
fn locked_index_preserves_previous_snapshot() {
    // A reader denying replacement keeps the previous single-file snapshot intact.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "initial body");
    let config = config(&root);
    let mut embedder = FakeEmbedder::default();
    rebuild(&config, false, &mut embedder).unwrap();
    let old_index = fs::read(config.index_path()).unwrap();
    let graph = config.index_path();
    fs::write(
        root.path().join("alpha/SKILL.md"),
        "---\nname: alpha\ndescription: changed description\n---\nBody is irrelevant.\n",
    )
    .unwrap();
    embedder.lock_path = Some(graph);
    embedder.lock_on_call = Some(embedder.calls + 1);

    let error = rebuild(&config, false, &mut embedder).unwrap_err();

    assert!(error.contains("index.sqlite"));
    drop(embedder);
    assert_eq!(fs::read(config.index_path()).unwrap(), old_index);
}

#[test]
fn sqlite_rejects_duplicate_record_paths() {
    // The database unique key prevents two skills from claiming the same source path.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha body");
    let config = config(&root);
    let mut embedder = FakeEmbedder::default();
    rebuild(&config, false, &mut embedder).unwrap();
    let path = config.index_path();
    let connection = Connection::open(&path).unwrap();
    let error = connection
        .execute(
            "INSERT INTO skills(skill_id,name,description,file,embedding_text,nested,duplicate) SELECT 99,name,description,file,embedding_text,nested,duplicate FROM skills WHERE skill_id=1",
            [],
        )
        .unwrap_err();

    assert!(error.to_string().contains("UNIQUE constraint failed"));
    assert_eq!(snapshot(&path).1.len(), 1);
}

#[test]
fn legacy_relative_schema_one_snapshot_rebuilds_with_absolute_paths() {
    // Relative paths from existing unpublished schema-one indexes require full migration.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha body");
    let mut config = config(&root);
    let mut embedder = FakeEmbedder::default();
    rebuild(&config, false, &mut embedder).unwrap();
    legacy_pair(&root);
    let skills_path = data(&root).join("skills.json");
    let manifest_path = data(&root).join("manifest.json");
    let mut skills: serde_json::Value =
        serde_json::from_slice(&fs::read(&skills_path).unwrap()).unwrap();
    skills[0]["file"] = json!("alpha/SKILL.md");
    let skills_bytes = serde_json::to_vec_pretty(&skills).unwrap();
    fs::write(&skills_path, &skills_bytes).unwrap();
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    let digest = manifest["file_md5"][absolute_skill_path(&root, "alpha/SKILL.md")].clone();
    manifest["file_md5"] = json!({"alpha/SKILL.md": digest});
    manifest["skills_md5"] = json!(format!("{:x}", md5::compute(&skills_bytes)));
    fs::write(
        &manifest_path,
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
    config.output = None;

    let migrated = rebuild(&config, false, &mut embedder).unwrap();
    let (_, records) = read_snapshot(&config.index_path()).unwrap().unwrap();

    assert_eq!(migrated.embedded, 1);
    assert_eq!(
        records[0].file,
        absolute_skill_path(&root, "alpha/SKILL.md")
    );
}

#[test]
fn legacy_schema_one_snapshot_without_embedding_text_rebuilds_full() {
    // A schema-one snapshot missing provider input text must not reuse its cached vector.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha body");
    let mut config = config(&root);
    let mut embedder = FakeEmbedder::default();
    rebuild(&config, false, &mut embedder).unwrap();
    legacy_pair(&root);
    let skills_path = data(&root).join("skills.json");
    let manifest_path = data(&root).join("manifest.json");
    let mut skills: serde_json::Value =
        serde_json::from_slice(&fs::read(&skills_path).unwrap()).unwrap();
    skills[0].as_object_mut().unwrap().remove("embedding_text");
    let skills_bytes = serde_json::to_vec_pretty(&skills).unwrap();
    fs::write(&skills_path, &skills_bytes).unwrap();
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["skills_md5"] = json!(format!("{:x}", md5::compute(&skills_bytes)));
    fs::write(
        &manifest_path,
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
    config.output = None;

    let read_error = read_snapshot(&data(&root)).unwrap_err();
    let migrated = rebuild(&config, false, &mut embedder).unwrap();
    read_snapshot(&config.index_path()).unwrap().unwrap();
    let (_, migrated_records) = snapshot(&config.index_path());

    assert!(read_error.contains("embedding text"));
    assert_eq!(migrated.embedded, 1);
    assert!(!migrated_records[0].embedding_text.is_empty());
}

#[test]
fn snapshot_rejects_vector_profile_dimension_mismatch() {
    // The resolved vector dimensions must match stored vectors and their retrieval profile.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha body");
    write_skill(&root, "beta", "beta", "beta body");
    let config = config(&root);
    let mut embedder = FakeEmbedder::default();
    rebuild(&config, false, &mut embedder).unwrap();
    let path = config.index_path();
    set_metadata(
        &path,
        "retrieval_profile",
        json!({"version":1,"representation":"dense_f32","dimensions":3,"metric":"cosine","aggregation":"single_vector","lexical_tokenizer":"unicode61","preprocessing_version":2}),
    );

    assert!(read_snapshot(&path).is_err());
}

fn legacy_pair(root: &TempDir) {
    let path = config(root).index_path();
    let (mut manifest, records) = snapshot(&path);
    manifest.schema_version = 2;
    let bytes = serde_json::to_vec(&records).unwrap();
    manifest.skills_md5 = format!("{:x}", md5::compute(&bytes));
    fs::write(data(root).join("skills.json"), bytes).unwrap();
    fs::write(
        data(root).join("manifest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    fs::remove_file(path).unwrap();
}

#[test]
fn selected_outputs_keep_distinct_spaces() {
    // Both spaces retain their own incremental vectors, diagnostics and default isolation.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "body");
    let mut first = config(&root);
    first.output = Some(root.path().join("outputs/a.sqlite"));
    let mut second = first.clone();
    second.output = Some(root.path().join("outputs/b.sqlite"));
    second.embedding.model = "another-encoder".into();
    second.embedding.options.query_prefix = Some("query: ".into());
    let mut encoder = FakeEmbedder::default();
    rebuild(&first, false, &mut encoder).unwrap();
    let first_bytes = fs::read(first.index_path()).unwrap();
    rebuild(&second, false, &mut encoder).unwrap();
    let second_bytes = fs::read(second.index_path()).unwrap();
    assert_eq!(fs::read(first.index_path()).unwrap(), first_bytes);
    assert_eq!(rebuild(&first, false, &mut encoder).unwrap().embedded, 0);
    assert_eq!(fs::read(second.index_path()).unwrap(), second_bytes);
    for config in [&first, &second] {
        let (_, records) = read_snapshot(&config.index_path()).unwrap().unwrap();
        assert_eq!(records.len(), 1);
        assert!(
            skill_indexer::publication::state_dir(&config.index_path())
                .join("index.log")
                .exists()
        );
    }
    assert!(!data(&root).join("index.json").exists());
    assert!(!root.path().join("outputs/manifest.json").exists());
}

#[test]
fn envelope_dimension_must_match_records() {
    // Self-contained metadata cannot promise a different space from its stored vectors.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "body");
    let config = config(&root);
    rebuild(&config, false, &mut FakeEmbedder::default()).unwrap();
    let path = config.index_path();
    let original_identity = snapshot(&path).0.embedding_parameters;
    for changes in [json!({"dimensions":7}), json!({"preprocessing_version":99})] {
        let mut value = original_identity.clone();
        for (key, value_new) in changes.as_object().unwrap() {
            value[key] = value_new.clone();
        }
        set_metadata(&path, "embedding_parameters", value.clone());
        assert!(
            read_snapshot(&path).is_err(),
            "invalid metadata accepted: {changes}"
        );
        set_metadata(&path, "embedding_parameters", original_identity.clone());
    }
}

#[test]
fn valid_legacy_pair_migrates_without_reembedding() {
    // Moving metadata and records into one artifact does not change their embedding space.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "body");
    let mut config = config(&root);
    let mut encoder = FakeEmbedder::default();
    rebuild(&config, false, &mut encoder).unwrap();
    legacy_pair(&root);
    let legacy = fs::read(data(&root).join("skills.json")).unwrap();
    config.output = None;
    let migrated = rebuild(&config, false, &mut encoder).unwrap();
    assert_eq!(migrated.embedded, 0);
    assert_eq!(migrated.manifest.schema_version, SCHEMA_VERSION);
    assert_eq!(fs::read(data(&root).join("skills.json")).unwrap(), legacy);
    assert!(config.index_path().is_file());
}

#[test]
fn database_rejects_metadata_without_dictionary_entry() {
    // Every stored metadata value must be declared in the metadata key dictionary.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "body");
    let config = config(&root);
    rebuild(&config, false, &mut FakeEmbedder::default()).unwrap();
    let path = config.index_path();
    let error = Connection::open(&path)
        .unwrap()
        .execute(
            "INSERT INTO metadata(key,value) VALUES('undocumented','true')",
            [],
        )
        .unwrap_err();

    assert!(error.to_string().contains("FOREIGN KEY constraint failed"));
    assert_eq!(snapshot(&path).1.len(), 1);
}
