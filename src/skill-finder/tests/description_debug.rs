mod agent_support;

use agent_support::{Row, granite_vector, install_cached_model, write};
use rusqlite::Connection;
use serde_json::{Value, json};
use skill_finder::{
    app::{self, Input},
    config::Config,
    snapshot,
};
use std::path::Path;
use tempfile::tempdir;

fn fixture(path: &Path, description: Option<Value>) {
    write(path, &[Row::global("review", granite_vector(&[1.0]))]);
    if let Some(value) = description {
        let connection = Connection::open(path).unwrap();
        connection
            .execute(
                "INSERT INTO metadata VALUES('description',?1)",
                [value.to_string()],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO metadata_keys VALUES('description',0,'Index description')",
                [],
            )
            .unwrap();
    }
}

fn call(config: &Config, request: Value) -> Value {
    serde_json::from_str(&app::execute_config(config, Input::Json(&request.to_string())).line)
        .unwrap()
}

#[test]
fn optional_description_loads_and_rejects_non_string_metadata() {
    // Missing metadata remains absent, empty text is retained, and invalid metadata fails.
    let dir = tempdir().unwrap();
    let missing = dir.path().join("missing-description.sqlite");
    fixture(&missing, None);
    assert_eq!(snapshot::load_file(&missing).unwrap().description, None);
    let empty = dir.path().join("empty-description.sqlite");
    fixture(&empty, Some(json!("")));
    assert_eq!(
        snapshot::load_file(&empty).unwrap().description.as_deref(),
        Some("")
    );
    let invalid = dir.path().join("invalid-description.sqlite");
    fixture(&invalid, Some(json!(false)));
    assert!(snapshot::load_file(&invalid).is_err());
}

#[test]
#[ignore = "requires an explicit existing Granite cache"]
fn debug_uses_the_selected_index_description_for_single_and_batch_search() {
    // Debug reports stored descriptions, including empty or absent values.
    let dir = tempdir().unwrap();
    install_cached_model(dir.path());
    let binary = dir.path().join("skill-finder");
    let mut config = Config::load(&binary, None).unwrap();

    for (name, description) in [
        ("text", Some("Catalog overview")),
        ("empty", Some("")),
        ("absent", None),
    ] {
        let path = dir.path().join(format!("{name}.sqlite"));
        fixture(&path, description.map(|text| json!(text)));
        config.index_path = Some(path);
        let normal = call(&config, json!({"query":"review"}));
        assert_eq!(normal.as_object().unwrap().len(), 1);
        assert_eq!(normal["results"][0]["name"], "review");
        let debug = call(&config, json!({"query":"review","debug":true}));
        assert_eq!(debug.get("index-description"), Some(&json!(description)));
        assert_eq!(debug["tokenization"], "local-model");
        let batch = call(&config, json!(["review", {"query":"review","debug":true}]));
        assert_eq!(batch.get("index-description"), Some(&json!(description)));
        assert_eq!(batch["queries"][0]["request_index"], 2);
    }
}
