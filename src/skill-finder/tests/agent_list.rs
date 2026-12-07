use skill_finder::{listing::render_list, snapshot::SkillRecord};

fn record(name: &str, agent: Option<&str>, nested: bool) -> SkillRecord {
    SkillRecord {
        name: name.into(),
        description: format!("{name} desc"),
        file: format!("D:/skills/{}/{name}/SKILL.md", agent.unwrap_or("global")),
        embedding_text: "d".into(),
        embedding: vec![1.0],
        nested,
        duplicate: false,
        agent: agent.map(str::to_owned),
    }
}

fn pool() -> Vec<SkillRecord> {
    vec![
        record("review", None, false),
        record("review", Some("claude"), false),
        record("only-codex", Some("codex"), false),
        record("plain", None, false),
        record("deep", Some("claude"), true),
    ]
}

fn list(root_only: bool, verbose: bool, agent: Option<&str>) -> String {
    render_list(&pool(), root_only, verbose, None, None, agent).unwrap()
}

#[test]
fn list_without_an_agent_shows_only_global_records() {
    assert_eq!(list(false, false, None), "plain\nreview\n");
}

#[test]
fn list_with_an_agent_adds_its_records_and_hides_same_named_global_ones() {
    assert_eq!(list(false, false, Some("claude")), "deep\nplain\nreview\n");
    let verbose = list(false, true, Some("claude"));
    assert!(
        verbose.contains("review\treview desc\troot\tD:/skills/claude/review/SKILL.md\tclaude\n")
    );
    assert!(!verbose.contains("D:/skills/global/review"));
}

#[test]
fn list_never_shows_another_agents_records() {
    assert!(!list(false, false, Some("claude")).contains("only-codex"));
}

#[test]
fn verbose_list_has_five_columns_ending_with_the_agent() {
    let text = list(false, true, Some("claude"));
    assert!(text.starts_with("skill\tdescription\ttype\tfile\tagent\n"));
    assert!(text.lines().all(|line| line.split('\t').count() == 5));
    assert!(text.contains("plain\tplain desc\troot\tD:/skills/global/plain/SKILL.md\tglobal\n"));
}

#[test]
fn root_only_listing_filters_before_the_hiding_rule() {
    // The nested agent record does not hide the global one of the same name.
    let records = vec![
        record("review", None, false),
        record("review", Some("claude"), true),
    ];
    let text = render_list(&records, true, false, None, None, Some("claude")).unwrap();
    assert_eq!(text, "review\n");
    let verbose = render_list(&records, true, true, None, None, Some("claude")).unwrap();
    assert!(verbose.ends_with("\tglobal\n"));
}

#[test]
fn name_filters_apply_within_the_agent_selection() {
    let text = render_list(&pool(), false, false, Some("d*"), None, Some("claude")).unwrap();
    assert_eq!(text, "deep\n");
}

#[test]
fn an_agent_that_is_neither_indexed_nor_configured_is_an_error_listing_indexed_agents() {
    let error = render_list(&pool(), false, false, None, None, Some("gemini")).unwrap_err();
    assert!(error.contains("Use one of: claude, codex"), "{error}");
}

#[test]
fn a_malformed_agent_name_is_an_error_listing_indexed_agents() {
    let error = render_list(&pool(), false, false, None, None, Some("Bad")).unwrap_err();
    assert!(error.contains("Use one of: claude, codex"), "{error}");
}
