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
            "[skills]\nroot = {:?}\n[embedding]\nprovider = 'local'\nmodel = 'main-model'\n",
            root.to_string_lossy()
        ),
    )
    .unwrap();
    fs::write(
        binary_dir.join("skill-finder.local.toml"),
        "[output]\nmax_results_default = 9\n[embedding]\nquery_prefix = 'query: '\n",
    )
    .unwrap();
    let selected = temp.path().join("invocation/chosen.sqlite");
    let resolved = settings::load(&binary, None, None, Some(&selected)).unwrap();
    assert_eq!(resolved.root, root);
    assert_eq!(resolved.index_path, selected);
    assert!(resolved.explicit_index);
    assert_eq!(
        resolved.values["embedding"]["model"].as_str(),
        Some("main-model")
    );
    assert_eq!(
        resolved.values["embedding"]["query_prefix"].as_str(),
        Some("query: ")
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
    // Search ignores unused build-only settings while indexing rejects an incomplete selected provider.
    let (temp, binary, root) = fixture();
    fs::write(
        binary.parent().unwrap().join("skill-finder.toml"),
        format!(
            "[skills]\nroot = {:?}\n[embedding]\nprovider = 'cli'\n",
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
