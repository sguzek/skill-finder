//! Request orchestration without process I/O or index mutation.

use crate::{config::Config, embed, preprocess, protocol, search, snapshot};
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
    /// A compact JSON response or plain-text usage without its terminating newline.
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
    if let Input::Command(args) = &input
        && help_requested(args)
    {
        return help_outcome();
    }
    let startup = match input {
        Input::Command(args) => match startup_options(args.to_vec()) {
            Ok(options) => options,
            Err(error) => return failure(&error, 2),
        },
        Input::Json(_) => StartupArgs::default(),
    };
    let config = match Config::load_selected(binary, env_root, startup.config.as_deref()) {
        Ok(config) => config,
        Err(error) => return failure(&error, 1),
    };
    match input {
        Input::Json(text) => execute_at(&config, Input::Json(text), startup.index.as_deref()),
        Input::Command(_) => execute_at(
            &config,
            Input::Command(&startup.request_args),
            startup.index.as_deref(),
        ),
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
    match search_request(config, input, index) {
        Ok(line) => Outcome { line, exit_code: 0 },
        Err(error) => failure(&error, 0),
    }
}

/// Construct an error response with a deliberate process status.
pub fn failure(message: &str, exit_code: i32) -> Outcome {
    Outcome {
        line: protocol::error_response(message),
        exit_code,
    }
}

fn search_request(
    config: &Config,
    input: Input<'_>,
    index: Option<&Path>,
) -> Result<String, String> {
    let batch = match input {
        Input::Json(text) => protocol::parse_json_batch(text, config.max_results_default),
        Input::Command(args) => protocol::parse_command_batch(args, config.max_results_default),
    }?;
    let snapshot = match index.or(config.index_path.as_deref()) {
        Some(path) => snapshot::load_file(path)?,
        None => snapshot::load_default(&config.installation_root, &config.root)?,
    };
    validate_agents(config, &batch.requests, &snapshot)?;
    let description = snapshot.description.clone();
    let include_description = if batch.batch {
        batch.requests.iter().any(|request| request.debug)
    } else {
        batch.requests.first().is_some_and(|request| request.debug)
    };
    if batch.batch {
        return execute_batch(config, batch.requests, snapshot)
            .and_then(|line| add_index_description(line, include_description, description));
    }
    let request = batch.requests.into_iter().next().ok_or_else(|| {
        "The request contains no search entries. Add a query and try again.".to_owned()
    })?;
    if request.prepare
        || request.external_embedding.is_some()
        || config.embedding.provider == "external"
    {
        return crate::session::execute(config, request, snapshot)
            .and_then(|line| add_index_description(line, include_description, description));
    }
    if snapshot.embedding_parameters["provider"] == "cli" {
        return Err("The selected index uses a CLI embedding adapter. Call skill_prepare_query, encode its input with that encoder in your host session, then call skill_search with embedding and embedding_parameters.".into());
    }
    let selected = config.for_snapshot(&snapshot)?;
    execute_search(&selected, request, snapshot)
        .and_then(|line| add_index_description(line, include_description, description))
}

fn add_index_description(
    line: String,
    enabled: bool,
    description: Option<String>,
) -> Result<String, String> {
    if !enabled {
        return Ok(line);
    }
    let mut response =
        serde_json::from_str::<serde_json::Value>(&line).map_err(|_| debug_description_error())?;
    let object = response
        .as_object_mut()
        .ok_or_else(debug_description_error)?;
    if object.contains_key("error") {
        return Ok(line);
    }
    object.insert(
        "index-description".into(),
        description.map_or(serde_json::Value::Null, serde_json::Value::String),
    );
    serde_json::to_string(&response).map_err(|_| debug_description_error())
}

fn debug_description_error() -> String {
    "The debug response could not be serialized with the selected index description. Rebuild the selected index with skill-finder build, then retry.".into()
}

struct DebugMetadata {
    query: String,
    query_tokens: Vec<String>,
    tokenization: &'static str,
}

/// The request's own agent, else the invocation-wide one.
pub(crate) fn effective_agent<'a>(
    config: &'a Config,
    request: &'a protocol::Request,
) -> Option<&'a str> {
    request.agent.as_deref().or(config.agent.as_deref())
}

fn validate_agents(
    config: &Config,
    requests: &[protocol::Request],
    snapshot: &snapshot::Snapshot,
) -> Result<(), String> {
    for request in requests {
        if let Some(agent) = effective_agent(config, request) {
            search::check_agent(agent, &snapshot.records)?;
        }
    }
    Ok(())
}

fn execute_search(
    config: &Config,
    request: protocol::Request,
    snapshot: snapshot::Snapshot,
) -> Result<String, String> {
    if snapshot.records.is_empty() && !request.debug {
        return success_response(serde_json::json!([]), None);
    }
    let mut embedder = embed::create(&config.installation_root, &config.embedding)?;
    let normalized_query = config
        .embedding
        .query_input(&preprocess::normalize(&request.query));
    let query_tokens = if request.debug {
        Some(embedder.tokens(&normalized_query)?)
    } else {
        None
    };
    let results = if snapshot.records.is_empty() {
        Vec::new()
    } else {
        let vector = embedder.embed(&normalized_query)?;
        search::rank_query_selected(
            &request.query,
            &vector,
            &snapshot.records,
            request.top_n,
            config.root_only,
            effective_agent(config, &request),
        )?
    };
    let results = if request.debug {
        serde_json::Value::Array(enrich_results(results, &snapshot.records, &*embedder)?)
    } else {
        serde_json::to_value(results).map_err(|_| {
            "The search results cannot be serialized. Check the published index and run: skill-finder build".to_owned()
        })?
    };
    let debug = query_tokens.map(|query_tokens| DebugMetadata {
        query: request.query,
        query_tokens,
        tokenization: embedder.tokenization(),
    });
    success_response(results, debug)
}

#[derive(serde::Serialize)]
struct BatchDebug {
    request_index: usize,
    query: String,
    #[serde(rename = "query-tokens")]
    query_tokens: Vec<String>,
    tokenization: &'static str,
}

fn execute_batch(
    config: &Config,
    requests: Vec<protocol::Request>,
    snapshot: snapshot::Snapshot,
) -> Result<String, String> {
    validate_batch_requests(config, &requests, &snapshot)?;
    let needs_auto = requests
        .iter()
        .any(|request| request.external_embedding.is_none());
    let first_auto = requests
        .iter()
        .position(|request| request.external_embedding.is_none());
    let needs_tokenizer = requests.iter().any(|request| request.debug);
    let auto = if needs_auto
        && config.embedding.provider != "external"
        && (!snapshot.records.is_empty() || needs_tokenizer)
    {
        let selected = config
            .for_snapshot(&snapshot)
            .map_err(|error| batch_error(first_auto.unwrap_or_default() + 1, &error))?;
        Some(
            embed::create(&selected.installation_root, &selected.embedding)
                .map_err(|error| batch_error(first_auto.unwrap_or_default() + 1, &error))?,
        )
    } else {
        None
    };
    execute_batch_entries(config, requests, snapshot, auto)
}

fn validate_batch_requests(
    config: &Config,
    requests: &[protocol::Request],
    snapshot: &snapshot::Snapshot,
) -> Result<(), String> {
    for (position, request) in requests.iter().enumerate() {
        validate_batch_entry(config, request, position + 1, snapshot)?;
    }
    Ok(())
}

fn validate_batch_entry(
    config: &Config,
    request: &protocol::Request,
    position: usize,
    snapshot: &snapshot::Snapshot,
) -> Result<(), String> {
    if request.prepare {
        return Err(batch_error(
            position,
            "skill_prepare_query is not supported in a search batch. Prepare this query with a separate request, then include its embedding and embedding_parameters in a batch search entry.",
        ));
    }
    if let Some(supplied) = &request.external_embedding {
        return validate_supplied(supplied, position, snapshot);
    }
    if snapshot.records.is_empty() {
        return Ok(());
    }
    if config.embedding.provider == "external" {
        return Err(batch_error(
            position,
            "This session search requires an embedding. Call skill_prepare_query, encode its input with the declared encoder, then call skill_search with embedding and embedding_parameters.",
        ));
    }
    if snapshot.embedding_parameters["provider"] == "cli" {
        return Err(batch_error(
            position,
            "The selected index uses a CLI embedding adapter. Call skill_prepare_query, encode its input with that encoder in your host session, then call skill_search with embedding and embedding_parameters.",
        ));
    }
    Ok(())
}

fn validate_supplied(
    supplied: &protocol::ExternalEmbedding,
    position: usize,
    snapshot: &snapshot::Snapshot,
) -> Result<(), String> {
    if supplied.parameters != snapshot.embedding_parameters {
        snapshot::compare_identity(&snapshot.embedding_parameters, &supplied.parameters)
            .map_err(|error| batch_error(position, &error))?;
    }
    let expected = snapshot
        .records
        .first()
        .map(|record| record.embedding.len())
        .or_else(|| {
            snapshot
                .embedding_parameters
                .get("dimensions")
                .and_then(serde_json::Value::as_u64)
                .and_then(|value| usize::try_from(value).ok())
        });
    if let Some(expected) = expected.filter(|expected| *expected != supplied.vector.len()) {
        return Err(batch_error(
            position,
            &format!(
                "The session embedding has {} dimensions but the index requires {}. Use the model and dimensions returned by skill_prepare_query.",
                supplied.vector.len(),
                expected
            ),
        ));
    }
    Ok(())
}

fn execute_batch_entries(
    config: &Config,
    requests: Vec<protocol::Request>,
    snapshot: snapshot::Snapshot,
    mut auto: Option<Box<dyn embed::Embedder>>,
) -> Result<String, String> {
    let mut groups = Vec::with_capacity(requests.len());
    let mut diagnostics = Vec::new();
    for (position, request) in requests.into_iter().enumerate() {
        let index = position + 1;
        let result = batch_entry(config, &request, index, &snapshot, &mut auto)?;
        groups.push((request.query.clone(), result));
        if request.debug {
            diagnostics.push(batch_debug(&request, index, &snapshot, &mut auto)?);
        }
    }
    let merged = search::merge_results(groups);
    let debug = !diagnostics.is_empty();
    let results = if debug {
        serde_json::Value::Array(enrich_batch_results(merged, &snapshot, &mut auto)?)
    } else {
        serde_json::to_value(merged).map_err(|_| serialization_error())?
    };
    let mut response = serde_json::Map::new();
    response.insert("results".into(), results);
    if debug {
        response.insert("queries".into(), serde_json::json!(diagnostics));
    }
    serde_json::to_string(&serde_json::Value::Object(response)).map_err(|_| serialization_error())
}

fn batch_entry(
    config: &Config,
    request: &protocol::Request,
    position: usize,
    snapshot: &snapshot::Snapshot,
    auto: &mut Option<Box<dyn embed::Embedder>>,
) -> Result<Vec<search::SearchResult>, String> {
    if let Some(supplied) = &request.external_embedding {
        if snapshot.records.is_empty() {
            return Ok(Vec::new());
        }
        return search::rank_query_selected(
            &request.query,
            &supplied.vector,
            &snapshot.records,
            request.top_n,
            config.root_only,
            effective_agent(config, request),
        )
        .map_err(|error| batch_error(position, &error));
    }
    if snapshot.records.is_empty() {
        return Ok(Vec::new());
    }
    let embedder = auto.as_mut().ok_or_else(|| {
        batch_error(position, "The automatic query encoder is unavailable. Check the selected index and retry the search.")
    })?;
    let prepared = snapshot_query(snapshot, &request.query);
    let vector = embedder
        .embed(&prepared)
        .map_err(|error| batch_error(position, &error))?;
    search::rank_query_selected(
        &request.query,
        &vector,
        &snapshot.records,
        request.top_n,
        config.root_only,
        effective_agent(config, request),
    )
    .map_err(|error| batch_error(position, &error))
}

fn batch_debug(
    request: &protocol::Request,
    position: usize,
    snapshot: &snapshot::Snapshot,
    auto: &mut Option<Box<dyn embed::Embedder>>,
) -> Result<BatchDebug, String> {
    let (query_tokens, tokenization) = if request.external_embedding.is_some() || auto.is_none() {
        (
            snapshot_query(snapshot, &request.query)
                .split_whitespace()
                .map(str::to_owned)
                .collect(),
            "external-words",
        )
    } else {
        let prepared = snapshot_query(snapshot, &request.query);
        let embedder = auto.as_mut().ok_or_else(|| {
            batch_error(position, "The automatic query encoder is unavailable. Check the selected index and retry the search.")
        })?;
        (
            embedder
                .tokens(&prepared)
                .map_err(|error| batch_error(position, &error))?,
            embedder.tokenization(),
        )
    };
    Ok(BatchDebug {
        request_index: position,
        query: request.query.clone(),
        query_tokens,
        tokenization,
    })
}

fn enrich_batch_results(
    results: Vec<search::SearchResult>,
    snapshot: &snapshot::Snapshot,
    auto: &mut Option<Box<dyn embed::Embedder>>,
) -> Result<Vec<serde_json::Value>, String> {
    results
        .into_iter()
        .map(|result| {
            let record = snapshot
                .records
                .iter()
                .find(|record| record.file == result.file)
                .ok_or_else(serialization_error)?;
            let tokens = if let Some(embedder) = auto.as_mut() {
                embedder.tokens(&record.embedding_text)?
            } else {
                record
                    .embedding_text
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect()
            };
            Ok(debug_result(&result, tokens))
        })
        .collect()
}

fn snapshot_query(snapshot: &snapshot::Snapshot, query: &str) -> String {
    let prefix = snapshot
        .embedding_parameters
        .get("query_prefix")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    format!("{prefix}{}", preprocess::normalize(query))
}

fn batch_error(position: usize, message: &str) -> String {
    format!("Batch entry {position}: {message}")
}

fn serialization_error() -> String {
    "The search results cannot be serialized. Check the published index and run: skill-finder build"
        .into()
}

fn enrich_results(
    results: Vec<search::SearchResult>,
    records: &[snapshot::SkillRecord],
    embedder: &dyn embed::Embedder,
) -> Result<Vec<serde_json::Value>, String> {
    results
        .into_iter()
        .map(|result| {
            let record = records
                .iter()
                .find(|record| record.file == result.file)
                .ok_or_else(|| {
                    "A ranked skill could not be matched to its indexed record. Rebuild the index by running: skill-finder build".to_owned()
                })?;
            let tokens = embedder.tokens(&record.embedding_text)?;
            Ok(debug_result(&result, tokens))
        })
        .collect()
}

fn success_response(
    results: serde_json::Value,
    debug: Option<DebugMetadata>,
) -> Result<String, String> {
    let mut response = serde_json::Map::new();
    response.insert("results".into(), results);
    if let Some(debug) = debug {
        response.insert("query".into(), serde_json::Value::String(debug.query));
        response.insert("query-tokens".into(), serde_json::json!(debug.query_tokens));
        response.insert("tokenization".into(), serde_json::json!(debug.tokenization));
    }
    serde_json::to_string(&serde_json::Value::Object(response)).map_err(|_| {
        "The search results cannot be serialized. Check the published index and run: skill-finder build".into()
    })
}

/// Extract startup selectors wherever they appear in the argument list.
pub fn startup_options(args: Vec<String>) -> Result<StartupArgs, String> {
    let mut options = StartupArgs::default();
    let mut args = args.into_iter().peekable();
    while let Some(arg) = args.next() {
        let name = arg.split('=').next().unwrap_or(&arg);
        if crate::help::retired_option(name) {
            return Err(format!(
                "The option `{name}` is not supported. Use --index-path to select an index file."
            ));
        }
        if arg == "--top-n" {
            options.request_args.push(arg);
            if let Some(value) = args.next() {
                options.request_args.push(value);
            }
            continue;
        }
        if let Some((name, inline)) = startup_option(&arg) {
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
            let path = std::path::absolute(value).map_err(|_| {
                format!("The {name} path cannot be resolved. Check the current directory and supply an accessible file path.")
            })?;
            let slot = if name == "--config" {
                &mut options.config
            } else {
                &mut options.index
            };
            set_selection(slot, path, name)?;
        } else {
            options.request_args.push(arg);
        }
    }
    Ok(options)
}

/// Preserve the original index-only startup parser for existing callers.
pub fn startup_args(
    args: Vec<String>,
) -> Result<(Option<std::path::PathBuf>, Vec<String>), String> {
    let options = startup_options(args)?;
    if options.config.is_some() {
        return Err("The legacy startup_args interface does not return configuration selections. Use startup_options instead.".into());
    }
    Ok((options.index, options.request_args))
}

fn startup_option(arg: &str) -> Option<(&'static str, Option<&str>)> {
    if arg == "--config" {
        return Some(("--config", None));
    }
    if let Some(value) = arg.strip_prefix("--config=") {
        return Some(("--config", Some(value)));
    }
    if arg == "--index-path" {
        return Some(("--index-path", None));
    }
    if let Some(value) = arg.strip_prefix("--index-path=") {
        return Some(("--index-path", Some(value)));
    }
    None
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
