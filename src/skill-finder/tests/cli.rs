use skill_finder::cli::{self, Operation};

fn parse(args: &[&str], redirected: bool) -> Result<cli::Invocation, String> {
    cli::parse(
        args.iter().map(|arg| (*arg).to_owned()).collect(),
        redirected,
    )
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
    assert_eq!(
        parse(&["list-model"], false).unwrap().operation,
        Operation::ListModel
    );
    let search = parse(&["search", "stats", "--debug"], false).unwrap();
    assert_eq!(search.search_args, ["stats", "--debug"]);
    assert!(search.explicit_command);
    let abbreviation = parse(&["reb"], false).unwrap();
    assert_eq!(abbreviation.operation, Operation::Search);
    assert_eq!(abbreviation.search_args, ["reb"]);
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
            "--skill-r",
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
    let old_root_alias = parse(&["rebuild", "--skills-root", "library"], false).unwrap();
    assert_eq!(old_root_alias.skills_root, build.skills_root);
    assert!(parse(&["search", "--summary"], false).is_err());
    assert!(parse(&["stats", "--debug"], false).is_err());
    assert!(parse(&["search", "--skill-root", "skills"], false).is_err());
    assert!(parse(&["search", "--skills-root", "skills"], false).is_err());
    assert!(parse(&["stats", "--skill-root", "skills"], false).is_err());
    assert!(parse(&["stats", "--skills-root", "skills"], false).is_err());
    assert!(parse(&["search", "--model", "small"], false).is_err());
    let ambiguity = parse(&["build", "--s"], false).unwrap_err();
    assert!(ambiguity.contains("ambiguous"), "{ambiguity}");
}

#[test]
fn path_options_aliases_share_normalized_absolute_selection() {
    // Equivalent relative aliases coalesce to one absolute path and differing paths fail early.
    let index = parse(
        &[
            "build",
            "--index-path",
            "target/../index.sqlite",
            "--skill-index",
            "index.sqlite",
            "--index",
            "index.sqlite",
            "--output",
            "index.sqlite",
            "--out",
            "index.sqlite",
        ],
        false,
    )
    .unwrap();
    let expected = std::env::current_dir().unwrap().join("index.sqlite");
    assert_eq!(index.index, Some(expected));
    let conflict = parse(
        &["stats", "--index-path", "one.sqlite", "--out", "two.sqlite"],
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
            "--skill-root",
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
    for command in ["build", "rebuild", "search", "stats", "list-model"] {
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
