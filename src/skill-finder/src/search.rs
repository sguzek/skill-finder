//! Deterministic cosine ranking for a validated skill snapshot.
//!
//! Takes the query vector and the stored skill records and returns the best matches. The
//! ranking must be deterministic: the same index and query always give the same list in the
//! same order, so agents and tests can rely on it. Ties are therefore broken by name, then
//! file. This file does no model work and no file access. It only scores, filters and orders.

use crate::i18n::{msg, t};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

/// One ranked skill returned by the finder protocol.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct SearchResult {
    /// Skill's display name.
    #[serde(rename = "skill_name")]
    pub name: String,
    /// Short searchable description.
    #[serde(rename = "skill_description_and_activation")]
    pub description: String,
    /// Published file path to the source skill file.
    #[serde(rename = "skill_file_location")]
    pub file: String,
    /// Cosine similarity, clamped to the inclusive range from zero to one.
    #[serde(rename = "skill_relevance_score")]
    pub score: f64,
    /// Agent scope of the record; omitted from JSON for global records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
}

/// Ranks every record by cosine similarity, then applies the requested result cap.
///
/// Any bad vector (wrong size, non-finite number) is an error and not a skipped record: a
/// damaged index should be seen, not hidden.
pub fn rank(
    query: &[f32],
    records: &[crate::snapshot::SkillRecord],
    top_n: usize,
) -> Result<Vec<SearchResult>, String> {
    check_query_finite(query)?;
    let mut results = Vec::with_capacity(records.len());
    for record in records {
        results.push(scored_result(query, record)?);
    }
    results.sort_by(score_order);
    results.truncate(top_n);
    Ok(results)
}

/// Rejects a query embedding that holds a nonfinite value.
fn check_query_finite(query: &[f32]) -> Result<(), String> {
    if query.iter().any(|value| !value.is_finite()) {
        return Err(t!(msg::SEARCH_QUERY_EMBEDDING_NONFINITE));
    }
    Ok(())
}

/// Checks one record against the query, then builds its scored result.
fn scored_result(
    query: &[f32],
    record: &crate::snapshot::SkillRecord,
) -> Result<SearchResult, String> {
    check_record(query, record)?;
    Ok(SearchResult {
        name: record.name.clone(),
        description: record.description.clone(),
        file: record.file.clone(),
        score: cosine(query, &record.embedding),
        agent: record.agent.clone(),
    })
}

/// Rejects a record whose embedding has another size or a nonfinite value.
fn check_record(query: &[f32], record: &crate::snapshot::SkillRecord) -> Result<(), String> {
    if record.embedding.len() != query.len() {
        return Err(t!(msg::SEARCH_SKILL_EMBEDDING_DIMENSION));
    }
    if record.embedding.iter().any(|value| !value.is_finite()) {
        return Err(t!(msg::SEARCH_SKILL_EMBEDDING_NONFINITE));
    }
    Ok(())
}

/// Orders by descending score, then by name and file bytes.
// `total_cmp` gives a full order for floating-point numbers, so sorting cannot panic or
// depend on input order. Byte comparison of names does not depend on the user's locale.
fn score_order(left: &SearchResult, right: &SearchResult) -> std::cmp::Ordering {
    right
        .score
        .total_cmp(&left.score)
        .then_with(|| left.name.as_bytes().cmp(right.name.as_bytes()))
        .then_with(|| left.file.as_bytes().cmp(right.file.as_bytes()))
}

/// Orders literal name matches first, then by `score_order`.
fn ranked_order(left: &(SearchResult, bool), right: &(SearchResult, bool)) -> std::cmp::Ordering {
    right
        .1
        .cmp(&left.1)
        .then_with(|| score_order(&left.0, &right.0))
}

/// Ranks all records with literal skill-name matches before semantic results.
///
/// If a user types a skill's exact name, that skill must come first even when its meaning
/// score is lower.
///
/// Scores remain cosine similarities; `top_n` is applied after literal priority
/// and the stable score/name/file ordering.
pub fn rank_query(
    query_text: &str,
    vector: &[f32],
    records: &[crate::snapshot::SkillRecord],
    top_n: usize,
) -> Result<Vec<SearchResult>, String> {
    let mut results = rank(vector, records, records.len())?
        .into_iter()
        .map(|result| {
            let literal = literal_name_match(query_text, &result.name);
            (result, literal)
        })
        .collect::<Vec<_>>();
    results.sort_by(ranked_order);
    results.truncate(top_n);
    Ok(results.into_iter().map(|(result, _)| result).collect())
}

/// Rank the selected visibility scope before literal priority and the result cap.
pub fn rank_query_scoped(
    query_text: &str,
    vector: &[f32],
    records: &[crate::snapshot::SkillRecord],
    top_n: usize,
    root_only: bool,
) -> Result<Vec<SearchResult>, String> {
    rank_query_selected(query_text, vector, records, top_n, root_only, None)
}

/// Rank the records visible under the root/all scope and the agent selection.
///
/// The selection applies before literal-name priority, ordering and the cap.
pub fn rank_query_selected(
    query_text: &str,
    vector: &[f32],
    records: &[crate::snapshot::SkillRecord],
    top_n: usize,
    root_only: bool,
    agent: Option<&str>,
) -> Result<Vec<SearchResult>, String> {
    let selected = select_records(records, root_only, agent)
        .into_iter()
        .cloned()
        .collect::<Vec<_>>();
    rank_query(query_text, vector, &selected, top_n)
}

/// Select the visible records: root/all filter, then global plus the agent's records,
/// then hide each global record whose name an agent record of the selection shares.
// Why an agent record hides the global one with the same name: an agent-specific skill
// overrides the global skill for that agent, so the agent must not see both.
pub fn select_records<'a>(
    records: &'a [crate::snapshot::SkillRecord],
    root_only: bool,
    agent: Option<&str>,
) -> Vec<&'a crate::snapshot::SkillRecord> {
    let candidates = records
        .iter()
        .filter(|record| !(root_only && record.nested))
        .filter(|record| record.agent.is_none() || record.agent.as_deref() == agent)
        .collect::<Vec<_>>();
    let overriding = candidates
        .iter()
        .filter(|record| record.agent.is_some())
        .map(|record| record.name.as_str())
        .collect::<std::collections::HashSet<_>>();
    candidates
        .into_iter()
        .filter(|record| record.agent.is_some() || !overriding.contains(record.name.as_str()))
        .collect()
}

/// Sorted distinct agent names that hold at least one record.
pub fn agent_names(records: &[crate::snapshot::SkillRecord]) -> Vec<String> {
    let names = records
        .iter()
        .filter_map(|record| record.agent.clone())
        .collect::<std::collections::BTreeSet<_>>();
    names.into_iter().collect()
}

/// Validate an agent selection; list the indexed agents on failure.
///
/// A name is valid when it matches the name pattern and is either a configured agent
/// (a key of `[agents.home]`) or holds at least one record of the index.
pub fn check_agent(
    agent: &str,
    records: &[crate::snapshot::SkillRecord],
    configured: &[String],
) -> Result<(), String> {
    check_agent_among(agent, &agent_names(records), configured)
}

/// The same check for a caller that already holds the sorted indexed agent names.
pub fn check_agent_among(
    agent: &str,
    indexed: &[String],
    configured: &[String],
) -> Result<(), String> {
    let known = |names: &[String]| names.iter().any(|name| name == agent);
    if crate::agent::is_valid_name(agent) && (known(indexed) || known(configured)) {
        return Ok(());
    }
    Err(crate::errors::unknown_agent(agent, indexed))
}

/// Returns whether `name` appears as a complete literal name in `query`.
///
/// Matching uses NFC normalization and Unicode lowercase, and treats letters,
/// numbers, combining marks, hyphens, underscores, and colons as name characters.
pub fn literal_name_match(query: &str, name: &str) -> bool {
    let query = normalize_name(query);
    let name = normalize_name(name);
    if name.is_empty() {
        return false;
    }
    query.char_indices().any(|(start, _)| {
        if !query[start..].starts_with(&name) {
            return false;
        }
        let end = start + name.len();
        query[..start]
            .chars()
            .next_back()
            .is_none_or(|value| !is_name_char(value))
            && query[end..]
                .chars()
                .next()
                .is_none_or(|value| !is_name_char(value))
    })
}

/// Whether `value` can be part of a skill name. A name only counts as mentioned when it is
/// not glued to more name characters (so `test` does not match inside `latest`).
fn is_name_char(value: char) -> bool {
    static NAME_CHAR: OnceLock<Regex> = OnceLock::new();
    let matcher = NAME_CHAR.get_or_init(|| Regex::new(r"\A[\p{L}\p{N}\p{M}_:-]\z").unwrap());
    matcher.is_match(value.encode_utf8(&mut [0; 4]))
}

/// NFC and lowercase, so `Café` typed with a combining accent still matches `café`.
fn normalize_name(value: &str) -> String {
    value
        .nfc()
        .flat_map(char::to_lowercase)
        .collect::<String>()
        .nfc()
        .collect()
}

/// Merges per-query results by file, retaining maximum scores and literal priority.
///
/// Used when one request has several queries: a skill found by more than one query is listed
/// once, with its best score.
///
/// Each batch is assumed to contain results from the same published snapshot;
/// there is no global result cap or backfill after deduplication.
pub fn merge_results(batches: Vec<(String, Vec<SearchResult>)>) -> Vec<SearchResult> {
    let mut merged: HashMap<String, (SearchResult, bool)> = HashMap::new();
    for (query, results) in batches {
        merge_batch(&mut merged, &query, results);
    }
    let mut results = merged.into_values().collect::<Vec<_>>();
    results.sort_by(ranked_order);
    results.into_iter().map(|(result, _)| result).collect()
}

/// Adds the results of one query to the per-file map.
fn merge_batch(
    merged: &mut HashMap<String, (SearchResult, bool)>,
    query: &str,
    results: Vec<SearchResult>,
) {
    for result in results {
        let literal = literal_name_match(query, &result.name);
        merge_result(merged, result, literal);
    }
}

/// Keeps one entry per file, with the higher score and any literal name match.
fn merge_result(
    merged: &mut HashMap<String, (SearchResult, bool)>,
    result: SearchResult,
    literal: bool,
) {
    match merged.get_mut(&result.file) {
        Some((current, is_literal)) => {
            *is_literal |= literal;
            keep_higher_score(current, result.score);
        }
        None => {
            merged.insert(result.file.clone(), (result, literal));
        }
    }
}

/// Raises the stored score when the new score is higher.
fn keep_higher_score(current: &mut SearchResult, score: f64) {
    if score.total_cmp(&current.score).is_gt() {
        current.score = score;
    }
}

/// Cosine similarity of two vectors, in `f64` to limit rounding error. A zero vector scores 0
/// (the formula would divide by zero). Negative values are clamped to 0, so that scores keep
/// the published range from zero to one.
fn cosine(left: &[f32], right: &[f32]) -> f64 {
    let mut dot = 0.0_f64;
    let mut left_norm = 0.0_f64;
    let mut right_norm = 0.0_f64;
    for (&a, &b) in left.iter().zip(right) {
        let a = f64::from(a);
        let b = f64::from(b);
        dot += a * b;
        left_norm += a * a;
        right_norm += b * b;
    }
    if left_norm == 0.0 || right_norm == 0.0 {
        return 0.0;
    }
    (dot / (left_norm.sqrt() * right_norm.sqrt())).clamp(0.0, 1.0)
}
