//! Parses finder requests and formats protocol error responses.

use serde_json::Value;

use crate::{errors, preprocess};

/// A validated semantic search request.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// The query exactly as supplied by the caller.
    pub query: String,
    /// The maximum number of results to return.
    pub top_n: usize,
    /// Whether the caller requested diagnostic output.
    pub debug: bool,
    /// Whether this call requests prepared input for a host embedding function.
    pub prepare: bool,
    /// Optional query vector and the embedding space asserted by the caller.
    pub external_embedding: Option<ExternalEmbedding>,
    /// Agent selected by the request's own `agent` field, if any.
    pub agent: Option<String>,
}

/// A validated single request or a validated multi-entry input batch.
#[derive(Clone, Debug, PartialEq)]
pub struct RequestBatch {
    /// Requests in input order, each with its own effective settings.
    pub requests: Vec<Request>,
    /// Whether the caller supplied batch syntax, including a one-entry array.
    pub batch: bool,
}

/// A numeric query embedding supplied by the session's embedding function.
#[derive(Clone, Debug, PartialEq)]
pub struct ExternalEmbedding {
    /// Vector produced from the exact prepared query input.
    pub vector: Vec<f32>,
    /// Identity returned by skill_prepare_query for this index.
    pub parameters: Value,
}

/// Parses one JSON search request, applying `default` when `top_n` is omitted.
pub fn parse_json(input: &str, default: usize) -> Result<Request, String> {
    let request: Value =
        serde_json::from_str(input).map_err(|error| errors::invalid_json(&error.to_string()))?;
    let Some(fields) = request.as_object() else {
        return Err(errors::invalid_top_level());
    };
    parse_object(fields, default)
}

/// Parses one JSON object or a nonempty array of independent search requests.
pub fn parse_json_batch(input: &str, default: usize) -> Result<RequestBatch, String> {
    let value: Value =
        serde_json::from_str(input).map_err(|error| errors::invalid_json(&error.to_string()))?;
    if let Some(fields) = value.as_object() {
        return Ok(RequestBatch {
            requests: vec![parse_object(fields, default)?],
            batch: false,
        });
    }
    let Some(entries) = value.as_array() else {
        return Err(errors::invalid_top_level());
    };
    if entries.is_empty() {
        return Err(errors::EMPTY_BATCH.to_owned());
    }
    let requests = entries
        .iter()
        .enumerate()
        .map(|(index, entry)| parse_batch_entry(entry, index + 1, default))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(RequestBatch {
        requests,
        batch: true,
    })
}

fn parse_object(
    fields: &serde_json::Map<String, Value>,
    default: usize,
) -> Result<Request, String> {
    let query = required_query(fields)?;
    validate_query(query)?;
    let prepare = validate_tool(fields.get("tool"))?;
    let external_embedding = parse_embedding(fields, prepare)?;
    let top_n = parse_top_n(fields.get("top_n"), default)?;
    let debug = parse_json_debug(fields.get("debug"))?;
    let agent = parse_agent(fields.get("agent"))?;

    Ok(Request {
        query: query.to_owned(),
        top_n,
        debug,
        prepare,
        external_embedding,
        agent,
    })
}

/// Reads the required `query` field, which must be a string.
fn required_query(fields: &serde_json::Map<String, Value>) -> Result<&str, String> {
    let Some(query) = fields.get("query") else {
        return Err(errors::MISSING_QUERY.to_owned());
    };
    let Some(query) = query.as_str() else {
        return Err("The \"query\" field must be a string. Send a text query, for example {\"query\": \"code review\"}.".to_owned());
    };
    Ok(query)
}

fn parse_agent(value: Option<&Value>) -> Result<Option<String>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(name)) => Ok(Some(name.clone())),
        Some(_) => Err("The \"agent\" field must be a string. Send one agent name, for example {\"query\": \"code review\", \"agent\": \"claude\"}, or leave the field out.".to_owned()),
    }
}

/// Parses an optional `search` command followed by a query and optional result limit.
pub fn parse_command(args: &[String], default: usize) -> Result<Request, String> {
    let batch = parse_command_batch(args, default)?;
    if batch.requests.len() > 1 {
        return Err("The command contains multiple query arguments. Use parse_command_batch to parse independent searches, or quote a multiword query as one argument.".to_owned());
    }
    batch
        .requests
        .into_iter()
        .next()
        .ok_or_else(|| errors::NO_COMMAND_QUERY.to_owned())
}

/// Parses command arguments as one or more independent literal query strings.
pub fn parse_command_batch(args: &[String], default: usize) -> Result<RequestBatch, String> {
    let (queries, top_n, debug) = parse_command_arguments(command_arguments(args), default)?;
    if queries.is_empty() {
        return Err(errors::NO_COMMAND_QUERY.to_owned());
    }
    let batch = queries.len() > 1;
    let requests = queries
        .into_iter()
        .enumerate()
        .map(|(index, query)| command_request(query, index, batch, top_n, debug))
        .collect::<Result<Vec<_>, String>>()?;
    Ok(RequestBatch { requests, batch })
}

/// Drops one leading `search` word, which the command form may carry.
fn command_arguments(args: &[String]) -> &[String] {
    if args.first().is_some_and(|arg| arg == "search") {
        &args[1..]
    } else {
        args
    }
}

/// Builds one command-line request after checking its query text.
fn command_request(
    query: String,
    index: usize,
    batch: bool,
    top_n: usize,
    debug: bool,
) -> Result<Request, String> {
    check_command_query(&query, index, batch)?;
    Ok(Request {
        query,
        top_n,
        debug,
        prepare: false,
        external_embedding: None,
        agent: None,
    })
}

/// Checks a command query; batch errors name the one-based entry.
fn check_command_query(query: &str, index: usize, batch: bool) -> Result<(), String> {
    validate_query(query).map_err(|error| {
        if batch {
            format!("Batch entry {}: {error}", index + 1)
        } else {
            error
        }
    })
}

fn parse_batch_entry(entry: &Value, position: usize, default: usize) -> Result<Request, String> {
    let request = match entry {
        Value::String(query) => Request {
            query: query.clone(),
            top_n: default,
            debug: false,
            prepare: false,
            external_embedding: None,
            agent: None,
        },
        Value::Object(fields) => {
            if fields.get("tool").and_then(Value::as_str) == Some("skill_prepare_query") {
                return Err(errors::batch_prepare(position));
            }
            parse_object(fields, default)
                .map_err(|error| format!("Batch entry {position}: {error}"))?
        }
        _ => return Err(errors::invalid_batch_entry(position)),
    };
    validate_query(&request.query).map_err(|error| format!("Batch entry {position}: {error}"))?;
    Ok(request)
}

/// Serializes a one-field JSON error response without appending a newline.
pub fn error_response(message: &str) -> String {
    serde_json::json!({ "error": message }).to_string()
}

fn validate_query(query: &str) -> Result<(), String> {
    let normalized = preprocess::normalize(query);
    if normalized.chars().any(char::is_alphanumeric) {
        Ok(())
    } else {
        Err(errors::EMPTY_QUERY.to_owned())
    }
}

fn validate_tool(tool: Option<&Value>) -> Result<bool, String> {
    let Some(tool) = tool else {
        return Ok(false);
    };
    if tool.as_str() == Some("skill_search") {
        return Ok(false);
    }
    if tool.as_str() == Some("skill_prepare_query") {
        return Ok(true);
    }
    let value = tool
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| tool.to_string());
    Err(errors::unknown_tool(&value))
}

fn parse_top_n(value: Option<&Value>, default: usize) -> Result<usize, String> {
    let Some(value) = value else {
        return Ok(default);
    };
    let Some(count) = value.as_u64().filter(|count| (1..=100).contains(count)) else {
        return Err(errors::top_n(value, default));
    };
    Ok(count as usize)
}

fn parse_json_debug(value: Option<&Value>) -> Result<bool, String> {
    let Some(value) = value else {
        return Ok(false);
    };
    value.as_bool().ok_or_else(|| {
        "The \"debug\" field must be a boolean. Set it to true or false, or leave it out."
            .to_owned()
    })
}

/// Reads command arguments into queries and the `--top-n` and `--debug` options.
fn parse_command_arguments(
    args: &[String],
    default: usize,
) -> Result<(Vec<String>, usize, bool), String> {
    let mut parsed = CommandArguments::default();
    let mut index = 0;

    while index < args.len() {
        index += parsed.take_argument(args, index, default)?;
    }

    Ok((
        parsed.queries,
        parsed.top_n.unwrap_or(default),
        parsed.debug,
    ))
}

/// Queries and options collected while reading command arguments.
#[derive(Default)]
struct CommandArguments {
    queries: Vec<String>,
    top_n: Option<usize>,
    debug: bool,
}

impl CommandArguments {
    /// Consumes the argument at `index` and returns how many arguments it used.
    fn take_argument(
        &mut self,
        args: &[String],
        index: usize,
        default: usize,
    ) -> Result<usize, String> {
        match args[index].as_str() {
            "--top-n" => self.take_top_n(args, index, default),
            "--debug" => self.take_debug(),
            argument => self.take_query(argument),
        }
    }

    /// Reads the value after the first `--top-n`; a repeated flag is unknown.
    fn take_top_n(
        &mut self,
        args: &[String],
        index: usize,
        default: usize,
    ) -> Result<usize, String> {
        if self.top_n.is_some() {
            return Err(unknown_argument("--top-n"));
        }
        let value = args.get(index + 1).map(String::as_str);
        self.top_n = Some(parse_command_top_n(value, default)?);
        Ok(2)
    }

    /// Sets the debug flag; a repeated flag is an error.
    fn take_debug(&mut self) -> Result<usize, String> {
        if self.debug {
            return Err(duplicate_debug_error());
        }
        self.debug = true;
        Ok(1)
    }

    /// Adds a query, but rejects other dash-prefixed arguments.
    fn take_query(&mut self, argument: &str) -> Result<usize, String> {
        if argument.starts_with('-') {
            return Err(unknown_argument(argument));
        }
        self.queries.push(argument.to_owned());
        Ok(1)
    }
}

fn parse_command_top_n(value: Option<&str>, default: usize) -> Result<usize, String> {
    let parsed = value
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .unwrap_or_else(|| value.map_or(Value::Null, |raw| Value::String(raw.to_owned())));
    parse_top_n(Some(&parsed), default)
}

fn unknown_argument(argument: &str) -> String {
    format!(
        "The command argument {argument} is not supported. Run: skill-finder search \"code review\" [--top-n N], or send a JSON request on standard input."
    )
}

fn duplicate_debug_error() -> String {
    "The --debug flag was provided more than once. Use it only once to enable debug output, or omit it to disable debug output.".to_owned()
}

/// Reads the optional query vector and its identity; a vector is never accepted with `skill_prepare_query`.
fn parse_embedding(
    fields: &serde_json::Map<String, Value>,
    prepare: bool,
) -> Result<Option<ExternalEmbedding>, String> {
    let Some(value) = fields.get("embedding") else {
        return check_identity_without_vector(fields);
    };
    if prepare {
        return Err("skill_prepare_query does not accept an embedding. Prepare the input first, then call skill_search with the resulting vector.".into());
    }
    let parameters = embedding_parameters(fields)?;
    let vector = embedding_vector(value)?;
    Ok(Some(ExternalEmbedding {
        vector,
        parameters: parameters.clone(),
    }))
}

/// Rejects an identity given without a vector; giving neither means no embedding.
fn check_identity_without_vector(
    fields: &serde_json::Map<String, Value>,
) -> Result<Option<ExternalEmbedding>, String> {
    if fields.contains_key("embedding_parameters") {
        return Err("Embedding identity was supplied without a vector. Supply embedding and embedding_parameters together for skill_search.".into());
    }
    Ok(None)
}

/// Returns the identity object that must accompany a supplied vector.
fn embedding_parameters(fields: &serde_json::Map<String, Value>) -> Result<&Value, String> {
    fields
        .get("embedding_parameters")
        .filter(|value| value.is_object())
        .ok_or_else(|| "The embedding identity is missing or invalid. Supply embedding_parameters unchanged from skill_prepare_query.".to_owned())
}

/// Converts the supplied value into a nonzero vector of finite numbers.
fn embedding_vector(value: &Value) -> Result<Vec<f32>, String> {
    let values = embedding_values(value)?;
    let vector = finite_vector(values)?;
    check_nonzero(&vector)?;
    Ok(vector)
}

/// Returns the entries of a nonempty JSON array.
fn embedding_values(value: &Value) -> Result<&[Value], String> {
    value
        .as_array()
        .filter(|values| !values.is_empty())
        .map(Vec::as_slice)
        .ok_or_else(|| "The embedding must be a nonempty numeric array. Use the vector returned by the session embedding function.".to_owned())
}

/// Converts each entry to `f32`, stopping at the first entry that is not a finite number.
fn finite_vector(values: &[Value]) -> Result<Vec<f32>, String> {
    values
        .iter()
        .map(|value| {
            value
                .as_f64()
                .map(|value| value as f32)
                .filter(|value| value.is_finite())
                .ok_or_else(|| "The embedding contains an invalid number. Supply finite numeric values from the session embedding function.".to_owned())
        })
        .collect()
}

/// Rejects a vector whose values are all zero.
fn check_nonzero(vector: &[f32]) -> Result<(), String> {
    if vector.iter().all(|value| *value == 0.0) {
        return Err("The embedding has zero magnitude. Obtain a nonzero vector from the configured embedding encoder.".into());
    }
    Ok(())
}

#[cfg(test)]
mod refactor_tests {
    use super::*;

    const IDENTITY_MISSING: &str = "The embedding identity is missing or invalid. Supply embedding_parameters unchanged from skill_prepare_query.";
    const VALUES_NOT_ARRAY: &str = "The embedding must be a nonempty numeric array. Use the vector returned by the session embedding function.";
    const INVALID_NUMBER: &str = "The embedding contains an invalid number. Supply finite numeric values from the session embedding function.";
    const ZERO_MAGNITUDE: &str = "The embedding has zero magnitude. Obtain a nonzero vector from the configured embedding encoder.";

    fn words(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    fn json_error(input: &str) -> String {
        parse_json(input, 10).unwrap_err()
    }

    fn with_embedding(embedding: &str) -> String {
        format!(
            r#"{{"query":"code","embedding":{embedding},"embedding_parameters":{{"model":"m"}}}}"#
        )
    }

    #[test]
    fn repeated_top_n_flag_is_rejected_as_unknown_argument() {
        let error =
            parse_command_batch(&words(&["code", "--top-n", "2", "--top-n", "3"]), 10).unwrap_err();
        assert_eq!(
            error,
            "The command argument --top-n is not supported. Run: skill-finder search \"code review\" [--top-n N], or send a JSON request on standard input."
        );
    }

    #[test]
    fn top_n_flag_without_value_reports_the_null_value_error() {
        let error = parse_command_batch(&words(&["code", "--top-n"]), 10).unwrap_err();
        assert_eq!(error, errors::top_n(&Value::Null, 10));
    }

    #[test]
    fn top_n_flag_with_text_value_reports_the_text_value_error() {
        let error = parse_command_batch(&words(&["code", "--top-n", "many"]), 10).unwrap_err();
        assert_eq!(error, errors::top_n(&Value::String("many".into()), 10));
    }

    #[test]
    fn top_n_flag_applies_to_every_query_in_a_command_batch() {
        let batch = parse_command_batch(&words(&["alpha", "beta", "--top-n", "4"]), 10).unwrap();
        assert!(batch.batch);
        assert!(batch.requests.iter().all(|request| request.top_n == 4));
    }

    #[test]
    fn debug_flag_before_queries_applies_to_every_query() {
        let batch = parse_command_batch(&words(&["--debug", "alpha", "beta"]), 10).unwrap();
        assert_eq!(batch.requests.len(), 2);
        assert!(batch.requests.iter().all(|request| request.debug));
    }

    #[test]
    fn command_queries_keep_their_input_order() {
        let batch = parse_command_batch(&words(&["beta", "alpha"]), 10).unwrap();
        let queries: Vec<&str> = batch
            .requests
            .iter()
            .map(|request| request.query.as_str())
            .collect();
        assert_eq!(queries, ["beta", "alpha"]);
    }

    #[test]
    fn dash_argument_is_rejected_as_unknown_argument() {
        let error = parse_command_batch(&words(&["-"]), 10).unwrap_err();
        assert!(
            error.starts_with("The command argument - is not supported."),
            "{error}"
        );
    }

    #[test]
    fn repeated_debug_flag_is_rejected_with_its_error_text() {
        let error = parse_command_batch(&words(&["code", "--debug", "--debug"]), 10).unwrap_err();
        assert_eq!(
            error,
            "The --debug flag was provided more than once. Use it only once to enable debug output, or omit it to disable debug output."
        );
    }

    #[test]
    fn only_the_first_search_word_is_stripped() {
        let batch = parse_command_batch(&words(&["search", "search"]), 10).unwrap();
        assert!(!batch.batch);
        assert_eq!(batch.requests[0].query, "search");
    }

    #[test]
    fn search_word_alone_reports_missing_command_query() {
        let error = parse_command_batch(&words(&["search"]), 10).unwrap_err();
        assert_eq!(error, errors::NO_COMMAND_QUERY);
    }

    #[test]
    fn no_command_words_report_missing_command_query() {
        let error = parse_command_batch(&[], 10).unwrap_err();
        assert_eq!(error, errors::NO_COMMAND_QUERY);
    }

    #[test]
    fn invalid_single_command_query_has_no_batch_prefix() {
        let error = parse_command_batch(&words(&["!!!"]), 10).unwrap_err();
        assert_eq!(error, errors::EMPTY_QUERY);
    }

    #[test]
    fn invalid_second_command_query_is_named_as_batch_entry_two() {
        let error = parse_command_batch(&words(&["code", "!!!"]), 10).unwrap_err();
        assert_eq!(error, format!("Batch entry 2: {}", errors::EMPTY_QUERY));
    }

    #[test]
    fn first_invalid_command_query_is_reported_before_later_ones() {
        let error = parse_command_batch(&words(&["!!!", "$$$"]), 10).unwrap_err();
        assert_eq!(error, format!("Batch entry 1: {}", errors::EMPTY_QUERY));
    }

    #[test]
    fn embedding_parameters_without_vector_are_rejected() {
        assert_eq!(
            json_error(r#"{"query":"code","embedding_parameters":{"model":"m"}}"#),
            "Embedding identity was supplied without a vector. Supply embedding and embedding_parameters together for skill_search."
        );
    }

    #[test]
    fn request_without_embedding_fields_has_no_external_embedding() {
        let request = parse_json(r#"{"query":"code"}"#, 10).unwrap();
        assert_eq!(request.external_embedding, None);
    }

    #[test]
    fn prepare_request_rejects_an_embedding_without_identity() {
        assert_eq!(
            json_error(r#"{"query":"code","tool":"skill_prepare_query","embedding":[1.0]}"#),
            "skill_prepare_query does not accept an embedding. Prepare the input first, then call skill_search with the resulting vector."
        );
    }

    #[test]
    fn prepare_request_rejects_an_embedding_even_with_valid_identity() {
        assert_eq!(
            json_error(
                r#"{"query":"code","tool":"skill_prepare_query","embedding":[1.0],"embedding_parameters":{"model":"m"}}"#
            ),
            "skill_prepare_query does not accept an embedding. Prepare the input first, then call skill_search with the resulting vector."
        );
    }

    #[test]
    fn missing_identity_is_reported_before_invalid_vector_values() {
        assert_eq!(
            json_error(r#"{"query":"code","embedding":[]}"#),
            IDENTITY_MISSING
        );
    }

    #[test]
    fn identity_that_is_not_an_object_is_rejected() {
        assert_eq!(
            json_error(r#"{"query":"code","embedding":[1.0],"embedding_parameters":"model"}"#),
            IDENTITY_MISSING
        );
    }

    #[test]
    fn embedding_values_must_be_a_nonempty_array() {
        for embedding in ["[]", "{}", "1.0", "\"x\""] {
            assert_eq!(json_error(&with_embedding(embedding)), VALUES_NOT_ARRAY);
        }
    }

    #[test]
    fn non_numeric_or_non_finite_embedding_values_are_invalid_numbers() {
        for embedding in ["[1.0,\"x\"]", "[1.0,null]", "[1e300]"] {
            assert_eq!(json_error(&with_embedding(embedding)), INVALID_NUMBER);
        }
    }

    #[test]
    fn invalid_number_is_reported_before_the_zero_magnitude_check() {
        assert_eq!(json_error(&with_embedding("[0.0,\"x\"]")), INVALID_NUMBER);
    }

    #[test]
    fn all_zero_embedding_is_rejected_as_zero_magnitude() {
        assert_eq!(json_error(&with_embedding("[0.0,-0.0]")), ZERO_MAGNITUDE);
    }

    #[test]
    fn json_request_without_query_reports_missing_query() {
        assert_eq!(json_error(r#"{"top_n":3}"#), errors::MISSING_QUERY);
    }

    #[test]
    fn json_query_that_is_not_text_is_rejected_with_its_message() {
        assert_eq!(
            json_error(r#"{"query":5}"#),
            "The \"query\" field must be a string. Send a text query, for example {\"query\": \"code review\"}."
        );
    }

    #[test]
    fn json_query_without_letters_or_digits_is_rejected() {
        assert_eq!(json_error(r#"{"query":"!!!"}"#), errors::EMPTY_QUERY);
    }

    #[test]
    fn json_query_is_checked_before_the_tool_field() {
        assert_eq!(
            json_error(r#"{"query":"!!!","tool":"other"}"#),
            errors::EMPTY_QUERY
        );
    }

    #[test]
    fn helper_required_query_checks_presence_then_text() {
        let fields =
            serde_json::from_str::<serde_json::Map<String, Value>>(r#"{"query":"code"}"#).unwrap();
        assert_eq!(required_query(&fields), Ok("code"));
        let missing = serde_json::Map::new();
        assert_eq!(required_query(&missing).unwrap_err(), errors::MISSING_QUERY);
    }
    #[test]
    fn helper_command_arguments_drops_only_the_leading_search_word() {
        let args = words(&["search", "search"]);
        assert_eq!(command_arguments(&args), &args[1..]);
    }

    #[test]
    fn helper_command_request_checks_the_query_and_copies_the_options() {
        let request = command_request("code".to_owned(), 0, false, 5, true).unwrap();
        assert_eq!(request.top_n, 5);
        assert!(request.debug);
        assert!(command_request("!!!".to_owned(), 1, true, 5, true).is_err());
    }

    #[test]
    fn helper_check_command_query_names_batch_entries_one_based() {
        assert_eq!(
            check_command_query("!!!", 1, true).unwrap_err(),
            format!("Batch entry 2: {}", errors::EMPTY_QUERY)
        );
        assert_eq!(
            check_command_query("!!!", 0, false).unwrap_err(),
            errors::EMPTY_QUERY
        );
    }

    #[test]
    fn helper_command_arguments_consume_one_argument_per_flag_or_query() {
        let mut state = CommandArguments::default();
        assert_eq!(state.take_query("code"), Ok(1));
        assert_eq!(state.take_debug(), Ok(1));
        assert_eq!(state.take_top_n(&words(&["--top-n", "3"]), 0, 10), Ok(2));
        assert_eq!(state.queries, vec!["code".to_owned()]);
        assert_eq!(state.top_n, Some(3));
        assert!(state.debug);
    }

    #[test]
    fn helper_identity_without_vector_is_none_when_no_identity_is_given() {
        let fields = serde_json::Map::new();
        assert_eq!(check_identity_without_vector(&fields), Ok(None));
    }

    #[test]
    fn helper_embedding_parameters_requires_an_object() {
        let fields = serde_json::from_str::<serde_json::Map<String, Value>>(
            r#"{"embedding_parameters":{"model":"m"}}"#,
        )
        .unwrap();
        assert!(embedding_parameters(&fields).is_ok());
        let invalid =
            serde_json::from_str::<serde_json::Map<String, Value>>(r#"{"embedding_parameters":1}"#)
                .unwrap();
        assert_eq!(
            embedding_parameters(&invalid).unwrap_err(),
            IDENTITY_MISSING
        );
    }

    #[test]
    fn helper_embedding_values_requires_a_nonempty_array() {
        assert_eq!(
            embedding_values(&serde_json::json!([1.0])).unwrap().len(),
            1
        );
        assert_eq!(
            embedding_values(&serde_json::json!([])).unwrap_err(),
            VALUES_NOT_ARRAY
        );
    }

    #[test]
    fn helper_finite_vector_converts_numbers_and_rejects_invalid_ones() {
        assert_eq!(finite_vector(&[serde_json::json!(1.5)]), Ok(vec![1.5_f32]));
        assert_eq!(
            finite_vector(&[serde_json::json!("x")]).unwrap_err(),
            INVALID_NUMBER
        );
    }

    #[test]
    fn helper_check_nonzero_rejects_only_all_zero_vectors() {
        assert_eq!(check_nonzero(&[0.0, -0.0]).unwrap_err(), ZERO_MAGNITUDE);
        assert_eq!(check_nonzero(&[0.0, 1.0]), Ok(()));
    }

    #[test]
    fn helper_embedding_vector_applies_the_value_checks_in_order() {
        assert_eq!(
            embedding_vector(&serde_json::json!([1.0, 2.0])),
            Ok(vec![1.0_f32, 2.0])
        );
    }

    #[test]
    fn valid_embedding_keeps_its_values_and_identity() {
        let request = parse_json(
            r#"{"query":"code","embedding":[1.0,2.5],"embedding_parameters":{"model":"m"}}"#,
            10,
        )
        .unwrap();
        assert_eq!(
            request.external_embedding,
            Some(ExternalEmbedding {
                vector: vec![1.0, 2.5],
                parameters: serde_json::json!({"model":"m"}),
            })
        );
    }
}
