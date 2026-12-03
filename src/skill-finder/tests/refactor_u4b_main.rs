use std::process::{Command, Output, Stdio};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_skill-finder"))
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("the skill-finder binary should start")
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn an_unsupported_list_command_fails_with_exit_two_even_when_help_is_requested() {
    let output = run(&["list-model", "--help"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        text(&output).starts_with("Failed: The `list-model` command is not supported."),
        "{}",
        text(&output)
    );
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
