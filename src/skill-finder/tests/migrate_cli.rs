//! Real-process checks of what `migrate` rejects before it reads any folder or input.

use std::{
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

fn run(directory: &Path, input: &[u8], args: &[&str]) -> Output {
    let mut process = Command::new(env!("CARGO_BIN_EXE_skill-finder"))
        .env("SKILL_FINDER_LANG", "en")
        .args(args)
        .current_dir(directory)
        .env_remove("SKILL_ROOT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    process.stdin.take().unwrap().write_all(input).unwrap();
    process.wait_with_output().unwrap()
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn assert_rejected(args: &[&str], needle: &str) {
    let directory = tempfile::tempdir().unwrap();
    let output = run(directory.path(), &[0xff], args);
    assert_eq!(output.status.code(), Some(2), "{args:?}: {}", text(&output));
    let message = text(&output);
    assert!(message.starts_with("Failed: "), "{message}");
    assert!(message.contains(needle), "{args:?}: {message}");
    assert!(output.stderr.is_empty());
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[test]
fn migrate_without_an_agent_exits_two_before_any_read() {
    assert_rejected(&["migrate", "--dry-run"], "--agent");
}

#[test]
fn migrate_with_a_repeated_agent_exits_two() {
    assert_rejected(
        &["migrate", "--agent", "claude,claude", "--dry-run"],
        "claude",
    );
}

#[test]
fn migrate_exclude_without_regex_exits_two() {
    assert_rejected(
        &["migrate", "--agent", "claude", "--exclude", "--dry-run"],
        "--regex",
    );
}

#[test]
fn migrate_with_an_invalid_regex_exits_two() {
    assert_rejected(
        &["migrate", "--agent", "claude", "--regex", "(x", "--dry-run"],
        "--regex",
    );
}

#[test]
fn migrate_dry_prefix_is_ambiguous() {
    assert_rejected(&["migrate", "--agent", "claude", "--dry"], "ambiguous");
}

#[test]
fn migrate_rejects_search_only_options() {
    assert_rejected(&["m", "--agent", "claude", "--top-n", "3"], "--top-n");
}

#[test]
fn migrate_without_regex_or_dry_run_needs_a_terminal_and_never_reads_input() {
    let directory = tempfile::tempdir().unwrap();
    let output = run(
        directory.path(),
        &[0xff, b'y', b'\n'],
        &["migrate", "--agent", "claude", "--skills-root", "root"],
    );
    let message = text(&output);
    assert_eq!(output.status.code(), Some(2), "{message}");
    assert!(
        message.contains("--regex") && message.contains("--dry-run"),
        "{message}"
    );
    assert!(!message.contains("UTF-8"), "{message}");
    assert!(output.stderr.is_empty());
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[test]
fn migrate_help_works_with_bad_input_and_prints_its_usage() {
    let directory = tempfile::tempdir().unwrap();
    let output = run(
        directory.path(),
        &[0xff],
        &["migrate", "--help", "--config", "none.toml"],
    );
    assert_eq!(output.status.code(), Some(0));
    assert!(text(&output).contains("Usage: skill-finder migrate"));
    assert!(output.stderr.is_empty());
    let short = run(directory.path(), &[0xff], &["m", "-h"]);
    assert_eq!(short.stdout, output.stdout);
}

#[test]
fn help_lists_supported_agents_and_default_user_skill_folders() {
    // Both help entry points list the built-in defaults without loading configuration.
    let directory = tempfile::tempdir().unwrap();
    for args in [&["--help"][..], &["migrate", "--help"][..]] {
        let output = run(directory.path(), &[0xff], args);
        assert!(output.status.success());
        let help = text(&output);
        for &(agent, home, _) in skill_finder::migrate::registry::SEED {
            let path = format!("~/{home}/skills");
            assert!(
                help.lines()
                    .any(|line| line.split_whitespace().eq([agent, &path])),
                "{args:?} omitted {agent} {path}"
            );
        }
        assert!(help.contains("Codex also reads ~/.agents/skills"));
        assert!(help.lines().all(|line| line.len() <= 70));
    }
}

#[test]
fn search_with_two_agents_exits_two_with_a_json_error() {
    let directory = tempfile::tempdir().unwrap();
    let output = run(
        directory.path(),
        b"",
        &["search", "--agent", "claude,codex", "q"],
    );
    assert_eq!(output.status.code(), Some(2), "{}", text(&output));
    assert!(text(&output).contains("one"));
}
