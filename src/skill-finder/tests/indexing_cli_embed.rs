use skill_finder::indexing as skill_indexer;

use serde_json::{Value, json};
use skill_indexer::{
    config::{EmbeddingConfig, EmbeddingOptions},
    embed,
};
use std::{
    fs,
    io::{Read, Seek, Write},
    time::{Duration, Instant},
};

fn configuration(mode: &str) -> EmbeddingConfig {
    EmbeddingConfig {
        provider: "cli".into(),
        model: mode.into(),
        ollama_url: String::new(),
        ollama_model: None,
        api_url: None,
        api_key_env: Some("ADAPTER_CREDENTIAL_NAME".into()),
        options: EmbeddingOptions {
            dimensions: Some(2),
            cli_program: Some(std::env::current_exe().unwrap().to_string_lossy().into()),
            cli_args: vec![
                "--exact".into(),
                "cli_fixture_child".into(),
                "--nocapture".into(),
                "--skip".into(),
                "adapter-fixture-mode".into(),
            ],
            cli_timeout_seconds: 1,
            ..Default::default()
        },
    }
}

#[test]
fn cli_fixture_child() {
    if !std::env::args().any(|value| value == "adapter-fixture-mode") {
        return;
    }
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).unwrap();
    let request: Value = serde_json::from_str(&input).unwrap();
    assert_eq!(request["input_type"], "document");
    assert_eq!(request["dimensions"], 2);
    assert_eq!(request["credential_env"], "ADAPTER_CREDENTIAL_NAME");
    assert_eq!(
        request["input"],
        json!(["first exact input", "second input"])
    );
    eprintln!("PRIVATE_ADAPTER_DIAGNOSTIC");
    match request["model"].as_str().unwrap() {
        "timeout" => std::thread::sleep(Duration::from_secs(10)),
        "nonzero" => std::process::exit(3),
        _ => {}
    }
    // The response file is seekable: replace test-harness banners before exiting.
    #[cfg(windows)]
    let handle = {
        use std::os::windows::io::AsHandle;
        std::io::stdout().as_handle().try_clone_to_owned().unwrap()
    };
    #[cfg(not(windows))]
    let handle = {
        use std::os::fd::AsFd;
        std::io::stdout().as_fd().try_clone_to_owned().unwrap()
    };
    let mut output = fs::File::from(handle);
    output.set_len(0).unwrap();
    output.rewind().unwrap();
    let body = match request["model"].as_str().unwrap() {
        "badcount" => json!({"embeddings":[[1.0,0.0]]}),
        "baddimension" => json!({"embeddings":[[1.0],[0.0]]}),
        "malformed" => {
            output.write_all(b"PRIVATE_INVALID_OUTPUT").unwrap();
            output.flush().unwrap();
            std::process::exit(0);
        }
        _ => json!({"embeddings":[[1.0,0.0],[0.0,1.0]]}),
    };
    serde_json::to_writer(&mut output, &body).unwrap();
    output.flush().unwrap();
    std::process::exit(0);
}

#[test]
fn cli_batch_preserves_order_and_cleans_private_files() {
    // A direct adapter receives exact prepared inputs and returns one ordered vector per skill.
    let root = tempfile::tempdir().unwrap();
    let mut provider = embed::create(root.path(), &configuration("ok")).unwrap();
    let values = provider.embed_batch(&["first exact input".into(), "second input".into()]);
    assert_eq!(values, vec![Ok(vec![1.0, 0.0]), Ok(vec![0.0, 1.0])]);
    assert_eq!(
        fs::read_dir(root.path().join(".index/data"))
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn cli_failures_and_timeout_fail_the_batch_without_private_output() {
    // Invalid responses and child failures cannot publish partial results or expose adapter output.
    for mode in [
        "badcount",
        "baddimension",
        "malformed",
        "nonzero",
        "timeout",
    ] {
        let root = tempfile::tempdir().unwrap();
        let mut provider = embed::create(root.path(), &configuration(mode)).unwrap();
        let start = Instant::now();
        let values = provider.embed_batch(&["first exact input".into(), "second input".into()]);
        assert_eq!(values.len(), 2);
        for value in values {
            let error = value.unwrap_err();
            assert!(!error.contains("PRIVATE"));
            assert!(!error.contains("first exact"));
        }
        assert!(start.elapsed() < Duration::from_secs(5));
        assert_eq!(
            fs::read_dir(root.path().join(".index/data"))
                .unwrap()
                .count(),
            0
        );
    }
}
