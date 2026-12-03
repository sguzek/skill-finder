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

#[test]
fn cli_options_are_flat_and_identity_excludes_transport_and_credentials() {
    // Index compatibility records encoder settings while allowing transport/credential changes.
    let dir = TempDir::new();
    let bin = dir.path().join("bin/skill-finder.exe");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    let path = bin.parent().unwrap().join("skill-finder.toml");
    let text = "[embedding]\nprovider='cli'\nmodel='encoder-v1'\ncli_program='adapter.exe'\ncli_args=['--batch']\napi_key_env='KEY_NAME'\nbatch_size=2\ndimensions=1024\nquery_prefix='query: '\ndocument_prefix='passage: '\ndocument_parameters={task='document'}\nquery_parameters={task='query'}\n";
    fs::write(&path, text).unwrap();
    let first = Config::load(&bin, None, &Overrides::default()).unwrap();
    assert_eq!(first.embedding.options.batch_size, 2);
    assert_eq!(first.identity()["dimensions"], 1024);
    assert_eq!(first.identity()["query_parameters"]["task"], "query");
    assert_eq!(first.identity()["document_prefix"], "passage: ");
    fs::write(
        &path,
        text.replace("KEY_NAME", "OTHER_KEY")
            .replace("adapter.exe", "other.exe")
            .replace("batch_size=2", "batch_size=20"),
    )
    .unwrap();
    assert_eq!(
        first.identity(),
        Config::load(&bin, None, &Overrides::default())
            .unwrap()
            .identity()
    );
    for invalid in [
        text.replace("dimensions=1024", "dimensions=0"),
        text.replace("batch_size=2", "batch_size=257"),
        text.replace("task='query'", "input='cannot override'"),
    ] {
        fs::write(&path, invalid).unwrap();
        assert!(Config::load(&bin, None, &Overrides::default()).is_err());
    }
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
fn defaults_use_local_provider_and_inferred_root() {
    // An absent configuration uses documented defaults and infers the repository root.
    let dir = TempDir::new();
    let bin = dir.path().join("bin").join("skill-finder");
    fs::create_dir_all(dir.path().join("skills")).unwrap();
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    let cfg = Config::load(&bin, None, &Overrides::default()).unwrap();
    assert_eq!(cfg.skills.root, bin.parent().unwrap());
    assert!(cfg.inferred_root);
    assert_eq!(cfg.embedding.provider, "local");
    assert_eq!(cfg.embedding.model, "BAAI/bge-small-en-v1.5");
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
    fs::write(dir.path().join("bin/skill-finder.toml"), format!("[skills]\nroot = \"{root}\"\ndiscovery_depth = 4\nexclude_paths=[\"build/**\"]\n[embedding]\nprovider=\"ollama\"\nollama_model=\"small\"\n")).unwrap();
    fs::write(
        dir.path().join("bin/skill-finder.local.toml"),
        "[skills]\ndiscovery_depth = 7\n[embedding]\nollama_url=\"http://localhost:11435\"\n",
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
    assert_eq!(cfg.embedding.ollama_url, "http://localhost:11435");
}

#[test]
fn malformed_file_error_has_contract_shape_without_echoing_secret_text() {
    // Parse failures identify the source location and fix while omitting source values.
    let dir = TempDir::new();
    let bin = dir.path().join("bin").join("skill-finder");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    let file = dir.path().join("bin/skill-finder.toml");
    fs::write(&file, "[embedding\napi_key_env = \"do-not-echo-this\"\n").unwrap();
    let error = Config::load(&bin, None, &Overrides::default()).unwrap_err();
    assert!(error.starts_with("The configuration file "));
    assert!(error.contains("skill-finder.toml cannot be read: "));
    assert!(error.contains("at line 1, column "));
    assert!(error.ends_with("Fix that line, or rename the file to start with defaults."));
    assert!(!error.contains("do-not-echo-this"));
}

#[test]
fn invalid_local_model_and_blank_ollama_endpoint_are_rejected() {
    // Provider-specific model and endpoint values are checked before discovery starts.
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
        format!(
            "[skills]\nroot=\"{root}\"\n[embedding]\nprovider=\"local\"\nmodel=\"unknown model\"\n"
        ),
    )
    .unwrap();
    let error = Config::load(&bin, None, &Overrides::default()).unwrap_err();
    assert!(error.contains("embedding.model"));
    fs::write(dir.path().join("bin/skill-finder.toml"), format!("[skills]\nroot=\"{root}\"\n[embedding]\nprovider=\"ollama\"\nollama_url=\"   \"\nollama_model=\"model\"\n")).unwrap();
    let error = Config::load(&bin, None, &Overrides::default()).unwrap_err();
    assert!(error.contains("embedding.ollama_url"));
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
fn rejects_unsafe_globs_and_missing_api_settings() {
    // Escaping patterns and incomplete provider configuration fail with setting-specific errors.
    let dir = TempDir::new();
    fs::create_dir_all(dir.path().join("root")).unwrap();
    let bin = dir.path().join("bin").join("skill-finder");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    let root = dir
        .path()
        .join("root")
        .to_string_lossy()
        .replace('\\', "\\\\");
    fs::write(dir.path().join("bin/skill-finder.toml"), format!("[skills]\nroot=\"{root}\"\nexclude_paths=[\"../outside/**\"]\n[embedding]\nprovider=\"api\"\n")).unwrap();
    let err = Config::load(&bin, None, &Overrides::default()).unwrap_err();
    assert!(err.contains("exclude_paths"));
    fs::write(
        dir.path().join("bin/skill-finder.toml"),
        format!("[skills]\nroot=\"{root}\"\n[embedding]\nprovider=\"api\"\n"),
    )
    .unwrap();
    let err = Config::load(&bin, None, &Overrides::default()).unwrap_err();
    assert!(err.contains("api_url") || err.contains("api_key_env"));
    fs::write(
        dir.path().join("bin/skill-finder.toml"),
        format!("[skills]\nroot=\"{root}\"\ninclude_dirs=[\"nested..folder/**\"]\n"),
    )
    .unwrap();
    let err = Config::load(&bin, None, &Overrides::default()).unwrap_err();
    assert!(err.contains("skills.include_dirs"));
}

#[test]
fn identity_reports_selected_endpoint_and_preprocessing_version() {
    // The identity records provider settings without exposing the API key value.
    let dir = TempDir::new();
    fs::create_dir_all(dir.path().join("root")).unwrap();
    let bin = dir.path().join("bin").join("skill-finder");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    let root = dir
        .path()
        .join("root")
        .to_string_lossy()
        .replace('\\', "\\\\");
    fs::write(dir.path().join("bin/skill-finder.toml"), format!("[skills]\nroot=\"{root}\"\n[embedding]\nprovider=\"api\"\napi_url=\"https://example.invalid/embed\"\napi_key_env=\"TEST_SECRET_KEY\"\nmodel=\"model-x\"\n")).unwrap();
    let cfg = Config::load(&bin, None, &Overrides::default()).unwrap();
    let id = cfg.identity();
    assert_eq!(id["provider"], "api");
    assert_eq!(id["model"], "model-x");
    assert_eq!(id["endpoint"], "https://example.invalid/embed");
    assert_eq!(id["preprocessing_version"], 2);
    assert!(!id.to_string().contains("TEST_SECRET_KEY"));
}

#[test]
fn local_identity_omits_provider_endpoint() {
    // Local embedding identity has no endpoint field in the data contract.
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
        format!("[skills]\nroot=\"{root}\"\n[embedding]\nprovider=\"local\"\n"),
    )
    .unwrap();
    let cfg = Config::load(&bin, None, &Overrides::default()).unwrap();
    let identity = cfg.identity();
    assert!(identity.get("endpoint").is_none());
}

#[test]
fn managed_model_settings_cannot_select_local_build_encoder() {
    // A cached arbitrary encoder must not override the application-owned build encoder.
    let temp = TempDir::new();
    let binary = temp.path().join("bin/skill-finder.exe");
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    let folder = binary.parent().unwrap().join("models/owner_model");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("model-bundle.json"), r#"{"identity":"hf-owner_model-revision","source_repository":"owner/model","pooling":"cls","quantization":"none","query_prefix":"query: "}"#).unwrap();
    fs::write(
        binary.parent().unwrap().join("skill-finder.toml"),
        "[embedding]\nprovider='local'\nmodel='hf-owner_model-revision'\n",
    )
    .unwrap();
    let error = Config::load(&binary, None, &Overrides::default()).unwrap_err();
    assert!(error.contains("embedding.model"), "{error}");
    assert!(error.contains("Remove"), "{error}");
}

#[test]
fn local_encoder_aliases_publish_one_identity() {
    // Accepted legacy registry names must resolve to the same canonical 384-dimensional encoder.
    let temp = tempfile::tempdir().unwrap();
    let binary = temp.path().join("skill-finder.exe");
    let file = temp.path().join("skill-finder.toml");
    let baseline = Config::load(&binary, None, &Overrides::default()).unwrap();
    assert_eq!(baseline.embedding.options.dimensions, Some(384));
    for model in [
        "BAAI/bge-small-en-v1.5",
        "BGESmallENV15Q",
        "Qdrant/bge-small-en-v1.5-onnx-Q",
    ] {
        fs::write(&file, format!("[embedding]\nmodel='{model}'\ndimensions=384\nquery_prefix='Represent this sentence for searching relevant passages: '\ndocument_prefix=''\n")).unwrap();
        let config = Config::load(&binary, None, &Overrides::default()).unwrap();
        assert_eq!(config.identity(), baseline.identity(), "{model}");
        assert_eq!(config.embedding.model, "BAAI/bge-small-en-v1.5");
    }
    assert!(!temp.path().join("models").exists());
}

#[test]
fn local_encoder_rejects_changed_settings_before_cache_lookup() {
    // Invalid vector settings name a remedy before even reading a malformed managed cache.
    let temp = tempfile::tempdir().unwrap();
    let binary = temp.path().join("skill-finder.exe");
    let cache = temp.path().join("models/BAAI_bge-small-en-v1.5");
    fs::create_dir_all(&cache).unwrap();
    fs::write(cache.join("model-bundle.json"), "broken descriptor").unwrap();
    for (setting, value) in [
        ("model", "'BAAI/bge-base-en-v1.5'"),
        ("model", "'Xenova/bge-small-en-v1.5'"),
        ("model", "'BGESmallENV15'"),
        ("dimensions", "768"),
        ("dimensions", "0"),
        ("dimensions", "-1"),
        ("dimensions", "'wrong-type'"),
        ("query_prefix", "''"),
        ("query_prefix", "32"),
        ("document_prefix", "'document: '"),
        ("document_prefix", "32"),
        ("document_parameters", "{ mode = 'document' }"),
        ("document_parameters", "'wrong-type'"),
        ("query_parameters", "{ model = 'hidden-value' }"),
    ] {
        fs::write(
            temp.path().join("skill-finder.toml"),
            format!("[embedding]\n{setting}={value}\n"),
        )
        .unwrap();
        let error = Config::load(&binary, None, &Overrides::default()).unwrap_err();
        assert!(error.contains(&format!("embedding.{setting}")), "{error}");
        assert!(error.contains("Remove"), "{error}");
        assert!(!error.contains("hidden-value"));
    }
    assert_eq!(
        fs::read_to_string(cache.join("model-bundle.json")).unwrap(),
        "broken descriptor"
    );
    assert!(!temp.path().join("models/.lock").exists());
}

#[test]
fn inferred_root_index_and_installation_are_next_to_the_binary() {
    // The binary folder supplies the inferred source, index, and application storage locations.
    let temp = TempDir::new();
    let binary = temp.path().join("install/bin/skill-finder.exe");
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    let config = Config::load(&binary, None, &Overrides::default()).unwrap();
    assert_eq!(config.skills.root, binary.parent().unwrap());
    assert_eq!(
        config.index_path(),
        binary.parent().unwrap().join("skill-finder.index.sqlite")
    );
    assert_eq!(config.installation_root, temp.path().join("install/bin"));
    assert!(
        !config
            .skills
            .exclude_paths
            .iter()
            .any(|pattern| pattern == "**")
    );
}

#[test]
fn inspection_skips_unused_provider_and_discovery_validation() {
    // Stats can resolve locations even when build-only provider or discovery settings are stale.
    let temp = TempDir::new();
    let binary = temp.path().join("install/bin/skill-finder.exe");
    let root = temp.path().join("skills");
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    fs::create_dir_all(&root).unwrap();
    fs::write(
        binary.parent().unwrap().join("skill-finder.toml"),
        format!(
            "[skills]\nroot = {:?}\ndiscovery_depth = -1\n[embedding]\nprovider = 'unsupported'\n",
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
    fs::write(binary.parent().unwrap().join("skill-finder.toml"), format!(
        "[index]\npath='lower.sqlite'\n[skills]\nroot='{}'\n[embedding]\nprovider='ollama'\nollama_model='adjacent-model'\n",
        adjacent_root.display().to_string().replace('\\', "\\\\")
    )).unwrap();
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
    assert_eq!(config.embedding.provider, "ollama");
    assert_eq!(
        config.embedding.ollama_model.as_deref(),
        Some("adjacent-model")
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
        "[embedding]\nprovider='unsupported'\n",
    )
    .unwrap();
    let selected = Overrides {
        config: Some(selected_dir.join("chosen.toml")),
        ..Overrides::default()
    };
    let config = Config::load(&binary, None, &selected).unwrap();
    assert_eq!(config.skills.root, skills);
    assert_eq!(config.embedding.provider, "local");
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
