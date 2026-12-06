use serde_json::Value;
use skill_finder::{
    app::{self, Input},
    config::Config,
};
use std::{fs, path::PathBuf};

fn error_text(line: &str) -> String {
    let value: Value = serde_json::from_str(line).unwrap();
    value["error"].as_str().unwrap().to_owned()
}

fn binary_in(root: &std::path::Path) -> PathBuf {
    let bin = root.join("bin");
    fs::create_dir_all(&bin).unwrap();
    bin.join("skill-finder.exe")
}

#[test]
fn execute_reports_conflicting_index_selections_as_an_argument_error() {
    // Two different index paths are an argument error with exit code two, before any configuration is read.
    let args: Vec<String> = [
        "search",
        "code review",
        "--index-path",
        "first.sqlite",
        "--index-path",
        "second.sqlite",
    ]
    .iter()
    .map(|arg| (*arg).to_owned())
    .collect();
    let outcome = app::execute(
        std::path::Path::new("C:/no-such-folder/skill-finder.exe"),
        None,
        Input::Command(&args),
    );
    assert_eq!(outcome.exit_code, 2);
    assert_eq!(
        error_text(&outcome.line),
        "Conflicting index file selections were supplied. Choose one --index-path path."
    );
}

#[test]
fn an_explicit_index_file_overrides_the_configured_index_file() {
    // The selected index file wins over [index] path, so its own load error is reported.
    let root = tempfile::tempdir().unwrap();
    let binary = binary_in(root.path());
    let configured = root.path().join("configured.sqlite");
    let explicit = root.path().join("explicit.sqlite");
    let custom = root.path().join("custom.toml");
    fs::write(
        &custom,
        format!(
            "[index]\npath='{}'\n",
            configured.display().to_string().replace('\\', "/")
        ),
    )
    .unwrap();
    let config =
        Config::load_selected(&binary, Some(root.path().to_str().unwrap()), Some(&custom)).unwrap();
    let expected = match skill_finder::snapshot::load_file(&explicit) {
        Err(error) => error,
        Ok(_) => panic!("the missing explicit index loaded"),
    };
    let outcome = app::execute_at(
        &config,
        Input::Json(r#"{"query":"code review"}"#),
        Some(&explicit),
    );
    assert_eq!(error_text(&outcome.line), expected);
}

#[test]
fn execute_reports_an_invalid_configuration_with_exit_code_one() {
    // A broken configuration file beside the executable is a startup failure with exit code one.
    let root = tempfile::tempdir().unwrap();
    let binary = binary_in(root.path());
    fs::write(
        binary.parent().unwrap().join("skill-finder.toml"),
        "invalid TOML [",
    )
    .unwrap();
    let expected = Config::load_selected(&binary, None, None).unwrap_err();
    let outcome = app::execute(&binary, None, Input::Json(r#"{"query":"code review"}"#));
    assert_eq!(outcome.exit_code, 1);
    assert_eq!(error_text(&outcome.line), expected);
}

fn owned(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

#[test]
fn a_punctuation_only_command_search_pretty_prints_its_debug_error() {
    // A request rejected before index access still formats its error like a debug response.
    let root = tempfile::tempdir().unwrap();
    let config =
        Config::load_selected(&binary_in(root.path()), root.path().to_str(), None).unwrap();
    let args = owned(&["search", "!!!", "--debug"]);
    let outcome = app::execute_at(&config, Input::Command(&args), None);
    assert_error_format(outcome, 0, &skill_finder::errors::empty_query(), true);
}

#[test]
fn a_command_search_without_a_query_pretty_prints_its_debug_error() {
    // A missing query uses the same indentation as other rejected debug searches.
    let root = tempfile::tempdir().unwrap();
    let config =
        Config::load_selected(&binary_in(root.path()), root.path().to_str(), None).unwrap();
    let args = owned(&["search", "--debug"]);
    let outcome = app::execute_at(&config, Input::Command(&args), None);
    assert_error_format(outcome, 0, &skill_finder::errors::no_command_query(), true);
}

#[test]
fn invalid_searches_keep_errors_compact_when_debug_flag_is_not_applied() {
    // Redirected requests and repeated flags retain the one-line error shape.
    let root = tempfile::tempdir().unwrap();
    let config =
        Config::load_selected(&binary_in(root.path()), root.path().to_str(), None).unwrap();
    let redirected = app::execute_at(
        &config,
        Input::Json(r#"{"query":"!!!","debug":true}"#),
        None,
    );
    assert_error_format(redirected, 0, &skill_finder::errors::empty_query(), false);
    for args in [
        &["search", "alpha", "--debug", "--debug"][..],
        &["search", "alpha", "--top-n", "--debug"][..],
    ] {
        let outcome = app::execute_at(&config, Input::Command(&owned(args)), None);
        let message = error_text(&outcome.line);
        assert_error_format(outcome, 0, &message, false);
    }
}

#[test]
fn conflicting_command_selectors_pretty_print_their_debug_error() {
    // Selector errors keep their startup status and use the same JSON shape.
    let root = tempfile::tempdir().unwrap();
    let binary = binary_in(root.path());
    let conflict = owned(&[
        "search",
        "alpha",
        "--index-path=one.sqlite",
        "--index-path=two.sqlite",
        "--debug",
    ]);
    let outcome = app::execute(&binary, None, Input::Command(&conflict));
    assert_error_format(
        outcome,
        2,
        "Conflicting index file selections were supplied. Choose one --index-path path.",
        true,
    );
}

#[test]
fn invalid_command_settings_pretty_print_their_debug_error() {
    // Settings failures retain exit one when their error is indented.
    let root = tempfile::tempdir().unwrap();
    let binary = binary_in(root.path());
    fs::write(
        binary.parent().unwrap().join("skill-finder.toml"),
        "invalid TOML [",
    )
    .unwrap();
    let message = Config::load_selected(&binary, None, None).unwrap_err();
    let args = owned(&["search", "alpha", "--debug"]);
    let outcome = app::execute(&binary, None, Input::Command(&args));
    assert_error_format(outcome, 1, &message, true);
}

fn assert_error_format(outcome: app::Outcome, code: i32, message: &str, pretty: bool) {
    assert_eq!(outcome.exit_code, code);
    let value: Value = serde_json::from_str(&outcome.line).unwrap();
    assert_eq!(value, serde_json::json!({ "error": message }));
    assert_eq!(outcome.line.lines().count() > 1, pretty, "{}", outcome.line);
    let expected = if pretty {
        serde_json::to_string_pretty(&value).unwrap()
    } else {
        value.to_string()
    };
    assert_eq!(outcome.line, expected);
}

#[test]
fn startup_options_keep_top_n_and_its_value_as_request_arguments() {
    // The value after --top-n stays with the request, even when it looks like a selector.
    let options = app::startup_options(owned(&["q", "--top-n", "3"])).unwrap();
    assert_eq!(options.request_args, ["q", "--top-n", "3"]);
    assert_eq!(options.index, None);
}

#[test]
fn startup_options_take_an_inline_or_following_index_path() {
    // Both spellings select the index file, and the selector leaves the request arguments.
    let inline = app::startup_options(owned(&["--index-path=x.sqlite", "q"])).unwrap();
    assert_eq!(inline.index, Some(std::path::absolute("x.sqlite").unwrap()));
    assert_eq!(inline.request_args, ["q"]);
    let following = app::startup_options(owned(&["--index-path", "x.sqlite", "q"])).unwrap();
    assert_eq!(
        following.index,
        Some(std::path::absolute("x.sqlite").unwrap())
    );
    assert_eq!(following.request_args, ["q"]);
}

#[test]
fn startup_options_select_a_configuration_file_into_its_own_slot() {
    // --config fills the configuration slot and never the index slot.
    let options =
        app::startup_options(owned(&["--config", "c.toml", "--index-path", "i.sqlite"])).unwrap();
    assert_eq!(options.config, Some(std::path::absolute("c.toml").unwrap()));
    assert_eq!(
        options.index,
        Some(std::path::absolute("i.sqlite").unwrap())
    );
}

#[test]
fn startup_options_require_a_value_when_the_selector_is_last() {
    // A selector with no following value is an error, not a silent skip.
    let error = app::startup_options(owned(&["q", "--config"])).unwrap_err();
    assert_eq!(
        error,
        "The --config option requires a nonempty path. Supply a path after the option or as --config=PATH."
    );
}

#[test]
fn startup_options_do_not_take_a_following_selector_as_a_value() {
    // A value that begins with two dashes is not a path, so the selector needs one.
    let error = app::startup_options(owned(&["--index-path", "--top-n"])).unwrap_err();
    assert_eq!(
        error,
        "The --index-path option requires a nonempty path. Supply a path after the option or as --index-path=PATH."
    );
}

#[test]
fn startup_options_reject_an_empty_inline_path() {
    // An empty inline value is the same missing-path error as an absent value.
    let error = app::startup_options(owned(&["--index-path=", "q"])).unwrap_err();
    assert_eq!(
        error,
        "The --index-path option requires a nonempty path. Supply a path after the option or as --index-path=PATH."
    );
}

#[test]
fn startup_options_report_two_different_index_paths_as_a_conflict() {
    // The same path twice is accepted, but two different paths are a conflict.
    let same = app::startup_options(owned(&[
        "--index-path",
        "x.sqlite",
        "--index-path=x.sqlite",
    ]));
    assert!(same.is_ok());
    let error = app::startup_options(owned(&[
        "--index-path",
        "x.sqlite",
        "--index-path",
        "y.sqlite",
    ]))
    .unwrap_err();
    assert_eq!(
        error,
        "Conflicting index file selections were supplied. Choose one --index-path path."
    );
}
