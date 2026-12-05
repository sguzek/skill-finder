use skill_finder::{managed_model, snapshot};
#[path = "../src/config.rs"]
#[allow(dead_code)]
mod config;
#[path = "../src/embed.rs"]
mod embed;

use config::EmbeddingConfig;
use skill_finder::errors;
use std::{
    io::{Read, Write},
    net::TcpListener,
    path::Path,
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

fn settings(provider: &str, endpoint: &str) -> EmbeddingConfig {
    EmbeddingConfig {
        provider: provider.into(),
        model: "all-MiniLM-L6-v2".into(),
        ollama_url: endpoint.into(),
        ollama_model: Some("fixture-model".into()),
        api_url: Some(endpoint.into()),
        api_key_env: None,
        options: Default::default(),
    }
}

#[test]
fn finder_local_provider_reports_missing_model_without_creating_cache() {
    // The finder must direct model acquisition to the indexer and leave its root untouched.
    let root = tempfile::tempdir().unwrap();
    let installation = tempfile::tempdir().unwrap();
    let error = embed::create_for_index(root.path(), installation.path(), &settings("local", ""))
        .err()
        .expect("model is absent");
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
    assert_eq!(std::fs::read_dir(installation.path()).unwrap().count(), 0);
    assert!(error.contains("skill-finder build"));
    assert!(error.contains("all-MiniLM-L6-v2"));
    let model_path = root.path().join("models").join("all-MiniLM-L6-v2");
    assert_eq!(
        error,
        errors::missing_model("all-MiniLM-L6-v2", &model_path)
    );
}

#[test]
fn finder_local_provider_preserves_partial_cache_and_reports_missing_model() {
    // An interrupted acquisition remains untouched and is never opened or cleaned by the finder.
    let root = tempfile::tempdir().unwrap();
    let partial = root.path().join("models/all-MiniLM-L6-v2.partial");
    std::fs::create_dir_all(&partial).unwrap();
    std::fs::write(partial.join("sentinel"), b"keep").unwrap();
    let before = std::fs::read(partial.join("sentinel")).unwrap();
    let error = embed::create(root.path(), &settings("local", ""))
        .err()
        .expect("partial model is unavailable");
    assert_eq!(std::fs::read(partial.join("sentinel")).unwrap(), before);
    assert!(error.contains("skill-finder build"));
}

#[test]
fn finder_local_provider_leaves_incomplete_hugging_face_snapshot_untouched() {
    // A malformed completed cache is reported without adding, deleting, or rewriting files.
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("models/all-MiniLM-L6-v2");
    let repository = folder.join("models--Qdrant--all-MiniLM-L6-v2-onnx");
    let snapshot = repository.join("snapshots").join("revision-one");
    std::fs::create_dir_all(repository.join("refs")).unwrap();
    std::fs::create_dir_all(&snapshot).unwrap();
    std::fs::write(repository.join("refs/main"), "revision-one\n").unwrap();
    std::fs::write(snapshot.join("config.json"), b"partial cache").unwrap();
    let before = cache_files(&folder);
    let error = embed::create(root.path(), &settings("local", ""))
        .err()
        .expect("required model files are missing");
    assert_eq!(cache_files(&folder), before);
    let expected_folder = root.path().join("models").join("all-MiniLM-L6-v2");
    assert_eq!(
        error,
        errors::missing_model("all-MiniLM-L6-v2", &expected_folder)
    );
}

#[test]
#[ignore = "requires an explicit existing model cache"]
fn explicitly_selected_cached_model_returns_repeatable_vector() {
    // An opt-in real-cache smoke test verifies finder inference matches the registry model metadata.
    let root = std::env::var_os("SKILL_FINDER_LOCAL_MODEL_SMOKE_ROOT")
        .expect("set SKILL_FINDER_LOCAL_MODEL_SMOKE_ROOT to an existing skills root");
    let mut selected = settings("local", "");
    selected.model = std::env::var("SKILL_FINDER_LOCAL_MODEL_SMOKE_MODEL")
        .unwrap_or_else(|_| "BAAI/bge-small-en-v1.5".to_owned());
    let mut provider = embed::create(Path::new(&root), &selected).unwrap();
    assert_eq!(provider.tokenization(), "local-model");
    assert_eq!(
        provider.tokens("code review").unwrap(),
        ["[CLS]", "code", "review", "[SEP]"]
    );
    let long_tokens = provider.tokens(&"code ".repeat(600)).unwrap();
    // Compare longer input to prove the tokenizer's loaded truncation limit without hardcoding it.
    assert!(long_tokens.len() < 600);
    assert_eq!(long_tokens, provider.tokens(&"code ".repeat(1200)).unwrap());
    assert_eq!(long_tokens.first().map(String::as_str), Some("[CLS]"));
    assert_eq!(long_tokens.last().map(String::as_str), Some("[SEP]"));
    let first = provider.embed("normalized search query").unwrap();
    let second = provider.embed("normalized search query").unwrap();
    assert_eq!(first.len(), 384);
    assert_eq!(first, second);
}

#[test]
fn remote_provider_uses_ordered_normalized_word_tokens_by_default() {
    // Remote providers expose a safe ordered-word fallback without making a network request.
    let provider =
        embed::create(Path::new("."), &settings("ollama", "http://127.0.0.1:1")).unwrap();
    assert_eq!(provider.tokenization(), "normalized-words");
    assert_eq!(
        provider.tokens("code review\tlocal model").unwrap(),
        ["code", "review", "local", "model"]
    );
}

#[test]
fn invalid_cached_onnx_failure_emits_no_process_output() {
    // A broken model must become a handled error without native ONNX logs on stdout or stderr.
    const CHILD_ROOT: &str = "SKILL_FINDER_INVALID_MODEL_CHILD_ROOT";
    if let Some(root) = std::env::var_os(CHILD_ROOT) {
        let _ = embed::create(Path::new(&root), &settings("local", ""));
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let repository = root
        .path()
        .join("models/all-MiniLM-L6-v2/models--Qdrant--all-MiniLM-L6-v2-onnx");
    let snapshot = repository.join("snapshots/revision-one");
    std::fs::create_dir_all(repository.join("refs")).unwrap();
    std::fs::create_dir_all(&snapshot).unwrap();
    std::fs::write(repository.join("refs/main"), "revision-one").unwrap();
    for (file, data) in [
        ("model.onnx", &b"invalid model bytes"[..]),
        ("tokenizer.json", &b"{}"[..]),
        ("config.json", &b"{}"[..]),
        ("special_tokens_map.json", &b"{}"[..]),
        ("tokenizer_config.json", &b"{}"[..]),
    ] {
        std::fs::write(snapshot.join(file), data).unwrap();
    }
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "invalid_cached_onnx_failure_emits_no_process_output",
            "--nocapture",
        ])
        .env(CHILD_ROOT, root.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "child test failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<_> = stdout.lines().filter(|line| !line.is_empty()).collect();
    assert_eq!(lines.len(), 3, "unexpected stdout: {stdout}");
    assert_eq!(lines[0], "running 1 test", "unexpected stdout: {stdout}");
    assert!(
        lines[1].starts_with("test invalid_cached_onnx_failure_emits_no_process_output ... ok"),
        "unexpected stdout: {stdout}"
    );
    assert!(
        lines[2].starts_with("test result: ok."),
        "unexpected stdout: {stdout}"
    );
    assert!(
        output.stderr.is_empty(),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn ollama_provider_posts_embed_request_and_returns_vector() {
    // Finder uses Ollama's embedding endpoint and accepts a finite, non-empty vector.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 4096];
        let read = stream.read(&mut request).unwrap();
        assert!(String::from_utf8_lossy(&request[..read]).starts_with("POST /api/embed HTTP/1.1"));
        let body = r#"{"embeddings":[[0.25,-0.5,1.0]]}"#;
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
    });
    let mut provider = embed::create(
        Path::new("."),
        &settings("ollama", &format!("http://{address}")),
    )
    .unwrap();
    assert_eq!(
        provider.embed("normalized query").unwrap(),
        vec![0.25, -0.5, 1.0]
    );
    server.join().unwrap();
}

#[test]
fn remote_provider_retries_transient_errors_three_times() {
    // Retry delays follow the shared contract and remain deterministic under an injected sleeper.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        for _ in 0..4 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let _ = stream.read(&mut request).unwrap();
            write!(
                stream,
                "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
        }
    });
    let delays = Arc::new(Mutex::new(Vec::<Duration>::new()));
    let observed = Arc::clone(&delays);
    let mut provider = embed::create_with_sleeper(
        Path::new("."),
        &settings("ollama", &format!("http://{address}")),
        Arc::new(move |delay| observed.lock().unwrap().push(delay)),
    )
    .unwrap();
    let error = provider.embed("normalized query").unwrap_err();
    assert!(error.contains("three retries"));
    assert_eq!(
        *delays.lock().unwrap(),
        vec![
            Duration::from_secs(1),
            Duration::from_secs(4),
            Duration::from_secs(15)
        ]
    );
    server.join().unwrap();
}

#[test]
fn rate_limit_uses_retry_after_and_counts_toward_three_retries() {
    // HTTP 429 honors Retry-After while consuming the shared retry budget.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        for _ in 0..4 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let _ = stream.read(&mut request).unwrap();
            write!(stream, "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 2\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        }
    });
    let delays = Arc::new(Mutex::new(Vec::<Duration>::new()));
    let observed = Arc::clone(&delays);
    let mut provider = embed::create_with_sleeper(
        Path::new("."),
        &settings("ollama", &format!("http://{address}")),
        Arc::new(move |delay| observed.lock().unwrap().push(delay)),
    )
    .unwrap();
    assert!(provider.embed("normalized query").is_err());
    assert_eq!(*delays.lock().unwrap(), vec![Duration::from_secs(2); 3]);
    server.join().unwrap();
}

#[test]
fn missing_api_key_uses_protocol_error_without_requesting_endpoint() {
    // Missing credentials return the canonical finder diagnostic before any network activity.
    const ENV_NAME: &str = "SKILL_FINDER_EMBED_TEST_MISSING_KEY";
    const CHILD_MODE: &str = "SKILL_FINDER_MISSING_KEY_CHILD";
    if std::env::var_os(CHILD_MODE).is_some() {
        let mut config = settings("api", "http://127.0.0.1:1/embed");
        config.api_key_env = Some(ENV_NAME.into());
        let result = embed::create(Path::new("."), &config);
        assert!(matches!(result, Err(message) if message == errors::api_key(ENV_NAME)));
        return;
    }
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "missing_api_key_uses_protocol_error_without_requesting_endpoint",
            "--nocapture",
        ])
        .env(CHILD_MODE, "1")
        .env_remove(ENV_NAME)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "child test failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty(), "unexpected stderr");
    assert_test_harness_only(
        &output.stdout,
        "missing_api_key_uses_protocol_error_without_requesting_endpoint",
    );
}

#[test]
fn permanent_remote_error_is_not_retried_or_echoed() {
    // Permanent HTTP failures reveal neither request content nor endpoint and do not retry.
    const ENV_NAME: &str = "SKILL_FINDER_EMBED_TEST_SECRET";
    const CHILD_MODE: &str = "SKILL_FINDER_PERMANENT_ERROR_CHILD";
    const CHILD_ENDPOINT: &str = "SKILL_FINDER_PERMANENT_ERROR_ENDPOINT";
    if std::env::var_os(CHILD_MODE).is_some() {
        let endpoint = std::env::var(CHILD_ENDPOINT).expect("parent supplies endpoint");
        let mut config = settings("api", &endpoint);
        config.api_key_env = Some(ENV_NAME.into());
        let mut provider = embed::create_with_sleeper(
            Path::new("."),
            &config,
            Arc::new(|_| panic!("permanent errors must not be retried")),
        )
        .unwrap();
        let error = provider.embed("private query").unwrap_err();
        assert!(error.contains("HTTP 401"));
        for secret in [
            "private query",
            "private-api-key",
            "endpoint-secret",
            "provider diagnostic",
        ] {
            assert!(!error.contains(secret));
        }
        return;
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 4096];
        let _ = stream.read(&mut request).unwrap();
        let body = "private query and provider diagnostic";
        write!(
            stream,
            "HTTP/1.1 401 Unauthorized\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        )
        .unwrap();
    });
    let endpoint = format!("http://{address}/embed?token=endpoint-secret");
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "permanent_remote_error_is_not_retried_or_echoed",
            "--nocapture",
        ])
        .env(CHILD_MODE, "1")
        .env(CHILD_ENDPOINT, endpoint)
        .env(ENV_NAME, "private-api-key")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "child test failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty(), "unexpected stderr");
    assert_test_harness_only(
        &output.stdout,
        "permanent_remote_error_is_not_retried_or_echoed",
    );
    server.join().unwrap();
}

fn cache_files(folder: &Path) -> Vec<(String, Vec<u8>)> {
    fn visit(folder: &Path, current: &Path, files: &mut Vec<(String, Vec<u8>)>) {
        for entry in std::fs::read_dir(current).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                visit(folder, &path, files);
            } else {
                files.push((
                    path.strip_prefix(folder).unwrap().display().to_string(),
                    std::fs::read(path).unwrap(),
                ));
            }
        }
    }
    let mut files = Vec::new();
    visit(folder, folder, &mut files);
    files.sort_by(|left, right| left.0.cmp(&right.0));
    files
}

fn assert_test_harness_only(output: &[u8], test_name: &str) {
    let stdout = String::from_utf8_lossy(output);
    let lines: Vec<_> = stdout.lines().filter(|line| !line.is_empty()).collect();
    assert_eq!(lines.len(), 3, "unexpected stdout: {stdout}");
    assert_eq!(lines[0], "running 1 test", "unexpected stdout: {stdout}");
    assert!(
        lines[1].starts_with(&format!("test {test_name} ... ok")),
        "unexpected stdout: {stdout}"
    );
    assert!(
        lines[2].starts_with("test result: ok."),
        "unexpected stdout: {stdout}"
    );
}
use skill_finder::settings;
