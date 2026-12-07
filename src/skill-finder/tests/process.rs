mod agent_support;

use agent_support::{MODEL, Row, encoder_vector, identity, model_path, write};
use serde_json::Value;
use serde_json::json as value;
use skill_finder::errors;
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Output, Stdio},
};
use tempfile::TempDir;

struct Fixture {
    directory: TempDir,
    binary: PathBuf,
    root: PathBuf,
}

#[test]
fn command_shortcuts_share_canonical_help() {
    // Shortcuts select the same focused help without touching malformed config or redirected input.
    let fixture = Fixture::new();
    fixture.config("invalid TOML [");
    for (shortcut, command) in [
        ("b", "build"),
        ("r", "rebuild"),
        ("se", "search"),
        ("list", "list"),
        ("st", "stats"),
        ("l", "list"),
    ] {
        let abbreviated = fixture.run_bytes(&[0xff], &[shortcut, "--help"]);
        let canonical = fixture.run_bytes(&[0xff], &[command, "--help"]);
        assert!(abbreviated.status.success(), "{shortcut}: {abbreviated:?}");
        assert!(abbreviated.stderr.is_empty());
        assert_eq!(abbreviated.stdout, canonical.stdout, "{shortcut}");
        assert!(
            String::from_utf8_lossy(&abbreviated.stdout)
                .lines()
                .all(|line| line.len() <= 70)
        );
    }
    assert!(!fixture.model_cache().exists());
}

#[test]
fn ambiguous_command_shortcuts_fail_before_startup() {
    // Ambiguous commands cannot load the model, read bad stdin, or turn into maintenance work.
    let fixture = Fixture::new();
    fixture.config("invalid TOML [");
    {
        let shortcut = "s";
        let output = fixture.run_bytes(&[0xff], &[shortcut, "--help", "--config", "missing.toml"]);
        assert_eq!(output.status.code(), Some(2));
        let message = String::from_utf8_lossy(&output.stdout);
        assert!(message.contains("ambiguous"), "{message}");
        assert!(!message.contains("configuration"), "{message}");
        assert!(output.stderr.is_empty());
    }
    assert!(!fixture.model_cache().exists());
}
impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let bin = directory.path().join("bin");
        fs::create_dir(&bin).unwrap();
        let binary = bin.join("skill-finder.exe");
        fs::copy(env!("CARGO_BIN_EXE_skill-finder"), &binary).unwrap();
        let root = directory.path().join("skills");
        fs::create_dir(&root).unwrap();
        Self {
            directory,
            binary,
            root,
        }
    }
    fn run(&self, input: &str, args: &[&str]) -> Output {
        self.run_bytes(input.as_bytes(), args)
    }
    fn run_bytes(&self, input: &[u8], args: &[&str]) -> Output {
        self.run_bytes_with_root(input, args, true)
    }
    fn run_without_root(&self, input: &str, args: &[&str]) -> Output {
        self.run_bytes_with_root(input.as_bytes(), args, false)
    }
    fn run_bytes_with_root(&self, input: &[u8], args: &[&str], set_root: bool) -> Output {
        let mut command = Command::new(&self.binary);
        command
            .args(args)
            .current_dir(self.directory.path())
            .env("SKILL_INDEXER_DEBUG", "1");
        if set_root {
            command.env("SKILL_ROOT", &self.root);
        } else {
            command.env_remove("SKILL_ROOT");
        }
        let mut process = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        process.stdin.take().unwrap().write_all(input).unwrap();
        process.wait_with_output().unwrap()
    }
    fn config(&self, text: &str) {
        fs::write(
            self.binary.parent().unwrap().join("skill-finder.toml"),
            text,
        )
        .unwrap();
    }

    fn model_cache(&self) -> PathBuf {
        self.binary.parent().unwrap().join("models")
    }
}

fn json(output: &Output) -> Value {
    assert!(
        output.stderr.is_empty(),
        "Unexpected stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).lines().count(), 1);
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn repeated_startup_index_options_are_argument_errors() {
    // Conflicting startup selectors fail before configuration is loaded or stdin is parsed.
    let fixture = Fixture::new();
    let output = fixture.run(
        "not JSON",
        &[
            "search",
            "--index-path=first.sqlite",
            "--index-path",
            "second.sqlite",
        ],
    );
    assert_eq!(output.status.code(), Some(2));
    let response = json(&output);
    let error = response["error"].as_str().unwrap();
    assert!(error.contains("given more than once"), "{error}");
}

#[test]
fn startup_options_do_not_consume_request_values() {
    // Request option values remain literal while startup selectors are extracted around them.
    let parsed = skill_finder::app::startup_options(
        ["--top-n", "--config", "--index-path", "chosen.sqlite"]
            .map(str::to_owned)
            .to_vec(),
    )
    .unwrap();
    assert_eq!(parsed.request_args, ["--top-n", "--config"]);
    assert!(parsed.config.is_none());
    assert_eq!(parsed.index.unwrap().file_name().unwrap(), "chosen.sqlite");
    let inline = skill_finder::app::startup_options(
        ["--index-path=chosen.sqlite"].map(str::to_owned).to_vec(),
    )
    .unwrap();
    assert_eq!(inline.index.unwrap().file_name().unwrap(), "chosen.sqlite");

    let missing_value = skill_finder::app::startup_options(
        ["--index-path", "--config=team.toml"]
            .map(str::to_owned)
            .to_vec(),
    )
    .unwrap_err();
    assert!(missing_value.contains("--index-path"));
}

#[test]
fn help_short_circuits_startup_and_invalid_stdin() {
    // The short help flag bypasses malformed adjacent configuration, missing SKILL_ROOT, and unreadable input.
    let fixture = Fixture::new();
    fixture.config("invalid TOML [");
    let output = fixture.run_bytes_with_root(&[0xff, 0xfe], &["-h"], false);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Usage:"));
    let help = String::from_utf8_lossy(&output.stdout);
    for option in [
        "--config PATH",
        "--index-path PATH",
        "--summary",
        "--description TEXT",
        "--skills-root PATH",
        "--discovery-depth N",
        "--exclude-path GLOB",
        "--top-n N",
        "--debug",
    ] {
        assert!(
            help.contains(option),
            "global help omitted {option}: {help}"
        );
    }
    for command in ["build", "rebuild", "search", "stats", "list"] {
        assert!(
            help.contains(command),
            "global help omitted {command}: {help}"
        );
    }
    assert!(
        help.contains("PowerShell examples:"),
        "global help omitted examples: {help}"
    );
}

#[test]
fn maintenance_configuration_errors_are_plain_text() {
    // Maintenance uses human-readable output even when configuration fails before building.
    let fixture = Fixture::new();
    fixture.config("invalid TOML [");
    let output = fixture.run_bytes(&[0xff], &["build"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    assert!(String::from_utf8_lossy(&output.stdout).starts_with("Failed:"));
}

#[test]
fn bare_short_help_shows_global_commands_without_startup() {
    // Bare -h prints detailed global help despite invalid stdin and without config or a model cache.
    let fixture = Fixture::new();
    let output = fixture.run_bytes_with_root(&[0xff, 0xfe], &["-h"], false);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let help = String::from_utf8_lossy(&output.stdout);
    assert!(help.contains("Usage:"));
    for option in [
        "--config PATH",
        "--index-path PATH",
        "--summary",
        "--description TEXT",
        "--skills-root PATH",
        "--discovery-depth N",
        "--exclude-path GLOB",
        "--top-n N",
        "--debug",
    ] {
        assert!(
            help.contains(option),
            "global help omitted {option}: {help}"
        );
    }
    assert!(help.contains("PowerShell examples:"));
    for command in ["build", "rebuild", "search", "stats", "list"] {
        assert!(
            help.contains(command),
            "global help omitted {command}: {help}"
        );
    }
    assert!(!fixture.model_cache().exists());
}

#[test]
fn help_short_circuits_missing_explicit_config() {
    // The long help flag takes priority over an unavailable explicit configuration file.
    let fixture = Fixture::new();
    let output =
        fixture.run_bytes_with_root(&[0xff], &["--config", "missing.toml", "--help"], false);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Usage:"));
}

#[test]
fn search_help_shares_global_options() {
    // Search help can be focused while retaining common selectors and options.
    let fixture = Fixture::new();
    fixture.config("invalid TOML [");
    let global = fixture.run_bytes_with_root(&[0xff], &["--help"], false);
    let search = fixture.run_bytes_with_root(&[0xff], &["search", "--help"], false);
    assert!(global.status.success());
    assert!(search.status.success());
    assert!(global.stderr.is_empty() && search.stderr.is_empty());
    let global = String::from_utf8_lossy(&global.stdout);
    let search = String::from_utf8_lossy(&search.stdout);
    for shared in ["--config PATH", "--index-path PATH", "--top-n N"] {
        assert!(global.contains(shared), "global help omitted {shared}");
        assert!(search.contains(shared), "search help omitted {shared}");
    }
}

#[test]
fn app_execute_handles_help_before_configuration() {
    // Library command execution returns the same help result without loading configuration.
    let fixture = Fixture::new();
    fixture.config("invalid TOML [");
    let args = ["search", "--help"].map(str::to_owned);
    let outcome = skill_finder::app::execute(
        &fixture.binary,
        None,
        skill_finder::app::Input::Command(&args),
    );
    assert_eq!(outcome.exit_code, 0);
    assert!(outcome.line.contains("Usage:"));
}

#[test]
fn help_matcher_preserves_option_values() {
    // Help-like values belong to their options and must not select the help operation.
    for args in [
        vec!["search".to_owned(), "--config".to_owned(), "-h".to_owned()],
        vec![
            "search".to_owned(),
            "--top-n".to_owned(),
            "--help".to_owned(),
        ],
    ] {
        let fixture = Fixture::new();
        fixture.config("invalid TOML [");
        let values: Vec<&str> = args.iter().map(String::as_str).collect();
        let output = fixture.run_bytes_with_root(&[0xff], &values, false);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(output.stderr.is_empty());
        let response = json(&output);
        assert!(response["error"].is_string(), "{args:?}: {response}");
    }
}

#[test]
fn malformed_request_is_one_json_error_with_success_exit() {
    // A handled invalid request never becomes a startup failure or a partial JSON line.
    let fixture = Fixture::new();
    let output = fixture.run("{bad", &[]);
    assert!(output.status.success());
    assert!(
        json(&output)["error"]
            .as_str()
            .unwrap()
            .starts_with("The request is not valid JSON (")
    );
}

#[test]
fn missing_index_is_a_handled_error_without_creating_files() {
    // Querying a first-run root must report the remedy and leave the repository untouched.
    let fixture = Fixture::new();
    let output = fixture.run(r#"{"query":"rust testing"}"#, &[]);
    assert!(output.status.success());
    assert_eq!(
        json(&output)["error"],
        skill_finder::errors::no_index(&fixture.root.join("skill-finder.index.sqlite"))
    );
    assert!(!fixture.root.join("skill-finder.index.sqlite").exists());
}

#[test]
fn piped_stdin_wins_over_command_arguments() {
    // Redirected JSON input controls behavior even when conflicting CLI arguments are present.
    let fixture = Fixture::new();
    let output = fixture.run("{}", &["search", "some command query", "--top-n", "100"]);
    assert!(output.status.success());
    assert_eq!(
        json(&output)["error"],
        skill_finder::errors::missing_query()
    );
}

#[test]
fn punctuation_only_query_fails_before_index_or_model_access() {
    // Queries without words are rejected without fetching an unavailable model.
    let fixture = Fixture::new();
    let output = fixture.run(r#"{"query":"... !!!"}"#, &[]);
    assert!(output.status.success());
    assert_eq!(json(&output)["error"], skill_finder::errors::empty_query());
    assert!(!fixture.root.join("skill-finder.index.sqlite").exists());
}

#[test]
fn invalid_configuration_is_a_startup_json_error() {
    // Invalid consumed settings stop startup while preserving the one-line JSON protocol.
    let fixture = Fixture::new();
    fixture.config("[output]\nmax_results_default=101\n");
    let output = fixture.run(r#"{"query":"test"}"#, &[]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        json(&output)["error"]
            .as_str()
            .unwrap()
            .contains("output.max_results_default")
    );
    assert!(fixture.directory.path().exists());
}

#[test]
fn command_debug_pretty_prints_a_handled_search_error() {
    // An applied CLI flag formats the same error object without changing its handled status.
    let fixture = Fixture::new();
    let args = ["search", "Code review", "--debug"].map(str::to_owned);
    let command = skill_finder::app::execute(
        &fixture.binary,
        fixture.root.to_str(),
        skill_finder::app::Input::Command(&args),
    );
    let redirected = fixture.run(r#"{"query":"Code review"}"#, &["search", "--debug"]);
    assert_eq!(Some(command.exit_code), redirected.status.code());
    let response = json(&redirected);
    assert!(response["error"].is_string());
    assert_eq!(
        command.line,
        serde_json::to_string_pretty(&response).unwrap()
    );
}

#[test]
fn configured_index_and_cli_override() {
    // Adjacent config layers and CLI selectors choose distinct indexes even with redirected stdin.
    let fixture = Fixture::new();
    fixture.config("[index]\npath='../missing.sqlite'\n");
    fs::write(
        fixture
            .binary
            .parent()
            .unwrap()
            .join("skill-finder.local.toml"),
        "[index]\npath='../configured.sqlite'\n",
    )
    .unwrap();
    let configured = fixture.directory.path().join("configured.sqlite");
    write(&configured, &[]);
    let explicit = fixture.directory.path().join("explicit.sqlite");
    write(
        &explicit,
        &[Row::global("selected", encoder_vector(&[1.0]))],
    );
    let input = r#"{"query":"code review"}"#;
    assert_eq!(
        json(&fixture.run_without_root(input, &[])),
        value!({"results":[]})
    );
    assert_eq!(
        json(&fixture.run_without_root(input, &["search", "--index=explicit.sqlite"]))["error"],
        errors::missing_model(MODEL, &model_path(&fixture.model_cache()))
    );
}

#[test]
fn explicit_config_selects_an_index_for_redirected_search() {
    // A selected config supplies its relative index path and request defaults for stdin.
    let fixture = Fixture::new();
    let team = fixture.directory.path().join("team");
    fs::create_dir(&team).unwrap();
    fs::write(
        team.join("team.toml"),
        "[index]\npath='team.sqlite'\n[output]\nmax_results_default=9\n",
    )
    .unwrap();
    write(&team.join("team.sqlite"), &[]);
    let selected = ["search", "ignored query", "--config=team/team.toml"];
    assert_eq!(
        json(&fixture.run(r#"{"query":"test"}"#, &selected)),
        value!({"results":[]})
    );
    assert_eq!(
        json(&fixture.run(r#"{"query":"test","top_n":101}"#, &selected))["error"],
        errors::top_n(&value!(101), 9)
    );
}

#[test]
fn executable_local_config_is_independent_of_working_directory() {
    // A malformed configuration in the working directory cannot override the executable's file.
    let fixture = Fixture::new();
    fixture.config("[output]\nmax_results_default=3\n");
    fs::write(
        fixture.directory.path().join("skill-finder.toml"),
        "invalid TOML [",
    )
    .unwrap();
    let response = json(&fixture.run(r#"{"query":"test","top_n":101}"#, &[]));
    assert_eq!(response["error"], errors::top_n(&value!(101), 3));
}

#[test]
fn schema_mismatch_precedes_record_validation_and_model_access() {
    // An incompatible user_version is actionable even when expected tables do not exist.
    let fixture = Fixture::new();
    let path = fixture.root.join("skill-finder.index.sqlite");
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute_batch("PRAGMA user_version=5; CREATE TABLE unrelated(id INT);")
        .unwrap();
    drop(connection);
    let output = fixture.run(r#"{"query":"test"}"#, &[]);
    assert!(output.status.success());
    assert_eq!(
        json(&output)["error"],
        format!(
            "The selected database at {path} uses application schema version 5, but this finder requires version 1. Rebuild it by running: skill-finder build --index-path \"{path}\"",
            path = path.display()
        )
    );
    assert!(!model_path(&fixture.root).exists());
}

#[test]
fn search_rejects_each_identity_mismatch_before_loading_the_model() {
    // A structurally valid identity can differ in its model, dimensions, or preprocessing.
    let fixture = Fixture::new();
    for (label, parameters) in [
        (
            "model",
            value!({"model":"different-model","dimensions":768,"preprocessing_version":2}),
        ),
        ("dimensions", identity(2)),
        (
            "preprocessing",
            value!({"model":MODEL,"dimensions":768,"preprocessing_version":3}),
        ),
    ] {
        let path = fixture.root.join(format!("{label}.sqlite"));
        let dimensions = parameters["dimensions"].as_u64().unwrap() as usize;
        write_mismatched_index(&path, parameters, dimensions);
        let before = fs::read(&path).unwrap();
        let selector = path.to_str().unwrap();
        for request in [r#"{"query":"a-skill"}"#, r#"["a-skill","second"]"#] {
            let output = fixture.run(request, &["search", "--index-path", selector]);
            assert!(output.status.success(), "{label}: {output:?}");
            assert_eq!(
                json(&output)["error"],
                format!(
                    "The index at {path} was built by a different skill-finder version or encoder, so it cannot be searched. Rebuild it by running: skill-finder rebuild --index-path \"{path}\"",
                    path = path.display()
                ),
                "{label}"
            );
        }
        let output = fixture.run("", &["stats", "--index-path", selector]);
        assert!(output.status.success(), "{label}, stats: {output:?}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("skills: 1"), "{stdout}");
        assert!(!stdout.contains("provider:"), "{stdout}");
        let model = if label == "model" {
            "different-model"
        } else {
            MODEL
        };
        let expected_model = format!("model: {model}");
        let expected_warning = format!(
            "warning: this index was made by a different encoder, so search cannot use it. To re-embed it, run: skill-finder rebuild --index-path \"{}\"",
            path.display()
        );
        assert!(
            stdout.lines().any(|line| line == expected_model),
            "{stdout}"
        );
        assert!(
            stdout.lines().any(|line| line == expected_warning),
            "{stdout}"
        );
        assert_eq!(fs::read(&path).unwrap(), before);
    }
    assert!(!model_path(&fixture.root).exists());
}

#[test]
fn stats_of_a_current_index_has_no_encoder_warning() {
    // Inspection agrees with search on a current index without touching the encoder.
    let fixture = Fixture::new();
    let path = fixture.root.join("current.sqlite");
    write_mismatched_index(&path, identity(768), 768);
    let output = fixture.run("", &["stats", "--index-path", path.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "{stdout}");
    assert!(
        stdout.lines().any(|line| line == format!("model: {MODEL}")),
        "{stdout}"
    );
    assert!(
        !stdout.lines().any(|line| line.starts_with("warning:")),
        "{stdout}"
    );
    assert!(!model_path(&fixture.root).exists());
}

fn write_mismatched_index(path: &std::path::Path, parameters: Value, dimensions: usize) {
    use skill_finder::indexing::{
        database,
        index::{Manifest, SCHEMA_VERSION, SkillRecord},
    };
    use std::collections::BTreeMap;
    let file = "D:/skills/a-skill/SKILL.md".to_owned();
    let record = SkillRecord {
        name: "a-skill".into(),
        description: "Code review".into(),
        embedding_text: "code review".into(),
        file: file.clone(),
        embedding: vec![1.0; dimensions],
        nested: false,
        duplicate: false,
        agent: None,
    };
    let edited_version = parameters["preprocessing_version"].as_u64().unwrap();
    let mut initial = parameters;
    initial["preprocessing_version"] = value!(2);
    let manifest = Manifest {
        schema_version: SCHEMA_VERSION,
        embedding_parameters: initial,
        built_at: "2026-11-12T12:00:00Z".into(),
        skill_count: 1,
        description: None,
    };
    database::write(path, &manifest, &[record], &BTreeMap::new()).unwrap();
    if edited_version != 2 {
        rusqlite::Connection::open(path)
            .unwrap()
            .execute(
                "UPDATE metadata SET value=json_set(value, '$.preprocessing_version', ?1)
             WHERE key IN ('embedding_parameters', 'retrieval_profile')",
                [edited_version],
            )
            .unwrap();
    }
}

#[test]
fn search_reads_the_models_folder_beside_the_executable_whatever_the_index_folder() {
    // The index folder and SKILL_ROOT do not select the model. Search never acquires a missing model.
    let fixture = Fixture::new();
    let index_dir = fixture.directory.path().join("selected");
    fs::create_dir(&index_dir).unwrap();
    let models = fixture.model_cache();
    fs::create_dir(&models).unwrap();
    let sentinel = models.join("unrelated");
    fs::write(&sentinel, b"cache sentinel").unwrap();
    let index = index_dir.join("index.sqlite");
    write(&index, &[Row::global("selected", encoder_vector(&[1.0]))]);
    let before = fs::read(&index).unwrap();
    let args = ["search", "--index-path", index.to_str().unwrap()];
    let error = errors::missing_model(MODEL, &model_path(&models));
    assert_eq!(
        json(&fixture.run(r#"{"query":"test"}"#, &args))["error"],
        error
    );
    let batch = json(&fixture.run(r#"["test"]"#, &args));
    assert!(
        batch["error"].as_str().unwrap().ends_with(&error),
        "{batch}"
    );
    assert!(!index_dir.join("models").exists());
    assert!(!fixture.root.join("models").exists());
    assert!(!model_path(&models).exists());
    assert_eq!(fs::read(index).unwrap(), before);
    assert_eq!(fs::read(sentinel).unwrap(), b"cache sentinel");
}

#[test]
fn search_reads_the_model_location_setting_and_never_creates_the_folder() {
    // A relative value resolves from the configuration file's folder (here, beside the executable).
    let fixture = Fixture::new();
    fixture.config("[model]\nlocation = \"../shared-models\"\n");
    write(
        &fixture.root.join("skill-finder.index.sqlite"),
        &[Row::global("selected", encoder_vector(&[1.0]))],
    );
    let shared = fixture.binary.parent().unwrap().join("../shared-models");
    let result = json(&fixture.run(r#"{"query":"test"}"#, &[]));
    assert_eq!(
        result["error"],
        errors::missing_model(MODEL, &model_path(&shared))
    );
    assert!(!fixture.directory.path().join("shared-models").exists());
    assert!(!fixture.model_cache().exists());
}

#[test]
fn a_model_location_naming_a_file_stops_search_at_startup() {
    // The error names the setting and the path, and search does not run.
    let fixture = Fixture::new();
    let file = fixture.directory.path().join("not-a-folder");
    fs::write(&file, b"data").unwrap();
    fixture.config(&format!(
        "[model]\nlocation = {:?}\n",
        file.to_string_lossy()
    ));
    let result = json(&fixture.run(r#"{"query":"test"}"#, &[]));
    let error = result["error"].as_str().unwrap();
    assert!(error.contains("model.location"), "{error}");
    assert!(error.contains(&file.display().to_string()), "{error}");
}

#[test]
fn explicit_missing_or_invalid_never_falls_back() {
    // A valid default index cannot mask a missing or corrupt explicit selection.
    let fixture = Fixture::new();
    write(&fixture.root.join("skill-finder.index.sqlite"), &[]);
    let path = fixture.directory.path().join("selected.sqlite");
    let args = ["search", "--index-path", path.to_str().unwrap()];
    let request = r#"{"query":"code review"}"#;
    assert_eq!(
        json(&fixture.run(request, &args))["error"],
        errors::selected_missing(&path)
    );
    fs::write(&path, "invalid database").unwrap();
    let result = json(&fixture.run(request, &args));
    let error = result["error"].as_str().unwrap();
    assert!(error.contains("selected.sqlite"), "{error}");
    assert!(error.contains("skill-finder build"), "{error}");
}

#[test]
fn bare_query_command_and_json_produce_identical_error_bytes() {
    // Both entry points share index selection and the normal JSON wrapper.
    let fixture = Fixture::new();
    for args in [
        vec!["search".into(), "Code review".into()],
        vec!["Code review".into()],
    ] {
        let command = skill_finder::app::execute(
            &fixture.binary,
            fixture.root.to_str(),
            skill_finder::app::Input::Command(&args),
        );
        let stdin = fixture.run(r#"{"query":"Code review"}"#, &[]);
        assert_eq!(Some(command.exit_code), stdin.status.code());
        assert_eq!(stdin.stdout, format!("{}\n", command.line).as_bytes());
    }
}

#[test]
fn empty_index_success_uses_results_wrapper() {
    // An empty valid index returns a normal empty result without acquiring a model.
    let fixture = Fixture::new();
    write(&fixture.root.join("skill-finder.index.sqlite"), &[]);
    assert_eq!(
        json(&fixture.run(r#"{"query":"test"}"#, &[])),
        value!({"results":[]})
    );
    assert!(!model_path(&fixture.root).exists());
}

#[test]
fn stdin_batch_reports_the_first_invalid_entry_before_loading_the_index() {
    // Validation precedes index selection and identifies the first one-based error.
    let fixture = Fixture::new();
    let output = fixture.run(r#"["valid", "!!!", {"tool":"wrong","query":"test"}]"#, &[]);
    assert!(output.status.success());
    assert_eq!(
        json(&output),
        value!({"error":format!("Batch entry 2: {}", errors::empty_query())})
    );
}

#[test]
#[ignore = "requires an explicit existing model cache"]
fn successful_debug_searches_preserve_results_and_batch_limits() {
    // Literal matches from independent queries merge after applying each query's result cap.
    let fixture = Fixture::new();
    agent_support::install_cached_model(&fixture.model_cache());
    let mut encoder = skill_finder::embed::create(&fixture.model_cache()).unwrap();
    let expected_alpha_query = encoder
        .embed(&skill_finder::preprocess::normalize("  ALPHA  "))
        .unwrap();
    let expected_beta_query = encoder
        .embed(&skill_finder::preprocess::normalize("BETA"))
        .unwrap();
    let vec_alpha = nontrivial_vector(0.4, 0.2);
    let vec_beta = nontrivial_vector(1.7, -0.25);

    let path = fixture.root.join("skill-finder.index.sqlite");
    write_schema1(
        &path,
        &[
            Row::global("alpha", vec_alpha.clone()),
            Row::global("beta", vec_beta.clone()),
        ],
        Some("Process fixture"),
    );
    let before = fs::read(&path).unwrap();

    let normal_out = fixture.run(r#"{"query":"ALPHA","top_n":1}"#, &[]);
    assert_skill_name_first(&String::from_utf8_lossy(&normal_out.stdout), 1);
    let normal = json(&normal_out);
    assert_no_diagnostic_keys(&normal);

    let debug_out = fixture.run(r#"{"query":"  ALPHA  ","top_n":1,"debug":true}"#, &[]);
    assert_skill_name_first(&String::from_utf8_lossy(&debug_out.stdout), 1);
    let debug = json(&debug_out);
    assert_no_token_keys(&debug);
    assert!(debug.get("queries").is_none());
    assert_eq!(debug["query"], "  ALPHA  ");
    assert_eq!(debug["index-description"], "Process fixture");
    assert_eq!(
        decode_vector(&debug["query_embedding_vector"]),
        expected_alpha_query
    );
    assert_eq!(
        decode_vector(&debug["results"][0]["skill_embedding_vector"]),
        vec_alpha
    );
    assert_eq!(debug["results"][0]["skill_name"], "alpha");
    for key in [
        "skill_name",
        "skill_description_and_activation",
        "skill_file_location",
        "skill_relevance_score",
    ] {
        assert_eq!(debug["results"][0][key], normal["results"][0][key]);
    }

    let batch = value!([
        {"query":"ALPHA","top_n":1},
        {"query":"BETA","top_n":1,"debug":true}
    ]);
    let merged_out = fixture.run(&batch.to_string(), &[]);
    assert_skill_name_first(&String::from_utf8_lossy(&merged_out.stdout), 2);
    let merged = json(&merged_out);
    assert_no_token_keys(&merged);
    assert!(merged.get("query").is_none());
    assert!(merged.get("query_embedding_vector").is_none());
    assert_eq!(merged["index-description"], "Process fixture");
    let names = merged["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["skill_name"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(names.len(), 2);
    assert!(names.contains(&"alpha") && names.contains(&"beta"));
    for row in merged["results"].as_array().unwrap() {
        let expected = match row["skill_name"].as_str().unwrap() {
            "alpha" => &vec_alpha,
            "beta" => &vec_beta,
            other => panic!("unexpected skill {other}"),
        };
        assert_eq!(&decode_vector(&row["skill_embedding_vector"]), expected);
    }
    assert_eq!(merged["queries"].as_array().unwrap().len(), 1);
    assert_eq!(merged["queries"][0]["request_index"], 2);
    assert_eq!(merged["queries"][0]["query"], "BETA");
    assert_eq!(
        decode_vector(&merged["queries"][0]["query_embedding_vector"]),
        expected_beta_query
    );

    let args = ["search", "ALPHA", "BETA", "--top-n", "1", "--debug"].map(str::to_owned);
    let command = skill_finder::app::execute(
        &fixture.binary,
        fixture.root.to_str(),
        skill_finder::app::Input::Command(&args),
    );
    assert_eq!(command.exit_code, 0);
    assert_skill_name_first(&command.line, 2);
    let command_json: Value = serde_json::from_str(&command.line).unwrap();
    assert_no_token_keys(&command_json);
    assert!(command_json.get("query").is_none());
    assert!(command_json.get("query_embedding_vector").is_none());
    assert_eq!(command_json["index-description"], "Process fixture");
    assert_eq!(command_json["results"], merged["results"]);
    assert_eq!(command_json["queries"].as_array().unwrap().len(), 2);
    assert_eq!(command_json["queries"][0]["request_index"], 1);
    assert_eq!(command_json["queries"][0]["query"], "ALPHA");
    assert_eq!(
        decode_vector(&command_json["queries"][0]["query_embedding_vector"]),
        encoder
            .embed(&skill_finder::preprocess::normalize("ALPHA"))
            .unwrap()
    );
    assert_eq!(command_json["queries"][1]["request_index"], 2);
    assert_eq!(command_json["queries"][1]["query"], "BETA");
    assert_eq!(
        decode_vector(&command_json["queries"][1]["query_embedding_vector"]),
        expected_beta_query
    );
    assert!(command.line.lines().count() > 1);
    assert_eq!(fs::read(&path).unwrap(), before);
}

fn write_schema1(path: &std::path::Path, rows: &[Row], description: Option<&str>) {
    let dims = rows
        .first()
        .map_or(agent_support::DIMENSIONS, |row| row.embedding.len());
    let records: Vec<skill_finder::indexing::index::SkillRecord> = rows
        .iter()
        .map(|row| skill_finder::indexing::index::SkillRecord {
            name: row.name.to_owned(),
            description: row.description.to_owned(),
            embedding_text: row.description.to_owned(),
            file: row.file.clone(),
            embedding: row.embedding.clone(),
            nested: row.nested,
            duplicate: false,
            agent: row.agent.map(str::to_owned),
        })
        .collect();
    let manifest = skill_finder::indexing::index::Manifest {
        schema_version: 1,
        embedding_parameters: identity(dims),
        built_at: "2026-11-12T12:00:00Z".to_owned(),
        skill_count: records.len(),
        description: description.map(str::to_owned),
    };
    skill_finder::indexing::database::write(
        path,
        &manifest,
        &records,
        &std::collections::BTreeMap::new(),
    )
    .unwrap();
}

fn nontrivial_vector(seed: f32, bias: f32) -> Vec<f32> {
    (0..agent_support::DIMENSIONS)
        .map(|index| {
            let value = ((index as f32) * 0.031_25 + seed).sin() * 2.5 + bias;
            if index % 3 == 0 { -value } else { value }
        })
        .collect()
}

fn decode_vector(value: &Value) -> Vec<f32> {
    let vector: Vec<f32> = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(vector.len(), agent_support::DIMENSIONS);
    assert!(vector.iter().all(|component| component.is_finite()));
    vector
}

fn assert_no_diagnostic_keys(response: &Value) {
    let top = response.as_object().unwrap();
    for forbidden in [
        "query",
        "query_embedding_vector",
        "queries",
        "index-description",
        "query-tokens",
        "tokens",
        "tokenization",
    ] {
        assert!(!top.contains_key(forbidden), "unexpected key {forbidden}");
    }
    for result in response["results"].as_array().unwrap() {
        let obj = result.as_object().unwrap();
        assert!(!obj.contains_key("skill_embedding_vector"));
        assert!(!obj.contains_key("tokens"));
    }
}

fn assert_no_token_keys(response: &Value) {
    let top = response.as_object().unwrap();
    assert!(!top.contains_key("query-tokens"));
    assert!(!top.contains_key("tokenization"));
    assert!(!top.contains_key("tokens"));
    if let Some(queries) = top.get("queries").and_then(Value::as_array) {
        for entry in queries {
            let obj = entry.as_object().unwrap();
            assert!(!obj.contains_key("query-tokens"));
            assert!(!obj.contains_key("tokenization"));
        }
    }
    for result in response["results"].as_array().unwrap() {
        assert!(!result.as_object().unwrap().contains_key("tokens"));
    }
}

fn assert_skill_name_first(output: &str, result_count: usize) {
    let pattern = regex::Regex::new(r#"\{\s*"skill_name"\s*:"#).unwrap();
    assert_eq!(pattern.find_iter(output).count(), result_count, "{output}");
}

#[test]
fn search_with_an_empty_model_location_uses_the_default_folder_and_writes_no_standard_error() {
    // The search command never writes to standard error, so the empty value is ignored silently.
    let fixture = Fixture::new();
    fixture.config("[model]\nlocation = \"\"\n");
    write(
        &fixture.root.join("skill-finder.index.sqlite"),
        &[Row::global("selected", encoder_vector(&[1.0]))],
    );
    let output = fixture.run(r#"{"query":"test"}"#, &[]);
    assert!(
        output.stderr.is_empty(),
        "Unexpected stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let result = json(&output);
    assert_eq!(
        result["error"],
        errors::missing_model(MODEL, &model_path(&fixture.model_cache()))
    );
}

#[test]
fn list_with_an_empty_model_location_prints_the_warning_once_on_standard_error() {
    // Every command except search keeps the warning.
    let fixture = Fixture::new();
    fixture.config("[model]\nlocation = \"\"\n");
    let output = fixture.run("", &["list"]);
    let error = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        error.matches("model.location is empty").count(),
        1,
        "{error}"
    );
}

#[test]
fn search_with_an_unavailable_configured_language_writes_no_standard_error() {
    // The language falls back to English and search stays silent.
    let fixture = Fixture::new();
    fixture.config("[output]\nlanguage = \"xx\"\n");
    let output = fixture.run(r#"{"query":"test"}"#, &[]);
    assert!(
        output.stderr.is_empty(),
        "Unexpected stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains("Warning"));
}
