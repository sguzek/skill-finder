use skill_finder::{search, snapshot::SkillRecord};

fn record(
    name: &str,
    file: &str,
    embedding: Vec<f32>,
    nested: bool,
    duplicate: bool,
) -> SkillRecord {
    SkillRecord {
        name: name.into(),
        description: "Description".into(),
        file: file.into(),
        embedding_text: "normalized debug text".into(),
        embedding,
        nested,
        duplicate,
        agent: None,
    }
}

#[test]
fn ranks_cosine_similarity_including_nested_and_duplicate_records() {
    // Classification flags do not hide records, and cosine scores define order.
    let records = vec![
        record(
            "orthogonal",
            "/skills/o/SKILL.md",
            vec![0.0, 1.0],
            false,
            false,
        ),
        record("match", "/skills/m/SKILL.md", vec![2.0, 0.0], true, true),
    ];
    let ranked = search::rank(&[1.0, 0.0], &records, 10).unwrap();
    assert_eq!(
        ranked
            .iter()
            .map(|item| item.name.as_str())
            .collect::<Vec<_>>(),
        ["match", "orthogonal"]
    );
    assert_eq!(ranked[0].score, 1.0);
    assert_eq!(ranked[0].file, "/skills/m/SKILL.md");
    assert_eq!(
        serde_json::to_string(&ranked[0]).unwrap(),
        r#"{"skill_name":"match","skill_description_and_activation":"Description","skill_file_location":"/skills/m/SKILL.md","query_skill_similarity_score":1.0}"#
    );
}

#[test]
fn cosine_ranks_by_direction_independent_of_vector_length() {
    // A long vector with a larger dot product loses to the more aligned direction.
    let records = [
        record(
            "long",
            "/skills/long/SKILL.md",
            vec![20.0, 20.0],
            false,
            false,
        ),
        record(
            "aligned",
            "/skills/aligned/SKILL.md",
            vec![2.0, 0.0],
            false,
            false,
        ),
    ];
    let results = search::rank(&[5.0, 0.0], &records, 2).unwrap();
    assert_eq!(results[0].name, "aligned");
    assert_eq!(results[0].score, 1.0);
    assert_eq!(results[1].name, "long");
    assert!((results[1].score - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-6);
}

#[test]
fn sorts_ties_by_name_then_file_before_applying_the_cap() {
    // The cap selects the first records in bytewise tie order, even within a split group.
    let records = vec![
        record("Zed", "C:/skills/z/SKILL.md", vec![1.0], false, false),
        record("Amy", "C:/skills/z/SKILL.md", vec![1.0], false, false),
        record("Amy", "C:/skills/a/SKILL.md", vec![1.0], false, false),
        record("Bea", "C:/skills/b/SKILL.md", vec![1.0], false, false),
    ];
    let ranked = search::rank(&[1.0], &records, 3).unwrap();
    assert_eq!(
        ranked
            .iter()
            .map(|item| item.file.as_str())
            .collect::<Vec<_>>(),
        [
            "C:/skills/a/SKILL.md",
            "C:/skills/z/SKILL.md",
            "C:/skills/b/SKILL.md"
        ]
    );
}

#[test]
fn keeps_the_full_first_tie_group_then_fills_the_next_slot_by_name() {
    // A cap crossing two score groups preserves all higher matches and the earliest next tie.
    let records = vec![
        record(
            "Four",
            "C:/skills/four/SKILL.md",
            vec![0.8, 0.6],
            false,
            false,
        ),
        record(
            "Delta",
            "C:/skills/delta/SKILL.md",
            vec![1.0, 0.0],
            false,
            false,
        ),
        record(
            "Charlie",
            "C:/skills/charlie/SKILL.md",
            vec![1.0, 0.0],
            false,
            false,
        ),
        record(
            "Alpha",
            "C:/skills/alpha/SKILL.md",
            vec![1.0, 0.0],
            false,
            false,
        ),
        record(
            "Echo",
            "C:/skills/echo/SKILL.md",
            vec![0.8, 0.6],
            false,
            false,
        ),
        record(
            "Bravo",
            "C:/skills/bravo/SKILL.md",
            vec![1.0, 0.0],
            false,
            false,
        ),
        record(
            "Three",
            "C:/skills/three/SKILL.md",
            vec![0.8, 0.6],
            false,
            false,
        ),
    ];
    let ranked = search::rank(&[1.0, 0.0], &records, 5).unwrap();
    assert_eq!(
        ranked
            .iter()
            .map(|item| item.name.as_str())
            .collect::<Vec<_>>(),
        ["Alpha", "Bravo", "Charlie", "Delta", "Echo"]
    );
}

#[test]
fn returns_empty_catalog_and_zero_vector_scores_without_thresholding() {
    // Empty catalogs remain valid, and zero vectors produce retained zero-score results.
    assert!(search::rank(&[1.0], &[], 5).unwrap().is_empty());
    let ranked = search::rank(
        &[0.0],
        &[record("zero", "z/SKILL.md", vec![0.0], false, false)],
        1,
    )
    .unwrap();
    assert_eq!(ranked[0].score, 0.0);
}

#[test]
fn rejects_nonfinite_or_mismatched_vectors_without_panicking() {
    // Invalid dimensions and nonfinite values are reported before cosine arithmetic.
    let bad_dim = [record("bad", "b/SKILL.md", vec![1.0, 2.0], false, false)];
    assert!(search::rank(&[1.0], &bad_dim, 1).is_err());
    let bad_value = [record("bad", "b/SKILL.md", vec![f32::NAN], false, false)];
    assert!(search::rank(&[1.0], &bad_value, 1).is_err());
    assert!(search::rank(&[f32::INFINITY], &[], 1).is_err());
}

#[test]
fn handles_large_finite_components_with_a_finite_score() {
    // f64 accumulation keeps large f32 inputs finite and the public score bounded.
    let rows = [record(
        "large",
        "l/SKILL.md",
        vec![f32::MAX, f32::MAX],
        false,
        false,
    )];
    let ranked = search::rank(&[f32::MAX, f32::MAX], &rows, 1).unwrap();
    assert_eq!(ranked[0].score, 1.0);
}

#[test]
fn literal_names_match_complete_words_case_and_unicode_equivalents() {
    // NFC and Unicode lowercase allow equivalent spellings while requiring full boundaries.
    for (query, name, expected) in [
        ("rust-testing", "rust-testing", true),
        ("please use rust-testing today", "rust-testing", true),
        ("RUST-Testing", "rust-testing", true),
        ("cafe\u{301}", "café", true),
        ("rust-testing-extra", "rust-testing", false),
        ("xrust-testing", "rust-testing", false),
        ("rust-testing2", "rust-testing", false),
        ("rust\u{301}-testing", "rust", false),
        ("rust_testing", "rust", false),
        ("xa a a", "a a", true),
        ("use `rust/testing` now", "rust/testing", true),
        ("use @rust:testing now", "rust:testing", true),
    ] {
        assert_eq!(
            search::literal_name_match(query, name),
            expected,
            "{query:?} / {name:?}"
        );
    }
}

#[test]
fn rank_query_prioritizes_literal_names_before_semantic_scores() {
    // A low scoring literal name leads while its returned score stays cosine similarity.
    let records = [
        record("other", "other/SKILL.md", vec![1.0, 0.0], false, false),
        record("rust-testing", "rust/SKILL.md", vec![0.0, 1.0], true, true),
    ];
    let ranked = search::rank_query("please use RUST-TESTING", &[1.0, 0.0], &records, 1).unwrap();
    assert_eq!(ranked[0].file, "rust/SKILL.md");
    assert_eq!(ranked[0].score, 0.0);
}

#[test]
fn rank_query_keeps_same_name_paths_and_fills_from_semantic_order() {
    // Distinct files remain distinct and the cap fills after literal matches.
    let records = [
        record("tool", "z/tool.md", vec![1.0], false, false),
        record("tool", "a/tool.md", vec![0.5], false, false),
        record("semantic", "semantic.md", vec![1.0], false, false),
    ];
    let ranked = search::rank_query("tool", &[1.0], &records, 3).unwrap();
    assert_eq!(
        ranked.iter().map(|r| r.file.as_str()).collect::<Vec<_>>(),
        ["a/tool.md", "z/tool.md", "semantic.md"]
    );
}

#[test]
fn merges_by_file_using_max_score_any_literal_priority_and_stable_order() {
    // Batch order and duplicates do not affect max score, literal priority, or bytewise ties.
    let first = vec![
        search::SearchResult {
            agent: None,
            name: "beta".into(),
            description: "d".into(),
            file: "b".into(),
            score: 0.9,
        },
        search::SearchResult {
            agent: None,
            name: "alpha".into(),
            description: "d".into(),
            file: "a".into(),
            score: 0.7,
        },
    ];
    let second = vec![
        search::SearchResult {
            agent: None,
            name: "beta".into(),
            description: "d".into(),
            file: "b".into(),
            score: 0.2,
        },
        search::SearchResult {
            agent: None,
            name: "zeta".into(),
            description: "d".into(),
            file: "z".into(),
            score: 1.0,
        },
    ];
    let merged = search::merge_results(vec![
        ("alpha".into(), first.clone()),
        ("beta".into(), second.clone()),
    ]);
    assert_eq!(
        merged.iter().map(|r| r.file.as_str()).collect::<Vec<_>>(),
        ["b", "a", "z"]
    );
    assert_eq!(merged[0].score, 0.9);
    let reversed = search::merge_results(vec![
        ("beta".into(), second),
        ("alpha".into(), first.clone()),
    ]);
    assert_eq!(merged, reversed);
    let single = search::merge_results(vec![("alpha".into(), first.clone())]);
    let repeated = search::merge_results(vec![
        ("alpha".into(), first.clone()),
        ("alpha".into(), first.clone()),
    ]);
    assert_eq!(repeated, single);
    assert_eq!(
        search::merge_results(vec![]),
        Vec::<search::SearchResult>::new()
    );
}

#[test]
fn merge_priority_is_preserved_when_max_score_is_semantic() {
    // Any literal occurrence marks the deduplicated file, even if another occurrence scores higher.
    let batches = vec![
        (
            "semantic".into(),
            vec![search::SearchResult {
                agent: None,
                name: "rust".into(),
                description: "d".into(),
                file: "rust".into(),
                score: 1.0,
            }],
        ),
        (
            "rust".into(),
            vec![search::SearchResult {
                agent: None,
                name: "rust".into(),
                description: "d".into(),
                file: "rust".into(),
                score: 0.1,
            }],
        ),
        (
            "task".into(),
            vec![search::SearchResult {
                agent: None,
                name: "task".into(),
                description: "d".into(),
                file: "task".into(),
                score: 0.8,
            }],
        ),
    ];
    let merged = search::merge_results(batches);
    assert_eq!(
        merged.iter().map(|r| r.file.as_str()).collect::<Vec<_>>(),
        ["rust", "task"]
    );
    assert_eq!(merged[0].score, 1.0);
}

#[test]
fn rank_query_applies_per_call_cap_without_backfill() {
    // Per-query results are capped after literal priority and the merge only receives those rows.
    let records = [
        record("x", "x", vec![1.0], false, false),
        record("y", "y", vec![1.0], false, false),
    ];
    let a = search::rank_query("x", &[1.0], &records, 1).unwrap();
    let b = search::rank_query("y", &[1.0], &records, 1).unwrap();
    assert_eq!(
        search::merge_results(vec![("x".into(), a), ("y".into(), b)]).len(),
        2
    );
}

#[test]
fn merge_keeps_all_results_without_a_global_cap() {
    // Two per-query capped batches can jointly exceed the single-query limit of 100.
    let make_batch = |prefix: &str| {
        let results = (0..100)
            .map(|index| search::SearchResult {
                agent: None,
                name: format!("{prefix}-{index:03}"),
                description: "d".into(),
                file: format!("{prefix}/{index:03}"),
                score: 0.5,
            })
            .collect();
        ("task-only query".into(), results)
    };
    assert_eq!(
        search::merge_results(vec![make_batch("a"), make_batch("b")]).len(),
        200
    );
}
