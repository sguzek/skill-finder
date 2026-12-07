//! Parses finder requests and formats protocol error responses.
//!
//! The finder is called by two kinds of caller: a program (an agent) that sends a JSON request
//! on standard input, and a person who types the query on the command line. This module turns
//! both forms into the same `Request` or `RequestBatch`, so the search code does not care
//! where a request came from.
//!
//! It checks the input and nothing more. It does not read the index, load the model or search.
//! Every failure is a `String` that is ready to show to the user, built in `errors` or the
//! language catalogue. A plain `String` is used because the message is the only thing the
//! caller needs. The caller puts it in the JSON `error` field.
//!
//! Rule: a request is rejected for a clear reason, never guessed. An unknown tool name, an
//! out-of-range `top_n` or a wrong field type is an error and is never silently fixed.

use serde_json::Value;

use crate::i18n::{msg, t};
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

/// Parses one JSON search request, applying `default` when `top_n` is omitted.
///
/// `default` comes from the configuration, so this module does not hard-code a limit.
pub fn parse_json(input: &str, default: usize) -> Result<Request, String> {
    let request: Value =
        serde_json::from_str(input).map_err(|error| errors::invalid_json(&error.to_string()))?;
    let Some(fields) = request.as_object() else {
        return Err(errors::invalid_top_level());
    };
    parse_object(fields, default)
}

/// Parses one JSON object or a nonempty array of independent search requests.
///
/// The `batch` flag records which form the caller used, even for an array of one entry. The
/// reply has a different shape for a batch, so the caller must be able to tell the two apart.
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
        return Err(errors::empty_batch());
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

/// Checks every field of one JSON request object and builds the `Request`.
///
/// Unknown extra fields are ignored. The checks are in a fixed order, so the same bad request
/// always gives the same first error.
fn parse_object(
    fields: &serde_json::Map<String, Value>,
    default: usize,
) -> Result<Request, String> {
    let query = required_query(fields)?;
    validate_query(query)?;
    validate_tool(fields.get("tool"))?;
    let top_n = parse_top_n(fields.get("top_n"), default)?;
    let debug = parse_json_debug(fields.get("debug"))?;
    let agent = parse_agent(fields.get("agent"))?;

    Ok(Request {
        query: query.to_owned(),
        top_n,
        debug,
        agent,
    })
}

/// Reads the required `query` field, which must be a string.
fn required_query(fields: &serde_json::Map<String, Value>) -> Result<&str, String> {
    let Some(query) = fields.get("query") else {
        return Err(errors::missing_query());
    };
    let Some(query) = query.as_str() else {
        return Err(t!(msg::PROTOCOL_QUERY_NOT_STRING));
    };
    Ok(query)
}

/// Reads the optional `agent` field. A missing field or `null` means "no agent chosen".
///
/// Only the shape is checked here. Whether the agent exists is checked later against the
/// index, which this module never reads.
fn parse_agent(value: Option<&Value>) -> Result<Option<String>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(name)) => Ok(Some(name.clone())),
        Some(_) => Err(t!(msg::PROTOCOL_AGENT_NOT_STRING)),
    }
}

/// Parses an optional `search` command followed by a query and optional result limit.
pub fn parse_command(args: &[String], default: usize) -> Result<Request, String> {
    let batch = parse_command_batch(args, default)?;
    if batch.requests.len() > 1 {
        return Err(t!(msg::PROTOCOL_MULTIPLE_QUERIES));
    }
    batch
        .requests
        .into_iter()
        .next()
        .ok_or_else(errors::no_command_query)
}

/// Parses command arguments as one or more independent literal query strings.
pub fn parse_command_batch(args: &[String], default: usize) -> Result<RequestBatch, String> {
    let (queries, top_n, debug) = parse_command_arguments(command_arguments(args), default)?;
    if queries.is_empty() {
        return Err(errors::no_command_query());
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
///
/// Only one word is dropped. A second `search` is a real query about searching.
fn command_arguments(args: &[String]) -> &[String] {
    if args.first().is_some_and(|arg| arg == "search") {
        &args[1..]
    } else {
        args
    }
}

/// Tells whether an error for these arguments must be printed as indented JSON.
///
/// A bad request can fail before the parser reaches `--debug`, but the error must still use
/// the layout that the user asked for. So this scans the raw words on its own. A word right
/// after `--top-n` is that option's value, so it is skipped even if it looks like `--debug`.
/// Exactly one `--debug` selects indented output. A repeated flag is an error of its own.
pub(crate) fn command_debug_output(args: &[String]) -> bool {
    let mut words = args.iter();
    let mut debug_flags = 0;
    while let Some(word) = words.next() {
        match word.as_str() {
            "--top-n" => {
                words.next();
            }
            "--debug" => debug_flags += 1,
            _ => {}
        }
    }
    debug_flags == 1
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
        agent: None,
    })
}

/// Checks a command query; batch errors name the one-based entry.
fn check_command_query(query: &str, index: usize, batch: bool) -> Result<(), String> {
    validate_query(query).map_err(|error| {
        if batch {
            t!(
                msg::PROTOCOL_BATCH_ENTRY_ERROR,
                position = index + 1,
                error = error
            )
        } else {
            error
        }
    })
}

/// Parses one entry of a JSON batch: a bare query string or a full request object.
///
/// A bare string takes the defaults. Any error names the one-based position of the entry, so
/// the caller can find the bad entry in a long batch.
fn parse_batch_entry(entry: &Value, position: usize, default: usize) -> Result<Request, String> {
    let result = match entry {
        Value::String(query) => validate_query(query).map(|()| Request {
            query: query.clone(),
            top_n: default,
            debug: false,
            agent: None,
        }),
        Value::Object(fields) => parse_object(fields, default),
        _ => return Err(errors::invalid_batch_entry(position)),
    };
    result.map_err(|error| {
        t!(
            msg::PROTOCOL_BATCH_ENTRY_ERROR,
            position = position,
            error = error
        )
    })
}

/// Serializes a one-field JSON error response without appending a newline.
pub fn error_response(message: &str) -> String {
    error_value(message).to_string()
}

/// The shared JSON shape for a search error: an object with one `error` field.
///
/// It is returned as a value, not text, so the caller can print it compact or indented.
pub(crate) fn error_value(message: &str) -> Value {
    serde_json::json!({ "error": message })
}

/// A query must hold at least one letter or digit after normalization.
///
/// Text such as `"  !!! "` has nothing to embed and would give a meaningless ranking, so it is
/// refused. The query itself is kept exactly as sent. Only this check uses the normalized form.
fn validate_query(query: &str) -> Result<(), String> {
    let normalized = preprocess::normalize(query);
    if normalized.chars().any(char::is_alphanumeric) {
        Ok(())
    } else {
        Err(errors::empty_query())
    }
}

/// The optional `tool` field may only name `skill_search`, the one tool this program offers.
///
/// A different name means the caller expects a feature that does not exist, so it is an error
/// and is not ignored.
fn validate_tool(tool: Option<&Value>) -> Result<(), String> {
    let Some(tool) = tool else {
        return Ok(());
    };
    if tool.as_str() == Some("skill_search") {
        return Ok(());
    }
    let value = tool
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| tool.to_string());
    Err(errors::unknown_tool(&value))
}

/// Reads the result limit. An absent value gives `default`.
///
/// The limit must be a whole number from 1 to 100. This keeps one request from asking for an
/// unbounded answer. Text such as `"5"` or a decimal such as `5.5` is an error.
fn parse_top_n(value: Option<&Value>, default: usize) -> Result<usize, String> {
    let Some(value) = value else {
        return Ok(default);
    };
    let Some(count) = value.as_u64().filter(|count| (1..=100).contains(count)) else {
        return Err(errors::top_n(value, default));
    };
    Ok(count as usize)
}

/// Reads the optional `debug` field. It must be a real boolean, not the text `"true"`.
fn parse_json_debug(value: Option<&Value>) -> Result<bool, String> {
    let Some(value) = value else {
        return Ok(false);
    };
    value
        .as_bool()
        .ok_or_else(|| t!(msg::PROTOCOL_DEBUG_NOT_BOOLEAN))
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

/// Reads the text after `--top-n` with the same rules as the JSON `top_n` field.
///
/// The word is first read as JSON, so `5` becomes a number. Anything else stays text and is
/// rejected by `parse_top_n`. This way both entry forms give one set of rules and one error.
fn parse_command_top_n(value: Option<&str>, default: usize) -> Result<usize, String> {
    let parsed = value
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .unwrap_or_else(|| value.map_or(Value::Null, |raw| Value::String(raw.to_owned())));
    parse_top_n(Some(&parsed), default)
}

/// The error for a dash-prefixed word that is not a known search option.
fn unknown_argument(argument: &str) -> String {
    t!(msg::PROTOCOL_UNKNOWN_ARGUMENT, argument = argument)
}

/// The error for `--debug` given more than once.
fn duplicate_debug_error() -> String {
    t!(msg::PROTOCOL_DUPLICATE_DEBUG)
}

#[cfg(test)]
mod refactor_tests {
    use super::*;

    fn words(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    fn json_error(input: &str) -> String {
        parse_json(input, 10).unwrap_err()
    }

    #[test]
    fn a_flag_looking_top_n_value_does_not_request_indented_errors() {
        assert!(!command_debug_output(&words(&[
            "alpha", "--top-n", "--debug"
        ])));
        assert!(command_debug_output(&words(&[
            "alpha", "--top-n", "2", "--debug"
        ])));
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
        assert_eq!(error, errors::no_command_query());
    }

    #[test]
    fn no_command_words_report_missing_command_query() {
        let error = parse_command_batch(&[], 10).unwrap_err();
        assert_eq!(error, errors::no_command_query());
    }

    #[test]
    fn invalid_single_command_query_has_no_batch_prefix() {
        let error = parse_command_batch(&words(&["!!!"]), 10).unwrap_err();
        assert_eq!(error, errors::empty_query());
    }

    #[test]
    fn invalid_second_command_query_is_named_as_batch_entry_two() {
        let error = parse_command_batch(&words(&["code", "!!!"]), 10).unwrap_err();
        assert_eq!(error, format!("Batch entry 2: {}", errors::empty_query()));
    }

    #[test]
    fn first_invalid_command_query_is_reported_before_later_ones() {
        let error = parse_command_batch(&words(&["!!!", "$$$"]), 10).unwrap_err();
        assert_eq!(error, format!("Batch entry 1: {}", errors::empty_query()));
    }

    #[test]
    fn json_request_without_query_reports_missing_query() {
        assert_eq!(json_error(r#"{"top_n":3}"#), errors::missing_query());
    }

    #[test]
    fn search_is_the_only_supported_tool() {
        let message = "The tool \"skill_prepare_query\" is not supported. This finder supports \"skill_search\". Use that value, or leave the \"tool\" field out.";
        assert_eq!(
            json_error(r#"{"query":"code","tool":"skill_prepare_query"}"#),
            message
        );
        assert_eq!(
            parse_json_batch(
                r#"["test",{"query":"code","tool":"skill_prepare_query"}]"#,
                5
            )
            .unwrap_err(),
            format!("Batch entry 2: {message}")
        );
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
        assert_eq!(json_error(r#"{"query":"!!!"}"#), errors::empty_query());
    }

    #[test]
    fn json_query_is_checked_before_the_tool_field() {
        assert_eq!(
            json_error(r#"{"query":"!!!","tool":"other"}"#),
            errors::empty_query()
        );
    }

    #[test]
    fn helper_required_query_checks_presence_then_text() {
        let fields =
            serde_json::from_str::<serde_json::Map<String, Value>>(r#"{"query":"code"}"#).unwrap();
        assert_eq!(required_query(&fields), Ok("code"));
        let missing = serde_json::Map::new();
        assert_eq!(
            required_query(&missing).unwrap_err(),
            errors::missing_query()
        );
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
            format!("Batch entry 2: {}", errors::empty_query())
        );
        assert_eq!(
            check_command_query("!!!", 0, false).unwrap_err(),
            errors::empty_query()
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
}
