use serde_json::{Value, json};
use skill_finder::{
    app::{self, Input},
    config::Config,
    session,
};
use std::{fs, path::Path};

fn fixture(root: &Path) -> Value {
    let identity = json!({"provider":"cli","model":"encoder-revision-1","preprocessing_version":2,"query_prefix":"query: ","query_parameters":{"task":"retrieval.query"},"dimensions":2});
    let data = root.join(".index/data");
    fs::create_dir_all(&data).unwrap();
    let file = root
        .join("code-review/SKILL.md")
        .to_string_lossy()
        .replace('\\', "/");
    let rows = json!([{"name":"code-review","description":"Review source changes","file":file,"embedding_text":"stored skill input","embedding":[1.0,0.0],"nested":false,"duplicate":false}]);
    let bytes = serde_json::to_vec(&rows).unwrap();
    fs::write(data.join("skills.json"), &bytes).unwrap();
    let manifest = json!({"schema_version":2,"built_at":"2026-11-12T00:00:00Z","skill_count":1,"skills_md5":format!("{:x}",md5::compute(bytes)),"file_md5":{(file):"00000000000000000000000000000000"},"embedding_parameters":identity});
    fs::write(data.join("manifest.json"), manifest.to_string()).unwrap();
    identity
}

fn add_semantic_distractor(root: &Path) {
    let data = root.join(".index/data");
    let mut rows: Value =
        serde_json::from_slice(&fs::read(data.join("skills.json")).unwrap()).unwrap();
    rows[0]["embedding"] = json!([0.0, 1.0]);
    let file = root
        .join("semantic/SKILL.md")
        .to_string_lossy()
        .replace('\\', "/");
    rows.as_array_mut().unwrap().push(json!({
        "name":"semantic-match",
        "description":"Strong semantic match",
        "file":file,
        "embedding_text":"semantic skill input",
        "embedding":[1.0,0.0],
        "nested":false,
        "duplicate":false
    }));
    let bytes = serde_json::to_vec(&rows).unwrap();
    fs::write(data.join("skills.json"), &bytes).unwrap();
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(data.join("manifest.json")).unwrap()).unwrap();
    manifest["skill_count"] = json!(2);
    manifest["skills_md5"] = json!(format!("{:x}", md5::compute(bytes)));
    manifest["file_md5"][file] = json!("00000000000000000000000000000000");
    fs::write(data.join("manifest.json"), manifest.to_string()).unwrap();
}

fn external_config(root: &Path) -> Config {
    let bin = root.join("bin/skill-finder.exe");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    fs::write(
        bin.parent().unwrap().join("skill-finder.toml"),
        "[embedding]\nprovider='external'\napi_key_env='THIS_KEY_IS_NOT_REQUIRED'\n",
    )
    .unwrap();
    Config::load(&bin, Some(root.to_str().unwrap())).unwrap()
}

fn call(config: &Config, request: Value) -> Value {
    serde_json::from_str(&app::execute_config(config, Input::Json(&request.to_string())).line)
        .unwrap()
}

#[test]
fn session_prepares_exact_input_and_searches_without_credentials_or_model_files() {
    // The host can embed a CLI-built index's query and receive the normal skill response.
    let root = tempfile::tempdir().unwrap();
    let identity = fixture(root.path());
    let config = external_config(root.path());
    let before = fs::read(root.path().join(".index/data/manifest.json")).unwrap();
    let prepared = call(
        &config,
        json!({"tool":"skill_prepare_query","query":" **Code**   REVIEW ","top_n":3}),
    );
    assert_eq!(prepared["input"], "query: code review");
    assert_eq!(prepared["model"], "encoder-revision-1");
    assert_eq!(prepared["dimensions"], 2);
    assert_eq!(prepared["parameters"], json!({"task":"retrieval.query"}));
    assert_eq!(prepared["embedding_parameters"], identity);
    let result = call(
        &config,
        json!({"tool":"skill_search","query":"code review","embedding":[1.0,0.0],"embedding_parameters":identity}),
    );
    assert_eq!(result["results"][0]["name"], "code-review");
    assert_eq!(result["results"][0].as_object().unwrap().len(), 4);
    assert!(!root.path().join("models").exists());
    assert_eq!(
        fs::read(root.path().join(".index/data/manifest.json")).unwrap(),
        before
    );
}

#[test]
fn session_rejects_wrong_identity_dimension_and_missing_vector() {
    // Equal vector size cannot substitute for the declared encoder identity.
    let root = tempfile::tempdir().unwrap();
    let identity = fixture(root.path());
    let config = external_config(root.path());
    let mut wrong = identity.clone();
    wrong["model"] = json!("other-encoder");
    for request in [
        json!({"query":"code review"}),
        json!({"query":"code review","embedding":[1.0,0.0],"embedding_parameters":wrong}),
        json!({"query":"code review","embedding":[1.0],"embedding_parameters":identity}),
    ] {
        assert!(call(&config, request)["error"].is_string());
    }
}

#[test]
fn callback_receives_encoder_settings_once_and_propagates_failure() {
    // The embedding client stays in the calling session and is invoked only after snapshot validation.
    let root = tempfile::tempdir().unwrap();
    let identity = fixture(root.path());
    let mut calls = 0;
    let results = session::search_with_embedding(root.path(), "Code Review", 1, |request| {
        calls += 1;
        assert_eq!(request.input, "query: code review");
        assert_eq!(request.embedding_parameters, identity);
        Ok(vec![1.0, 0.0])
    })
    .unwrap();
    assert_eq!(calls, 1);
    assert_eq!(results[0].name, "code-review");
    assert!(
        session::search_with_embedding(root.path(), "code review", 1, |_| Ok(vec![0.0, 0.0]))
            .is_err()
    );
    assert_eq!(
        session::search_with_embedding(root.path(), "code review", 1, |_| Err(
            "host embedding unavailable".into()
        ))
        .unwrap_err(),
        "host embedding unavailable"
    );
}

#[test]
fn callback_ranks_literal_skill_before_higher_semantic_score() {
    // The callback API gives the named skill priority while preserving its lower cosine score.
    let root = tempfile::tempdir().unwrap();
    fixture(root.path());
    add_semantic_distractor(root.path());
    let results =
        session::search_with_embedding(root.path(), "code-review", 1, |_| Ok(vec![1.0, 0.0]))
            .unwrap();
    assert_eq!(results[0].name, "code-review");
    assert_eq!(results[0].score, 0.0);
}

fn selected_fixture(root: &Path) -> (std::path::PathBuf, Value) {
    fixture(root);
    let data = root.join(".index/data");
    let mut envelope: Value =
        serde_json::from_slice(&fs::read(data.join("manifest.json")).unwrap()).unwrap();
    let mut rows: Value =
        serde_json::from_slice(&fs::read(data.join("skills.json")).unwrap()).unwrap();
    rows[0]["name"] = json!("selected-review");
    envelope["schema_version"] = json!(3);
    envelope["skills"] = rows;
    envelope["embedding_parameters"]["model"] = json!("selected-encoder");
    envelope["embedding_parameters"]["query_prefix"] = json!("selected: ");
    envelope.as_object_mut().unwrap().remove("skills_md5");
    let selected = root.join("selected.json");
    fs::write(&selected, envelope.to_string()).unwrap();
    (selected, envelope)
}

#[test]
fn callback_uses_explicit_file_identity() {
    // The callback API selects the same standalone file and encoder as process requests.
    let root = tempfile::tempdir().unwrap();
    let (selected, envelope) = selected_fixture(root.path());
    let before = fs::read(&selected).unwrap();
    let mut calls = 0;
    let results = session::search_file_with_embedding(&selected, "Code Review", 1, |request| {
        calls += 1;
        assert_eq!(request.model, "selected-encoder");
        assert_eq!(request.input, "selected: code review");
        assert_eq!(
            request.embedding_parameters,
            envelope["embedding_parameters"]
        );
        assert_eq!(request.parameters, json!({"task":"retrieval.query"}));
        Ok(vec![1.0, 0.0])
    })
    .unwrap();
    assert_eq!(calls, 1);
    assert_eq!(results[0].name, "selected-review");
    assert_eq!(fs::read(&selected).unwrap(), before);
    assert!(!root.path().join("models").exists());
}

#[test]
fn empty_index_does_not_inherit_dimensions() {
    // Unknown dimensions stay unknown even when stale build defaults specify an unrelated size.
    let root = tempfile::tempdir().unwrap();
    let (selected, mut envelope) = selected_fixture(root.path());
    envelope["skills"] = json!([]);
    envelope["skill_count"] = json!(0);
    envelope["file_md5"] = json!({});
    envelope["embedding_parameters"]
        .as_object_mut()
        .unwrap()
        .remove("dimensions");
    fs::write(&selected, envelope.to_string()).unwrap();
    let mut config = external_config(root.path());
    config.embedding.options.dimensions = Some(42);
    let request = json!({"tool":"skill_prepare_query","query":"code review"}).to_string();
    let response: Value = serde_json::from_str(
        &app::execute_at(&config, Input::Json(&request), Some(&selected)).line,
    )
    .unwrap();
    assert_eq!(response["dimensions"], Value::Null);
    assert_eq!(
        response["embedding_parameters"],
        envelope["embedding_parameters"]
    );
}

#[test]
fn callback_uses_skills_root_default_snapshot() {
    // The convenience API reads the root-local default before the legacy pair.
    let root = tempfile::tempdir().unwrap();
    let identity = fixture(root.path());
    let legacy = root.path().join(".index/data/skills.json");
    let mut rows: Value = serde_json::from_slice(&fs::read(&legacy).unwrap()).unwrap();
    rows[0]["name"] = json!("root-local");
    let file = rows[0]["file"].as_str().unwrap().to_owned();
    let envelope = json!({
        "schema_version":3,
        "embedding_parameters":identity,
        "built_at":"2026-11-12T00:00:00Z",
        "skill_count":1,
        "file_md5":{file:"00000000000000000000000000000000"},
        "skills":rows
    });
    fs::write(
        root.path().join("skill-finder.index.sqlite"),
        envelope.to_string(),
    )
    .unwrap();

    let results =
        session::search_with_embedding(root.path(), "code review", 1, |_| Ok(vec![1.0, 0.0]))
            .unwrap();

    assert_eq!(results[0].name, "root-local");
}

#[test]
fn callback_does_not_guess_installation_root() {
    // A source-only API must not treat an ordinary source subfolder as installation storage.
    let root = tempfile::tempdir().unwrap();
    fixture(root.path());
    fs::create_dir_all(root.path().join("index")).unwrap();
    fs::write(
        root.path().join("index/index.sqlite"),
        b"unrelated source file",
    )
    .unwrap();

    let results =
        session::search_with_embedding(root.path(), "code review", 1, |_| Ok(vec![1.0, 0.0]))
            .unwrap();

    assert_eq!(results[0].name, "code-review");
}
