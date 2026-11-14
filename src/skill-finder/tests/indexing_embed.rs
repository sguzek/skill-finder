use skill_finder::indexing as skill_indexer;

mod indexing {
    pub use skill_finder::indexing::*;
}

#[path = "../src/indexing/embed.rs"]
#[allow(dead_code)]
mod embed;

use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use embed::{create, create_with_sleeper, model_cache_path, resolve_model, sanitise_model_name};
use skill_indexer::config::EmbeddingConfig;

#[cfg(all(windows, target_env = "gnu"))]
use embed::initialize_runtime;
#[cfg(all(windows, target_env = "gnu"))]
use std::process::Command;

fn config(provider: &str, endpoint: &str) -> EmbeddingConfig {
    EmbeddingConfig {
        provider: provider.to_owned(),
        model: "all-MiniLM-L6-v2".to_owned(),
        ollama_url: endpoint.to_owned(),
        ollama_model: Some("test-embed".to_owned()),
        api_url: Some(endpoint.to_owned()),
        api_key_env: None,
        options: Default::default(),
    }
}

#[test]
fn local_provider_rejects_settings_without_creating_cache() {
    // Direct provider construction must enforce fixed encoder settings before locks or acquisition.
    let root = tempfile::tempdir().unwrap();
    let mut settings = config("local", "");
    settings.model = "BGESmallENV15Q".into();
    settings.options.query_prefix = Some(String::new());
    let error = match create(root.path(), &settings) {
        Ok(_) => panic!("altered local query preparation was accepted"),
        Err(error) => error,
    };
    assert!(error.contains("embedding.query_prefix"), "{error}");
    assert!(error.contains("Remove"), "{error}");
    assert!(!root.path().join("models").exists());
}

#[test]
fn retry_counters_follow_batch_inputs() {
    // Repeated retries count each batch's inputs once, while permanent failures add no retries.
    const ENV_NAME: &str = "SKILL_INDEXER_COUNTER_TEST_KEY";
    let _guard = API_ENV_LOCK.lock().unwrap();
    unsafe { std::env::set_var(ENV_NAME, "fixture-only-key") };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/embeddings", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        for (status, body) in [
            (503, "{}"),
            (503, "{}"),
            (
                200,
                r#"{"data":[{"embedding":[1.0,0.0]},{"embedding":[0.0,1.0]}]}"#,
            ),
            (401, "{}"),
            (200, r#"{"data":[{"embedding":[1.0,0.0]}]}"#),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            read_counter_request(&mut stream);
            write!(stream,"HTTP/1.1 {status} Response\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
    });
    let mut settings = config("api", &endpoint);
    settings.api_key_env = Some(ENV_NAME.into());
    let mut provider =
        create_with_sleeper(std::path::Path::new("."), &settings, Arc::new(|_| {})).unwrap();
    assert_eq!(provider.retry_stats(), embed::RetryStats::default());
    assert!(
        provider
            .embed_batch(&["first".into(), "second".into()])
            .iter()
            .all(Result::is_ok)
    );
    assert_eq!(
        provider.retry_stats(),
        embed::RetryStats {
            retried_skills: 2,
            retry_requests: 2
        }
    );
    assert!(provider.embed("permanent failure").is_err());
    assert_eq!(
        provider.retry_stats(),
        embed::RetryStats {
            retried_skills: 2,
            retry_requests: 2
        }
    );
    assert!(provider.embed("normal success").is_ok());
    assert_eq!(
        provider.retry_stats(),
        embed::RetryStats {
            retried_skills: 2,
            retry_requests: 2
        }
    );
    let fresh =
        create_with_sleeper(std::path::Path::new("."), &settings, Arc::new(|_| {})).unwrap();
    assert_eq!(fresh.retry_stats(), embed::RetryStats::default());
    server.join().unwrap();
    unsafe { std::env::remove_var(ENV_NAME) };
}

fn read_counter_request(stream: &mut std::net::TcpStream) {
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut bytes = Vec::new();
    loop {
        let mut buffer = [0; 4096];
        let count = stream.read(&mut buffer).unwrap();
        assert!(count > 0);
        bytes.extend_from_slice(&buffer[..count]);
        if let Some(end) = bytes.windows(4).position(|value| value == b"\r\n\r\n") {
            let header = String::from_utf8_lossy(&bytes[..end]).to_ascii_lowercase();
            let length: usize = header
                .lines()
                .find_map(|line| line.strip_prefix("content-length: "))
                .unwrap()
                .parse()
                .unwrap();
            if bytes.len() >= end + 4 + length {
                return;
            }
        }
    }
}

#[test]
fn sanitise_model_name_applies_contract_replacements_in_order() {
    // Cache paths must agree across the two binaries for unusual model names.
    assert_eq!(
        sanitise_model_name("sentence-transformers/all-MiniLM-L6-v2"),
        "sentence-transformers_all-MiniLM-L6-v2"
    );
    assert_eq!(sanitise_model_name("model v2 (beta)"), "modelv2beta");
    assert_eq!(sanitise_model_name("a\\b/c"), "a_b_c");
}

#[test]
fn default_model_alias_resolves_to_fastembed_model_without_downloading() {
    // The documented default must map to a supported model enum without accessing the network.
    assert!(resolve_model("all-MiniLM-L6-v2").is_some());
    assert!(resolve_model("sentence-transformers/all-MiniLM-L6-v2").is_some());
    assert!(resolve_model("model-that-does-not-exist").is_none());
    assert_eq!(
        resolve_model("BAAI/bge-small-en-v1.5"),
        Some(fastembed::EmbeddingModel::BGESmallENV15Q)
    );
}

#[test]
fn api_batch_sends_role_parameters_and_restores_indexed_response_order() {
    // Remote batching preserves skill/vector correspondence even when the endpoint reorders entries.
    const ENV_NAME: &str = "SKILL_INDEXER_BATCH_TEST_KEY";
    let _guard = API_ENV_LOCK.lock().unwrap();
    unsafe { std::env::set_var(ENV_NAME, "fixture-only-key") };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/embeddings", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut bytes = Vec::new();
        loop {
            let mut buffer = [0; 4096];
            let count = stream.read(&mut buffer).unwrap();
            assert!(count > 0);
            bytes.extend_from_slice(&buffer[..count]);
            if let Some(end) = bytes.windows(4).position(|value| value == b"\r\n\r\n") {
                let header = String::from_utf8_lossy(&bytes[..end]).to_ascii_lowercase();
                let length: usize = header
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length: "))
                    .unwrap()
                    .parse()
                    .unwrap();
                if bytes.len() < end + 4 + length {
                    continue;
                }
                assert!(header.contains("authorization: bearer fixture-only-key"));
                let body: serde_json::Value = serde_json::from_slice(&bytes[end + 4..]).unwrap();
                assert_eq!(
                    body["input"],
                    serde_json::json!(["prepared one", "prepared two"])
                );
                assert_eq!(body["encoding_format"], "float");
                assert_eq!(body["dimensions"], 2);
                assert_eq!(body["input_type"], "search_document");
                break;
            }
        }
        let body =
            r#"{"data":[{"index":1,"embedding":[0.0,1.0]},{"index":0,"embedding":[1.0,0.0]}]}"#;
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
    });
    let mut settings = config("api", &endpoint);
    settings.api_key_env = Some(ENV_NAME.into());
    settings.options.dimensions = Some(2);
    settings
        .options
        .document_parameters
        .insert("input_type".into(), serde_json::json!("search_document"));
    let mut provider = create(std::path::Path::new("."), &settings).unwrap();
    assert_eq!(
        provider.embed_batch(&["prepared one".into(), "prepared two".into()]),
        vec![Ok(vec![1.0, 0.0]), Ok(vec![0.0, 1.0])]
    );
    server.join().unwrap();
    unsafe { std::env::remove_var(ENV_NAME) };
}

#[test]
fn unsafe_sanitised_model_names_cannot_escape_cache_folder() {
    // Empty and traversal-like identifiers must not resolve to the models parent.
    let root = std::path::Path::new("C:/install/models");
    assert!(model_cache_path(root, "").is_err());
    assert!(model_cache_path(root, ".").is_err());
    assert!(model_cache_path(root, "..").is_err());
    assert_eq!(
        model_cache_path(root, "model v2").unwrap(),
        root.join("modelv2")
    );
}

#[test]
fn ollama_uses_embed_api_and_parses_vector() {
    // Ollama's service response must become a usable vector without contacting a live service.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let service = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 4096];
        let count = stream.read(&mut request).unwrap();
        let request = String::from_utf8_lossy(&request[..count]);
        assert!(request.starts_with("POST /api/embed HTTP/1.1"));
        let body = r#"{"embeddings":[[0.25,-0.5,1.0]]}"#;
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
    });
    let mut provider = create(
        std::path::Path::new("."),
        &config("ollama", &format!("http://{address}")),
    )
    .unwrap();
    assert_eq!(provider.embed("test input").unwrap(), vec![0.25, -0.5, 1.0]);
    service.join().unwrap();
}

#[test]
fn unsupported_provider_is_rejected_without_fallback() {
    // Unknown names must fail explicitly instead of selecting a different backend.
    let result = create(
        std::path::Path::new("."),
        &config("unknown", "http://localhost"),
    );
    assert!(matches!(result, Err(message) if message.contains("unsupported")));
}

#[test]
fn transient_ollama_failures_retry_three_times_with_configured_delays() {
    // The retry schedule is honored while the injected sleeper keeps the test deterministic.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let service = thread::spawn(move || {
        for _ in 0..4 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let _ = stream.read(&mut request).unwrap();
            let body = "{}";
            write!(stream, "HTTP/1.1 503 Service Unavailable\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
        }
    });
    let delays = Arc::new(Mutex::new(Vec::<Duration>::new()));
    let observed = Arc::clone(&delays);
    let mut provider = create_with_sleeper(
        std::path::Path::new("."),
        &config("ollama", &format!("http://{address}")),
        Arc::new(move |delay| observed.lock().unwrap().push(delay)),
    )
    .unwrap();
    let error = provider.embed("test input").unwrap_err();
    assert!(error.contains("three retries"));
    assert_eq!(
        *delays.lock().unwrap(),
        vec![
            Duration::from_secs(1),
            Duration::from_secs(4),
            Duration::from_secs(15)
        ]
    );
    service.join().unwrap();
}

#[test]
fn ollama_429_uses_retry_after_for_each_retry() {
    // Rate limits honor Retry-After, including the configured retry count.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let service = thread::spawn(move || {
        for _ in 0..4 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let _ = stream.read(&mut request).unwrap();
            write!(stream, "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 2\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        }
    });
    let delays = Arc::new(Mutex::new(Vec::<Duration>::new()));
    let observed = Arc::clone(&delays);
    let mut provider = create_with_sleeper(
        std::path::Path::new("."),
        &config("ollama", &format!("http://{address}")),
        Arc::new(move |delay| observed.lock().unwrap().push(delay)),
    )
    .unwrap();
    assert!(provider.embed("test input").is_err());
    assert_eq!(*delays.lock().unwrap(), vec![Duration::from_secs(2); 3]);
    service.join().unwrap();
}

#[test]
fn permanent_api_error_redacts_endpoint_key_and_response_body() {
    // Permanent provider errors expose only provider/status, never URL, credential, or body.
    const ENV_NAME: &str = "SKILL_INDEXER_EMBED_TEST_SECRET";
    let _guard = API_ENV_LOCK.lock().unwrap();
    unsafe { std::env::set_var(ENV_NAME, "header-secret-value") };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let service = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 4096];
        let count = stream.read(&mut request).unwrap();
        let request = String::from_utf8_lossy(&request[..count]).to_ascii_lowercase();
        assert!(request.contains("authorization: bearer header-secret-value"));
        let body = "skill-text-secret response diagnostic";
        write!(
            stream,
            "HTTP/1.1 401 Unauthorized\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        )
        .unwrap();
    });
    let endpoint = format!("http://{address}/embed?token=url-secret-value");
    let mut settings = config("api", &endpoint);
    settings.api_key_env = Some(ENV_NAME.to_owned());
    let delays = Arc::new(Mutex::new(Vec::<Duration>::new()));
    let observed = Arc::clone(&delays);
    let mut provider = create_with_sleeper(
        std::path::Path::new("."),
        &settings,
        Arc::new(move |delay| observed.lock().unwrap().push(delay)),
    )
    .unwrap();
    let error = provider.embed("skill-text-secret").unwrap_err();
    assert!(error.contains("HTTP 401"));
    for secret in [
        "url-secret-value",
        "header-secret-value",
        "skill-text-secret",
        "response diagnostic",
    ] {
        assert!(!error.contains(secret));
    }
    assert!(delays.lock().unwrap().is_empty());
    service.join().unwrap();
    unsafe { std::env::remove_var(ENV_NAME) };
}

#[test]
fn redirected_api_endpoint_is_not_followed_or_retried() {
    // Redirects are rejected to prevent forwarding credentials or endpoint queries elsewhere.
    const ENV_NAME: &str = "SKILL_INDEXER_EMBED_TEST_REDIRECT_SECRET";
    let _guard = API_ENV_LOCK.lock().unwrap();
    unsafe { std::env::set_var(ENV_NAME, "redirect-key") };
    let destination = TcpListener::bind("127.0.0.1:0").unwrap();
    destination.set_nonblocking(true).unwrap();
    let destination_address = destination.local_addr().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let service = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 4096];
        let _ = stream.read(&mut request).unwrap();
        write!(stream, "HTTP/1.1 302 Found\r\nLocation: http://{destination_address}/?token=redirect-url-secret\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
    });
    let endpoint = format!("http://{address}/embed?token=original-url-secret");
    let mut settings = config("api", &endpoint);
    settings.api_key_env = Some(ENV_NAME.to_owned());
    let mut provider = create_with_sleeper(
        std::path::Path::new("."),
        &settings,
        Arc::new(|_| panic!("redirect response must not be retried")),
    )
    .unwrap();
    let error = provider.embed("test input").unwrap_err();
    assert!(error.contains("HTTP 302"));
    assert!(!error.contains("original-url-secret"));
    assert!(!error.contains("redirect-url-secret"));
    assert!(destination.accept().is_err());
    service.join().unwrap();
    unsafe { std::env::remove_var(ENV_NAME) };
}

#[test]
fn remote_embedding_dimension_must_remain_stable() {
    // Responses from one provider instance cannot silently change vector shape.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let service = thread::spawn(move || {
        for body in [
            r#"{"embeddings":[[0.1,0.2,0.3]]}"#,
            r#"{"embeddings":[[0.1,0.2]]}"#,
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let _ = stream.read(&mut request).unwrap();
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
        }
    });
    let mut provider = create(
        std::path::Path::new("."),
        &config("ollama", &format!("http://{address}")),
    )
    .unwrap();
    assert_eq!(provider.embed("first").unwrap().len(), 3);
    assert!(provider.embed("second").unwrap_err().contains("dimensions"));
    service.join().unwrap();
}

#[cfg(all(windows, target_env = "gnu"))]
#[test]
fn missing_or_incompatible_runtime_is_reported_without_panicking() {
    // Runtime loading failures are returned cleanly in a fresh process before ONNX APIs run.
    const CHILD_MODE: &str = "SKILL_INDEXER_TEST_ORT_CHILD";
    if let Some(mode) = std::env::var_os(CHILD_MODE) {
        let error = initialize_runtime().unwrap_err();
        let expected = if mode.to_string_lossy() == "missing" {
            "is missing"
        } else {
            "could not be loaded"
        };
        assert!(
            error.contains(expected),
            "unexpected runtime error: {error}"
        );
        return;
    }

    let temp = tempfile::tempdir().unwrap();
    let missing_path = temp.path().join("missing-runtime.dll");
    let invalid_path = temp.path().join("invalid-runtime.dll");
    std::fs::write(&invalid_path, b"not a runtime library").unwrap();
    for (mode, path) in [("missing", missing_path), ("invalid", invalid_path)] {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "missing_or_incompatible_runtime_is_reported_without_panicking",
                "--nocapture",
            ])
            .env(CHILD_MODE, mode)
            .env("ORT_DYLIB_PATH", path)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "runtime child failed for {mode}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

static API_ENV_LOCK: Mutex<()> = Mutex::new(());
