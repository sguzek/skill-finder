//! Pinned behavior of the migrate plan builder (`src/migrate/plan_build.rs`).
//! These tests describe what the planner decides today. They must keep passing after refactoring.

mod migrate_support;

use migrate_support::*;
use skill_finder::migrate::{self, Disposition, FsOp, MigratePlan, SkillPlan};
use std::fs;
use std::path::Path;

fn text(path: &Path) -> String {
    migrate::paths::display(path)
}

fn plan_for(world: &World, request: &migrate::MigrateRequest) -> MigratePlan {
    migrate::plan(request, &world.resolved(), &world.env).unwrap()
}

fn find<'a>(plan: &'a MigratePlan, name: &str, agent: &str) -> &'a SkillPlan {
    plan.skills
        .iter()
        .find(|s| s.name == name && s.agent.as_deref() == Some(agent))
        .unwrap_or_else(|| panic!("no plan entry for {name} in {agent}"))
}

fn has_action(plan: &MigratePlan, op: FsOp, destination: &Path) -> bool {
    let wanted = text(destination);
    plan.fs_actions
        .iter()
        .any(|a| a.op == op && a.destination.as_deref() == Some(wanted.as_str()))
}

fn warning_codes(plan: &MigratePlan) -> Vec<String> {
    plan.warnings.iter().map(|w| w.code.clone()).collect()
}

#[test]
fn the_index_path_given_on_the_command_line_is_used_as_is() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "a", &[]);
    let custom = world.tmp.path().join("custom.sqlite");
    let request = migrate::MigrateRequest {
        index_path: Some(custom.clone()),
        ..world.request(&["claude"])
    };
    let plan = plan_for(&world, &request);
    assert_eq!(plan.index_path, text(&custom));
}

#[test]
fn the_index_goes_inside_the_root_when_only_the_root_is_given() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "a", &[]);
    let plan = plan_for(&world, &world.request(&["claude"]));
    assert_eq!(
        plan.index_path,
        text(&world.root.join("skill-finder.index.sqlite"))
    );
}

#[test]
fn the_resolved_index_is_kept_when_the_root_is_given_by_the_environment() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "a", &[]);
    let resolved = world.resolved_with_env_root();
    let request = migrate::MigrateRequest {
        skills_root: Some(world.root.clone()),
        ..world.request(&["claude"])
    };
    let plan = migrate::plan(&request, &resolved, &world.env).unwrap();
    assert_eq!(plan.index_path, text(&resolved.index_path));
}

#[test]
fn an_explicit_index_is_kept_when_only_the_root_flag_is_given() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "a", &[]);
    let explicit = world.tmp.path().join("explicit.sqlite");
    let resolved = skill_finder::settings::load(
        &world.install.join("skill-finder.exe"),
        None,
        None,
        Some(&explicit),
    )
    .unwrap();
    assert!(resolved.explicit_index);
    let plan = migrate::plan(&world.request(&["claude"]), &resolved, &world.env).unwrap();
    assert_eq!(plan.index_path, text(&explicit));
}

#[test]
fn the_root_comes_from_the_environment_when_no_root_flag_is_given() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "a", &[]);
    let request = migrate::MigrateRequest {
        agents: vec!["claude".to_owned()],
        no_confirm: true,
        ..migrate::MigrateRequest::default()
    };
    let plan = migrate::plan(&request, &world.resolved_with_env_root(), &world.env).unwrap();
    assert_eq!(plan.skills_root, text(&world.root));
}

#[test]
fn a_missing_root_and_index_without_a_root_flag_is_an_argument_error() {
    let world = World::new();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "a", &[]);
    let request = migrate::MigrateRequest {
        agents: vec!["claude".to_owned()],
        ..migrate::MigrateRequest::default()
    };
    let error = migrate::plan(&request, &world.resolved(), &world.env).unwrap_err();
    assert_eq!(error.exit_code, 2);
    assert!(error.message.starts_with("No skills root is set."));
}

#[test]
fn an_agent_whose_skill_folder_is_a_file_gives_an_unreadable_warning() {
    let world = World::new();
    world.failing_build();
    let agent_home = world.profile.join(".claude");
    fs::create_dir_all(&agent_home).unwrap();
    fs::write(agent_home.join("skills"), "not a folder").unwrap();
    let plan = plan_for(&world, &world.request(&["claude"]));
    let warning = plan
        .warnings
        .iter()
        .find(|w| w.code == "agent_unreadable")
        .expect("an agent_unreadable warning");
    assert_eq!(warning.agent.as_deref(), Some("claude"));
    assert!(warning.message.starts_with("Agent claude: cannot read "));
    assert!(warning.message.ends_with(". Skipped."));
}

#[test]
fn a_named_agent_with_a_missing_skill_folder_is_an_argument_error_that_names_the_folder() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "a", &[]);
    let error = migrate::plan(
        &world.request(&["claude", "codex"]),
        &world.resolved(),
        &world.env,
    )
    .unwrap_err();
    assert_eq!(error.exit_code, 2);
    assert_eq!(
        error.message,
        format!(
            "Agent codex: the skill folder {} does not exist. Nothing was changed. If the skills are in another folder, run: skill-finder migrate --skill-source PATH. Migrate then moves the skills from that folder and installs the skill-finder skill there.",
            text(&world.profile.join(".codex").join("skills"))
        )
    );
    assert!(!world.profile.join(".codex").exists());
}

#[test]
fn a_readable_agent_folder_gives_no_agent_warning() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "a", &[]);
    let plan = plan_for(&world, &world.request(&["claude"]));
    assert!(!warning_codes(&plan).iter().any(|c| c.starts_with("agent_")));
}

#[test]
fn a_name_not_matched_by_regex_is_skipped_with_the_regex_reason() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "a", &[]);
    skill(&claude, "beta", "b", &[]);
    let request = migrate::MigrateRequest {
        regex: Some("^alpha$".to_owned()),
        ..world.request(&["claude"])
    };
    let plan = plan_for(&world, &request);
    let beta = find(&plan, "beta", "claude");
    assert_eq!(beta.disposition, Disposition::SkipUnselected);
    assert_eq!(
        beta.reason.as_ref().map(ToString::to_string).as_deref(),
        Some("name not selected by --regex")
    );
    assert_eq!(
        find(&plan, "alpha", "claude").disposition,
        Disposition::MoveGlobal
    );
}

#[test]
fn an_unticked_checklist_box_is_skipped_with_the_not_ticked_reason() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "a", &[]);
    skill(&claude, "beta", "b", &[]);
    let request = migrate::MigrateRequest {
        unselected: vec![("beta".to_owned(), "claude".to_owned())],
        ..world.request(&["claude"])
    };
    let plan = plan_for(&world, &request);
    let beta = find(&plan, "beta", "claude");
    assert_eq!(beta.disposition, Disposition::SkipUnselected);
    assert_eq!(
        beta.reason.as_ref().map(ToString::to_string).as_deref(),
        Some("not ticked")
    );
    assert_eq!(
        find(&plan, "alpha", "claude").disposition,
        Disposition::MoveGlobal
    );
}

#[test]
fn an_identical_second_copy_is_kept_from_the_first_agent() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    let codex = world.agent_skills(".codex");
    skill(&claude, "review", "same", &[]);
    skill(&codex, "review", "same", &[]);
    let plan = plan_for(&world, &world.request(&["claude", "codex"]));
    let kept = find(&plan, "review", "codex");
    assert_eq!(kept.disposition, Disposition::RemoveDuplicate);
    assert_eq!(
        kept.reason.as_ref().map(ToString::to_string).as_deref(),
        Some("identical copy kept from claude")
    );
    assert_eq!(find(&plan, "review", "claude").reason, None);
}

#[test]
fn differing_copies_are_moved_into_each_agent_scope() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    let codex = world.agent_skills(".codex");
    skill(&claude, "review", "one", &[]);
    skill(&codex, "review", "two", &[]);
    let plan = plan_for(&world, &world.request(&["claude", "codex"]));
    for agent in ["claude", "codex"] {
        let entry = find(&plan, "review", agent);
        assert_eq!(entry.disposition, Disposition::MoveScope);
        assert_eq!(
            entry.destination.as_deref(),
            Some(text(&world.root.join(format!(".{agent}")).join("review")).as_str())
        );
        assert_eq!(
            entry.reason.as_ref().map(ToString::to_string).as_deref(),
            Some("differs: SKILL.md")
        );
    }
}

#[test]
fn a_differing_copy_already_in_its_scope_is_a_duplicate() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    let codex = world.agent_skills(".codex");
    skill(&claude, "review", "one", &[]);
    skill(&codex, "review", "two", &[]);
    skill(&world.root.join(".claude"), "review", "one", &[]);
    let plan = plan_for(&world, &world.request(&["claude", "codex"]));
    let claude_entry = find(&plan, "review", "claude");
    assert_eq!(claude_entry.disposition, Disposition::RemoveDuplicate);
    assert_eq!(
        claude_entry
            .reason
            .as_ref()
            .map(ToString::to_string)
            .as_deref(),
        Some("already in the agent scope")
    );
    assert_eq!(
        find(&plan, "review", "codex").disposition,
        Disposition::MoveScope
    );
}

#[test]
fn a_differing_copy_clashing_with_its_scope_stays_in_place() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    let codex = world.agent_skills(".codex");
    skill(&claude, "review", "one", &[]);
    skill(&codex, "review", "two", &[]);
    skill(&world.root.join(".claude"), "review", "other", &[]);
    let plan = plan_for(&world, &world.request(&["claude", "codex"]));
    let entry = find(&plan, "review", "claude");
    assert_eq!(entry.disposition, Disposition::SkipConflict);
    assert_eq!(entry.destination, None);
    assert_eq!(
        entry.reason.as_ref().map(ToString::to_string).as_deref(),
        Some("the root holds a different skill of this name")
    );
    assert!(warning_codes(&plan).contains(&"conflict".to_owned()));
}

#[test]
fn a_differing_group_with_one_ticked_copy_goes_to_the_root() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    let codex = world.agent_skills(".codex");
    skill(&claude, "review", "one", &[]);
    skill(&codex, "review", "two", &[]);
    let request = migrate::MigrateRequest {
        unselected: vec![("review".to_owned(), "codex".to_owned())],
        ..world.request(&["claude", "codex"])
    };
    let plan = plan_for(&world, &request);
    let moved = find(&plan, "review", "claude");
    assert_eq!(moved.disposition, Disposition::MoveGlobal);
    assert_eq!(
        moved.destination.as_deref(),
        Some(text(&world.root.join("review")).as_str())
    );
    let unticked = find(&plan, "review", "codex");
    assert_eq!(unticked.disposition, Disposition::SkipUnselected);
    assert_eq!(
        unticked.reason.as_ref().map(ToString::to_string).as_deref(),
        Some("not ticked")
    );
}

#[test]
fn an_identical_copy_already_in_the_root_is_a_duplicate() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "review", "same", &[]);
    skill(&world.root, "review", "same", &[]);
    let plan = plan_for(&world, &world.request(&["claude"]));
    let entry = find(&plan, "review", "claude");
    assert_eq!(entry.disposition, Disposition::RemoveDuplicate);
    assert_eq!(
        entry.reason.as_ref().map(ToString::to_string).as_deref(),
        Some("already in the root")
    );
    assert_eq!(
        entry.destination.as_deref(),
        Some(text(&world.root.join("review")).as_str())
    );
}

#[test]
fn a_skill_clashing_with_a_different_root_skill_stays_in_place() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "review", "same", &[]);
    skill(&world.root, "review", "other", &[]);
    let plan = plan_for(&world, &world.request(&["claude"]));
    let entry = find(&plan, "review", "claude");
    assert_eq!(entry.disposition, Disposition::SkipConflict);
    assert_eq!(entry.destination, None);
    assert_eq!(
        entry.reason.as_ref().map(ToString::to_string).as_deref(),
        Some("the root holds a different skill of this name")
    );
}

#[test]
fn bootstrap_is_installed_when_the_agent_has_no_skill_finder_folder() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "a", &[]);
    let plan = plan_for(&world, &world.request(&["claude"]));
    let dest = claude.join("skill-finder");
    assert!(has_action(&plan, FsOp::InstallBootstrap, &dest));
    assert!(!plan.fs_actions.iter().any(|a| a.op == FsOp::Backup));
}

#[test]
fn a_different_bootstrap_is_backed_up_before_it_is_replaced() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "a", &[]);
    skill(&claude, "skill-finder", "old bootstrap", &[]);
    let plan = plan_for(&world, &world.request(&["claude"]));
    let dest = claude.join("skill-finder");
    let backup = world
        .install
        .join("backups")
        .join("testrun")
        .join("claude")
        .join("skill-finder");
    assert!(has_action(&plan, FsOp::Backup, &backup));
    assert!(has_action(&plan, FsOp::InstallBootstrap, &dest));
    let backup_at = plan
        .fs_actions
        .iter()
        .position(|a| a.op == FsOp::Backup)
        .unwrap();
    let install_at = plan
        .fs_actions
        .iter()
        .position(|a| a.op == FsOp::InstallBootstrap)
        .unwrap();
    assert!(backup_at < install_at);
}

#[test]
fn an_identical_bootstrap_is_left_alone() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "a", &[]);
    skill(&claude, "skill-finder", "bootstrap v1", &[]);
    let plan = plan_for(&world, &world.request(&["claude"]));
    let dest = claude.join("skill-finder");
    assert!(!has_action(&plan, FsOp::InstallBootstrap, &dest));
    assert!(!has_action(&plan, FsOp::Backup, &dest));
}

#[test]
fn bootstrap_is_not_planned_when_nothing_moves_for_the_agent() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "a", &[]);
    let request = migrate::MigrateRequest {
        regex: Some("^zzz$".to_owned()),
        ..world.request(&["claude"])
    };
    let plan = plan_for(&world, &request);
    assert!(
        !plan
            .fs_actions
            .iter()
            .any(|a| a.op == FsOp::InstallBootstrap)
    );
}

#[test]
fn commands_show_the_path_options_and_dry_run_flag() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "a", &[]);
    let index = world.tmp.path().join("index.sqlite");
    let config = world.tmp.path().join("cfg.toml");
    let request = migrate::MigrateRequest {
        regex: Some("^a b".to_owned()),
        dry_run: true,
        no_confirm: false,
        index_path: Some(index.clone()),
        config: Some(config.clone()),
        ..world.request(&["claude"])
    };
    let plan = plan_for(&world, &request);
    let options = format!(
        "--regex \"^a b\" --skills-root {} --index-path {} --config {}",
        text(&world.root),
        text(&index),
        text(&config)
    );
    assert_eq!(
        plan.command,
        format!("skill-finder migrate --agent claude {options} --dry-run")
    );
    assert_eq!(
        plan.real_command,
        format!("skill-finder migrate --agent claude {options} --no-confirm")
    );
}

#[test]
fn commands_show_exclude_and_no_confirm_for_a_real_run() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "a", &[]);
    let request = migrate::MigrateRequest {
        regex: Some("^zz".to_owned()),
        exclude: true,
        ..world.request(&["claude"])
    };
    let plan = plan_for(&world, &request);
    let expected = format!(
        "skill-finder migrate --agent claude --regex ^zz --exclude --skills-root {} --no-confirm",
        text(&world.root)
    );
    assert_eq!(plan.command, expected);
    assert_eq!(plan.real_command, expected);
}

#[test]
fn a_present_bootstrap_source_gives_no_missing_warning_and_exit_zero() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "a", &[]);
    let plan = plan_for(&world, &world.request(&["claude"]));
    assert!(!warning_codes(&plan).contains(&"bootstrap_source_missing".to_owned()));
    assert_eq!(plan.exit_code, 0);
}

#[test]
fn a_missing_bootstrap_source_gives_exit_code_one_when_skills_move() {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "alpha", "a", &[]);
    fs::remove_dir_all(world.install.join("skills").join("skill-finder")).unwrap();
    let plan = plan_for(&world, &world.request(&["claude"]));
    assert!(warning_codes(&plan).contains(&"bootstrap_source_missing".to_owned()));
    assert_eq!(plan.exit_code, 1);
}
