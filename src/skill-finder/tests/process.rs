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
        let mut process = Command::new(&self.binary)
            .args(args)
            .current_dir(self.directory.path())
            .env("SKILLS_ROOT", &self.root)
            .env("SKILL_INDEXER_DEBUG", "1")
            .env_remove("FINDER_PROCESS_MISSING_KEY")
            .env("FINDER_PROCESS_VALID_KEY", "fixture-only-key")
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
            self.binary.parent().unwrap().join("skill-indexer.toml"),
            text,
        )
        .unwrap();
    }
}

#[test]
fn external_process_prepares_and_searches_without_credentials() {
    // Session function calls keep the one-line process protocol and do not load indexer transports.
    let fixture = Fixture::new();
    fixture.config("[embedding]\nprovider='external'\napi_key_env='FINDER_PROCESS_MISSING_KEY'\n");
    let identity = serde_json::json!({"provider":"api","model":"fixture-encoder","endpoint":"https://embedding.example/v1/embeddings","preprocessing_version":1,"query_prefix":"query: "});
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
    assert!(!fixture.root.join(".index/models").exists());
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
        skill_finder::errors::no_index(&fixture.root.join(".index").join("data"))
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
    assert!(!fixture.root.join(".index/models").exists());
}

#[test]
fn selected_model_availability_ignores_stale_config() {
    // The missing-model error names the index's encoder rather than comparing build defaults.
    let fixture = Fixture::new();
    let before = publish_fixture(
        &fixture,
        serde_json::json!({"provider":"local","model":"different-model","preprocessing_version":1}),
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
    assert!(!fixture.root.join(".index/models").exists());
}

#[test]
fn unavailable_local_model_is_handled_without_downloading_or_mutating_the_index() {
    // A compatible index alone cannot authorize the finder to acquire a model.
    let fixture = Fixture::new();
    fixture.config("[embedding]\nprovider='api'\nmodel='stale'\napi_url='invalid'\napi_key_env='FINDER_PROCESS_MISSING_KEY'\nquery_prefix='wrong'\n");
    let before = publish_fixture(
        &fixture,
        serde_json::json!({"provider":"local","model":"all-MiniLM-L6-v2","preprocessing_version":1}),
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
                .join("models")
                .join("all-MiniLM-L6-v2")
        )
    );
    for (path, bytes) in before {
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
    assert!(!fixture.root.join(".index/models").exists());
}

#[test]
fn json_and_command_requests_produce_identical_error_bytes() {
    // Both front ends use the same request pipeline and catalogue when dependencies are unavailable.
    let fixture = Fixture::new();
    publish_fixture(
        &fixture,
        serde_json::json!({"provider":"local","model":"all-MiniLM-L6-v2","preprocessing_version":1}),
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
        serde_json::json!({"provider":"local","model":"all-MiniLM-L6-v2","preprocessing_version":1}),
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
    assert!(bare_result.line.contains("skill-indexer rebuild"));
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
        serde_json::json!({"provider":"api","model":"fixture-model","endpoint":endpoint,"preprocessing_version":1}),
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
    assert!(!fixture.root.join(".index/models").exists());
}

#[test]
fn empty_index_success_uses_results_wrapper() {
    // Empty success responses use the same stable wrapper as searches with matches.
    let fixture = Fixture::new();
    fixture.config("[embedding]\nmodel='all-MiniLM-L6-v2'\n");
    publish_fixture(
        &fixture,
        serde_json::json!({"provider":"local","model":"all-MiniLM-L6-v2","preprocessing_version":1}),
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
        serde_json::json!({"provider":"api","model":"fixture-model","endpoint":endpoint,"preprocessing_version":1}),
    );

    let normal = fixture.run(r#"{"query":"code review"}"#, &[]);
    let debug_query = "  ## **CODE** Review  ";
    let debug = fixture.run(
        &serde_json::json!({"query":debug_query,"debug":true}).to_string(),
        &[],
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
    assert!(!fixture.root.join(".index/models").exists());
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
    let identity = serde_json::json!({"provider":"cli","model":"selected-encoder","preprocessing_version":1,"dimensions":2,"query_prefix":"query: "});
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
        &["ignored query", "--index", selected.to_str().unwrap()],
    );
    assert!(output.status.success());
    let response = json(&output);
    assert_eq!(response["model"], "selected-encoder", "{response}");
    assert_eq!(response["input"], "query: code review");
    assert_eq!(response["embedding_parameters"], identity);
    assert!(!fixture.root.join(".index/models").exists());
}

#[test]
fn selected_api_uses_index_encoder() {
    // Only transport credentials come from configuration; every vector setting comes from the index.
    let fixture = Fixture::new();
    let (endpoint, server) = serve_embeddings(1);
    fixture.config("[embedding]\nprovider='local'\nmodel='stale'\napi_key_env='FINDER_PROCESS_VALID_KEY'\nquery_prefix='wrong'\n");
    publish_fixture(
        &fixture,
        serde_json::json!({"provider":"api","model":"actual-encoder","endpoint":endpoint,"preprocessing_version":1,"dimensions":2,"query_prefix":"query: ","query_parameters":{"task":"retrieval.query"}}),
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
    let a = serde_json::json!({"provider":"cli","model":"encoder-a","dimensions":2,"preprocessing_version":1,"query_prefix":"first: "});
    let b = serde_json::json!({"provider":"cli","model":"encoder-b","dimensions":3,"preprocessing_version":1,"query_parameters":{"task":"query"}});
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
            &["ignored", "--index", name],
        ));
        assert_eq!(prepared["embedding_parameters"], identity);
        assert_eq!(prepared["input"], prefix);
        let request = serde_json::json!({"query":"Code Review","embedding":vector,"embedding_parameters":identity});
        let response = json(&fixture.run(&request.to_string(), &["--index", name]));
        assert_eq!(response["results"][0]["name"], label, "{response}");
    }
    let wrong =
        serde_json::json!({"query":"Code Review","embedding":[1.0,0.0],"embedding_parameters":a});
    let error = json(&fixture.run(&wrong.to_string(), &["--index", "b.json"]));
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
    assert!(!fixture.root.join(".index/models").exists());
}

#[test]
fn explicit_missing_or_invalid_never_falls_back() {
    // Existing default records cannot mask an invalid explicit file selector.
    let fixture = Fixture::new();
    publish_fixture(
        &fixture,
        serde_json::json!({"provider":"cli","model":"default","preprocessing_version":1}),
    );
    let path = fixture.directory.path().join("selected.json");
    let args = ["--index", path.to_str().unwrap()];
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
    let identity = serde_json::json!({"provider":"api","model":"actual-api","endpoint":"http://127.0.0.1:1/embed","preprocessing_version":1});
    publish_file(&fixture, "selected.json", identity.clone(), "api");
    let args = ["--index", "selected.json"];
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
        serde_json::json!({"provider":"cli","model":"actual-cli","preprocessing_version":1}),
        "cli",
    );
    let response = json(&fixture.run(r#"{"query":"code review"}"#, &["--index", "selected.json"]));
    assert!(
        response["error"]
            .as_str()
            .unwrap()
            .contains("Call skill_prepare_query")
    );
    assert!(!fixture.root.join(".index/models").exists());
}

#[test]
fn human_command_honors_startup_file_selector() {
    // Human command parsing retains original query/debug arguments while selecting a separate file.
    let fixture = Fixture::new();
    let selected = publish_file(
        &fixture,
        "selected.json",
        serde_json::json!({"provider":"local","model":"all-MiniLM-L6-v2","preprocessing_version":1}),
        "selected",
    );
    publish_fixture(
        &fixture,
        serde_json::json!({"provider":"cli","model":"default","preprocessing_version":1}),
    );
    let original = "  **Code** Review  ";
    let args = vec![
        original.to_owned(),
        "--debug".into(),
        "--index".into(),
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
            &fixture
                .root
                .join(".index")
                .join("models")
                .join("all-MiniLM-L6-v2")
        )
    );
}
