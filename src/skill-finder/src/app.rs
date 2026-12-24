//! Request orchestration without process I/O or index mutation.
//!
//! This module runs one search from start to end: parse the request, load the published
//! index, check that the index fits the configured model, embed the query, rank the skills
//! and build the JSON answer. It is the glue between `protocol` (input), `snapshot` and
//! `search` (data) and `embed` (the model).
//!
//! It only receives parsed input and returns an `Outcome` (text plus an exit code). The
//! binary in `main.rs` does the reading and printing. That keeps this code easy to test.
//! It must also never write to the index. Search is read-only.
//!
//! Errors are `String` values that are shown to the user as they are. A handled problem, such
//! as a bad query, gives exit code 0 and a JSON `error` field, because the caller is a
//! program that reads the JSON. Only a failure to start (bad settings) uses a non-zero code.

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

/// The JSON answer to a search. Only `results` is always present.
///
/// The other fields appear only in debug output. Fields that are skipped when empty keep the
/// normal answer small and stable for programs that read it.
#[derive(Default, Serialize)]
struct SearchResponse {
    // The outer `Option` means "show the field at all". The inner one is the description,
    // which can itself be absent in the index and is then shown as `null`.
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

/// Debug detail for one query of a batch: its position, text and embedding vector.
#[derive(Serialize)]
struct QueryDiagnostic {
    request_index: usize,
    query: String,
    query_embedding_vector: Vec<f32>,
}

/// One ranked skill, plus its stored vector when debug output is on.
#[derive(Serialize)]
struct ResultRecord {
    // `flatten` puts the skill's own fields at the top level of this object. Direct
    // serialization preserves the field order of SearchResult.
    #[serde(flatten)]
    skill: search::SearchResult,
    #[serde(skip_serializing_if = "Option::is_none")]
    index_name: Option<String>,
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
///
/// Errors before the settings are known use exit code 2 (bad arguments) or 1 (bad settings).
/// Once a request reaches the handler, errors use exit code 0 (see `execute_at`).
pub fn execute(binary: &Path, env_root: Option<&str>, input: Input<'_>) -> Outcome {
    if requests_help(&input) {
        return help_outcome();
    }
    let format_error = error_formatter(&input);
    let startup = match startup_for(&input) {
        Ok(startup) => startup,
        Err(error) => return format_error(&error, 2),
    };
    let config = settings::load_with(
        binary,
        env_root,
        startup.config.as_deref(),
        startup.index.as_deref(),
        settings::Warnings::Silent,
    )
    .and_then(|resolved| Config::from_settings(&resolved));
    match config {
        Ok(config) => execute_config(&config, request_input(input, &startup)),
        Err(error) => format_error(&error, 1),
    }
}

/// Return whether the input is a command that asks for help.
///
/// Text inside a JSON request is plain data, so a `--help` string there is ignored.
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

/// The input for the request handler: the JSON text, or the command arguments left after
/// startup selectors.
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
///
/// Every failure here becomes a JSON `error` answer with exit code 0. The caller is usually an
/// agent that parses the JSON, and it must be able to read the reason. A non-zero code would
/// make many callers drop the output.
pub fn execute_at(config: &Config, input: Input<'_>, index: Option<&Path>) -> Outcome {
    execute_selected(config, input, index, &[])
}
/// Validate every selected snapshot before computing global rankings.
pub fn execute_selected(
    config: &Config,
    input: Input<'_>,
    index: Option<&Path>,
    targets: &[crate::settings::Target],
) -> Outcome {
    let command = matches!(input, Input::Command(_));
    let format_error = error_formatter(&input);
    let batch = match parse_input(config, input) {
        Ok(batch) => batch,
        Err(error) => return format_error(&error, 0),
    };
    let pretty = command && debug_requested(&batch);
    let answer = if targets.len() > 1 {
        multi::run(config, batch, targets, pretty)
    } else {
        search_request(config, batch, index, pretty)
    };
    match answer {
        Ok(line) => Outcome { line, exit_code: 0 },
        Err(error) => format_error(&error, 0),
    }
}

/// Choose a formatter before request parsing can return an error.
///
/// The choice must come first, because the very error that we want to print may come from
/// parsing. It returns a plain function pointer, so the two formatters can be swapped.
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

/// Runs the checks and the search for one parsed request and returns the JSON text.
///
/// The order is deliberate. The cheap checks come first (index loads, the index matches the
/// configured model, the agent names are known). The costly model load only happens after
/// they pass.
fn search_request(
    config: &Config,
    batch: protocol::RequestBatch,
    index: Option<&Path>,
    pretty: bool,
) -> Result<String, String> {
    let snapshot = load_snapshot(config, index)?;
    // Vectors made by two different models are not comparable. A mismatch would give a
    // ranking that looks valid but is wrong, so it is a hard error with a rebuild remedy.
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

/// Turns the raw input into a validated batch. Both input forms give the same type.
fn parse_input(config: &Config, input: Input<'_>) -> Result<protocol::RequestBatch, String> {
    match input {
        Input::Json(text) => protocol::parse_json_batch(text, config.max_results_default),
        Input::Command(args) => protocol::parse_command_batch(args, config.max_results_default),
    }
}

/// Loads the published index. An explicit file wins over the configured file, which wins over
/// the default location under the skills root.
fn load_snapshot(config: &Config, index: Option<&Path>) -> Result<snapshot::Snapshot, String> {
    match index.or(config.index_path.as_deref()) {
        Some(path) => snapshot::load_file(path),
        None => snapshot::load_default(&config.root),
    }
}

/// Whether any request in the batch asks for debug output. One such request is enough to
/// turn on the extra fields and the indented layout for the whole answer.
fn debug_requested(batch: &protocol::RequestBatch) -> bool {
    batch.requests.iter().any(|request| request.debug)
}

/// The request's own agent takes precedence over the invocation-wide selection.
fn effective_agent<'a>(config: &'a Config, request: &'a protocol::Request) -> Option<&'a str> {
    request.agent.as_deref().or(config.agent.as_deref())
}

/// Check all agent selections before loading the embedding model.
///
/// Loading the model is slow. A typo in an agent name should fail fast and cheaply, and it
/// should name the bad batch entry.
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

/// Builds the answer for a whole batch or a single request.
fn search_response(
    config: &Config,
    batch: protocol::RequestBatch,
    snapshot: &snapshot::Snapshot,
) -> Result<SearchResponse, String> {
    let debug = debug_requested(&batch);
    // An empty index has no records to rank, so skip the slow model load. Debug output is the
    // exception, because it must still show the query vector.
    if snapshot.records.is_empty() && !debug {
        return Ok(SearchResponse::default());
    }
    let mut encoder = embed::create(&config.models_folder)?;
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

/// Searches for one request and builds its answer.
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

/// Runs every request of a batch and merges all results into one list.
///
/// One failing entry stops the whole batch. A partial answer could be mistaken for a full one.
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

/// Adds the one-based entry number to an error, but only for a batch. A single request is
/// the only entry, so it needs no position.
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

/// Wraps each ranked skill for output. Only debug output adds the stored skill vector.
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
                index_name: None,
                skill,
                skill_embedding_vector,
            })
        })
        .collect()
}

/// Finds the stored vector of a ranked skill by its file. A miss means the ranking and the
/// index disagree, which is an internal fault and is reported as an error.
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
///
/// The selectors `--config` and `--index-path` decide which settings and index to load, so
/// they must be read before the request is parsed. All other words, including `--top-n` and
/// its value, are kept in order for the request parser.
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
///
/// The value is taken blindly so that a value such as a path is not read as a selector.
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

/// Recognizes `--config` or `--index-path`, including a unique prefix and an `=value` part.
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

/// Stores a selected path. Giving the same path twice is fine. Two different paths for one
/// selector are an error, because the program cannot know which one the user meant.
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

mod multi;
