//! The finder protocol's canonical user-facing error catalogue.

use serde_json::Value;
use std::path::Path;

/// Required message for a request without a query field.
pub const MISSING_QUERY: &str =
    "The request has no \"query\" field. Add one, for example {\"query\": \"code review\"}.";
/// Required message for a query with no searchable words.
pub const EMPTY_QUERY: &str = "The search query is empty. After formatting characters, punctuation, and extra spaces are removed, nothing is left to search for. Send a query with at least one word, for example {\"query\": \"code review\"}.";
/// Required message for an interactive search with no query argument.
pub const NO_COMMAND_QUERY: &str = "No search query was given. Run: skill-finder search \"code review\", or send a JSON request on standard input.";

/// Formats a malformed request diagnostic without including its contents.
pub fn invalid_json(detail: &str) -> String {
    format!(
        "The request is not valid JSON ({detail}). Send one JSON object, for example {{\"query\": \"code review\"}}."
    )
}
/// Formats the permitted result-count range.
pub fn top_n(value: &Value, default: usize) -> String {
    format!(
        "top_n is {value}, but it must be a whole number from 1 to 100. Send a value in that range, or leave top_n out to use the default of {default}."
    )
}
/// Formats an unsupported tool diagnostic.
pub fn unknown_tool(value: &str) -> String {
    format!(
        "The tool \"{value}\" is not supported. This finder supports \"skill_search\" and \"skill_prepare_query\". Use either value, or leave the \"tool\" field out."
    )
}
/// Formats the missing snapshot diagnostic.
pub fn no_index(path: &Path) -> String {
    format!(
        "No skill index was found at {}. Build one first by running: skill-indexer rebuild",
        path.display()
    )
}
/// Formats the incompatible schema diagnostic.
pub fn schema(path: &Path, version: &Value) -> String {
    format!(
        "The index at {} uses schema version {version}, but this finder requires a schema-3 index file or a default legacy schema-2 pair. Rebuild the selected index with skill-indexer rebuild --output PATH, or update skill-finder if the indexer is newer.",
        path.display()
    )
}
/// Formats an explicitly selected file read failure with the selected publication remedy.
pub fn selected_missing(path: &Path) -> String {
    format!(
        "The selected index file at {} cannot be read. Check the file path and permissions, or build it by running: skill-indexer rebuild --output \"{}\"",
        path.display(),
        path.display()
    )
}
/// Formats invalid self-contained metadata without naming an unrelated manifest.
pub fn index_file(path: &Path) -> String {
    format!(
        "The selected index file at {} cannot be read or contains invalid metadata. Check the file and permissions, or rebuild it by running: skill-indexer rebuild --output \"{}\"",
        path.display(),
        path.display()
    )
}
/// Formats incompatible selected-file schema with the exact publication destination.
pub fn selected_schema(path: &Path, version: &Value) -> String {
    format!(
        "The selected index file at {} uses schema version {version}, but this finder requires schema version 3. Rebuild it by running: skill-indexer rebuild --output \"{}\". If the indexer is newer, update skill-finder instead.",
        path.display(),
        path.display()
    )
}
/// Formats invalid selected-file records with the exact publication destination.
pub fn selected_records(path: &Path) -> String {
    format!(
        "The selected index file at {} contains invalid skill records. Rebuild it by running: skill-indexer rebuild --output \"{}\"",
        path.display(),
        path.display()
    )
}
/// Formats a manifest read or decoding failure.
pub fn manifest(path: &Path) -> String {
    format!(
        "The index manifest at {} cannot be read, so the index may be damaged. Rebuild it by running: skill-indexer rebuild",
        path.display()
    )
}
/// Formats an incomplete publication diagnostic.
pub fn incomplete(path: &Path) -> String {
    format!(
        "The index at {} is incomplete; a previous rebuild was probably interrupted. Run again: skill-indexer rebuild",
        path.display()
    )
}
/// Formats the first differing embedding identity key.
pub fn identity(key: &str, index: Option<&Value>, supplied: Option<&Value>) -> String {
    fn value(value: Option<&Value>) -> String {
        match value {
            Some(Value::String(text)) => text.clone(),
            Some(other) => other.to_string(),
            None => "<absent>".into(),
        }
    }
    format!(
        "The supplied embedding uses different settings: {key} is \"{}\" in the index but \"{}\" in the supplied embedding identity. Prepare the query and embed it using this index's settings, then send the returned embedding_parameters unchanged.",
        value(index),
        value(supplied)
    )
}
/// Formats an unavailable model-cache diagnostic.
pub fn missing_model(model: &str, path: &Path) -> String {
    format!(
        "The local embedding model \"{model}\" is not available at {}. Download it by running: skill-indexer rebuild",
        path.display()
    )
}
/// Formats a missing API credential without exposing its value.
pub fn api_key(name: &str) -> String {
    format!(
        "The selected index requires API embeddings, but the environment variable \"{name}\" is not set. Set it to the API key for the selected index, or supply a host embedding with skill_prepare_query and skill_search."
    )
}
