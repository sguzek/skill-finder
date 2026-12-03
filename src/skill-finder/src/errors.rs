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
        "The request is not valid JSON ({detail}). Send one JSON request object or a nonempty array of search requests, for example [{{\"query\":\"code review\"}},{{\"query\":\"write tests\"}}]."
    )
}
/// Formats an unsupported top-level JSON value diagnostic.
pub fn invalid_top_level() -> String {
    "The request must be a JSON object or a nonempty array of search requests. Send {\"query\":\"code review\"} or [\"code review\",\"write tests\"].".to_owned()
}
/// Formats the empty batch diagnostic.
pub const EMPTY_BATCH: &str = "The search batch is empty. Add at least one query string or search request object to the array.";
/// Formats an invalid batch-entry diagnostic with its one-based position.
pub fn invalid_batch_entry(position: usize) -> String {
    format!(
        "Batch entry {position}: expected a query string or search request object. Replace this entry with a string or an object containing query."
    )
}
/// Formats an unsupported preparation operation inside a search batch.
pub fn batch_prepare(position: usize) -> String {
    format!(
        "Batch entry {position}: skill_prepare_query is not supported in a search batch. Prepare this query with a separate request, then include its embedding and embedding_parameters in a batch search entry."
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
        "No skill index was found at {}. Build one first by running: skill-finder build",
        path.display()
    )
}
/// Formats the incompatible schema diagnostic.
pub fn schema(path: &Path, version: &Value) -> String {
    format!(
        "The legacy index at {} uses unsupported schema version {version}. Build it to a separate SQLite destination with skill-finder build --index-path NEW.sqlite, or update skill-finder if the index schema is newer.",
        path.display()
    )
}
/// Formats an explicitly selected file read failure with the selected publication remedy.
pub fn selected_missing(path: &Path) -> String {
    format!(
        "The selected index file at {} cannot be read. Check the file path and permissions, or build it by running: skill-finder build --index-path \"{}\"",
        path.display(),
        path.display()
    )
}
/// Formats invalid self-contained metadata without naming an unrelated manifest.
pub fn index_file(path: &Path) -> String {
    format!(
        "The selected index file at {} cannot be read or contains invalid metadata. Check the file and permissions, or rebuild it by running: skill-finder rebuild --index-path \"{}\"",
        path.display(),
        path.display()
    )
}
/// Formats an unsupported legacy file schema without overwriting its artifact.
pub fn selected_schema(path: &Path, version: &Value) -> String {
    schema(path, version)
}
/// Formats unsupported SQLite application schema.
pub fn selected_database_schema(path: &Path, version: i64) -> String {
    format!(
        "The selected database at {} uses application schema version {}, but this finder requires version 5. Rebuild it by running: skill-finder rebuild --index-path \"{}\". If the database schema is newer, update skill-finder instead.",
        path.display(),
        version,
        path.display()
    )
}
pub fn capability(path: &Path, capability: &str) -> String {
    format!(
        "The finder cannot read {} because the required {} capability is unavailable. Install a compatible skill-finder build with FTS5 and sqlite-vec 0.1.9, then retry. The database was not modified.",
        path.display(),
        capability
    )
}
pub fn vector_version(path: &Path, required: &str, available: &str) -> String {
    format!(
        "The database at {} requires sqlite-vec {}, but this finder provides {}. Use a skill-finder build with the stored extension version, or rebuild the database with a compatible skill-finder release.",
        path.display(),
        required,
        available
    )
}
pub fn recovery(path: &Path) -> String {
    format!(
        "The database at {} is not a complete standalone snapshot and cannot be opened safely read-only. Rebuild it by running: skill-finder rebuild --index-path \"{}\". The finder will not recover journals or modify the database.",
        path.display(),
        path.display()
    )
}
/// Formats invalid selected-file records with the exact publication destination.
pub fn selected_records(path: &Path) -> String {
    format!(
        "The selected index file at {} contains invalid skill records. Rebuild it by running: skill-finder rebuild --index-path \"{}\"",
        path.display(),
        path.display()
    )
}
/// Formats a manifest read or decoding failure.
pub fn manifest(path: &Path) -> String {
    format!(
        "The index manifest at {} cannot be read, so the index may be damaged. Rebuild it by running: skill-finder rebuild",
        path.display()
    )
}
/// Formats an incomplete publication diagnostic.
pub fn incomplete(path: &Path) -> String {
    format!(
        "The index at {} is incomplete; a previous rebuild was probably interrupted. Run again: skill-finder rebuild",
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
        "The local embedding model \"{model}\" is not available at {}. Download it by running: skill-finder build",
        path.display()
    )
}
/// Formats a missing API credential without exposing its value.
pub fn api_key(name: &str) -> String {
    format!(
        "The selected index requires API embeddings, but the environment variable \"{name}\" is not set. Set it to the API key for the selected index, or supply a host embedding with skill_prepare_query and skill_search."
    )
}

/// Formats the unsupported `agent` selection diagnostic with the agent names the index holds.
pub fn unknown_agent(value: &str, names: &[String]) -> String {
    let list = if names.is_empty() {
        "(none indexed)".to_owned()
    } else {
        names.join(", ")
    };
    format!(
        "The agent \"{value}\" is not supported. Use one of: {list}, or leave the \"agent\" field out to search global skills only."
    )
}
