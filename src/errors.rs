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
        "The index at {} uses schema version {version}, but this finder needs version 2. Run: skill-indexer rebuild. If the indexer is newer than the finder, update skill-finder instead.",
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
pub fn identity(key: &str, index: Option<&Value>, finder: Option<&Value>) -> String {
    fn value(value: Option<&Value>) -> String {
        match value {
            Some(Value::String(text)) => text.clone(),
            Some(other) => other.to_string(),
            None => "<absent>".into(),
        }
    }
    format!(
        "The index was built with different embedding settings: {key} is \"{}\" in the index but \"{}\" in the finder configuration. Change the finder configuration to match the index, or rebuild the index by running: skill-indexer rebuild",
        value(index),
        value(finder)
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
        "embedding.provider is \"api\", but the environment variable \"{name}\" is not set. Set it to your API key, or change embedding.provider in skill-indexer.toml."
    )
}
