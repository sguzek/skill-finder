//! Request orchestration without process I/O or index mutation.

use crate::i18n::{msg, t};
use crate::{config::Config, embed, errors, preprocess, protocol, search, settings, snapshot};
use serde::Serialize;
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

#[derive(Default, Serialize)]
struct SearchResponse {
    #[serde(rename = "index-description", skip_serializing_if = "Option::is_none")]
    index_description: Option<Option<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    queries: Vec<QueryDiagnostic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    query: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    query_embedding_vector: Option<Vec<f32>>,
    results: Vec<ResultRecord>,
}

#[derive(Serialize)]
struct QueryDiagnostic {
    request_index: usize,
    query: String,
    query_embedding_vector: Vec<f32>,
}

#[derive(Serialize)]
struct ResultRecord {
    // Direct serialization preserves the field order of SearchResult.
    #[serde(flatten)]
    skill: search::SearchResult,
    #[serde(skip_serializing_if = "Option::is_none")]
    skill_embedding_vector: Option<Vec<f32>>,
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
    let json = if pretty {
        serde_json::to_string_pretty(&response)
    } else {
        serde_json::to_string(&response)
    };
    json.map_err(|_| t!(msg::APP_RESULTS_NOT_SERIALIZABLE))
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
            search::check_agent(agent, &snapshot.records, &config.known_agents)
                .map_err(|error| request_error(batch.batch, index + 1, error))?;
        }
    }
    Ok(())
}

fn search_response(
    config: &Config,
    batch: protocol::RequestBatch,
    snapshot: &snapshot::Snapshot,
) -> Result<SearchResponse, String> {
    let debug = debug_requested(&batch);
    if snapshot.records.is_empty() && !debug {
        return Ok(SearchResponse::default());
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
        let request = batch
            .requests
            .into_iter()
            .next()
            .ok_or_else(|| t!(msg::APP_NO_SEARCH_ENTRIES))?;
        execute_search(config, request, snapshot, &mut encoder)?
    };
    if debug {
        response.index_description = Some(snapshot.description.clone());
    }
    Ok(response)
}

fn execute_search(
    config: &Config,
    request: protocol::Request,
    snapshot: &snapshot::Snapshot,
    encoder: &mut embed::LocalEmbedder,
) -> Result<SearchResponse, String> {
    let vector = embed_request(&request, snapshot, encoder)?;
    let results = rank_vector(config, &request, snapshot, vector.as_deref())?;
    let mut response = SearchResponse {
        results: render_results(results, request.debug, snapshot)?,
        ..SearchResponse::default()
    };
    if request.debug {
        response.query = Some(request.query);
        response.query_embedding_vector = vector;
    }
    Ok(response)
}

/// Embed a query once when ranking records or emitting debug diagnostics.
fn embed_request(
    request: &protocol::Request,
    snapshot: &snapshot::Snapshot,
    encoder: &mut embed::LocalEmbedder,
) -> Result<Option<Vec<f32>>, String> {
    if snapshot.records.is_empty() && !request.debug {
        return Ok(None);
    }
    let input = preprocess::normalize(&request.query);
    encoder.embed(&input).map(Some)
}

/// Rank visible records using an already-computed query embedding.
fn rank_vector(
    config: &Config,
    request: &protocol::Request,
    snapshot: &snapshot::Snapshot,
    vector: Option<&[f32]>,
) -> Result<Vec<search::SearchResult>, String> {
    let Some(vector) = vector.filter(|_| !snapshot.records.is_empty()) else {
        return Ok(Vec::new());
    };
    search::rank_query_selected(
        &request.query,
        vector,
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
) -> Result<SearchResponse, String> {
    let mut groups = Vec::with_capacity(requests.len());
    let mut diagnostics = Vec::new();
    for (index, request) in requests.into_iter().enumerate() {
        let (query, results) = run_batch_entry(
            config,
            index + 1,
            request,
            snapshot,
            encoder,
            &mut diagnostics,
        )?;
        groups.push((query, results));
    }
    let debug = !diagnostics.is_empty();
    let results = render_results(search::merge_results(groups), debug, snapshot)?;
    Ok(SearchResponse {
        queries: diagnostics,
        results,
        ..SearchResponse::default()
    })
}

/// Execute one batch entry, recording vector diagnostics when debug is enabled.
fn run_batch_entry(
    config: &Config,
    position: usize,
    request: protocol::Request,
    snapshot: &snapshot::Snapshot,
    encoder: &mut embed::LocalEmbedder,
    diagnostics: &mut Vec<QueryDiagnostic>,
) -> Result<(String, Vec<search::SearchResult>), String> {
    let vector = embed_request(&request, snapshot, encoder)
        .map_err(|error| request_error(true, position, error))?;
    let results = rank_vector(config, &request, snapshot, vector.as_deref())
        .map_err(|error| request_error(true, position, error))?;
    if let Some(query_embedding_vector) = vector.filter(|_| request.debug) {
        diagnostics.push(QueryDiagnostic {
            request_index: position,
            query: request.query.clone(),
            query_embedding_vector,
        });
    }
    Ok((request.query, results))
}

fn request_error(batch: bool, position: usize, error: String) -> String {
    if batch {
        t!(
            msg::APP_BATCH_ENTRY_ERROR,
            position = position,
            error = error
        )
    } else {
        error
    }
}

fn render_results(
    results: Vec<search::SearchResult>,
    debug: bool,
    snapshot: &snapshot::Snapshot,
) -> Result<Vec<ResultRecord>, String> {
    results
        .into_iter()
        .map(|skill| {
            let skill_embedding_vector = debug
                .then(|| result_embedding(&skill, snapshot))
                .transpose()?;
            Ok(ResultRecord {
                skill,
                skill_embedding_vector,
            })
        })
        .collect()
}

fn result_embedding(
    result: &search::SearchResult,
    snapshot: &snapshot::Snapshot,
) -> Result<Vec<f32>, String> {
    snapshot
        .records
        .iter()
        .find(|record| record.file == result.file)
        .map(|record| record.embedding.clone())
        .ok_or_else(|| t!(msg::APP_RANKED_SKILL_UNMATCHED))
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
    let path = std::path::absolute(value).map_err(|_| t!(msg::APP_PATH_UNRESOLVED, name = name))?;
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
    t!(msg::APP_PATH_REQUIRED, option = option)
}

fn set_selection(
    slot: &mut Option<std::path::PathBuf>,
    path: std::path::PathBuf,
    option: &str,
) -> Result<(), String> {
    if let Some(existing) = slot {
        if existing != &path {
            return Err(if option == "--config" {
                t!(msg::APP_CONFIG_CONFLICT, option = option)
            } else {
                t!(msg::APP_INDEX_CONFLICT, option = option)
            });
        }
        return Ok(());
    }
    *slot = Some(path);
    Ok(())
}
