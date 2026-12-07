//! Read and validate one immutable published skill-index snapshot.
//!
//! A snapshot is the content of the index file as it was when the command started. The index
//! is published as a whole and never edited in place, so a search sees one consistent state
//! even while a new index is being built. This file holds the in-memory types and the
//! validation rules that the stored data must meet. The SQLite reading itself is in
//! `database.rs`. Loading never writes and never falls back to another file: a wrong index
//! must be an error, so that no silent wrong answer is given.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    rc::Rc,
};

/// One indexed skill, including its source metadata and semantic vector.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillRecord {
    /// Skill's display name.
    pub name: String,
    /// Short searchable description.
    pub description: String,
    /// Absolute forward-slash path to the source skill file.
    pub file: String,
    /// Exact normalized text that was embedded during indexing.
    pub embedding_text: String,
    /// Semantic embedding produced by the built-in model at index time.
    pub embedding: Vec<f32>,
    /// Whether the skill is nested below the skills root.
    pub nested: bool,
    /// Whether another record was selected as canonical for this name.
    pub duplicate: bool,
    /// Agent scope of the skill; `None` for global skills.
    #[serde(default)]
    pub agent: Option<String>,
}

/// A validated collection of skill records from a matching publication.
#[derive(Debug, Clone)]
pub struct Snapshot {
    /// Absolute or explicitly selected path to the current SQLite index.
    pub index_path: PathBuf,
    /// All valid records, including nested and duplicate skills.
    pub records: Vec<SkillRecord>,
    /// Embedding-space identity from the validated publication: model, vector size and
    /// preprocessing version. Search compares it with the current model.
    pub embedding_parameters: Value,
    /// Optional description published as SQLite index metadata.
    pub description: Option<String>,
    /// Kept open to preserve the selected SQLite snapshot for this invocation. `Rc` (not
    /// `Arc`) because the program uses it from one thread only.
    pub database: Rc<Connection>,
}

/// Load the skills-root default through the same read-only SQLite path as an explicit selection.
pub fn load_default(skills_root: &Path) -> Result<Snapshot, String> {
    let path = crate::settings::default_index_in(skills_root);
    match path.try_exists() {
        Ok(true) => load_file(&path),
        Ok(false) => Err(crate::errors::no_index(&path)),
        Err(_) => Err(crate::errors::selected_missing(&path)),
    }
}

/// Load the selected SQLite index without fallback or writes.
pub fn load_file(path: &Path) -> Result<Snapshot, String> {
    let (records, embedding_parameters, database) = crate::database::open(path)?;
    let description = crate::database::read_description(&database, path)?;
    Ok(Snapshot {
        index_path: path.to_path_buf(),
        records,
        embedding_parameters,
        description,
        database,
    })
}

/// Check that the stored timestamp is a valid UTC date and time.
///
/// The pattern checks the shape; the day-of-month check below it needs the leap-year rule,
/// which a pattern cannot express. Seconds may be 60 (a leap second). Only UTC is accepted
/// so that stored times compare the same on every machine.
pub(crate) fn valid_timestamp(value: &str) -> bool {
    static TIMESTAMP: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let pattern = TIMESTAMP.get_or_init(|| regex::Regex::new(r"^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])T([01][0-9]|2[0-3]):[0-5][0-9]:([0-5][0-9]|60)(\.[0-9]+)?(Z|\+00:00)$").expect("static timestamp pattern"));
    if !pattern.is_match(value) {
        return false;
    }
    let year: u32 = value[..4].parse().unwrap_or_default();
    let month: usize = value[5..7].parse().unwrap_or_default();
    let day: u32 = value[8..10].parse().unwrap_or_default();
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = [
        31,
        28 + u32::from(leap),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    day <= days[month - 1]
}

/// Checks that paths are unique, vectors are non-empty and finite, and all lengths agree.
///
/// A failure carries no detail because the caller reports one "index is invalid" message.
/// Equal lengths matter: cosine ranking compares the query with every vector.
pub(crate) fn validate_records(records: &[SkillRecord]) -> Result<(), ()> {
    let mut paths = HashSet::with_capacity(records.len());
    let mut dimensions = None;
    for record in records {
        check_record_entry(record, &mut paths)?;
        check_dimension(&mut dimensions, record.embedding.len())?;
    }
    Ok(())
}

/// Rejects a repeated path, an empty vector or a non-finite component.
fn check_record_entry<'a>(
    record: &'a SkillRecord,
    paths: &mut HashSet<&'a String>,
) -> Result<(), ()> {
    if !paths.insert(&record.file) || record.embedding.is_empty() {
        return Err(());
    }
    if record.embedding.iter().any(|value| !value.is_finite()) {
        return Err(());
    }
    Ok(())
}

/// Records the first vector length, then rejects any later vector of a different length.
fn check_dimension(dimensions: &mut Option<usize>, length: usize) -> Result<(), ()> {
    match *dimensions {
        Some(dimension) if dimension != length => Err(()),
        None => {
            *dimensions = Some(length);
            Ok(())
        }
        Some(_) => Ok(()),
    }
}

/// True for an absolute POSIX or drive-letter path that uses forward slashes and clean segments.
///
/// The index stores paths in one portable form. Backslashes and `.` or `..` segments are
/// refused so that a path always names exactly one file.
pub(crate) fn valid_absolute_path(path: &str) -> bool {
    if has_forbidden_character(path) {
        return false;
    }
    match strip_absolute_root(path) {
        Some(rest) => has_clean_segments(rest),
        None => false,
    }
}

/// True for an empty path, a backslash or a NUL character.
fn has_forbidden_character(path: &str) -> bool {
    path.is_empty() || path.contains('\\') || path.contains('\0')
}

/// Removes a leading `/` or a drive root such as `C:/`, and returns the rest of the path.
fn strip_absolute_root(path: &str) -> Option<&str> {
    if path.starts_with('/') {
        return Some(path.trim_start_matches('/'));
    }
    is_drive_root(path).then(|| &path[3..])
}

/// True when the path starts with an ASCII letter, a colon and a forward slash.
fn is_drive_root(path: &str) -> bool {
    path.len() >= 3
        && path.as_bytes()[0].is_ascii_alphabetic()
        && path.as_bytes()[1] == b':'
        && path.as_bytes()[2] == b'/'
}

/// True when the rest of a path has at least one segment and every segment is clean.
fn has_clean_segments(rest: &str) -> bool {
    !rest.is_empty() && rest.split('/').all(is_clean_segment)
}

/// True for a non-empty segment that is neither `.` nor `..`.
fn is_clean_segment(part: &str) -> bool {
    !part.is_empty() && part != "." && part != ".."
}
