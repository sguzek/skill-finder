//! Host-managed query embedding without local model or credential initialization.
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{config::Config, preprocess, protocol, search, snapshot};

/// Exact input and encoder identity supplied to a session embedding function.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EmbeddingRequest {
    /// Prepared query text, including the encoder's query prefix.
    pub input: String,
    /// Embedding encoder identifier; independent of the consuming LLM.
    pub model: String,
    /// Expected vector size, if known from the index.
    pub dimensions: Option<usize>,
    /// Query-role provider parameters.
    pub parameters: Value,
    /// Full identity to echo when supplying a vector through JSON.
    pub embedding_parameters: Value,
}

/// Search through an embedding callback owned by the current host session.
pub fn search_with_embedding<F>(
    root: &Path,
    query: &str,
    top_n: usize,
    embed: F,
) -> Result<Vec<search::SearchResult>, String>
where
    F: FnMut(&EmbeddingRequest) -> Result<Vec<f32>, String>,
{
    search_in_snapshot(snapshot::load_for_session(root)?, query, top_n, embed)
}

/// Search an explicitly selected index file using a host-owned embedding callback.
pub fn search_file_with_embedding<F>(
    index: &Path,
    query: &str,
    top_n: usize,
    embed: F,
) -> Result<Vec<search::SearchResult>, String>
where
    F: FnMut(&EmbeddingRequest) -> Result<Vec<f32>, String>,
{
    search_in_snapshot(snapshot::load_file(index)?, query, top_n, embed)
}

fn search_in_snapshot<F>(
    snapshot: snapshot::Snapshot,
    query: &str,
    top_n: usize,
    mut embed: F,
) -> Result<Vec<search::SearchResult>, String>
where
    F: FnMut(&EmbeddingRequest) -> Result<Vec<f32>, String>,
{
    let request = protocol::parse_json(&json!({"query":query,"top_n":top_n}).to_string(), 5)?;
    if snapshot.records.is_empty() {
        return Ok(Vec::new());
    }
    let prepared = prepare(&snapshot, &request.query);
    let vector = embed(&prepared)?;
    validate_vector(&vector, prepared.dimensions)?;
    search::rank_query_selected(
        &request.query,
        &vector,
        &snapshot.records,
        request.top_n,
        false,
        None,
    )
}

/// Execute a JSON preparation or externally embedded search request.
pub fn execute(
    config: &Config,
    request: protocol::Request,
    snapshot: snapshot::Snapshot,
) -> Result<String, String> {
    let prepared = prepare(&snapshot, &request.query);
    if request.prepare {
        return preparation_response(&request, prepared);
    }
    check_supplied_identity(&request, &snapshot)?;
    if let Some(supplied) = &request.external_embedding {
        validate_vector(&supplied.vector, prepared.dimensions)?;
    }
    if snapshot.records.is_empty() {
        return Ok(json!({"results":[]}).to_string());
    }
    let supplied = request.external_embedding.as_ref().ok_or_else(|| {
        "This session search requires an embedding. Call skill_prepare_query, encode its input with the declared encoder, then call skill_search with embedding and embedding_parameters.".to_owned()
    })?;
    let results = search::rank_query_selected(
        &request.query,
        &supplied.vector,
        &snapshot.records,
        request.top_n,
        config.root_only,
        crate::app::effective_agent(config, &request),
    )?;
    serialize_results(results, request, &snapshot, &prepared.input)
}

/// Serializes the preparation output and echoes the query and result cap.
fn preparation_response(
    request: &protocol::Request,
    prepared: EmbeddingRequest,
) -> Result<String, String> {
    let mut output = serde_json::to_value(prepared).map_err(|_| serialization_error())?;
    output["query"] = json!(request.query);
    output["top_n"] = json!(request.top_n);
    Ok(output.to_string())
}

/// Rejects a supplied identity that differs from the selected index identity.
fn check_supplied_identity(
    request: &protocol::Request,
    snapshot: &snapshot::Snapshot,
) -> Result<(), String> {
    if let Some(supplied) = &request.external_embedding
        && supplied.parameters != snapshot.embedding_parameters
    {
        snapshot::compare_identity(&snapshot.embedding_parameters, &supplied.parameters)?;
        return Err("The supplied embedding identity does not match the current index. Call skill_prepare_query again and use its encoder settings and embedding_parameters.".into());
    }
    Ok(())
}

fn prepare(snapshot: &snapshot::Snapshot, query: &str) -> EmbeddingRequest {
    let identity = &snapshot.embedding_parameters;
    let prefix = identity
        .get("query_prefix")
        .and_then(Value::as_str)
        .unwrap_or("");
    let dimensions = snapshot
        .records
        .first()
        .map(|record| record.embedding.len())
        .or_else(|| {
            identity
                .get("dimensions")
                .and_then(Value::as_u64)
                .and_then(|value| usize::try_from(value).ok())
        });
    EmbeddingRequest {
        input: format!("{prefix}{}", preprocess::normalize(query)),
        model: identity["model"].as_str().unwrap_or_default().to_owned(),
        dimensions,
        parameters: identity
            .get("query_parameters")
            .cloned()
            .unwrap_or_else(|| json!({})),
        embedding_parameters: identity.clone(),
    }
}

fn validate_vector(vector: &[f32], expected: Option<usize>) -> Result<(), String> {
    if vector.is_empty()
        || vector.iter().any(|value| !value.is_finite())
        || vector.iter().all(|value| *value == 0.0)
    {
        return Err("The session embedding is empty, nonfinite, or zero. Obtain a finite nonzero vector from the embedding function.".into());
    }
    if expected.is_some_and(|dimension| dimension != vector.len()) {
        return Err(format!(
            "The session embedding has {} dimensions but the index requires {}. Use the model and dimensions returned by skill_prepare_query.",
            vector.len(),
            expected.unwrap_or_default()
        ));
    }
    Ok(())
}

fn serialize_results(
    results: Vec<search::SearchResult>,
    request: protocol::Request,
    snapshot: &snapshot::Snapshot,
    input: &str,
) -> Result<String, String> {
    let mut output = json!({"results":results});
    if !request.debug {
        return Ok(output.to_string());
    }
    output["query"] = json!(request.query);
    output["query-tokens"] = json!(input.split_whitespace().collect::<Vec<_>>());
    output["tokenization"] = json!("external-words");
    let values = output["results"]
        .as_array_mut()
        .ok_or_else(serialization_error)?;
    for result in values {
        let record = snapshot
            .records
            .iter()
            .find(|record| result["file"].as_str() == Some(record.file.as_str()))
            .ok_or_else(serialization_error)?;
        result["tokens"] = json!(record.embedding_text.split_whitespace().collect::<Vec<_>>());
    }
    Ok(output.to_string())
}

fn serialization_error() -> String {
    "The session result cannot be serialized. Check the index and run skill-finder rebuild.".into()
}
