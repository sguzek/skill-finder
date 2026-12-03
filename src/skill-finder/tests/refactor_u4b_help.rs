use skill_finder::help;

#[test]
fn resolve_command_rejects_removed_list_subcommands_with_the_full_message() {
    let error = help::resolve_command("list-model").unwrap_err();
    assert_eq!(
        error,
        "The `list-model` command is not supported. Run `skill-finder --help` for available commands."
    );
}

#[test]
fn resolve_command_treats_an_empty_word_as_no_command() {
    assert_eq!(help::resolve_command(""), Ok(None));
}

#[test]
fn resolve_command_returns_an_exact_command_name() {
    assert_eq!(help::resolve_command("rebuild"), Ok(Some("rebuild")));
    assert_eq!(help::resolve_command("list"), Ok(Some("list")));
}

#[test]
fn resolve_command_returns_none_for_a_word_that_is_no_command_prefix() {
    assert_eq!(help::resolve_command("query"), Ok(None));
    assert_eq!(help::resolve_command("x"), Ok(None));
}

#[test]
fn resolve_command_returns_the_only_command_that_starts_with_the_word() {
    assert_eq!(help::resolve_command("re"), Ok(Some("rebuild")));
    assert_eq!(help::resolve_command("m"), Ok(Some("migrate")));
}

#[test]
fn resolve_command_reports_every_candidate_for_an_ambiguous_shortcut() {
    let error = help::resolve_command("s").unwrap_err();
    assert!(
        error.contains("`s` is ambiguous: search, stats."),
        "{error}"
    );
}
