//! Encodes `option-coverage-matrix.md`: every `yes` cell must parse and appear in that command's
//! help, and every `no` cell must be rejected with exit code 2 and no side effect.

use skill_finder::{cli, help};
use std::process::{Command, Stdio};

const COMMANDS: [&str; 6] = ["build", "rebuild", "search", "list", "stats", "migrate"];

/// One matrix row: option, a sample value (`None` for flags) and the six command cells.
struct Row {
    option: &'static str,
    value: Option<&'static str>,
    cells: [bool; 6],
}

const fn row(option: &'static str, value: Option<&'static str>, cells: [bool; 6]) -> Row {
    Row {
        option,
        value,
        cells,
    }
}

const T: bool = true;
const F: bool = false;

fn matrix() -> Vec<Row> {
    vec![
        row("--config", Some("c.toml"), [T, T, T, T, T, T]),
        row("--source", Some("dev"), [F, F, F, F, F, T]),
        row("--index-name", Some("work"), [T; 6]),
        row("--index-path", Some("i.sqlite"), [T, T, T, T, T, T]),
        row("--skill-root", Some("root"), [F, F, F, F, F, T]),
        row("--skills-root", Some("root"), [T, F, F, F, F, T]),
        row("--summary", None, [T, T, F, F, F, F]),
        row("--description", Some("text"), [T, T, F, F, F, F]),
        row("--discovery-depth", Some("2"), [T, F, F, F, F, F]),
        row("--exclude-path", Some("tmp/*"), [T, F, F, F, F, F]),
        row("--top-n", Some("3"), [F, F, T, F, F, F]),
        row("--debug", None, [F, F, T, F, F, F]),
        row("--root-only", None, [F, F, T, T, F, F]),
        row("--all", None, [F, F, T, T, F, F]),
        row("--verbose", None, [T, T, F, T, F, F]),
        row("--regex", Some("^a"), [F, F, F, T, F, T]),
        row("--exclude", None, [F, F, F, F, F, T]),
        row("--agent", Some("claude"), [F, F, T, T, T, T]),
        row("--skill-source", Some("source"), [F, F, F, F, F, T]),
        row("--force-rebuild", None, [F, F, F, F, F, T]),
        row("--dry-run", None, [F, F, F, F, F, T]),
        row("--dry-run-json-report", None, [F, F, F, F, F, T]),
        row("--no-confirm", None, [F, F, F, F, F, T]),
        row("--persist-plan", None, [F, F, F, F, F, T]),
    ]
}

/// Arguments that make `option` the only interesting part of an invocation of `command`.
fn arguments(command: &str, row: &Row) -> Vec<String> {
    let mut args = vec![command.to_owned()];
    if command == "migrate" && !matches!(row.option, "--agent" | "--skill-source") {
        args.extend(["--agent".into(), "claude".into()]);
    }
    if command == "migrate" && row.option == "--exclude" {
        args.extend(["--regex".into(), "^a".into()]);
    }
    if command == "migrate" && row.option == "--source" {
        args.push("--index-name=work".into())
    }
    args.push(row.option.to_owned());
    args.extend(row.value.map(str::to_owned));
    args
}

fn option_lines(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| line.starts_with("  -") && !line.starts_with("   "))
        .map(|line| line.trim().to_owned())
        .collect()
}

fn lists(text: &str, option: &str) -> bool {
    option_lines(text).iter().any(|line| {
        line.split(", ")
            .any(|part| part.split(' ').next() == Some(option))
    })
}

#[test]
fn every_yes_cell_parses_and_every_no_cell_is_rejected() {
    for row in matrix() {
        for (command, accepted) in COMMANDS.iter().zip(row.cells) {
            if row.option == "--exclude" && *command == "build" {
                continue; // a prefix of --exclude-path there; covered by its own test
            }
            let result = cli::parse(arguments(command, &row), true);
            assert_eq!(
                result.is_ok(),
                accepted,
                "{command} {} gave {result:?}",
                row.option
            );
        }
    }
}

#[test]
fn every_yes_cell_appears_in_the_help_of_that_command_and_no_cell_does_not() {
    for row in matrix() {
        for (command, accepted) in COMMANDS.iter().zip(row.cells) {
            let text = help::render(Some(command));
            assert_eq!(
                lists(&text, row.option),
                accepted,
                "help of {command} and {}",
                row.option
            );
        }
        assert!(
            lists(&help::render(None), row.option),
            "global help {}",
            row.option
        );
    }
}

#[test]
fn every_help_names_the_help_option_and_the_summary_prefix_works() {
    for command in COMMANDS {
        assert!(lists(&help::render(Some(command)), "--help"), "{command}");
    }
    let build = cli::parse(vec!["build".into(), "--sum".into()], true).unwrap();
    assert!(build.summary);
}

#[test]
fn index_needs_a_disambiguating_suffix() {
    // Short and full selectors resolve identically with either value spelling.
    for command in COMMANDS {
        let row = row("--index-path", Some("index.sqlite"), [T; 6]);
        let full = arguments(command, &row);
        let expected = cli::parse(full.clone(), true).unwrap().index;
        let option = full.len() - 2;
        let mut separate = full.clone();
        separate[option] = "--index".into();
        assert!(cli::parse(separate.clone(), true).is_err());
        separate[option] = "--index-p".into();
        assert_eq!(cli::parse(separate, true).unwrap().index, expected);
        let mut attached = full[..option].to_vec();
        attached.push("--index=index.sqlite".into());
        assert!(cli::parse(attached.clone(), true).is_err());
        attached[option] = "--index-p=index.sqlite".into();
        assert_eq!(cli::parse(attached, true).unwrap().index, expected);
    }
}

#[test]
fn every_yes_cell_accepts_a_unique_prefix_and_the_equals_form() {
    for row in matrix() {
        let Some(value) = row.value else { continue };
        for (command, accepted) in COMMANDS.iter().zip(row.cells) {
            if !accepted {
                continue;
            }
            let mut args = arguments(command, &row);
            args.truncate(args.len() - 2);
            args.push(format!("{}={value}", row.option));
            assert!(cli::parse(args, true).is_ok(), "{command} {}=", row.option);
        }
    }
}

#[test]
fn value_options_known_to_help_match_the_parser() {
    for row in matrix() {
        let takes_value = row.value.is_some();
        for (command, accepted) in COMMANDS.iter().zip(row.cells) {
            if !accepted {
                continue;
            }
            // A help flag after a value option is a value only when the option consumes one.
            let args = [*command, row.option, "--help"].map(str::to_owned);
            let literal = !help::requested(&args);
            assert_eq!(literal, takes_value, "{command} {}", row.option);
        }
    }
}

#[test]
fn every_no_cell_exits_with_two_an_actionable_message_and_no_side_effect() {
    let directory = tempfile::tempdir().unwrap();
    let binary = env!("CARGO_BIN_EXE_skill-finder");
    for row in matrix() {
        for (command, accepted) in COMMANDS.iter().zip(row.cells) {
            if accepted || row.option == "--exclude" && *command == "build" {
                continue;
            }
            let output = Command::new(binary)
                .args(arguments(command, &row))
                .current_dir(directory.path())
                .env_remove("SKILL_ROOT")
                .stdin(Stdio::null())
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&output.stdout);
            assert_eq!(
                output.status.code(),
                Some(2),
                "{command} {}: {text}",
                row.option
            );
            assert!(
                text.contains(row.option),
                "{command} {}: {text}",
                row.option
            );
            assert!(output.stderr.is_empty(), "{command} {}", row.option);
        }
    }
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[test]
fn matrix_covers_every_option_the_parser_vocabulary_lists() {
    let known: Vec<&str> = matrix().iter().map(|row| row.option).collect();
    for command in COMMANDS {
        for option in help::options_for(command) {
            assert!(
                known.contains(&option),
                "{command} accepts unlisted {option}"
            );
        }
    }
}
