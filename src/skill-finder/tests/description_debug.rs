mod agent_support;

use agent_support::{DIMENSIONS, Row, identity, install_cached_model, model_path};
use rusqlite::Connection;
use serde_json::{Value, json};
use skill_finder::{
    app::{self, Input},
    config::Config,
    embed,
    indexing::{
        database as indexing_database,
        index::{Manifest, SkillRecord},
    },
    preprocess, snapshot,
};
use std::{collections::BTreeMap, fs, path::Path};
use tempfile::tempdir;

fn write_schema1(path: &Path, rows: &[Row], description: Option<&str>) {
    let dims = rows.first().map_or(DIMENSIONS, |row| row.embedding.len());
    let records: Vec<SkillRecord> = rows
        .iter()
        .map(|row| SkillRecord {
            name: row.name.to_owned(),
            description: row.description.to_owned(),
            embedding_text: row.description.to_owned(),
            file: row.file.clone(),
            embedding: row.embedding.clone(),
            nested: row.nested,
            duplicate: false,
            agent: row.agent.map(str::to_owned),
        })
        .collect();
    let manifest = Manifest {
        schema_version: 1,
        embedding_parameters: identity(dims),
        built_at: "2026-11-12T12:00:00Z".to_owned(),
        skill_count: records.len(),
        description: description.map(str::to_owned),
    };
    indexing_database::write(path, &manifest, &records, &BTreeMap::new()).unwrap();
}

fn write_empty_schema1(path: &Path, description: Option<&str>) {
    type ExtensionInit = unsafe extern "C" fn(
        *mut rusqlite::ffi::sqlite3,
        *mut *mut std::ffi::c_char,
        *const rusqlite::ffi::sqlite3_api_routines,
    ) -> std::ffi::c_int;
    let init: ExtensionInit =
        unsafe { std::mem::transmute(sqlite_vec::sqlite3_vec_init as *const ()) };
    unsafe {
        rusqlite::ffi::sqlite3_auto_extension(Some(init));
    }
    let connection = Connection::open(path).unwrap();
    connection
        .query_row("PRAGMA journal_mode=DELETE", [], |_| Ok(()))
        .unwrap();
    connection
        .execute_batch(&format!(
            "PRAGMA user_version=1;
             CREATE TABLE metadata(key TEXT PRIMARY KEY,value TEXT NOT NULL);
             CREATE TABLE metadata_keys(key TEXT PRIMARY KEY,mandatory INTEGER NOT NULL CHECK(mandatory IN (0,1)),description TEXT NOT NULL);
             CREATE TABLE skills(skill_id INTEGER PRIMARY KEY,name TEXT NOT NULL,description TEXT NOT NULL,file TEXT NOT NULL UNIQUE,embedding_text TEXT NOT NULL,nested INTEGER NOT NULL CHECK(nested IN (0,1)),duplicate INTEGER NOT NULL CHECK(duplicate IN (0,1)),agent TEXT);
             CREATE VIRTUAL TABLE skill_vectors USING vec0(skill_id INTEGER PRIMARY KEY,embedding float[{DIMENSIONS}] distance_metric=cosine);"
        ))
        .unwrap();
    let entries = [
        ("embedding_parameters", identity(DIMENSIONS)),
        ("built_at", json!("2026-11-12T12:00:00Z")),
        ("skill_count", json!(0)),
        ("extension_name", json!("sqlite-vec")),
        ("extension_version", json!("0.1.9")),
        (
            "retrieval_profile",
            json!({"version":1,"representation":"dense_f32","dimensions":DIMENSIONS,"metric":"cosine","aggregation":"single_vector","preprocessing_version":2}),
        ),
    ];
    for (key, value) in entries {
        connection
            .execute("INSERT INTO metadata_keys VALUES(?1,1,'fixture')", [key])
            .unwrap();
        connection
            .execute(
                "INSERT INTO metadata VALUES(?1,?2)",
                [key, value.to_string().as_str()],
            )
            .unwrap();
    }
    if let Some(text) = description {
        connection
            .execute(
                "INSERT INTO metadata_keys VALUES('description',0,'Index description')",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO metadata VALUES('description',?1)",
                [json!(text).to_string()],
            )
            .unwrap();
    }
}

fn nontrivial_vector(seed: f32, bias: f32) -> Vec<f32> {
    (0..DIMENSIONS)
        .map(|index| {
            let value = ((index as f32) * 0.031_25 + seed).sin() * 2.5 + bias;
            if index % 3 == 0 { -value } else { value }
        })
        .collect()
}

fn decode_vector(value: &Value) -> Vec<f32> {
    let vector: Vec<f32> = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(vector.len(), DIMENSIONS);
    assert!(vector.iter().all(|component| component.is_finite()));
    vector
}

fn assert_no_diagnostic_keys(response: &Value) {
    let top = response.as_object().unwrap();
    for forbidden in [
        "query",
        "query_embedding_vector",
        "queries",
        "index-description",
        "query-tokens",
        "tokens",
        "tokenization",
    ] {
        assert!(!top.contains_key(forbidden), "unexpected key {forbidden}");
    }
    for result in response["results"].as_array().unwrap() {
        let obj = result.as_object().unwrap();
        assert!(!obj.contains_key("skill_embedding_vector"));
        assert!(!obj.contains_key("tokens"));
    }
}

fn assert_no_token_keys(response: &Value) {
    let top = response.as_object().unwrap();
    assert!(!top.contains_key("query-tokens"));
    assert!(!top.contains_key("tokenization"));
    assert!(!top.contains_key("tokens"));
    if let Some(queries) = top.get("queries").and_then(Value::as_array) {
        for entry in queries {
            let obj = entry.as_object().unwrap();
            assert!(!obj.contains_key("query-tokens"));
            assert!(!obj.contains_key("tokenization"));
        }
    }
    for result in response["results"].as_array().unwrap() {
        assert!(!result.as_object().unwrap().contains_key("tokens"));
    }
}

fn assert_skill_name_first(output: &str, result_count: usize) {
    let pattern = regex::Regex::new(r#"\{\s*"skill_name"\s*:"#).unwrap();
    assert_eq!(pattern.find_iter(output).count(), result_count, "{output}");
}

fn fixture(path: &Path, description: Option<Value>) {
    let valid_description = description
        .as_ref()
        .and_then(Value::as_str)
        .map(str::to_owned);
    write_schema1(
        path,
        &[Row::global("review", nontrivial_vector(0.3, 0.15))],
        valid_description.as_deref(),
    );
    if let Some(value) = description.filter(|value| !value.is_string()) {
        let connection = Connection::open(path).unwrap();
        connection
            .execute(
                "INSERT INTO metadata_keys VALUES('description',0,'Index description')",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO metadata VALUES('description',?1)",
                [value.to_string()],
            )
            .unwrap();
    }
}

fn call_raw(config: &Config, request: Value) -> String {
    app::execute_config(config, Input::Json(&request.to_string())).line
}

fn call(config: &Config, request: Value) -> Value {
    serde_json::from_str(&call_raw(config, request)).unwrap()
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
#[ignore = "requires an explicit existing model cache"]
fn debug_uses_the_selected_index_description_for_single_and_batch_search() {
    // Debug reports stored descriptions and exact embedding vectors for single and batch search.
    let dir = tempdir().unwrap();
    install_cached_model(&dir.path().join("models"));
    let mut encoder = embed::create(&dir.path().join("models")).unwrap();
    let expected_query_vector = encoder.embed(&preprocess::normalize("  Review  ")).unwrap();
    let expected_skill_vector = nontrivial_vector(0.3, 0.15);
    let binary = dir.path().join("skill-finder");
    let mut config = Config::load(&binary, None).unwrap();

    for (name, description) in [
        ("text", Some("Catalog overview")),
        ("empty", Some("")),
        ("absent", None),
    ] {
        let path = dir.path().join(format!("{name}.sqlite"));
        fixture(&path, description.map(|text| json!(text)));
        let before = fs::read(&path).unwrap();
        config.index_path = Some(path.clone());

        let normal = call(&config, json!({"query":"  Review  "}));
        assert_eq!(normal.as_object().unwrap().len(), 1);
        assert_no_diagnostic_keys(&normal);
        assert_eq!(normal["results"][0]["skill_name"], "review");

        let debug_raw = call_raw(&config, json!({"query":"  Review  ","debug":true}));
        assert_skill_name_first(&debug_raw, 1);
        let debug: Value = serde_json::from_str(&debug_raw).unwrap();
        assert_no_token_keys(&debug);
        assert_eq!(debug.get("index-description"), Some(&json!(description)));
        assert_eq!(debug["query"], "  Review  ");
        assert!(debug.get("queries").is_none());
        assert_eq!(
            decode_vector(&debug["query_embedding_vector"]),
            expected_query_vector
        );
        assert_eq!(
            decode_vector(&debug["results"][0]["skill_embedding_vector"]),
            expected_skill_vector
        );
        for key in [
            "skill_name",
            "skill_description_and_activation",
            "skill_file_location",
            "skill_relevance_score",
        ] {
            assert_eq!(debug["results"][0][key], normal["results"][0][key]);
        }

        let batch = call(
            &config,
            json!(["review", {"query":"  Review  ","debug":true}]),
        );
        assert_no_token_keys(&batch);
        assert_eq!(batch.get("index-description"), Some(&json!(description)));
        assert!(batch.get("query").is_none());
        assert!(batch.get("query_embedding_vector").is_none());
        assert_eq!(batch["queries"].as_array().unwrap().len(), 1);
        assert_eq!(batch["queries"][0]["request_index"], 2);
        assert_eq!(batch["queries"][0]["query"], "  Review  ");
        assert_eq!(
            decode_vector(&batch["queries"][0]["query_embedding_vector"]),
            expected_query_vector
        );
        assert_eq!(
            decode_vector(&batch["results"][0]["skill_embedding_vector"]),
            expected_skill_vector
        );
        assert_eq!(fs::read(&path).unwrap(), before);
    }
}

#[test]
#[ignore = "requires an explicit existing model cache"]
fn empty_index_debug_and_normal_search_behavior() {
    // Normal empty-index search skips model loading; debug empty-index search emits query vectors.
    let no_model_dir = tempdir().unwrap();
    let empty_no_model = no_model_dir.path().join("empty.sqlite");
    write_empty_schema1(&empty_no_model, Some("Empty catalog"));
    let mut no_model_config =
        Config::load(&no_model_dir.path().join("skill-finder"), None).unwrap();
    no_model_config.index_path = Some(empty_no_model);
    let normal = call(&no_model_config, json!({"query":"review"}));
    assert_eq!(normal, json!({"results":[]}));
    assert!(!model_path(no_model_dir.path()).exists());

    let dir = tempdir().unwrap();
    install_cached_model(&dir.path().join("models"));
    let mut encoder = embed::create(&dir.path().join("models")).unwrap();
    let expected_query_vector = encoder.embed(&preprocess::normalize("  Review  ")).unwrap();
    let empty_with_model = dir.path().join("empty.sqlite");
    write_empty_schema1(&empty_with_model, Some("Empty catalog"));
    let mut config = Config::load(&dir.path().join("skill-finder"), None).unwrap();
    config.index_path = Some(empty_with_model);

    let single = call(&config, json!({"query":"  Review  ","debug":true}));
    assert_no_token_keys(&single);
    assert_eq!(single["query"], "  Review  ");
    assert_eq!(
        decode_vector(&single["query_embedding_vector"]),
        expected_query_vector
    );
    assert_eq!(single["index-description"], "Empty catalog");
    assert_eq!(single["results"], json!([]));
    assert!(single.get("queries").is_none());

    let batch = call(
        &config,
        json!(["ignored", {"query":"  Review  ","debug":true}]),
    );
    assert_no_token_keys(&batch);
    assert!(batch.get("query").is_none());
    assert!(batch.get("query_embedding_vector").is_none());
    assert_eq!(batch["index-description"], "Empty catalog");
    assert_eq!(batch["results"], json!([]));
    assert_eq!(batch["queries"].as_array().unwrap().len(), 1);
    assert_eq!(batch["queries"][0]["request_index"], 2);
    assert_eq!(batch["queries"][0]["query"], "  Review  ");
    assert_eq!(
        decode_vector(&batch["queries"][0]["query_embedding_vector"]),
        expected_query_vector
    );
}

#[test]
#[ignore = "requires an explicit existing model cache"]
fn scope_filtered_empty_results_still_emit_debug_query_vector() {
    // When scope filtering yields zero results, debug still reports the query embedding vector.
    let dir = tempdir().unwrap();
    install_cached_model(&dir.path().join("models"));
    let mut encoder = embed::create(&dir.path().join("models")).unwrap();
    let expected_query_vector = encoder.embed(&preprocess::normalize("  Nested  ")).unwrap();
    let path = dir.path().join("nested-only.sqlite");
    write_schema1(
        &path,
        &[Row::global("nested-only", nontrivial_vector(0.5, 0.1)).nested()],
        Some("Nested catalog"),
    );
    let mut config = Config::load(&dir.path().join("skill-finder"), None).unwrap();
    config.index_path = Some(path);
    config.root_only = true;

    let response = call(&config, json!({"query":"  Nested  ","debug":true}));
    assert_no_token_keys(&response);
    assert_eq!(response["query"], "  Nested  ");
    assert_eq!(
        decode_vector(&response["query_embedding_vector"]),
        expected_query_vector
    );
    assert_eq!(response["index-description"], "Nested catalog");
    assert_eq!(response["results"], json!([]));
}

#[test]
#[ignore = "requires an explicit existing model cache"]
fn batch_debug_merges_duplicates_and_keeps_same_name_distinct_paths() {
    // Batch debug respects per-query top_n, merges by file path, and keeps distinct paths for same name.
    let dir = tempdir().unwrap();
    install_cached_model(&dir.path().join("models"));
    let mut encoder = embed::create(&dir.path().join("models")).unwrap();
    let query_shared = encoder.embed(&preprocess::normalize("shared")).unwrap();
    let query_other = encoder.embed(&preprocess::normalize("other")).unwrap();

    let vec_global = nontrivial_vector(0.1, 0.2);
    let vec_team = nontrivial_vector(1.2, -0.3);
    let vec_other = nontrivial_vector(2.4, 0.4);
    let rows = [
        Row {
            name: "shared",
            description: "Global shared",
            file: "D:/skills/global/shared/SKILL.md".to_owned(),
            nested: false,
            agent: None,
            embedding: vec_global.clone(),
        },
        Row {
            name: "shared",
            description: "Team shared",
            file: "D:/skills/team/shared/SKILL.md".to_owned(),
            nested: false,
            agent: None,
            embedding: vec_team.clone(),
        },
        Row {
            name: "other",
            description: "Other skill",
            file: "D:/skills/global/other/SKILL.md".to_owned(),
            nested: false,
            agent: None,
            embedding: vec_other.clone(),
        },
    ];
    let path = dir.path().join("batch.sqlite");
    write_schema1(&path, &rows, Some("Batch catalog"));
    let mut config = Config::load(&dir.path().join("skill-finder"), None).unwrap();
    config.index_path = Some(path);

    let merged = call(
        &config,
        json!([
            {"query":"shared","top_n":2,"debug":true},
            {"query":"shared","top_n":1},
            {"query":"other","top_n":1,"debug":true}
        ]),
    );
    assert_no_token_keys(&merged);
    assert!(merged.get("query").is_none());
    assert!(merged.get("query_embedding_vector").is_none());
    assert_eq!(merged["index-description"], "Batch catalog");

    let queries = merged["queries"].as_array().unwrap();
    assert_eq!(queries.len(), 2);
    assert_eq!(queries[0]["request_index"], 1);
    assert_eq!(queries[0]["query"], "shared");
    assert_eq!(
        decode_vector(&queries[0]["query_embedding_vector"]),
        query_shared
    );
    assert_eq!(queries[1]["request_index"], 3);
    assert_eq!(queries[1]["query"], "other");
    assert_eq!(
        decode_vector(&queries[1]["query_embedding_vector"]),
        query_other
    );

    let results = merged["results"].as_array().unwrap();
    assert_eq!(results.len(), 3);
    let mut seen = BTreeMap::new();
    for item in results {
        let file = item["skill_file_location"].as_str().unwrap().to_owned();
        let vector = decode_vector(&item["skill_embedding_vector"]);
        assert!(seen.insert(file, vector).is_none());
    }
    assert_eq!(seen["D:/skills/global/shared/SKILL.md"], vec_global);
    assert_eq!(seen["D:/skills/team/shared/SKILL.md"], vec_team);
    assert_eq!(seen["D:/skills/global/other/SKILL.md"], vec_other);

    let capped = call(
        &config,
        json!([
            {"query":"shared","top_n":1,"debug":true},
            {"query":"other","top_n":1}
        ]),
    );
    assert_eq!(capped["results"].as_array().unwrap().len(), 2);
    assert_eq!(capped["queries"].as_array().unwrap().len(), 1);
    assert_eq!(capped["queries"][0]["request_index"], 1);
}
