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
    /// A compact JSON value without its terminating newline.
    pub line: String,
    /// Zero for handled requests, one for unrecoverable startup failure.
    pub exit_code: i32,
}

/// Resolve startup settings, then handle one search request.
pub fn execute(binary: &Path, env_root: Option<&str>, input: Input<'_>) -> Outcome {
    let config = match Config::load(binary, env_root) {
        Ok(config) => config,
        Err(error) => return failure(&error, 1),
    };
    execute_config(&config, input)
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
    let request = match input {
        Input::Json(text) => protocol::parse_json(text, config.max_results_default),
        Input::Command(args) => protocol::parse_command(args, config.max_results_default),
    }?;
    let snapshot = match index {
        Some(path) => snapshot::load_file(path)?,
        None => snapshot::load_for_session(&config.root)?,
    };
    if request.prepare
        || request.external_embedding.is_some()
        || config.embedding.provider == "external"
    {
        return crate::session::execute(config, request, snapshot);
    }
    if snapshot.embedding_parameters["provider"] == "cli" {
        return Err("The selected index uses a CLI embedding adapter. Call skill_prepare_query, encode its input with that encoder in your host session, then call skill_search with embedding and embedding_parameters.".into());
    }
    let selected = config.for_snapshot(&snapshot)?;
    execute_search(&selected, request, snapshot)
}

struct DebugMetadata {
    query: String,
    query_tokens: Vec<String>,
    tokenization: &'static str,
}

fn execute_search(
    config: &Config,
    request: protocol::Request,
    snapshot: snapshot::Snapshot,
) -> Result<String, String> {
    if snapshot.records.is_empty() && !request.debug {
        return success_response(serde_json::json!([]), None);
    }
    let mut embedder = embed::create(&config.root, &config.embedding)?;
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
        search::rank(&vector, &snapshot.records, request.top_n)?
    };
    let results = if request.debug {
        serde_json::Value::Array(enrich_results(results, &snapshot.records, &*embedder)?)
    } else {
        serde_json::to_value(results).map_err(|_| {
            "The search results cannot be serialized. Check the published index and run: skill-indexer rebuild".to_owned()
        })?
    };
    let debug = query_tokens.map(|query_tokens| DebugMetadata {
        query: request.query,
        query_tokens,
        tokenization: embedder.tokenization(),
    });
    success_response(results, debug)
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
                    "A ranked skill could not be matched to its indexed record. Rebuild the index by running: skill-indexer rebuild".to_owned()
                })?;
            let tokens = embedder.tokens(&record.embedding_text)?;
            Ok(serde_json::json!({
                "name": result.name,
                "description": result.description,
                "file": result.file,
                "score": result.score,
                "tokens": tokens,
            }))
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
        "The search results cannot be serialized. Check the published index and run: skill-indexer rebuild".into()
    })
}

/// Separate the global index-file selector from human query arguments.
pub fn startup_args(
    args: Vec<String>,
) -> Result<(Option<std::path::PathBuf>, Vec<String>), String> {
    let mut index = None;
    let mut query = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg != "--index" {
            query.push(arg);
            continue;
        }
        let value = args.next().filter(|s| !s.is_empty() && !s.starts_with('-')).ok_or_else(|| "The --index option requires a file path. Run skill-finder --index PATH with a query or JSON on stdin.".to_owned())?;
        if index.is_some() {
            return Err(
                "The --index option was supplied more than once. Select exactly one index file."
                    .into(),
            );
        }
        index = Some(std::path::absolute(value).map_err(|_| "The --index path cannot be resolved. Check the current directory and supply an accessible file path.".to_owned())?);
    }
    Ok((index, query))
}
