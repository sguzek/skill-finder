//! The finder protocol's canonical user-facing error catalogue.
//!
//! Every error text that a user can see lives behind one function here. Callers ask for
//! "the missing-index error" and never build the sentence themselves. This keeps the wording
//! the same in every place and makes each message easy to find and to test.
//!
//! The functions return plain `String` values. Their only logic is picking the text
//! and filling in values such as paths. The sentences themselves live in the language
//! catalogue (`i18n`) and come through the `t!` macro, so the Rust code holds only message
//! identifiers. A message must say what happened and what the user can do next.
//! It must never repeat the content of a request, because that content may be private.

use crate::i18n::{msg, t};
use serde_json::Value;
use std::path::Path;

/// Required message for a request without a query field.
pub fn missing_query() -> String {
    t!(msg::ERRORS_MISSING_QUERY)
}
/// Required message for a query with no searchable words.
pub fn empty_query() -> String {
    t!(msg::ERRORS_EMPTY_QUERY)
}
/// Required message for an interactive search with no query argument.
pub fn no_command_query() -> String {
    t!(msg::ERRORS_NO_COMMAND_QUERY)
}

/// Formats a malformed request diagnostic without including its contents.
pub fn invalid_json(detail: &str) -> String {
    t!(msg::ERRORS_INVALID_JSON, detail = detail)
}
/// Formats an unsupported top-level JSON value diagnostic.
pub fn invalid_top_level() -> String {
    t!(msg::ERRORS_INVALID_TOP_LEVEL)
}
/// Formats the empty batch diagnostic.
pub fn empty_batch() -> String {
    t!(msg::ERRORS_EMPTY_BATCH)
}
/// Formats an invalid batch-entry diagnostic with its one-based position.
pub fn invalid_batch_entry(position: usize) -> String {
    t!(msg::ERRORS_INVALID_BATCH_ENTRY, position = position)
}
/// Formats the permitted result-count range.
pub fn top_n(value: &Value, default: usize) -> String {
    t!(
        msg::ERRORS_TOP_N,
        value = value.to_string(),
        default = default
    )
}
/// Formats an unsupported tool diagnostic.
pub fn unknown_tool(value: &str) -> String {
    t!(msg::ERRORS_UNKNOWN_TOOL, value = value)
}
/// Formats the missing snapshot diagnostic.
pub fn no_index(path: &Path) -> String {
    t!(msg::ERRORS_NO_INDEX, path = path.display())
}
/// Formats an explicitly selected file read failure with the selected publication remedy.
pub fn selected_missing(path: &Path) -> String {
    t!(msg::ERRORS_SELECTED_MISSING, path = path.display())
}
/// Formats invalid self-contained metadata without naming an unrelated manifest.
pub fn index_file(path: &Path) -> String {
    t!(msg::ERRORS_INDEX_FILE, path = path.display())
}
/// Formats unsupported SQLite application schema.
pub fn selected_database_schema(path: &Path, version: i64) -> String {
    t!(
        msg::ERRORS_SELECTED_DATABASE_SCHEMA,
        path = path.display(),
        version = version,
        expected = i64::from(crate::indexing::index::SCHEMA_VERSION)
    )
}
/// Formats the error for a missing SQLite feature (`capability`) that the finder needs to
/// read the index. The index itself is left unchanged.
pub fn capability(path: &Path, capability: &str) -> String {
    t!(
        msg::ERRORS_CAPABILITY,
        path = path.display(),
        capability = capability
    )
}
/// Formats the error for an index that needs a different version of the `sqlite-vec`
/// extension (the part of SQLite that stores and compares vectors) than this build has.
pub fn vector_version(path: &Path, required: &str, available: &str) -> String {
    t!(
        msg::ERRORS_VECTOR_VERSION,
        path = path.display(),
        required = required,
        available = available
    )
}
/// Formats the error for an index file that is not a complete standalone snapshot.
///
/// Search opens the index read-only and never repairs it, so the only remedy is a rebuild.
pub fn recovery(path: &Path) -> String {
    t!(msg::ERRORS_RECOVERY, path = path.display())
}
/// Formats invalid selected-file records with the exact publication destination.
pub fn selected_records(path: &Path) -> String {
    t!(msg::ERRORS_SELECTED_RECORDS, path = path.display())
}
/// Formats the search error for a valid index that was made with a different embedding model.
///
/// Vectors from two different models cannot be compared, so search must refuse the index.
pub fn identity_mismatch(path: &Path) -> String {
    t!(msg::ERRORS_IDENTITY_MISMATCH, path = path.display())
}
/// Formats an unavailable model-cache diagnostic.
pub fn missing_model(model: &str, path: &Path) -> String {
    t!(
        msg::ERRORS_MISSING_MODEL,
        model = model,
        path = path.display()
    )
}
/// Formats the unsupported `agent` selection diagnostic with the agent names the index holds.
pub fn unknown_agent(value: &str, names: &[String]) -> String {
    let list = if names.is_empty() {
        t!(msg::ERRORS_NONE_INDEXED)
    } else {
        names.join(", ")
    };
    t!(msg::ERRORS_UNKNOWN_AGENT, value = value, list = list)
}

/// Explains why a recorded source is absent from the rebuilt index.
pub fn rebuild_missing_source(name: &str, path: &str) -> String {
    t!(msg::ERRORS_REBUILD_MISSING_SOURCE, name = name, path = path)
}

/// Explains why a recorded source no longer meets skill validation.
pub fn rebuild_invalid_source(name: &str, path: &str, reason: &str) -> String {
    t!(
        msg::ERRORS_REBUILD_INVALID_SOURCE,
        name = name,
        path = path,
        reason = reason
    )
}

/// Explains why a rebuild could not publish any skill.
pub fn no_valid_rebuild_skills() -> String {
    t!(msg::ERRORS_NO_VALID_REBUILD_SKILLS)
}

/// Gives the remedy when an inspected index is incompatible with search.
pub fn stats_identity_warning(path: &Path) -> String {
    t!(msg::ERRORS_STATS_IDENTITY_WARNING, path = path.display())
}

/// Explain why a concurrent invocation cannot take the index lock.
///
/// Two builds on one index would corrupt it, so the second one stops and changes nothing.
pub(crate) fn index_lock_busy(path: &Path) -> String {
    t!(msg::ERRORS_INDEX_LOCK_BUSY, path = path.display())
}

/// Explain why a concurrent invocation cannot take the model lock.
pub(crate) fn model_lock_busy(path: &Path) -> String {
    t!(msg::ERRORS_MODEL_LOCK_BUSY, path = path.display())
}

/// Describe a destination whose file system cannot provide file locks.
pub(crate) fn unsupported_lock(path: &Path) -> String {
    t!(msg::ERRORS_UNSUPPORTED_LOCK, path = path.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_messages_keep_their_english_text() {
        let p = Path::new(r"C:\x\a.sqlite");
        assert_eq!(
            index_lock_busy(p),
            r"Another skill-finder build is already running on this index (lock file C:\x\a.sqlite). Nothing was changed. Wait for it to finish, then run again."
        );
        assert_eq!(
            model_lock_busy(p),
            r"Another skill-finder build is downloading the model (lock file C:\x\a.sqlite). Nothing was changed. Wait for it to finish, then run again."
        );
        assert_eq!(
            unsupported_lock(p),
            r"The file system at C:\x\a.sqlite does not support file locks, so skill-finder cannot build here. Use --index-path to select a folder on a local disk."
        );
    }
}
