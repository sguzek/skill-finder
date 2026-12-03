use skill_finder::indexing::config::{Config, EmbeddingOptions, Overrides};
use skill_finder::settings;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const OPTIONS_ERROR: &str = "Embedding dimensions, batch_size, or cli_timeout_seconds are invalid. Use positive dimensions, batch_size from 1 to 256, and a positive timeout in skill-finder.toml.";
const RESERVED_ERROR: &str = "Embedding parameters replace a reserved request field. Remove model, input, dimensions, and encoding_format from document_parameters and query_parameters.";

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

fn with_document_parameter(key: &str) -> EmbeddingOptions {
    EmbeddingOptions {
        document_parameters: BTreeMap::from([(key.to_string(), serde_json::json!(1))]),
        ..Default::default()
    }
}

fn with_query_parameter(key: &str) -> EmbeddingOptions {
    EmbeddingOptions {
        query_parameters: BTreeMap::from([(key.to_string(), serde_json::json!(1))]),
        ..Default::default()
    }
}

#[test]
fn the_default_embedding_options_are_valid() {
    assert!(EmbeddingOptions::default().validate().is_ok());
}

#[test]
fn zero_dimensions_are_rejected_with_the_option_message() {
    let options = EmbeddingOptions {
        dimensions: Some(0),
        ..Default::default()
    };
    assert_eq!(options.validate().unwrap_err(), OPTIONS_ERROR);
}

#[test]
fn one_dimension_is_accepted() {
    let options = EmbeddingOptions {
        dimensions: Some(1),
        ..Default::default()
    };
    assert!(options.validate().is_ok());
}

#[test]
fn a_zero_batch_size_is_rejected() {
    let options = EmbeddingOptions {
        batch_size: 0,
        ..Default::default()
    };
    assert_eq!(options.validate().unwrap_err(), OPTIONS_ERROR);
}

#[test]
fn a_batch_size_above_256_is_rejected() {
    let options = EmbeddingOptions {
        batch_size: 257,
        ..Default::default()
    };
    assert_eq!(options.validate().unwrap_err(), OPTIONS_ERROR);
}

#[test]
fn batch_sizes_of_1_and_256_are_accepted() {
    for batch_size in [1, 256] {
        let options = EmbeddingOptions {
            batch_size,
            ..Default::default()
        };
        assert!(options.validate().is_ok(), "batch size {batch_size}");
    }
}

#[test]
fn a_zero_cli_timeout_is_rejected() {
    let options = EmbeddingOptions {
        cli_timeout_seconds: 0,
        ..Default::default()
    };
    assert_eq!(options.validate().unwrap_err(), OPTIONS_ERROR);
}

#[test]
fn a_positive_cli_timeout_is_accepted() {
    let options = EmbeddingOptions {
        cli_timeout_seconds: 1,
        ..Default::default()
    };
    assert!(options.validate().is_ok());
}

#[test]
fn each_reserved_key_in_document_parameters_is_rejected() {
    for key in ["model", "input", "dimensions", "encoding_format"] {
        let err = with_document_parameter(key).validate().unwrap_err();
        assert_eq!(err, RESERVED_ERROR, "document key {key}");
    }
}

#[test]
fn each_reserved_key_in_query_parameters_is_rejected() {
    for key in ["model", "input", "dimensions", "encoding_format"] {
        let err = with_query_parameter(key).validate().unwrap_err();
        assert_eq!(err, RESERVED_ERROR, "query key {key}");
    }
}

#[test]
fn an_ordinary_parameter_key_is_accepted_in_both_maps() {
    assert!(with_document_parameter("task").validate().is_ok());
    assert!(with_query_parameter("task").validate().is_ok());
}

#[test]
fn a_reserved_query_parameter_is_rejected_when_document_parameters_are_fine() {
    let options = EmbeddingOptions {
        document_parameters: BTreeMap::from([("task".to_string(), serde_json::json!(1))]),
        query_parameters: BTreeMap::from([("model".to_string(), serde_json::json!(1))]),
        ..Default::default()
    };
    assert_eq!(options.validate().unwrap_err(), RESERVED_ERROR);
}

#[test]
fn the_limit_error_wins_over_a_reserved_parameter_error() {
    let options = EmbeddingOptions {
        batch_size: 0,
        document_parameters: BTreeMap::from([("model".to_string(), serde_json::json!(1))]),
        ..Default::default()
    };
    assert_eq!(options.validate().unwrap_err(), OPTIONS_ERROR);
}

#[test]
fn inspection_accepts_an_unknown_provider_and_uses_the_default_provider() {
    let (_dir, bin) = installed("[embedding]\nprovider='nope'\n");
    let config = Config::for_inspection(&resolved_for(&bin)).unwrap();
    assert_eq!(config.embedding.provider, "local");
}

#[test]
fn inspection_accepts_a_wrong_type_setting_without_validation() {
    let (_dir, bin) = installed("[embedding]\nbatch_size='many'\n");
    assert!(Config::for_inspection(&resolved_for(&bin)).is_ok());
}

#[test]
fn a_build_reports_a_wrong_type_before_a_missing_root_override() {
    let (dir, bin) = installed("[embedding]\nbatch_size='many'\n");
    let options = Overrides {
        skills_root: Some(dir.path().join("missing-library")),
        ..Default::default()
    };
    let err = Config::load(&bin, None, &options).unwrap_err();
    assert!(
        err.starts_with("The configuration contains an invalid setting or value."),
        "{err}"
    );
}

#[test]
fn a_build_reports_a_missing_root_override_before_a_provider_error() {
    let (dir, bin) = installed("[embedding]\nprovider='nope'\n");
    let options = Overrides {
        skills_root: Some(dir.path().join("missing-library")),
        ..Default::default()
    };
    let err = Config::load(&bin, None, &options).unwrap_err();
    assert!(err.contains("Cannot find the skills folder"), "{err}");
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

#[test]
fn a_build_rejects_an_unknown_provider_with_the_allowed_values() {
    let (_dir, bin) = installed("[embedding]\nprovider='nope'\n");
    let err = Config::load(&bin, None, &Overrides::default()).unwrap_err();
    assert_eq!(
        err,
        "embedding.provider has unsupported value \"nope\". Set it to local, ollama, api, or cli."
    );
}

#[test]
fn inspection_does_not_fill_the_local_encoder_dimension() {
    let (_dir, bin) = installed("");
    let config = Config::for_inspection(&resolved_for(&bin)).unwrap();
    assert!(config.embedding.options.dimensions.is_none());
    assert!(config.embedding.options.query_prefix.is_none());
}
