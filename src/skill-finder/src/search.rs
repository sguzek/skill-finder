//! Deterministic cosine ranking for a validated skill snapshot.

use serde::{Deserialize, Serialize};

/// One ranked skill returned by the finder protocol.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct SearchResult {
    /// Skill's display name.
    pub name: String,
    /// Short searchable description.
    pub description: String,
    /// Relative forward-slash path to the source skill file.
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
