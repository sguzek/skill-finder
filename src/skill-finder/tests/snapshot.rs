use serde_json::{Value, json};
use skill_finder::snapshot;
use std::fs;
use tempfile::tempdir;

fn write_fixture(root: &std::path::Path, rows: &Value, identity: &Value) {
    let data = root.join(".index/data");
    fs::create_dir_all(&data).unwrap();
    let bytes = serde_json::to_vec(rows).unwrap();
    fs::write(data.join("skills.json"), &bytes).unwrap();
    let file_md5 = rows
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|record| record.get("file").and_then(Value::as_str))
        .filter(|file| is_absolute_index_path(file))
        .map(|file| (file.to_owned(), json!("0123456789abcdef0123456789abcdef")))
        .collect::<serde_json::Map<_, _>>();
    let manifest = json!({
        "schema_version": 2,
        "embedding_parameters": identity,
        "built_at": "2026-01-01T00:00:00Z",
        "skill_count": rows.as_array().unwrap().len(),
        "skills_md5": format!("{:x}", md5::compute(bytes)),
        "file_md5": file_md5
    });
    fs::write(
        data.join("manifest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
}

fn skill(root: &std::path::Path, file: &str) -> Value {
    let file = absolute_path(root, file);
    json!({"name":"Sample", "description":"Description", "file":file,
        "embedding_text":"normalized searchable text", "embedding":[1.0, 0.0], "nested":false, "duplicate":false})
}

fn absolute_path(root: &std::path::Path, path: &str) -> String {
    root.join(path).to_string_lossy().replace('\\', "/")
}

fn is_absolute_index_path(path: &str) -> bool {
    path.starts_with('/')
        || (path.len() >= 3
            && path.as_bytes()[0].is_ascii_alphabetic()
            && path.as_bytes()[1] == b':'
            && path.as_bytes()[2] == b'/')
}

fn identity() -> Value {
    json!({"provider":"local", "model":"demo", "preprocessing_version":1})
}

#[test]
fn loads_a_published_index_and_compares_identity_in_order() {
    // A published catalog loads only when the requested embedding identity matches.
    let dir = tempdir().unwrap();
    let expected_file = absolute_path(dir.path(), "skill/SKILL.md");
    write_fixture(
        dir.path(),
        &json!([skill(dir.path(), "skill/SKILL.md")]),
        &identity(),
    );
    let loaded = snapshot::load(dir.path(), &identity()).unwrap();
    assert_eq!(loaded.records.len(), 1);
    assert_eq!(loaded.records[0].file, expected_file);
    assert_eq!(
        loaded.records[0].embedding_text,
        "normalized searchable text"
    );
}

#[test]
fn accepts_posix_and_windows_absolute_paths_with_forward_slashes() {
    // Schema one accepts absolute POSIX and drive-rooted Windows paths portably.
    let dir = tempdir().unwrap();
    let posix_file = "/skills/demo/SKILL.md";
    write_fixture(
        dir.path(),
        &json!([{"name":"POSIX", "description":"Description", "file":posix_file, "embedding_text":"posix text",
            "embedding":[1.0], "nested":false, "duplicate":false}]),
        &identity(),
    );
    let loaded = snapshot::load(dir.path(), &identity()).unwrap();
    assert_eq!(loaded.records[0].file, posix_file);

    let windows_file = "C:/skills/demo/SKILL.md";
    write_fixture(
        dir.path(),
        &json!([{"name":"Windows", "description":"Description", "file":windows_file, "embedding_text":"windows text",
            "embedding":[1.0], "nested":false, "duplicate":false}]),
        &identity(),
    );
    let loaded = snapshot::load(dir.path(), &identity()).unwrap();
    assert_eq!(loaded.records[0].file, windows_file);
}

#[test]
fn distinguishes_missing_and_incomplete_publications() {
    // Missing files and half-published pairs have distinct recovery messages.
    let dir = tempdir().unwrap();
    assert!(
        snapshot::load(dir.path(), &identity())
            .unwrap_err()
            .contains("No skill index")
    );
    fs::create_dir_all(dir.path().join(".index/data")).unwrap();
    fs::write(dir.path().join(".index/data/skills.json"), b"[]").unwrap();
    assert!(
        snapshot::load(dir.path(), &identity())
            .unwrap_err()
            .contains("incomplete")
    );
}

#[test]
fn missing_skills_with_a_manifest_is_an_incomplete_publication() {
    // A manifest without its paired catalog means publication stopped midway.
    let dir = tempdir().unwrap();
    let data = dir.path().join(".index/data");
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join("manifest.json"), b"{}").unwrap();
    assert!(
        snapshot::load(dir.path(), &identity())
            .unwrap_err()
            .contains("incomplete")
    );
}

#[test]
fn manifest_errors_name_the_manifest_file_and_existing_directories_are_not_missing() {
    // Corrupt manifest paths name the file, and an unreadable directory is not mistaken for absence.
    let dir = tempdir().unwrap();
    let data = dir.path().join(".index/data");
    fs::create_dir_all(data.join("manifest.json")).unwrap();
    fs::write(data.join("skills.json"), b"[]").unwrap();
    let error = snapshot::load(dir.path(), &identity()).unwrap_err();
    assert!(error.contains("manifest.json"));
    assert!(error.contains("cannot be read"));
}

#[test]
fn rejects_digest_drift_and_checks_schema_before_records() {
    // Digest drift is incomplete, while a different integer schema wins over malformed skills.
    let dir = tempdir().unwrap();
    write_fixture(dir.path(), &json!([]), &identity());
    fs::write(dir.path().join(".index/data/skills.json"), b"not json").unwrap();
    assert!(
        snapshot::load(dir.path(), &identity())
            .unwrap_err()
            .contains("incomplete")
    );
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(dir.path().join(".index/data/manifest.json")).unwrap())
            .unwrap();
    manifest["schema_version"] = json!(3);
    fs::write(
        dir.path().join(".index/data/manifest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    assert!(
        snapshot::load(dir.path(), &identity())
            .unwrap_err()
            .contains("schema version 3")
    );
}

#[test]
fn rejects_invalid_manifest_and_identity_types() {
    // Manifest structure is validated and identity comparison distinguishes JSON types.
    let dir = tempdir().unwrap();
    write_fixture(dir.path(), &json!([]), &identity());
    let mut requested = identity();
    requested["preprocessing_version"] = json!(1.0);
    assert!(
        snapshot::load(dir.path(), &requested)
            .unwrap_err()
            .contains("preprocessing_version")
    );
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(dir.path().join(".index/data/manifest.json")).unwrap())
            .unwrap();
    manifest["built_at"] = json!(false);
    fs::write(
        dir.path().join(".index/data/manifest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    assert!(
        snapshot::load(dir.path(), &identity())
            .unwrap_err()
            .contains("manifest")
    );
}

#[test]
fn identity_mismatches_take_precedence_over_manifest_identity_validation() {
    // Missing or differently typed identity values use the canonical identity error, not manifest error.
    let dir = tempdir().unwrap();
    write_fixture(
        dir.path(),
        &json!([]),
        &json!({"provider":"local", "preprocessing_version":1}),
    );
    let missing = snapshot::load(dir.path(), &identity()).unwrap_err();
    assert!(missing.contains("model is \"<absent>\""));

    write_fixture(
        dir.path(),
        &json!([]),
        &json!({"provider":false, "model":"demo", "preprocessing_version":1}),
    );
    let wrong_type = snapshot::load(dir.path(), &identity()).unwrap_err();
    assert!(wrong_type.contains("provider is \"false\""));
}

#[test]
fn rejects_duplicate_or_nonrelative_record_paths() {
    // Catalog paths must be unique and relative so every result points to a source skill.
    let dir = tempdir().unwrap();
    write_fixture(
        dir.path(),
        &json!([
            skill(dir.path(), "skill/SKILL.md"),
            skill(dir.path(), "skill/SKILL.md")
        ]),
        &identity(),
    );
    assert!(
        snapshot::load(dir.path(), &identity())
            .unwrap_err()
            .contains("invalid skill records")
    );
    write_fixture(
        dir.path(),
        &json!([{"name":"Sample", "description":"Description", "file":"../outside/SKILL.md", "embedding_text":"sample text",
            "embedding":[1.0, 0.0], "nested":false, "duplicate":false}]),
        &identity(),
    );
    assert!(
        snapshot::load(dir.path(), &identity())
            .unwrap_err()
            .contains("absolute forward-slash paths")
    );
}

#[test]
fn rejects_legacy_relative_paths_with_a_rebuild_instruction() {
    // Schema one catalogs containing legacy relative paths must be rebuilt to the absolute-path contract.
    let dir = tempdir().unwrap();
    write_fixture(
        dir.path(),
        &json!([{"name":"Legacy", "description":"Description", "file":"legacy/SKILL.md", "embedding_text":"legacy text",
            "embedding":[1.0], "nested":false, "duplicate":false}]),
        &identity(),
    );
    let error = snapshot::load(dir.path(), &identity()).unwrap_err();
    assert!(error.contains("absolute"));
    assert!(error.contains("skill-indexer rebuild"));
}

#[test]
fn rejects_missing_or_empty_embedded_text_as_legacy_schema_one_data() {
    // A missing or empty prepared-text field must be rebuilt before debug-token search can use it.
    let dir = tempdir().unwrap();
    let path = absolute_path(dir.path(), "legacy/SKILL.md");
    let base = json!({"name":"Legacy", "description":"Description", "file":path,
        "embedding":[1.0], "nested":false, "duplicate":false});
    write_fixture(dir.path(), &json!([base]), &identity());
    let missing = snapshot::load(dir.path(), &identity()).unwrap_err();
    assert!(missing.contains("embedding text"));
    assert!(missing.contains("skill-indexer rebuild"));

    let mut empty = base;
    empty["embedding_text"] = json!("");
    write_fixture(dir.path(), &json!([empty]), &identity());
    let empty = snapshot::load(dir.path(), &identity()).unwrap_err();
    assert!(empty.contains("embedding text"));
    assert!(empty.contains("skill-indexer rebuild"));
}

#[test]
fn rejects_inconsistent_dimensions_nonfinite_values_and_count_drift() {
    // Corrupt vector data and a stale manifest count cannot become a usable catalog.
    let dir = tempdir().unwrap();
    write_fixture(
        dir.path(),
        &json!([skill(dir.path(), "one/SKILL.md"), {
            "name":"Second", "description":"Description", "file":absolute_path(dir.path(), "two/SKILL.md"), "embedding_text":"second text",
            "embedding":[1.0], "nested":false, "duplicate":false
        }]),
        &identity(),
    );
    assert!(
        snapshot::load(dir.path(), &identity())
            .unwrap_err()
            .contains("invalid skill records")
    );
    write_fixture(
        dir.path(),
        &json!([{
            "name":"Bad", "description":"Description", "file":absolute_path(dir.path(), "bad/SKILL.md"), "embedding_text":"bad text",
            "embedding":["NaN"], "nested":false, "duplicate":false
        }]),
        &identity(),
    );
    assert!(
        snapshot::load(dir.path(), &identity())
            .unwrap_err()
            .contains("invalid skill records")
    );
    write_fixture(
        dir.path(),
        &json!([skill(dir.path(), "one/SKILL.md")]),
        &identity(),
    );
    let path = dir.path().join(".index/data/manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["skill_count"] = json!(2);
    fs::write(path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    assert!(
        snapshot::load(dir.path(), &identity())
            .unwrap_err()
            .contains("invalid skill records")
    );
}

#[test]
fn rejects_empty_skill_embeddings() {
    // Indexed skills require a nonempty semantic vector from the configured embedder.
    let dir = tempdir().unwrap();
    write_fixture(
        dir.path(),
        &json!([{
            "name":"Empty", "description":"Description", "file":absolute_path(dir.path(), "empty/SKILL.md"), "embedding_text":"empty text",
            "embedding":[], "nested":false, "duplicate":false
        }]),
        &identity(),
    );
    assert!(
        snapshot::load(dir.path(), &identity())
            .unwrap_err()
            .contains("invalid skill records")
    );
}

#[test]
fn reports_the_first_absent_identity_key_mismatch() {
    // Identity comparison follows provider, model, endpoint, then preprocessing version.
    let dir = tempdir().unwrap();
    write_fixture(dir.path(), &json!([]), &identity());
    let mut requested = identity();
    requested["endpoint"] = json!("https://example.invalid");
    assert!(
        snapshot::load(dir.path(), &requested)
            .unwrap_err()
            .contains("endpoint is \"<absent>\"")
    );
}

fn single_file(root: &std::path::Path) -> (std::path::PathBuf, Value) {
    write_fixture(root, &json!([skill(root, "sample/SKILL.md")]), &identity());
    let data = root.join(".index/data");
    let mut envelope: Value =
        serde_json::from_slice(&fs::read(data.join("manifest.json")).unwrap()).unwrap();
    envelope["schema_version"] = json!(3);
    envelope["skills"] =
        serde_json::from_slice(&fs::read(data.join("skills.json")).unwrap()).unwrap();
    envelope.as_object_mut().unwrap().remove("skills_md5");
    (root.join("standalone.json"), envelope)
}

#[test]
fn standalone_rejects_invalid_encoder_metadata() {
    // Preparation must never expose an unsupported provider or reinterpret invalid encoder settings.
    let dir = tempdir().unwrap();
    let (path, envelope) = single_file(dir.path());
    for identity in [
        json!({"provider":"unknown","model":"demo","preprocessing_version":1}),
        json!({"provider":"local","model":"","preprocessing_version":1}),
        json!({"provider":"local","model":"demo","endpoint":"https://example.test","preprocessing_version":1}),
        json!({"provider":"api","model":"demo","endpoint":"file:///model","preprocessing_version":1}),
        json!({"provider":"ollama","model":"demo","preprocessing_version":1}),
        json!({"provider":"local","model":"demo","query_prefix":"","preprocessing_version":1}),
        json!({"provider":"local","model":"demo","query_parameters":{},"preprocessing_version":1}),
        json!({"provider":"api","model":"demo","endpoint":"https://example.test","query_parameters":{"model":"other"},"preprocessing_version":1}),
    ] {
        let mut invalid = envelope.clone();
        invalid["embedding_parameters"] = identity.clone();
        fs::write(&path, invalid.to_string()).unwrap();
        assert!(snapshot::load_file(&path).is_err(), "accepted {identity}");
    }
}

#[test]
fn standalone_rejects_invalid_envelope() {
    // A copied index is self-contained and its metadata must describe exactly its own records.
    let dir = tempdir().unwrap();
    let (path, envelope) = single_file(dir.path());
    for (field, value) in [
        ("skills_md5", json!("0123456789abcdef0123456789abcdef")),
        ("unexpected", json!(true)),
        ("built_at", json!("yesterday")),
        ("file_md5", json!({})),
        ("skill_count", json!(2)),
    ] {
        let mut invalid = envelope.clone();
        invalid[field] = value;
        fs::write(&path, invalid.to_string()).unwrap();
        assert!(snapshot::load_file(&path).is_err(), "accepted {field}");
    }
}

#[test]
fn unsupported_preprocessing_fails_before_preparation() {
    // An unavailable preprocessing implementation cannot silently prepare version-one input.
    let dir = tempdir().unwrap();
    let (path, mut envelope) = single_file(dir.path());
    envelope["embedding_parameters"]["preprocessing_version"] = json!(2);
    fs::write(&path, envelope.to_string()).unwrap();
    assert!(
        snapshot::load_file(&path)
            .unwrap_err()
            .contains("unsupported preprocessing version 2")
    );
}

#[test]
fn legacy_validates_actual_encoder_metadata() {
    // Legacy compatibility is checksum-validated data loading, with the same encoder safety checks.
    let dir = tempdir().unwrap();
    for parameters in [
        json!({"provider":"unknown","model":"demo","preprocessing_version":1}),
        json!({"provider":"local","model":"demo","preprocessing_version":2}),
        json!({"provider":"api","model":"demo","endpoint":"file:///model","preprocessing_version":1}),
    ] {
        write_fixture(dir.path(), &json!([]), &parameters);
        assert!(
            snapshot::load_for_session(dir.path()).is_err(),
            "accepted {parameters}"
        );
    }
}

#[test]
fn selected_schema_and_records_name_remedy() {
    // Every explicit-file failure must repair that publication rather than rebuilding the default.
    let dir = tempdir().unwrap();
    let (path, envelope) = single_file(dir.path());
    let remedy = format!("skill-indexer rebuild --output \"{}\"", path.display());
    for (field, value) in [
        ("schema_version", json!(4)),
        (
            "skills",
            json!([{
                "name":"broken", "description":"invalid vector", "file":absolute_path(dir.path(), "sample/SKILL.md"),
                "embedding_text":"prepared text", "embedding":[], "nested":false, "duplicate":false
            }]),
        ),
    ] {
        let mut invalid = envelope.clone();
        invalid[field] = value;
        fs::write(&path, invalid.to_string()).unwrap();
        let error = snapshot::load_file(&path).unwrap_err();
        assert!(error.contains(&remedy), "{error}");
    }
}
