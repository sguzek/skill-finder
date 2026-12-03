use skill_finder::maintenance::scope_counts;

fn pool() -> Vec<Option<&'static str>> {
    vec![
        None,
        None,
        Some("codex"),
        Some("claude"),
        Some("claude"),
        None,
    ]
}

fn expected(pairs: &[(&str, usize)]) -> Vec<(String, usize)> {
    pairs.iter().map(|(n, c)| ((*n).to_owned(), *c)).collect()
}

#[test]
fn counts_every_scope_with_global_first_and_agents_sorted() {
    assert_eq!(
        scope_counts(pool(), None),
        expected(&[("global", 3), ("claude", 2), ("codex", 1)])
    );
}

#[test]
fn an_agent_selection_reports_only_global_and_that_agent() {
    assert_eq!(
        scope_counts(pool(), Some("claude")),
        expected(&[("global", 3), ("claude", 2)])
    );
}

#[test]
fn a_selected_agent_without_records_reports_a_zero_count() {
    assert_eq!(
        scope_counts(pool(), Some("gemini")),
        expected(&[("global", 3), ("gemini", 0)])
    );
}

#[test]
fn scopes_without_records_are_left_out_when_no_agent_is_selected() {
    assert_eq!(
        scope_counts(vec![Some("codex")], None),
        expected(&[("codex", 1)])
    );
    assert!(scope_counts(Vec::new(), None).is_empty());
}

#[test]
fn an_agent_selection_on_an_empty_index_reports_zero_for_both_scopes() {
    assert_eq!(
        scope_counts(Vec::new(), Some("claude")),
        expected(&[("global", 0), ("claude", 0)])
    );
}
