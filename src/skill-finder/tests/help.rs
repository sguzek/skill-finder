use skill_finder::help;

#[test]
fn help_matcher_ignores_option_values_and_inline_values() {
    // Help-looking glob, description, and path values stay literal while a real flag is recognized.
    let values = [
        "build",
        "--exclude-path",
        "--help",
        "--skills-root",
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
        "--skills-root",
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
fn help_matcher_skips_supported_and_prefixed_path_values() {
    // Supported selectors and unambiguous options consume the following token as their value.
    let values = ["build", "--index-path", "--help", "--index-p", "-h"].map(str::to_owned);
    assert!(!help::requested(&values));

    let new_prefixes = ["build", "--index-p", "-h", "--skills-r", "--help"].map(str::to_owned);
    assert!(!help::requested(&new_prefixes));

    let description_prefix = ["build", "--des", "-h"].map(str::to_owned);
    assert!(!help::requested(&description_prefix));
    let ambiguous_prefix = ["build", "--d", "-h"].map(str::to_owned);
    assert!(help::requested(&ambiguous_prefix));

    let unsupported_scope = ["search", "--description", "-h"].map(str::to_owned);
    assert!(help::requested(&unsupported_scope));
}

#[test]
fn help_matcher_keeps_values_scoped_to_the_command() {
    // Only options accepted by the selected command can shield a help-looking next argument.
    let global_config = ["--config", "-h"].map(str::to_owned);
    assert!(!help::requested(&global_config));

    let build_only = ["search", "--skills-root", "-h"].map(str::to_owned);
    assert!(help::requested(&build_only));
}

#[test]
fn supported_selector_prefixes_keep_help_values_literal() {
    // Supported selector prefixes consume help-looking values.
    for command in ["build", "rebuild", "search", "stats"] {
        for prefix in ["--i", "--in", "--ind", "--inde", "--index"] {
            assert!(help::requested(
                &[command, prefix, "--help"].map(str::to_owned)
            ));
        }
        for prefix in ["--index-n", "--index-p", "--index-pa"] {
            let args = [command, prefix, "--help"].map(str::to_owned);
            assert!(!help::requested(&args), "{command} {prefix}");
        }
    }
    let ambiguous = ["build", "--skill", "--help"].map(str::to_owned);
    assert!(!help::requested(&ambiguous));
}

#[test]
fn global_help_covers_user_commands_and_paths() {
    // Help covers the command interface and keeps internal details out of usage.
    let text = help::render(None);
    for required in [
        "build",
        "rebuild",
        "search",
        "list",
        "stats",
        "--skills-root PATH",
        "--skill-root PATH",
        "SKILL.md",
        "models/",
        "log.name",
        "embedding seconds",
        "--index-path PATH",
        "--description TEXT",
        "--regex PATTERN",
        "--all",
        "--root-only",
        "--config PATH",
        "--top-n N",
        "PowerShell",
        "current working directory",
    ] {
        assert!(normalized(&text).contains(required), "missing {required}");
    }
    for unsupported in [
        "list-model",
        "--skill-index",
        "--output",
        "--out ",
        "BAAI",
        "768",
        "quantized",
        "encoder",
        "provider",
        ".lock",
        "schema",
    ] {
        assert!(!text.contains(unsupported), "unexpected {unsupported}");
    }
}

fn normalized(value: &str) -> String {
    value
        .replace("`\n", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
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
fn rebuild_help_uses_the_existing_index() {
    // Rebuild revisits recorded sources and offers only controls for that index.
    let text = normalized(&help::render(Some("rebuild")));
    assert!(text.contains("Read the source files for skills already in the selected index."));
    assert!(text.contains("Remove missing or invalid skills with a warning."));
    assert!(text.contains("Run skill-finder build to create an index"));
    for option in ["--skills-root", "--discovery-depth", "--exclude-path"] {
        assert!(!text.contains(option), "{option} in rebuild help");
        assert!(help::render(Some("build")).contains(option));
    }
}

#[test]
fn help_has_no_public_model_chooser() {
    // Help keeps model details out of command usage.
    for topic in [None, Some("build"), Some("rebuild"), Some("search")] {
        let text = help::render(topic);
        assert!(!text.contains("--model"), "{text}");
        assert!(!text.contains("jinaai"), "{text}");
    }
}

#[test]
fn stats_help_mentions_the_index_description() {
    // The saved per-index scope note is part of read-only index statistics.
    assert!(help::render(Some("stats")).contains("human description"));
}

#[test]
fn topic_only_accepts_a_leading_command() {
    // Command names inside query text are plain query words.
    let query = ["search", "stats"].map(str::to_owned);
    assert_eq!(help::topic(&query), Some("search"));
    let options = ["--config", "stats.toml", "search", "build"].map(str::to_owned);
    assert_eq!(help::topic(&options), None);
}

#[test]
fn help_fits_a_seventy_column_screen() {
    // Every topic must fit a narrow terminal without relying on the terminal to wrap long rows.
    for topic in [
        None,
        Some("build"),
        Some("rebuild"),
        Some("search"),
        Some("list"),
        Some("stats"),
    ] {
        let rendered = help::render(topic);
        for (number, line) in rendered.lines().enumerate() {
            assert!(
                line.chars().count() <= 70,
                "{topic:?} line {} is {} columns: {line}",
                number + 1,
                line.chars().count()
            );
        }
        assert!(rendered.contains("  --config PATH\n    "));
    }
}

#[test]
fn command_shortcut_help_preserves_literal_values() {
    // A unique command shortcut must use the canonical command's help and value-consuming options.
    let args = ["se", "--help"].map(str::to_owned);
    assert_eq!(help::topic(&args), Some("search"));
    let literal = ["b", "--description", "--help"].map(str::to_owned);
    assert!(!help::requested(&literal));
}

#[test]
fn global_help_lists_migrate_its_prefix_and_its_options() {
    let text = normalized(&help::render(None));
    for required in [
        "migrate",
        "st or m",
        "--agent NAME",
        "--dry-run",
        "--dry-run-json-report",
        "--no-confirm",
        "--exclude",
        "migrate --agent claude,codex --dry-run",
        "search --agent claude",
    ] {
        assert!(text.contains(required), "missing {required}");
    }
}

#[test]
fn migrate_help_shows_usage_options_and_examples_within_seventy_columns() {
    let text = help::render(Some("migrate"));
    assert!(text.contains("Usage: skill-finder migrate SOURCE_OPTIONS [WILDCARD] [options]"));
    let help = normalized(&text);
    assert!(
        help.contains("Select sources with --agent NAME[,NAME...] or repeat --skill-source PATH.")
    );
    assert!(help.contains("skill-finder migrate --agent claude,codex --dry-run"));
    assert!(help.contains("skill-finder migrate --skill-source \"~/skills\" --dry-run"));
    for required in [
        "--regex PATTERN",
        "--skills-root PATH",
        "--skill-source PATH",
        "--force-rebuild",
        "--config PATH",
        "--index-path PATH",
    ] {
        assert!(help.contains(required), "missing {required}");
    }
    assert!(!text.contains("--summary"));
    assert!(!text.contains("--top-n"));
    assert!(normalized(&text).contains("terminal"));
    for line in text.lines() {
        assert!(line.chars().count() <= 70, "{line}");
    }
}

#[test]
fn migrate_shortcut_selects_migrate_help_and_value_options() {
    let args = ["m", "--help"].map(str::to_owned);
    assert_eq!(help::topic(&args), Some("migrate"));
    let literal = ["m", "--agent", "--help"].map(str::to_owned);
    assert!(!help::requested(&literal));
    let flag = ["m", "--dry-run", "--help"].map(str::to_owned);
    assert!(help::requested(&flag));
    let regex = ["migrate", "--regex", "-h"].map(str::to_owned);
    assert!(!help::requested(&regex));
}

#[test]
fn agent_scoped_commands_document_the_agent_option() {
    for command in ["search", "list", "stats"] {
        assert!(
            normalized(&help::render(Some(command))).contains("--agent NAME"),
            "{command}"
        );
    }
    assert!(!help::render(Some("build")).contains("--agent"));
}

#[test]
fn only_migrate_help_lists_persist_plan_with_an_optional_location() {
    let migrate = help::render(Some("migrate"));
    assert!(normalized(&migrate).contains("--persist-plan [PATH]"));
    for command in ["build", "rebuild", "search", "list", "stats"] {
        assert!(
            !help::render(Some(command)).contains("--persist-plan"),
            "{command}"
        );
    }
    assert!(help::render(None).contains("--persist-plan"));
    let literal = ["m", "--persist-plan", "--help"].map(str::to_owned);
    assert!(
        help::requested(&literal),
        "a help flag is never a plan location"
    );
}
