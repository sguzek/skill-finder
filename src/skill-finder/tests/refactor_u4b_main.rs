use std::process::{Command, Output, Stdio};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_skill-finder"))
        .env("SKILL_FINDER_LANG", "en")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("the skill-finder binary should start")
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn an_ambiguous_command_shortcut_fails_with_exit_two_even_when_help_is_requested() {
    let output = run(&["s", "--help"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        text(&output).starts_with("Failed: The command shortcut `s` is ambiguous: search, stats."),
        "{}",
        text(&output)
    );
}

#[test]
fn a_build_option_error_is_a_plain_failed_line_with_exit_two() {
    let output = run(&["build", "--bogus"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        text(&output).starts_with("Failed: The option `--bogus` is not supported by `build`."),
        "{}",
        text(&output)
    );
}

#[test]
fn a_migrate_option_error_is_a_plain_failed_line_with_exit_two() {
    let output = run(&["migrate", "--bogus"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        text(&output).starts_with("Failed: The option `--bogus` is not supported by `migrate`."),
        "{}",
        text(&output)
    );
}

#[test]
fn a_search_option_error_is_one_json_error_line_with_exit_two() {
    let output = run(&["search", "--bogus"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        text(&output)
            .starts_with("{\"error\":\"The option `--bogus` is not supported by `search`."),
        "{}",
        text(&output)
    );
}

#[test]
fn redirected_search_option_errors_with_debug_stay_compact() {
    // Redirected input keeps the one-line protocol even when argv fails to parse.
    let output = run(&["search", "--debug", "--bogus"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stderr.is_empty());
    let stdout = text(&output);
    let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(stdout.trim_end(), value.to_string());
    assert_eq!(
        value["error"],
        "The option `--bogus` is not supported by `search`. Remove it or use a supported option. Run `skill-finder search --help` for its options."
    );
}

#[test]
fn options_after_bare_search_text_need_an_explicit_command() {
    // Ordinary first words keep the same option error and output streams.
    for args in [["status", "--json"], ["validate", "--flag"]] {
        let output = run(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stderr.is_empty());
        let expected = serde_json::json!({"error": "Options need an explicit command. Run `skill-finder search` for search options, or choose build, rebuild, list, stats, migrate."});
        assert_eq!(text(&output).trim_end(), expected.to_string());
    }
}

#[test]
fn help_after_bare_search_text_shows_global_help() {
    // A help flag following plain search text does not need an explicit command.
    let output = run(&["validate", "--help"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    assert_eq!(
        text(&output).trim_end(),
        skill_finder::help::render(None).trim_end()
    );
}

#[test]
fn a_real_migrate_without_regex_is_refused_with_exit_two_when_no_terminal_is_attached() {
    let output = run(&["migrate", "--agent", "claude"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        text(&output).starts_with("Failed: Migrate needs a terminal to show its checklist"),
        "{}",
        text(&output)
    );
}

#[test]
fn a_missing_explicit_configuration_is_a_plain_failed_line_with_exit_one_for_build() {
    let output = run(&["build", "--config", "no-such-u4b-config.toml"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output).starts_with("Failed: "), "{}", text(&output));
}

#[test]
fn a_missing_explicit_configuration_is_one_json_error_line_with_exit_one_for_search() {
    let output = run(&["search", "--config", "no-such-u4b-config.toml", "query"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        text(&output).starts_with("{\"error\":"),
        "{}",
        text(&output)
    );
}
