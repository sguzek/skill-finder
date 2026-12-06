use skill_finder::indexing::config::{Config, Overrides};
use skill_finder::settings;
use std::fs;
use std::path::{Path, PathBuf};

/// A temporary installation whose `skill-finder.toml` holds `text`; the binary sits in `bin`.
fn installed(text: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin/skill-finder.exe");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    fs::write(bin.parent().unwrap().join("skill-finder.toml"), text).unwrap();
    (dir, bin)
}

fn resolved_for(bin: &Path) -> settings::Resolved {
    settings::load(bin, None, None, None).unwrap()
}

#[test]
fn an_explicit_index_override_is_reported_as_the_output() {
    let (dir, bin) = installed("");
    let custom = dir.path().join("custom.sqlite");
    let options = Overrides {
        output: Some(custom.clone()),
        ..Default::default()
    };
    let config = Config::load(&bin, None, &options).unwrap();
    assert_eq!(config.output, Some(custom));
}

#[test]
fn the_default_index_is_not_reported_as_an_output() {
    let (_dir, bin) = installed("");
    let config = Config::load(&bin, None, &Overrides::default()).unwrap();
    assert!(config.output.is_none());
}

#[test]
fn a_root_override_equal_to_the_resolved_root_keeps_the_default_output() {
    let (_dir, bin) = installed("");
    let resolved = resolved_for(&bin);
    let options = Overrides {
        skills_root: Some(resolved.root.clone()),
        ..Default::default()
    };
    let config = Config::load(&bin, None, &options).unwrap();
    assert!(config.output.is_none());
}

#[test]
fn a_root_override_to_another_folder_reports_the_resolved_index_as_output() {
    let (dir, bin) = installed("");
    let library = dir.path().join("library");
    fs::create_dir_all(&library).unwrap();
    let resolved = resolved_for(&bin);
    let options = Overrides {
        skills_root: Some(library),
        ..Default::default()
    };
    let config = Config::load(&bin, None, &options).unwrap();
    assert_eq!(config.output, Some(resolved.index_path));
}

#[test]
fn a_root_override_marks_the_root_as_not_inferred() {
    let (_dir, bin) = installed("");
    let resolved = resolved_for(&bin);
    let options = Overrides {
        skills_root: Some(resolved.root),
        ..Default::default()
    };
    let config = Config::load(&bin, None, &options).unwrap();
    assert!(!config.inferred_root);
}

#[test]
fn a_discovery_depth_override_replaces_the_configured_depth_in_a_build() {
    let (_dir, bin) = installed("[skills]\ndiscovery_depth=2\n");
    let options = Overrides {
        discovery_depth: Some(4),
        ..Default::default()
    };
    let config = Config::load(&bin, None, &options).unwrap();
    assert_eq!(config.skills.discovery_depth, 4);
}

#[test]
fn without_an_override_the_configured_discovery_depth_is_used() {
    let (_dir, bin) = installed("[skills]\ndiscovery_depth=2\n");
    let config = Config::load(&bin, None, &Overrides::default()).unwrap();
    assert_eq!(config.skills.discovery_depth, 2);
}
