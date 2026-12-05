//! Behavior tests for finder configuration.

use skill_finder::config::{Config, EmbeddingConfig};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::tempdir;

fn binary_dir() -> (tempfile::TempDir, PathBuf) {
    let temp = tempdir().expect("temporary config directory should be available");
    let binary = temp.path().join("bin").join("skill-finder.exe");
    fs::create_dir_all(binary.parent().expect("binary has a parent")).unwrap();
    (temp, binary)
}

fn put_config(binary: &Path, name: &str, contents: &str) {
    fs::write(binary.parent().unwrap().join(name), contents).unwrap();
}

#[test]
fn defaults_infer_root_and_set_default_limit() {
    // Missing files select the binary directory and the documented result limit.
    let (_temp, binary) = binary_dir();
    let config = Config::load(&binary, None).unwrap();
    assert_eq!(config.root, binary.parent().unwrap());
    assert_eq!(config.max_results_default, 5);
    assert_eq!(config.embedding.provider, "local");
    assert_eq!(config.embedding.model, "BAAI/bge-small-en-v1.5");
    assert_eq!(config.installation_root, binary.parent().unwrap());
    assert_eq!(
        config.default_index_path(),
        binary.parent().unwrap().join("skill-finder.index.sqlite")
    );
}

#[test]
fn default_index_is_root_local_when_skills_root_is_overridden() {
    // The selected library owns the default index while model cache stays with installation.
    let (temp, binary) = binary_dir();
    let skills = temp.path().join("separate-library");
    fs::create_dir_all(&skills).unwrap();
    let config = Config::load(&binary, Some(skills.to_str().unwrap())).unwrap();
    assert_eq!(config.root, skills);
    assert_eq!(config.index_path, None);
    assert_eq!(
        config.default_index_path(),
        skills.join("skill-finder.index.sqlite")
    );
    assert_eq!(config.installation_root, binary.parent().unwrap());
}

#[test]
fn explicit_config_does_not_infer_a_local_sibling() {
    // --config needs its selected file and ignores a similarly named local file beside it.
    let (_temp, binary) = binary_dir();
    let custom_dir = binary.parent().unwrap().join("custom");
    fs::create_dir_all(&custom_dir).unwrap();
    let explicit = custom_dir.join("selected.toml");
    let adjacent_root = binary.parent().unwrap().join("adjacent-root");
    fs::create_dir_all(&adjacent_root).unwrap();
    put_config(
        &binary,
        "skill-finder.toml",
        &format!(
            "[skills]\nroot = {:?}\n[output]\nmax_results_default = 9\n",
            adjacent_root.to_string_lossy()
        ),
    );
    fs::write(
        custom_dir.join("selected.local.toml"),
        "[output]\nmax_results_default = 3\n",
    )
    .unwrap();
    assert!(Config::load_selected(&binary, None, Some(&explicit)).is_err());
    fs::write(&explicit, "[output]\nmax_results_default = 7\n").unwrap();
    let config = Config::load_selected(&binary, None, Some(&explicit)).unwrap();
    assert_eq!(config.root, adjacent_root);
    assert_eq!(config.max_results_default, 7);
}

#[test]
fn explicit_index_path_uses_selected_config_origin() {
    // A relative index.path is resolved from the file that supplied it.
    let (temp, binary) = binary_dir();
    let config_dir = temp.path().join("custom");
    fs::create_dir_all(&config_dir).unwrap();
    let skills = temp.path().join("skills");
    fs::create_dir_all(&skills).unwrap();
    let explicit = config_dir.join("finder.toml");
    fs::write(
        &explicit,
        format!(
            "[skills]\nroot = {:?}\n[index]\npath = \"db/custom.sqlite\"\n",
            skills.to_string_lossy()
        ),
    )
    .unwrap();
    let config = Config::load_selected(&binary, None, Some(&explicit)).unwrap();
    assert_eq!(config.index_path, Some(config_dir.join("db/custom.sqlite")));
}

#[test]
fn explicit_config_inherits_adjacent_index_path_origin() {
    // An absent explicit location inherits adjacent index.path relative to the adjacent file.
    let (temp, binary) = binary_dir();
    let custom_dir = temp.path().join("custom");
    fs::create_dir_all(&custom_dir).unwrap();
    let explicit = custom_dir.join("finder.toml");
    fs::write(&explicit, "[output]\nmax_results_default = 4\n").unwrap();
    put_config(
        &binary,
        "skill-finder.toml",
        "[index]\npath = \"db/from-adjacent.sqlite\"\n",
    );

    let config = Config::load_selected(&binary, None, Some(&explicit)).unwrap();

    assert_eq!(
        config.index_path,
        Some(binary.parent().unwrap().join("db/from-adjacent.sqlite"))
    );
}

#[test]
fn explicit_setting_overrides_invalid_lower_tier_value() {
    // By-setting precedence validates the selected value, not a malformed overridden default.
    let (_temp, binary) = binary_dir();
    put_config(
        &binary,
        "skill-finder.toml",
        "[output]\nmax_results_default = \"invalid\"\n",
    );
    let explicit = binary.parent().unwrap().join("selected.toml");
    fs::write(&explicit, "[output]\nmax_results_default = 3\n").unwrap();

    let config = Config::load_selected(&binary, None, Some(&explicit)).unwrap();

    assert_eq!(config.max_results_default, 3);
}

#[test]
fn higher_tier_root_suppresses_lower_tier_index_path() {
    // SKILL_ROOT supplies both effective root and its default index ahead of adjacent index.path.
    let (temp, binary) = binary_dir();
    let adjacent_index = temp.path().join("adjacent.sqlite");
    let env_root = temp.path().join("environment-root");
    fs::create_dir_all(&env_root).unwrap();
    put_config(
        &binary,
        "skill-finder.toml",
        &format!("[index]\npath = {:?}\n", adjacent_index.to_string_lossy()),
    );
    let config = Config::load_selected(&binary, Some(env_root.to_str().unwrap()), None).unwrap();
    assert_eq!(config.root, env_root);
    assert_eq!(config.index_path, None);
    assert_eq!(
        config.default_index_path(),
        env_root.join("skill-finder.index.sqlite")
    );
}

#[test]
fn explicit_root_suppresses_adjacent_index_path() {
    // A root selected by --config outranks an index.path from adjacent configuration.
    let (temp, binary) = binary_dir();
    let explicit_root = temp.path().join("explicit-root");
    fs::create_dir_all(&explicit_root).unwrap();
    put_config(
        &binary,
        "skill-finder.toml",
        "[index]\npath = \"lower-tier.sqlite\"\n",
    );
    let explicit = temp.path().join("explicit.toml");
    fs::write(
        &explicit,
        format!("[skills]\nroot = {:?}\n", explicit_root.to_string_lossy()),
    )
    .unwrap();

    let config = Config::load_selected(&binary, None, Some(&explicit)).unwrap();

    assert_eq!(config.root, explicit_root.clone());
    assert_eq!(config.index_path, None);
    assert_eq!(
        config.default_index_path(),
        explicit_root.join("skill-finder.index.sqlite")
    );
}

#[test]
fn empty_environment_root_is_invalid() {
    // An explicitly set empty root is a configuration error rather than an unset value.
    let (_temp, binary) = binary_dir();
    assert!(Config::load_selected(&binary, Some(""), None).is_err());
}

#[test]
fn stale_build_encoder_settings_are_ignored() {
    // Build defaults cannot block a query whose encoder comes entirely from the selected index.
    let (_temp, binary) = binary_dir();
    for settings in [
        "provider='ollama'\nollama_model='fixture'\nollama_url='not a URL'",
        "provider='api'\nmodel='fixture'\napi_url='file:///model'\napi_key_env='FINDER_CONFIG_MISSING_API_KEY'",
        "provider='api'\nmodel=''\napi_url='http://127.0.0.1:1/embed'\napi_key_env='FINDER_CONFIG_MISSING_API_KEY'",
    ] {
        put_config(
            &binary,
            "skill-finder.toml",
            &format!("[embedding]\n{settings}\n"),
        );
        assert!(Config::load(&binary, None).is_ok());
    }
}

#[test]
fn local_file_overrides_merge_and_ignore_indexer_only_values() {
    // Finder validates consumed settings while ignoring malformed indexer-only options.
    let (_temp, binary) = binary_dir();
    put_config(
        &binary,
        "skill-finder.toml",
        "[skills]\nroot = \"\"\ndiscovery_depth = -3\nexclude_paths = 7\ninclude_dirs = \"bad\"\n[output]\nmax_results_default = 8\n[translation]\nenabled = true\n",
    );
    put_config(
        &binary,
        "skill-finder.local.toml",
        "[embedding]\nprovider = \"ollama\"\nollama_model = \"nomic-embed-text\"\n",
    );
    let config = Config::load(&binary, None).unwrap();
    assert_eq!(config.max_results_default, 8);
    assert_eq!(config.embedding.provider, "ollama");
    assert!(config.embedding.ollama_model.is_none());
}

#[test]
fn environment_root_overrides_files() {
    // SKILL_ROOT has precedence over both main and local configuration files.
    let (_temp, binary) = binary_dir();
    let configured = binary.parent().unwrap().join("configured");
    let override_root = binary.parent().unwrap().join("override");
    fs::create_dir_all(&configured).unwrap();
    fs::create_dir_all(&override_root).unwrap();
    put_config(
        &binary,
        "skill-finder.toml",
        &format!("[skills]\nroot = {:?}\n", configured.to_string_lossy()),
    );
    put_config(
        &binary,
        "skill-finder.local.toml",
        &format!("[skills]\nroot = {:?}\n", configured.to_string_lossy()),
    );
    let config = Config::load(&binary, Some(override_root.to_str().unwrap())).unwrap();
    assert_eq!(config.root, override_root);
}

#[test]
fn identity_uses_provider_model_and_only_remote_endpoints() {
    // Endpoint identity is included only for remote providers and Ollama uses its model name.
    let local = Config {
        installation_root: PathBuf::new(),
        index_path: None,
        root: PathBuf::new(),
        embedding: EmbeddingConfig {
            provider: "local".into(),
            model: "all-MiniLM-L6-v2".into(),
            ollama_url: "http://localhost:11434".into(),
            ollama_model: None,
            api_url: None,
            api_key_env: None,
            options: Default::default(),
        },
        max_results_default: 5,
        root_only: true,
        agent: None,
    };
    assert_eq!(
        local.identity(),
        serde_json::json!({"provider":"local","model":"all-MiniLM-L6-v2","preprocessing_version":2})
    );

    let ollama = Config {
        embedding: EmbeddingConfig {
            provider: "ollama".into(),
            model: "ignored".into(),
            ollama_url: "http://localhost:11434".into(),
            ollama_model: Some("nomic-embed-text".into()),
            api_url: None,
            api_key_env: None,
            options: Default::default(),
        },
        ..local
    };
    assert_eq!(
        ollama.identity(),
        serde_json::json!({"provider":"ollama","model":"nomic-embed-text","endpoint":"http://localhost:11434","preprocessing_version":2})
    );
}

#[test]
fn api_credentials_use_canonical_error_without_reading_key_into_config() {
    // Credential validation delegates its safe missing-key wording to the error catalogue.
    let config = Config {
        installation_root: PathBuf::new(),
        index_path: None,
        root: PathBuf::new(),
        embedding: EmbeddingConfig {
            provider: "api".into(),
            model: "remote-model".into(),
            ollama_url: "http://localhost:11434".into(),
            ollama_model: None,
            api_url: Some("https://example.test/embed".into()),
            api_key_env: Some("SKILL_FINDER_TEST_MISSING_KEY_2026".into()),
            options: Default::default(),
        },
        max_results_default: 5,
        root_only: true,
        agent: None,
    };
    assert_eq!(
        config.check_credentials().unwrap_err(),
        skill_finder::errors::api_key("SKILL_FINDER_TEST_MISSING_KEY_2026")
    );
}

#[test]
fn startup_defers_unused_api_credentials() {
    // Credentials become relevant only after selecting an API index for automatic embedding.
    let (_temp, binary) = binary_dir();
    let variable = "SKILL_FINDER_TEST_STARTUP_MISSING_KEY_2026";
    put_config(
        &binary,
        "skill-finder.toml",
        &format!(
            "[embedding]\nprovider = \"api\"\napi_url = \"https://example.test/embed\"\napi_key_env = \"{variable}\"\n"
        ),
    );
    assert!(Config::load(&binary, None).is_ok());
}

#[test]
fn result_limit_rejects_values_outside_one_through_one_hundred() {
    // The finder refuses invalid defaults rather than deferring a broken config to search time.
    let (_temp, binary) = binary_dir();
    put_config(
        &binary,
        "skill-finder.toml",
        "[output]\nmax_results_default = 101\n",
    );
    assert!(
        Config::load(&binary, None)
            .unwrap_err()
            .contains("output.max_results_default")
    );
}

#[test]
fn index_identity_overrides_cache_prefix() {
    // Index identity is authoritative even when cached metadata suggests a different query prefix.
    let (_temp, binary) = binary_dir();
    let folder = binary.parent().unwrap().join("models/owner_model");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("model-bundle.json"), r#"{"identity":"hf-owner_model-revision","source_repository":"owner/model","pooling":"cls","quantization":"none","query_prefix":"query: "}"#).unwrap();
    fs::write(
        binary.parent().unwrap().join("skill-finder.toml"),
        "[embedding]\nprovider='local'\nmodel='hf-owner_model-revision'\n",
    )
    .unwrap();
    let loaded = Config::load(&binary, None).unwrap();
    let snapshot = skill_finder::snapshot::Snapshot {
        index_directory: Default::default(),
        records: vec![],
        embedding_parameters: serde_json::json!({"provider":"local","model":"hf-owner_model-revision","preprocessing_version":2}),
        description: None,
        database: None,
    };
    let config = loaded.for_snapshot(&snapshot).unwrap();
    assert_eq!(config.embedding.model, "hf-owner_model-revision");
    assert_eq!(config.embedding.options.query_prefix.as_deref(), Some(""));
    assert_eq!(config.embedding.options.dimensions, None);
}
