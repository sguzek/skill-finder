use skill_finder::indexing::config::{Config, Overrides};
use std::fs;

#[test]
fn generated_output_directory_is_excluded() {
    // A selected publication folder inside the library never becomes source material.
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("installation/bin/skill-finder.exe");
    let source = dir.path().join("library");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    fs::create_dir_all(source.join("generated/false-skill")).unwrap();
    fs::create_dir_all(source.join("valid")).unwrap();
    for (folder, name) in [("generated/false-skill", "false-skill"), ("valid", "valid")] {
        fs::write(
            source.join(folder).join("SKILL.md"),
            format!("---\nname: {name}\ndescription: valid description\n---\n"),
        )
        .unwrap();
    }
    let options = Overrides {
        output: Some(source.join("generated/catalogue.sqlite")),
        discovery_depth: Some(0),
        ..Default::default()
    };
    let cfg = Config::load(&bin, source.to_str(), &options).unwrap();
    let found =
        skill_finder::indexing::discovery::discover(&source, 0, &cfg.skills.exclude_paths, &[])
            .unwrap();
    assert_eq!(
        found
            .skills
            .iter()
            .map(|skill| skill.name.as_str())
            .collect::<Vec<_>>(),
        ["valid"]
    );
    fs::write(
        bin.parent().unwrap().join("skill-finder.toml"),
        format!(
            "[index]\npath='../../library/generated/catalogue.sqlite'\n[skills]\nroot='{}'\n",
            source.display().to_string().replace('\\', "\\\\")
        ),
    )
    .unwrap();
    let configured = Config::load(&bin, None, &Overrides::default()).unwrap();
    let found = skill_finder::indexing::discovery::discover(
        &source,
        0,
        &configured.skills.exclude_paths,
        &[],
    )
    .unwrap();
    assert_eq!(
        found.skills.len(),
        1,
        "Relative configured output must resolve before excluding its directory"
    );
}

#[test]
fn configured_index_and_cli_override() {
    // Config index selection is executable-relative; local values and CLI overrides take priority.
    let dir = TempDir::new();
    let bin = dir.path().join("bin/skill-finder.exe");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    fs::write(
        bin.parent().unwrap().join("skill-finder.toml"),
        "[index]\npath='../main.json'\n",
    )
    .unwrap();
    fs::write(
        bin.parent().unwrap().join("skill-finder.local.toml"),
        "[index]\npath='../local.json'\n",
    )
    .unwrap();
    let loaded = Config::load(&bin, None, &Overrides::default()).unwrap();
    assert_eq!(
        loaded.index_path(),
        bin.parent().unwrap().join("../local.json")
    );
    let explicit = dir.path().join("explicit.json");
    let options = Overrides {
        output: Some(explicit.clone()),
        ..Default::default()
    };
    assert_eq!(
        Config::load(&bin, None, &options).unwrap().index_path(),
        explicit
    );
    fs::remove_file(bin.parent().unwrap().join("skill-finder.local.toml")).unwrap();
    fs::write(
        bin.parent().unwrap().join("skill-finder.toml"),
        "[index]\npath=''\n",
    )
    .unwrap();
    assert!(
        Config::load(&bin, None, &Overrides::default())
            .unwrap_err()
            .contains("index.path")
    );
}

struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "skill-finder-config-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn defaults_use_built_in_identity_and_inferred_root() {
    // An absent configuration uses documented defaults and infers the repository root.
    let dir = TempDir::new();
    let bin = dir.path().join("bin").join("skill-finder");
    fs::create_dir_all(dir.path().join("skills")).unwrap();
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    let cfg = Config::load(&bin, None, &Overrides::default()).unwrap();
    assert_eq!(cfg.skills.root, bin.parent().unwrap());
    assert!(cfg.inferred_root);
    assert_eq!(
        cfg.identity(),
        serde_json::json!({
            "model": "ibm-granite/granite-embedding-small-english-r2",
            "dimensions": 384,
            "preprocessing_version": 2,
        })
    );
    assert_eq!(cfg.skills.discovery_depth, 1);
    let mut overrides = Overrides::default();
    overrides.exclude_paths.push("custom/**".into());
    let with_cli_exclusion = Config::load(&bin, None, &overrides).unwrap();
    assert!(
        with_cli_exclusion
            .skills
            .exclude_paths
            .iter()
            .any(|p| p == "**/.archive/**")
    );
    assert!(
        with_cli_exclusion
            .skills
            .exclude_paths
            .iter()
            .any(|p| p == "custom/**")
    );
}

#[test]
fn default_index_is_skills_root_relative_when_environment_root_is_selected() {
    // The selected source root supplies the default index while installation storage stays separate.
    let dir = TempDir::new();
    let bin = dir.path().join("install/bin/skill-finder");
    let skills = dir.path().join("library");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    fs::create_dir_all(&skills).unwrap();
    let config = Config::load(&bin, Some(skills.to_str().unwrap()), &Overrides::default()).unwrap();
    assert_eq!(config.skills.root, skills);
    assert_eq!(
        config.index_path(),
        skills.join("skill-finder.index.sqlite")
    );
}

#[test]
fn layers_deep_merge_and_cli_overrides() {
    // Local fields merge into main settings and explicit overrides have final priority.
    let dir = TempDir::new();
    fs::create_dir_all(dir.path().join("root")).unwrap();
    let bin = dir.path().join("bin").join("skill-finder");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    let root = dir
        .path()
        .join("root")
        .to_string_lossy()
        .replace('\\', "\\\\");
    fs::write(
        dir.path().join("bin/skill-finder.toml"),
        format!("[skills]\nroot = \"{root}\"\ndiscovery_depth = 4\nexclude_paths=[\"build/**\"]\n"),
    )
    .unwrap();
    fs::write(
        dir.path().join("bin/skill-finder.local.toml"),
        "[skills]\ndiscovery_depth = 7\n",
    )
    .unwrap();
    let overrides = Overrides {
        discovery_depth: Some(9),
        exclude_paths: vec!["vendor/**".into()],
        ..Overrides::default()
    };
    let cfg = Config::load(&bin, None, &overrides).unwrap();
    assert_eq!(cfg.skills.discovery_depth, 9);
    assert!(cfg.skills.exclude_paths.iter().any(|s| s == "vendor/**"));
    assert!(cfg.skills.exclude_paths.iter().any(|s| s == "build/**"));
    assert!(
        !cfg.skills
            .exclude_paths
            .iter()
            .any(|s| s == "**/.archive/**")
    );
}

#[test]
fn malformed_file_error_has_contract_shape_without_echoing_secret_text() {
    // Parse failures identify the source location and fix while omitting source values.
    let dir = TempDir::new();
    let bin = dir.path().join("bin").join("skill-finder");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    let file = dir.path().join("bin/skill-finder.toml");
    fs::write(&file, "[skills\ndiscovery_depth = \"do-not-echo-this\"\n").unwrap();
    let error = Config::load(&bin, None, &Overrides::default()).unwrap_err();
    assert!(error.starts_with("The configuration file "));
    assert!(error.contains("skill-finder.toml cannot be read: "));
    assert!(error.contains("at line 1, column "));
    assert!(error.ends_with("Fix that line, or rename the file to start with defaults."));
    assert!(!error.contains("do-not-echo-this"));
}

#[test]
fn bad_typed_setting_error_names_its_config_path() {
    // Invalid TOML value types name the affected key without repeating the value.
    let dir = TempDir::new();
    let bin = dir.path().join("bin").join("skill-finder");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    fs::write(
        dir.path().join("bin/skill-finder.toml"),
        "[skills]\ndiscovery_depth = \"secret\"\n",
    )
    .unwrap();
    let error = Config::load(&bin, None, &Overrides::default()).unwrap_err();
    assert!(error.contains("skills.discovery_depth"));
    assert!(!error.contains("secret"));
}

#[test]
fn rejects_unsafe_exclude_and_include_globs() {
    // Escaping patterns fail with setting-specific errors.
    let dir = TempDir::new();
    fs::create_dir_all(dir.path().join("root")).unwrap();
    let bin = dir.path().join("bin").join("skill-finder");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    let root = dir
        .path()
        .join("root")
        .to_string_lossy()
        .replace('\\', "\\\\");
    fs::write(
        dir.path().join("bin/skill-finder.toml"),
        format!("[skills]\nroot=\"{root}\"\nexclude_paths=[\"../outside/**\"]\n"),
    )
    .unwrap();
    let err = Config::load(&bin, None, &Overrides::default()).unwrap_err();
    assert!(err.contains("exclude_paths"));
    fs::write(
        dir.path().join("bin/skill-finder.toml"),
        format!("[skills]\nroot=\"{root}\"\ninclude_dirs=[\"nested..folder/**\"]\n"),
    )
    .unwrap();
    let err = Config::load(&bin, None, &Overrides::default()).unwrap_err();
    assert!(err.contains("skills.include_dirs"));
}

#[test]
fn inferred_root_and_index_are_next_to_the_binary() {
    // The binary folder supplies the inferred source and index locations.
    let temp = TempDir::new();
    let binary = temp.path().join("install/bin/skill-finder.exe");
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    let config = Config::load(&binary, None, &Overrides::default()).unwrap();
    assert_eq!(config.skills.root, binary.parent().unwrap());
    assert_eq!(
        config.index_path(),
        binary.parent().unwrap().join("skill-finder.index.sqlite")
    );
    assert!(
        !config
            .skills
            .exclude_paths
            .iter()
            .any(|pattern| pattern == "**")
    );
}

#[test]
fn inspection_skips_unused_discovery_validation() {
    // Stats can resolve locations even when discovery settings are stale.
    let temp = TempDir::new();
    let binary = temp.path().join("install/bin/skill-finder.exe");
    let root = temp.path().join("skills");
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    fs::create_dir_all(&root).unwrap();
    fs::write(
        binary.parent().unwrap().join("skill-finder.toml"),
        format!(
            "[skills]\nroot = {:?}\ndiscovery_depth = -1\n",
            root.to_string_lossy()
        ),
    )
    .unwrap();
    let resolved = skill_finder::settings::load(&binary, None, None, None).unwrap();
    assert!(Config::from_settings(&resolved, &Overrides::default()).is_err());
    let inspection = Config::for_inspection(&resolved).unwrap();
    assert_eq!(inspection.skills.root, root);
    assert_eq!(
        inspection.index_path(),
        root.join("skill-finder.index.sqlite")
    );
    assert_eq!(inspection.description, None);
}

#[test]
fn executable_folder_inside_library_is_excluded_without_hiding_library() {
    // A nested executable folder is generated content, while the containing skills root stays discoverable.
    let temp = TempDir::new();
    let root = temp.path().join("library");
    let binary = root.join("tools/indexer/skill-finder.exe");
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    fs::create_dir_all(&root).unwrap();
    fs::write(
        binary.parent().unwrap().join("skill-finder.toml"),
        format!(
            "[skills]\nroot='{}'\n",
            root.display().to_string().replace('\\', "\\\\")
        ),
    )
    .unwrap();
    let config = Config::load(&binary, None, &Overrides::default()).unwrap();
    assert!(
        config
            .skills
            .exclude_paths
            .iter()
            .any(|pattern| pattern == "tools/indexer/**")
    );
    assert!(
        !config
            .skills
            .exclude_paths
            .iter()
            .any(|pattern| pattern == "**")
    );
}

#[test]
fn discovery_override_does_not_relocate_selected_index() {
    // The canonical --skills-root source override leaves the resolved index location unchanged.
    let temp = TempDir::new();
    let binary = temp.path().join("install/bin/skill-finder.exe");
    let env_root = temp.path().join("environment-skills");
    let cli_root = temp.path().join("cli-skills");
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    fs::create_dir_all(&env_root).unwrap();
    fs::create_dir_all(&cli_root).unwrap();
    let overrides = Overrides {
        skills_root: Some(cli_root.clone()),
        ..Overrides::default()
    };
    let config = Config::load(&binary, env_root.to_str(), &overrides).unwrap();
    assert_eq!(config.skills.root, cli_root);
    assert_eq!(
        config.index_path(),
        env_root.join("skill-finder.index.sqlite")
    );
}

#[test]
fn explicit_config_root_beats_adjacent_index_path_and_relative_paths_use_source_file() {
    // A higher-tier root supplies its own default before a lower-tier index.path is considered.
    let temp = TempDir::new();
    let binary = temp.path().join("install/bin/skill-finder.exe");
    let explicit_dir = temp.path().join("explicit");
    let explicit_root = temp.path().join("explicit-skills");
    let adjacent_root = temp.path().join("adjacent-skills");
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    fs::create_dir_all(&explicit_dir).unwrap();
    fs::create_dir_all(&explicit_root).unwrap();
    fs::create_dir_all(&adjacent_root).unwrap();
    fs::write(
        binary.parent().unwrap().join("skill-finder.toml"),
        format!(
            "[index]\npath='lower.sqlite'\n[skills]\nroot='{}'\n",
            adjacent_root.display().to_string().replace('\\', "\\\\")
        ),
    )
    .unwrap();
    let selected = explicit_dir.join("selected.toml");
    fs::write(
        &selected,
        format!(
            "[skills]\nroot='{}'\n",
            explicit_root.display().to_string().replace('\\', "\\\\")
        ),
    )
    .unwrap();
    let overrides = Overrides {
        config: Some(selected),
        ..Overrides::default()
    };
    let config = Config::load(&binary, Some(adjacent_root.to_str().unwrap()), &overrides).unwrap();
    assert_eq!(config.skills.root, explicit_root);
    assert_eq!(
        config.index_path(),
        explicit_root.join("skill-finder.index.sqlite")
    );

    fs::write(
        explicit_dir.join("relative.toml"),
        "[index]\npath='nested/selected.sqlite'\n",
    )
    .unwrap();
    let overrides = Overrides {
        config: Some(explicit_dir.join("relative.toml")),
        ..Overrides::default()
    };
    let config = Config::load(&binary, None, &overrides).unwrap();
    assert_eq!(
        config.index_path(),
        explicit_dir.join("nested/selected.sqlite")
    );
}

#[test]
fn explicit_config_is_required_and_does_not_load_its_sibling_local_file() {
    // Explicit selection fails when absent and does not infer a second file beside that path.
    let temp = TempDir::new();
    let binary = temp.path().join("install/bin/skill-finder.exe");
    let selected_dir = temp.path().join("selected");
    let skills = temp.path().join("skills");
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    fs::create_dir_all(&selected_dir).unwrap();
    fs::create_dir_all(&skills).unwrap();
    let missing = Overrides {
        config: Some(selected_dir.join("missing.toml")),
        ..Overrides::default()
    };
    let error = Config::load(&binary, None, &missing).unwrap_err();
    assert!(error.contains("missing.toml"));
    assert!(error.contains("--config"));

    fs::write(
        selected_dir.join("chosen.toml"),
        format!(
            "[skills]\nroot='{}'\n",
            skills.display().to_string().replace('\\', "\\\\")
        ),
    )
    .unwrap();
    fs::write(
        selected_dir.join("skill-finder.local.toml"),
        "[skills]\ndiscovery_depth=-1\n",
    )
    .unwrap();
    let selected = Overrides {
        config: Some(selected_dir.join("chosen.toml")),
        ..Overrides::default()
    };
    let config = Config::load(&binary, None, &selected).unwrap();
    assert_eq!(config.skills.root, skills);
}

#[test]
fn empty_environment_root_is_rejected() {
    // An explicitly empty SKILL_ROOT is invalid instead of silently enabling inference.
    let temp = TempDir::new();
    let binary = temp.path().join("bin/skill-finder.exe");
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    let error = Config::load(&binary, Some(""), &Overrides::default()).unwrap_err();
    assert!(error.contains("SKILL_ROOT"));
}

#[test]
fn missing_skills_root_uses_the_contract_diagnostic() {
    // A missing selected root reports the canonical path and exact setting to change.
    let temp = TempDir::new();
    let binary = temp.path().join("install/bin/skill-finder.exe");
    let missing = temp.path().join("missing-skills");
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    fs::write(
        binary.parent().unwrap().join("skill-finder.toml"),
        format!("[skills]\nroot='{}'\n", missing.display()),
    )
    .unwrap();
    let error = Config::load(&binary, None, &Overrides::default()).unwrap_err();
    assert_eq!(
        error,
        format!(
            "Cannot find the skills folder: {} does not exist or cannot be read. Set skills.root in the selected configuration file, or set the SKILL_ROOT environment variable.",
            missing.display()
        )
    );
}
