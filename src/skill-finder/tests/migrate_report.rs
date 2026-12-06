//! Tests of the dry-run text report, the JSON report, the checklist rows and the real-run report.

mod migrate_support;

use migrate_support::*;
use serde_json::Value;
use skill_finder::migrate::{self, SkillClass};
use std::fs;

fn busy_world() -> World {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    let codex = world.agent_skills(".codex");
    skill(&claude, "pdf-forms", "a", &[]);
    skill(&claude, "rust-review", "b", &[]);
    skill(&claude, "review", "claude", &[("scripts/run.ps1", "1")]);
    skill(&codex, "review", "codex", &[("scripts/run.ps1", "2")]);
    skill(&codex, "sql-tuning", "c", &[]);
    skill(&claude, "notes", "same", &[]);
    skill(&codex, "notes", "same", &[]);
    skill(&claude, "deploy-helper", "mine", &[]);
    skill(&world.root, "deploy-helper", "theirs", &[]);
    skill(&claude, "skill-finder", "old", &[]);
    fs::create_dir_all(claude.join("broken")).unwrap();
    fs::write(claude.join("broken/SKILL.md"), "nothing").unwrap();
    let plugin = skill(&codex, "openai-docs", "x", &[]);
    fs::create_dir_all(plugin.join(".codex-plugin")).unwrap();
    fs::write(
        plugin.join(".codex-plugin/plugin.json"),
        r#"{"name":"openai"}"#,
    )
    .unwrap();
    world
}

fn text_of(world: &World) -> String {
    let plan = migrate::plan(
        &world.dry(&["claude", "codex"]),
        &world.resolved(),
        &world.env,
    )
    .unwrap();
    migrate::render_text(&plan)
}

#[test]
fn the_text_report_states_that_nothing_is_changed_and_has_seven_stages_in_order() {
    let text = text_of(&busy_world());
    assert!(text.starts_with("DRY RUN - nothing will be changed.\n"));
    let positions: Vec<usize> = (1..=7)
        .map(|n| {
            text.find(&format!("Stage {n} of 7 - "))
                .unwrap_or_else(|| panic!("stage {n} missing"))
        })
        .collect();
    assert!(positions.windows(2).all(|w| w[0] < w[1]));
    assert!(text.find("Summary:").unwrap() > positions[6]);
    assert!(text.contains("Run for real: skill-finder migrate --agent claude,codex"));
    assert!(text.contains("--no-confirm"));
}

#[test]
fn no_line_of_the_text_report_is_longer_than_78_columns() {
    let text = text_of(&busy_world());
    for line in text.lines() {
        assert!(line.chars().count() <= 78, "too long: {line}");
    }
}

fn stage(text: &str, number: usize) -> &str {
    let start = text.find(&format!("Stage {number} of 7")).unwrap();
    let end = text
        .find(&format!("Stage {} of 7", number + 1))
        .or_else(|| text.find("Summary:"))
        .unwrap();
    &text[start..end]
}

#[test]
fn each_source_folder_is_printed_once_per_group_and_skill_lines_carry_no_path() {
    let world = busy_world();
    let text = text_of(&world);
    let move_stage = stage(&text, 2);
    assert_eq!(
        move_stage
            .lines()
            .filter(|l| l.trim_start().starts_with("From "))
            .count(),
        2
    );
    assert_eq!(
        move_stage
            .lines()
            .filter(|l| l.trim_start().starts_with("To "))
            .count(),
        2
    );
    for line in move_stage.lines().filter(|l| l.starts_with("      ")) {
        assert!(!line.contains('\\') && !line.contains('/'), "{line}");
    }
    assert!(move_stage.contains("pdf-forms") && move_stage.contains("rust-review"));
    assert!(
        !text.contains("more)"),
        "a dry run lists every skill in full"
    );
}

#[test]
fn stages_three_to_five_group_scopes_removals_and_reasons() {
    let text = text_of(&busy_world());
    let scopes = stage(&text, 3);
    assert!(
        scopes.contains("review: differs between claude and codex (SKILL.md, scripts/run.ps1)")
    );
    assert!(scopes.contains("claude -> ") && scopes.contains("codex -> "));
    let removal = stage(&text, 4);
    assert!(removal.contains("notes"));
    let not_moved = stage(&text, 5);
    for expected in [
        "conflict",
        "deploy-helper",
        "plugin-managed",
        "openai-docs",
        "plugin: openai",
        "invalid",
        "broken",
        "no_frontmatter",
        "bootstrap",
        "skill-finder",
    ] {
        assert!(not_moved.contains(expected), "stage 5 lacks {expected}");
    }
}

#[test]
fn stage_six_lists_scope_folders_the_seed_and_bootstrap_installs() {
    let text = text_of(&busy_world());
    let other = stage(&text, 6);
    assert!(other.contains("Create scope folder"));
    assert!(other.contains("Install bootstrap in"));
    assert!(other.contains("Write the default agent list"));
}

#[test]
fn an_empty_stage_prints_its_heading_and_none() {
    let world = World::new();
    world.agent_skills(".claude");
    let plan = migrate::plan(&world.dry(&["claude"]), &world.resolved(), &world.env).unwrap();
    let text = migrate::render_text(&plan);
    for number in [2, 3, 4, 5] {
        assert!(stage(&text, number).contains("none"), "stage {number}");
    }
}

#[test]
fn long_paths_wrap_at_a_separator_and_are_never_cut() {
    let world = World::new();
    let deep =
        ".very/long/folder/name/that/goes/on/and/on/and/on/until/it/is/longer/than/the/limit";
    fs::write(
        world.install.join("skill-finder.toml"),
        format!("[agents.home]\ndeep = '{deep}'\n"),
    )
    .unwrap();
    skill(&world.profile.join(deep).join("skills"), "alpha", "x", &[]);
    let plan = migrate::plan(&world.dry(&["deep"]), &world.resolved(), &world.env).unwrap();
    let text = migrate::render_text(&plan);
    assert!(text.lines().all(|l| l.chars().count() <= 78));
    let joined: String = text.lines().map(str::trim).collect::<Vec<_>>().join("");
    assert!(joined.contains(&plan.agents[0].skill_folder.replace(' ', "")));
}

#[test]
fn the_json_report_is_one_line_with_every_field_of_the_schema() {
    let world = busy_world();
    let mut request = world.dry(&["claude", "codex"]);
    request.regex = Some("^(?!zz)".to_owned());
    let plan = migrate::plan(&request, &world.resolved(), &world.env).unwrap();
    let json = migrate::render_json(&plan);
    assert!(!json.contains('\n'));
    let value: Value = serde_json::from_str(&json).unwrap();
    for field in [
        "report_version",
        "dry_run",
        "command",
        "real_command",
        "skills_root",
        "index_path",
        "agents",
        "selection",
        "skills",
        "fs_actions",
        "index",
        "warnings",
        "totals",
        "exit_code",
    ] {
        assert!(value.get(field).is_some(), "missing {field}");
    }
    assert_eq!(value["report_version"], 1);
    assert_eq!(value["dry_run"], true);
    assert!(
        value["command"]
            .as_str()
            .unwrap()
            .contains("--dry-run-json-report")
    );
    let real = value["real_command"].as_str().unwrap();
    assert!(real.ends_with("--no-confirm") && !real.contains("--dry-run"));
    assert_eq!(value["selection"]["mode"], "regex");
    for field in [
        "name",
        "home",
        "skill_folder",
        "redirect_variable",
        "found",
        "candidates",
        "selected",
        "skipped",
        "scope_folder",
    ] {
        assert!(
            value["agents"][0].get(field).is_some(),
            "agent lacks {field}"
        );
    }
    for field in [
        "name",
        "agent",
        "source",
        "digest",
        "class",
        "disposition",
        "reason",
        "destination",
        "owner",
    ] {
        assert!(
            value["skills"][0].get(field).is_some(),
            "skill lacks {field}"
        );
    }
    for field in ["seq", "op", "source", "destination", "digest"] {
        assert!(
            value["fs_actions"][0].get(field).is_some(),
            "action lacks {field}"
        );
    }
    for field in [
        "action",
        "index_missing",
        "rebuild_first",
        "reason",
        "add",
        "update",
        "remove",
        "model",
    ] {
        assert!(value["index"].get(field).is_some(), "index lacks {field}");
    }
    assert!(value["index"]["index_missing"].is_boolean());
    for field in [
        "move_global",
        "move_scope",
        "remove_duplicate",
        "not_moved",
        "index_add",
        "index_update",
        "index_remove",
    ] {
        assert!(value["totals"].get(field).is_some(), "totals lack {field}");
    }
}

#[test]
fn json_enum_values_and_sequence_numbers_follow_the_contract() {
    let world = busy_world();
    let plan = migrate::plan(
        &world.dry(&["claude", "codex"]),
        &world.resolved(),
        &world.env,
    )
    .unwrap();
    let value: Value = serde_json::from_str(&migrate::render_json(&plan)).unwrap();
    let dispositions = [
        "move_global",
        "move_scope",
        "remove_duplicate",
        "skip_conflict",
        "skip_link",
        "skip_plugin",
        "skip_invalid",
        "skip_bootstrap",
        "skip_unselected",
    ];
    let ops = [
        "create_dir",
        "copy",
        "verify",
        "rename",
        "remove",
        "install_bootstrap",
        "backup",
        "seed_config",
    ];
    for skill in value["skills"].as_array().unwrap() {
        assert!(dispositions.contains(&skill["disposition"].as_str().unwrap()));
        assert!(
            ["unique", "identical", "differing", "none"]
                .contains(&skill["class"].as_str().unwrap())
        );
    }
    for (i, action) in value["fs_actions"].as_array().unwrap().iter().enumerate() {
        assert!(ops.contains(&action["op"].as_str().unwrap()));
        assert_eq!(action["seq"], i + 1);
    }
    assert_eq!(value["selection"]["mode"], "all");
}

#[test]
fn json_for_a_plain_dry_run_names_the_json_flag_only_in_the_json_form() {
    let world = busy_world();
    let plan = migrate::plan(&world.dry(&["claude"]), &world.resolved(), &world.env).unwrap();
    assert!(plan.command.contains(" --dry-run") && !plan.command.contains("json"));
}

#[test]
fn checklist_rows_group_identical_skills_and_split_differing_ones_by_agent() {
    let world = busy_world();
    let rows = migrate::checklist_rows(
        &world.request(&["claude", "codex"]),
        &world.resolved(),
        &world.env,
    )
    .unwrap();
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted);
    let notes = rows.iter().find(|r| r.name == "notes").unwrap();
    assert_eq!(notes.class, SkillClass::Identical);
    assert_eq!(notes.agents, vec!["claude", "codex"]);
    let review: Vec<_> = rows.iter().filter(|r| r.name == "review").collect();
    assert_eq!(review.len(), 2);
    assert!(
        review
            .iter()
            .all(|r| r.class == SkillClass::Differing && r.agents.len() == 1)
    );
    let unique = rows.iter().find(|r| r.name == "pdf-forms").unwrap();
    assert_eq!(unique.class, SkillClass::Unique);
    assert!(
        rows.iter()
            .all(|r| r.name != "skill-finder" && r.name != "broken")
    );
}

#[test]
fn the_real_run_report_groups_by_source_folder_with_one_line_per_skill_and_totals() {
    let world = busy_world();
    let request = world.request(&["claude", "codex"]);
    let resolved = world.resolved();
    let plan = migrate::plan(&request, &resolved, &world.env).unwrap();
    let report = migrate::execute(&plan, &resolved, &world.env).unwrap();
    let text = migrate::render_report(&plan, &report);
    assert_eq!(text.lines().filter(|l| l.starts_with("From ")).count(), 2);
    assert!(text.contains("pdf-forms: moved"));
    assert!(text.contains("notes: removed duplicate"));
    assert!(text.contains("deploy-helper: skipped"));
    assert!(text.contains("Totals:"));
    assert!(
        text.contains("--skills-root") || text.contains("skills.root"),
        "the root setting to persist is printed"
    );
    assert!(
        text.lines()
            .all(|l| l.chars().count() <= 78 || l.contains("skills.root"))
    );
}

#[cfg(windows)]
#[test]
fn paths_in_the_plan_use_one_separator_even_when_the_root_is_given_with_slashes() {
    // A root from configuration or the command line may use `/`; joined paths must not mix.
    let world = busy_world();
    let mut request = world.dry(&["claude"]);
    request.skills_root = Some(world.root.to_string_lossy().replace('\\', "/").into());
    let plan = migrate::plan(&request, &world.resolved(), &world.env).unwrap();
    assert!(!plan.skills_root.contains('/'), "{}", plan.skills_root);
    assert!(!plan.agents[0].scope_folder.contains('/'));
    assert!(
        plan.skills
            .iter()
            .filter_map(|s| s.destination.as_ref())
            .all(|d| !d.contains('/'))
    );
}
