use serde_json::{Value, json};
use skill_finder::{
    app::{self, Input},
    config::Config,
};
use std::{fs, path::Path};

fn identity() -> Value {
    json!({"provider":"cli","model":"encoder-revision-1","preprocessing_version":2,"query_prefix":"query: ","query_parameters":{"task":"retrieval.query"},"dimensions":2})
}

fn write_empty_index(root: &Path) {
    let data = root.join(".index/data");
    fs::create_dir_all(&data).unwrap();
    let bytes = b"[]".to_vec();
    fs::write(data.join("skills.json"), &bytes).unwrap();
    let manifest = json!({
        "schema_version": 2,
        "built_at": "2026-11-12T00:00:00Z",
        "skill_count": 0,
        "skills_md5": format!("{:x}", md5::compute(&bytes)),
        "file_md5": {},
        "embedding_parameters": identity()
    });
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

fn write_one_row_index(root: &Path) {
    let data = root.join(".index/data");
    fs::create_dir_all(&data).unwrap();
    let file = root
        .join("code-review/SKILL.md")
        .to_string_lossy()
        .replace('\\', "/");
    let rows = json!([{"name":"code-review","description":"Review source changes","file":file,"embedding_text":"stored skill input","embedding":[1.0,0.0],"nested":false,"duplicate":false}]);
    let bytes = serde_json::to_vec(&rows).unwrap();
    fs::write(data.join("skills.json"), &bytes).unwrap();
    let manifest = json!({
        "schema_version": 2,
        "built_at": "2026-11-12T00:00:00Z",
        "skill_count": 1,
        "skills_md5": format!("{:x}", md5::compute(&bytes)),
        "file_md5": {(file): "00000000000000000000000000000000"},
        "embedding_parameters": identity()
    });
    fs::write(data.join("manifest.json"), manifest.to_string()).unwrap();
}

#[test]
fn external_search_without_an_embedding_names_the_prepare_step() {
    // A plain external search on a populated index asks for a prepared embedding with this exact text.
    let root = tempfile::tempdir().unwrap();
    write_one_row_index(root.path());
    let config = external_config(root.path());
    assert_eq!(
        call(&config, json!({"query": "code review"}))["error"],
        "This session search requires an embedding. Call skill_prepare_query, encode its input with the declared encoder, then call skill_search with embedding and embedding_parameters."
    );
}

#[test]
fn empty_external_index_returns_no_results_without_requiring_an_embedding() {
    // An empty index answers a plain external search with an empty result list, not an embedding error.
    let root = tempfile::tempdir().unwrap();
    write_empty_index(root.path());
    let config = external_config(root.path());
    assert_eq!(
        call(&config, json!({"query": "code review"})),
        json!({"results": []})
    );
}
