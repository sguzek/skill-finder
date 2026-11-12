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
    assert!(
        serde_json::to_value(&ranked[0])
            .unwrap()
            .get("embedding_text")
            .is_none()
    );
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
