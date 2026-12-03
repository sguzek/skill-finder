use skill_finder::indexing::config::{
    Config, LOCAL_DIMENSIONS, LOCAL_MODEL, LOCAL_QUERY_PREFIX, Overrides,
};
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
    let err = load_error("[embedding]\nbatch_size='many'\n");
    assert!(
        err.starts_with("The configuration contains an invalid setting or value."),
        "{err}"
    );
}

#[test]
fn an_ollama_provider_needs_a_non_blank_endpoint() {
    let err = load_error("[embedding]\nprovider='ollama'\nollama_url=' '\nollama_model='m'\n");
    assert!(
        err.contains("embedding.ollama_url must not be empty"),
        "{err}"
    );
}

#[test]
fn an_ollama_provider_needs_a_model_name() {
    let err = load_error("[embedding]\nprovider='ollama'\nollama_url='http://127.0.0.1:1'\n");
    assert!(err.contains("embedding.ollama_model is required"), "{err}");
}

#[test]
fn an_ollama_provider_with_endpoint_and_model_is_accepted() {
    let (_dir, bin) = installed(
        "[embedding]\nprovider='ollama'\nollama_url='http://127.0.0.1:1'\nollama_model='m'\n",
    );
    assert!(Config::load(&bin, None, &Overrides::default()).is_ok());
}

#[test]
fn a_cli_provider_needs_a_program() {
    let err = load_error("[embedding]\nprovider='cli'\n");
    assert!(err.contains("embedding.cli_program is required"), "{err}");
}

#[test]
fn a_cli_provider_with_a_program_is_accepted() {
    let (_dir, bin) = installed("[embedding]\nprovider='cli'\ncli_program='adapter'\n");
    assert!(Config::load(&bin, None, &Overrides::default()).is_ok());
}

#[test]
fn an_api_provider_needs_an_endpoint() {
    let err = load_error("[embedding]\nprovider='api'\napi_key_env='KEY_NAME'\n");
    assert!(err.contains("embedding.api_url is required"), "{err}");
}

#[test]
fn an_api_provider_needs_a_credential_name() {
    let err = load_error("[embedding]\nprovider='api'\napi_url='http://127.0.0.1:1'\n");
    assert!(err.contains("embedding.api_key_env is required"), "{err}");
}

#[test]
fn an_api_provider_with_endpoint_and_credential_name_is_accepted() {
    let (_dir, bin) = installed(
        "[embedding]\nprovider='api'\napi_url='http://127.0.0.1:1'\napi_key_env='KEY_NAME'\n",
    );
    assert!(Config::load(&bin, None, &Overrides::default()).is_ok());
}

#[test]
fn an_unknown_provider_is_rejected_with_the_allowed_values() {
    let err = load_error("[embedding]\nprovider='nope'\n");
    assert!(
        err.contains("embedding.provider has unsupported value"),
        "{err}"
    );
    assert!(
        err.contains("Set it to local, ollama, api, or cli."),
        "{err}"
    );
}

#[test]
fn the_default_local_encoder_fills_model_dimension_and_query_prefix() {
    let (_dir, bin) = installed("");
    let config = Config::load(&bin, None, &Overrides::default()).unwrap();
    assert_eq!(config.embedding.model, LOCAL_MODEL);
    assert_eq!(config.embedding.options.dimensions, Some(LOCAL_DIMENSIONS));
    assert_eq!(
        config.embedding.options.query_prefix.as_deref(),
        Some(LOCAL_QUERY_PREFIX)
    );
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
fn the_local_identity_records_the_query_prefix() {
    let (_dir, bin) = installed("");
    let config = Config::load(&bin, None, &Overrides::default()).unwrap();
    assert_eq!(config.identity()["query_prefix"], LOCAL_QUERY_PREFIX);
}

#[test]
fn the_identity_records_document_parameters() {
    let (_dir, bin) = installed(
        "[embedding]\nprovider='cli'\ncli_program='adapter'\ndocument_parameters={task='document'}\n",
    );
    let config = Config::load(&bin, None, &Overrides::default()).unwrap();
    assert_eq!(config.identity()["document_parameters"]["task"], "document");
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
