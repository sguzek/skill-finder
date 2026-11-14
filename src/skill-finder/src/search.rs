//! Deterministic cosine ranking for a validated skill snapshot.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

/// One ranked skill returned by the finder protocol.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct SearchResult {
    /// Skill's display name.
    pub name: String,
    /// Short searchable description.
    pub description: String,
    /// Published file path to the source skill file.
    pub file: String,
    /// Cosine similarity, clamped to the inclusive range from zero to one.
    pub score: f64,
}

/// Ranks every record by cosine similarity, then applies the requested result cap.
pub fn rank(
    query: &[f32],
    records: &[crate::snapshot::SkillRecord],
    top_n: usize,
) -> Result<Vec<SearchResult>, String> {
    if query.iter().any(|value| !value.is_finite()) {
        return Err("The query embedding contains a nonfinite value. Retry the search with a valid embedding.".into());
    }
    let mut results = Vec::with_capacity(records.len());
    for record in records {
        if record.embedding.len() != query.len() {
            return Err("A skill embedding has a different dimension from the query. Rebuild the index with the configured embedding model.".into());
        }
        if record.embedding.iter().any(|value| !value.is_finite()) {
            return Err("A skill embedding contains a nonfinite value. Rebuild the index with the configured embedding model.".into());
        }
        results.push(SearchResult {
            name: record.name.clone(),
            description: record.description.clone(),
            file: record.file.clone(),
            score: cosine(query, &record.embedding),
        });
    }
    results.sort_by(|left, right| {
        right
            .score
            .total_cmp(&left.score)
            .then_with(|| left.name.as_bytes().cmp(right.name.as_bytes()))
            .then_with(|| left.file.as_bytes().cmp(right.file.as_bytes()))
    });
    results.truncate(top_n);
    Ok(results)
}

/// Ranks all records with literal skill-name matches before semantic results.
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
    results.sort_by(|(left, left_literal), (right, right_literal)| {
        right_literal
            .cmp(left_literal)
            .then_with(|| right.score.total_cmp(&left.score))
            .then_with(|| left.name.as_bytes().cmp(right.name.as_bytes()))
            .then_with(|| left.file.as_bytes().cmp(right.file.as_bytes()))
    });
    results.truncate(top_n);
    Ok(results.into_iter().map(|(result, _)| result).collect())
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

fn is_name_char(value: char) -> bool {
    static NAME_CHAR: OnceLock<Regex> = OnceLock::new();
    let matcher = NAME_CHAR.get_or_init(|| Regex::new(r"\A[\p{L}\p{N}\p{M}_:-]\z").unwrap());
    matcher.is_match(value.encode_utf8(&mut [0; 4]))
}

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
/// Each batch is assumed to contain results from the same published snapshot;
/// there is no global result cap or backfill after deduplication.
pub fn merge_results(batches: Vec<(String, Vec<SearchResult>)>) -> Vec<SearchResult> {
    let mut merged: HashMap<String, (SearchResult, bool)> = HashMap::new();
    for (query, results) in batches {
        for result in results {
            let literal = literal_name_match(&query, &result.name);
            match merged.get_mut(&result.file) {
                Some((current, is_literal)) => {
                    *is_literal |= literal;
                    if result.score.total_cmp(&current.score).is_gt() {
                        current.score = result.score;
                    }
                }
                None => {
                    merged.insert(result.file.clone(), (result, literal));
                }
            }
        }
    }
    let mut results = merged.into_values().collect::<Vec<_>>();
    results.sort_by(|(left, left_literal), (right, right_literal)| {
        right_literal
            .cmp(left_literal)
            .then_with(|| right.score.total_cmp(&left.score))
            .then_with(|| left.name.as_bytes().cmp(right.name.as_bytes()))
            .then_with(|| left.file.as_bytes().cmp(right.file.as_bytes()))
    });
    results.into_iter().map(|(result, _)| result).collect()
}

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
