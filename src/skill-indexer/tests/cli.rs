use std::{
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Output},
    thread,
};

use tempfile::TempDir;

struct Fixture {
    _temp: TempDir,
    binary: PathBuf,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("temporary test folder should be created");
        let bin = temp.path().join("bin");
        fs::create_dir_all(&bin).expect("isolated binary folder should be created");
        let source = PathBuf::from(env!("CARGO_BIN_EXE_skill-indexer"));
        let binary = bin.join(source.file_name().expect("Cargo binary has a filename"));
        fs::copy(source, &binary).expect("test binary should be copied beside isolated config");
        let root = temp.path().join("skills");
        fs::create_dir_all(&root).expect("skills root should be created");
        Self {
            _temp: temp,
            binary,
            root,
        }
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(&self.binary)
            .args(args)
            .env("SKILLS_ROOT", &self.root)
            .output()
            .expect("indexer process should start")
    }

    fn skill(&self, name: &str, contents: &str) -> PathBuf {
        let folder = self.root.join(name);
        fs::create_dir_all(&folder).expect("skill folder should be created");
        let file = folder.join("SKILL.md");
        fs::write(&file, contents).expect("skill source should be written");
        file
    }

    fn configure_api(&self, endpoint: &str) {
        let config = format!(
            "[skills]\nroot = \"\"\n\n[embedding]\nprovider = \"api\"\nmodel = \"fixture-model\"\napi_url = \"{endpoint}\"\napi_key_env = \"SKILL_TEST_API_KEY\"\n"
        );
        fs::write(
            self.binary.parent().unwrap().join("skill-indexer.toml"),
            config,
        )
        .expect("isolated API configuration should be written beside the binary");
    }

    fn run_with_api_key(&self, args: &[&str]) -> Output {
        Command::new(&self.binary)
            .args(args)
            .env("SKILLS_ROOT", &self.root)
            .env("SKILL_TEST_API_KEY", "fixture-secret")
            .output()
            .expect("indexer process should start")
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn summary_retries_and_reuse() {
    // Summary separates batch retries from failed skills and excludes reused records from timing.
    let fixture = Fixture::new();
    for name in ["one", "two"] {
        fixture.skill(
            name,
            &format!("---\nname: {name}\ndescription: test skill\n---\nBody.\n"),
        );
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    fixture.configure_api(&format!("http://{}/embed", listener.local_addr().unwrap()));
    let server = thread::spawn(move || {
        for attempt in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            read_request(&mut stream);
            if attempt == 0 {
                write!(stream,"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            } else {
                let body = r#"{"data":[{"embedding":[1.0,0.0]},{"embedding":[0.0,1.0]}]}"#;
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                )
                .unwrap();
            }
        }
    });
    let first = fixture.run_with_api_key(&["rebuild", "--summary"]);
    assert!(first.status.success(), "{}", stdout(&first));
    server.join().unwrap();
    let text = stdout(&first);
    for expected in [
        "Mode: api / fixture-model",
        "Vector length: 2",
        "Attempted skills: 2",
        "Reused skills: 0",
        "API failed skills: 0",
        "API retried skills: 2",
        "API retry requests: 1",
        "min=",
        "max=",
        "average=",
    ] {
        assert!(text.contains(expected), "missing {expected}: {text}");
    }
    assert!(!text.contains("fixture-secret"));
    let second = fixture.run_with_api_key(&["rebuild", "--sum"]);
    assert!(second.status.success(), "{}", stdout(&second));
    let text = stdout(&second);
    for expected in [
        "Vector length: 2",
        "Attempted skills: 0",
        "Reused skills: 2",
        "n/a (no skills embedded)",
        "API retry requests: 0",
    ] {
        assert!(text.contains(expected), "{text}");
    }
    let normal = fixture.run_with_api_key(&["rebuild"]);
    assert!(normal.status.success());
    assert!(!stdout(&normal).contains("Summary:"));
}

#[test]
fn unique_option_prefixes() {
    // Abbreviations resolve across known long options; ambiguity never silently selects a flag.
    let fixture = Fixture::new();
    assert!(fixture.run(&["--he"]).status.success());
    assert!(
        fixture
            .run(&["status", "--skills-r", fixture.root.to_str().unwrap()])
            .status
            .success()
    );
    assert!(
        fixture
            .run(&[
                "validate",
                "--discovery-d",
                "1",
                "--exclude-p",
                "ignored/**"
            ])
            .status
            .success()
    );
    let ambiguous = fixture.run(&["rebuild", "--s"]);
    assert_eq!(ambiguous.status.code(), Some(2));
    assert!(stdout(&ambiguous).contains("ambiguous"));
    assert!(stdout(&ambiguous).contains("--skills-root"));
    assert!(stdout(&ambiguous).contains("--summary"));
    for command in ["status", "validate"] {
        let invalid = fixture.run(&[command, "--summary"]);
        assert_eq!(invalid.status.code(), Some(2));
    }
    fs::write(
        fixture.binary.parent().unwrap().join("skill-indexer.toml"),
        "[malformed",
    )
    .unwrap();
    let ambiguous = fixture.run(&["rebuild", "--s"]);
    assert_eq!(ambiguous.status.code(), Some(2));
    assert!(stdout(&ambiguous).contains("ambiguous"));
    assert!(!stdout(&ambiguous).contains("configuration file"));
    let unknown = fixture.run(&["rebuild", "--summaries"]);
    assert_eq!(unknown.status.code(), Some(2));
    assert!(stdout(&unknown).contains("Unknown option"));
    let command = fixture.run(&["reb", "--sum"]);
    assert_eq!(command.status.code(), Some(2));
    assert!(stdout(&command).contains("Unknown command"));
}

#[test]
fn help_respects_option_positions() {
    // A value spelling --help must not become a help flag or bypass a missing-value error.
    let fixture = Fixture::new();
    let output = fixture.run(&["validate", "--exclude-p", "--help"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stdout(&output).contains("requires a value"));
    for args in [["rebuild", "--s", "--help"], ["rebuild", "--help", "--s"]] {
        let output = fixture.run(&args);
        assert_eq!(output.status.code(), Some(2));
        assert!(stdout(&output).contains("ambiguous"));
    }
}

#[test]
fn failed_batch_summary() {
    // Exhausted retries count each affected skill once and preserve the previous complete index.
    let fixture = Fixture::new();
    fixture.skill(
        "one",
        "---\nname: one\ndescription: test skill\n---\nBody.\n",
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    fixture.configure_api(&format!("http://{}/embed", listener.local_addr().unwrap()));
    let server = thread::spawn(move || {
        for attempt in 0..5 {
            let (mut stream, _) = listener.accept().unwrap();
            read_request(&mut stream);
            if attempt == 0 {
                let body = r#"{"data":[{"embedding":[1.0,0.0]}]}"#;
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                )
                .unwrap();
            } else {
                write!(stream,"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            }
        }
    });
    assert!(fixture.run_with_api_key(&["rebuild"]).status.success());
    let before = published_files(&fixture.root);
    for name in ["two", "three"] {
        fixture.skill(
            name,
            &format!("---\nname: {name}\ndescription: new skill\n---\nChanged.\n"),
        );
    }
    let failed = fixture.run_with_api_key(&["rebuild", "--summary"]);
    assert_eq!(failed.status.code(), Some(1));
    server.join().unwrap();
    let text = stdout(&failed);
    for expected in [
        "Failed:",
        "Summary:",
        "Vector length: 2",
        "Attempted skills: 2",
        "Reused skills: 1",
        "API failed skills: 2",
        "API retried skills: 2",
        "API retry requests: 3",
    ] {
        assert!(text.contains(expected), "missing {expected}: {text}");
    }
    assert!(!text.contains("fixture-secret"));
    for (path, bytes) in before {
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}

fn read_request(stream: &mut TcpStream) {
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    let mut request = Vec::new();
    let mut chunk = [0_u8; 4096];
    loop {
        let count = stream.read(&mut chunk).unwrap();
        assert_ne!(
            count, 0,
            "mock API request ended before its body was complete"
        );
        request.extend_from_slice(&chunk[..count]);
        let header_end = request.windows(4).position(|window| window == b"\r\n\r\n");
        if let Some(header_end) = header_end {
            let headers = String::from_utf8_lossy(&request[..header_end]);
            let content_length = headers
                .lines()
                .find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .and_then(|value| value.trim().parse::<usize>().ok())
                })
                .unwrap_or(0);
            if request.len() >= header_end + 4 + content_length {
                break;
            }
        }
    }
}

fn published_files(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let data = root.join(".index/data");
    ["index.json"]
        .into_iter()
        .map(|name| {
            let path = data.join(name);
            let bytes = fs::read(&path).expect("published fixture file should be readable");
            (path, bytes)
        })
        .collect()
}

#[test]
fn help_does_not_require_configuration_or_provider_initialization() {
    // Help remains available before a skills root or provider is configured.
    let fixture = Fixture::new();
    let output = Command::new(&fixture.binary)
        .arg("--help")
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = stdout(&output);
    assert!(text.contains("0 means unlimited"));
    assert!(text.contains("skill-indexer --model '?' [--skills-root PATH]"));
    assert!(!text.contains("Failed:"));
}

#[test]
fn rebuild_reports_early_filesystem_failure_once_on_stdout() {
    // Lock-directory failures must have an actionable message even before lifecycle logging starts.
    let fixture = Fixture::new();
    fs::write(
        fixture.root.join(".index"),
        "a file blocks the index directory",
    )
    .unwrap();
    let output = fixture.run(&["rebuild"]);
    assert!(!output.status.success());
    assert_eq!(stdout(&output).matches("Failed:").count(), 1);
    assert!(stdout(&output).contains(".index"));
    assert!(stdout(&output).contains("Check"));
    assert!(output.stderr.is_empty());
}

#[test]
fn removed_all_flag_is_rejected_with_helpful_output() {
    // The obsolete --all flag fails clearly and points to supported syntax.
    let fixture = Fixture::new();
    let output = fixture.run(&["rebuild", "--all"]);
    assert!(!output.status.success());
    assert!(stdout(&output).contains("--all flag is not supported"));
    assert!(stdout(&output).contains("skill-indexer rebuild"));
}

#[test]
fn validate_reports_valid_and_broken_skills_without_changing_publication() {
    // Validation reports candidates while preserving both published files byte-for-byte.
    let fixture = Fixture::new();
    fixture.skill(
        "valid",
        "---\nname: valid\ndescription: a valid test skill\n---\nBody.\n",
    );
    fixture.skill("broken", "not frontmatter\n");
    let data = fixture.root.join(".index/data");
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join("index.json"), b"sentinel index").unwrap();
    let before = published_files(&fixture.root);

    let output = fixture.run(&["validate"]);

    assert!(!output.status.success());
    let text = stdout(&output);
    assert!(text.contains("VALID valid/SKILL.md"));
    assert!(text.contains("BROKEN broken/SKILL.md:"));
    assert!(text.contains("Summary:"));
    assert_eq!(published_files(&fixture.root), before);
}

#[test]
fn status_without_index_does_not_initialize_embedding_provider() {
    // Status reports a missing snapshot without creating the data directory or model cache.
    let fixture = Fixture::new();
    let output = fixture.run(&["status"]);
    assert!(output.status.success());
    assert!(stdout(&output).contains("status: no index found at"));
    assert!(!fixture.root.join(".index/data").exists());
    assert!(!fixture.root.join(".index/models").exists());
}

#[test]
fn status_skills_root_flag_overrides_the_environment_root() {
    // The explicit command-line root wins over SKILLS_ROOT for status.
    let fixture = Fixture::new();
    let selected = fixture._temp.path().join("selected-skills");
    fs::create_dir_all(&selected).unwrap();
    let output = Command::new(&fixture.binary)
        .args(["status", "--skills-root"])
        .arg(&selected)
        .env("SKILLS_ROOT", &fixture.root)
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(stdout(&output).contains(&selected.join(".index/data").display().to_string()));
}

#[test]
fn status_reports_incompatible_schema_with_rebuild_action() {
    // An incompatible snapshot gives a direct rebuild instruction before parsing its records.
    let fixture = Fixture::new();
    let data = fixture.root.join(".index/data");
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join("index.json"), br#"{"schema_version":99}"#).unwrap();
    let output = fixture.run(&["status"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stdout(&output).contains("uses schema version 99"));
    assert!(stdout(&output).contains("Run: skill-indexer rebuild"));
}

#[test]
fn debug_output_is_gated_by_the_debug_environment_variable() {
    // Debug diagnostics appear only when explicitly enabled.
    let fixture = Fixture::new();
    let normal = fixture.run(&["status"]);
    let debug = Command::new(&fixture.binary)
        .args(["status"])
        .env("SKILLS_ROOT", &fixture.root)
        .env("SKILL_INDEXER_DEBUG", "1")
        .output()
        .unwrap();
    assert!(!stdout(&normal).contains("Debug:"));
    assert!(stdout(&debug).contains("Debug:"));
}

#[test]
fn api_rebuild_embeds_new_skills_and_incremental_rebuild_reuses_vectors() {
    // A local mock receives the first embedding request; unchanged sources then rebuild without another request.
    let fixture = Fixture::new();
    fixture.skill(
        "sample",
        "---\nname: sample\ndescription: one mock skill\n---\nBody.\n",
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/embeddings", listener.local_addr().unwrap());
    fixture.configure_api(&endpoint);
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        read_request(&mut stream);
        let body = r#"{"data":[{"embedding":[0.25,0.75]}]}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        )
        .unwrap();
    });

    let first = fixture.run_with_api_key(&["rebuild"]);
    assert!(first.status.success(), "{}", stdout(&first));
    assert!(stdout(&first).contains("Embedding: 1/1 skills"));
    assert_eq!(
        stdout(&first)
            .lines()
            .filter(|line| line.starts_with("Discovery:")
                || line.starts_with("Embedding:")
                || line.starts_with("Done:"))
            .count(),
        3
    );
    assert!(!stdout(&first).contains("Debug:"));
    server.join().unwrap();

    let second = fixture.run_with_api_key(&["rebuild"]);
    assert!(second.status.success(), "{}", stdout(&second));
    assert!(stdout(&second).contains("Done: 1 indexed"));
    assert_eq!(
        stdout(&second)
            .lines()
            .filter(|line| line.starts_with("Discovery:")
                || line.starts_with("Embedding:")
                || line.starts_with("Done:"))
            .count(),
        3
    );
}

#[test]
fn model_listing_overrides_api_validation() {
    // Listing never needs provider credentials, an index, or model initialization.
    let fixture = Fixture::new();
    fixture.configure_api("");
    let output = fixture.run(&["rebuild", "--mod", "?"]);
    assert!(output.status.success(), "{}", stdout(&output));
    assert!(stdout(&output).contains("No downloaded models"));
    assert!(!fixture.root.join(".index").exists());
}

#[test]
fn managed_listing_shows_artifact_size() {
    // Count ONNX and distinct declared weights, excluding companions and unrelated cached copies.
    let fixture = Fixture::new();
    fixture.configure_api("");
    let folder = fixture.root.join(".index/models").join("managed");
    write_model_file(&folder, "model.onnx", &vec![1; 2_000_000]);
    write_model_file(&folder, "weights.data", &vec![2; 500_000]);
    write_model_file(&folder, "blobs/duplicate", &vec![1; 2_000_000]);
    write_model_companions(&folder);
    fs::write(
        folder.join("model-bundle.json"),
        serde_json::json!({
            "identity": "fixture-encoder", "model_file": "model.onnx",
            "pooling": "mean", "quantization": "none",
            "additional_files": ["weights.data", "weights.data", "model.onnx"]
        })
        .to_string(),
    )
    .unwrap();
    let expected = format!(
        "model location: {}\nfixture-encoder:\n  size: 2.50 MB\n  number of parameters: unknown\n  precision: unknown\n  output dimensions: unknown\n  maximum tokens: unknown\n  pooling: mean\n",
        std::path::absolute(fixture.root.join(".index/models"))
            .unwrap()
            .display()
    );
    for args in [
        vec!["--model", "?"],
        vec!["--mod", "?"],
        vec!["rebuild", "--model", "?"],
    ] {
        let output = Command::new(&fixture.binary)
            .args(args)
            .env("SKILLS_ROOT", &fixture.root)
            .env("ORT_DYLIB_PATH", fixture.root.join("missing-runtime.dll"))
            .env_remove("SKILL_TEST_API_KEY")
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", stdout(&output));
        assert_eq!(stdout(&output).replace("\r\n", "\n"), expected);
        assert!(!fixture.root.join(".index/data").exists());
    }
}

#[test]
fn registry_listing_shows_artifact_size() {
    // Legacy snapshots count the selected encoder and its weights, excluding duplicate blob copies.
    let fixture = Fixture::new();
    let info = fastembed::TextEmbedding::list_supported_models()
        .into_iter()
        .find(|info| !info.additional_files.is_empty())
        .unwrap();
    let folder = fixture
        .root
        .join(".index/models")
        .join(format!("{:?}", info.model));
    let repository = folder.join(format!("models--{}", info.model_code.replace('/', "--")));
    let snapshot = repository.join("snapshots/fixture");
    write_model_file(&repository, "refs/main", b"fixture");
    write_model_file(&snapshot, &info.model_file, &vec![1; 2_000_000]);
    for name in &info.additional_files {
        write_model_file(&snapshot, name, &vec![2; 500_000]);
    }
    write_model_companions(&snapshot);
    write_model_file(&repository, "blobs/duplicate", &vec![1; 2_000_000]);
    let output = fixture.run(&["--model", "?"]);
    assert!(output.status.success(), "{}", stdout(&output));
    let size = (2_000_000 + 500_000 * info.additional_files.len()) as f64 / 1_000_000.0;
    let pooling = match fastembed::TextEmbedding::get_default_pooling_method(&info.model) {
        Some(fastembed::Pooling::Cls) => "cls",
        Some(fastembed::Pooling::Mean) => "mean",
        _ => "unknown",
    };
    assert_eq!(
        stdout(&output),
        format!(
            "model location: {}\n{}:\n  size: {size:.2} MB\n  number of parameters: unknown\n  precision: unknown\n  output dimensions: {}\n  maximum tokens: unknown\n  pooling: {pooling}\n",
            std::path::absolute(fixture.root.join(".index/models"))
                .unwrap()
                .display(),
            info.model_code,
            info.dim
        )
    );
}

#[test]
fn listing_prints_location_once() {
    // Multiple model blocks share one absolute location and retain all six labeled fields.
    let fixture = Fixture::new();
    fixture.configure_api("");
    for name in ["zeta", "alpha"] {
        let folder = fixture.root.join(".index/models").join(name);
        write_model_file(&folder, "model.onnx", b"unsupported metadata");
        write_model_companions(&folder);
        fs::write(folder.join("model-bundle.json"), serde_json::json!({
            "identity": name, "model_file": "model.onnx", "pooling": "cls", "quantization": "none"
        }).to_string()).unwrap();
    }
    let output = fixture.run(&["--model", "?"]);
    assert!(output.status.success());
    let text = stdout(&output);
    assert!(text.lines().next().unwrap().starts_with("model location: "));
    assert_eq!(text.matches("model location:").count(), 1);
    assert_eq!(
        text.matches(&fixture.root.to_string_lossy().to_string())
            .count(),
        1
    );
    assert!(text.find("alpha:").unwrap() < text.find("zeta:").unwrap());
    for key in [
        "size",
        "number of parameters",
        "precision",
        "output dimensions",
        "maximum tokens",
        "pooling",
    ] {
        assert_eq!(text.matches(&format!("  {key}: ")).count(), 2);
    }
}

fn write_model_file(folder: &Path, name: &str, bytes: &[u8]) {
    let path = folder.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn write_model_companions(folder: &Path) {
    let json = format!("{{}}{}", " ".repeat(300_000));
    for name in [
        "tokenizer.json",
        "config.json",
        "special_tokens_map.json",
        "tokenizer_config.json",
    ] {
        write_model_file(folder, name, json.as_bytes());
    }
}

#[test]
fn standalone_model_listing() {
    // Standalone selectors list offline without credentials, runtime loading, or index writes.
    let fixture = Fixture::new();
    fixture.configure_api("");
    for option in ["--model", "--mod"] {
        let output = Command::new(&fixture.binary)
            .args([option, "?"])
            .env("SKILLS_ROOT", &fixture.root)
            .env_remove("SKILL_TEST_API_KEY")
            .env("ORT_DYLIB_PATH", fixture.root.join("missing-runtime.dll"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", stdout(&output));
        assert!(stdout(&output).contains("No downloaded models"));
        assert!(!stdout(&output).contains("using:"));
        assert!(!fixture.root.join(".index").exists());
    }
}

#[test]
fn standalone_listing_root_order() {
    // Root overrides work on either side of the selector and take precedence over the environment.
    let fixture = Fixture::new();
    let selected = fixture._temp.path().join("selected-skills");
    fs::create_dir_all(&selected).unwrap();
    let selected = selected.to_str().unwrap();
    for args in [
        vec!["--skills-root", selected, "--model", "?"],
        vec!["--mod", "?", "--skills-r", selected],
    ] {
        let output = fixture.run(&args);
        assert!(output.status.success(), "{}", stdout(&output));
        assert!(stdout(&output).contains(selected));
        assert!(!Path::new(selected).join(".index").exists());
    }
}

#[test]
fn standalone_selection_needs_rebuild() {
    // An arbitrary standalone selector fails before configuration loading or model acquisition.
    let fixture = Fixture::new();
    fs::write(
        fixture.binary.parent().unwrap().join("skill-indexer.toml"),
        "[malformed",
    )
    .unwrap();
    let output = fixture.run(&["--model", "BAAI/bge-small-en-v1.5"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stdout(&output).contains("skill-indexer rebuild --model"));
    assert!(!stdout(&output).contains("configuration file"));
    assert!(!fixture.root.join(".index").exists());
}

#[test]
fn standalone_listing_skips_writer_lock() {
    // Inspection remains available while an index writer holds the publication lock.
    use skill_indexer::publication::IndexLock;
    use std::time::Duration;
    let fixture = Fixture::new();
    let _lock =
        IndexLock::acquire(&fixture.root.join(".index/data"), Duration::from_secs(1)).unwrap();
    let output = fixture.run(&["--model", "?"]);
    assert!(output.status.success(), "{}", stdout(&output));
    assert!(stdout(&output).contains("No downloaded models"));
    assert!(!fixture.root.join(".index/models").exists());
}

#[test]
fn explicit_model_requires_force_before_acquisition() {
    // A new index cannot establish encoder compatibility and must not acquire artifacts.
    let fixture = Fixture::new();
    let output = fixture.run(&["rebuild", "--model", "BAAI/bge-small-en-v1.5"]);
    let text = stdout(&output);
    assert_eq!(text.lines().next(), Some("using: BAAI/bge-small-en-v1.5"));
    assert!(text.contains("--rebuild"), "{text}");
    assert!(!output.status.success());
    assert!(!fixture.root.join(".index/models").exists());
}

#[test]
fn missing_model_path_fails_locally() {
    // An explicit filename must never fall through to Hugging Face lookup.
    let fixture = Fixture::new();
    let output = fixture.run(&["rebuild", "--model", "./missing.onnx", "--rebuild"]);
    let text = stdout(&output);
    assert!(text.contains("missing.onnx"));
    assert!(text.contains("Cannot read model file"), "{text}");
    assert!(!text.contains("Hugging Face"));
}

#[test]
fn debug_rebuild_still_starts_with_model() {
    // Debug diagnostics must not precede the stable model announcement.
    let fixture = Fixture::new();
    let output = Command::new(&fixture.binary)
        .args(["rebuild", "--model", "BAAI/bge-small-en-v1.5"])
        .env("SKILLS_ROOT", &fixture.root)
        .env("SKILL_INDEXER_DEBUG", "1")
        .output()
        .unwrap();
    assert_eq!(
        stdout(&output).lines().next(),
        Some("using: BAAI/bge-small-en-v1.5")
    );
    let output = Command::new(&fixture.binary)
        .args(["rebuild"])
        .env("SKILLS_ROOT", &fixture.root)
        .env("SKILL_INDEXER_DEBUG", "1")
        .output()
        .unwrap();
    assert_eq!(
        stdout(&output).lines().next(),
        Some("using: BAAI/bge-small-en-v1.5")
    );
}

#[test]
fn non_rebuild_commands_reject_model() {
    // Resolving a unique prefix cannot make selection valid for a read-only command.
    let fixture = Fixture::new();
    for command in ["status", "validate"] {
        let output = fixture.run(&[command, "--mod", "?"]);
        assert_eq!(output.status.code(), Some(2));
    }
}

#[test]
fn explicit_selection_waits_for_writer_lock() {
    // Selection waits before touching models; read-only listing remains available to a lock owner.
    use skill_indexer::publication::IndexLock;
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;
    use std::time::Duration;
    let fixture = Fixture::new();
    let lock =
        IndexLock::acquire(&fixture.root.join(".index/data"), Duration::from_secs(1)).unwrap();
    let mut child = Command::new(&fixture.binary)
        .args(["rebuild", "--model", "./missing.onnx", "--rebuild"])
        .env("SKILLS_ROOT", &fixture.root)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut first = String::new();
    output.read_line(&mut first).unwrap();
    assert_eq!(first.trim_end(), "using: ./missing.onnx");
    thread::sleep(Duration::from_millis(150));
    let waiting = child.try_wait().unwrap().is_none();
    let listing = fixture.run(&["rebuild", "--model", "?"]);
    drop(lock);
    let mut remainder = String::new();
    output.read_to_string(&mut remainder).unwrap();
    let status = child.wait().unwrap();
    assert!(
        waiting,
        "selection ran before the publication lock was available: {remainder}"
    );
    assert!(listing.status.success(), "{}", stdout(&listing));
    assert!(!status.success());
    assert!(remainder.contains("Cannot read model file"), "{remainder}");
}

#[test]
fn legacy_model_names_are_human_readable() {
    // Read-only listing and the rebuild announcement recover legacy source aliases offline.
    let fixture = Fixture::new();
    let identity = "hf-BAAI_bge-base-en-v1.5-oldrevision";
    let folder = fixture.root.join(".index/models").join(identity);
    write_model_file(&folder, "model.onnx", &[1, 2, 3]);
    write_model_companions(&folder);
    fs::write(
        folder.join("model-bundle.json"),
        serde_json::json!({
            "identity":identity, "aliases":["bge-base-en-v1.5", "BAAI/bge-base-en-v1.5"],
            "model_file":"model.onnx", "pooling":"cls", "quantization":"none"
        })
        .to_string(),
    )
    .unwrap();
    let output = fixture.run(&["--model", "?"]);
    assert!(output.status.success());
    let text = stdout(&output);
    assert!(text.contains("\nBAAI/bge-base-en-v1.5:\n"), "{text}");
    assert!(!text.contains(identity));
    let output = fixture.run(&["rebuild", "--model", identity]);
    assert_eq!(
        stdout(&output).lines().next(),
        Some("using: BAAI/bge-base-en-v1.5")
    );
}

#[test]
fn output_files_are_independent() {
    // Two names in one folder publish self-contained snapshots without overwriting each other.
    let fixture = Fixture::new();
    fixture.skill(
        "one",
        "---\nname: one\ndescription: Test skill\n---\nBody\n",
    );
    let first = fixture._temp.path().join("a.json");
    let second = fixture._temp.path().join("b.json");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    fixture.configure_api(&format!("http://{}/embed", listener.local_addr().unwrap()));
    let server = thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            read_request(&mut stream);
            let body = r#"{"data":[{"embedding":[1.0,0.0]}]}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        }
    });
    let output = fixture.run_with_api_key(&["rebuild", "--out", first.to_str().unwrap()]);
    assert!(output.status.success(), "{}", stdout(&output));
    let before = fs::read(&first).unwrap();
    let output = fixture.run_with_api_key(&["rebuild", "--output", second.to_str().unwrap()]);
    assert!(output.status.success(), "{}", stdout(&output));
    server.join().unwrap();
    assert_eq!(fs::read(&first).unwrap(), before);
    for file in [&first, &second] {
        let value: serde_json::Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        assert_eq!(value["schema_version"], 3);
        assert_eq!(value["skills"].as_array().unwrap().len(), 1);
        assert!(value.get("skills_md5").is_none());
        let status = fixture.run(&["status", "--output", file.to_str().unwrap()]);
        assert!(status.status.success(), "{}", stdout(&status));
        assert!(stdout(&status).contains("skills: 1"));
    }
    assert!(!fixture.root.join(".index/data/index.json").exists());
    assert!(!fixture._temp.path().join("manifest.json").exists());
}

#[test]
fn selection_locks_selected_file_and_cache() {
    // Independent output roots still serialize cache acquisition; listing remains read-only.
    use skill_indexer::publication::{IndexLock, state_dir};
    use std::{
        io::{BufRead, BufReader},
        process::Stdio,
        time::Duration,
    };
    let fixture = Fixture::new();
    let output_file = fixture._temp.path().join("output.json");
    for lock_dir in [
        state_dir(&output_file),
        fixture.root.join(".index/model-cache"),
    ] {
        let lock = IndexLock::acquire(&lock_dir, Duration::from_secs(1)).unwrap();
        let mut child = Command::new(&fixture.binary)
            .args([
                "rebuild",
                "--model",
                "./missing.onnx",
                "--rebuild",
                "--output",
            ])
            .arg(&output_file)
            .env("SKILLS_ROOT", &fixture.root)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line.trim_end(), "using: ./missing.onnx");
        thread::sleep(Duration::from_millis(150));
        let waiting = child.try_wait().unwrap().is_none();
        let listing = fixture.run(&["--model", "?"]);
        drop(lock);
        let mut rest = String::new();
        reader.read_to_string(&mut rest).unwrap();
        let status = child.wait().unwrap();
        assert!(waiting, "selection bypassed {}: {rest}", lock_dir.display());
        assert!(listing.status.success(), "{}", stdout(&listing));
        assert!(!status.success());
        assert!(rest.contains("Cannot read model file"), "{rest}");
        assert!(!fixture.root.join(".index/data").exists());
        assert!(!fixture.root.join(".index/models").exists());
    }
}

#[test]
fn relative_output_uses_process_directory() {
    // Output selection is independent of skills.root and binary location.
    let fixture = Fixture::new();
    let output = Command::new(&fixture.binary)
        .args(["validate", "--out", "relative.json"])
        .current_dir(fixture._temp.path())
        .env("SKILLS_ROOT", &fixture.root)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", stdout(&output));
    assert!(fixture._temp.path().join("relative.json.state").is_dir());
    assert!(!fixture.root.join("relative.json.state").exists());
    assert!(!fixture.root.join(".index").exists());
}

#[test]
fn default_status_recovers_legacy_journal() {
    // Default migration retains pair recovery, while explicit outputs never touch legacy state.
    let fixture = Fixture::new();
    let data = fixture.root.join(".index/data");
    fs::create_dir_all(&data).unwrap();
    let file = fixture
        .root
        .join("one/SKILL.md")
        .to_string_lossy()
        .replace('\\', "/");
    let skills = serde_json::json!([{"name":"one","description":"One skill","file":file,"embedding_text":"one skill","embedding":[1.0],"nested":false,"duplicate":false}]);
    let bytes = serde_json::to_vec(&skills).unwrap();
    let metadata = serde_json::json!({"schema_version":2,"embedding_parameters":{"provider":"local","model":"fixture","preprocessing_version":1},"built_at":"2026-11-12T00:00:00Z","skill_count":1,"skills_md5":format!("{:x}",md5::compute(&bytes)),"file_md5":{(file):"00000000000000000000000000000000"}});
    for name in ["manifest.json", ".manifest.json.backup"] {
        fs::write(data.join(name), metadata.to_string()).unwrap();
    }
    fs::write(data.join(".skills.json.backup"), &bytes).unwrap();
    fs::write(data.join("skills.json"), b"interrupted publication").unwrap();
    fs::write(data.join(".publication-journal"), b"1\n1\n").unwrap();
    let selected = fixture._temp.path().join("missing.json");
    assert!(
        fixture
            .run(&["status", "--output", selected.to_str().unwrap()])
            .status
            .success()
    );
    assert!(data.join(".publication-journal").exists());
    let output = fixture.run(&["status"]);
    assert!(output.status.success(), "{}", stdout(&output));
    assert!(stdout(&output).contains("skills: 1"));
    assert!(!data.join(".publication-journal").exists());
    assert_eq!(fs::read(data.join("skills.json")).unwrap(), bytes);
}
