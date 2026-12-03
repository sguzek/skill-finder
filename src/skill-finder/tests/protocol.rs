#[path = "../src/protocol.rs"]
mod protocol;

use protocol::{
    Request, RequestBatch, error_response, parse_command, parse_command_batch, parse_json,
    parse_json_batch,
};
use serde_json::json;
use skill_finder::{errors, preprocess};

#[test]
fn session_prepare_operation_is_accepted_without_a_vector() {
    // The agent must be able to obtain exact embedding input before calling its embedding tool.
    assert!(parse_json(r#"{"tool":"skill_prepare_query","query":"code review"}"#, 5).is_ok());
}

#[test]
fn session_vectors_require_identity_and_reject_zero_or_non_numeric_values() {
    // Caller-supplied vectors cannot silently bypass embedding-space validation.
    for fields in [
        json!({"embedding":[1,0]}),
        json!({"embedding":[0,0],"embedding_parameters":{"model":"fixture"}}),
        json!({"embedding":["private",1],"embedding_parameters":{"model":"fixture"}}),
    ] {
        let mut input = fields;
        input["query"] = json!("code review");
        assert!(parse_json(&input.to_string(), 5).is_err());
    }
}

#[test]
fn parses_valid_json_request_and_keeps_raw_query() {
    // The request keeps source text intact while honoring an explicit result limit.
    assert_eq!(
        parse_json(
            r#"{"tool":"skill_search","query":"  Rust **Review**  ","top_n":7}"#,
            5
        ),
        Ok(Request {
            agent: None,
            query: "  Rust **Review**  ".into(),
            top_n: 7,
            debug: false,
            prepare: false,
            external_embedding: None
        })
    );
}

#[test]
fn parses_valid_json_request_without_optional_fields() {
    // The optional tool and top_n fields both use their documented defaults.
    assert_eq!(
        parse_json(r#"{"query":"code review"}"#, 4),
        Ok(Request {
            agent: None,
            query: "code review".into(),
            top_n: 4,
            debug: false,
            prepare: false,
            external_embedding: None
        })
    );
}

#[test]
fn json_debug_defaults_false_and_accepts_explicit_boolean_values() {
    // An omitted debug option defaults off and JSON booleans remain valid request options.
    let default = parse_json(r#"{"query":"code review"}"#, 4).unwrap();
    let enabled = parse_json(r#"{"query":"code review","debug":true}"#, 4).unwrap();
    let disabled = parse_json(r#"{"query":"code review","debug":false}"#, 4).unwrap();
    assert!(!default.debug);
    assert!(enabled.debug);
    assert!(!disabled.debug);
}

#[test]
fn json_debug_rejects_non_boolean_values_without_echoing_query() {
    // Invalid debug values identify the option and remedy without exposing request text.
    for value in [json!("private"), json!(1), json!(null)] {
        let input = json!({"query":"private query", "debug": value});
        let error = parse_json(&input.to_string(), 5).unwrap_err();
        assert!(error.contains("debug"));
        assert!(error.contains("boolean"));
        assert!(!error.contains("private query"));
    }
}

#[test]
fn rejects_json_that_is_not_an_object_or_array_without_echoing_it() {
    // Non-JSON values use the top-level shape guidance without leaking request text.
    let error = parse_json(r#"["private query"]"#, 5).unwrap_err();
    assert!(error.contains("The request must be a JSON object or a nonempty array"));
    assert!(!error.contains("private query"));
    assert!(error.contains("Send {\"query\":\"code review\"}"));
}

#[test]
fn parses_json_batch_of_strings_and_objects() {
    // Each array entry becomes its own validated search and preserves its own options.
    assert_eq!(
        parse_json_batch(
            r#"["code review", {"query":"write tests","top_n":3,"debug":true}]"#,
            5
        ),
        Ok(RequestBatch {
            requests: vec![
                Request {
                    agent: None,
                    query: "code review".into(),
                    top_n: 5,
                    debug: false,
                    prepare: false,
                    external_embedding: None
                },
                Request {
                    agent: None,
                    query: "write tests".into(),
                    top_n: 3,
                    debug: true,
                    prepare: false,
                    external_embedding: None
                },
            ],
            batch: true,
        })
    );
}

#[test]
fn single_json_object_has_non_batch_shape() {
    // A single request object remains distinguishable from even a one-entry array.
    assert!(
        !parse_json_batch(r#"{"query":"code review"}"#, 5)
            .unwrap()
            .batch
    );
    assert!(parse_json_batch(r#"["code review"]"#, 5).unwrap().batch);
}

#[test]
fn json_batch_reports_first_invalid_entry_and_rejects_preparation() {
    // Whole-batch validation identifies the first bad one-based position before execution.
    let invalid = parse_json_batch(r#"["code review", {"top_n":2}, "later"]"#, 5).unwrap_err();
    assert!(invalid.starts_with("Batch entry 2: "));
    let prepare = parse_json_batch(
        r#"["code review", {"tool":"skill_prepare_query","query":"write tests"}]"#,
        5,
    )
    .unwrap_err();
    assert!(prepare.starts_with("Batch entry 2: skill_prepare_query is not supported"));
}

#[test]
fn empty_nested_and_wrong_type_batches_are_rejected() {
    // Empty arrays, nested arrays, and unsupported entry types cannot reach execution.
    assert!(
        parse_json_batch("[]", 5)
            .unwrap_err()
            .contains("search batch is empty")
    );
    for input in [r#"[["code review"]]"#, r#"[null]"#] {
        assert!(
            parse_json_batch(input, 5)
                .unwrap_err()
                .contains("Batch entry 1:")
        );
    }
}

#[test]
fn malformed_json_message_offers_object_and_batch_example() {
    // Syntax errors use the updated message with both accepted input shapes.
    let error = parse_json_batch("{broken", 5).unwrap_err();
    assert!(error.starts_with("The request is not valid JSON ("));
    assert!(error.contains("one JSON request object or a nonempty array"));
    assert!(error.contains(r#"[{"query":"code review"},{"query":"write tests"}]"#));
}

#[test]
fn rejects_missing_and_non_string_query() {
    // Missing queries use the catalogue message and invalid query types do not leak values.
    assert_eq!(
        parse_json(r#"{"top_n":2}"#, 5).unwrap_err(),
        errors::MISSING_QUERY
    );
    let error = parse_json(r#"{"query":["private query"]}"#, 5).unwrap_err();
    assert!(error.contains("query"));
    assert!(!error.contains("private query"));
}

#[test]
fn rejects_empty_and_punctuation_only_queries_after_normalization() {
    // Formatting-only and punctuation-only requests cannot reach semantic search.
    assert_eq!(
        parse_json(r#"{"query":"  ** _  "}"#, 5).unwrap_err(),
        errors::EMPTY_QUERY
    );
    assert_eq!(
        parse_json(r#"{"query":"... --- !!!"}"#, 5).unwrap_err(),
        errors::EMPTY_QUERY
    );
}

#[test]
fn rejects_unknown_tool_with_canonical_message() {
    // Only the supported operation name is accepted.
    assert_eq!(
        parse_json(r#"{"tool":"other","query":"code review"}"#, 5).unwrap_err(),
        errors::unknown_tool("other")
    );
}

#[test]
fn rejects_non_integer_or_out_of_range_top_n_with_actual_value() {
    // Booleans, strings, fractions, null, and out-of-range integers preserve their actual JSON value.
    for value in [
        json!(true),
        json!("5"),
        json!(2.5),
        json!(null),
        json!(0),
        json!(101),
    ] {
        let input = json!({"query":"code review", "top_n": value});
        let actual = input["top_n"].clone();
        assert_eq!(
            parse_json(&input.to_string(), 5).unwrap_err(),
            errors::top_n(&actual, 5)
        );
    }
}

#[test]
fn parses_search_command_as_independent_queries_with_top_n() {
    // Every positional argument is a literal independent query and flags apply to each.
    let args = vec!["search", "code", "review", "--top-n", "7"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    assert_eq!(
        parse_command_batch(&args, 5),
        Ok(RequestBatch {
            requests: vec!["code", "review"]
                .into_iter()
                .map(|query| Request {
                    agent: None,
                    query: query.into(),
                    top_n: 7,
                    debug: false,
                    prepare: false,
                    external_embedding: None
                })
                .collect(),
            batch: true,
        })
    );
}

#[test]
fn command_batch_flags_apply_to_every_query_and_invalid_later_query_is_located() {
    // Shared command flags are copied to each literal query and failures use one-based positions.
    let args = vec!["search", "one", "two", "--top-n", "7", "--debug"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    let batch = parse_command_batch(&args, 5).unwrap();
    assert!(
        batch
            .requests
            .iter()
            .all(|request| request.top_n == 7 && request.debug)
    );

    let invalid = vec!["search", "one", "!!!"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    assert!(
        parse_command_batch(&invalid, 5)
            .unwrap_err()
            .starts_with("Batch entry 2: ")
    );
}

#[test]
fn parses_bare_quoted_query() {
    // A shell-quoted query is accepted without a leading command token.
    let args = vec!["code review".into()];
    assert_eq!(
        parse_command(&args, 5),
        Ok(Request {
            agent: None,
            query: "code review".into(),
            top_n: 5,
            debug: false,
            prepare: false,
            external_embedding: None
        })
    );
}

#[test]
fn command_wrapper_rejects_multiple_queries_instead_of_joining() {
    // The single-request compatibility API makes multi-query use explicit and actionable.
    let args = vec!["code", "review", "--top-n", "7"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    let error = parse_command(&args, 5).unwrap_err();
    assert!(error.contains("multiple query arguments"));
    assert!(parse_command_batch(&args, 5).unwrap().batch);
}

#[test]
fn command_debug_flag_is_accepted_in_bare_and_search_forms() {
    // A no-value debug flag enables the same request option in either command form.
    let bare = vec!["code review", "--debug"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    let search = vec!["search", "code review", "--debug"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    let json = parse_json(r#"{"query":"code review","debug":true}"#, 5);
    assert_eq!(parse_command(&bare, 5), json);
    assert_eq!(parse_command(&search, 5), json);
}

#[test]
fn repeated_debug_flag_is_rejected_with_actionable_error() {
    // Repeating a boolean flag gives a specific correction instead of silently accepting it.
    let args = vec!["search", "code review", "--debug", "--debug"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    let error = parse_command(&args, 5).unwrap_err();
    assert!(error.contains("--debug"));
    assert!(error.contains("only once"));
}

#[test]
fn bare_and_search_forms_match_json_for_defaults_and_count_errors() {
    // The bare command preserves the established search and JSON request semantics.
    let bare = vec!["code review"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    let search = vec!["search", "code review"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    let json = parse_json(r#"{"query":"code review"}"#, 9);
    assert_eq!(parse_command(&bare, 9), json);
    assert_eq!(parse_command(&search, 9), json);

    let bad_bare = vec!["code review", "--top-n", "2.5"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    let bad_search = vec!["search", "code review", "--top-n", "2.5"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    let bad_json = parse_json(r#"{"query":"code review","top_n":2.5}"#, 9);
    assert_eq!(parse_command(&bad_bare, 9), bad_json);
    assert_eq!(parse_command(&bad_search, 9), bad_json);
}

#[test]
fn no_arguments_uses_canonical_command_query_error() {
    // Invoking the executable without arguments keeps the documented missing-query response.
    assert_eq!(parse_command(&[], 5).unwrap_err(), errors::NO_COMMAND_QUERY);
}

#[test]
fn missing_search_query_uses_canonical_command_message() {
    // An omitted command query has the exact prescribed remediation.
    let args = vec!["search".into()];
    assert_eq!(
        parse_command(&args, 5).unwrap_err(),
        errors::NO_COMMAND_QUERY
    );
}

#[test]
fn command_top_n_errors_match_json_errors() {
    // CLI count tokens report the same canonical value and remedy as equivalent JSON values.
    for raw in ["-1", "2.5", "101"] {
        let args = vec![
            "search".into(),
            "code review".into(),
            "--top-n".into(),
            raw.into(),
        ];
        let json_value = serde_json::from_str(raw).unwrap_or_else(|_| json!(raw));
        assert_eq!(
            parse_command(&args, 5).unwrap_err(),
            errors::top_n(&json_value, 5)
        );
    }
}

#[test]
fn rejects_unknown_command_arguments_without_echoing_query() {
    // Unsupported flags are identified without including potentially sensitive query text.
    let args = vec![
        "search".into(),
        "private query".into(),
        "--skills-root".into(),
        "secret-path".into(),
    ];
    let error = parse_command(&args, 5).unwrap_err();
    assert!(error.contains("--skills-root"));
    assert!(!error.contains("private query"));
    assert!(!error.contains("secret-path"));

    let bare_args = vec![
        "private query".into(),
        "--skills-root".into(),
        "secret-path".into(),
    ];
    assert!(
        parse_command(&bare_args, 5)
            .unwrap_err()
            .contains("--skills-root")
    );
}

#[test]
fn serializes_error_as_one_json_object_without_newline() {
    // The caller owns the output newline and error text is JSON escaped.
    let response = error_response("bad \"request\"\nretry");
    assert_eq!(response, r#"{"error":"bad \"request\"\nretry"}"#);
    assert!(!response.ends_with('\n'));
}
