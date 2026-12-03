use skill_finder::cli::{self, Operation};

fn parse(args: &[&str], redirected: bool) -> Result<cli::Invocation, String> {
    cli::parse(
        args.iter().map(|arg| (*arg).to_owned()).collect(),
        redirected,
    )
}

#[test]
fn unique_command_shortcuts_select_canonical_operations() {
    // Resolve only the first command word and retain canonical exact-name precedence.
    for (word, expected) in [
        ("b", Operation::Build),
        ("r", Operation::Rebuild),
        ("se", Operation::Search),
        ("st", Operation::Stats),
        ("list", Operation::List),
        ("l", Operation::List),
    ] {
        let invocation = parse(&[word], true).unwrap();
        assert_eq!(invocation.operation, expected, "{word}");
        assert!(invocation.explicit_command, "{word}");
    }
    assert_eq!(parse(&["se", "r"], false).unwrap().search_args, ["r"]);
    assert_eq!(parse(&["python"], false).unwrap().search_args, ["python"]);
}

#[test]
fn ambiguous_command_shortcuts_report_matching_names() {
    // Ambiguous operation prefixes must fail before they can be treated as search input or mutate data.
    {
        let (word, first, second) = ("s", "search", "stats");
        let error = parse(&[word, "--config", "missing.toml"], true).unwrap_err();
        assert!(error.contains("ambiguous"), "{error}");
        assert!(error.contains(first) && error.contains(second), "{error}");
    }
}

#[test]
fn bare_words_select_default_search_but_options_require_command() {
    // Command-like words remain query text unless the first argument is an exact command.
    let invocation = parse(&["python", "code review"], false).unwrap();
    assert_eq!(invocation.operation, Operation::Search);
    assert!(!invocation.explicit_command);
    assert_eq!(invocation.search_args, ["python", "code review"]);
    assert_eq!(
        parse(&["status", "meaning"], false).unwrap().search_args,
        ["status", "meaning"]
    );
    assert!(parse(&["status", "--summary"], false).is_err());

    for args in [&["--debug"][..], &["code", "--debug"][..]] {
        let error = parse(args, false).unwrap_err();
        assert!(error.contains("search"), "{error}");
    }
    assert_eq!(parse(&[], false).unwrap().operation, Operation::Search);
}

#[test]
fn commands_are_full_names_and_options_can_follow_them() {
    // Exact commands dispatch operations, while a command-like word after search stays literal.
    assert_eq!(
        parse(&["build"], false).unwrap().operation,
        Operation::Build
    );
    assert_eq!(
        parse(&["rebuild"], false).unwrap().operation,
        Operation::Rebuild
    );
    assert_eq!(
        parse(&["stats"], false).unwrap().operation,
        Operation::Stats
    );
    assert_eq!(parse(&["list"], false).unwrap().operation, Operation::List);
    let search = parse(&["search", "stats", "--debug"], false).unwrap();
    assert_eq!(search.search_args, ["stats", "--debug"]);
    assert!(search.explicit_command);
    let abbreviation = parse(&["reb"], false).unwrap();
    assert_eq!(abbreviation.operation, Operation::Rebuild);
    assert!(abbreviation.search_args.is_empty());
}

#[test]
fn options_are_scoped_and_unique_prefixes_expand() {
    // Accepted prefixes expand only option names and operation-specific options remain bounded.
    let build = parse(
        &[
            "build",
            "--summ",
            "--discovery-d",
            "3",
            "--exclude-p",
            "tmp/**",
            "--skills-r",
            "library",
        ],
        false,
    )
    .unwrap();
    assert!(build.summary);
    assert_eq!(build.discovery_depth, Some(3));
    assert_eq!(build.exclude_paths, ["tmp/**"]);
    assert_eq!(
        build.skills_root,
        Some(std::env::current_dir().unwrap().join("library"))
    );
    let root_selection = parse(&["rebuild", "--skills-root", "library"], false).unwrap();
    assert_eq!(root_selection.skills_root, build.skills_root);
    assert!(parse(&["search", "--summary"], false).is_err());
    assert!(parse(&["stats", "--debug"], false).is_err());
    assert!(parse(&["search", "--skills-root", "skills"], false).is_err());
    assert!(parse(&["search", "--skills-root", "skills"], false).is_err());
    assert!(parse(&["stats", "--skills-root", "skills"], false).is_err());
    assert!(parse(&["stats", "--skills-root", "skills"], false).is_err());
    assert!(parse(&["search", "--model", "small"], false).is_err());
    let ambiguity = parse(&["build", "--s"], false).unwrap_err();
    assert!(ambiguity.contains("ambiguous"), "{ambiguity}");
}

#[test]
fn repeated_path_options_share_normalized_absolute_selection() {
    // Equivalent relative selections coalesce to one absolute path and differing paths fail early.
    let index = parse(
        &[
            "build",
            "--index-path",
            "target/../index.sqlite",
            "--index-path",
            "index.sqlite",
            "--index-path",
            "index.sqlite",
            "--index-path",
            "index.sqlite",
            "--index-path",
            "index.sqlite",
        ],
        false,
    )
    .unwrap();
    let expected = std::env::current_dir().unwrap().join("index.sqlite");
    assert_eq!(index.index, Some(expected));
    let conflict = parse(
        &[
            "stats",
            "--index-path",
            "one.sqlite",
            "--index-path",
            "two.sqlite",
        ],
        false,
    )
    .unwrap_err();
    assert!(conflict.contains("conflict"), "{conflict}");

    let selectors = parse(
        &["search", "--con", "team.toml", "--index-p=library.sqlite"],
        false,
    )
    .unwrap();
    assert_eq!(
        selectors.config,
        Some(std::env::current_dir().unwrap().join("team.toml"))
    );
    assert_eq!(
        selectors.index,
        Some(std::env::current_dir().unwrap().join("library.sqlite"))
    );
}

#[test]
fn option_values_are_not_prefix_expanded() {
    // Model-looking strings consumed by supported options remain literal values.
    let invocation = parse(&["rebuild", "--description", "--model=small"], false).unwrap();
    assert_eq!(invocation.description.as_deref(), Some("--model=small"));
    let values = parse(
        &[
            "build",
            "--config",
            "--model",
            "--skills-root",
            "--mod",
            "--index-path=--m",
            "--exclude-path",
            "--mode=small",
        ],
        false,
    )
    .unwrap();
    let cwd = std::env::current_dir().unwrap();
    assert_eq!(values.config, Some(cwd.join("--model")));
    assert_eq!(values.skills_root, Some(cwd.join("--mod")));
    assert_eq!(values.index, Some(cwd.join("--m")));
    assert_eq!(values.exclude_paths, ["--mode=small"]);
    assert!(parse(&["rebuild", "--force"], false).is_err());
    assert!(parse(&["rebuild", "--rebuild"], false).is_err());
}

#[test]
fn descriptions_remain_freeform_and_allow_empty_values() {
    // Description text is passed unchanged, including option-like text and an empty clear value.
    let freeform = parse(&["build", "--description", "  prefer -h exactly  "], false).unwrap();
    assert_eq!(
        freeform.description.as_deref(),
        Some("  prefer -h exactly  ")
    );
    let clear = parse(&["rebuild", "--description="], false).unwrap();
    assert_eq!(clear.description.as_deref(), Some(""));
    let option_like = parse(&["build", "--description", "-h"], false).unwrap();
    assert_eq!(option_like.description.as_deref(), Some("-h"));
}

#[test]
fn removed_model_selectors_are_argument_errors() {
    // Every former chooser spelling is rejected for each command, including redirected searches.
    for command in ["build", "rebuild", "search", "stats", "list"] {
        for option in ["--model", "--mode", "--mod", "--mo", "--m"] {
            for redirected in [false, true] {
                assert!(parse(&[command, option, "small"], redirected).is_err());
                assert!(parse(&[command, &format!("{option}=small")], redirected).is_err());
            }
        }
    }
}

#[test]
fn zero_discovery_depth_means_unlimited() {
    // Zero is a valid discovery setting rather than an argument error.
    for command in ["build", "rebuild"] {
        assert_eq!(
            parse(&[command, "--discovery-depth", "0"], false)
                .unwrap()
                .discovery_depth,
            Some(0)
        );
    }
    assert!(parse(&["build", "--discovery-depth", "-1"], false).is_err());
}

#[test]
fn descriptions_are_scoped_and_duplicate_values_must_agree() {
    // Only indexing accepts descriptions; duplicate identical values coalesce and conflicts fail.
    assert!(parse(&["search", "--description", "text"], false).is_err());
    assert!(parse(&["stats", "--description", "text"], false).is_err());
    assert!(parse(&["list-model", "--description", "text"], false).is_err());
    assert!(
        parse(&["build", "--d", "text"], false)
            .unwrap_err()
            .contains("ambiguous")
    );
    let same = parse(
        &["build", "--description", "exact", "--description=exact"],
        false,
    )
    .unwrap();
    assert_eq!(same.description.as_deref(), Some("exact"));
    let conflict = parse(
        &[
            "rebuild",
            "--description",
            "first",
            "--description",
            "second",
        ],
        false,
    )
    .unwrap_err();
    assert!(conflict.contains("conflict"), "{conflict}");
}

#[test]
fn redirected_search_ignores_request_arguments_but_checks_startup_options() {
    // JSON stdin owns query flags and text, but invalid maintenance options fail before dispatch.
    let invocation = parse(
        &[
            "search",
            "ignored",
            "--top-n",
            "8",
            "--debug",
            "--config",
            "team.toml",
        ],
        true,
    )
    .unwrap();
    assert!(invocation.search_args.is_empty());
    assert!(parse(&["search", "--summary"], true).is_err());
    assert!(
        parse(&["build", "--skills-root", "src", "--summary"], true)
            .unwrap()
            .explicit_command
    );
}

#[test]
fn all_search_controls_are_retained_as_protocol_arguments() {
    // Top-N and debug are normalized for the existing request protocol; query values stay exact.
    let invocation = parse(
        &["search", "one", "two words", "--top-n", "7", "--debug"],
        false,
    )
    .unwrap();
    assert_eq!(
        invocation.search_args,
        ["one", "two words", "--top-n", "7", "--debug"]
    );
}

#[test]
fn retired_names_fail_instead_of_expanding_as_shortcuts() {
    // Removed selectors and command names cannot fall through to prefixes or bare search.
    for command in ["build", "rebuild", "search", "list", "stats"] {
        for option in [
            "--skill-index",
            "--index",
            "--output",
            "--out",
            "--skill-root",
        ] {
            assert!(
                parse(&[command, option, "value"], true).is_err(),
                "{command} {option}"
            );
            assert!(parse(&[command, &format!("{option}=value")], true).is_err());
        }
    }
    for command in ["list-", "list-m", "list-model", "list-models"] {
        assert!(
            parse(&[command], true)
                .unwrap_err()
                .contains("not supported")
        );
    }
    assert_eq!(
        parse(&["search", "list-model"], false).unwrap().search_args,
        ["list-model"]
    );
}

fn migrate(extra: &[&str]) -> Result<cli::Invocation, String> {
    let mut args = vec!["migrate", "--agent", "claude"];
    args.extend_from_slice(extra);
    parse(&args, true)
}

#[test]
fn the_letter_m_and_longer_prefixes_select_migrate() {
    for word in ["m", "mi", "migr", "migrate"] {
        let invocation = parse(&[word, "--agent", "claude"], true).unwrap();
        assert_eq!(invocation.operation, Operation::Migrate, "{word}");
        assert!(invocation.explicit_command, "{word}");
    }
}

#[test]
fn migrate_reads_a_comma_list_of_agents_in_order() {
    let invocation = migrate(&[]).unwrap();
    assert_eq!(invocation.agents, ["claude"]);
    let list = parse(&["migrate", "--agent=claude,codex,gemini"], true).unwrap();
    assert_eq!(list.agents, ["claude", "codex", "gemini"]);
}

#[test]
fn migrate_without_an_agent_is_an_argument_error() {
    let error = parse(&["migrate", "--dry-run"], true).unwrap_err();
    assert!(error.contains("--agent"), "{error}");
}

#[test]
fn migrate_rejects_repeated_empty_or_spaced_agent_names() {
    for value in [
        "claude,claude",
        "claude,,codex",
        "claude,",
        ",claude",
        "a b",
        " ",
    ] {
        let error = parse(&["migrate", "--agent", value], true).unwrap_err();
        assert!(error.contains("--agent"), "{value}: {error}");
    }
    let error = parse(&["migrate", "--agent", "claude", "--agent", "codex"], true).unwrap_err();
    assert!(error.contains("comma"), "{error}");
    assert!(parse(&["migrate", "--agent"], true).is_err());
    assert!(parse(&["migrate", "--agent="], true).is_err());
}

#[test]
fn search_list_and_stats_take_exactly_one_agent() {
    for command in ["search", "list", "stats"] {
        let invocation = parse(&[command, "--agent", "claude"], true).unwrap();
        assert_eq!(invocation.agents, ["claude"], "{command}");
        let attached = parse(&[command, "--agent=codex"], true).unwrap();
        assert_eq!(attached.agents, ["codex"], "{command}");
        let error = parse(&[command, "--agent", "claude,codex"], true).unwrap_err();
        assert!(error.contains("one"), "{command}: {error}");
        assert!(parse(&[command, "--agent", "claude", "--agent", "claude"], true).is_err());
        assert!(parse(&[command, "--agent"], true).is_err());
    }
}

#[test]
fn build_and_rebuild_reject_agent_and_name_the_commands_that_accept_it() {
    for command in ["build", "rebuild"] {
        let error = parse(&[command, "--agent", "claude"], true).unwrap_err();
        assert!(
            error.contains("--agent") && error.contains("search"),
            "{error}"
        );
    }
}

#[test]
fn migrate_dry_run_options_imply_and_beat_each_other_by_exact_name() {
    let plain = migrate(&["--dry-run"]).unwrap();
    assert!(plain.dry_run && !plain.dry_run_json);
    let json = migrate(&["--dry-run-json-report"]).unwrap();
    assert!(json.dry_run && json.dry_run_json);
    let prefix = migrate(&["--dry-run-j"]).unwrap();
    assert!(prefix.dry_run && prefix.dry_run_json);
    let both = migrate(&["--dry-run", "--dry-run-json-report"]).unwrap();
    assert!(both.dry_run && both.dry_run_json);
    let error = migrate(&["--dry"]).unwrap_err();
    assert!(error.contains("ambiguous"), "{error}");
    assert!(migrate(&["--dry-run=1"]).is_err());
}

#[test]
fn migrate_regex_exclude_and_confirmation_flags_parse() {
    let invocation = migrate(&["--regex", "^rust-", "--exclude", "--no-confirm"]).unwrap();
    assert_eq!(invocation.regex.as_deref(), Some("^rust-"));
    assert!(invocation.exclude && invocation.no_confirm);
    let prefixed = migrate(&["--reg=^a", "--ex", "--no-c"]).unwrap();
    assert!(prefixed.exclude && prefixed.no_confirm);
    assert!(migrate(&["--regex", "(unclosed"]).is_err());
    let error = migrate(&["--exclude"]).unwrap_err();
    assert!(error.contains("--regex"), "{error}");
    assert!(migrate(&["--regex"]).is_err());
}

#[test]
fn migrate_accepts_location_options_and_rejects_foreign_ones() {
    let invocation = migrate(&[
        "--skills-root",
        "D:/skills",
        "--index-path=i.sqlite",
        "--config",
        "c.toml",
    ])
    .unwrap();
    assert!(invocation.skills_root.is_some() && invocation.index.is_some());
    assert!(invocation.config.is_some());
    for option in [
        "--summary",
        "--description=x",
        "--top-n=3",
        "--debug",
        "--all",
        "--verbose",
        "--discovery-depth=1",
        "--exclude-path=x",
    ] {
        let error = migrate(&[option]).unwrap_err();
        assert!(error.contains("migrate"), "{option}: {error}");
    }
    assert!(migrate(&["extra"]).is_err());
}

#[test]
fn exclude_is_a_prefix_of_exclude_path_for_build_and_rebuild() {
    for command in ["build", "rebuild"] {
        let invocation = parse(&[command, "--exclude", "tmp/*"], true).unwrap();
        assert_eq!(invocation.exclude_paths, ["tmp/*"], "{command}");
        assert!(!invocation.exclude, "{command}");
    }
}

#[test]
fn migrate_only_options_are_rejected_elsewhere() {
    for command in ["build", "rebuild", "search", "list", "stats"] {
        for option in [
            "--dry-run",
            "--dry-run-json-report",
            "--no-confirm",
            "--persist-plan",
        ] {
            let error = parse(&[command, option], true).unwrap_err();
            assert!(
                error.contains(option) && error.contains("migrate"),
                "{command} {option}: {error}"
            );
        }
    }
    assert!(parse(&["search", "--exclude"], true).is_err());
    assert!(parse(&["list", "--exclude"], true).is_err());
    assert!(parse(&["stats", "--regex", "x"], true).is_err());
    for command in ["search", "list", "stats"] {
        assert!(
            parse(&[command, "--skills-root", "x"], true).is_err(),
            "{command}"
        );
    }
}

#[test]
fn options_without_a_command_name_migrate_too() {
    let error = parse(&["--dry-run"], true).unwrap_err();
    assert!(error.contains("migrate"), "{error}");
}

#[test]
fn persist_plan_is_off_by_default_and_without_a_value_asks_for_the_default_location() {
    assert_eq!(migrate(&[]).unwrap().persist_plan, None);
    assert_eq!(
        migrate(&["--persist-plan"]).unwrap().persist_plan,
        Some(None)
    );
}

#[test]
fn persist_plan_takes_the_next_word_or_an_attached_value_as_its_location() {
    let spaced = migrate(&["--persist-plan", "plan"]).unwrap();
    assert_eq!(spaced.persist_plan, Some(Some("plan".into())));
    let attached = migrate(&["--persist-plan=out.txt"]).unwrap();
    assert_eq!(attached.persist_plan, Some(Some("out.txt".into())));
    let absolute = migrate(&["--persist-plan", "D:/plans/x.json", "--no-confirm"]).unwrap();
    assert_eq!(absolute.persist_plan, Some(Some("D:/plans/x.json".into())));
    assert!(absolute.no_confirm);
}

#[test]
fn persist_plan_does_not_take_a_following_option_as_its_location() {
    let invocation = migrate(&["--persist-plan", "--dry-run"]).unwrap();
    assert_eq!(invocation.persist_plan, Some(None));
    assert!(invocation.dry_run);
}

#[test]
fn persist_plan_accepts_a_unique_prefix_and_composes_with_dry_run() {
    let invocation = migrate(&["--per", "--dry-run-json-report"]).unwrap();
    assert_eq!(invocation.persist_plan, Some(None));
    assert!(invocation.dry_run && invocation.dry_run_json);
}

#[test]
fn persist_plan_with_an_empty_attached_value_is_an_argument_error() {
    let error = migrate(&["--persist-plan="]).unwrap_err();
    assert!(error.contains("--persist-plan"), "{error}");
}
