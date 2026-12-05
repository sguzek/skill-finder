use serde_json::Value;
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
    // Ambiguous commands cannot initialize providers, read bad stdin, or turn into maintenance work.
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
            .env("SKILL_INDEXER_DEBUG", "1")
            .env_remove("FINDER_PROCESS_MISSING_KEY")
            .env("FINDER_PROCESS_VALID_KEY", "fixture-only-key");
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

#[test]
fn configured_index_and_cli_override() {
    // Config paths resolve beside the executable, merge local overrides, and yield to --index-path.
    let fixture = Fixture::new();
    let identity =
        |name: &str| serde_json::json!({"provider":"cli","model":name,"preprocessing_version":2});
    publish_file(
        &fixture,
        "configured.json",
        identity("configured"),
        "configured",
    );
    let explicit = publish_file(&fixture, "explicit.json", identity("explicit"), "explicit");
    fixture.config("[index]\npath='../missing.json'\n");
    fs::write(
        fixture
            .binary
            .parent()
            .unwrap()
            .join("skill-finder.local.toml"),
        "[index]\npath='../configured.json'\n",
    )
    .unwrap();
    let input = r#"{"tool":"skill_prepare_query","query":"code review"}"#;
    assert_eq!(
        json(&fixture.run_without_root(input, &[]))["model"],
        "configured"
    );
    assert_eq!(
        json(&fixture.run_without_root(
            input,
            &["search", "--index-path", explicit.to_str().unwrap()]
        ))["model"],
        "explicit"
    );
    fixture.config("[index]\npath=''\n");
    fs::remove_file(
        fixture
            .binary
            .parent()
            .unwrap()
            .join("skill-finder.local.toml"),
    )
    .unwrap();
    assert!(
        json(&fixture.run_without_root(input, &[]))["error"]
            .as_str()
            .unwrap()
            .contains("index.path")
    );
}

#[test]
fn startup_config_and_skill_index_apply_to_stdin() {
    // Startup options remain active for stdin and the command-line index overrides config.
    let fixture = Fixture::new();
    let identity =
        serde_json::json!({"provider":"cli","model":"selected","preprocessing_version":2});
    let configured = publish_file(&fixture, "configured.json", identity.clone(), "configured");
    publish_file(&fixture, "explicit.json", identity.clone(), "explicit");
    let config = fixture.directory.path().join("team.toml");
    fs::write(
        &config,
        format!(
            "[embedding]\nprovider='external'\n[index]\npath={:?}\n",
            configured.file_name().unwrap().to_string_lossy()
        ),
    )
    .unwrap();
    let request = serde_json::json!({
        "query":"configured",
        "embedding":[1.0,0.0],
        "embedding_parameters":identity
    });
    let config_arg = config.to_string_lossy().into_owned();
    let configured_output = fixture.run(
        &request.to_string(),
        &["search", "ignored query", "--config", &config_arg],
    );
    assert!(configured_output.status.success());
    assert_eq!(
        json(&configured_output)["results"][0]["name"],
        "configured-alpha"
    );

    let selected_output = fixture.run(
        &request.to_string(),
        &[
            "search",
            "ignored query",
            "--index-path=explicit.json",
            "--config=team.toml",
        ],
    );
    assert!(selected_output.status.success());
    assert_eq!(
        json(&selected_output)["results"][0]["name"],
        "explicit-alpha"
    );
}

#[test]
fn app_execute_extracts_startup_options_from_command_input() {
    // Library command execution uses the selected config and index before parsing query arguments.
    let fixture = Fixture::new();
    let identity =
        serde_json::json!({"provider":"cli","model":"selected","preprocessing_version":2});
    let selected = publish_file(&fixture, "command-selected.json", identity, "selected");
    let config = fixture.directory.path().join("command.toml");
    fs::write(&config, "[embedding]\nprovider='external'\n").unwrap();
    let args = vec![
        "query text".to_owned(),
        "--config".to_owned(),
        config.to_string_lossy().into_owned(),
        "--index-path".to_owned(),
        selected.to_string_lossy().into_owned(),
    ];
    let outcome = skill_finder::app::execute(
        &fixture.binary,
        fixture.root.to_str(),
        skill_finder::app::Input::Command(&args),
    );
    assert_eq!(outcome.exit_code, 0);
    let response: Value = serde_json::from_str(&outcome.line).unwrap();
    assert!(
        response["error"]
            .as_str()
            .unwrap()
            .contains("requires an embedding")
    );
}

#[test]
fn conflicting_startup_index_options_are_argument_errors() {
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
    assert!(error.contains("selection conflicts with"), "{error}");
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
    let legacy_alias = skill_finder::app::startup_options(
        ["--index-path=chosen.sqlite"].map(str::to_owned).to_vec(),
    )
    .unwrap();
    assert_eq!(
        legacy_alias.index.unwrap().file_name().unwrap(),
        "chosen.sqlite"
    );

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
fn removed_model_options_fail_before_startup() {
    // Removed chooser flags must fail before malformed config, invalid stdin, or filesystem mutation.
    let fixture = Fixture::new();
    fixture.config("this is not valid TOML [");
    for command in ["build", "rebuild", "search", "stats", "list"] {
        for option in ["--model", "--mode", "--mod", "--mo", "--m"] {
            for selector in [vec![option, "small"], vec![&format!("{option}=small")]] {
                let mut args = vec![command, "--config", "missing.toml"];
                args.extend(selector);
                let output = fixture.run_bytes(&[0xff], &args);
                assert_eq!(
                    output.status.code(),
                    Some(2),
                    "{command} {option}: {output:?}"
                );
                let stdout = String::from_utf8_lossy(&output.stdout);
                let stderr = String::from_utf8_lossy(&output.stderr);
                assert!(
                    stdout.contains("not supported") || stderr.contains("not supported"),
                    "{output:?}"
                );
                assert!(!fixture.model_cache().exists());
                assert_eq!(fs::read_dir(&fixture.root).unwrap().count(), 0);
            }
        }
    }
}

#[test]
fn config_is_beside_executable() {
    // Executable-local layers win even when the working folder contains invalid config files.
    let fixture = Fixture::new();
    fixture.config(&format!(
        "[skills]\nroot={:?}\n[output]\nmax_results_default=2\n",
        fixture.root.to_string_lossy()
    ));
    fs::write(
        fixture
            .binary
            .parent()
            .unwrap()
            .join("skill-finder.local.toml"),
        "[embedding]\nprovider='external'\n[output]\nmax_results_default=1\n",
    )
    .unwrap();
    for name in ["skill-finder.toml", "skill-finder.local.toml"] {
        fs::write(fixture.directory.path().join(name), "invalid TOML [").unwrap();
    }
    let identity =
        serde_json::json!({"provider":"cli","model":"fixture","preprocessing_version":2});
    publish_fixture(&fixture, identity.clone());
    let input = serde_json::json!({"query":"code review","embedding":[1.0,0.0],"embedding_parameters":identity});
    let mut process = Command::new(&fixture.binary)
        .current_dir(fixture.directory.path())
        .env_remove("SKILL_ROOT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    process
        .stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes())
        .unwrap();
    let response = json(&process.wait_with_output().unwrap());
    assert_eq!(response["results"].as_array().unwrap().len(), 1);
    assert_eq!(response["results"][0]["name"], "alpha");
}

#[test]
fn external_process_prepares_and_searches_without_credentials() {
    // Session function calls keep the one-line process protocol and do not load indexer transports.
    let fixture = Fixture::new();
    fixture.config("[embedding]\nprovider='external'\napi_key_env='FINDER_PROCESS_MISSING_KEY'\n");
    let identity = serde_json::json!({"provider":"api","model":"fixture-encoder","endpoint":"https://embedding.example/v1/embeddings","preprocessing_version":2,"query_prefix":"query: "});
    let before = publish_fixture(&fixture, identity.clone());
    let prepared = json(&fixture.run(
        r#"{"tool":"skill_prepare_query","query":"Code Review"}"#,
        &[],
    ));
    assert_eq!(prepared["input"], "query: code review");
    assert_eq!(prepared["dimensions"], 2);
    let request = serde_json::json!({"tool":"skill_search","query":"Code Review","embedding":[1.0,0.0],"embedding_parameters":identity});
    let results = json(&fixture.run(&request.to_string(), &[]));
    assert_eq!(results["results"][0]["name"], "alpha");
    for (path, bytes) in before {
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
    assert!(!fixture.model_cache().exists());
}

#[test]
fn invalid_utf8_precedes_unused_credentials() {
    // A stale API build provider cannot force credentials before the request and index are known.
    let fixture = Fixture::new();
    fixture.config("[embedding]\nprovider='api'\nmodel='fixture'\napi_url='http://127.0.0.1:1/embeddings'\napi_key_env='FINDER_PROCESS_MISSING_KEY'\n");
    let output = fixture.run_bytes(&[0xff, 0xfe], &[]);
    assert!(output.status.success());
    assert!(json(&output)["error"].as_str().unwrap().contains("UTF-8"));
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
    assert!(!fixture.root.join(".index").exists());
}

fn publish_fixture(fixture: &Fixture, identity: Value) -> Vec<(PathBuf, Vec<u8>)> {
    let alpha = fixture
        .root
        .join("alpha/SKILL.md")
        .to_string_lossy()
        .replace('\\', "/");
    let beta = fixture
        .root
        .join("beta/SKILL.md")
        .to_string_lossy()
        .replace('\\', "/");
    let records = serde_json::json!([
        {"name":"beta","description":"Second skill","file":beta,"embedding_text":"beta. second skill. beta body","embedding":[1.0,0.0],"nested":true,"duplicate":true},
        {"name":"alpha","description":"First skill","file":alpha,"embedding_text":"alpha. first skill. alpha body","embedding":[1.0,0.0],"nested":false,"duplicate":false}
    ]);
    let bytes = serde_json::to_vec(&records).unwrap();
    let manifest = serde_json::json!({"schema_version":2,"embedding_parameters":identity,"built_at":"2026-11-11T00:00:00Z","skill_count":2,"skills_md5":format!("{:x}",md5::compute(&bytes)),"file_md5":{(alpha):"00000000000000000000000000000000",(beta):"00000000000000000000000000000000"}});
    let data = fixture.root.join(".index/data");
    fs::create_dir_all(&data).unwrap();
    let files = vec![
        (data.join("skills.json"), bytes),
        (
            data.join("manifest.json"),
            serde_json::to_vec(&manifest).unwrap(),
        ),
        (data.join("index.log"), b"sentinel indexer log".to_vec()),
    ];
    for (path, bytes) in &files {
        fs::write(path, bytes).unwrap();
    }
    files
}

#[test]
fn schema_mismatch_is_reported_before_decoding_records_or_loading_models() {
    // An incompatible manifest version must be actionable even when its records are unusable.
    let fixture = Fixture::new();
    let data = fixture.root.join(".index/data");
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join("manifest.json"), r#"{"schema_version":7}"#).unwrap();
    fs::write(data.join("skills.json"), "broken records").unwrap();
    let output = fixture.run(r#"{"query":"test"}"#, &[]);
    assert!(output.status.success());
    assert_eq!(
        json(&output)["error"],
        skill_finder::errors::schema(
            &fixture.root.join(".index").join("data"),
            &serde_json::json!(7)
        )
    );
    assert!(!fixture.model_cache().exists());
}

#[test]
fn selected_model_availability_ignores_stale_config() {
    // The missing-model error names the index's encoder rather than comparing build defaults.
    let fixture = Fixture::new();
    let before = publish_fixture(
        &fixture,
        serde_json::json!({"provider":"local","model":"different-model","preprocessing_version":2}),
    );
    let output = fixture.run(r#"{"query":"test"}"#, &[]);
    assert!(output.status.success());
    assert!(
        json(&output)["error"]
            .as_str()
            .unwrap()
            .contains("local model 'different-model'")
    );
    for (path, bytes) in before {
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
    assert!(!fixture.model_cache().exists());
}

#[test]
fn search_uses_the_selected_index_model_directory() {
    // A selected index supplies the model location for single and batch searches.
    let fixture = Fixture::new();
    let index_dir = fixture.directory.path().join("selected");
    fs::create_dir(&index_dir).unwrap();
    let index = publish_file(
        &fixture,
        "selected/index.json",
        serde_json::json!({"provider":"local","model":"all-MiniLM-L6-v2","preprocessing_version":2}),
        "selected",
    );
    for request in [r#"{"query":"test"}"#, r#"[{"query":"test"}]"#] {
        let response = json(&fixture.run(
            request,
            &["search", "--index-path", index.to_str().unwrap()],
        ));
        assert!(
            response["error"].as_str().unwrap().contains(
                &index_dir
                    .join("models")
                    .join("all-MiniLM-L6-v2")
                    .display()
                    .to_string()
            ),
            "{response}"
        );
    }
    assert!(!index_dir.join("models").exists());
    assert!(!fixture.model_cache().exists());
}

#[test]
fn unavailable_local_model_is_handled_without_downloading_or_mutating_the_index() {
    // A compatible index alone cannot authorize the finder to acquire a model.
    let fixture = Fixture::new();
    fixture.config("[embedding]\nprovider='api'\nmodel='stale'\napi_url='invalid'\napi_key_env='FINDER_PROCESS_MISSING_KEY'\nquery_prefix='wrong'\n");
    let before = publish_fixture(
        &fixture,
        serde_json::json!({"provider":"local","model":"all-MiniLM-L6-v2","preprocessing_version":2}),
    );
    let output = fixture.run(r#"{"query":"test"}"#, &[]);
    assert!(output.status.success());
    assert_eq!(
        json(&output)["error"],
        skill_finder::errors::missing_model(
            "all-MiniLM-L6-v2",
            &fixture
                .root
                .join(".index")
                .join("data")
                .join("models")
                .join("all-MiniLM-L6-v2")
        )
    );
    for (path, bytes) in before {
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
    assert!(!fixture.model_cache().exists());
}

#[test]
fn json_and_command_requests_produce_identical_error_bytes() {
    // Both front ends use the same request pipeline and catalogue when dependencies are unavailable.
    let fixture = Fixture::new();
    publish_fixture(
        &fixture,
        serde_json::json!({"provider":"local","model":"all-MiniLM-L6-v2","preprocessing_version":2}),
    );
    let args = ["search", "Rust testing", "--top-n", "3"].map(str::to_owned);
    let command = skill_finder::app::execute(
        &fixture.binary,
        fixture.root.to_str(),
        skill_finder::app::Input::Command(&args),
    );
    let stdin = fixture.run(r#"{"query":"Rust testing","top_n":3}"#, &[]);
    assert_eq!(command.exit_code, 0);
    assert_eq!(stdin.stdout, format!("{}\n", command.line).as_bytes());
}

#[test]
fn bare_query_and_explicit_search_run_the_same_request_pipeline() {
    // The exact bare-quoted-query form reaches the same dependency checks as the explicit command.
    let fixture = Fixture::new();
    publish_fixture(
        &fixture,
        serde_json::json!({"provider":"local","model":"all-MiniLM-L6-v2","preprocessing_version":2}),
    );
    let explicit = ["search", "code review"].map(str::to_owned);
    let bare = ["code review"].map(str::to_owned);
    let explicit_result = skill_finder::app::execute(
        &fixture.binary,
        fixture.root.to_str(),
        skill_finder::app::Input::Command(&explicit),
    );
    let bare_result = skill_finder::app::execute(
        &fixture.binary,
        fixture.root.to_str(),
        skill_finder::app::Input::Command(&bare),
    );
    assert_eq!(bare_result.exit_code, explicit_result.exit_code);
    assert_eq!(bare_result.line, explicit_result.line);
    assert!(
        bare_result.line.contains("skill-finder build"),
        "{}",
        bare_result.line
    );
}

fn serve_embeddings(request_count: usize) -> (String, std::thread::JoinHandle<Vec<Value>>) {
    use std::{
        io::Read,
        net::TcpListener,
        thread,
        time::{Duration, Instant},
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = format!("http://{}/embeddings", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut inputs = Vec::with_capacity(request_count);
        for _ in 0..request_count {
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(
                            Instant::now() < deadline,
                            "The finder never contacted the mock provider"
                        );
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(error) => panic!("Mock accept failed: {error}"),
                }
            };
            // Accepted Windows sockets can inherit the listener's nonblocking mode.
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = Vec::new();
            let mut buffer = [0_u8; 1024];
            let boundary = loop {
                let count = stream.read(&mut buffer).unwrap();
                assert!(count > 0, "Incomplete mock request headers");
                request.extend_from_slice(&buffer[..count]);
                if let Some(offset) = request.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
                    break offset + 4;
                }
            };
            let headers = String::from_utf8_lossy(&request[..boundary]);
            let length = headers
                .lines()
                .find_map(|line| {
                    let (key, value) = line.split_once(':')?;
                    key.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .unwrap();
            while request.len() < boundary + length {
                let count = stream.read(&mut buffer).unwrap();
                assert!(count > 0, "Incomplete mock request body");
                request.extend_from_slice(&buffer[..count]);
            }
            inputs.push(serde_json::from_slice(&request[boundary..boundary + length]).unwrap());
            let body = r#"{"data":[{"embedding":[1.0,0.0]}]}"#;
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
        inputs
    });
    (endpoint, server)
}

#[test]
fn api_search_normalizes_query_ranks_ties_and_preserves_the_published_files() {
    // The real process returns capped deterministic results without touching indexer-owned files.
    let fixture = Fixture::new();
    let (endpoint, server) = serve_embeddings(1);
    fixture.config(&format!("[embedding]\nprovider='api'\nmodel='fixture-model'\napi_url='{endpoint}'\napi_key_env='FINDER_PROCESS_VALID_KEY'\n"));
    let before = publish_fixture(
        &fixture,
        serde_json::json!({"provider":"api","model":"fixture-model","endpoint":endpoint,"preprocessing_version":2}),
    );
    let output = fixture.run(r###"{"query":"## **RUST** Testing","top_n":1}"###, &[]);
    assert!(output.status.success());
    let response = json(&output);
    assert_eq!(response.as_object().unwrap().len(), 1);
    let results = &response["results"];
    assert_eq!(results.as_array().unwrap().len(), 1);
    assert_eq!(results[0]["name"], "alpha");
    assert_eq!(
        results[0]["file"],
        fixture
            .root
            .join("alpha/SKILL.md")
            .to_string_lossy()
            .replace('\\', "/")
    );
    assert_eq!(results[0]["score"], 1.0);
    assert_eq!(results[0].as_object().unwrap().len(), 4);
    assert_eq!(server.join().unwrap()[0]["input"], "rust testing");
    for (path, bytes) in before {
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
    assert!(!fixture.model_cache().exists());
}

#[test]
fn empty_index_success_uses_results_wrapper() {
    // Empty success responses use the same stable wrapper as searches with matches.
    let fixture = Fixture::new();
    fixture.config("[embedding]\nmodel='all-MiniLM-L6-v2'\n");
    publish_fixture(
        &fixture,
        serde_json::json!({"provider":"local","model":"all-MiniLM-L6-v2","preprocessing_version":2}),
    );
    let data = fixture.root.join(".index/data");
    let skills = b"[]";
    fs::write(data.join("skills.json"), skills).unwrap();
    let manifest_path = data.join("manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["skill_count"] = serde_json::json!(0);
    manifest["skills_md5"] = serde_json::json!(format!("{:x}", md5::compute(skills)));
    fs::write(manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();

    let output = fixture.run(r#"{"query":"code review"}"#, &[]);
    assert!(output.status.success());
    let response = json(&output);
    assert_eq!(response.as_object().unwrap().len(), 1);
    assert_eq!(response["results"], serde_json::json!([]));
}

#[test]
fn api_search_debug_wraps_exact_query_tokens_and_preserves_ranked_results() {
    // Debug adds tokenizer evidence while preserving the normal response's scores and files.
    let fixture = Fixture::new();
    let (endpoint, server) = serve_embeddings(2);
    fixture.config(&format!("[embedding]\nprovider='api'\nmodel='fixture-model'\napi_url='{endpoint}'\napi_key_env='FINDER_PROCESS_VALID_KEY'\n"));
    let before = publish_fixture(
        &fixture,
        serde_json::json!({"provider":"api","model":"fixture-model","endpoint":endpoint,"preprocessing_version":2}),
    );

    let normal = fixture.run(r#"{"query":"code review"}"#, &["search", "--all"]);
    let debug_query = "  ## **CODE** Review  ";
    let debug = fixture.run(
        &serde_json::json!({"query":debug_query,"debug":true}).to_string(),
        &["search", "--all"],
    );
    assert!(normal.status.success());
    assert!(debug.status.success());
    let normal_response = json(&normal);
    let debug_response = json(&debug);

    assert_eq!(normal_response.as_object().unwrap().len(), 1);
    let normal_results = normal_response["results"].as_array().unwrap();
    assert_eq!(normal_results.len(), 2);
    let expected_root = fixture.root.to_string_lossy().replace('\\', "/");
    for result in normal_results {
        assert_eq!(result.as_object().unwrap().len(), 4);
        assert!(result["file"].as_str().unwrap().starts_with(&expected_root));
        assert!(result["score"].is_number());
    }

    assert_eq!(debug_response["query"], debug_query);
    assert_eq!(
        debug_response["query-tokens"],
        serde_json::json!(["code", "review"])
    );
    assert_eq!(debug_response["tokenization"], "normalized-words");
    let debug_results = debug_response["results"].as_array().unwrap();
    let mut debug_ranked_results = debug_results.clone();
    for result in &mut debug_ranked_results {
        result.as_object_mut().unwrap().remove("tokens");
    }
    assert_eq!(&debug_ranked_results, normal_results);
    assert_eq!(
        debug_results[0]["tokens"],
        serde_json::json!(["alpha.", "first", "skill.", "alpha", "body"])
    );
    assert_eq!(
        debug_results[1]["tokens"],
        serde_json::json!(["beta.", "second", "skill.", "beta", "body"])
    );
    let inputs = server.join().unwrap();
    assert_eq!(inputs[0]["input"], "code review");
    assert_eq!(inputs[1]["input"], "code review");
    for (path, bytes) in before {
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
    assert!(!fixture.model_cache().exists());
}
#[test]
fn piped_stdin_wins_over_command_arguments() {
    // Redirected JSON input controls behavior even when conflicting CLI arguments are present.
    let fixture = Fixture::new();
    let output = fixture.run("{}", &["search", "some command query", "--top-n", "100"]);
    assert!(output.status.success());
    assert_eq!(json(&output)["error"], skill_finder::errors::MISSING_QUERY);
}
#[test]
fn punctuation_only_query_fails_before_index_or_model_access() {
    // Queries without words are rejected without fetching an unavailable model.
    let fixture = Fixture::new();
    let output = fixture.run(r#"{"query":"... !!!"}"#, &[]);
    assert!(output.status.success());
    assert_eq!(json(&output)["error"], skill_finder::errors::EMPTY_QUERY);
    assert!(!fixture.root.join(".index").exists());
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
fn selected_file_prepares_without_config_encoder() {
    // Startup selection applies to redirected JSON while query arguments remain ignored.
    let fixture = Fixture::new();
    fixture.config("[embedding]\nprovider='api'\nmodel='stale'\napi_url='invalid'\napi_key_env='FINDER_PROCESS_MISSING_KEY'\n");
    let identity = serde_json::json!({"provider":"cli","model":"selected-encoder","preprocessing_version":2,"dimensions":2,"query_prefix":"query: "});
    publish_fixture(&fixture, identity.clone());
    let data = fixture.root.join(".index/data");
    let mut envelope: Value =
        serde_json::from_slice(&fs::read(data.join("manifest.json")).unwrap()).unwrap();
    envelope["schema_version"] = serde_json::json!(3);
    envelope["skills"] =
        serde_json::from_slice(&fs::read(data.join("skills.json")).unwrap()).unwrap();
    envelope.as_object_mut().unwrap().remove("skills_md5");
    let selected = fixture.directory.path().join("selected.json");
    fs::write(&selected, envelope.to_string()).unwrap();
    let output = fixture.run(
        r#"{"tool":"skill_prepare_query","query":"Code Review"}"#,
        &[
            "search",
            "ignored query",
            "--index-path",
            selected.to_str().unwrap(),
        ],
    );
    assert!(output.status.success());
    let response = json(&output);
    assert_eq!(response["model"], "selected-encoder", "{response}");
    assert_eq!(response["input"], "query: code review");
    assert_eq!(response["embedding_parameters"], identity);
    assert!(!fixture.model_cache().exists());
}

#[test]
fn selected_api_uses_index_encoder() {
    // Only transport credentials come from configuration; every vector setting comes from the index.
    let fixture = Fixture::new();
    let (endpoint, server) = serve_embeddings(1);
    fixture.config("[embedding]\nprovider='local'\nmodel='stale'\napi_key_env='FINDER_PROCESS_VALID_KEY'\nquery_prefix='wrong'\n");
    publish_fixture(
        &fixture,
        serde_json::json!({"provider":"api","model":"actual-encoder","endpoint":endpoint,"preprocessing_version":2,"dimensions":2,"query_prefix":"query: ","query_parameters":{"task":"retrieval.query"}}),
    );
    let output = fixture.run(r#"{"query":"Code Review"}"#, &[]);
    let response = json(&output);
    assert!(response["results"].is_array(), "{response}");
    let requests = server.join().unwrap();
    assert_eq!(requests[0]["model"], "actual-encoder");
    assert_eq!(requests[0]["input"], "query: code review");
    assert_eq!(requests[0]["dimensions"], 2);
    assert_eq!(requests[0]["task"], "retrieval.query");
}

fn publish_file(fixture: &Fixture, name: &str, identity: Value, label: &str) -> PathBuf {
    publish_fixture(fixture, identity.clone());
    let data = fixture.root.join(".index/data");
    let mut envelope: Value =
        serde_json::from_slice(&fs::read(data.join("manifest.json")).unwrap()).unwrap();
    let mut records: Value =
        serde_json::from_slice(&fs::read(data.join("skills.json")).unwrap()).unwrap();
    for record in records.as_array_mut().unwrap() {
        record["name"] = serde_json::json!(format!("{label}-{}", record["name"].as_str().unwrap()));
        let dimensions = identity["dimensions"].as_u64().unwrap_or(2) as usize;
        let mut vector = vec![0.0; dimensions];
        vector[0] = 1.0;
        record["embedding"] = serde_json::json!(vector);
    }
    envelope["schema_version"] = serde_json::json!(3);
    envelope["skills"] = records;
    envelope.as_object_mut().unwrap().remove("skills_md5");
    let selected = fixture.directory.path().join(name);
    fs::write(&selected, envelope.to_string()).unwrap();
    selected
}

#[test]
fn explicit_files_select_records_and_identity() {
    // Two files beside one another carry independent spaces, including through redirected stdin.
    let fixture = Fixture::new();
    fixture.config("[embedding]\nprovider='api'\napi_key_env='FINDER_PROCESS_MISSING_KEY'\n");
    let a = serde_json::json!({"provider":"cli","model":"encoder-a","dimensions":2,"preprocessing_version":2,"query_prefix":"first: "});
    let b = serde_json::json!({"provider":"cli","model":"encoder-b","dimensions":3,"preprocessing_version":2,"query_parameters":{"task":"query"}});
    let a_path = publish_file(&fixture, "a.json", a.clone(), "first");
    let b_path = publish_file(&fixture, "b.json", b.clone(), "second");
    let before = [
        (a_path.clone(), fs::read(&a_path).unwrap()),
        (b_path.clone(), fs::read(&b_path).unwrap()),
    ];
    for (name, identity, vector, label, prefix) in [
        (
            "a.json",
            a.clone(),
            serde_json::json!([1.0, 0.0]),
            "first-alpha",
            "first: code review",
        ),
        (
            "b.json",
            b.clone(),
            serde_json::json!([1.0, 0.0, 0.0]),
            "second-alpha",
            "code review",
        ),
    ] {
        let prepared = json(&fixture.run(
            r#"{"tool":"skill_prepare_query","query":"Code Review"}"#,
            &["search", "ignored", "--index-path", name],
        ));
        assert_eq!(prepared["embedding_parameters"], identity);
        assert_eq!(prepared["input"], prefix);
        let request = serde_json::json!({"query":"Code Review","embedding":vector,"embedding_parameters":identity});
        let response = json(&fixture.run(&request.to_string(), &["search", "--index-path", name]));
        assert_eq!(response["results"][0]["name"], label, "{response}");
    }
    let wrong =
        serde_json::json!({"query":"Code Review","embedding":[1.0,0.0],"embedding_parameters":a});
    let error = json(&fixture.run(&wrong.to_string(), &["search", "--index-path", "b.json"]));
    assert_eq!(
        error["error"],
        skill_finder::errors::identity(
            "model",
            Some(&b["model"]),
            Some(&serde_json::json!("encoder-a"))
        )
    );
    for (path, bytes) in before {
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
    assert!(!fixture.directory.path().join("manifest.json").exists());
    assert!(!fixture.model_cache().exists());
}

#[test]
fn explicit_missing_or_invalid_never_falls_back() {
    // Existing default records cannot mask an invalid explicit file selector.
    let fixture = Fixture::new();
    publish_fixture(
        &fixture,
        serde_json::json!({"provider":"cli","model":"default","preprocessing_version":2}),
    );
    let path = fixture.directory.path().join("selected.json");
    let args = ["search", "--index-path", path.to_str().unwrap()];
    let output = fixture.run(
        r#"{"tool":"skill_prepare_query","query":"code review"}"#,
        &args,
    );
    assert_eq!(
        json(&output)["error"],
        skill_finder::errors::selected_missing(&path)
    );
    fs::write(&path, "invalid JSON").unwrap();
    let output = fixture.run(
        r#"{"tool":"skill_prepare_query","query":"code review"}"#,
        &args,
    );
    assert_eq!(
        json(&output)["error"],
        skill_finder::errors::index_file(&path)
    );
}

#[test]
fn actual_api_checks_only_automatic_credentials() {
    // Preparation and supplied vectors for an API space work without the automatic transport key.
    let fixture = Fixture::new();
    fixture.config("[embedding]\nprovider='local'\napi_key_env='FINDER_PROCESS_MISSING_KEY'\n");
    let identity = serde_json::json!({"provider":"api","model":"actual-api","endpoint":"http://127.0.0.1:1/embed","preprocessing_version":2});
    publish_file(&fixture, "selected.json", identity.clone(), "api");
    let args = ["search", "--index-path", "selected.json"];
    let response = json(&fixture.run(r#"{"query":"code review"}"#, &args));
    assert_eq!(
        response["error"],
        skill_finder::errors::api_key("FINDER_PROCESS_MISSING_KEY")
    );
    let prepared = json(&fixture.run(
        r#"{"tool":"skill_prepare_query","query":"code review"}"#,
        &args,
    ));
    assert_eq!(prepared["embedding_parameters"], identity);
    let request = serde_json::json!({"query":"code review","embedding":[1.0,0.0],"embedding_parameters":identity});
    let response = json(&fixture.run(&request.to_string(), &args));
    assert_eq!(response["results"][0]["name"], "api-alpha");
}

#[test]
fn automatic_cli_space_requires_host_function() {
    // A CLI-built index never causes the finder to spawn a stale adapter or select another model.
    let fixture = Fixture::new();
    fixture.config("[embedding]\nprovider='cli'\ncli_program='must-not-run'\n");
    publish_file(
        &fixture,
        "selected.json",
        serde_json::json!({"provider":"cli","model":"actual-cli","preprocessing_version":2}),
        "cli",
    );
    let response = json(&fixture.run(
        r#"{"query":"code review"}"#,
        &["search", "--index-path", "selected.json"],
    ));
    assert!(
        response["error"]
            .as_str()
            .unwrap()
            .contains("Call skill_prepare_query")
    );
    assert!(!fixture.model_cache().exists());
}

#[test]
fn human_command_honors_startup_file_selector() {
    // Human command parsing retains original query/debug arguments while selecting a separate file.
    let fixture = Fixture::new();
    let selected = publish_file(
        &fixture,
        "selected.json",
        serde_json::json!({"provider":"local","model":"all-MiniLM-L6-v2","preprocessing_version":2}),
        "selected",
    );
    publish_fixture(
        &fixture,
        serde_json::json!({"provider":"cli","model":"default","preprocessing_version":2}),
    );
    let original = "  **Code** Review  ";
    let args = vec![
        original.to_owned(),
        "--debug".into(),
        "--index-path".into(),
        selected.to_string_lossy().into_owned(),
        "--top-n".into(),
        "1".into(),
    ];
    let (path, args) = skill_finder::app::startup_args(args).unwrap();
    assert_eq!(args[0], original);
    let parsed = skill_finder::protocol::parse_command(&args, 5).unwrap();
    assert_eq!(parsed.query, original);
    assert!(parsed.debug);
    let config =
        skill_finder::config::Config::load(&fixture.binary, fixture.root.to_str()).unwrap();
    let response: Value = serde_json::from_str(
        &skill_finder::app::execute_at(
            &config,
            skill_finder::app::Input::Command(&args),
            path.as_deref(),
        )
        .line,
    )
    .unwrap();
    assert_eq!(
        response["error"],
        skill_finder::errors::missing_model(
            "all-MiniLM-L6-v2",
            &selected
                .parent()
                .unwrap()
                .join("models")
                .join("all-MiniLM-L6-v2")
        )
    );
}

#[test]
fn stdin_batch_merges_results_and_scopes_debug_entries() {
    // Batch searches share a snapshot, merge duplicate files once, and expose only requested diagnostics.
    let fixture = Fixture::new();
    fixture.config("[embedding]\nprovider='external'\n");
    let identity = serde_json::json!({"provider":"cli","model":"batch-encoder","dimensions":2,"preprocessing_version":2});
    publish_file(&fixture, "batch.json", identity.clone(), "batch");
    let request = serde_json::json!([
        {"query":"batch-beta","top_n":1,"debug":true,"embedding":[1.0,0.0],"embedding_parameters":identity},
        {"query":"second query","top_n":2,"embedding":[0.0,1.0],"embedding_parameters":identity}
    ]);
    let output = fixture.run(
        &request.to_string(),
        &["search", "--all", "--index-path", "batch.json"],
    );
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert_eq!(String::from_utf8_lossy(&output.stdout).lines().count(), 1);
    let response = json(&output);
    assert_eq!(
        response["results"].as_array().unwrap().len(),
        2,
        "{response}"
    );
    assert!(response.get("query").is_none());
    assert!(response.get("query-tokens").is_none());
    assert_eq!(response["queries"].as_array().unwrap().len(), 1);
    assert_eq!(response["queries"][0]["request_index"], 1);
    assert_eq!(response["queries"][0]["query"], "batch-beta");
    assert!(response["queries"][0]["query-tokens"].is_array());
    assert!(response["queries"][0].get("query_tokens").is_none());
    assert_eq!(response["results"][0]["name"], "batch-beta");
    assert!(response["results"][0]["tokens"].is_array());

    let duplicate = serde_json::json!([
        {"query":"batch-alpha","top_n":1,"embedding":[1.0,0.0],"embedding_parameters":identity},
        {"query":"batch-alpha","top_n":1,"embedding":[1.0,0.0],"embedding_parameters":identity}
    ]);
    let output = fixture.run(
        &duplicate.to_string(),
        &["search", "--all", "--index-path", "batch.json"],
    );
    assert_eq!(json(&output)["results"].as_array().unwrap().len(), 1);
}

#[test]
fn stdin_batch_reports_first_invalid_entry_without_partial_results() {
    // Validation rejects the full batch before searching and attributes errors by one-based entry.
    let fixture = Fixture::new();
    fixture.config("[embedding]\nprovider='external'\n");
    let identity = serde_json::json!({"provider":"cli","model":"batch-encoder","dimensions":2,"preprocessing_version":2});
    publish_file(&fixture, "batch.json", identity.clone(), "batch");
    let request = serde_json::json!([
        {"query":"valid","embedding":[1.0,0.0],"embedding_parameters":identity},
        {"query":"   !!!   ","embedding":[1.0,0.0],"embedding_parameters":identity}
    ]);
    let output = fixture.run(
        &request.to_string(),
        &["search", "--index-path", "batch.json"],
    );
    assert!(output.status.success());
    assert_eq!(
        json(&output)["error"],
        format!("Batch entry 2: {}", skill_finder::errors::EMPTY_QUERY)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).lines().count(), 1);
}

#[test]
fn stdin_batch_has_no_global_result_cap() {
    // Two independent top-100 searches can return 200 distinct indexed files after merging.
    let fixture = Fixture::new();
    fixture.config("[embedding]\nprovider='external'\n");
    let identity = serde_json::json!({"provider":"cli","model":"batch-encoder","dimensions":2,"preprocessing_version":2});
    let selected = publish_file(&fixture, "many.json", identity.clone(), "many");
    let mut envelope: Value = serde_json::from_slice(&fs::read(&selected).unwrap()).unwrap();
    let mut records = Vec::new();
    let mut checksums = serde_json::Map::new();
    for (group, vector) in [("x", [1.0, 0.0]), ("y", [0.0, 1.0])] {
        for number in 0..101 {
            let name = format!("{group}-skill-{number:03}");
            let file = fixture
                .root
                .join(&name)
                .join("SKILL.md")
                .to_string_lossy()
                .replace('\\', "/");
            checksums.insert(
                file.clone(),
                serde_json::json!("00000000000000000000000000000000"),
            );
            records.push(serde_json::json!({
                "name": name,
                "description": "Batch cap fixture",
                "file": file,
                "embedding_text": format!("{name} batch cap fixture"),
                "embedding": vector,
                "nested": false,
                "duplicate": false
            }));
        }
    }
    envelope["skills"] = serde_json::json!(records);
    envelope["skill_count"] = serde_json::json!(202);
    envelope["file_md5"] = serde_json::Value::Object(checksums);
    fs::write(&selected, envelope.to_string()).unwrap();
    let request = serde_json::json!([
        {"query":"first search","top_n":100,"embedding":[1.0,0.0],"embedding_parameters":identity},
        {"query":"second search","top_n":100,"embedding":[0.0,1.0],"embedding_parameters":identity}
    ]);
    let output = fixture.run(
        &request.to_string(),
        &["search", "--index-path", "many.json"],
    );
    assert!(output.status.success());
    assert_eq!(json(&output)["results"].as_array().unwrap().len(), 200);
}

#[test]
fn batch_reuses_selected_automatic_encoder_with_supplied_vectors() {
    // A single API provider instance serves automatic entries while supplied vectors share its identity.
    let fixture = Fixture::new();
    let (endpoint, server) = serve_embeddings(1);
    let identity = serde_json::json!({"provider":"api","model":"batch-api","endpoint":endpoint,"dimensions":2,"preprocessing_version":2});
    fixture.config(&format!("[embedding]\nprovider='api'\nmodel='stale'\napi_url='{endpoint}'\napi_key_env='FINDER_PROCESS_VALID_KEY'\n"));
    publish_file(&fixture, "mixed.json", identity.clone(), "mixed");
    let request = serde_json::json!([
        {"query":"semantic request","top_n":2},
        {"query":"mixed-alpha","top_n":2,"embedding":[0.0,1.0],"embedding_parameters":identity}
    ]);
    let output = fixture.run(
        &request.to_string(),
        &["search", "--all", "--index-path", "mixed.json"],
    );
    assert!(output.status.success());
    let response = json(&output);
    assert_eq!(response["results"].as_array().unwrap().len(), 2);
    assert_eq!(response["results"][0]["name"], "mixed-alpha");
    let requests = server.join().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["input"], "semantic request");
}

#[test]
fn empty_external_batch_keeps_debug_diagnostics() {
    // An empty compatible snapshot returns no results and still reports requested external-word diagnostics.
    let fixture = Fixture::new();
    fixture.config("[embedding]\nprovider='external'\n");
    let identity = serde_json::json!({"provider":"cli","model":"empty-encoder","dimensions":2,"preprocessing_version":2,"query_prefix":"query: "});
    let selected = publish_file(&fixture, "empty.json", identity, "empty");
    let mut envelope: Value = serde_json::from_slice(&fs::read(&selected).unwrap()).unwrap();
    envelope["skills"] = serde_json::json!([]);
    envelope["skill_count"] = serde_json::json!(0);
    envelope["file_md5"] = serde_json::json!({});
    fs::write(&selected, envelope.to_string()).unwrap();
    let request = r#"[{"query":"Empty Query","debug":true}]"#;
    let output = fixture.run(request, &["search", "--index-path", "empty.json"]);
    assert!(output.status.success());
    let response = json(&output);
    assert_eq!(response["results"], serde_json::json!([]));
    assert_eq!(response["queries"][0]["tokenization"], "external-words");
    assert_eq!(
        response["queries"][0]["query-tokens"],
        serde_json::json!(["query:", "empty", "query"])
    );
}

#[test]
fn command_input_runs_each_query_with_its_own_limit() {
    // Human command arguments stay separate searches and each per-query cap applies before merging.
    if std::env::var_os("FINDER_COMMAND_TEST_CHILD").is_none() {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "command_input_runs_each_query_with_its_own_limit",
                "--nocapture",
            ])
            .env("FINDER_COMMAND_TEST_CHILD", "1")
            .env("FINDER_PROCESS_VALID_KEY", "fixture-only-key")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "child test failed: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let fixture = Fixture::new();
    let (endpoint, server) = serve_embeddings(2);
    fixture.config(&format!(
        "[embedding]\nprovider='api'\nmodel='batch-api'\napi_url='{endpoint}'\napi_key_env='FINDER_PROCESS_VALID_KEY'\n"
    ));
    let identity = serde_json::json!({"provider":"api","model":"batch-api","endpoint":endpoint,"dimensions":2,"preprocessing_version":2});
    let selected = publish_file(&fixture, "command.json", identity, "batch");
    let mut config =
        skill_finder::config::Config::load(&fixture.binary, fixture.root.to_str()).unwrap();
    config.root_only = false;
    let args = ["search", "batch-alpha", "batch-beta", "--top-n", "1"].map(str::to_owned);
    let outcome = skill_finder::app::execute_at(
        &config,
        skill_finder::app::Input::Command(&args),
        Some(&selected),
    );
    assert_eq!(outcome.exit_code, 0, "{}", outcome.line);
    let response: Value = serde_json::from_str(&outcome.line).unwrap();
    let results = response["results"]
        .as_array()
        .unwrap_or_else(|| panic!("expected search results, got {response}"));
    assert_eq!(results.len(), 2);
    let requests = server.join().unwrap_or_else(|error| {
        panic!(
            "mock API server failed: {}",
            error
                .downcast_ref::<String>()
                .map(String::as_str)
                .unwrap_or("unknown thread panic")
        )
    });
    assert_eq!(requests.len(), 2);
}

#[test]
fn batch_checks_later_identity_before_automatic_embedding() {
    // A later invalid identity must fail before an earlier entry can call its API endpoint.
    let fixture = Fixture::new();
    fixture.config("[embedding]\napi_key_env='FINDER_PROCESS_VALID_KEY'\n");
    let identity = serde_json::json!({"provider":"api","model":"batch-api","endpoint":"http://127.0.0.1:1/embed","dimensions":2,"preprocessing_version":2});
    publish_file(&fixture, "preflight.json", identity.clone(), "preflight");
    let mut wrong_identity = identity;
    wrong_identity["model"] = serde_json::json!("wrong-model");
    let request = serde_json::json!([
        {"query":"automatic request"},
        {"query":"supplied request","embedding":[1.0,0.0],"embedding_parameters":wrong_identity}
    ]);
    let response = json(&fixture.run(
        &request.to_string(),
        &["search", "--index-path", "preflight.json"],
    ));
    let error = response["error"].as_str().unwrap();
    assert!(error.starts_with("Batch entry 2:"), "{response}");
    assert!(error.contains("wrong-model"), "{response}");
    assert!(response.get("results").is_none());
}

#[test]
fn batch_attributes_missing_vectors_to_one_based_entries() {
    // Required vectors are checked in array order before any per-query ranking.
    let fixture = Fixture::new();
    fixture.config("[embedding]\nprovider='external'\n");
    let identity = serde_json::json!({"provider":"cli","model":"batch-host","dimensions":2,"preprocessing_version":2});
    publish_file(&fixture, "host.json", identity.clone(), "host");
    let supplied = serde_json::json!({"query":"supplied","embedding":[1.0,0.0],"embedding_parameters":identity});
    for (requests, position) in [
        (serde_json::json!([{"query":"missing"}, supplied]), 1),
        (serde_json::json!([supplied, {"query":"missing"}]), 2),
    ] {
        let response = json(&fixture.run(
            &requests.to_string(),
            &["search", "--index-path", "host.json"],
        ));
        let error = response["error"].as_str().unwrap();
        assert!(
            error.starts_with(&format!("Batch entry {position}:")),
            "{response}"
        );
        assert!(error.contains("requires an embedding"), "{response}");
    }
}

#[test]
fn empty_batch_snapshot_still_checks_supplied_dimensions() {
    // Empty snapshots retain their declared encoder dimensions for supplied-vector validation.
    let fixture = Fixture::new();
    fixture.config("[embedding]\nprovider='external'\n");
    let identity = serde_json::json!({"provider":"cli","model":"empty-host","dimensions":2,"preprocessing_version":2});
    let selected = publish_file(&fixture, "empty-dimensions.json", identity.clone(), "empty");
    let mut envelope: Value = serde_json::from_slice(&fs::read(&selected).unwrap()).unwrap();
    envelope["skills"] = serde_json::json!([]);
    envelope["skill_count"] = serde_json::json!(0);
    envelope["file_md5"] = serde_json::json!({});
    fs::write(&selected, envelope.to_string()).unwrap();
    let request = serde_json::json!([{"query":"search","embedding":[1.0,0.0,0.0],"embedding_parameters":identity}]);
    let response = json(&fixture.run(
        &request.to_string(),
        &["search", "--index-path", "empty-dimensions.json"],
    ));
    let error = response["error"].as_str().unwrap();
    assert!(error.starts_with("Batch entry 1:"), "{response}");
    assert!(
        error.contains("3 dimensions") && error.contains("requires 2"),
        "{response}"
    );
}

#[test]
fn retired_commands_and_selectors_fail_before_configuration_or_input() {
    // Removed grammar fails early even with malformed configuration and unreadable search input.
    let fixture = Fixture::new();
    fixture.config("invalid TOML [");
    for command in ["build", "rebuild", "search", "list", "stats"] {
        for option in [
            "--skill-root",
            "--skill-index",
            "--index",
            "--output",
            "--out",
        ] {
            for args in [
                vec![command.to_owned(), option.to_owned(), "value".into()],
                vec![command.to_owned(), format!("{option}=value")],
            ] {
                let refs = args.iter().map(String::as_str).collect::<Vec<_>>();
                let output = fixture.run_bytes(&[0xff], &refs);
                assert_eq!(output.status.code(), Some(2), "{refs:?}: {output:?}");
                assert!(String::from_utf8_lossy(&output.stdout).contains("not supported"));
                assert!(output.stderr.is_empty());
            }
        }
    }
    for word in ["list-", "list-m", "list-model", "list-models"] {
        let output = fixture.run_bytes(&[0xff], &[word, "--help"]);
        assert_eq!(output.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&output.stdout).contains("not supported"));
    }
    assert!(!fixture.model_cache().exists());
}
