#[path = "../src/help.rs"]
mod help;

#[test]
fn help_matcher_ignores_option_values_and_inline_values() {
    // Help-looking glob, description, and path values stay literal while a real flag is recognized.
    let values = [
        "build",
        "--exclude-path",
        "--help",
        "--skill-root",
        "--help",
        "--description",
        "--help",
        "--config",
        "-h",
    ]
    .map(str::to_owned);
    assert!(!help::requested(&values));

    let actual = [
        "search",
        "--model",
        "-h",
        "--config=-h",
        "--index-path",
        "--help",
        "--help",
    ]
    .map(str::to_owned);
    assert!(help::requested(&actual));

    let inline = ["build", "--description=--help"].map(str::to_owned);
    assert!(!help::requested(&inline));
}

#[test]
fn help_matcher_skips_alias_and_prefixed_path_values() {
    // Known index aliases and unambiguous options consume the following token as their value.
    let values = ["build", "--out", "--help", "--skill-i", "-h"].map(str::to_owned);
    assert!(!help::requested(&values));

    let new_prefixes = ["build", "--index-p", "-h", "--skill-r", "--help"].map(str::to_owned);
    assert!(!help::requested(&new_prefixes));

    let description_prefix = ["build", "--des", "-h"].map(str::to_owned);
    assert!(!help::requested(&description_prefix));
    let ambiguous_prefix = ["build", "--d", "-h"].map(str::to_owned);
    assert!(help::requested(&ambiguous_prefix));

    let unsupported_scope = ["search", "--model", "-h"].map(str::to_owned);
    assert!(help::requested(&unsupported_scope));
}

#[test]
fn help_matcher_keeps_values_scoped_to_the_command() {
    // Only options accepted by the selected command can shield a help-looking next argument.
    let global_config = ["--config", "-h"].map(str::to_owned);
    assert!(!help::requested(&global_config));

    let build_only = ["search", "--skill-root", "-h"].map(str::to_owned);
    assert!(help::requested(&build_only));
}

#[test]
fn equivalent_alias_prefixes_keep_help_values_literal() {
    // Multiple spellings of one index selector do not make its prefix ambiguous.
    for command in ["build", "rebuild", "search", "stats"] {
        for prefix in ["--i", "--in", "--ind", "--inde", "--o", "--ou"] {
            let args = [command, prefix, "--help"].map(str::to_owned);
            assert!(!help::requested(&args), "{command} {prefix}");
        }
    }
    let ambiguous = ["build", "--skill", "--help"].map(str::to_owned);
    assert!(help::requested(&ambiguous));
}

#[test]
fn global_help_covers_commands_contracts_and_examples() {
    // Standalone help explains each operation, shared locations, input mode, and common workflows.
    let help = help::render(None);
    for required in [
        "build",
        "rebuild",
        "search",
        "stats",
        "list-model",
        "<executable directory>/models",
        "skill-finder.index.sqlite",
        "Default locations:",
        "Configuration: <executable directory>/skill-finder.toml",
        "Diagnostics:   <selected index file>.state/index.log",
        r"D:\tools\skill-finder\models",
        r"D:\skills\skill-finder.index.sqlite",
        "--config PATH",
        "--index-path PATH",
        "aliases --skill-index, --index, --output, --out",
        "--skill-index",
        "--skill-root PATH",
        "compatibility alias --skills-root",
        "(build, rebuild)",
        "--summary",
        "--description TEXT",
        "Global repository of all skills installed at <actual indexed source root>",
        "If omitted for an existing index, keep its description",
        "supplied text replaces it",
        "--description= clears it",
        "does not affect embeddings or re-embedding decisions",
        "shown by stats and search --debug",
        "--discovery-depth N",
        "--exclude-path GLOB",
        "--top-n N",
        "--debug",
        "0 means unlimited",
        "does not download",
        "values override matching adjacent settings",
        "current working directory",
        "file's directory",
        "Matching folders and their descendants",
        "API failure/retry counts",
        "query subword tokens",
        "does not change ranking",
        "PowerShell",
        r#"skill-finder "rust integration tests""#,
        r#"skill-finder build --description "Approved skills for the platform team; use when relevant.""#,
        r#"skill-finder build --skill-root "D:\team-skills" --index-path "D:\indexes\team.sqlite""#,
        "library can be read-only",
        "| skill-finder",
        "search stats",
    ] {
        assert!(help.contains(required), "missing help content: {required}");
    }
    assert!(help.is_ascii(), "help is plain ASCII text");
}

#[test]
fn focused_help_names_the_requested_command() {
    // Command-specific help gives a focused section while preserving shared options.
    let help = help::render(Some("rebuild"));
    assert!(help.contains("skill-finder rebuild"));
    assert!(!help.contains("--model"));
    assert!(help.contains("--config PATH"));
    assert!(help.contains("--description TEXT"));
}

#[test]
fn help_has_no_public_model_chooser() {
    // Every help topic describes the fixed local encoder without offering a chooser.
    for topic in [None, Some("build"), Some("rebuild"), Some("search")] {
        let text = help::render(topic);
        assert!(!text.contains("--model"), "{text}");
        assert!(text.contains("BAAI/bge-small-en-v1.5"), "{text}");
    }
    let removed = ["build", "--model", "--help"].map(str::to_owned);
    assert!(help::requested(&removed));
    let literal = [
        "build",
        "--description",
        "--model",
        "--exclude-path",
        "--help",
    ]
    .map(str::to_owned);
    assert!(!help::requested(&literal));
}

#[test]
fn stats_help_mentions_the_index_description() {
    // The saved per-index scope note is part of read-only index statistics.
    assert!(help::render(Some("stats")).contains("human description"));
}

#[test]
fn topic_only_accepts_a_leading_command() {
    // Command names appearing in query text are not treated as help topics.
    let query = ["search", "stats"].map(str::to_owned);
    assert_eq!(help::topic(&query), Some("search"));
    let options = ["--config", "stats.toml", "search", "build"].map(str::to_owned);
    assert_eq!(help::topic(&options), None);
}
