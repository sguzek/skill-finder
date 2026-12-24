//! Tests of the agent registry: seed, configuration, redirects, discovery and path rules.

mod migrate_support;

use migrate_support::*;
use skill_finder::migrate::{self, registry};
use std::fs;

fn values(text: &str) -> toml::Value {
    toml::from_str(text).unwrap()
}

#[test]
fn the_default_seed_lists_the_agents_homes_and_redirects_of_the_contract() {
    let seed = registry::default_seed();
    assert_eq!(seed.len(), 25);
    let get = |name: &str| seed.iter().find(|s| s.name == name).unwrap().clone();
    assert_eq!(get("claude").home, ".claude");
    assert_eq!(get("claude").redirect.as_deref(), Some("CLAUDE_CONFIG_DIR"));
    assert_eq!(
        get("gemini").redirect.as_deref(),
        Some("GEMINI_CLI_HOME/.gemini")
    );
    assert_eq!(get("windsurf").home, ".codeium/windsurf");
    assert_eq!(
        get("opencode").redirect.as_deref(),
        Some("XDG_CONFIG_HOME/opencode")
    );
    assert_eq!(get("amp").redirect, None);
    assert_eq!(get("agents").home, ".agents");
    assert_eq!(get("trae-cn").home, ".trae-cn");
}

#[test]
fn the_seed_text_is_valid_configuration_that_reads_back_as_the_seed() {
    let parsed = values(&registry::seed_text());
    let mut read = registry::configured(&parsed).unwrap();
    let mut seed = registry::default_seed();
    read.sort_by(|a, b| a.name.cmp(&b.name));
    seed.sort_by(|a, b| a.name.cmp(&b.name));
    assert_eq!(read, seed);
}

#[test]
fn without_an_agents_section_the_seed_is_used_in_memory() {
    let specs = registry::configured(&values("[output]\nmax_results_default = 3\n")).unwrap();
    assert_eq!(specs.len(), 25);
}

#[test]
fn an_existing_agents_section_is_not_merged_with_the_seed() {
    let specs = registry::configured(&values("[agents.home]\nnewagent = '.newagent'\n")).unwrap();
    assert_eq!(specs.len(), 1);
    assert_eq!(specs[0].name, "newagent");
    assert_eq!(specs[0].redirect, None);
}

#[test]
fn invalid_agent_entries_are_configuration_errors_that_name_the_key() {
    for (text, key) in [
        ("[agents.home]\nbad = 'C:/abs'\n", "agents.home.bad"),
        ("[agents.home]\nbad = '../up'\n", "agents.home.bad"),
        ("[agents.home]\nbad = ''\n", "agents.home.bad"),
        ("[agents.home]\nBad = '.bad'\n", "agents.home.Bad"),
        (
            "[agents.home]\nok = '.ok'\n[agents.redirect]\nother = 'X'\n",
            "agents.redirect.other",
        ),
    ] {
        let error = registry::configured(&values(text)).unwrap_err();
        assert!(error.contains(key), "{error}");
    }
}

#[test]
fn a_new_agent_added_to_the_configuration_is_read_without_a_program_change() {
    let world = World::new();
    fs::write(
        world.install.join("skill-finder.toml"),
        "[agents.home]\nnewagent = '.newagent'\n",
    )
    .unwrap();
    skill(&world.profile.join(".newagent/skills"), "alpha", "x", &[]);
    let plan = migrate::plan(&world.dry(&["newagent"]), &world.resolved(), &world.env).unwrap();
    assert_eq!(plan.skills[0].name, "alpha");
    assert!(plan.agents[0].scope_folder.ends_with(".newagent"));
}

#[test]
fn an_existing_agents_section_without_cursor_makes_cursor_unknown_unless_discovered() {
    let world = World::new();
    fs::write(
        world.install.join("skill-finder.toml"),
        "[agents.home]\nclaude = '.claude'\n",
    )
    .unwrap();
    let error = migrate::plan(&world.dry(&["cursor"]), &world.resolved(), &world.env).unwrap_err();
    assert_eq!(error.exit_code, 2);
    skill(&world.profile.join(".cursor/skills"), "alpha", "x", &[]);
    assert!(migrate::plan(&world.dry(&["cursor"]), &world.resolved(), &world.env).is_ok());
}

#[test]
fn seeding_creates_the_adjacent_file_when_none_exists() {
    let world = World::new();
    migrate::seed_agents_if_missing(&world.resolved(), None).unwrap();
    let text = fs::read_to_string(world.install.join("skill-finder.toml")).unwrap();
    assert_eq!(
        text,
        format!(
            "{}{}",
            include_str!("../defaults.toml"),
            registry::seed_text()
        )
    );
}

#[test]
fn seeding_appends_and_keeps_the_existing_text_byte_identical() {
    let world = World::new();
    let original = "# my settings\n[output]\nmax_results_default = 4\n";
    fs::write(world.install.join("skill-finder.toml"), original).unwrap();
    migrate::seed_agents_if_missing(&world.resolved(), None).unwrap();
    let text = fs::read_to_string(world.install.join("skill-finder.toml")).unwrap();
    assert!(text.starts_with(original));
    assert!(registry::has_agents_home(&values(&text)));
}

#[test]
fn seeding_changes_nothing_when_agents_home_exists() {
    let world = World::new();
    let original = "[agents.home]\nonly = '.only'\n";
    fs::write(world.install.join("skill-finder.toml"), original).unwrap();
    migrate::seed_agents_if_missing(&world.resolved(), None).unwrap();
    assert_eq!(
        fs::read_to_string(world.install.join("skill-finder.toml")).unwrap(),
        original
    );
}

#[test]
fn seeding_writes_the_explicit_config_file_and_never_the_local_overlay() {
    let world = World::new();
    fs::write(
        world.install.join("skill-finder.local.toml"),
        "[output]\nmax_results_default = 2\n",
    )
    .unwrap();
    let explicit = world.tmp.path().join("chosen.toml");
    migrate::seed_agents_if_missing(&world.resolved(), Some(&explicit)).unwrap();
    assert!(explicit.is_file());
    assert!(!world.install.join("skill-finder.toml").exists());
    assert_eq!(
        fs::read_to_string(world.install.join("skill-finder.local.toml")).unwrap(),
        "[output]\nmax_results_default = 2\n"
    );
}

#[test]
fn a_failed_seed_write_returns_text_naming_the_file() {
    let world = World::new();
    let blocker = world.tmp.path().join("blocker");
    fs::write(&blocker, "a file").unwrap();
    let target = blocker.join("skill-finder.toml");
    let error = migrate::seed_agents_if_missing(&world.resolved(), Some(&target)).unwrap_err();
    assert!(error.contains("skill-finder.toml"));
}

#[test]
fn gemini_cli_home_makes_the_skill_folder_a_gemini_subfolder_of_that_path() {
    let mut world = World::new();
    let base = world.tmp.path().join("geminihome");
    skill(&base.join(".gemini/skills"), "alpha", "x", &[]);
    world.env.vars.insert(
        "GEMINI_CLI_HOME".into(),
        base.to_string_lossy().into_owned(),
    );
    let plan = migrate::plan(&world.dry(&["gemini"]), &world.resolved(), &world.env).unwrap();
    assert!(
        plan.agents[0]
            .skill_folder
            .replace('\\', "/")
            .ends_with("geminihome/.gemini/skills")
    );
    assert_eq!(plan.skills[0].name, "alpha");
}

#[test]
fn a_redirect_to_a_junction_is_followed_to_its_target() {
    let mut world = World::new();
    let target = world.tmp.path().join("real-codex");
    skill(&target.join("skills"), "alpha", "x", &[]);
    let link = world.tmp.path().join("link-codex");
    if !make_link(&link, &target) {
        return;
    }
    world
        .env
        .vars
        .insert("CODEX_HOME".into(), link.to_string_lossy().into_owned());
    let plan = migrate::plan(&world.dry(&["codex"]), &world.resolved(), &world.env).unwrap();
    assert!(plan.agents[0].found);
    assert!(plan.agents[0].home.to_lowercase().contains("real-codex"));
}

#[cfg(windows)]
#[test]
fn overlap_and_same_folder_checks_ignore_drive_and_folder_case() {
    let world = World::new();
    let claude = world.agent_skills(".claude");
    let upper = claude.to_string_lossy().to_uppercase();
    let mut request = world.dry(&["claude"]);
    request.skills_root = Some(upper.into());
    let error = migrate::plan(&request, &world.resolved(), &world.env).unwrap_err();
    assert_eq!(error.exit_code, 2);
    assert!(migrate::paths::same(
        &claude,
        std::path::Path::new(&claude.to_string_lossy().to_lowercase())
    ));
}

#[cfg(windows)]
#[test]
fn a_redirect_value_that_is_not_a_full_drive_or_unc_path_is_ignored() {
    assert!(migrate::paths::is_absolute_value(r"D:\x"));
    assert!(migrate::paths::is_absolute_value(r"\\server\share\x"));
    assert!(!migrate::paths::is_absolute_value(r"\x"));
    assert!(!migrate::paths::is_absolute_value("D:x"));
    assert!(!migrate::paths::is_absolute_value(""));
}

#[test]
fn the_extended_length_prefix_is_removed_from_displayed_paths() {
    assert_eq!(
        migrate::paths::strip_verbatim(std::path::Path::new(r"\\?\C:\a\b")).to_string_lossy(),
        r"C:\a\b"
    );
    assert_eq!(
        migrate::paths::strip_verbatim(std::path::Path::new(r"\\?\UNC\srv\share\x"))
            .to_string_lossy(),
        r"\\srv\share\x"
    );
}

#[test]
fn discovery_finds_dot_folders_with_valid_skills_and_ignores_tools_and_empty_folders() {
    let world = World::new();
    skill(&world.profile.join(".myagent/skills"), "s", "x", &[]);
    skill(&world.profile.join(".git/skills"), "s", "x", &[]);
    skill(&world.profile.join(".cache/skills"), "s", "x", &[]);
    fs::create_dir_all(world.profile.join(".npm/skills/s")).unwrap();
    fs::create_dir_all(world.profile.join(".empty/skills/not-a-skill")).unwrap();
    let (found, ambiguous) = registry::discover(&world.profile, &[]);
    let names: Vec<&str> = found.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, vec!["myagent"]);
    assert!(ambiguous.is_empty());
}

#[test]
fn discovery_reads_one_level_below_dot_config() {
    let world = World::new();
    skill(&world.profile.join(".config/foo/skills"), "s", "x", &[]);
    let (found, _) = registry::discover(&world.profile, &[]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "foo");
}

#[test]
fn a_name_found_in_two_places_is_reported_and_used_by_neither() {
    let world = World::new();
    skill(&world.profile.join(".foo/skills"), "s", "x", &[]);
    skill(&world.profile.join(".config/foo/skills"), "s", "x", &[]);
    let (found, ambiguous) = registry::discover(&world.profile, &[]);
    assert!(found.is_empty());
    assert_eq!(ambiguous, vec!["foo"]);
    let error = migrate::plan(&world.dry(&["foo"]), &world.resolved(), &world.env).unwrap_err();
    assert_eq!(error.exit_code, 2);
    assert!(error.message.contains("foo"));
}

#[test]
fn discovery_does_not_list_agents_that_are_already_configured() {
    let world = World::new();
    skill(&world.profile.join(".claude/skills"), "s", "x", &[]);
    let (found, _) = registry::discover(&world.profile, &["claude".to_owned()]);
    assert!(found.is_empty());
}

#[test]
fn a_discovered_dot_folder_that_is_a_junction_is_not_an_agent() {
    let world = World::new();
    let target = world.tmp.path().join("target-agent");
    skill(&target.join("skills"), "s", "x", &[]);
    if !make_link(&world.profile.join(".linked"), &target) {
        return;
    }
    let (found, _) = registry::discover(&world.profile, &[]);
    assert!(found.is_empty());
}
