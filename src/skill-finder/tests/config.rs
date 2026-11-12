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
    // Missing files select the binary parent's parent and the documented result limit.
    let (_temp, binary) = binary_dir();
    let config = Config::load(&binary, None).unwrap();
    assert_eq!(config.root, binary.parent().unwrap().parent().unwrap());
    assert_eq!(config.max_results_default, 5);
    assert_eq!(config.embedding.provider, "local");
    assert_eq!(config.embedding.model, "BAAI/bge-small-en-v1.5");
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
            "skill-indexer.toml",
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
        "skill-indexer.toml",
        "[skills]\nroot = \"\"\ndiscovery_depth = -3\nexclude_paths = 7\ninclude_dirs = \"bad\"\n[output]\nmax_results_default = 8\n[translation]\nenabled = true\n",
    );
    put_config(
        &binary,
        "skill-indexer.local.toml",
        "[embedding]\nprovider = \"ollama\"\nollama_model = \"nomic-embed-text\"\n",
    );
    let config = Config::load(&binary, None).unwrap();
    assert_eq!(config.max_results_default, 8);
    assert_eq!(config.embedding.provider, "ollama");
    assert!(config.embedding.ollama_model.is_none());
}

#[test]
fn environment_root_overrides_files() {
    // SKILLS_ROOT has precedence over both main and local configuration files.
    let (_temp, binary) = binary_dir();
    let configured = binary.parent().unwrap().join("configured");
    let override_root = binary.parent().unwrap().join("override");
    fs::create_dir_all(&configured).unwrap();
    fs::create_dir_all(&override_root).unwrap();
    put_config(
        &binary,
        "skill-indexer.toml",
        &format!("[skills]\nroot = {:?}\n", configured.to_string_lossy()),
    );
    put_config(
        &binary,
        "skill-indexer.local.toml",
        &format!("[skills]\nroot = {:?}\n", configured.to_string_lossy()),
    );
    let config = Config::load(&binary, Some(override_root.to_str().unwrap())).unwrap();
    assert_eq!(config.root, override_root);
}

#[test]
fn identity_uses_provider_model_and_only_remote_endpoints() {
    // Endpoint identity is included only for remote providers and Ollama uses its model name.
    let local = Config {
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
    };
    assert_eq!(
        local.identity(),
        serde_json::json!({"provider":"local","model":"all-MiniLM-L6-v2","preprocessing_version":1})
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
        serde_json::json!({"provider":"ollama","model":"nomic-embed-text","endpoint":"http://localhost:11434","preprocessing_version":1})
    );
}

#[test]
fn api_credentials_use_canonical_error_without_reading_key_into_config() {
    // Credential validation delegates its safe missing-key wording to the error catalogue.
    let config = Config {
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
        "skill-indexer.toml",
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
        "skill-indexer.toml",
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
    let (temp, binary) = binary_dir();
    let folder = temp.path().join(".index/models/owner_model");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("model-bundle.json"), r#"{"identity":"hf-owner_model-revision","source_repository":"owner/model","pooling":"cls","quantization":"none","query_prefix":"query: "}"#).unwrap();
    fs::write(
        binary.parent().unwrap().join("skill-indexer.toml"),
        "[embedding]\nprovider='local'\nmodel='hf-owner_model-revision'\n",
    )
    .unwrap();
    let loaded = Config::load(&binary, None).unwrap();
    let snapshot = skill_finder::snapshot::Snapshot {
        records: vec![],
        embedding_parameters: serde_json::json!({"provider":"local","model":"hf-owner_model-revision","preprocessing_version":1}),
    };
    let config = loaded.for_snapshot(&snapshot).unwrap();
    assert_eq!(config.embedding.model, "hf-owner_model-revision");
    assert_eq!(config.embedding.options.query_prefix.as_deref(), Some(""));
    assert_eq!(config.embedding.options.dimensions, None);
}
