use skill_finder::{maintenance, settings::Resolved};
use std::{fs, path::PathBuf};

fn resolved(root: &std::path::Path, install: &std::path::Path) -> Resolved {
    Resolved {
        values: toml::from_str(
            "[embedding]\nprovider = 'api'\nmodel = 'unused-model'\napi_url = 'bad-url'\napi_key_env = 'MISSING_MAINTENANCE_KEY'\n",
        )
        .unwrap(),
        root: root.to_path_buf(),
        index_path: root.join("skill-finder.index.sqlite"),
        explicit_index: false,
        installation_root: install.to_path_buf(),
        inferred_root: false,
        binary_dir: install.to_path_buf(),
    }
}

#[test]
fn stats_ignores_unused_provider_settings() {
    // Inspection must work with stale API settings and leave index/model storage untouched.
    let root = tempfile::tempdir().unwrap();
    let install = tempfile::tempdir().unwrap();
    let settings = resolved(root.path(), install.path());

    assert_eq!(maintenance::stats(&settings).unwrap(), 0);
    assert!(!settings.index_path.exists());
    assert!(!settings.installation_root.join("models").exists());
}

#[test]
fn model_listing_uses_only_the_application_cache() {
    // Listing is read-only and does not validate or initialize the configured provider.
    let root = tempfile::tempdir().unwrap();
    let install = tempfile::tempdir().unwrap();
    let settings = resolved(root.path(), install.path());
    let cache = settings.installation_root.join("models");
    fs::create_dir_all(&cache).unwrap();
    let before: Vec<PathBuf> = fs::read_dir(&cache)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();

    assert_eq!(maintenance::list_models(&settings).unwrap(), 0);
    let after: Vec<PathBuf> = fs::read_dir(&cache)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(after, before);
    assert!(!settings.index_path.exists());
}

#[test]
fn incompatible_local_build_preserves_index_and_avoids_locks() {
    // A rejected model setting must fail before writer state or model-cache access is created.
    let root = tempfile::tempdir().unwrap();
    let install = tempfile::tempdir().unwrap();
    let mut settings = resolved(root.path(), install.path());
    settings.values = toml::from_str("[embedding]\nmodel='BAAI/bge-base-en-v1.5'\n").unwrap();
    fs::write(&settings.index_path, "prior-index").unwrap();
    let error = maintenance::build(&settings, &Default::default(), false, false).unwrap_err();
    assert!(error.contains("embedding.model"), "{error}");
    assert!(error.contains("Remove"), "{error}");
    assert_eq!(
        fs::read_to_string(&settings.index_path).unwrap(),
        "prior-index"
    );
    assert!(!install.path().join("models").exists());
    assert!(!PathBuf::from(format!("{}.state", settings.index_path.display())).exists());
}
