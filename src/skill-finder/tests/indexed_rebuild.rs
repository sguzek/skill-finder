use rusqlite::Connection;
use serde_json::json;
use skill_finder::indexing::{
    config::{Config, Overrides},
    database,
    embed::Embedder,
    index::{Manifest, SCHEMA_VERSION, SkillRecord, build, reembed_existing},
    summary::RebuildStats,
};
use std::{
    fs,
    path::Path,
    process::{Command, Output, Stdio},
};

fn fixture(root: &Path, path: &Path) -> (Manifest, Vec<SkillRecord>) {
    let records = [("review", None), ("scoped", Some("codex"))]
        .into_iter()
        .map(|(name, agent)| SkillRecord {
            name: name.into(),
            description: "Description differs from the stored text".into(),
            embedding_text: format!("stored {name}"),
            file: root
                .join(format!("{name}/SKILL.md"))
                .to_string_lossy()
                .replace('\\', "/"),
            embedding: vec![0.0, 1.0],
            nested: true,
            duplicate: agent.is_some(),
            agent: agent.map(str::to_owned),
        })
        .collect::<Vec<_>>();
    let manifest = Manifest {
        schema_version: SCHEMA_VERSION,
        embedding_parameters: json!({
            "model": "different-fixture-encoder",
            "dimensions": 2,
            "preprocessing_version": 2,
        }),
        built_at: "2026-12-05T00:00:00Z".into(),
        skill_count: records.len(),
        description: Some("Preserved collection".into()),
    };
    let ids = [(records[0].file.clone(), 41), (records[1].file.clone(), 17)].into();
    database::write(path, &manifest, &records, &ids).unwrap();
    (manifest, records)
}

fn run_rebuild(index: &Path, extra: &[&str]) -> Output {
    let config = index.with_file_name("skill-finder.toml");
    // The models folder is `models` beside this configuration file, in the index folder.
    fs::write(&config, "[model]\nlocation = \"models\"\n").unwrap();
    Command::new(env!("CARGO_BIN_EXE_skill-finder"))
        .args(["rebuild", "--config"])
        .arg(config)
        .arg("--index-path")
        .arg(index)
        .args(extra)
        .env_remove("SKILL_ROOT")
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn model_cache_stub(index: &Path) {
    fs::create_dir_all(
        index
            .parent()
            .unwrap()
            .join("models/jinaai_jina-embeddings-v5-text-nano-retrieval"),
    )
    .unwrap();
}

#[derive(Default)]
struct Encoder {
    inputs: Vec<String>,
    fail: bool,
}

impl Embedder for Encoder {
    fn embed(&mut self, text: &str) -> Result<Vec<f32>, String> {
        self.inputs.push(text.to_owned());
        if self.fail {
            return Err("Injected encoder failure. Check the model.".into());
        }
        Ok(vec![self.inputs.len() as f32; 768])
    }
}

fn write_skill(path: &Path, name: &str, description: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        path,
        format!("---\nname: {name}\ndescription: {description}\n---\nBody\n"),
    )
    .unwrap();
}

#[test]
fn rebuild_refreshes_the_reviewed_sources() {
    // Rebuild updates stored descriptions using current rules and ignores new files.
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("skills");
    let index = dir.path().join("selected.sqlite");
    let (_, prior) = fixture(&root, &index);
    let ids = database::skill_ids(&index).unwrap();
    write_skill(Path::new(&prior[0].file), "review", "Audit Rust **code**");
    write_skill(Path::new(&prior[1].file), "scoped", "Scope checks");
    write_skill(&root.join("new/SKILL.md"), "new", "New to the library");
    let mut encoder = Encoder::default();
    let mut stats = RebuildStats::default();

    reembed_existing(&config(&root, &index, None), &mut encoder, &mut stats).unwrap();

    assert_eq!(encoder.inputs, ["audit rust code", "scope checks"]);
    assert_eq!(stats.attempted, 2);
    assert_eq!(stats.reused, 0);
    let (manifest, records) = database::read(&index).unwrap();
    assert_eq!(
        manifest.description.as_deref(),
        Some("Preserved collection")
    );
    assert_eq!(manifest.embedding_parameters["dimensions"], 768);
    assert_eq!(database::skill_ids(&index).unwrap(), ids);
    assert_eq!(records[0].description, "Audit Rust **code**");
    assert_eq!(records[0].embedding_text, "audit rust code");
    assert_eq!(records[0].embedding, vec![1.0; 768]);
    assert_eq!(records[1].agent.as_deref(), Some("codex"));
    assert!(records[1].nested && records[1].duplicate);
    let mut unchanged = Encoder::default();
    reembed_existing(&config(&root, &index, None), &mut unchanged, &mut stats).unwrap();
    assert!(unchanged.inputs.is_empty());
    assert_eq!(stats.reused, 2);

    write_skill(Path::new(&prior[0].file), "review", "New Rust analysis");
    let mut rebuild = config(&root, &index, None);
    rebuild.skills.exclude_paths.push("**/review/**".into());
    reembed_existing(&rebuild, &mut encoder, &mut stats).unwrap();
    assert_eq!(stats.attempted, 1);
    assert_eq!(stats.reused, 1);
    assert_eq!(encoder.inputs.last().unwrap(), "new rust analysis");
    let (_, updated) = database::read(&index).unwrap();
    assert_eq!(updated[0].description, "New Rust analysis");
    assert_eq!(updated[0].embedding_text, "new rust analysis");
    assert_ne!(updated[0].embedding, records[0].embedding);
    assert_eq!(updated[1].embedding, records[1].embedding);

    build(&build_config(&root, &index), &mut encoder).unwrap();
    let (_, after_build) = database::read(&index).unwrap();
    assert!(after_build.iter().any(|record| record.name == "new"));
}

#[test]
fn rebuild_refuses_to_replace_the_index_when_every_source_is_gone() {
    // Losing the entire library leaves the previous SQLite file intact.
    let dir = tempfile::tempdir().unwrap();
    let index = dir.path().join("selected.sqlite");
    fixture(&dir.path().join("unavailable"), &index);
    model_cache_stub(&index);
    let before = fs::read(&index).unwrap();
    let output = run_rebuild(&index, &[]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1), "{stdout}");
    assert!(stdout.lines().any(|line| line == "Failed: No recorded skill is valid any more, so nothing was changed and the previous index was kept. Run: skill-finder build"), "{stdout}");
    assert_eq!(fs::read(&index).unwrap(), before);
}

#[test]
fn rebuild_replaces_old_rules_and_never_decodes_the_old_vectors() {
    // Both identity fields agree under older rules, and only the sources supply new vectors.
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("skills");
    let index = dir.path().join("selected.sqlite");
    let (_, prior) = fixture(&root, &index);
    for record in &prior {
        write_skill(
            Path::new(&record.file),
            &record.name,
            "Current **preparation**",
        );
    }
    let conn = Connection::open(&index).unwrap();
    conn.execute_batch(
        "UPDATE metadata SET value=json_set(value, '$.preprocessing_version', 1)
         WHERE key IN ('embedding_parameters', 'retrieval_profile');",
    )
    .unwrap();
    conn.execute(
        "UPDATE skill_vectors SET embedding=?1 WHERE skill_id=41",
        [f32::NAN.to_le_bytes().repeat(2)],
    )
    .unwrap();
    drop(conn);
    assert!(database::read(&index).is_err());
    let mut encoder = Encoder::default();
    let mut stats = RebuildStats::default();

    reembed_existing(&config(&root, &index, None), &mut encoder, &mut stats).unwrap();

    assert_eq!(
        encoder.inputs,
        ["current preparation", "current preparation"]
    );
    let (manifest, records) = database::read(&index).unwrap();
    assert_eq!(manifest.embedding_parameters["preprocessing_version"], 2);
    assert_eq!(records.len(), 2);
    let (records, _, _) = skill_finder::database::open(&index).unwrap();
    assert_eq!(records.len(), 2);
}

#[test]
fn reprocessed_old_rules_index_can_rank_searches_again() {
    // A preprocessing-only mismatch regenerates every recorded vector under the current identity.
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("skills");
    let index = dir.path().join("selected.sqlite");
    for name in ["alpha", "beta", "gamma"] {
        write_skill(
            &root.join(name).join("SKILL.md"),
            name,
            &format!("Current **{name}** description"),
        );
    }
    let build_config = build_config(&root, &index);
    build(&build_config, &mut Encoder::default()).unwrap();
    let conn = Connection::open(&index).unwrap();
    conn.execute_batch(
        "UPDATE metadata SET value=json_set(value, '$.preprocessing_version', 1)
         WHERE key IN ('embedding_parameters', 'retrieval_profile');
         UPDATE skills SET embedding_text = 'outdated preparation';",
    )
    .unwrap();
    drop(conn);
    let (old, _) = database::read(&index).unwrap();
    assert_eq!(old.embedding_parameters["preprocessing_version"], 1);
    let mut encoder = Encoder::default();
    let mut stats = RebuildStats::default();

    reembed_existing(&config(&root, &index, None), &mut encoder, &mut stats).unwrap();

    assert_eq!(
        encoder.inputs,
        [
            "current alpha description",
            "current beta description",
            "current gamma description",
        ]
    );
    assert_eq!(stats.reused, 0);
    let snapshot = skill_finder::snapshot::load_file(&index).unwrap();
    assert_eq!(snapshot.embedding_parameters, build_config.identity());
    assert_eq!(snapshot.records.len(), 3);
    let fake_query = vec![1.0; 768];
    let results =
        skill_finder::search::rank_query("beta", &fake_query, &snapshot.records, 1).unwrap();
    assert_eq!(results[0].name, "beta");
    assert_eq!(results[0].description, "Current **beta** description");
}

#[test]
fn rebuild_removes_missing_or_invalid_sources_without_reembedding_the_rest() {
    // Only previously recorded, valid sources remain and no model is loaded for equal keys.
    for mode in ["missing", "invalid"] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("skills");
        let index = dir.path().join("selected.sqlite");
        let (_, prior) = fixture(&root, &index);
        for record in &prior {
            write_skill(
                Path::new(&record.file),
                &record.name,
                &record.embedding_text,
            );
        }
        reembed_existing(
            &config(&root, &index, None),
            &mut Encoder::default(),
            &mut RebuildStats::default(),
        )
        .unwrap();
        model_cache_stub(&index);
        let scoped = Path::new(&prior[1].file);
        let expected = if mode == "missing" {
            fs::remove_file(scoped).unwrap();
            format!(
                "Skill \"scoped\" was removed from the index because its file is gone: {}",
                prior[1].file
            )
        } else {
            fs::write(scoped, "No frontmatter.").unwrap();
            format!(
                "Skill \"scoped\" was removed from the index because {} is no longer a valid skill: missing frontmatter",
                prior[1].file
            )
        };
        let output = run_rebuild(&index, &["--summary"]);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(output.status.code(), Some(0), "{stdout}");
        assert!(stdout.lines().any(|line| line == expected), "{stdout}");
        assert!(
            stdout.lines().any(|line| line == "  Attempted skills: 0"),
            "{stdout}"
        );
        let (_, records) = database::read(&index).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].name, "review");
        let log_path = skill_finder::indexing::publication::state_dir(&index).join("index.log");
        let log = fs::read_to_string(&log_path).unwrap();
        assert!(
            log.lines().any(|line| line
                .split_once(" [WARN] ")
                .is_some_and(|(_, text)| text == expected)),
            "{log}"
        );
    }
}

fn config(root: &Path, index: &Path, description: Option<&str>) -> Config {
    let binary = index.with_file_name("skill-finder.exe");
    let resolved = skill_finder::settings::load(&binary, root.to_str(), None, Some(index)).unwrap();
    Config::for_rebuild(&resolved, description)
}

fn build_config(root: &Path, index: &Path) -> Config {
    Config::load(
        &root.join("finder.exe"),
        None,
        &Overrides {
            skills_root: Some(root.to_path_buf()),
            output: Some(index.to_path_buf()),
            ..Default::default()
        },
    )
    .unwrap()
}

#[test]
fn failed_rebuild_preserves_the_published_bytes_and_description() {
    // A failed re-embedding cannot publish any part of the requested replacement.
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("unavailable");
    let index = dir.path().join("selected.sqlite");
    let (prior, records) = fixture(&root, &index);
    for record in &records {
        write_skill(
            Path::new(&record.file),
            &record.name,
            &record.embedding_text,
        );
    }
    let before = fs::read(&index).unwrap();
    let mut encoder = Encoder {
        fail: true,
        ..Encoder::default()
    };
    let mut stats = RebuildStats::default();

    let error = reembed_existing(
        &config(&root, &index, Some("replacement")),
        &mut encoder,
        &mut stats,
    )
    .unwrap_err();

    assert!(error.contains("the previous index was kept"), "{error}");
    assert_eq!(stats.attempted, 2);
    assert_eq!(fs::read(&index).unwrap(), before);
    assert_eq!(
        database::read(&index).unwrap().0.description,
        prior.description
    );
}

#[test]
fn rebuild_requires_a_readable_current_index() {
    // Missing, corrupt, and unsupported snapshots all give the build remedy before model load.
    let dir = tempfile::tempdir().unwrap();
    let index = dir.path().join("selected.sqlite");
    let check = || {
        let prior = fs::read(&index).ok();
        let output = run_rebuild(&index, &[]);
        let text = String::from_utf8_lossy(&output.stdout);
        assert_eq!(output.status.code(), Some(1), "{text}");
        assert!(text.contains("skill-finder build --index-path"), "{text}");
        assert!(text.contains(index.to_str().unwrap()), "{text}");
        assert!(
            !text.contains("Download starting") && !text.contains("Discovery:"),
            "{text}"
        );
        assert_eq!(fs::read(&index).ok(), prior);
    };
    check();
    fs::write(&index, "corrupt").unwrap();
    check();

    let old = dir.path().join("old.sqlite");
    fixture(&dir.path().join("unavailable"), &old);
    Connection::open(&old)
        .unwrap()
        .pragma_update(None, "user_version", 5)
        .unwrap();
    fs::copy(old, &index).unwrap();
    check();
}

#[test]
fn rebuild_rejects_discovery_options_before_opening_an_index() {
    // Each discovery selector is an argument error even when no index exists.
    let dir = tempfile::tempdir().unwrap();
    let index = dir.path().join("selected.sqlite");
    for (option, value) in [
        ("--skills-root", "somewhere"),
        ("--discovery-depth", "1"),
        ("--exclude-path", "**/ignored/**"),
    ] {
        let output = run_rebuild(&index, &[option, value]);
        let text = String::from_utf8_lossy(&output.stdout);
        assert_eq!(output.status.code(), Some(2), "{text}");
        assert!(text.contains(option), "{text}");
        assert!(!index.exists());
    }
}
