use skill_finder::cli::{self, Invocation, SkillScope};
use std::path::PathBuf;

fn parse(args: &[&str], redirected: bool) -> Result<Invocation, String> {
    cli::parse(
        args.iter().map(|arg| (*arg).to_owned()).collect(),
        redirected,
    )
}

fn current_dir() -> PathBuf {
    std::env::current_dir().expect("current directory")
}

#[test]
fn implicit_search_with_an_option_asks_for_an_explicit_command() {
    let error = parse(&["--top-n", "3"], false).unwrap_err();
    assert!(
        error.contains("Options need an explicit command"),
        "{error}"
    );
}

#[test]
fn bare_words_without_options_are_search_arguments() {
    let invocation = parse(&["hello", "world"], false).unwrap();
    assert_eq!(invocation.search_args, ["hello", "world"]);
    assert!(!invocation.explicit_command);
}

#[test]
fn build_rejects_a_positional_argument_and_names_the_command() {
    let error = parse(&["build", "extra"], false).unwrap_err();
    assert!(
        error.contains("The `build` command does not accept positional arguments here"),
        "{error}"
    );
}

#[test]
fn list_keeps_one_pattern_and_rejects_a_second() {
    let invocation = parse(&["list", "*.md"], false).unwrap();
    assert_eq!(invocation.pattern.as_deref(), Some("*.md"));
    let error = parse(&["list", "a", "b"], false).unwrap_err();
    assert!(
        error.contains("List accepts one wildcard pattern"),
        "{error}"
    );
}

#[test]
fn search_keeps_queries_unless_the_request_is_redirected() {
    assert_eq!(
        parse(&["search", "a", "b"], false).unwrap().search_args,
        ["a", "b"]
    );
    assert!(
        parse(&["search", "a"], true)
            .unwrap()
            .search_args
            .is_empty()
    );
}

#[test]
fn value_option_reads_an_attached_value_or_the_next_word() {
    let attached = parse(&["search", "--config=a.toml"], false).unwrap();
    let next = parse(&["search", "--config", "a.toml"], false).unwrap();
    assert_eq!(attached.config, next.config);
    assert!(attached.config.unwrap().ends_with("a.toml"));
}

#[test]
fn value_option_without_a_value_is_an_argument_error() {
    for args in [&["search", "--config"][..], &["search", "--config="][..]] {
        let error = parse(args, false).unwrap_err();
        assert!(error.contains("needs a value"), "{error}");
    }
}

#[test]
fn value_option_takes_the_next_word_even_when_it_starts_with_a_dash() {
    let invocation = parse(&["search", "--config", "--all"], false).unwrap();
    assert!(invocation.config.unwrap().ends_with("--all"));
    assert_eq!(invocation.scope, None);
}

#[test]
fn flag_option_with_an_attached_value_is_an_argument_error() {
    let error = parse(&["search", "--all=yes"], false).unwrap_err();
    assert!(
        error.contains("The `--all` option does not take a value"),
        "{error}"
    );
}

#[test]
fn description_accepts_an_empty_value_attached_or_as_the_next_word() {
    let attached = parse(&["build", "--description="], false).unwrap();
    assert_eq!(attached.description.as_deref(), Some(""));
    let next = parse(&["build", "--description", ""], false).unwrap();
    assert_eq!(next.description.as_deref(), Some(""));
}

#[test]
fn persist_plan_takes_the_next_word_unless_it_is_an_option() {
    let next_word = parse(
        &[
            "migrate",
            "--agent",
            "claude",
            "--persist-plan",
            "plan.json",
        ],
        false,
    )
    .unwrap();
    assert_eq!(
        next_word.persist_plan,
        Some(Some(PathBuf::from("plan.json")))
    );
    let next_option = parse(
        &[
            "migrate",
            "--agent",
            "claude",
            "--persist-plan",
            "--dry-run",
        ],
        false,
    )
    .unwrap();
    assert_eq!(next_option.persist_plan, Some(None));
    assert!(next_option.dry_run);
}

#[test]
fn persist_plan_given_twice_at_different_locations_is_an_error_too() {
    let error = parse(
        &[
            "migrate",
            "--agent",
            "claude",
            "--persist-plan=a.json",
            "--persist-plan=b.json",
        ],
        false,
    )
    .unwrap_err();
    assert!(error.contains("given more than once"), "{error}");
}

#[test]
fn persist_plan_given_twice_at_the_same_location_is_an_error() {
    let error = parse(
        &[
            "migrate",
            "--agent",
            "claude",
            "--persist-plan=a.json",
            "--persist-plan=a.json",
        ],
        false,
    )
    .unwrap_err();
    assert!(
        error.contains("`--persist-plan` option was given more than once"),
        "{error}"
    );
}

#[test]
fn file_selectors_resolve_against_the_current_directory_and_drop_dot_segments() {
    let base = current_dir();
    let relative = parse(&["search", "--config=./a/../b.toml"], false).unwrap();
    assert_eq!(relative.config, Some(base.join("b.toml")));
    let absolute = format!("--index-path={}/x/./../z.sqlite", base.display());
    let index = parse(&["search", &absolute], false).unwrap();
    assert_eq!(index.index, Some(base.join("z.sqlite")));
}

#[test]
fn a_second_config_path_is_an_error_even_when_it_is_identical() {
    for second in ["--config=b.toml", "--config=a.toml"] {
        let error = parse(&["search", "--config=a.toml", second], false).unwrap_err();
        assert!(
            error.contains("`--config` option was given more than once"),
            "{error}"
        );
    }
}

#[test]
fn a_second_description_is_an_error_even_when_it_is_equal() {
    for second in ["--description=b", "--description=a"] {
        let error = parse(&["build", "--description=a", second], false).unwrap_err();
        assert!(
            error.contains("`--description` option was given more than once"),
            "{error}"
        );
    }
}

#[test]
fn root_only_then_all_is_a_scope_conflict_and_repeating_one_scope_is_not() {
    let error = parse(&["list", "--root-only", "--all"], false).unwrap_err();
    assert!(error.contains("conflict"), "{error}");
    let same = parse(&["list", "--root-only", "--root-only"], false).unwrap();
    assert_eq!(same.scope, Some(SkillScope::RootOnly));
}

#[test]
fn a_second_regex_is_an_error_even_when_it_is_equal() {
    for second in ["--regex=b", "--regex=a"] {
        let error = parse(&["list", "--regex=a", second], false).unwrap_err();
        assert!(
            error.contains("`--regex` option was given more than once"),
            "{error}"
        );
    }
}

#[test]
fn top_n_is_passed_to_the_protocol_unchecked_so_its_errors_match_the_json_request() {
    for value in ["1", "100", "0", "101", "x"] {
        let invocation = parse(&["search", "--top-n", value], false).unwrap();
        assert_eq!(invocation.search_args, ["--top-n", value]);
    }
}

#[test]
fn a_second_top_n_is_an_error_even_when_the_request_is_redirected() {
    for redirected in [false, true] {
        let error = parse(&["search", "--top-n=2", "--top-n=2"], redirected).unwrap_err();
        assert!(
            error.contains("`--top-n` option was given more than once"),
            "{error}"
        );
    }
}

#[test]
fn a_second_discovery_depth_is_an_error_even_when_it_is_equal() {
    let depth = parse(
        &["build", "--discovery-depth=1", "--discovery-depth=1"],
        false,
    )
    .unwrap_err();
    assert!(
        depth.contains("`--discovery-depth` option was given more than once"),
        "{depth}"
    );
}

#[test]
fn top_n_is_not_checked_when_the_request_is_redirected() {
    let invocation = parse(&["search", "--top-n=500"], true).unwrap();
    assert!(invocation.search_args.is_empty());
}

#[test]
fn discovery_depth_must_be_a_nonnegative_integer() {
    let error = parse(&["build", "--discovery-depth=x"], false).unwrap_err();
    assert!(
        error.contains("The discovery depth `x` is invalid"),
        "{error}"
    );
    assert_eq!(
        parse(&["build", "--discovery-depth=0"], false)
            .unwrap()
            .discovery_depth,
        Some(0)
    );
}

#[test]
fn exclude_path_can_repeat_and_keeps_each_value_in_order() {
    let invocation = parse(&["build", "--exclude-path=a", "--exclude-path=b"], false).unwrap();
    assert_eq!(invocation.exclude_paths, ["a", "b"]);
}

#[test]
fn debug_is_kept_as_a_search_argument_unless_the_request_is_redirected() {
    let kept = parse(&["search", "--debug"], false).unwrap();
    assert_eq!(kept.search_args, ["--debug"]);
    let dropped = parse(&["search", "--debug"], true).unwrap();
    assert!(dropped.search_args.is_empty());
}

#[test]
fn verbose_and_summary_set_their_flags() {
    assert!(parse(&["list", "--verbose"], false).unwrap().verbose);
    assert!(parse(&["build", "--summary"], false).unwrap().summary);
}

#[test]
fn migrate_reads_a_comma_list_of_agents_and_other_commands_take_one() {
    let listed = parse(&["migrate", "--agent=claude,codex"], false).unwrap();
    assert_eq!(listed.agents, ["claude", "codex"]);
    let error = parse(&["search", "--agent=claude,codex"], false).unwrap_err();
    assert!(error.contains("takes exactly one agent name"), "{error}");
}

#[test]
fn migrate_agent_list_rejects_a_repeated_name_and_a_spaced_name() {
    let repeated = parse(&["migrate", "--agent=claude,claude"], false).unwrap_err();
    assert!(repeated.contains("is repeated"), "{repeated}");
    let spaced = parse(&["migrate", "--agent=claude, codex"], false).unwrap_err();
    assert!(
        spaced.contains("needs agent names without spaces"),
        "{spaced}"
    );
}

#[test]
fn migrate_dry_run_flag_alone_does_not_set_the_json_report() {
    let invocation = parse(&["migrate", "--agent=claude", "--dry-run"], false).unwrap();
    assert!(invocation.dry_run);
    assert!(!invocation.dry_run_json);
}

#[test]
fn migrate_dry_run_json_report_sets_both_dry_run_flags() {
    let invocation = parse(
        &["migrate", "--agent=claude", "--dry-run-json-report"],
        false,
    )
    .unwrap();
    assert!(invocation.dry_run);
    assert!(invocation.dry_run_json);
}

#[test]
fn migrate_no_confirm_sets_its_flag() {
    let invocation = parse(&["migrate", "--agent=claude", "--no-confirm"], false).unwrap();
    assert!(invocation.no_confirm);
}

#[test]
fn migrate_exclude_requires_a_pattern() {
    let error = parse(&["migrate", "--agent=claude", "--exclude"], false).unwrap_err();
    assert!(error.contains("wildcard or --regex"), "{error}");
    let wildcard = parse(&["migrate", "--agent=claude", "--exclude", "x*"], false).unwrap();
    assert_eq!(wildcard.pattern.as_deref(), Some("x*"));
    assert!(wildcard.exclude);
    let accepted = parse(
        &["migrate", "--agent=claude", "--exclude", "--regex=x"],
        false,
    )
    .unwrap();
    assert!(accepted.exclude);
}

#[test]
fn a_bare_double_dash_is_an_ambiguous_option() {
    let error = parse(&["build", "--"], false).unwrap_err();
    assert!(error.contains("is ambiguous"), "{error}");
}

#[test]
fn a_single_dash_is_not_a_prefix_and_is_an_unsupported_option() {
    let error = parse(&["search", "-"], false).unwrap_err();
    assert!(error.contains("is not supported by `search`"), "{error}");
}

#[test]
fn an_unknown_option_is_unsupported_and_removal_advice_is_given() {
    let error = parse(&["search", "--nope"], false).unwrap_err();
    assert!(error.contains("is not supported by `search`"), "{error}");
    assert!(
        error.contains("Remove it or use a supported option."),
        "{error}"
    );
}

#[test]
fn an_option_of_another_command_names_the_commands_that_accept_it() {
    let error = parse(&["search", "--exclude-path=a"], false).unwrap_err();
    assert!(error.contains("It applies to:"), "{error}");
}

#[test]
fn a_unique_option_prefix_expands_to_the_full_option() {
    let invocation = parse(&["search", "--index-p=x.sqlite"], false).unwrap();
    assert!(invocation.index.unwrap().ends_with("x.sqlite"));
}
