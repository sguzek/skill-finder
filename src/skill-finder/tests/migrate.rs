//! Library-level tests of the migrate planner and executor.

mod migrate_support;

use migrate_support::*;
use skill_finder::migrate::{self, Disposition, FsOp, NoteKind, Outcome, SkillClass};
use std::fs;

fn find<'a>(plan: &'a migrate::MigratePlan, name: &str, agent: &str) -> &'a migrate::SkillPlan {
    plan.skills
        .iter()
        .find(|s| s.name == name && s.agent.as_deref() == Some(agent))
        .unwrap_or_else(|| panic!("no plan entry for {name} in {agent}"))
}

fn run(world: &World, request: &migrate::MigrateRequest) -> migrate::MigrateReport {
    let resolved = world.resolved();
    let plan = migrate::plan(request, &resolved, &world.env).unwrap();
    migrate::execute(&plan, &resolved, &world.env).unwrap()
}

#[test]
fn unique_skills_move_to_the_global_root_and_scope_folders_are_created() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    let codex = world.agent_skills(".codex");
    skill(&claude, "alpha", "a", &[]);
    skill(&claude, "beta", "b", &[]);
    skill(&codex, "gamma", "c", &[]);
    let report = run(&world, &world.request(&["claude", "codex"]));
    assert_eq!(report.totals.move_global, 3);
    for name in ["alpha", "beta", "gamma"] {
        assert!(world.root.join(name).join("SKILL.md").is_file());
    }
    assert!(!claude.join("alpha").exists() && !codex.join("gamma").exists());
    assert!(world.root.join(".claude").is_dir() && world.root.join(".codex").is_dir());
    assert!(children(&world.root.join(".claude")).is_empty());
    assert!(claude.join("skill-finder").join("SKILL.md").is_file());
    assert!(codex.join("skill-finder").join("SKILL.md").is_file());
}

#[test]
fn identical_copies_move_once_and_both_agent_copies_are_removed() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    let codex = world.agent_skills(".codex");
    skill(&claude, "review", "same", &[("scripts/run.ps1", "x")]);
    skill(&codex, "review", "same", &[("scripts/run.ps1", "x")]);
    let plan = migrate::plan(
        &world.request(&["claude", "codex"]),
        &world.resolved(),
        &world.env,
    )
    .unwrap();
    assert_eq!(find(&plan, "review", "claude").class, SkillClass::Identical);
    assert_eq!(
        find(&plan, "review", "claude").disposition,
        Disposition::MoveGlobal
    );
    assert_eq!(
        find(&plan, "review", "codex").disposition,
        Disposition::RemoveDuplicate
    );
    let report = run(&world, &world.request(&["claude", "codex"]));
    assert_eq!(report.totals.move_global, 1);
    assert_eq!(report.totals.remove_duplicate, 1);
    assert!(
        world
            .root
            .join("review")
            .join("scripts")
            .join("run.ps1")
            .is_file()
    );
    assert!(!claude.join("review").exists() && !codex.join("review").exists());
    assert!(!world.root.join(".claude").join("review").exists());
}

#[test]
fn differing_copies_with_both_ticked_go_to_their_scope_folders() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    let codex = world.agent_skills(".codex");
    skill(&claude, "review", "claude version", &[]);
    skill(&codex, "review", "codex version", &[]);
    run(&world, &world.request(&["claude", "codex"]));
    assert!(world.root.join(".claude/review/SKILL.md").is_file());
    assert!(world.root.join(".codex/review/SKILL.md").is_file());
    assert!(!world.root.join("review").exists());
    assert!(!claude.join("review").exists() && !codex.join("review").exists());
    assert!(!world.root.join(".claude/skills").exists());
}

#[test]
fn differing_copies_with_one_ticked_move_that_copy_to_the_global_root() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    let codex = world.agent_skills(".codex");
    skill(&claude, "review", "claude version", &[]);
    skill(&codex, "review", "codex version", &[]);
    let mut request = world.request(&["claude", "codex"]);
    request.unselected = vec![("review".to_owned(), "codex".to_owned())];
    run(&world, &request);
    let moved = fs::read_to_string(world.root.join("review/SKILL.md")).unwrap();
    assert!(moved.contains("claude version"));
    assert!(codex.join("review/SKILL.md").is_file());
    assert!(!claude.join("review").exists());
}

#[test]
fn a_skill_that_differs_only_by_an_extra_reference_file_is_differing() {
    let world = World::new();
    let claude = world.agent_skills(".claude");
    let codex = world.agent_skills(".codex");
    skill(&claude, "review", "same", &[]);
    skill(&codex, "review", "same", &[("reference.md", "more")]);
    let plan = migrate::plan(
        &world.dry(&["claude", "codex"]),
        &world.resolved(),
        &world.env,
    )
    .unwrap();
    assert_eq!(find(&plan, "review", "claude").class, SkillClass::Differing);
    assert_eq!(
        find(&plan, "review", "claude").disposition,
        Disposition::MoveScope
    );
    assert!(
        find(&plan, "review", "codex")
            .reason
            .as_ref()
            .map(ToString::to_string)
            .as_deref()
            .unwrap()
            .contains("reference.md")
    );
}

#[test]
fn an_existing_destination_with_an_equal_digest_removes_the_agent_copy() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "notes", "same", &[]);
    skill(&world.root, "notes", "same", &[]);
    let plan = migrate::plan(&world.request(&["claude"]), &world.resolved(), &world.env).unwrap();
    let entry = find(&plan, "notes", "claude");
    assert_eq!(entry.disposition, Disposition::RemoveDuplicate);
    assert!(plan.fs_actions.iter().all(|a| a.op != FsOp::Copy));
    run(&world, &world.request(&["claude"]));
    assert!(!claude.join("notes").exists());
    assert!(world.root.join("notes/SKILL.md").is_file());
}

#[test]
fn an_existing_destination_with_a_different_digest_is_a_conflict_and_is_not_overwritten() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "deploy-helper", "mine", &[]);
    skill(&world.root, "deploy-helper", "theirs", &[]);
    let request = world.request(&["claude"]);
    let plan = migrate::plan(&request, &world.resolved(), &world.env).unwrap();
    assert_eq!(
        find(&plan, "deploy-helper", "claude").disposition,
        Disposition::SkipConflict
    );
    assert!(plan.warnings.iter().any(|w| w.code == "conflict"));
    run(&world, &request);
    assert!(claude.join("deploy-helper/SKILL.md").is_file());
    let kept = fs::read_to_string(world.root.join("deploy-helper/SKILL.md")).unwrap();
    assert!(kept.contains("theirs"));
}

#[test]
fn regex_selects_matching_names_and_exclude_selects_the_rest() {
    let world = World::new();
    let claude = world.agent_skills(".claude");
    for name in ["rust-review", "python-lint", "sql-tuning"] {
        skill(&claude, name, "x", &[]);
    }
    let mut request = world.dry(&["claude"]);
    request.regex = Some("^(rust|python)-".to_owned());
    let plan = migrate::plan(&request, &world.resolved(), &world.env).unwrap();
    assert_eq!(plan.totals.move_global, 2);
    assert_eq!(
        find(&plan, "sql-tuning", "claude").disposition,
        Disposition::SkipUnselected
    );
    request.exclude = true;
    let plan = migrate::plan(&request, &world.resolved(), &world.env).unwrap();
    assert_eq!(plan.totals.move_global, 1);
    assert_eq!(
        find(&plan, "sql-tuning", "claude").disposition,
        Disposition::MoveGlobal
    );
}

#[test]
fn an_invalid_pattern_and_exclude_without_regex_are_argument_errors() {
    let world = World::new();
    world.agent_skills(".claude");
    let mut request = world.dry(&["claude"]);
    request.regex = Some("(".to_owned());
    let error = migrate::plan(&request, &world.resolved(), &world.env).unwrap_err();
    assert_eq!(error.exit_code, 2);
    let mut request = world.dry(&["claude"]);
    request.exclude = true;
    assert_eq!(
        migrate::plan(&request, &world.resolved(), &world.env)
            .unwrap_err()
            .exit_code,
        2
    );
}

#[test]
fn a_pattern_that_selects_nothing_gives_an_empty_plan_with_no_build() {
    let world = World::new();
    skill(&world.agent_skills(".claude"), "alpha", "x", &[]);
    let mut request = world.dry(&["claude"]);
    request.regex = Some("^zzz".to_owned());
    let plan = migrate::plan(&request, &world.resolved(), &world.env).unwrap();
    assert_eq!(plan.exit_code, 0);
    assert_eq!(plan.index.action, migrate::IndexAction::None);
    assert!(
        plan.fs_actions
            .iter()
            .all(|a| matches!(a.op, FsOp::CreateDir | FsOp::SeedConfig))
    );
}

#[test]
fn unticked_boxes_leave_the_skill_in_the_agent_folder() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "x", &[]);
    skill(&claude, "beta", "x", &[]);
    let mut request = world.request(&["claude"]);
    request.unselected = vec![("beta".to_owned(), "claude".to_owned())];
    run(&world, &request);
    assert!(claude.join("beta/SKILL.md").is_file());
    assert!(world.root.join("alpha").is_dir() && !world.root.join("beta").exists());
}

#[test]
fn a_junction_to_the_root_and_one_elsewhere_are_reported_and_never_moved() {
    let world = World::new();
    let claude = world.agent_skills(".claude");
    let inside = skill(&world.root, "shared-lint", "x", &[]);
    let outside = skill(&world.tmp.path().join("other"), "elsewhere", "x", &[]);
    if !make_link(&claude.join("shared-lint"), &inside)
        || !make_link(&claude.join("elsewhere"), &outside)
    {
        return;
    }
    let plan = migrate::plan(&world.dry(&["claude"]), &world.resolved(), &world.env).unwrap();
    let in_root = find(&plan, "shared-lint", "claude");
    assert_eq!(in_root.disposition, Disposition::SkipLink);
    assert_eq!(
        in_root.reason.as_ref().map(ToString::to_string).as_deref(),
        Some("already in the root")
    );
    assert!(
        in_root
            .owner
            .as_deref()
            .unwrap()
            .to_lowercase()
            .contains("shared-lint")
    );
    let other = find(&plan, "elsewhere", "claude");
    assert_eq!(
        other.reason.as_ref().map(ToString::to_string).as_deref(),
        Some("owned elsewhere")
    );
    assert!(plan.fs_actions.iter().all(|a| a.op != FsOp::Remove));
}

#[test]
fn a_folder_that_contains_a_link_is_skipped_with_the_link_named() {
    let world = World::new();
    let claude = world.agent_skills(".claude");
    let folder = skill(&claude, "tooling", "x", &[]);
    let target = world.tmp.path().join("target");
    fs::create_dir_all(&target).unwrap();
    if !make_link(&folder.join("linked"), &target) {
        return;
    }
    let plan = migrate::plan(&world.dry(&["claude"]), &world.resolved(), &world.env).unwrap();
    let entry = find(&plan, "tooling", "claude");
    assert_eq!(entry.disposition, Disposition::SkipLink);
    assert_eq!(
        entry.reason.as_ref().map(ToString::to_string).as_deref(),
        Some("contains a link")
    );
    assert!(entry.owner.as_deref().unwrap().contains("linked"));
}

#[test]
fn a_plugin_managed_skill_is_skipped_and_names_its_plugin() {
    let world = World::new();
    let codex = world.agent_skills(".codex");
    let folder = skill(&codex, "openai-docs", "x", &[]);
    fs::create_dir_all(folder.join(".codex-plugin")).unwrap();
    fs::write(
        folder.join(".codex-plugin/plugin.json"),
        r#"{"name":"openai"}"#,
    )
    .unwrap();
    let plan = migrate::plan(&world.dry(&["codex"]), &world.resolved(), &world.env).unwrap();
    let entry = find(&plan, "openai-docs", "codex");
    assert_eq!(entry.disposition, Disposition::SkipPlugin);
    assert_eq!(entry.owner.as_deref(), Some("openai"));
}

#[test]
fn dot_folders_and_plugins_commands_prompts_are_not_candidates() {
    let world = World::new();
    let claude = world.agent_skills(".claude");
    for name in [".system", ".trash", "plugins", "commands", "prompts"] {
        skill(&claude, name, "x", &[]);
    }
    skill(&claude, "real", "x", &[]);
    let plan = migrate::plan(&world.dry(&["claude"]), &world.resolved(), &world.env).unwrap();
    assert_eq!(plan.skills.len(), 1);
    assert_eq!(plan.skills[0].name, "real");
}

#[test]
fn an_invalid_skill_is_reported_with_its_failure_codes_and_not_moved() {
    let world = World::new();
    let claude = world.agent_skills(".claude");
    fs::create_dir_all(claude.join("broken")).unwrap();
    fs::write(claude.join("broken/SKILL.md"), "no frontmatter here").unwrap();
    let plan = migrate::plan(&world.dry(&["claude"]), &world.resolved(), &world.env).unwrap();
    let entry = find(&plan, "broken", "claude");
    assert_eq!(entry.disposition, Disposition::SkipInvalid);
    assert!(
        entry
            .reason
            .as_ref()
            .map(ToString::to_string)
            .as_deref()
            .unwrap()
            .contains("no_frontmatter")
    );
}

#[test]
fn the_skill_finder_bootstrap_is_never_moved() {
    // The bootstrap stays in each source even when the folder's casing differs.
    let world = World::new();
    let claude = world.agent_skills(".claude");
    let codex = world.agent_skills(".codex");
    let regular = skill(&claude, "skill-finder", "old bootstrap", &[]);
    let mixed_case = skill(&codex, "Skill-Finder", "other bootstrap", &[]);
    skill(&world.root, "skill-finder", "old bootstrap", &[]);
    let expected = [snapshot(&regular), snapshot(&mixed_case)];
    let mut request = world.dry(&["claude", "codex"]);
    request.regex = Some("^skill-finder$".to_owned());
    let plan = migrate::plan(&request, &world.resolved(), &world.env).unwrap();
    for (name, agent) in [("skill-finder", "claude"), ("Skill-Finder", "codex")] {
        assert_eq!(
            find(&plan, name, agent).disposition,
            Disposition::SkipBootstrap
        );
    }
    let message = format!(
        "Warning: skill-finder was skipped during migration: {} The folder name matches skill-finder ignoring ASCII case.",
        mixed_case.display()
    );
    let json: serde_json::Value = serde_json::from_str(&migrate::render_json(&plan)).unwrap();
    let mixed = json["skills"]
        .as_array()
        .unwrap()
        .iter()
        .find(|skill| skill["name"] == "Skill-Finder")
        .unwrap();
    assert_eq!(mixed["reason"], message);
    let rendered = migrate::render_text(&plan);
    assert_eq!(
        rendered
            .matches("Warning: skill-finder was skipped during migration:")
            .count(),
        2
    );
    assert!(
        rendered
            .split_whitespace()
            .collect::<String>()
            .contains(&message.split_whitespace().collect::<String>())
    );
    assert!(plan.fs_actions.iter().all(|a| a.op != FsOp::Copy));
    request.dry_run = false;
    let report = run(&world, &request);
    assert_eq!(report.totals.move_global, 0);
    assert_eq!(report.totals.remove_duplicate, 0);
    assert_eq!([snapshot(&regular), snapshot(&mixed_case)], expected);
}

#[test]
fn a_missing_agent_folder_is_an_error_and_nothing_is_changed() {
    let world = World::new();
    world.failing_build();
    skill(&world.agent_skills(".codex"), "alpha", "x", &[]);
    let request = world.request(&["claude", "codex"]);
    let error = migrate::plan(&request, &world.resolved(), &world.env).unwrap_err();
    assert_eq!(error.exit_code, 2);
    assert!(error.message.starts_with("Agent claude: the skill folder "));
    assert!(error.message.contains("--skill-source PATH"));
    assert!(world.agent_skills(".codex").join("alpha").is_dir());
    assert!(!world.root.join("alpha").exists());
    assert!(!world.root.join(".claude").exists());
}

#[test]
fn a_redirected_home_is_read_and_the_scope_folder_stays_the_same() {
    let mut world = World::new();
    let redirected = world.tmp.path().join("elsewhere-codex");
    skill(&redirected.join("skills"), "x-skill", "x", &[]);
    skill(&world.agent_skills(".codex"), "default-skill", "x", &[]);
    world.env.vars.insert(
        "CODEX_HOME".into(),
        redirected.to_string_lossy().into_owned(),
    );
    let plan = migrate::plan(&world.dry(&["codex"]), &world.resolved(), &world.env).unwrap();
    assert_eq!(
        plan.agents[0].redirect_variable.as_deref(),
        Some("CODEX_HOME")
    );
    assert!(plan.skills.iter().any(|s| s.name == "x-skill"));
    assert!(plan.skills.iter().all(|s| s.name != "default-skill"));
    assert!(plan.agents[0].scope_folder.ends_with(".codex"));
}

#[test]
fn a_redirected_and_missing_home_is_skipped_without_using_the_default_folder() {
    let mut world = World::new();
    skill(&world.agent_skills(".codex"), "default-skill", "x", &[]);
    let missing = world.tmp.path().join("nowhere");
    world
        .env
        .vars
        .insert("CODEX_HOME".into(), missing.to_string_lossy().into_owned());
    let plan = migrate::plan(&world.dry(&["codex"]), &world.resolved(), &world.env).unwrap();
    assert!(!plan.agents[0].found);
    assert!(plan.skills.is_empty());
    let warning = plan
        .warnings
        .iter()
        .find(|w| w.code == "agent_folder_missing")
        .unwrap();
    assert!(
        warning
            .message
            .contains("home folder redirected by CODEX_HOME and missing")
    );
}

#[test]
fn a_relative_redirect_value_is_ignored() {
    let mut world = World::new();
    skill(&world.agent_skills(".claude"), "alpha", "x", &[]);
    world
        .env
        .vars
        .insert("CLAUDE_CONFIG_DIR".into(), "relative/dir".into());
    let plan = migrate::plan(&world.dry(&["claude"]), &world.resolved(), &world.env).unwrap();
    assert_eq!(plan.agents[0].redirect_variable, None);
    assert_eq!(plan.skills.len(), 1);
}

#[test]
fn two_agents_at_one_physical_folder_are_processed_once_under_the_first_name() {
    let world = World::new();
    fs::write(
        world.install.join("skill-finder.toml"),
        "[agents.home]\nclaude = '.claude'\ntwin = '.claude'\n",
    )
    .unwrap();
    skill(&world.agent_skills(".claude"), "alpha", "x", &[]);
    let plan = migrate::plan(
        &world.dry(&["claude", "twin"]),
        &world.resolved(),
        &world.env,
    )
    .unwrap();
    assert_eq!(plan.skills.iter().filter(|s| s.name == "alpha").count(), 1);
    assert!(plan.warnings.iter().any(|w| w.code == "agent_same_folder"));
}

#[test]
fn an_agent_folder_that_overlaps_the_root_is_an_argument_error() {
    let world = World::new();
    let claude = world.agent_skills(".claude");
    for root in [claude.clone(), claude.join("deeper"), world.profile.clone()] {
        let mut request = world.dry(&["claude"]);
        request.skills_root = Some(root);
        let error = migrate::plan(&request, &world.resolved(), &world.env).unwrap_err();
        assert_eq!(error.exit_code, 2, "{}", error.message);
    }
}

#[test]
fn an_unknown_agent_is_an_argument_error_listing_configured_and_discovered_names() {
    let world = World::new();
    skill(&world.profile.join(".myagent/skills"), "s", "x", &[]);
    let error =
        migrate::plan(&world.dry(&["nosuchagent"]), &world.resolved(), &world.env).unwrap_err();
    assert_eq!(error.exit_code, 2);
    assert!(error.message.contains("claude"));
    assert!(error.message.contains("myagent"));
}

#[test]
fn a_discovered_agent_can_be_migrated_and_its_scope_folder_is_dotted() {
    let world = World::new();
    skill(&world.profile.join(".myagent/skills"), "s", "x", &[]);
    let plan = migrate::plan(&world.dry(&["myagent"]), &world.resolved(), &world.env).unwrap();
    assert_eq!(plan.skills[0].name, "s");
    assert!(plan.agents[0].scope_folder.ends_with(".myagent"));
    assert!(
        plan.warnings
            .iter()
            .any(|w| w.code == "agent_discovered" && w.message.contains("[agents.home]"))
    );
}

#[test]
fn no_established_root_is_exit_2_with_the_documented_message_and_touches_nothing() {
    let world = World::new();
    skill(&world.agent_skills(".claude"), "alpha", "x", &[]);
    let before = snapshot(world.tmp.path());
    let mut request = world.dry(&["claude"]);
    request.skills_root = None;
    let error = migrate::plan(&request, &world.resolved(), &world.env).unwrap_err();
    assert_eq!(error.exit_code, 2);
    assert_eq!(
        error.message,
        "No skills root is set. Run again with --skills-root PATH, for example: skill-finder migrate --agent claude --skills-root ./skills"
    );
    assert_eq!(before, snapshot(world.tmp.path()));
}

#[test]
fn skills_root_as_the_only_source_selects_the_default_index_under_it() {
    let world = World::new();
    skill(&world.agent_skills(".claude"), "alpha", "x", &[]);
    let plan = migrate::plan(&world.dry(&["claude"]), &world.resolved(), &world.env).unwrap();
    assert!(plan.index_path.ends_with("skill-finder.index.sqlite"));
    assert!(plan.index_path.starts_with(&plan.skills_root));
    assert!(!world.install.join("skill-finder.toml").exists());
}

#[test]
fn skill_root_from_the_environment_counts_as_an_established_root() {
    let world = World::new();
    skill(&world.agent_skills(".claude"), "alpha", "x", &[]);
    let mut request = world.dry(&["claude"]);
    request.skills_root = None;
    let plan = migrate::plan(&request, &world.resolved_with_env_root(), &world.env).unwrap();
    assert_eq!(plan.totals.move_global, 1);
    assert_eq!(plan.skills_root, world.root.to_string_lossy());
}

#[test]
fn an_existing_selected_index_file_counts_as_an_established_root() {
    let world = World::new();
    skill(&world.agent_skills(".claude"), "alpha", "x", &[]);
    fs::write(world.install.join("skill-finder.index.sqlite"), b"x").unwrap();
    let mut request = world.dry(&["claude"]);
    request.skills_root = None;
    assert!(migrate::plan(&request, &world.resolved(), &world.env).is_ok());
}

#[test]
fn the_bootstrap_is_installed_when_absent_left_when_identical_and_backed_up_when_different() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    let codex = world.agent_skills(".codex");
    let gemini = world.agent_skills(".gemini");
    for (agent, label) in [(&claude, "a"), (&codex, "b"), (&gemini, "c")] {
        skill(agent, &format!("only-{label}"), "x", &[]);
    }
    skill(&codex, "skill-finder", "bootstrap v1", &[]);
    skill(&gemini, "skill-finder", "something else", &[]);
    // The identical case: same bytes as the installation copy.
    fs::copy(
        world.install.join("skills/skill-finder/SKILL.md"),
        codex.join("skill-finder/SKILL.md"),
    )
    .unwrap();
    let request = world.request(&["claude", "codex", "gemini"]);
    let plan = migrate::plan(&request, &world.resolved(), &world.env).unwrap();
    let installs: Vec<_> = plan
        .fs_actions
        .iter()
        .filter(|a| a.op == FsOp::InstallBootstrap)
        .collect();
    assert_eq!(installs.len(), 2, "codex holds an identical copy");
    let backups: Vec<_> = plan
        .fs_actions
        .iter()
        .filter(|a| a.op == FsOp::Backup)
        .collect();
    assert_eq!(backups.len(), 1);
    assert!(
        backups[0]
            .destination
            .as_deref()
            .unwrap()
            .contains("backups")
    );
    run(&world, &request);
    assert!(claude.join("skill-finder/SKILL.md").is_file());
    let installed = fs::read_to_string(gemini.join("skill-finder/SKILL.md")).unwrap();
    assert!(installed.contains("bootstrap v1"));
    let backup = world
        .install
        .join("backups/testrun/gemini/skill-finder/SKILL.md");
    assert!(
        fs::read_to_string(backup)
            .unwrap()
            .contains("something else")
    );
}

#[test]
fn a_missing_bootstrap_source_is_exit_1_before_any_change_and_a_dry_run_reports_it() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "x", &[]);
    fs::remove_dir_all(world.install.join("skills")).unwrap();
    let request = world.request(&["claude"]);
    let resolved = world.resolved();
    let plan = migrate::plan(&request, &resolved, &world.env).unwrap();
    assert_eq!(plan.exit_code, 1);
    assert!(
        plan.warnings
            .iter()
            .any(|w| w.code == "bootstrap_source_missing")
    );
    let before = snapshot(world.tmp.path());
    let error = migrate::execute(&plan, &resolved, &world.env).unwrap_err();
    assert_eq!(error.exit_code, 1);
    assert_eq!(before, snapshot(world.tmp.path()));
}

#[test]
fn a_leftover_temporary_folder_and_a_skill_in_both_places_are_completed_by_a_retry() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "x", &[]);
    skill(&world.root, "alpha", "x", &[]);
    skill(&world.root, "alpha.migrating-old", "partial", &[]);
    let request = world.request(&["claude"]);
    let plan = migrate::plan(&request, &world.resolved(), &world.env).unwrap();
    assert!(plan.warnings.iter().any(|w| w.code == "leftover_temp"));
    assert_eq!(
        find(&plan, "alpha", "claude").disposition,
        Disposition::RemoveDuplicate
    );
    run(&world, &request);
    assert!(!world.root.join("alpha.migrating-old").exists());
    assert!(!claude.join("alpha").exists());
    assert!(world.root.join("alpha/SKILL.md").is_file());
}

#[test]
fn a_failing_closing_build_keeps_the_moves_and_the_earlier_index_and_exits_1() {
    let world = World::new();
    world.failing_build();
    skill(&world.agent_skills(".claude"), "alpha", "x", &[]);
    let index = world.root.join("skill-finder.index.sqlite");
    fs::write(&index, b"earlier index").unwrap();
    let report = run(&world, &world.request(&["claude"]));
    assert_eq!(report.exit_code, 1);
    assert!(
        report
            .notes
            .iter()
            .any(|note| note.kind == NoteKind::ClosingBuild && note.status.is_failure())
    );
    assert_eq!(fs::read(&index).unwrap(), b"earlier index");
    assert!(world.root.join("alpha/SKILL.md").is_file());
}

#[test]
fn nothing_moved_means_no_build_and_exit_code_0() {
    let world = World::new();
    world.failing_build();
    world.agent_skills(".claude");
    let report = run(&world, &world.request(&["claude"]));
    assert_eq!(report.exit_code, 0);
    assert!(
        report
            .notes
            .iter()
            .all(|note| note.kind != NoteKind::ClosingBuild)
    );
}

#[test]
fn a_dry_run_changes_nothing_and_creates_no_lock_or_temporary_folder() {
    let world = World::new();
    let claude = world.agent_skills(".claude");
    let codex = world.agent_skills(".codex");
    skill(&claude, "alpha", "x", &[]);
    skill(&claude, "review", "one", &[]);
    skill(&codex, "review", "two", &[]);
    fs::write(world.root.join("skill-finder.index.sqlite"), b"index").unwrap();
    let before = snapshot(world.tmp.path());
    let resolved = world.resolved();
    let request = world.dry(&["claude", "codex"]);
    let plan = migrate::plan(&request, &resolved, &world.env).unwrap();
    let _ = migrate::render_text(&plan);
    let _ = migrate::render_json(&plan);
    let _ = migrate::checklist_rows(&request, &resolved, &world.env).unwrap();
    let after = snapshot(world.tmp.path());
    assert_eq!(before, after);
    assert!(
        after
            .iter()
            .all(|e| !e.contains(".migrating-") && !e.contains("lock"))
    );
}

#[test]
fn a_real_run_changes_exactly_what_the_plan_lists() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    let codex = world.agent_skills(".codex");
    skill(&claude, "alpha", "x", &[]);
    skill(&claude, "same", "s", &[]);
    skill(&codex, "same", "s", &[]);
    skill(&claude, "review", "one", &[]);
    skill(&codex, "review", "two", &[]);
    let request = world.request(&["claude", "codex"]);
    let resolved = world.resolved();
    let plan = migrate::plan(&request, &resolved, &world.env).unwrap();
    migrate::execute(&plan, &resolved, &world.env).unwrap();
    for action in &plan.fs_actions {
        let source = action.source.as_deref().map(std::path::Path::new);
        let dest = action.destination.as_deref().map(std::path::Path::new);
        match action.op {
            FsOp::Rename | FsOp::CreateDir | FsOp::InstallBootstrap => {
                assert!(dest.unwrap().exists())
            }
            FsOp::Remove => assert!(!source.unwrap().exists()),
            _ => {}
        }
    }
    let mut expected_root = vec![".claude", ".codex", "alpha", "same"];
    expected_root.sort();
    let mut actual = children(&world.root);
    actual.retain(|n| n != "skill-finder.index.sqlite");
    assert_eq!(actual, expected_root);
    assert_eq!(children(&world.root.join(".claude")), vec!["review"]);
    assert_eq!(children(&world.root.join(".codex")), vec!["review"]);
}

#[test]
fn a_destination_that_appears_meanwhile_becomes_a_conflict_and_the_source_stays() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "x", &[]);
    let request = world.request(&["claude"]);
    let resolved = world.resolved();
    let plan = migrate::plan(&request, &resolved, &world.env).unwrap();
    skill(&world.root, "alpha", "appeared later", &[]);
    let report = migrate::execute(&plan, &resolved, &world.env).unwrap();
    assert_eq!(report.outcomes["alpha@claude"], Outcome::Skipped);
    assert!(claude.join("alpha/SKILL.md").is_file());
    assert!(
        fs::read_to_string(world.root.join("alpha/SKILL.md"))
            .unwrap()
            .contains("appeared later")
    );
    assert!(
        children(&world.root)
            .iter()
            .all(|n| !n.contains(".migrating-"))
    );
}

#[test]
fn a_source_that_changes_after_planning_fails_verification_and_stays_in_place() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    let alpha = skill(&claude, "alpha", "x", &[]);
    skill(&claude, "beta", "y", &[]);
    let request = world.request(&["claude"]);
    let resolved = world.resolved();
    let plan = migrate::plan(&request, &resolved, &world.env).unwrap();
    fs::write(alpha.join("extra.txt"), "changed after planning").unwrap();
    let report = migrate::execute(&plan, &resolved, &world.env).unwrap();
    assert_eq!(report.outcomes["alpha@claude"], Outcome::Failed);
    assert_eq!(report.outcomes["beta@claude"], Outcome::Moved);
    assert_eq!(report.exit_code, 1);
    assert!(alpha.join("SKILL.md").is_file());
    assert!(!world.root.join("alpha").exists());
    assert!(
        children(&world.root)
            .iter()
            .all(|n| !n.contains(".migrating-"))
    );
}

#[test]
fn the_default_agent_seed_is_written_by_a_real_run_and_only_listed_by_a_dry_run() {
    let world = World::new();
    skill(&world.agent_skills(".claude"), "alpha", "x", &[]);
    let dry = migrate::plan(&world.dry(&["claude"]), &world.resolved(), &world.env).unwrap();
    assert!(dry.fs_actions.iter().any(|a| a.op == FsOp::SeedConfig));
    assert!(!world.install.join("skill-finder.toml").exists());
    world.failing_build();
    run(&world, &world.request(&["claude"]));
    let text = fs::read_to_string(world.install.join("skill-finder.toml")).unwrap();
    assert!(text.starts_with(
        "[skills]
discovery_depth = -1
"
    ));
    assert!(text.contains("[agents.home]") && text.contains("[agents.redirect]"));
    assert!(!world.install.join("skill-finder.local.toml").exists());
}

#[test]
fn the_index_preview_reports_missing_only_when_the_file_is_absent() {
    let world = World::new();
    skill(&world.agent_skills(".claude"), "alpha", "x", &[]);
    let plan = migrate::plan(&world.dry(&["claude"]), &world.resolved(), &world.env).unwrap();
    assert_eq!(plan.index.action, migrate::IndexAction::IncrementalBuild);
    assert!(plan.index.index_missing);
    assert!(migrate::render_text(&plan).contains("  Index missing: yes\n"));

    fs::write(&plan.index_path, "invalid SQLite file").unwrap();
    let plan = migrate::plan(&world.dry(&["claude"]), &world.resolved(), &world.env).unwrap();
    assert_eq!(plan.index.action, migrate::IndexAction::IncrementalBuild);
    assert!(!plan.index.index_missing);
    let text = migrate::render_text(&plan);
    assert!(!text.contains("Index missing: no"));
    assert!(text.contains("Index file exists but cannot be used:"));
    assert!(
        text.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .contains("The build will create a new one from all skills.")
    );
    assert!(text.lines().all(|line| line.chars().count() <= 78));
    let json: serde_json::Value = serde_json::from_str(&migrate::render_json(&plan)).unwrap();
    assert_eq!(json["report_version"], 1);
    assert_eq!(json["index"]["index_missing"], false);
    assert!(json["index"]["reason"].is_string());
}

#[test]
fn an_absent_index_without_wanted_skills_is_still_reported_as_missing() {
    // The text describes physical absence even when there is nothing to index.
    let world = World::new();
    fs::create_dir_all(world.agent_skills(".claude")).unwrap();
    let plan = migrate::plan(&world.dry(&["claude"]), &world.resolved(), &world.env).unwrap();
    assert_eq!(plan.index.action, migrate::IndexAction::None);
    assert!(!plan.index.index_missing);
    assert_eq!(
        plan.index
            .reason
            .as_ref()
            .map(ToString::to_string)
            .as_deref(),
        Some("No index exists and there are no skills to index.")
    );
    assert!(migrate::render_text(&plan).contains("  Index missing: yes\n"));
}
