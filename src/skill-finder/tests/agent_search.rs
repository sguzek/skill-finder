use serde_json::json;
use skill_finder::{errors, protocol, search, snapshot::SkillRecord};

fn record(name: &str, agent: Option<&str>, nested: bool, embedding: Vec<f32>) -> SkillRecord {
    SkillRecord {
        name: name.into(),
        description: "d".into(),
        file: format!("D:/skills/{}/{name}/SKILL.md", agent.unwrap_or("global")),
        embedding_text: "d".into(),
        embedding,
        nested,
        duplicate: false,
        agent: agent.map(str::to_owned),
    }
}

fn files(results: &[search::SearchResult]) -> Vec<&str> {
    results.iter().map(|r| r.file.as_str()).collect()
}

fn mixed() -> Vec<SkillRecord> {
    vec![
        record("review", None, false, vec![1.0, 0.0]),
        record("review", Some("claude"), false, vec![0.0, 1.0]),
        record("only-codex", Some("codex"), false, vec![1.0, 0.0]),
        record("plain", None, false, vec![1.0, 0.0]),
    ]
}

fn rank(query: &str, top_n: usize, agent: Option<&str>) -> Vec<search::SearchResult> {
    search::rank_query_selected(query, &[1.0, 0.0], &mixed(), top_n, false, agent).unwrap()
}

#[test]
fn without_an_agent_only_global_records_are_candidates() {
    assert_eq!(
        files(&rank("x", 10, None)),
        [
            "D:/skills/global/plain/SKILL.md",
            "D:/skills/global/review/SKILL.md"
        ]
    );
}

#[test]
fn an_agent_selection_adds_its_records_and_hides_same_named_global_ones() {
    assert_eq!(
        files(&rank("x", 10, Some("claude"))),
        [
            "D:/skills/global/plain/SKILL.md",
            "D:/skills/claude/review/SKILL.md"
        ]
    );
}

#[test]
fn a_record_of_another_agent_is_never_returned() {
    let results = rank("x", 10, Some("claude"));
    assert!(results.iter().all(|r| !r.file.contains("only-codex")));
}

#[test]
fn a_literal_name_that_exists_only_in_another_agents_scope_does_not_match() {
    let results = rank("use only-codex", 10, Some("claude"));
    assert_eq!(results[0].file, "D:/skills/global/plain/SKILL.md");
    assert!(results.iter().all(|r| !r.file.contains("only-codex")));
}

#[test]
fn the_literal_name_match_prefers_the_agent_record_over_the_hidden_global_one() {
    assert_eq!(
        files(&rank("review", 1, Some("claude"))),
        ["D:/skills/claude/review/SKILL.md"]
    );
}

#[test]
fn hidden_global_records_do_not_use_result_slots() {
    assert_eq!(rank("x", 2, Some("claude")).len(), 2);
}

#[test]
fn a_nested_agent_record_does_not_hide_a_global_record_in_root_only_scope() {
    let records = vec![
        record("review", None, false, vec![1.0, 0.0]),
        record("review", Some("claude"), true, vec![0.0, 1.0]),
    ];
    let pick = |root_only| {
        search::rank_query_selected("x", &[1.0, 0.0], &records, 10, root_only, Some("claude"))
            .unwrap()
    };
    assert_eq!(files(&pick(true)), ["D:/skills/global/review/SKILL.md"]);
    assert_eq!(files(&pick(false)), ["D:/skills/claude/review/SKILL.md"]);
}

#[test]
fn an_agent_result_carries_its_agent_and_a_global_result_omits_it() {
    let json = serde_json::to_value(rank("x", 10, Some("claude"))).unwrap();
    assert_eq!(json[0].get("agent"), None);
    assert_eq!(json[1]["agent"], "claude");
}

#[test]
fn a_selected_agent_without_records_selects_the_global_records() {
    assert_eq!(rank("x", 10, Some("gemini")).len(), 2);
}

fn configured() -> Vec<String> {
    vec!["claude".to_owned(), "gemini".to_owned()]
}

#[test]
fn an_agent_name_that_breaks_the_name_pattern_is_unknown_and_lists_indexed_agents() {
    let error = search::check_agent("Bad Name", &mixed(), &configured()).unwrap_err();
    assert_eq!(
        error,
        "The agent \"Bad Name\" is not supported. Use one of: claude, codex, or leave the \"agent\" field out to search global skills only."
    );
    assert_eq!(
        errors::unknown_agent("x", &[]),
        "The agent \"x\" is not supported. Use one of: (none indexed), or leave the \"agent\" field out to search global skills only."
    );
}

#[test]
fn an_agent_with_records_or_a_configured_name_is_accepted() {
    assert!(search::check_agent("codex", &mixed(), &[]).is_ok());
    assert!(search::check_agent("gemini", &mixed(), &configured()).is_ok());
}

#[test]
fn a_well_formed_name_that_is_neither_configured_nor_indexed_is_unknown() {
    let error = search::check_agent("foo", &mixed(), &configured()).unwrap_err();
    assert_eq!(
        error,
        errors::unknown_agent("foo", &["claude".to_owned(), "codex".to_owned()])
    );
}

#[test]
fn a_json_request_can_carry_an_agent() {
    let request =
        protocol::parse_json(&json!({"query":"q","agent":"claude"}).to_string(), 5).unwrap();
    assert_eq!(request.agent.as_deref(), Some("claude"));
    assert_eq!(
        protocol::parse_json(r#"{"query":"q"}"#, 5).unwrap().agent,
        None
    );
}

#[test]
fn a_batch_entry_carries_its_own_agent() {
    let batch = protocol::parse_json_batch(r#"[{"query":"a","agent":"codex"},"b"]"#, 5).unwrap();
    assert_eq!(batch.requests[0].agent.as_deref(), Some("codex"));
    assert_eq!(batch.requests[1].agent, None);
}

#[test]
fn a_non_string_agent_field_is_rejected() {
    let error = protocol::parse_json(r#"{"query":"q","agent":3}"#, 5).unwrap_err();
    assert!(error.contains("agent"), "{error}");
}
