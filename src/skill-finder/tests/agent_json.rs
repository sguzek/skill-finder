mod agent_support;
use agent_support::Row;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
};

struct Fixture {
    _dir: tempfile::TempDir,
    binary: std::path::PathBuf,
}

impl Fixture {
    fn new(with_model: bool) -> Self {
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
        if with_model {
            agent_support::install_cached_model(dir.path());
        }
        agent_support::write(
            &index,
            &[
                Row::global("review", agent_support::granite_vector(&[1.0, 0.0])),
                Row::agent(
                    "review",
                    "claude",
                    agent_support::granite_vector(&[0.0, 1.0]),
                ),
                Row::agent(
                    "only-codex",
                    "codex",
                    agent_support::granite_vector(&[1.0, 0.0]),
                ),
            ],
        );
        fs::write(
            bin.join("skill-finder.toml"),
            format!(
                "[skills]\nroot='{}'\n[index]\npath='{}'\n",
                dir.path().display().to_string().replace('\\', "/"),
                index.display().to_string().replace('\\', "/")
            ),
        )
        .unwrap();
        Self { _dir: dir, binary }
    }

    fn search(&self, request: Value) -> Value {
        let mut process = Command::new(&self.binary)
            .env("SKILL_FINDER_LANG", "en")
            .arg("search")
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
            .write_all(request.to_string().as_bytes())
            .unwrap();
        let output = process.wait_with_output().unwrap();
        assert!(output.stderr.is_empty());
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

fn request(extra: Value) -> Value {
    let mut base = json!({
        "query":"work","top_n":10
    });
    base.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    base
}

fn files(response: &Value) -> Vec<String> {
    response["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["file"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
#[ignore = "requires an explicit existing Granite cache"]
fn a_json_request_without_agent_returns_only_global_records() {
    let found = files(&Fixture::new(true).search(request(json!({}))));
    assert_eq!(found, ["D:/skills/global/review/SKILL.md"]);
}

#[test]
#[ignore = "requires an explicit existing Granite cache"]
fn a_json_request_agent_selects_that_agents_records_and_marks_them() {
    let response = Fixture::new(true).search(request(json!({"agent":"claude"})));
    assert_eq!(files(&response), ["D:/skills/.claude/review/SKILL.md"]);
    assert_eq!(response["results"][0]["agent"], "claude");
}

#[test]
#[ignore = "requires an explicit existing Granite cache"]
fn each_batch_entry_uses_its_own_agent() {
    let response = Fixture::new(true).search(json!([
        request(json!({"agent":"codex"})),
        request(json!({}))
    ]));
    let found = files(&response);
    assert!(found.contains(&"D:/skills/.codex/only-codex/SKILL.md".to_owned()));
    assert!(found.contains(&"D:/skills/global/review/SKILL.md".to_owned()));
    assert!(!found.iter().any(|f| f.contains(".claude")));
}

#[test]
fn a_malformed_agent_name_returns_the_unknown_agent_error() {
    let response = Fixture::new(false).search(request(json!({"agent":"Bad Name"})));
    let error = response["error"].as_str().unwrap();
    assert!(
        error.contains("The agent \"Bad Name\" is not supported"),
        "{error}"
    );
    assert!(error.contains("claude, codex"), "{error}");
}
