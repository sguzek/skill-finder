use skill_finder::{
    search::{self, SearchResult},
    snapshot::SkillRecord,
};

const NONFINITE_QUERY: &str =
    "The query embedding contains a nonfinite value. Retry the search with a valid embedding.";
const DIMENSION: &str = "A skill embedding has a different dimension from the query. Rebuild the index with the configured embedding model.";
const NONFINITE_RECORD: &str = "A skill embedding contains a nonfinite value. Rebuild the index with the configured embedding model.";

fn record(name: &str, file: &str, embedding: Vec<f32>) -> SkillRecord {
    SkillRecord {
        name: name.into(),
        description: "Description".into(),
        file: file.into(),
        embedding_text: "text".into(),
        embedding,
        nested: false,
        duplicate: false,
        agent: None,
    }
}

fn result(name: &str, file: &str, score: f64) -> SearchResult {
    SearchResult {
        name: name.into(),
        description: "Description".into(),
        file: file.into(),
        score,
        agent: None,
    }
}

fn names(results: &[SearchResult]) -> Vec<&str> {
    results.iter().map(|item| item.name.as_str()).collect()
}

#[test]
fn rank_rejects_a_nonfinite_query_with_the_query_message() {
    // A nonfinite query fails even when every record would also fail.
    let records = vec![record("bad", "C:/a/SKILL.md", vec![1.0, 2.0, 3.0])];
    let error = search::rank(&[f32::NAN, 0.0], &records, 5).unwrap_err();
    assert_eq!(error, NONFINITE_QUERY);
}

#[test]
fn rank_checks_the_query_before_an_empty_record_list() {
    // A nonfinite query fails even with no records to rank.
    let error = search::rank(&[f32::INFINITY], &[], 5).unwrap_err();
    assert_eq!(error, NONFINITE_QUERY);
}

#[test]
fn rank_accepts_an_empty_record_list() {
    // No records and a finite query give an empty ranking.
    assert!(search::rank(&[1.0, 0.0], &[], 5).unwrap().is_empty());
}

#[test]
fn rank_rejects_a_record_with_a_different_dimension() {
    // A record of another size is rejected with the rebuild message.
    let records = vec![record("short", "C:/a/SKILL.md", vec![1.0])];
    let error = search::rank(&[1.0, 0.0], &records, 5).unwrap_err();
    assert_eq!(error, DIMENSION);
}

#[test]
fn rank_rejects_a_nonfinite_record_of_the_right_dimension() {
    // A right-sized record with an infinite value is rejected with the nonfinite message.
    let records = vec![record("inf", "C:/a/SKILL.md", vec![f32::INFINITY, 0.0])];
    let error = search::rank(&[1.0, 0.0], &records, 5).unwrap_err();
    assert_eq!(error, NONFINITE_RECORD);
}

#[test]
fn rank_reports_the_dimension_message_before_the_nonfinite_message_for_one_record() {
    // A record that is both the wrong size and nonfinite reports the size problem first.
    let records = vec![record("both", "C:/a/SKILL.md", vec![f32::NAN])];
    let error = search::rank(&[1.0, 0.0], &records, 5).unwrap_err();
    assert_eq!(error, DIMENSION);
}

#[test]
fn rank_reports_a_later_bad_record_after_earlier_good_records() {
    // Validation covers every record, so a bad later record fails the whole ranking.
    let records = vec![
        record("good", "C:/a/SKILL.md", vec![1.0, 0.0]),
        record("bad", "C:/b/SKILL.md", vec![f32::NAN, 0.0]),
    ];
    let error = search::rank(&[1.0, 0.0], &records, 5).unwrap_err();
    assert_eq!(error, NONFINITE_RECORD);
}

#[test]
fn rank_orders_by_score_then_applies_the_cap() {
    // The cap keeps the two best scores after ordering.
    let records = vec![
        record("low", "C:/a/SKILL.md", vec![0.0, 1.0]),
        record("high", "C:/b/SKILL.md", vec![1.0, 0.0]),
        record("mid", "C:/c/SKILL.md", vec![1.0, 1.0]),
    ];
    let ranked = search::rank(&[1.0, 0.0], &records, 2).unwrap();
    assert_eq!(names(&ranked), ["high", "mid"]);
}

#[test]
fn rank_with_a_zero_cap_returns_no_results() {
    // A cap of zero removes every ranked result.
    let records = vec![record("only", "C:/a/SKILL.md", vec![1.0, 0.0])];
    assert!(search::rank(&[1.0, 0.0], &records, 0).unwrap().is_empty());
}

#[test]
fn rank_keeps_all_results_when_the_cap_exceeds_the_record_count() {
    // A cap larger than the record count keeps every record.
    let records = vec![
        record("a", "C:/a/SKILL.md", vec![1.0, 0.0]),
        record("b", "C:/b/SKILL.md", vec![0.0, 1.0]),
    ];
    let ranked = search::rank(&[1.0, 0.0], &records, 50).unwrap();
    assert_eq!(names(&ranked), ["a", "b"]);
}

#[test]
fn merge_keeps_the_higher_score_when_a_later_query_scores_higher() {
    // A later, higher score replaces the earlier score for the same file.
    let merged = search::merge_results(vec![
        ("first".into(), vec![result("skill", "C:/a/SKILL.md", 0.2)]),
        ("second".into(), vec![result("skill", "C:/a/SKILL.md", 0.9)]),
    ]);
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].score, 0.9);
}

#[test]
fn merge_keeps_the_first_score_when_a_later_query_scores_lower() {
    // A later, lower score never replaces a higher earlier score.
    let merged = search::merge_results(vec![
        ("first".into(), vec![result("skill", "C:/a/SKILL.md", 0.8)]),
        ("second".into(), vec![result("skill", "C:/a/SKILL.md", 0.3)]),
    ]);
    assert_eq!(merged[0].score, 0.8);
}

#[test]
fn merge_keeps_an_equal_score_unchanged() {
    // An equal later score leaves the stored result as it was.
    let merged = search::merge_results(vec![
        ("first".into(), vec![result("skill", "C:/a/SKILL.md", 0.5)]),
        ("second".into(), vec![result("other", "C:/a/SKILL.md", 0.5)]),
    ]);
    assert_eq!(merged[0].name, "skill");
    assert_eq!(merged[0].score, 0.5);
}

#[test]
fn merge_marks_a_file_literal_when_any_query_names_it() {
    // A literal name match from a later query puts the file ahead of a higher score.
    let merged = search::merge_results(vec![
        (
            "unrelated words".into(),
            vec![result("Rust", "C:/a/SKILL.md", 0.9)],
        ),
        (
            "review Rust code".into(),
            vec![result("Rust", "C:/a/SKILL.md", 0.1)],
        ),
        ("other".into(), vec![result("Zed", "C:/b/SKILL.md", 0.95)]),
    ]);
    assert_eq!(names(&merged), ["Rust", "Zed"]);
}

#[test]
fn merge_keeps_a_literal_match_from_the_first_query() {
    // The literal flag survives when a later query for the same file is not literal.
    let merged = search::merge_results(vec![
        (
            "review Rust code".into(),
            vec![result("Rust", "C:/a/SKILL.md", 0.1)],
        ),
        (
            "unrelated".into(),
            vec![result("Rust", "C:/a/SKILL.md", 0.2)],
        ),
        ("other".into(), vec![result("Zed", "C:/b/SKILL.md", 0.95)]),
    ]);
    assert_eq!(names(&merged), ["Rust", "Zed"]);
}

#[test]
fn merge_orders_non_literal_results_by_score() {
    // Without literal matches, higher scores come first.
    let merged = search::merge_results(vec![(
        "query".into(),
        vec![
            result("low", "C:/a/SKILL.md", 0.1),
            result("high", "C:/b/SKILL.md", 0.9),
        ],
    )]);
    assert_eq!(names(&merged), ["high", "low"]);
}

#[test]
fn merge_breaks_equal_scores_by_name_then_file() {
    // Equal scores fall back to name, then file, in bytewise order.
    let merged = search::merge_results(vec![(
        "query".into(),
        vec![
            result("Zed", "C:/a/SKILL.md", 0.5),
            result("Amy", "C:/z/SKILL.md", 0.5),
            result("Amy", "C:/b/SKILL.md", 0.5),
        ],
    )]);
    let files: Vec<&str> = merged.iter().map(|item| item.file.as_str()).collect();
    assert_eq!(names(&merged), ["Amy", "Amy", "Zed"]);
    assert_eq!(files, ["C:/b/SKILL.md", "C:/z/SKILL.md", "C:/a/SKILL.md"]);
}

#[test]
fn merge_of_no_batches_returns_no_results() {
    // An empty batch list merges to an empty list.
    assert!(search::merge_results(Vec::new()).is_empty());
}

#[test]
fn merge_of_empty_result_lists_returns_no_results() {
    // Batches with no results merge to an empty list.
    let merged = search::merge_results(vec![("query".into(), Vec::new())]);
    assert!(merged.is_empty());
}
