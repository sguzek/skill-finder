use skill_finder::indexing::config::{Config, Overrides};
use skill_finder::indexing::discovery::discover;
use std::fs;
use std::path::PathBuf;

const DEFAULT_GIT_EXCLUDE: &str = "**/.git/**";

/// A temporary installation whose `skill-finder.toml` holds `text`; the binary sits in `bin`.
fn installed(text: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin/skill-finder.exe");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    fs::write(bin.parent().unwrap().join("skill-finder.toml"), text).unwrap();
    (dir, bin)
}

fn load_error(text: &str) -> String {
    let (_dir, bin) = installed(text);
    Config::load(&bin, None, &Overrides::default()).unwrap_err()
}

#[test]
fn an_override_exclude_pattern_that_escapes_the_root_names_the_option() {
    let (_dir, bin) = installed("");
    let options = Overrides {
        exclude_paths: vec!["../escape".into()],
        ..Default::default()
    };
    let err = Config::load(&bin, None, &options).unwrap_err();
    assert!(err.contains("--exclude-path"), "{err}");
}

#[test]
fn an_include_pattern_that_escapes_the_root_names_the_setting() {
    let err = load_error("[skills]\ninclude_dirs=['../escape']\n");
    assert!(err.contains("skills.include_dirs"), "{err}");
}

#[test]
fn an_exclude_pattern_that_is_absolute_names_the_setting() {
    let err = load_error("[skills]\nexclude_paths=['/absolute/**']\n");
    assert!(err.contains("skills.exclude_paths"), "{err}");
}

#[test]
fn an_override_exclude_pattern_is_added_after_the_default_excludes() {
    let (_dir, bin) = installed("");
    let options = Overrides {
        exclude_paths: vec!["extra/**".into()],
        ..Default::default()
    };
    let config = Config::load(&bin, None, &options).unwrap();
    assert!(config.skills.exclude_paths.iter().any(|p| p == "extra/**"));
    assert!(
        config
            .skills
            .exclude_paths
            .iter()
            .any(|p| p == DEFAULT_GIT_EXCLUDE)
    );
}

#[test]
fn configured_exclude_patterns_replace_the_default_excludes() {
    let (_dir, bin) = installed("[skills]\nexclude_paths=['custom/**']\n");
    let config = Config::load(&bin, None, &Overrides::default()).unwrap();
    assert!(config.skills.exclude_paths.iter().any(|p| p == "custom/**"));
    assert!(
        !config
            .skills
            .exclude_paths
            .iter()
            .any(|p| p == DEFAULT_GIT_EXCLUDE)
    );
}

#[test]
fn default_excludes_apply_when_no_exclude_pattern_is_configured() {
    let (_dir, bin) = installed("");
    let config = Config::load(&bin, None, &Overrides::default()).unwrap();
    assert!(
        config
            .skills
            .exclude_paths
            .iter()
            .any(|p| p == DEFAULT_GIT_EXCLUDE)
    );
}

#[test]
fn a_discovery_depth_override_replaces_the_configured_depth() {
    let (_dir, bin) = installed("[skills]\ndiscovery_depth=2\n");
    let options = Overrides {
        discovery_depth: Some(4),
        ..Default::default()
    };
    let config = Config::load(&bin, None, &options).unwrap();
    assert_eq!(config.skills.discovery_depth, 4);
}

#[test]
fn a_skills_root_override_must_name_an_existing_folder() {
    let (dir, bin) = installed("");
    let options = Overrides {
        skills_root: Some(dir.path().join("missing-library")),
        ..Default::default()
    };
    let err = Config::load(&bin, None, &options).unwrap_err();
    assert!(err.contains("Cannot find the skills folder"), "{err}");
}

#[test]
fn a_configured_value_of_the_wrong_type_reports_the_invalid_setting() {
    // A discovery setting with the wrong TOML type names the affected key.
    let error = load_error("[skills]\ndiscovery_depth='many'\n");
    assert!(error.contains("skills.discovery_depth"), "{error}");
}

#[test]
fn an_index_file_in_the_root_does_not_exclude_the_root_itself() {
    let (_dir, bin) = installed("[index]\npath='index.sqlite'\n");
    let root = bin.parent().unwrap();
    fs::create_dir_all(root.join("x")).unwrap();
    fs::write(
        root.join("x/SKILL.md"),
        "---\nname: x\ndescription: d\n---\n",
    )
    .unwrap();
    let config = Config::load(&bin, None, &Overrides::default()).unwrap();
    let found = discover(&config.skills.root, 0, &config.skills.exclude_paths, &[]).unwrap();
    assert_eq!(found.skills.len(), 1);
}

#[test]
fn the_default_excludes_apply_when_the_configuration_is_only_inspected() {
    let (_dir, bin) = installed("");
    let resolved = skill_finder::settings::load(&bin, None, None, None).unwrap();
    let inspection = Config::for_inspection(&resolved).unwrap();
    assert!(
        inspection
            .skills
            .exclude_paths
            .iter()
            .any(|p| p == DEFAULT_GIT_EXCLUDE)
    );
}

#[test]
fn an_index_file_in_the_root_is_listed_among_the_exclusions() {
    let (_dir, bin) = installed("[index]\npath='index.sqlite'\n");
    let config = Config::load(&bin, None, &Overrides::default()).unwrap();
    assert!(
        config
            .skills
            .exclude_paths
            .iter()
            .any(|p| p == "index.sqlite")
    );
}

#[test]
fn a_configured_skills_root_is_not_reported_as_inferred() {
    let (dir, bin) = installed("");
    let library = dir.path().join("library");
    fs::create_dir_all(&library).unwrap();
    fs::write(
        bin.parent().unwrap().join("skill-finder.toml"),
        format!(
            "[skills]\nroot='{}'\n",
            library.display().to_string().replace('\\', "\\\\")
        ),
    )
    .unwrap();
    let config = Config::load(&bin, None, &Overrides::default()).unwrap();
    assert!(!config.inferred_root);
    assert_eq!(config.skills.root, library);
}

#[test]
fn a_default_root_is_reported_as_inferred() {
    let (_dir, bin) = installed("");
    let config = Config::load(&bin, None, &Overrides::default()).unwrap();
    assert!(config.inferred_root);
}

#[test]
fn the_state_folder_of_the_index_is_not_a_skill_source() {
    let (_dir, bin) = installed("[index]\npath='index.sqlite'\n");
    let root = bin.parent().unwrap();
    let state = root.join("index.sqlite.state/q");
    fs::create_dir_all(&state).unwrap();
    fs::write(
        state.join("SKILL.md"),
        "---\nname: q\ndescription: d\n---\n",
    )
    .unwrap();
    let config = Config::load(&bin, None, &Overrides::default()).unwrap();
    let found = discover(&config.skills.root, 0, &config.skills.exclude_paths, &[]).unwrap();
    assert!(found.skills.is_empty());
}
