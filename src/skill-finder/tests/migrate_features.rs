//! Offline process tests for explicit migration and encoder-mismatch handling.

mod migrate_support;

use migrate_support::*;
use serde_json::{Value, json};
use skill_finder::indexing::{
    database,
    index::{Manifest, SCHEMA_VERSION, SkillRecord},
    preprocess,
};
use std::{
    fs,
    path::Path,
    process::{Command, Output, Stdio},
};

const CURRENT_MODEL: &str = "ibm-granite/granite-embedding-small-english-r2";

fn run(world: &World, args: &[&str]) -> Output {
    let config = world.install.join("skill-finder.toml");
    fs::write(&config, "").unwrap();
    let name = if cfg!(windows) {
        "skill-finder.exe"
    } else {
        "skill-finder"
    };
    let bin = world.install.join(name);
    fs::copy(env!("CARGO_BIN_EXE_skill-finder"), &bin).unwrap();
    Command::new(bin)
        .env("SKILL_FINDER_LANG", "en")
        .args(["migrate", "--config"])
        .arg(config)
        .arg("--skills-root")
        .arg(&world.root)
        .args(args)
        .env("USERPROFILE", &world.profile)
        .env("HOME", &world.profile)
        .env_remove("SKILL_ROOT")
        .current_dir(world.tmp.path())
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn report(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(output.stderr.is_empty());
    serde_json::from_slice(&output.stdout).unwrap()
}

fn indexed_fixture(world: &World, model: &str, dimensions: usize) {
    let index = world.root.join("skill-finder.index.sqlite");
    let file = world.root.join("missing-recorded-source/SKILL.md");
    let record = SkillRecord {
        name: "missing-recorded-source".into(),
        description: "Stored skill".into(),
        embedding_text: "Stored skill".into(),
        file: file.to_string_lossy().replace('\\', "/"),
        embedding: vec![1.0; dimensions],
        nested: false,
        duplicate: false,
        agent: None,
    };
    let manifest = Manifest {
        schema_version: SCHEMA_VERSION,
        embedding_parameters: json!({"model": model, "dimensions": dimensions, "preprocessing_version": 2}),
        built_at: "2026-12-06T00:00:00Z".into(),
        skill_count: 1,
        description: None,
    };
    database::write(&index, &manifest, &[record], &Default::default()).unwrap();
}

#[test]
fn explicit_sources_use_report_two_and_resolved_paths() {
    // Both value spellings work, holders remain anonymous in JSON, and dry-run changes nothing.
    let world = World::new();
    let first = world.profile.join("first");
    let second = world.tmp.path().join("second");
    skill(&first, "review", "same", &[]);
    skill(&second, "review", "same", &[]);
    skill(&second, "other", "unique", &[]);
    let plan = report(&run(
        &world,
        &[
            "--skill-source",
            "$HOME/first",
            "--skill-source=second",
            "--dry-run-json-report",
        ],
    ));
    assert_eq!(plan["report_version"], 2);
    assert_eq!(plan["agents"], json!([]));
    assert_eq!(
        plan["sources"][0]["skill_folder"],
        skill_finder::migrate::paths::display(&first)
    );
    assert_eq!(
        plan["sources"][1]["skill_folder"],
        skill_finder::migrate::paths::display(&second)
    );
    assert_eq!(plan["sources"][0]["selected"], 1);
    assert_eq!(plan["sources"][1]["selected"], 2);
    assert_eq!(plan["totals"]["move_global"], 2);
    assert_eq!(plan["totals"]["remove_duplicate"], 1);
    assert!(
        plan["skills"]
            .as_array()
            .unwrap()
            .iter()
            .all(|skill| skill["agent"].is_null())
    );
    assert!(
        plan["fs_actions"]
            .as_array()
            .unwrap()
            .iter()
            .all(|action| action["op"] != "seed_config")
    );
    for key in ["command", "real_command"] {
        let command = plan[key].as_str().unwrap();
        assert_eq!(command.matches("--skill-source").count(), 2);
        assert!(command.contains(first.to_str().unwrap()), "{command}");
    }
    assert!(children(&world.root).is_empty());
    assert_eq!(children(&first), ["review"]);
    assert_eq!(children(&second), ["other", "review"]);
}

#[test]
fn explicit_sources_reject_invalid_or_overlapping_folders_before_planning() {
    // An invalid source rejects the entire request, even when the first source exists.
    let world = World::new();
    let valid = world.tmp.path().join("valid");
    fs::create_dir_all(valid.join("nested")).unwrap();
    fs::create_dir_all(world.tmp.path().join("Skill-Finder")).unwrap();
    let root = world.root.to_str().unwrap();
    let cases = [
        (vec!["--agent", "claude"], "either"),
        (
            vec!["--skill-source", "missing"],
            "existing readable skill directory",
        ),
        (vec!["--skill-source="], "existing readable skill directory"),
        (vec!["--skill-source", "valid/."], "overlap"),
        (vec!["--skill-source", "valid/nested"], "overlap"),
        (vec!["--skill-source", root], "overlap"),
        (
            vec!["--skill-source", "Skill-Finder"],
            "containing skills directory",
        ),
    ];
    for (extra, message) in cases {
        let args = [&["--skill-source", "valid", "--dry-run"][..], &extra].concat();
        let result = run(&world, &args);
        assert_eq!(result.status.code(), Some(2));
        let output = String::from_utf8(result.stdout).unwrap();
        assert!(output.contains(message), "{args:?}: {output}");
    }
    assert!(children(&world.root).is_empty());
    assert_eq!(children(&valid), ["nested"]);
}

#[test]
fn explicit_sources_replay_the_persisted_plan_without_seeding() {
    // The closing build needs no model load because the temporary index already holds reusable vectors.
    let world = World::new();
    let first = world.profile.join("first");
    let second = world.tmp.path().join("second");
    skill(&first, "review", "same", &[]);
    skill(&second, "review", "same", &[]);
    skill(&second, "other", "unique", &[]);
    prime_projected_index(&world, &["review", "other"]);
    let common = ["--skill-source", "~/first", "--skill-source=second"];
    let output = run(
        &world,
        &[
            common.as_slice(),
            &["--dry-run-json-report", "--persist-plan", "plan.json"],
        ]
        .concat(),
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let plan: Value =
        serde_json::from_slice(&fs::read(world.tmp.path().join("plan.json")).unwrap()).unwrap();
    assert_eq!(plan["report_version"], 2);
    assert_eq!(plan["index"]["rebuild_first"], false);
    assert_eq!(plan["index"]["index_missing"], false);
    assert!(plan["index"]["reason"].is_null());
    let text = run(&world, &[common.as_slice(), &["--dry-run"]].concat());
    assert!(String::from_utf8_lossy(&text.stdout).contains("Index missing: no"));
    let real = plan["real_command"].as_str().unwrap();
    assert!(
        real.contains("--regex \".*\"") && real.ends_with("--no-confirm"),
        "{real}"
    );
    let output = run(
        &world,
        &[
            common.as_slice(),
            &["--regex", ".*", "--no-confirm", "--force-rebuild"],
        ]
        .concat(),
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert_eq!(
        fs::read(world.install.join("skill-finder.toml")).unwrap(),
        b""
    );
    assert_eq!(children(&first), ["skill-finder"]);
    assert_eq!(children(&second), ["skill-finder"]);
    let skills = children(&world.root);
    assert!(skills.contains(&"review".into()) && skills.contains(&"other".into()));
    assert!(skills.iter().all(|name| !name.starts_with('.')));
    for action in plan["fs_actions"].as_array().unwrap() {
        if action["op"] == "install_bootstrap" {
            assert!(
                Path::new(action["destination"].as_str().unwrap())
                    .join("SKILL.md")
                    .is_file()
            );
        }
    }
}

fn prime_projected_index(world: &World, skills: &[&str]) {
    let records = skills
        .iter()
        .map(|name| SkillRecord {
            name: (*name).into(),
            description: format!("Use for {name} work"),
            embedding_text: preprocess::skill_text(name, &format!("Use for {name} work"), ""),
            file: world
                .root
                .join(name)
                .join("SKILL.md")
                .to_string_lossy()
                .replace('\\', "/"),
            embedding: vec![1.0; 384],
            nested: false,
            duplicate: false,
            agent: None,
        })
        .collect::<Vec<_>>();
    let manifest = Manifest {
        schema_version: SCHEMA_VERSION,
        embedding_parameters: json!({"model": CURRENT_MODEL, "dimensions": 384, "preprocessing_version": 2}),
        built_at: "2026-12-06T00:00:00Z".into(),
        skill_count: records.len(),
        description: None,
    };
    database::write(
        &world.root.join("skill-finder.index.sqlite"),
        &manifest,
        &records,
        &Default::default(),
    )
    .unwrap();
    fs::create_dir_all(
        world
            .root
            .join("models")
            .join(CURRENT_MODEL.replace('/', "_")),
    )
    .unwrap();
}

#[test]
fn one_ticked_explicit_copy_can_move_without_an_agent_scope() {
    // Checklist holder labels use resolved paths and unticking affects only that copy.
    let world = World::new();
    let first = world.profile.join("first");
    let second = world.profile.join("second");
    skill(&first, "review", "different A", &[]);
    skill(&second, "review", "different B", &[]);
    let second_name = skill_finder::migrate::paths::display(&second);
    let request = skill_finder::migrate::MigrateRequest {
        skill_sources: vec![first.clone(), second.clone()],
        unselected: vec![("review".into(), second_name.clone())],
        ..world.dry(&[])
    };
    let resolved = world.resolved();
    let rows = skill_finder::migrate::checklist_rows(&request, &resolved, &world.env).unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|row| row.agents == [second_name.clone()]));
    let plan = skill_finder::migrate::plan(&request, &resolved, &world.env).unwrap();
    assert_eq!(plan.totals.move_global, 1);
    assert_eq!(plan.totals.move_scope, 0);
    assert_eq!(plan.totals.not_moved, 1);
    assert_eq!(plan.sources[0].selected, 1);
    assert_eq!(plan.sources[1].selected, 0);
}

#[test]
fn explicit_differences_stay_in_place_and_warn_without_agent_identity() {
    // With no agent scope available, selecting both differing copies is a conflict.
    let world = World::new();
    let a = world.tmp.path().join("a");
    let b = world.tmp.path().join("b");
    skill(&a, "review", "one", &[]);
    skill(&b, "review", "two", &[]);
    let plan = report(&run(
        &world,
        &[
            "--skill-source",
            "a",
            "--skill-source",
            "b",
            "--dry-run-json-report",
        ],
    ));
    let skills = plan["skills"].as_array().unwrap();
    assert_eq!(skills.len(), 2);
    assert!(
        skills
            .iter()
            .all(|skill| skill["disposition"] == "skip_conflict")
    );
    let warnings = plan["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 2);
    assert!(warnings.iter().all(|warning| warning["agent"].is_null()));
}

#[test]
fn explicit_source_previews_creation_of_a_missing_destination_and_index() {
    // Preview can list projected records before the first run creates the destination.
    let world = World::new();
    fs::remove_dir(&world.root).unwrap();
    let source = world.tmp.path().join("source");
    skill(&source, "review", "selected", &[]);
    let plan = report(&run(
        &world,
        &["--skill-source", "source", "--dry-run-json-report"],
    ));
    assert_eq!(plan["index"]["action"], "incremental_build");
    assert_eq!(plan["index"]["index_missing"], true);
    assert_eq!(plan["index"]["add"][0]["name"], "review");
    assert!(!world.root.exists());
}

#[test]
fn encoder_mismatch_dry_run_adds_the_rebuild_flag_and_reports_the_decision() {
    // Preview identifies a readable index whose identity differs without modifying it.
    let world = World::new();
    let agent = world.agent_skills(".claude");
    skill(&agent, "moved", "skill", &[]);
    indexed_fixture(&world, "another-encoder", 2);
    let before = snapshot(world.tmp.path());
    let plan = report(&run(
        &world,
        &["--agent", "claude", "--dry-run-json-report"],
    ));
    assert_eq!(plan["index"]["rebuild_first"], true);
    assert_eq!(plan["index"]["index_missing"], false);
    assert!(
        plan["real_command"]
            .as_str()
            .unwrap()
            .contains("--force-rebuild")
    );
    let text = run(&world, &["--agent", "claude", "--dry-run"]);
    assert!(text.status.success());
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(text.split_whitespace().collect::<Vec<_>>().join(" ").contains(
        "The index was made by a different encoder. A real run will ask to rebuild it first, or rebuild it at once with --force-rebuild."
    ));
    assert!(text.lines().all(|line| line.chars().count() <= 78));
    assert!(
        !snapshot(&world.root)
            .iter()
            .any(|line| line.contains(".state"))
    );
    assert!(agent.join("moved/SKILL.md").is_file());
    assert!(
        before
            .iter()
            .any(|line| line.contains("skill-finder.index.sqlite"))
    );
}

#[test]
fn encoder_mismatch_requires_force_headless_and_failed_rebuild_keeps_files() {
    // Neither redirected input nor --no-confirm answers the rebuild question.
    let world = World::new();
    let agent = world.agent_skills(".claude");
    skill(&agent, "moved", "skill", &[]);
    indexed_fixture(&world, "another-encoder", 2);
    let index = world.root.join("skill-finder.index.sqlite");
    fs::create_dir_all(
        world
            .root
            .join("models/ibm-granite_granite-embedding-small-english-r2"),
    )
    .unwrap();
    let prior = fs::read(&index).unwrap();
    let common = ["--agent", "claude", "--regex", ".*"];
    for extra in [&[][..], &["--no-confirm"][..]] {
        let result = run(&world, &[common.as_slice(), extra].concat());
        assert_eq!(result.status.code(), Some(2));
        assert_eq!(
            String::from_utf8(result.stdout).unwrap().trim_end(),
            "Failed: The index was made by a different encoder, so migrate needs your answer to rebuild it first. Run again with --force-rebuild, or run: skill-finder rebuild"
        );
    }
    let result = run(
        &world,
        &[common.as_slice(), &["--no-confirm", "--force-rebuild"]].concat(),
    );
    assert_eq!(result.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&result.stdout).contains("No recorded skill is valid any more")
    );
    assert_eq!(fs::read(index).unwrap(), prior);
    assert!(agent.join("moved/SKILL.md").is_file());
    assert!(!world.root.join("moved").exists());
}
