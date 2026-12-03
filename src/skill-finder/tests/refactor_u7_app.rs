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
            "[index]\npath='{}'\n[embedding]\nprovider='external'\n",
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
fn startup_options_reject_a_retired_selector_by_its_name() {
    // A retired selector stops startup parsing, even when written as name=value.
    let error = app::startup_options(owned(&["search", "--index", "a.sqlite"])).unwrap_err();
    assert_eq!(
        error,
        "The option `--index` is not supported. Use --index-path to select an index file."
    );
    let inline = app::startup_options(owned(&["--out=a.sqlite"])).unwrap_err();
    assert_eq!(
        inline,
        "The option `--out` is not supported. Use --index-path to select an index file."
    );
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

fn write_empty_json_index(root: &std::path::Path) {
    let data = root.join(".index/data");
    fs::create_dir_all(&data).unwrap();
    let bytes = b"[]".to_vec();
    fs::write(data.join("skills.json"), &bytes).unwrap();
    let identity = serde_json::json!({"provider":"api","model":"fixture-model","endpoint":"http://127.0.0.1:9/v1/embeddings","preprocessing_version":2});
    let manifest = serde_json::json!({
        "schema_version": 2,
        "built_at": "2026-11-12T00:00:00Z",
        "skill_count": 0,
        "skills_md5": format!("{:x}", md5::compute(&bytes)),
        "file_md5": {},
        "embedding_parameters": identity
    });
    fs::write(data.join("manifest.json"), manifest.to_string()).unwrap();
    fs::write(data.join("index.log"), b"sentinel indexer log").unwrap();
}

#[test]
fn debug_search_on_an_empty_index_reports_tokens_without_calling_the_encoder() {
    // An empty index returns no results and never asks the encoder for a vector, even in debug output.
    let root = tempfile::tempdir().unwrap();
    write_empty_json_index(root.path());
    let bin = root.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(
        bin.join("skill-finder.toml"),
        "[embedding]\nprovider='api'\nmodel='fixture-model'\napi_url='http://127.0.0.1:9/v1/embeddings'\napi_key_env='REFACTOR_U7_KEY'\n",
    )
    .unwrap();
    fs::copy(
        env!("CARGO_BIN_EXE_skill-finder"),
        bin.join("skill-finder.exe"),
    )
    .unwrap();
    let mut child = std::process::Command::new(bin.join("skill-finder.exe"))
        .env("SKILL_ROOT", root.path())
        .env("REFACTOR_U7_KEY", "not-used-for-empty-index")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(
        child.stdin.as_mut().unwrap(),
        br#"{"query":"code review","debug":true}"#,
    )
    .unwrap();
    drop(child.stdin.take());
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["results"], serde_json::json!([]), "{value}");
    assert!(value.get("error").is_none(), "{value}");
    assert!(value["query-tokens"].is_array(), "{value}");
}
fn write_one_row_api_index(root: &std::path::Path) {
    let data = root.join(".index/data");
    fs::create_dir_all(&data).unwrap();
    let file = root
        .join("code-review/SKILL.md")
        .to_string_lossy()
        .replace('\\', "/");
    let rows = serde_json::json!([{"name":"code-review","description":"Review source changes","file":file,"embedding_text":"code review","embedding":[1.0,0.0],"nested":false,"duplicate":false}]);
    let bytes = serde_json::to_vec(&rows).unwrap();
    fs::write(data.join("skills.json"), &bytes).unwrap();
    let identity = serde_json::json!({"provider":"api","model":"fixture-model","endpoint":"http://127.0.0.1:9/v1/embeddings","preprocessing_version":2});
    let manifest = serde_json::json!({
        "schema_version": 2,
        "built_at": "2026-11-12T00:00:00Z",
        "skill_count": 1,
        "skills_md5": format!("{:x}", md5::compute(&bytes)),
        "file_md5": {(file): "00000000000000000000000000000000"},
        "embedding_parameters": identity
    });
    fs::write(data.join("manifest.json"), manifest.to_string()).unwrap();
    fs::write(data.join("index.log"), b"sentinel indexer log").unwrap();
}

#[test]
fn a_batch_entry_whose_encoder_call_fails_stops_the_batch_with_its_position() {
    // An automatic batch entry that cannot reach its encoder fails the whole batch at that entry.
    let root = tempfile::tempdir().unwrap();
    write_one_row_api_index(root.path());
    let bin = root.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    fs::copy(
        env!("CARGO_BIN_EXE_skill-finder"),
        bin.join("skill-finder.exe"),
    )
    .unwrap();
    fs::write(
        bin.join("skill-finder.toml"),
        "[embedding]\nprovider='api'\nmodel='fixture-model'\napi_url='http://127.0.0.1:9/v1/embeddings'\napi_key_env='REFACTOR_U7_KEY'\n",
    )
    .unwrap();
    let mut child = std::process::Command::new(bin.join("skill-finder.exe"))
        .env("SKILL_ROOT", root.path())
        .env("REFACTOR_U7_KEY", "not-used-by-a-refused-connection")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(
        child.stdin.as_mut().unwrap(),
        br#"[{"query":"code review"}]"#,
    )
    .unwrap();
    drop(child.stdin.take());
    let output = child.wait_with_output().unwrap();
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let text = value["error"].as_str().unwrap_or_default();
    assert!(text.starts_with("Batch entry 1: "), "{value}");
    assert!(value.get("results").is_none(), "{value}");
}
