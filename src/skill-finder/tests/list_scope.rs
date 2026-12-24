use serde_json::{Value, json};
mod agent_support;
use agent_support::Row;
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Output, Stdio},
};

struct Fixture {
    _directory: tempfile::TempDir,
    binary: PathBuf,
    index: PathBuf,
    records: Vec<Row>,
}

impl Fixture {
    fn new(only_nested: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        fs::create_dir(&bin).unwrap();
        let binary = bin.join(if cfg!(windows) {
            "skill-finder.exe"
        } else {
            "skill-finder"
        });
        fs::copy(env!("CARGO_BIN_EXE_skill-finder"), &binary).unwrap();
        let index = dir.path().join("catalogue.sqlite");
        let source = dir.path().join("unavailable-library");
        let records = [
            ("Beta", "Root review", false, vec![0.6, 0.8]),
            ("alpha", "Nested review", true, vec![1.0, 0.0]),
            ("alpha", "Root review", false, vec![0.0, 1.0]),
            (
                "gamma",
                "A description\twith\nnewlines",
                true,
                vec![1.0, 0.0],
            ),
        ]
        .into_iter()
        .enumerate()
        .map(|(id, (name, description, nested, embedding))| Row {
            name,
            description,
            file: source
                .join(format!("record-{id}/{name}/SKILL.md"))
                .to_string_lossy()
                .replace('\\', "/"),
            embedding: agent_support::encoder_vector(&embedding),
            nested: nested || only_nested,
            agent: None,
        })
        .collect::<Vec<_>>();
        agent_support::write(&index, &records);
        fs::write(
            bin.join("skill-finder.toml"),
            format!(
                "[skills]\nroot='{}'\n[index]\npath='{}'\n",
                source.display().to_string().replace('\\', "/"),
                index.display().to_string().replace('\\', "/")
            ),
        )
        .unwrap();
        Self {
            _directory: dir,
            binary,
            index,
            records,
        }
    }

    fn run(&self, args: &[&str], input: &[u8]) -> Output {
        let mut process = Command::new(&self.binary)
            .args(args)
            .env_remove("SKILL_ROOT")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        process.stdin.take().unwrap().write_all(input).unwrap();
        let mut output = process.wait_with_output().unwrap();
        if args.first() == Some(&"list")
            && output.status.code() != Some(2)
            && !args
                .get(1)
                .is_some_and(|s| s.starts_with("--index") || s.starts_with("--help") || *s == "-h")
        {
            let heading = format!(
                "index: unavailable-library\ndescription: (not set)\npath: {}\n",
                self.index.display().to_string().replace('\\', "/")
            );
            output.stdout = output
                .stdout
                .strip_prefix(heading.as_bytes())
                .unwrap()
                .to_vec();
        }
        output
    }

    fn enable_model(&self) {
        agent_support::install_cached_model(&self.binary.parent().unwrap().join("models"));
    }

    fn request(query: &str, top_n: usize) -> Value {
        json!({"query":query,"top_n":top_n})
    }

    fn search(&self, args: &[&str], request: Value) -> Value {
        let output = self.run(args, request.to_string().as_bytes());
        assert!(output.stderr.is_empty());
        assert!(output.stderr.is_empty());
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

fn text(output: &Output) -> String {
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty());
    String::from_utf8(output.stdout.clone()).unwrap()
}

#[test]
fn list_defaults_to_all_names_and_root_filter_is_explicit() {
    // Listing enumerates stored records including duplicate names without reading stdin or sources.
    let fixture = Fixture::new(false);
    let before = fs::read(&fixture.index).unwrap();
    let modified = fs::metadata(&fixture.index).unwrap().modified().unwrap();
    assert_eq!(
        text(&fixture.run(&["list"], &[0xff])),
        "Beta\nalpha\nalpha\ngamma\n"
    );
    assert_eq!(
        text(&fixture.run(&["list", "--all"], b"ignored")),
        "Beta\nalpha\nalpha\ngamma\n"
    );
    assert_eq!(
        text(&fixture.run(&["list", "--root-only"], b"")),
        "Beta\nalpha\n"
    );
    assert_eq!(fs::read(&fixture.index).unwrap(), before);
    assert_eq!(
        fs::metadata(&fixture.index).unwrap().modified().unwrap(),
        modified
    );
    assert!(!fixture.binary.parent().unwrap().join("models").exists());
    assert!(!PathBuf::from(format!("{}.state", fixture.index.display())).exists());
    for suffix in ["-wal", "-shm", "-journal"] {
        assert!(!PathBuf::from(format!("{}{suffix}", fixture.index.display())).exists());
    }
}

#[test]
fn list_rejects_an_index_from_a_different_encoder() {
    // A readable index with a different identity directs the caller to rebuild.
    let fixture = Fixture::new(false);
    let connection = rusqlite::Connection::open(&fixture.index).unwrap();
    connection
        .execute(
            "UPDATE metadata SET value = json_set(value, '$.model', 'another-encoder') WHERE key = 'embedding_parameters'",
            [],
        )
        .unwrap();
    drop(connection);

    let output = fixture.run(&["list"], b"");

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let path = fixture.index.to_string_lossy().replace('\\', "/");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!(
            "Failed: The index at {path} was built by a different skill-finder version or encoder, so it cannot be searched. Rebuild it by running: skill-finder rebuild --index-path \"{path}\"\n"
        )
    );
}

#[test]
fn list_filters_names_with_wildcards_or_regex() {
    // Both filters ignore case and do not match an unrelated record's description.
    let fixture = Fixture::new(false);
    assert_eq!(
        text(&fixture.run(&["list", "[AB]*"], b"")),
        "Beta\nalpha\nalpha\n"
    );
    assert_eq!(
        text(&fixture.run(&["list", "--regex", "^A"], b"")),
        "alpha\nalpha\n"
    );
    assert_eq!(
        text(&fixture.run(&["list", "--root-only", "--regex", "^A"], b"")),
        "alpha\n"
    );
    assert_eq!(text(&fixture.run(&["list", "missing*"], b"")), "");
}

#[test]
fn verbose_listing_has_five_escaped_columns() {
    // Descriptions and file paths appear only in verbose output, one row per stored record.
    let fixture = Fixture::new(false);
    let verbose = text(&fixture.run(&["list", "--all", "--verbose"], b""));
    assert!(verbose.starts_with("skill\tdescription\ttype\tfile\tagent\n"));
    assert_eq!(verbose.lines().count(), 5);
    assert!(verbose.lines().all(|line| line.split('\t').count() == 5));
    assert!(verbose.contains("gamma\tA description with newlines\tnested\t"));
    assert!(verbose.contains(&fixture.records[0].file));
    assert_eq!(
        text(&fixture.run(&["list", "missing*", "--verbose"], b"")),
        "skill\tdescription\ttype\tfile\tagent\n"
    );
}

#[test]
fn invalid_filters_and_scope_conflicts_fail_before_configuration() {
    // Invalid options must fail as arguments without using the deliberately missing config.
    let fixture = Fixture::new(false);
    for args in [
        vec!["list", "--root-only", "--all"],
        vec!["search", "--all", "--root-only"],
        vec!["search", "--verbose"],
        vec!["search", "--regex", "^a"],
        vec!["list", "--regex", "["],
        vec!["list", "["],
        vec!["list", "[AB]*", "--regex", "^A"],
    ] {
        let mut selected = args;
        selected.extend(["--config", "missing-config.toml"]);
        let result = fixture.run(&selected, b"");
        assert_eq!(result.status.code(), Some(2), "{selected:?}: {result:?}");
        assert!(!String::from_utf8_lossy(&result.stdout).contains("cannot be read"));
    }
}

#[test]
#[ignore = "requires an explicit existing model cache"]
fn search_defaults_to_roots_before_top_n_and_literal_priority() {
    // Excluded nested matches cannot consume slots or win literal-name priority.
    let fixture = Fixture::new(false);
    fixture.enable_model();
    let roots = fixture.search(&["search"], Fixture::request("work", 2));
    assert_eq!(roots["results"].as_array().unwrap().len(), 2);
    for result in roots["results"].as_array().unwrap() {
        assert!(
            result["skill_file_location"] == fixture.records[0].file
                || result["skill_file_location"] == fixture.records[2].file
        );
    }
    let literal = fixture.search(&["search"], Fixture::request("alpha", 1));
    assert_eq!(
        literal["results"][0]["skill_file_location"],
        fixture.records[2].file
    );
    let all = fixture.search(&["search", "--all"], Fixture::request("gamma", 1));
    assert_eq!(
        all["results"][0]["skill_file_location"],
        fixture.records[3].file
    );
    let explicit = fixture.search(&["search", "--root-only"], Fixture::request("alpha", 1));
    assert_eq!(literal, explicit);
}

#[test]
#[ignore = "requires an explicit existing model cache"]
fn search_scope_applies_to_batches_and_debug() {
    // The invocation scope survives redirected JSON and applies before each batch limit.
    let fixture = Fixture::new(false);
    fixture.enable_model();
    let mut first = Fixture::request("gamma", 1);
    first["debug"] = json!(true);
    let request = json!([first, Fixture::request("work", 2)]);
    let root = fixture.search(&["search"], request.clone());
    let all = fixture.search(&["search", "--all"], request);
    assert!(root["results"].as_array().unwrap().iter().all(|r| {
        [
            fixture.records[0].file.as_str(),
            fixture.records[2].file.as_str(),
        ]
        .contains(&r["skill_file_location"].as_str().unwrap())
    }));
    assert!(
        all["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["skill_file_location"] == fixture.records[3].file)
    );
    assert!(root.get("queries").is_some());
}

#[test]
#[ignore = "requires an explicit existing model cache"]
fn empty_root_scope_returns_no_results() {
    // A valid index with only nested skills has no candidates in the default scope.
    let fixture = Fixture::new(true);
    fixture.enable_model();
    let valid = fixture.search(&["search"], Fixture::request("work", 2));
    assert_eq!(valid["results"], json!([]));
}

#[test]
fn list_help_does_not_load_missing_configuration() {
    // List help advertises filters while remaining independent of index, config and stdin.
    let fixture = Fixture::new(false);
    let output = text(&fixture.run(
        &["list", "--help", "--config", "missing-config.toml"],
        &[0xff],
    ));
    assert!(output.contains("Usage: skill-finder list"));
    for flag in ["--root-only", "--all", "--verbose", "--regex"] {
        assert!(output.contains(flag));
    }
}

#[test]
fn selected_missing_or_corrupt_index_never_falls_back() {
    // Listing must fail against its exact selected path and never show a different valid index.
    let fixture = Fixture::new(false);
    let selected = fixture.index.with_file_name("selected.sqlite");
    let args = ["list", "--index-path", selected.to_str().unwrap()];
    let missing = fixture.run(&args, b"");
    assert_eq!(missing.status.code(), Some(1));
    assert!(!selected.exists());
    fs::write(&selected, "invalid index").unwrap();
    let corrupt = fixture.run(&args, b"");
    assert_eq!(corrupt.status.code(), Some(1));
    assert_eq!(fs::read_to_string(selected).unwrap(), "invalid index");
}

#[test]
fn regex_help_like_values_remain_patterns() {
    // A supported regex option consumes a help-looking literal as its value.
    let fixture = Fixture::new(false);
    assert_eq!(text(&fixture.run(&["list", "--regex", "--help"], b"")), "");
    assert_eq!(text(&fixture.run(&["list", "--reg", "--help"], b"")), "");
}

#[test]
fn regex_supports_lookahead_and_prefix_exclusions() {
    // The reported lookahead expression works without rewriting it to a negated character class.
    let fixture = Fixture::new(false);
    assert_eq!(
        text(&fixture.run(&["list", "--rege", "^(?![aAlL]).*"], b"")),
        "Beta\ngamma\n"
    );
    assert_eq!(
        text(&fixture.run(&["list", "--root-only", "--regex", "^(?!al).*"], b"")),
        "Beta\n"
    );
    assert_eq!(
        text(&fixture.run(&["list", "--regex", "^(?=AL).*"], b"")),
        "alpha\nalpha\n"
    );
}

#[test]
fn regex_supports_lookbehind_and_backreferences() {
    // Extended matching preserves existing defaults and can still be combined with verbose output.
    let fixture = Fixture::new(false);
    assert_eq!(
        text(&fixture.run(&["list", "--regex", "(?<=a)l"], b"")),
        "alpha\nalpha\n"
    );
    assert_eq!(
        text(&fixture.run(&["list", "--regex", r"^(a)lph\1$"], b"")),
        "alpha\nalpha\n"
    );
    let verbose = text(&fixture.run(&["list", "--regex", "^(?!al).*", "--verbose"], b""));
    assert_eq!(verbose.lines().count(), 3);
}
