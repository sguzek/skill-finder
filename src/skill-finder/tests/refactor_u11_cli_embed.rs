use skill_finder::indexing as skill_indexer;

use serde_json::json;
use skill_indexer::{
    config::{EmbeddingConfig, EmbeddingOptions},
    embed,
};
use std::{
    fs,
    io::{Seek, Write},
    path::PathBuf,
    time::Duration,
};

const FAILURE: &str = "The batch CLI embedding adapter failed";
const HUGE: &str = "u11-huge-output";
const NONZERO: &str = "u11-nonzero-valid";
const SLOW: &str = "u11-slow-valid";

fn configuration(program: Option<String>, mode: &str, timeout: u64) -> EmbeddingConfig {
    EmbeddingConfig {
        provider: "cli".into(),
        model: "ok".into(),
        ollama_url: String::new(),
        ollama_model: None,
        api_url: None,
        api_key_env: None,
        options: EmbeddingOptions {
            dimensions: Some(2),
            cli_program: program,
            cli_args: vec![
                "--exact".into(),
                "u11_adapter_child".into(),
                "--nocapture".into(),
                "--skip".into(),
                mode.into(),
            ],
            cli_timeout_seconds: timeout,
            ..Default::default()
        },
    }
}

fn this_executable() -> Option<String> {
    Some(
        std::env::current_exe()
            .unwrap()
            .to_string_lossy()
            .into_owned(),
    )
}

/// The child's standard output as a file, cleared so that test-harness banners are removed.
fn adapter_output() -> fs::File {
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
    output
}

#[test]
fn u11_adapter_child() {
    let args: Vec<String> = std::env::args().collect();
    let has = |mode: &str| args.iter().any(|value| value == mode);
    if has(HUGE) {
        let mut output = adapter_output();
        serde_json::to_writer(&mut output, &json!({"embeddings":[[1.0,0.0],[0.0,1.0]]})).unwrap();
        output.write_all(&vec![b' '; 64 * 1024 * 1024]).unwrap();
        output.flush().unwrap();
        std::process::exit(0);
    }
    if has(NONZERO) {
        let mut output = adapter_output();
        serde_json::to_writer(&mut output, &json!({"embeddings":[[1.0,0.0],[0.0,1.0]]})).unwrap();
        output.flush().unwrap();
        std::process::exit(3);
    }
    if has(SLOW) {
        std::thread::sleep(Duration::from_millis(300));
        let mut output = adapter_output();
        serde_json::to_writer(&mut output, &json!({"embeddings":[[1.0,0.0],[0.0,1.0]]})).unwrap();
        output.flush().unwrap();
        std::process::exit(0);
    }
}

fn inputs() -> Vec<String> {
    vec!["first exact input".into(), "second input".into()]
}

fn assert_every_result_is_the_adapter_failure(values: Vec<Result<Vec<f32>, String>>) {
    assert_eq!(values.len(), 2);
    for value in values {
        let error = value.unwrap_err();
        assert!(error.starts_with(FAILURE), "{error}");
    }
}

#[test]
fn a_batch_script_program_is_refused_at_creation_with_the_native_executable_message() {
    for program in ["tool.bat", "TOOL.CMD"] {
        let root = tempfile::tempdir().unwrap();
        let err = embed::create(
            root.path(),
            &configuration(Some(program.into()), "u11-none", 1),
        )
        .err()
        .unwrap();
        assert!(
            err.starts_with("The CLI adapter must be a native executable."),
            "{err}"
        );
    }
}

#[test]
fn an_executable_or_extensionless_program_is_accepted_at_creation() {
    for program in ["tool.exe", "tool"] {
        let root = tempfile::tempdir().unwrap();
        let created = embed::create(
            root.path(),
            &configuration(Some(program.into()), "u11-none", 1),
        );
        assert!(created.is_ok(), "{program}");
    }
}

#[test]
fn a_missing_or_blank_program_is_refused_with_the_adapter_message() {
    for program in [None, Some("   ".to_string())] {
        let root = tempfile::tempdir().unwrap();
        let err = embed::create(root.path(), &configuration(program, "u11-none", 1))
            .err()
            .unwrap();
        assert!(err.starts_with(FAILURE), "{err}");
    }
}

#[test]
fn a_program_that_cannot_start_fails_each_skill_with_the_adapter_message() {
    let root = tempfile::tempdir().unwrap();
    let mut provider = embed::create(
        root.path(),
        &configuration(Some("u11-no-such-program-anywhere".into()), "u11-none", 1),
    )
    .unwrap();
    let values = provider.embed_batch(&inputs());
    assert_every_result_is_the_adapter_failure(values);
}

#[test]
fn an_empty_batch_returns_no_results() {
    let root = tempfile::tempdir().unwrap();
    let mut provider = embed::create(
        root.path(),
        &configuration(this_executable(), "u11-none", 10),
    )
    .unwrap();
    assert!(provider.embed_batch(&[]).is_empty());
}

#[test]
fn an_adapter_output_over_the_size_limit_fails_the_batch() {
    let root = tempfile::tempdir().unwrap();
    let mut provider =
        embed::create(root.path(), &configuration(this_executable(), HUGE, 60)).unwrap();
    let values = provider.embed_batch(&inputs());
    assert_every_result_is_the_adapter_failure(values);
}

#[test]
fn an_adapter_that_exits_nonzero_fails_the_batch_even_with_valid_output() {
    let root = tempfile::tempdir().unwrap();
    let mut provider =
        embed::create(root.path(), &configuration(this_executable(), NONZERO, 10)).unwrap();
    let values = provider.embed_batch(&inputs());
    assert_every_result_is_the_adapter_failure(values);
}

#[test]
fn an_adapter_that_finishes_within_its_timeout_returns_its_vectors() {
    let root = tempfile::tempdir().unwrap();
    let mut provider =
        embed::create(root.path(), &configuration(this_executable(), SLOW, 10)).unwrap();
    let values = provider.embed_batch(&inputs());
    assert_eq!(values, vec![Ok(vec![1.0, 0.0]), Ok(vec![0.0, 1.0])]);
    let leftover: Vec<PathBuf> = fs::read_dir(root.path().join(".index/data"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert!(leftover.is_empty());
}
