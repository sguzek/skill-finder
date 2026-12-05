//! Pins the parsing, validation and identity rules of the search-side configuration.

use serde_json::json;
use skill_finder::config::{Config, EmbeddingConfig, EmbeddingOptions};
use skill_finder::settings::Resolved;
use skill_finder::snapshot::Snapshot;
use std::path::PathBuf;

const BGE_PREFIX: &str = "Represent this sentence for searching relevant passages: ";
const VALUE_MESSAGE: &str = "Embedding dimensions, batch_size, or cli_timeout_seconds are invalid. Use positive dimensions, batch_size from 1 to 256, and a positive timeout in skill-finder.toml.";
const RESERVED_MESSAGE: &str = "Embedding parameters replace a reserved request field. Remove model, input, dimensions, and encoding_format from document_parameters and query_parameters.";

/// Build the settings a caller receives from resolution, with the given values as the file contents.
fn resolved(text: &str) -> Resolved {
    Resolved {
        values: toml::from_str(text).unwrap(),
        root: PathBuf::from("skills"),
        index_path: PathBuf::from("skills/skill-finder.index.sqlite"),
        explicit_index: false,
        installation_root: PathBuf::from("install"),
        inferred_root: false,
        binary_dir: PathBuf::from("install"),
    }
}

/// Build a search configuration with the given provider, model and options.
fn config(provider: &str, model: &str, options: EmbeddingOptions) -> Config {
    Config {
        installation_root: PathBuf::new(),
        index_path: None,
        root: PathBuf::new(),
        embedding: EmbeddingConfig {
            provider: provider.into(),
            model: model.into(),
            ollama_url: "http://localhost:11434".into(),
            ollama_model: None,
            api_url: None,
            api_key_env: None,
            options,
        },
        max_results_default: 5,
        root_only: true,
        agent: None,
    }
}

#[test]
fn an_empty_configuration_yields_the_documented_defaults() {
    // Without any file, search uses the local model, port 11434 for Ollama and five results.
    let loaded = Config::from_settings(&resolved("")).unwrap();
    assert_eq!(loaded.embedding.provider, "local");
    assert_eq!(loaded.embedding.model, "BAAI/bge-small-en-v1.5");
    assert_eq!(loaded.embedding.ollama_url, "http://localhost:11434");
    assert_eq!(loaded.embedding.api_key_env, None);
    assert_eq!(loaded.max_results_default, 5);
    assert_eq!(loaded.embedding.options.batch_size, 32);
    assert_eq!(loaded.embedding.options.cli_timeout_seconds, 120);
    assert!(loaded.root_only);
    assert_eq!(loaded.agent, None);
    assert_eq!(loaded.index_path, None);
}

#[test]
fn explicit_index_selection_is_kept_only_when_marked_explicit() {
    // The index path reaches the configuration only when the selection came from a setting.
    let mut settings = resolved("");
    assert_eq!(Config::from_settings(&settings).unwrap().index_path, None);
    settings.explicit_index = true;
    assert_eq!(
        Config::from_settings(&settings).unwrap().index_path,
        Some(PathBuf::from("skills/skill-finder.index.sqlite"))
    );
}

#[test]
fn selected_values_replace_the_defaults() {
    // Provider, API key variable and result limit come from the merged configuration.
    let loaded = Config::from_settings(&resolved(
        "[embedding]\nprovider = 'ollama'\napi_key_env = 'KEY'\n[output]\nmax_results_default = 100\n",
    ))
    .unwrap();
    assert_eq!(loaded.embedding.provider, "ollama");
    assert_eq!(loaded.embedding.api_key_env.as_deref(), Some("KEY"));
    assert_eq!(loaded.max_results_default, 100);
}

#[test]
fn result_limits_of_one_and_one_hundred_are_accepted() {
    // Both ends of the documented range are valid defaults.
    for limit in [1, 100] {
        let text = format!("[output]\nmax_results_default = {limit}\n");
        assert_eq!(
            Config::from_settings(&resolved(&text))
                .unwrap()
                .max_results_default,
            limit
        );
    }
}

#[test]
fn invalid_consumed_settings_report_their_exact_message() {
    // Each rejected setting names itself and the file to correct, in a fixed check order.
    let cases: &[(&str, &str, &str)] = &[
        (
            "skills is not a table",
            "skills = 'x'\n",
            "skills must be a table. Correct that section in the selected configuration file.",
        ),
        (
            "embedding is not a table",
            "embedding = 'x'\n",
            "embedding must be a table. Correct that section in skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            "provider is not a string",
            "[embedding]\nprovider = 5\n",
            "embedding.provider must be a string. Correct that setting in skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            "api_key_env is not a string",
            "[embedding]\napi_key_env = 5\n",
            "embedding.api_key_env must be a string. Correct that setting in skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            "output is not a table",
            "output = 'x'\n",
            "output must be a table. Correct that section in skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            "a string limit is not an integer",
            "[output]\nmax_results_default = '5'\n",
            "output.max_results_default must be an integer from 1 to 100. Set it to a value in that range in skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            "a negative limit is not an integer",
            "[output]\nmax_results_default = -1\n",
            "output.max_results_default must be an integer from 1 to 100. Set it to a value in that range in skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            "zero is outside the range",
            "[output]\nmax_results_default = 0\n",
            "output.max_results_default is 0, but it must be an integer from 1 to 100. Set it to a value in that range in skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            "101 is outside the range",
            "[output]\nmax_results_default = 101\n",
            "output.max_results_default is 101, but it must be an integer from 1 to 100. Set it to a value in that range in skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            "skills is checked before embedding",
            "skills = 'x'\n[embedding]\nprovider = 5\n",
            "skills must be a table.",
        ),
        (
            "embedding is checked before output",
            "embedding = 'x'\noutput = 'x'\n",
            "embedding must be a table.",
        ),
        (
            "the type check comes before the range check",
            "[output]\nmax_results_default = 0\n[embedding]\nprovider = 5\n",
            "embedding.provider must be a string.",
        ),
    ];
    let failures: Vec<String> = cases
        .iter()
        .filter_map(
            |(name, text, message)| match Config::from_settings(&resolved(text)) {
                Err(error) if error.starts_with(message) => None,
                Err(error) => Some(format!("{name}: {error:?}")),
                Ok(_) => Some(format!("{name}: accepted")),
            },
        )
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_top_level_value_that_is_not_a_table_is_rejected() {
    // Resolution always yields a table, but a value of another kind is refused with the file name.
    let mut settings = resolved("");
    settings.values = toml::Value::String("x".into());
    assert_eq!(
        Config::from_settings(&settings).unwrap_err(),
        "The configuration root must be a TOML table. Correct skill-finder.toml or skill-finder.local.toml."
    );
}

#[test]
fn identity_includes_each_vector_affecting_option_only_when_set() {
    // Each optional preparation setting joins the identity only when it changes the vectors.
    let default = config(
        "local",
        "BAAI/bge-small-en-v1.5",
        EmbeddingOptions::default(),
    );
    assert_eq!(
        default.identity(),
        json!({"provider":"local","model":"BAAI/bge-small-en-v1.5","preprocessing_version":2,"query_prefix":BGE_PREFIX})
    );

    let plain = config(
        "local",
        "other-model",
        EmbeddingOptions {
            query_prefix: Some(String::new()),
            ..EmbeddingOptions::default()
        },
    );
    assert_eq!(
        plain.identity(),
        json!({"provider":"local","model":"other-model","preprocessing_version":2})
    );

    let full = config(
        "local",
        "other-model",
        EmbeddingOptions {
            query_prefix: Some("q: ".into()),
            document_prefix: "d: ".into(),
            dimensions: Some(384),
            document_parameters: [("a".to_string(), json!(1))].into_iter().collect(),
            query_parameters: [("b".to_string(), json!("x"))].into_iter().collect(),
            ..EmbeddingOptions::default()
        },
    );
    assert_eq!(
        full.identity(),
        json!({
            "provider":"local","model":"other-model","preprocessing_version":2,
            "query_prefix":"q: ","document_prefix":"d: ","dimensions":384,
            "document_parameters":{"a":1},"query_parameters":{"b":"x"}
        })
    );
}

#[test]
fn identity_names_the_endpoint_only_for_ollama_and_api() {
    // Ollama uses its own model name and endpoint; the API uses its endpoint or an empty one.
    let mut ollama = config("ollama", "ignored", EmbeddingOptions::default());
    ollama.embedding.ollama_model = Some("nomic-embed-text".into());
    assert_eq!(
        ollama.identity(),
        json!({"provider":"ollama","model":"nomic-embed-text","endpoint":"http://localhost:11434","preprocessing_version":2})
    );

    let mut api = config("api", "remote", EmbeddingOptions::default());
    assert_eq!(
        api.identity(),
        json!({"provider":"api","model":"remote","endpoint":"","preprocessing_version":2})
    );
    api.embedding.api_url = Some("https://example.test/embed".into());
    assert_eq!(
        api.identity()["endpoint"],
        json!("https://example.test/embed")
    );

    let external = config("external", "m", EmbeddingOptions::default());
    assert_eq!(
        external.identity(),
        json!({"provider":"external","model":"m","preprocessing_version":2})
    );
}

#[test]
fn query_prefix_defaults_only_for_the_bge_small_model_names() {
    // An explicit prefix wins; the default applies to the known spellings of the small BGE model.
    let explicit = EmbeddingOptions {
        query_prefix: Some(String::new()),
        ..EmbeddingOptions::default()
    };
    assert_eq!(
        explicit.effective_query_prefix("BAAI/bge-small-en-v1.5"),
        ""
    );
    for model in [
        "BAAI/bge-small-en-v1.5",
        "bgesmallenv15",
        "qdrant/bge-small-en-v1.5-onnx-q",
        "Xenova/bge-small-en-v1.5",
    ] {
        assert_eq!(
            EmbeddingOptions::default().effective_query_prefix(model),
            BGE_PREFIX,
            "{model}"
        );
    }
    assert_eq!(
        EmbeddingOptions::default().effective_query_prefix("other-model"),
        ""
    );
}

#[test]
fn model_name_and_query_input_follow_the_provider() {
    // Ollama names its own model; other providers use the configured model, and queries get the prefix.
    let mut ollama = config("ollama", "base", EmbeddingOptions::default());
    ollama.embedding.ollama_model = Some("nomic".into());
    assert_eq!(ollama.embedding.model_name(), "nomic");
    ollama.embedding.ollama_model = None;
    assert_eq!(ollama.embedding.model_name(), "base");
    let local = config("local", "base", EmbeddingOptions::default());
    assert_eq!(local.embedding.model_name(), "base");
    assert_eq!(local.embedding.query_input("hi"), "hi".to_string());
    let bge = config(
        "local",
        "BAAI/bge-small-en-v1.5",
        EmbeddingOptions::default(),
    );
    assert_eq!(bge.embedding.query_input("hi"), format!("{BGE_PREFIX}hi"));
}

#[test]
fn invalid_embedding_options_are_rejected_with_their_message() {
    // Dimensions, batch size and timeout have fixed bounds; reserved request fields are never allowed.
    let valid = EmbeddingOptions::default();
    assert!(valid.validate().is_ok());
    let bad_value = [
        EmbeddingOptions {
            dimensions: Some(0),
            ..valid.clone()
        },
        EmbeddingOptions {
            batch_size: 0,
            ..valid.clone()
        },
        EmbeddingOptions {
            batch_size: 257,
            ..valid.clone()
        },
        EmbeddingOptions {
            cli_timeout_seconds: 0,
            ..valid.clone()
        },
    ];
    for options in bad_value {
        assert_eq!(options.validate().unwrap_err(), VALUE_MESSAGE);
    }
    let bounds = [
        EmbeddingOptions {
            dimensions: Some(1),
            batch_size: 1,
            cli_timeout_seconds: 1,
            ..valid.clone()
        },
        EmbeddingOptions {
            batch_size: 256,
            ..valid.clone()
        },
    ];
    for options in bounds {
        assert!(options.validate().is_ok());
    }
    for key in ["model", "input", "dimensions", "encoding_format"] {
        let reserved: std::collections::BTreeMap<String, serde_json::Value> =
            [(key.to_string(), json!(1))].into_iter().collect();
        let in_document = EmbeddingOptions {
            document_parameters: reserved.clone(),
            ..valid.clone()
        };
        let in_query = EmbeddingOptions {
            query_parameters: reserved,
            ..valid.clone()
        };
        assert_eq!(
            in_document.validate().unwrap_err(),
            RESERVED_MESSAGE,
            "{key}"
        );
        assert_eq!(in_query.validate().unwrap_err(), RESERVED_MESSAGE, "{key}");
    }
    let allowed: std::collections::BTreeMap<String, serde_json::Value> =
        [("other".to_string(), json!(1))].into_iter().collect();
    let ok = EmbeddingOptions {
        document_parameters: allowed,
        ..valid
    };
    assert!(ok.validate().is_ok());
}

#[test]
fn api_credential_check_reads_only_the_named_variable() {
    // A missing variable name, an unset variable and an empty variable each fail with their own text.
    let unset_name = "SF_U15_CONFIG_API_KEY_UNSET_2026";
    let empty_name = "SF_U15_CONFIG_API_KEY_EMPTY_2026";
    let set_name = "SF_U15_CONFIG_API_KEY_SET_2026";
    // SAFETY: each variable name is used only by this test, so no other test reads or writes it.
    unsafe {
        std::env::set_var(empty_name, "");
        std::env::set_var(set_name, "fixture-only-key");
    }
    let mut api = config("api", "remote", EmbeddingOptions::default());
    assert_eq!(
        api.check_credentials().unwrap_err(),
        "embedding.api_key_env is required for provider api. Set it to the environment variable name containing the API key in skill-finder.toml or skill-finder.local.toml."
    );
    api.embedding.api_key_env = Some(unset_name.into());
    assert_eq!(
        api.check_credentials().unwrap_err(),
        skill_finder::errors::api_key(unset_name)
    );
    api.embedding.api_key_env = Some(empty_name.into());
    assert_eq!(
        api.check_credentials().unwrap_err(),
        skill_finder::errors::api_key(empty_name)
    );
    api.embedding.api_key_env = Some(set_name.into());
    assert!(api.check_credentials().is_ok());
    let local = config("local", "m", EmbeddingOptions::default());
    assert!(local.check_credentials().is_ok());
    // SAFETY: removes only the variables this test created.
    unsafe {
        std::env::remove_var(empty_name);
        std::env::remove_var(set_name);
    }
}

#[test]
fn snapshot_identity_selects_the_query_encoder() {
    // The automatic query encoder copies provider, endpoint, prefixes and parameters from the index.
    let base = Config::from_settings(&resolved("[embedding]\napi_key_env = 'KEY'\n")).unwrap();
    let snapshot = Snapshot {
        index_directory: Default::default(),
        records: vec![],
        embedding_parameters: json!({
            "provider":"api","model":"m","endpoint":"https://e","dimensions":3,
            "query_prefix":"qp","document_prefix":"dp",
            "document_parameters":{"a":1},"query_parameters":{"b":2},"preprocessing_version":2
        }),
        description: None,
        database: None,
    };
    let selected = base.for_snapshot(&snapshot).unwrap();
    assert_eq!(selected.embedding.provider, "api");
    assert_eq!(selected.embedding.model, "m");
    assert_eq!(selected.embedding.ollama_model.as_deref(), Some("m"));
    assert_eq!(selected.embedding.api_url.as_deref(), Some("https://e"));
    assert_eq!(selected.embedding.api_key_env.as_deref(), Some("KEY"));
    assert_eq!(selected.embedding.options.dimensions, Some(3));
    assert_eq!(
        selected.embedding.options.query_prefix.as_deref(),
        Some("qp")
    );
    assert_eq!(selected.embedding.options.document_prefix, "dp");
}

#[test]
fn snapshot_dimensions_fall_back_to_the_stored_vector_length() {
    // Without a stored dimension, the first record's vector length gives the dimension.
    let base = Config::from_settings(&resolved("")).unwrap();
    let record = skill_finder::snapshot::SkillRecord {
        name: "n".into(),
        description: "d".into(),
        file: "f".into(),
        embedding_text: String::new(),
        embedding: vec![0.0; 7],
        nested: false,
        duplicate: false,
        agent: None,
    };
    let snapshot = Snapshot {
        index_directory: Default::default(),
        records: vec![record],
        embedding_parameters: json!({"provider":"local","model":"m"}),
        description: None,
        database: None,
    };
    let selected = base.for_snapshot(&snapshot).unwrap();
    assert_eq!(selected.embedding.options.dimensions, Some(7));
}

#[test]
fn snapshot_query_parameters_that_are_not_an_object_ask_for_a_rebuild() {
    // The query-side parameters are checked as strictly as the document-side ones.
    let base = Config::from_settings(&resolved("")).unwrap();
    let snapshot = Snapshot {
        index_directory: Default::default(),
        records: vec![],
        embedding_parameters: json!({"provider":"local","model":"m","query_parameters":"x"}),
        description: None,
        database: None,
    };
    assert_eq!(
        base.for_snapshot(&snapshot).unwrap_err(),
        "The selected index has invalid embedding parameters. Rebuild it with a compatible skill-finder binary by running `skill-finder rebuild`."
    );
}

#[test]
fn snapshot_identity_with_bad_parameters_asks_for_a_rebuild() {
    // Malformed stored parameters and invalid dimensions are refused with the rebuild instruction or the value text.
    let base = Config::from_settings(&resolved("")).unwrap();
    let bad_parameters = Snapshot {
        index_directory: Default::default(),
        records: vec![],
        embedding_parameters: json!({"provider":"local","model":"m","document_parameters":"x"}),
        description: None,
        database: None,
    };
    assert_eq!(
        base.for_snapshot(&bad_parameters).unwrap_err(),
        "The selected index has invalid embedding parameters. Rebuild it with a compatible skill-finder binary by running `skill-finder rebuild`."
    );
    let zero_dimensions = Snapshot {
        index_directory: Default::default(),
        records: vec![],
        embedding_parameters: json!({"provider":"local","model":"m","dimensions":0}),
        description: None,
        database: None,
    };
    assert_eq!(
        base.for_snapshot(&zero_dimensions).unwrap_err(),
        VALUE_MESSAGE
    );
}
