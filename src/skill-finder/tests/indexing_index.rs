use skill_finder::indexing as skill_indexer;

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use rusqlite::{Connection, params};
use serde_json::json;
use skill_indexer::config::{Config, SkillsConfig};
use skill_indexer::embed::Embedder;
use skill_indexer::index::{SCHEMA_VERSION, build, read_snapshot};
use tempfile::TempDir;

#[test]
fn invalid_vectors_have_no_reported_size() {
    // A rejected encoder vector is not an available vector for summary dimensions.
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
        skill_indexer::index::build_with_stats(&config(&root), &mut InvalidVector, &mut stats)
            .is_err()
    );
    assert_eq!(stats.attempted, 1);
    assert_eq!(stats.vector_length, None);
}

#[test]
fn rebuild_stats_reset_between_runs() {
    // Reusing a measurements object must not carry failed attempts or old timing into later runs.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "body");
    let cfg = config(&root);
    let mut encoder = FakeEmbedder {
        fail_on: Some("alpha".into()),
        ..Default::default()
    };
    let mut stats = skill_indexer::summary::RebuildStats::default();
    assert!(skill_indexer::index::build_with_stats(&cfg, &mut encoder, &mut stats).is_err());
    assert_eq!((stats.attempted, stats.reused), (1, 0));
    encoder.fail_on = None;
    skill_indexer::index::build_with_stats(&cfg, &mut encoder, &mut stats).unwrap();
    assert_eq!((stats.attempted, stats.reused), (1, 0));
    assert_eq!(stats.vector_length, Some(768));
    let calls = encoder.calls;
    skill_indexer::index::build_with_stats(&cfg, &mut encoder, &mut stats).unwrap();
    assert_eq!((stats.attempted, stats.reused), (0, 1));
    assert_eq!(encoder.calls, calls);
    assert!(stats.render().contains("n/a (no skills embedded)"));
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
            return Err("injected encoder failure".into());
        }
        Ok(vec![self.calls as f32; 768])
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
        output: Some(root.path().join("skill-finder.index.sqlite")),
        description: None,
        log: Some(
            root.path()
                .join("skill-finder.index.sqlite.state/index.log"),
        ),
        verbose: false,
        extra_roots: vec![],
        skills: SkillsConfig {
            root: root.path().to_path_buf(),
            discovery_depth: 0,
            exclude_paths: Vec::new(),
            include_dirs: Vec::new(),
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
    root.path().join("skill-finder.index.sqlite")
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
fn changed_skills_use_batches_and_unchanged_records_skip_the_encoder() {
    // Changed skills are batched. An unchanged index makes no encoder calls.
    struct BatchOnly {
        calls: usize,
    }
    impl Embedder for BatchOnly {
        fn embed(&mut self, _: &str) -> Result<Vec<f32>, String> {
            panic!("single embedding was used")
        }
        fn embed_batch(&mut self, texts: &[String]) -> Vec<Result<Vec<f32>, String>> {
            self.calls += 1;
            assert!(texts.iter().all(|text| text.ends_with(" description")));
            texts.iter().map(|_| Ok(vec![2.0; 768])).collect()
        }
    }
    let root = TempDir::new().unwrap();
    for name in ["alpha", "beta", "gamma"] {
        write_skill(&root, name, name, "body");
    }
    let cfg = config(&root);
    let mut encoder = BatchOnly { calls: 0 };
    assert_eq!(build(&cfg, &mut encoder).unwrap().embedded, 3);
    assert_eq!(encoder.calls, 1);
    assert_eq!(build(&cfg, &mut encoder).unwrap().embedded, 0);
    assert_eq!(encoder.calls, 1);
    let (_, records) = read_snapshot(&data(&root)).unwrap().unwrap();
    assert!(
        records
            .iter()
            .all(|record| record.embedding_text.ends_with(" description"))
    );
}

#[test]
fn published_paths_are_absolute_and_reuse_unchanged_vectors() {
    // Persist absolute slash-normalized paths consistently and use them for incremental reuse.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha body");
    write_skill(&root, "nested/beta", "beta", "beta body");
    let config = config(&root);
    let mut embedder = FakeEmbedder::default();

    build(&config, &mut embedder).unwrap();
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
    assert_eq!(build(&config, &mut embedder).unwrap().embedded, 0);
}

#[test]
fn embedding_input_is_persisted_exactly_and_retained_on_reuse() {
    // The normalized description is the complete encoder input.
    let root = TempDir::new().unwrap();
    fs::create_dir_all(root.path().join("alpha")).unwrap();
    fs::write(
        root.path().join("alpha/SKILL.md"),
        "---\nname: alpha\ndescription: Review Rust **code**\n---\nBody must not appear.\n",
    )
    .unwrap();
    let config = config(&root);
    let mut embedder = FakeEmbedder::default();
    build(&config, &mut embedder).unwrap();
    let expected = "review rust code";
    let (_, first) = snapshot(&config.index_path());

    assert_eq!(embedder.inputs, vec![expected.to_owned()]);
    assert_eq!(first[0].embedding_text, expected);
    assert_eq!(build(&config, &mut embedder).unwrap().embedded, 0);
    let (_, reused) = snapshot(&config.index_path());
    assert_eq!(reused[0].embedding_text, embedder.inputs[0]);
    assert_eq!(embedder.inputs.len(), 1);
}

#[test]
fn build_reuses_unchanged_vectors_and_tracks_source_changes_and_removals() {
    // A body or timestamp change leaves the prepared description and vector unchanged.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha body");
    write_skill(&root, "beta", "beta", "beta body");
    let config = config(&root);
    let mut embedder = FakeEmbedder::default();

    let first = build(&config, &mut embedder).unwrap();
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
    assert_eq!(build(&config, &mut embedder).unwrap().embedded, 0);
    assert_eq!(embedder.calls, 2);

    write_skill(&root, "alpha", "alpha", "changed body");
    fs::remove_dir_all(root.path().join("beta")).unwrap();
    let third = build(&config, &mut embedder).unwrap();
    assert_eq!(third.embedded, 0);
    let (_, records) = read_snapshot(&data(&root)).unwrap().unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].file,
        absolute_skill_path(&root, "alpha/SKILL.md")
    );
}

#[test]
fn cosmetic_description_edits_keep_the_vector_and_save_the_new_text() {
    // Punctuation and spacing are ignored for reuse while the new display text is published.
    let root = TempDir::new().unwrap();
    let skill = root.path().join("alpha/SKILL.md");
    fs::create_dir_all(skill.parent().unwrap()).unwrap();
    fs::write(
        &skill,
        "---\nname: alpha\ndescription: Review Rust code!\n---\n",
    )
    .unwrap();
    let config = config(&root);
    let mut embedder = FakeEmbedder::default();
    build(&config, &mut embedder).unwrap();
    let before = snapshot(&config.index_path()).1.remove(0);
    fs::write(
        &skill,
        "---\nname: alpha\ndescription: review  rust-code\n---\n",
    )
    .unwrap();

    assert_eq!(build(&config, &mut embedder).unwrap().embedded, 0);
    let after = snapshot(&config.index_path()).1.remove(0);
    assert_eq!(after.description, "review  rust-code");
    assert_eq!(after.embedding_text, "review rust-code");
    assert_eq!(after.embedding, before.embedding);
    assert_eq!(embedder.inputs.len(), 1);
}

#[test]
fn published_schema_omits_digests() {
    // Fresh schema 1 has no storage for source digests.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "body");
    let config = config(&root);
    build(&config, &mut FakeEmbedder::default()).unwrap();
    let conn = rusqlite::Connection::open(config.index_path()).unwrap();
    let exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='source_digests')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!exists);
}

#[test]
fn embedding_identity_changes_recompute_every_skill() {
    // A different recorded encoder identity invalidates every cached vector.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha body");
    write_skill(&root, "beta", "beta", "beta body");
    let config = config(&root);
    let mut embedder = FakeEmbedder::default();
    build(&config, &mut embedder).unwrap();
    let path = config.index_path();
    let mut identity = snapshot(&path).0.embedding_parameters;
    identity["model"] = json!("another-fixture-encoder");
    set_metadata(&path, "embedding_parameters", identity);
    assert_eq!(build(&config, &mut embedder).unwrap().embedded, 2);
    assert_eq!(snapshot(&path).0.embedding_parameters, config.identity());
}

#[test]
fn embedding_failure_preserves_previous_index() {
    // A single failed vector aborts publication and preserves the prior self-contained file.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha body");
    let config = config(&root);
    let mut embedder = FakeEmbedder::default();
    build(&config, &mut embedder).unwrap();
    let old_index = fs::read(config.index_path()).unwrap();
    fs::write(
        root.path().join("alpha/SKILL.md"),
        "---\nname: alpha\ndescription: failure description\n---\nBody is irrelevant.\n",
    )
    .unwrap();
    embedder.fail_on = Some("failure".into());

    let error = build(&config, &mut embedder).unwrap_err();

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
    build(&config, &mut embedder).unwrap();
    let prior = fs::read(config.index_path()).unwrap();
    fs::remove_dir_all(root.path().join("alpha")).unwrap();

    let error = build(&config, &mut embedder).unwrap_err();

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

    let build = build(&config, &mut embedder).unwrap();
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
fn build_repairs_corrupt_data_and_unsupported_schema() {
    // Corrupt current-schema data is rejected; an incompatible schema triggers full recomputation.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha body");
    let config = config(&root);
    let mut embedder = FakeEmbedder::default();
    build(&config, &mut embedder).unwrap();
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
    assert_eq!(build(&config, &mut embedder).unwrap().embedded, 1);

    Connection::open(&manifest_path)
        .unwrap()
        .execute("UPDATE skills SET description = ''", [])
        .unwrap();
    assert!(read_snapshot(&data(&root)).is_err());
    assert_eq!(build(&config, &mut embedder).unwrap().embedded, 1);
    assert!(read_snapshot(&manifest_path).is_ok());
}

#[cfg(windows)]
#[test]
fn completion_log_failure_after_publication_returns_success_with_snapshot() {
    // A locked log after commit must not report the successfully published rebuild as failed.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "initial body");
    let config = config(&root);
    let mut embedder = FakeEmbedder::default();
    build(&config, &mut embedder).unwrap();
    fs::write(
        root.path().join("alpha/SKILL.md"),
        "---\nname: alpha\ndescription: changed description\n---\nBody is irrelevant.\n",
    )
    .unwrap();
    embedder.lock_path =
        Some(skill_indexer::publication::state_dir(&config.index_path()).join("index.log"));
    embedder.lock_on_call = Some(embedder.calls + 1);

    let result = build(&config, &mut embedder);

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
    build(&config, &mut embedder).unwrap();
    let old_index = fs::read(config.index_path()).unwrap();
    let graph = config.index_path();
    fs::write(
        root.path().join("alpha/SKILL.md"),
        "---\nname: alpha\ndescription: changed description\n---\nBody is irrelevant.\n",
    )
    .unwrap();
    embedder.lock_path = Some(graph);
    embedder.lock_on_call = Some(embedder.calls + 1);

    let error = build(&config, &mut embedder).unwrap_err();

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
    build(&config, &mut embedder).unwrap();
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
fn snapshot_rejects_vector_profile_dimension_mismatch() {
    // The resolved vector dimensions must match stored vectors and their retrieval profile.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "alpha body");
    write_skill(&root, "beta", "beta", "beta body");
    let config = config(&root);
    let mut embedder = FakeEmbedder::default();
    build(&config, &mut embedder).unwrap();
    let path = config.index_path();
    set_metadata(
        &path,
        "retrieval_profile",
        json!({"version":1,"representation":"dense_f32","dimensions":3,"metric":"cosine","aggregation":"single_vector","preprocessing_version":2}),
    );

    assert!(read_snapshot(&path).is_err());
}

#[test]
fn selected_outputs_keep_independent_snapshots() {
    // Both outputs retain their own incremental vectors and diagnostic state.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "body");
    let mut first = config(&root);
    first.output = Some(root.path().join("outputs/a.sqlite"));
    first.log = Some(skill_indexer::publication::state_dir(&first.index_path()).join("index.log"));
    let mut second = first.clone();
    second.output = Some(root.path().join("outputs/b.sqlite"));
    second.log =
        Some(skill_indexer::publication::state_dir(&second.index_path()).join("index.log"));
    let mut encoder = FakeEmbedder::default();
    build(&first, &mut encoder).unwrap();
    let first_bytes = fs::read(first.index_path()).unwrap();
    build(&second, &mut encoder).unwrap();
    let second_bytes = fs::read(second.index_path()).unwrap();
    assert_eq!(fs::read(first.index_path()).unwrap(), first_bytes);
    assert_eq!(build(&first, &mut encoder).unwrap().embedded, 0);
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
}

#[test]
fn envelope_dimension_must_match_records() {
    // Self-contained metadata cannot promise a different space from its stored vectors.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "body");
    let config = config(&root);
    build(&config, &mut FakeEmbedder::default()).unwrap();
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
fn database_rejects_metadata_without_dictionary_entry() {
    // Every stored metadata value must be declared in the metadata key dictionary.
    let root = TempDir::new().unwrap();
    write_skill(&root, "alpha", "alpha", "body");
    let config = config(&root);
    build(&config, &mut FakeEmbedder::default()).unwrap();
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
