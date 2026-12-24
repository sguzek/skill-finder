//! Shared settings resolution behavior.

use skill_finder::settings;
use skill_finder::{
    config::Config as FinderConfig,
    indexing::config::{Config as IndexingConfig, Overrides},
};
use std::fs;
use std::path::PathBuf;
use tempfile::tempdir;

fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let temp = tempdir().unwrap();
    let binary = temp.path().join("install/bin/skill-finder.exe");
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    let root = temp.path().join("skills");
    fs::create_dir_all(&root).unwrap();
    (temp, binary, root)
}

#[test]
fn adjacent_overlay_and_cli_index_share_resolved_locations() {
    // Local settings merge with the main file, while CLI index selection wins for both operations.
    let (temp, binary, root) = fixture();
    let binary_dir = binary.parent().unwrap();
    fs::write(
        binary_dir.join("skill-finder.toml"),
        format!(
            "[skills]\nroot = {:?}\ndiscovery_depth = 3\n",
            root.to_string_lossy()
        ),
    )
    .unwrap();
    fs::write(
        binary_dir.join("skill-finder.local.toml"),
        "[output]\nmax_results_default = 9\n[skills]\ninclude_dirs = ['vendor']\n",
    )
    .unwrap();
    let selected = temp.path().join("invocation/chosen.sqlite");
    let resolved = settings::load(&binary, None, None, Some(&selected)).unwrap();
    assert_eq!(resolved.root, root);
    assert_eq!(resolved.index_path, selected);
    assert!(resolved.explicit_index);
    assert_eq!(
        resolved.values["skills"]["discovery_depth"].as_integer(),
        Some(3)
    );
    assert_eq!(
        resolved.values["skills"]["include_dirs"][0].as_str(),
        Some("vendor")
    );
    assert_eq!(
        resolved.values["output"]["max_results_default"].as_integer(),
        Some(9)
    );
}

#[test]
fn relative_command_line_paths_use_the_invocation_directory() {
    // Relative selectors resolve against the caller's working folder, independent of executable location.
    let (_temp, binary, _root) = fixture();
    let relative_index = PathBuf::from("relative-output/selected.sqlite");
    let expected = std::env::current_dir().unwrap().join(&relative_index);
    let resolved = settings::load(&binary, None, None, Some(&relative_index)).unwrap();
    assert_eq!(resolved.index_path, expected);
    let missing_config = PathBuf::from("relative-settings/missing.toml");
    let expected_config = std::env::current_dir().unwrap().join(&missing_config);
    let error = settings::load(&binary, None, Some(&missing_config), None).unwrap_err();
    assert!(error.contains(&expected_config.display().to_string()));
    assert!(error.contains("--config PATH"));
}

#[test]
fn explicit_config_index_keeps_its_origin_and_root_priority() {
    // A selected config's relative index path uses that file's directory and its root outranks SKILL_ROOT.
    let (temp, binary, root) = fixture();
    let explicit_dir = temp.path().join("config");
    fs::create_dir_all(&explicit_dir).unwrap();
    let explicit = explicit_dir.join("selected.toml");
    fs::write(
        &explicit,
        format!(
            "[skills]\nroot = {:?}\n[index]\npath = 'db/custom.sqlite'\n",
            root.to_string_lossy()
        ),
    )
    .unwrap();
    let env_root = temp.path().join("environment");
    fs::create_dir_all(&env_root).unwrap();
    let resolved = settings::load(&binary, env_root.to_str(), Some(&explicit), None).unwrap();
    assert_eq!(resolved.root, root);
    assert_eq!(resolved.index_path, explicit_dir.join("db/custom.sqlite"));
    assert!(resolved.explicit_index);
    assert_eq!(resolved.installation_root, temp.path().join("install/bin"));
}

#[test]
fn missing_selected_root_fails_with_the_resolved_path() {
    // Resolution preserves the path while indexing build validation rejects an unavailable source.
    let (_temp, binary, _root) = fixture();
    let missing = binary.parent().unwrap().join("missing-skills");
    fs::write(
        binary.parent().unwrap().join("skill-finder.toml"),
        format!("[skills]\nroot = {:?}\n", missing.to_string_lossy()),
    )
    .unwrap();
    let resolved = settings::load(&binary, None, None, None).unwrap();
    assert_eq!(resolved.root, missing);
    assert!(FinderConfig::from_settings(&resolved).is_ok());
    let error = IndexingConfig::from_settings(&resolved, &Overrides::default()).unwrap_err();
    assert!(error.contains(&missing.display().to_string()));
    assert!(IndexingConfig::for_inspection(&resolved).is_ok());
}

#[test]
fn command_configs_share_paths_but_validate_only_consumed_settings() {
    // Search ignores unused build-only settings while indexing rejects a malformed depth.
    let (temp, binary, root) = fixture();
    fs::write(
        binary.parent().unwrap().join("skill-finder.toml"),
        format!(
            "[skills]\nroot = {:?}\ndiscovery_depth = -1\n",
            root.to_string_lossy()
        ),
    )
    .unwrap();
    let finder = FinderConfig::load(&binary, None).unwrap();
    assert_eq!(finder.root, root);
    assert_eq!(
        finder.default_index_path(),
        root.join("skill-finder.index.sqlite")
    );
    assert!(IndexingConfig::load(&binary, None, &Overrides::default()).is_err());

    let selected = temp.path().join("index.sqlite");
    let resolved = settings::load(&binary, None, None, Some(&selected)).unwrap();
    let finder = FinderConfig::from_settings(&resolved).unwrap();
    assert_eq!(finder.index_path.as_deref(), Some(selected.as_path()));
}

/// Write `skill-finder.toml` (and optionally the local overlay) beside the fixture executable.
fn write_adjacent(binary: &std::path::Path, main: &str, local: Option<&str>) {
    let dir = binary.parent().unwrap();
    fs::write(dir.join("skill-finder.toml"), main).unwrap();
    if let Some(text) = local {
        fs::write(dir.join("skill-finder.local.toml"), text).unwrap();
    }
}

#[test]
fn models_folder_defaults_to_models_beside_the_executable() {
    // No setting anywhere: the folder is `models/` in the installation root and is not created.
    let (_temp, binary, _root) = fixture();
    let resolved = settings::load(&binary, None, None, None).unwrap();
    assert_eq!(
        resolved.models_folder,
        binary.parent().unwrap().join("models")
    );
    assert!(!resolved.models_folder.exists());
}

#[test]
fn models_folder_ignores_the_index_file_and_the_skills_root() {
    // `--index-path`, `SKILL_ROOT` and `skills.root` have no effect on the models folder.
    let (temp, binary, root) = fixture();
    write_adjacent(
        &binary,
        &format!("[skills]\nroot = {:?}\n", root.to_string_lossy()),
        None,
    );
    let expected = binary.parent().unwrap().join("models");
    let other_index = temp.path().join("elsewhere/other.sqlite");
    let by_index = settings::load(&binary, None, None, Some(&other_index)).unwrap();
    assert_eq!(by_index.models_folder, expected);
    let env_root = temp.path().join("env-root");
    fs::create_dir_all(&env_root).unwrap();
    let by_env = settings::load(&binary, env_root.to_str(), None, None).unwrap();
    assert_eq!(by_env.models_folder, expected);
}

#[test]
fn an_absolute_model_location_is_used_as_written() {
    let (temp, binary, _root) = fixture();
    let shared = temp.path().join("shared-models");
    write_adjacent(
        &binary,
        &format!("[model]\nlocation = {:?}\n", shared.to_string_lossy()),
        None,
    );
    let resolved = settings::load(&binary, None, None, None).unwrap();
    assert_eq!(resolved.models_folder, shared);
}

#[test]
fn a_relative_adjacent_model_location_resolves_from_the_executable_folder() {
    let (_temp, binary, _root) = fixture();
    write_adjacent(&binary, "[model]\nlocation = \"../shared-models\"\n", None);
    let resolved = settings::load(&binary, None, None, None).unwrap();
    assert_eq!(
        resolved.models_folder,
        binary.parent().unwrap().join("../shared-models")
    );
}

#[test]
fn a_relative_model_location_in_the_selected_file_resolves_from_that_files_folder() {
    // The `--config` file lives in another directory; its relative value starts there.
    let (temp, binary, _root) = fixture();
    let config_dir = temp.path().join("configs/team");
    fs::create_dir_all(&config_dir).unwrap();
    let config = config_dir.join("custom.toml");
    fs::write(&config, "[model]\nlocation = \"../shared-models\"\n").unwrap();
    let resolved = settings::load(&binary, None, Some(&config), None).unwrap();
    assert_eq!(resolved.models_folder, config_dir.join("../shared-models"));
}

#[test]
fn the_selected_file_overrides_the_adjacent_files() {
    let (temp, binary, _root) = fixture();
    write_adjacent(&binary, "[model]\nlocation = \"adjacent-models\"\n", None);
    let config = temp.path().join("custom.toml");
    let chosen = temp.path().join("chosen-models");
    fs::write(
        &config,
        format!("[model]\nlocation = {:?}\n", chosen.to_string_lossy()),
    )
    .unwrap();
    let resolved = settings::load(&binary, None, Some(&config), None).unwrap();
    assert_eq!(resolved.models_folder, chosen);
}

#[test]
fn a_selected_file_without_the_setting_leaves_the_adjacent_value_in_force() {
    let (temp, binary, _root) = fixture();
    write_adjacent(&binary, "[model]\nlocation = \"adjacent-models\"\n", None);
    let config = temp.path().join("custom.toml");
    fs::write(&config, "[output]\nmax_results_default = 4\n").unwrap();
    let resolved = settings::load(&binary, None, Some(&config), None).unwrap();
    assert_eq!(
        resolved.models_folder,
        binary.parent().unwrap().join("adjacent-models")
    );
}

#[test]
fn the_local_overlay_overrides_the_main_file() {
    let (_temp, binary, _root) = fixture();
    write_adjacent(
        &binary,
        "[model]\nlocation = \"main-models\"\n",
        Some("[model]\nlocation = \"local-models\"\n"),
    );
    let resolved = settings::load(&binary, None, None, None).unwrap();
    assert_eq!(
        resolved.models_folder,
        binary.parent().unwrap().join("local-models")
    );
}

#[test]
fn an_empty_model_location_in_the_adjacent_file_selects_the_default() {
    let (_temp, binary, _root) = fixture();
    write_adjacent(&binary, "[model]\nlocation = \n", None);
    let resolved = settings::load(&binary, None, None, None).unwrap();
    assert_eq!(
        resolved.models_folder,
        binary.parent().unwrap().join("models")
    );
}

#[test]
fn an_empty_model_location_in_the_selected_file_selects_the_default_and_skips_adjacent_files() {
    // The explicit empty value wins over the adjacent file, which would otherwise supply a folder.
    let (temp, binary, _root) = fixture();
    write_adjacent(
        &binary,
        "[model]
location = \"local-models\"
",
        None,
    );
    let config = temp.path().join("custom.toml");
    fs::write(
        &config,
        "[model]
location =
",
    )
    .unwrap();
    let resolved = settings::load(&binary, None, Some(&config), None).unwrap();
    assert_eq!(
        resolved.models_folder,
        binary.parent().unwrap().join("models")
    );
}

#[test]
fn a_model_location_naming_an_existing_file_is_a_startup_error() {
    let (temp, binary, _root) = fixture();
    let file = temp.path().join("not-a-folder");
    fs::write(&file, b"data").unwrap();
    write_adjacent(
        &binary,
        &format!("[model]\nlocation = {:?}\n", file.to_string_lossy()),
        None,
    );
    let error = settings::load(&binary, None, None, None).unwrap_err();
    assert!(error.contains("model.location"), "{error}");
    assert!(error.contains(&file.display().to_string()), "{error}");
}

#[test]
fn a_model_location_that_is_not_text_is_a_startup_error() {
    let (_temp, binary, _root) = fixture();
    write_adjacent(&binary, "[model]\nlocation = 5\n", None);
    let error = settings::load(&binary, None, None, None).unwrap_err();
    assert!(error.contains("model.location"), "{error}");
}

#[test]
fn every_command_accepts_the_model_table() {
    // The shared `[model]` table passes both the finder and the indexer validators.
    let (_temp, binary, root) = fixture();
    write_adjacent(&binary, "[model]\nlocation = \"models-x\"\n", None);
    let resolved = settings::load(&binary, root.to_str(), None, None).unwrap();
    assert!(FinderConfig::from_settings(&resolved).is_ok());
    assert!(IndexingConfig::from_settings(&resolved, &Overrides::default()).is_ok());
}
#[test]
fn package_pair_and_models() {
    // A package main shadows the entire native pair, with independent model defaults.
    let (_temp, binary, _) = fixture();
    let bin = binary.parent().unwrap();
    let package = bin.parent().unwrap();
    fs::write(package.join("SKILL.md"), "").unwrap();
    fs::write(bin.join("skill-finder.toml"), "[index]\npath='native'").unwrap();
    fs::write(
        bin.join("skill-finder.local.toml"),
        "[index]\npath='overlay'",
    )
    .unwrap();
    let load = || settings::load(&binary, None, None, None).unwrap();
    assert_eq!(load().index_path, bin.join("overlay"));
    assert_eq!(load().models_folder, package.join("models"));
    fs::write(package.join("skill-finder.toml"), "[index]\npath='shared'").unwrap();
    assert_eq!(load().index_path, package.join("shared"));
    assert_eq!(load().root, package);
}
#[test]
fn blanks_arrays_and_expansion() {
    // Reset one inherited setting without rewriting a multiline literal.
    let (_temp, binary, root) = fixture();
    let bin = binary.parent().unwrap();
    fs::write(
        bin.join("skill-finder.toml"),
        format!(
            "[skills]\nroot=[{:?}, {:?}]\ndiscovery_depth=3\n[index]\npath='override'",
            root, bin
        ),
    )
    .unwrap();
    fs::write(bin.join("skill-finder.local.toml"),"[skills]\ndiscovery_depth= # reset\n[index]\npath=\n[model]\nlocation='%PATH_MISSING_TEST_X%'").unwrap();
    assert!(
        settings::load(&binary, None, None, None)
            .unwrap_err()
            .contains("PATH_MISSING_TEST_X")
    );
    fs::write(
        bin.join("skill-finder.local.toml"),
        "[skills]\ndiscovery_depth= # reset\n[index]\npath=\n[other]\ns='''a\nx=\n'''",
    )
    .unwrap();
    let r = settings::load(&binary, None, None, None).unwrap();
    assert_eq!(r.index_path, settings::default_index_in(&root));
    assert_eq!(r.values["other"]["s"].as_str(), Some("a\nx=\n"));
    assert!(r.values["skills"].get("discovery_depth").is_none());
}
