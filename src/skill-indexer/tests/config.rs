use skill_indexer::config::{Config, Overrides};
use std::fs;

#[test]
fn cli_options_are_flat_and_identity_excludes_transport_and_credentials() {
    // Index compatibility records encoder settings while allowing transport/credential changes.
    let dir = TempDir::new();
    let bin = dir.path().join("bin/skill-indexer.exe");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    let path = bin.parent().unwrap().join("skill-indexer.toml");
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
            "skill-indexer-config-{}-{}",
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
    let bin = dir.path().join("bin").join("skill-indexer");
    fs::create_dir_all(dir.path().join("skills")).unwrap();
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    let cfg = Config::load(&bin, None, &Overrides::default()).unwrap();
    assert_eq!(cfg.skills.root, dir.path());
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
fn layers_deep_merge_and_cli_overrides() {
    // Local fields merge into main settings and explicit overrides have final priority.
    let dir = TempDir::new();
    fs::create_dir_all(dir.path().join("root")).unwrap();
    let bin = dir.path().join("bin").join("skill-indexer");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    let root = dir
        .path()
        .join("root")
        .to_string_lossy()
        .replace('\\', "\\\\");
    fs::write(dir.path().join("bin/skill-indexer.toml"), format!("[skills]\nroot = \"{root}\"\ndiscovery_depth = 4\nexclude_paths=[\"build/**\"]\n[embedding]\nprovider=\"ollama\"\nollama_model=\"small\"\n")).unwrap();
    fs::write(
        dir.path().join("bin/skill-indexer.local.toml"),
        "[skills]\ndiscovery_depth = 7\n[embedding]\nollama_url=\"http://localhost:11435\"\n",
    )
    .unwrap();
    let overrides = Overrides {
        discovery_depth: Some(9),
        exclude_paths: vec!["vendor/**".into()],
        ..Overrides::default()
    };
    let cfg = Config::load(&bin, Some(""), &overrides).unwrap();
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
    let bin = dir.path().join("bin").join("skill-indexer");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    let file = dir.path().join("bin/skill-indexer.toml");
    fs::write(&file, "[embedding\napi_key_env = \"do-not-echo-this\"\n").unwrap();
    let error = Config::load(&bin, None, &Overrides::default()).unwrap_err();
    assert!(error.starts_with("The configuration file "));
    assert!(error.contains("skill-indexer.toml cannot be read: "));
    assert!(error.contains("at line 1, column "));
    assert!(error.ends_with("Fix that line, or rename the file to start with defaults."));
    assert!(!error.contains("do-not-echo-this"));
}

#[test]
fn invalid_local_model_and_blank_ollama_endpoint_are_rejected() {
    // Provider-specific model and endpoint values are checked before discovery starts.
    let dir = TempDir::new();
    fs::create_dir_all(dir.path().join("root")).unwrap();
    let bin = dir.path().join("bin").join("skill-indexer");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    let root = dir
        .path()
        .join("root")
        .to_string_lossy()
        .replace('\\', "\\\\");
    fs::write(
        dir.path().join("bin/skill-indexer.toml"),
        format!(
            "[skills]\nroot=\"{root}\"\n[embedding]\nprovider=\"local\"\nmodel=\"unknown model\"\n"
        ),
    )
    .unwrap();
    let error = Config::load(&bin, None, &Overrides::default()).unwrap_err();
    assert!(error.contains("embedding.model"));
    fs::write(dir.path().join("bin/skill-indexer.toml"), format!("[skills]\nroot=\"{root}\"\n[embedding]\nprovider=\"ollama\"\nollama_url=\"   \"\nollama_model=\"model\"\n")).unwrap();
    let error = Config::load(&bin, None, &Overrides::default()).unwrap_err();
    assert!(error.contains("embedding.ollama_url"));
}

#[test]
fn bad_typed_setting_error_names_its_config_path() {
    // Invalid TOML value types name the affected key without repeating the value.
    let dir = TempDir::new();
    let bin = dir.path().join("bin").join("skill-indexer");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    fs::write(
        dir.path().join("bin/skill-indexer.toml"),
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
    let bin = dir.path().join("bin").join("skill-indexer");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    let root = dir
        .path()
        .join("root")
        .to_string_lossy()
        .replace('\\', "\\\\");
    fs::write(dir.path().join("bin/skill-indexer.toml"), format!("[skills]\nroot=\"{root}\"\nexclude_paths=[\"../outside/**\"]\n[embedding]\nprovider=\"api\"\n")).unwrap();
    let err = Config::load(&bin, None, &Overrides::default()).unwrap_err();
    assert!(err.contains("exclude_paths"));
    fs::write(
        dir.path().join("bin/skill-indexer.toml"),
        format!("[skills]\nroot=\"{root}\"\n[embedding]\nprovider=\"api\"\n"),
    )
    .unwrap();
    let err = Config::load(&bin, None, &Overrides::default()).unwrap_err();
    assert!(err.contains("api_url") || err.contains("api_key_env"));
    fs::write(
        dir.path().join("bin/skill-indexer.toml"),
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
    let bin = dir.path().join("bin").join("skill-indexer");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    let root = dir
        .path()
        .join("root")
        .to_string_lossy()
        .replace('\\', "\\\\");
    fs::write(dir.path().join("bin/skill-indexer.toml"), format!("[skills]\nroot=\"{root}\"\n[embedding]\nprovider=\"api\"\napi_url=\"https://example.invalid/embed\"\napi_key_env=\"TEST_SECRET_KEY\"\nmodel=\"model-x\"\n")).unwrap();
    let cfg = Config::load(&bin, None, &Overrides::default()).unwrap();
    let id = cfg.identity();
    assert_eq!(id["provider"], "api");
    assert_eq!(id["model"], "model-x");
    assert_eq!(id["endpoint"], "https://example.invalid/embed");
    assert_eq!(id["preprocessing_version"], 1);
    assert!(!id.to_string().contains("TEST_SECRET_KEY"));
}

#[test]
fn local_identity_omits_provider_endpoint() {
    // Local embedding identity has no endpoint field in the data contract.
    let dir = TempDir::new();
    fs::create_dir_all(dir.path().join("root")).unwrap();
    let bin = dir.path().join("bin").join("skill-indexer");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    let root = dir
        .path()
        .join("root")
        .to_string_lossy()
        .replace('\\', "\\\\");
    fs::write(
        dir.path().join("bin/skill-indexer.toml"),
        format!("[skills]\nroot=\"{root}\"\n[embedding]\nprovider=\"local\"\n"),
    )
    .unwrap();
    let cfg = Config::load(&bin, None, &Overrides::default()).unwrap();
    let identity = cfg.identity();
    assert!(identity.get("endpoint").is_none());
}

#[test]
fn clean_model_folders_validate_offline() {
    // The published immutable model ID finds clean cache metadata without registry or runtime use.
    let temp = TempDir::new();
    let binary = temp.path().join("bin/skill-indexer.exe");
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    let folder = temp.path().join(".index/models/owner_model");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("model-bundle.json"), r#"{"identity":"hf-owner_model-revision","source_repository":"owner/model","pooling":"cls","quantization":"none","query_prefix":"query: "}"#).unwrap();
    fs::write(
        binary.parent().unwrap().join("skill-indexer.toml"),
        "[embedding]\nprovider='local'\nmodel='hf-owner_model-revision'\n",
    )
    .unwrap();
    let config = Config::load(&binary, None, &Overrides::default()).unwrap();
    assert_eq!(config.embedding.model, "hf-owner_model-revision");
    assert_eq!(
        config.embedding.options.query_prefix.as_deref(),
        Some("query: ")
    );
}
