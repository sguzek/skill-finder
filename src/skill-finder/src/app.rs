//! Request orchestration without process I/O or index mutation.

use crate::{config::Config, embed, errors, preprocess, protocol, search, settings, snapshot};
use serde_json::{Value, json};
use std::path::Path;

/// The single request selected according to the stdin terminal state.
pub enum Input<'a> {
    /// A redirected JSON request; command arguments are ignored.
    Json(&'a str),
    /// An interactive human command.
    Command(&'a [String]),
}

/// Complete process response, assembled before writing stdout.
pub struct Outcome {
    /// A JSON response or plain-text usage without its terminating newline.
    pub line: String,
    /// Zero for handled requests and help, one for unrecoverable startup failure.
    pub exit_code: i32,
}

/// Startup paths separated from positional query arguments.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartupArgs {
    /// Explicit configuration file, if one was selected.
    pub config: Option<std::path::PathBuf>,
    /// Explicit index file, if one was selected.
    pub index: Option<std::path::PathBuf>,
    /// Remaining human query arguments.
    pub request_args: Vec<String>,
}

/// Resolve startup settings, then handle one search request.
pub fn execute(binary: &Path, env_root: Option<&str>, input: Input<'_>) -> Outcome {
    if requests_help(&input) {
        return help_outcome();
    }
    let format_error = error_formatter(&input);
    let startup = match startup_for(&input) {
        Ok(startup) => startup,
        Err(error) => return format_error(&error, 2),
    };
    let config = settings::load(
        binary,
        env_root,
        startup.config.as_deref(),
        startup.index.as_deref(),
    )
    .and_then(|resolved| Config::from_settings(&resolved));
    match config {
        Ok(config) => execute_config(&config, request_input(input, &startup)),
        Err(error) => format_error(&error, 1),
    }
}

/// Return whether the input is a command that asks for help.
fn requests_help(input: &Input<'_>) -> bool {
    match input {
        Input::Command(args) => help_requested(args),
        Input::Json(_) => false,
    }
}

/// Startup selectors from command arguments; JSON input carries none.
fn startup_for(input: &Input<'_>) -> Result<StartupArgs, String> {
    match input {
        Input::Command(args) => startup_options(args.to_vec()),
        Input::Json(_) => Ok(StartupArgs::default()),
    }
}

/// The input for the request handler: the JSON text, or the command arguments left after startup selectors.
fn request_input<'a>(input: Input<'a>, startup: &'a StartupArgs) -> Input<'a> {
    match input {
        Input::Json(text) => Input::Json(text),
        Input::Command(_) => Input::Command(&startup.request_args),
    }
}

/// Return whether a help flag is present outside recognized option values.
pub fn help_requested(args: &[String]) -> bool {
    crate::help::requested(args)
}

/// Construct the application's standalone detailed usage response.
pub fn help_outcome() -> Outcome {
    Outcome {
        line: crate::help::render(None),
        exit_code: 0,
    }
}

/// Handle one request after startup configuration has been validated.
pub fn execute_config(config: &Config, input: Input<'_>) -> Outcome {
    execute_at(config, input, None)
}

/// Handle a request against an optional explicit index file.
pub fn execute_at(config: &Config, input: Input<'_>, index: Option<&Path>) -> Outcome {
    let command = matches!(input, Input::Command(_));
    let format_error = error_formatter(&input);
    let batch = match parse_input(config, input) {
        Ok(batch) => batch,
        Err(error) => return format_error(&error, 0),
    };
    let pretty = command && debug_requested(&batch);
    match search_request(config, batch, index, pretty) {
        Ok(line) => Outcome { line, exit_code: 0 },
        Err(error) => format_error(&error, 0),
    }
}

/// Choose a formatter before request parsing can return an error.
fn error_formatter(input: &Input<'_>) -> fn(&str, i32) -> Outcome {
    match input {
        Input::Command(args) if protocol::command_debug_output(args) => pretty_failure,
        _ => failure,
    }
}

/// Construct an error response with a deliberate process status.
pub fn failure(message: &str, exit_code: i32) -> Outcome {
    Outcome {
        line: protocol::error_response(message),
        exit_code,
    }
}

/// Construct the same error response with indented JSON for CLI debug output.
pub fn pretty_failure(message: &str, exit_code: i32) -> Outcome {
    Outcome {
        line: format!("{:#}", protocol::error_value(message)),
        exit_code,
    }
}

fn search_request(
    config: &Config,
    batch: protocol::RequestBatch,
    index: Option<&Path>,
    pretty: bool,
) -> Result<String, String> {
    let snapshot = load_snapshot(config, index)?;
    if snapshot.embedding_parameters != config.identity() {
        return Err(errors::identity_mismatch(&snapshot.index_path));
    }
    validate_agents(config, &batch, &snapshot)?;
    let response = search_response(config, batch, &snapshot)?;
    Ok(if pretty {
        format!("{response:#}")
    } else {
        response.to_string()
    })
}

fn parse_input(config: &Config, input: Input<'_>) -> Result<protocol::RequestBatch, String> {
    match input {
        Input::Json(text) => protocol::parse_json_batch(text, config.max_results_default),
        Input::Command(args) => protocol::parse_command_batch(args, config.max_results_default),
    }
}

fn load_snapshot(config: &Config, index: Option<&Path>) -> Result<snapshot::Snapshot, String> {
    match index.or(config.index_path.as_deref()) {
        Some(path) => snapshot::load_file(path),
        None => snapshot::load_default(&config.root),
    }
}

fn debug_requested(batch: &protocol::RequestBatch) -> bool {
    batch.requests.iter().any(|request| request.debug)
}

/// The request's own agent takes precedence over the invocation-wide selection.
fn effective_agent<'a>(config: &'a Config, request: &'a protocol::Request) -> Option<&'a str> {
    request.agent.as_deref().or(config.agent.as_deref())
}

/// Check all agent selections before activating the encoder.
fn validate_agents(
    config: &Config,
    batch: &protocol::RequestBatch,
    snapshot: &snapshot::Snapshot,
) -> Result<(), String> {
    for (index, request) in batch.requests.iter().enumerate() {
        if let Some(agent) = effective_agent(config, request) {
            search::check_agent(agent, &snapshot.records)
                .map_err(|error| request_error(batch.batch, index + 1, error))?;
        }
    }
    Ok(())
}

fn search_response(
    config: &Config,
    batch: protocol::RequestBatch,
    snapshot: &snapshot::Snapshot,
) -> Result<Value, String> {
    let debug = debug_requested(&batch);
    if snapshot.records.is_empty() && !debug {
        return Ok(json!({"results": []}));
    }
    let directory = snapshot
        .index_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut encoder = embed::create(directory)?;
    let mut response = if batch.batch {
        execute_batch(config, batch.requests, snapshot, &mut encoder)?
    } else {
        let request = batch.requests.into_iter().next().ok_or_else(|| {
            "The request contains no search entries. Add a query and try again.".to_owned()
        })?;
        execute_search(config, request, snapshot, &mut encoder)?
    };
    if debug {
        response["index-description"] = json!(snapshot.description);
    }
    Ok(response)
}

fn execute_search(
    config: &Config,
    request: protocol::Request,
    snapshot: &snapshot::Snapshot,
    encoder: &mut embed::LocalEmbedder,
) -> Result<Value, String> {
    let input = preprocess::normalize(&request.query);
    let results = rank_request(config, &request, snapshot, &input, encoder)?;
    let mut response =
        json!({"results": render_results(results, request.debug, snapshot, encoder)?});
    if request.debug {
        response["query"] = json!(request.query);
        response["query-tokens"] = json!(encoder.tokens(&input)?);
        response["tokenization"] = json!("local-model");
    }
    Ok(response)
}

/// Embed an individual query and apply its own scope and result limit.
fn rank_request(
    config: &Config,
    request: &protocol::Request,
    snapshot: &snapshot::Snapshot,
    input: &str,
    encoder: &mut embed::LocalEmbedder,
) -> Result<Vec<search::SearchResult>, String> {
    if snapshot.records.is_empty() {
        return Ok(Vec::new());
    }
    search::rank_query_selected(
        &request.query,
        &encoder.embed(input)?,
        &snapshot.records,
        request.top_n,
        config.root_only,
        effective_agent(config, request),
    )
}

fn execute_batch(
    config: &Config,
    requests: Vec<protocol::Request>,
    snapshot: &snapshot::Snapshot,
    encoder: &mut embed::LocalEmbedder,
) -> Result<Value, String> {
    let mut groups = Vec::with_capacity(requests.len());
    let mut diagnostics = Vec::new();
    for (index, request) in requests.into_iter().enumerate() {
        let position = index + 1;
        let input = preprocess::normalize(&request.query);
        let results = rank_request(config, &request, snapshot, &input, encoder)
            .map_err(|error| request_error(true, position, error))?;
        if request.debug {
            let tokens = encoder
                .tokens(&input)
                .map_err(|error| request_error(true, position, error))?;
            diagnostics.push(json!({
                "request_index": position,
                "query": request.query,
                "query-tokens": tokens,
                "tokenization": "local-model",
            }));
        }
        groups.push((request.query, results));
    }
    let debug = !diagnostics.is_empty();
    let results = render_results(search::merge_results(groups), debug, snapshot, encoder)?;
    let mut response = json!({"results": results});
    if debug {
        response["queries"] = json!(diagnostics);
    }
    Ok(response)
}

fn request_error(batch: bool, position: usize, error: String) -> String {
    if batch {
        format!("Batch entry {position}: {error}")
    } else {
        error
    }
}

fn render_results(
    results: Vec<search::SearchResult>,
    debug: bool,
    snapshot: &snapshot::Snapshot,
    encoder: &embed::LocalEmbedder,
) -> Result<Value, String> {
    if !debug {
        return serde_json::to_value(results).map_err(|_| {
            "The search results cannot be serialized. Check the published index and run: skill-finder build".into()
        });
    }
    results.into_iter().map(|result| {
        let record = snapshot
            .records
            .iter()
            .find(|record| record.file == result.file)
            .ok_or_else(|| {
                "A ranked skill could not be matched to its indexed record. Rebuild the index by running: skill-finder build".to_owned()
            })?;
        Ok(debug_result(&result, encoder.tokens(&record.embedding_text)?))
    }).collect::<Result<Vec<_>, _>>().map(Value::Array)
}

/// Extract startup selectors wherever they appear in the argument list.
pub fn startup_options(args: Vec<String>) -> Result<StartupArgs, String> {
    let mut options = StartupArgs::default();
    let mut args = args.into_iter().peekable();
    while let Some(arg) = args.next() {
        if arg == "--top-n" {
            push_top_n(&mut options, arg, &mut args);
            continue;
        }
        if let Some((name, inline)) = startup_option(&arg) {
            let value = selection_value(name, inline, &mut args)?;
            apply_selection(&mut options, name, value)?;
        } else {
            options.request_args.push(arg);
        }
    }
    Ok(options)
}

/// Keep --top-n and the argument after it with the request arguments.
fn push_top_n(
    options: &mut StartupArgs,
    arg: String,
    args: &mut std::iter::Peekable<std::vec::IntoIter<String>>,
) {
    options.request_args.push(arg);
    if let Some(value) = args.next() {
        options.request_args.push(value);
    }
}

/// The value of a path selector: its inline value, or the next argument that is not a selector.
fn selection_value(
    name: &str,
    inline: Option<&str>,
    args: &mut std::iter::Peekable<std::vec::IntoIter<String>>,
) -> Result<String, String> {
    let value = match inline {
        Some(value) => value.to_owned(),
        None => match args.next_if(|value| !value.starts_with("--")) {
            Some(value) => value,
            None => return Err(required_path(name)),
        },
    };
    if value.trim().is_empty() {
        return Err(required_path(name));
    }
    Ok(value)
}

/// Resolve a path selector and store it in its slot, rejecting a conflicting second value.
fn apply_selection(options: &mut StartupArgs, name: &str, value: String) -> Result<(), String> {
    let path = std::path::absolute(value).map_err(|_| {
        format!("The {name} path cannot be resolved. Check the current directory and supply an accessible file path.")
    })?;
    let slot = if name == "--config" {
        &mut options.config
    } else {
        &mut options.index
    };
    set_selection(slot, path, name)
}

fn startup_option(arg: &str) -> Option<(&'static str, Option<&str>)> {
    let (name, value) = arg
        .split_once('=')
        .map_or((arg, None), |(n, v)| (n, Some(v)));
    if !name.starts_with("--") || name.len() <= 2 {
        return None;
    }
    ["--config", "--index-path"]
        .into_iter()
        .find(|option| option.starts_with(name))
        .map(|option| (option, value))
}

fn required_path(option: &str) -> String {
    format!(
        "The {option} option requires a nonempty path. Supply a path after the option or as {option}=PATH."
    )
}

fn set_selection(
    slot: &mut Option<std::path::PathBuf>,
    path: std::path::PathBuf,
    option: &str,
) -> Result<(), String> {
    if let Some(existing) = slot {
        if existing != &path {
            let kind = if option == "--config" {
                "configuration file"
            } else {
                "index file"
            };
            return Err(format!(
                "Conflicting {kind} selections were supplied. Choose one {option} path."
            ));
        }
        return Ok(());
    }
    *slot = Some(path);
    Ok(())
}

fn debug_result(result: &search::SearchResult, tokens: Vec<String>) -> serde_json::Value {
    let mut value = serde_json::json!({
        "name": result.name,
        "description": result.description,
        "file": result.file,
        "score": result.score,
        "tokens": tokens,
    });
    if let Some(agent) = &result.agent {
        value["agent"] = serde_json::json!(agent);
    }
    value
}
