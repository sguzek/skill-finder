use rusqlite::Connection;
use skill_finder::indexing::{
    config::{Config, Overrides},
    embed::Embedder,
    index::{read_snapshot, rebuild},
};
use std::fs;

#[derive(Default)]
struct Encoder {
    inputs: Vec<String>,
    fail: bool,
}

impl Embedder for Encoder {
    fn embed(&mut self, text: &str) -> Result<Vec<f32>, String> {
        self.inputs.push(text.to_owned());
        if self.fail {
            return Err("Injected encoder failure".into());
        }
        Ok(vec![1.0; skill_finder::indexing::config::LOCAL_DIMENSIONS])
    }
}

fn fixture(description: Option<&str>) -> (tempfile::TempDir, Config) {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("library/review");
    let bin = temp.path().join("install/bin/skill-finder.exe");
    fs::create_dir_all(&source).unwrap();
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    fs::write(
        source.join("SKILL.md"),
        "---\nname: review\ndescription: Review Rust code\n---\nPRIVATE BODY\n",
    )
    .unwrap();
    let config = Config::load(
        &bin,
        temp.path().join("library").to_str(),
        &Overrides {
            description: description.map(str::to_owned),
            ..Overrides::default()
        },
    )
    .unwrap();
    (temp, config)
}

fn snapshot_description(config: &Config) -> Option<String> {
    read_snapshot(&config.index_path())
        .unwrap()
        .unwrap()
        .0
        .description
}

#[test]
fn new_index_gets_default_and_incremental_build_reuses_vectors() {
    // Default metadata names the selected source root and does not enter provider input.
    let (_temp, config) = fixture(None);
    let mut encoder = Encoder::default();
    let built = rebuild(&config, false, &mut encoder).unwrap();
    let expected = format!(
        "Global repository of all skills installed at {}",
        config.skills.root.display()
    );
    assert_eq!(
        built.manifest.description.as_deref(),
        Some(expected.as_str())
    );
    assert_eq!(
        snapshot_description(&config).as_deref(),
        Some(expected.as_str())
    );
    assert_eq!(encoder.inputs, ["review rust code"]);

    let changed = Config::load(
        &config.installation_root.join("bin/skill-finder.exe"),
        config.skills.root.to_str(),
        &Overrides {
            description: Some("Team library".into()),
            ..Overrides::default()
        },
    )
    .unwrap();
    let result = rebuild(&changed, false, &mut encoder).unwrap();
    assert_eq!(result.embedded, 0);
    assert_eq!(
        snapshot_description(&changed).as_deref(),
        Some("Team library")
    );
    assert_eq!(encoder.inputs, ["review rust code"]);
}

#[test]
fn omitted_description_preserves_custom_value_across_rebuild() {
    // Existing descriptions survive an omitted override in both incremental and full builds.
    let (_temp, config) = fixture(Some("Catalog for review"));
    let mut encoder = Encoder::default();
    rebuild(&config, false, &mut encoder).unwrap();
    let no_override = Config::load(
        &config.installation_root.join("bin/skill-finder.exe"),
        config.skills.root.to_str(),
        &Overrides::default(),
    )
    .unwrap();
    rebuild(&no_override, false, &mut encoder).unwrap();
    assert_eq!(
        snapshot_description(&no_override).as_deref(),
        Some("Catalog for review")
    );
    rebuild(&no_override, true, &mut encoder).unwrap();
    assert_eq!(
        snapshot_description(&no_override).as_deref(),
        Some("Catalog for review")
    );
    let replaced = Config::load(
        &config.installation_root.join("bin/skill-finder.exe"),
        config.skills.root.to_str(),
        &Overrides {
            description: Some("Replacement repository".into()),
            ..Overrides::default()
        },
    )
    .unwrap();
    rebuild(&replaced, true, &mut encoder).unwrap();
    assert_eq!(
        snapshot_description(&replaced).as_deref(),
        Some("Replacement repository")
    );
}

#[test]
fn explicit_empty_description_clears_optional_metadata() {
    // An explicit empty string is stored as a string and remains distinct from omission.
    let (_temp, config) = fixture(Some("Catalog for review"));
    let mut encoder = Encoder::default();
    rebuild(&config, false, &mut encoder).unwrap();
    let cleared = Config::load(
        &config.installation_root.join("bin/skill-finder.exe"),
        config.skills.root.to_str(),
        &Overrides {
            description: Some(String::new()),
            ..Overrides::default()
        },
    )
    .unwrap();
    rebuild(&cleared, true, &mut encoder).unwrap();
    assert_eq!(snapshot_description(&cleared).as_deref(), Some(""));
    let connection = Connection::open(cleared.index_path()).unwrap();
    let mandatory: i64 = connection
        .query_row(
            "SELECT mandatory FROM metadata_keys WHERE key='description'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(mandatory, 0);
}

#[test]
fn absent_legacy_description_stays_absent() {
    // A prior schema-4 index without optional metadata is preserved without inventing a default.
    let (_temp, config) = fixture(None);
    let mut encoder = Encoder::default();
    rebuild(&config, false, &mut encoder).unwrap();
    let connection = Connection::open(config.index_path()).unwrap();
    connection
        .execute("DELETE FROM metadata WHERE key='description'", [])
        .unwrap();
    connection
        .execute("DELETE FROM metadata_keys WHERE key='description'", [])
        .unwrap();
    drop(connection);

    rebuild(&config, false, &mut encoder).unwrap();
    assert_eq!(snapshot_description(&config), None);
}

#[test]
fn non_string_description_is_rejected() {
    // Optional description metadata has a strict JSON string type.
    let (_temp, config) = fixture(Some("Catalog"));
    rebuild(&config, false, &mut Encoder::default()).unwrap();
    let connection = Connection::open(config.index_path()).unwrap();
    connection
        .execute("UPDATE metadata SET value='42' WHERE key='description'", [])
        .unwrap();
    drop(connection);
    assert!(
        read_snapshot(&config.index_path())
            .unwrap_err()
            .contains("non-string index description")
    );
}

#[test]
fn failed_rebuild_preserves_published_description() {
    // A provider failure before publication leaves the old database bytes and description intact.
    let (_temp, config) = fixture(Some("Before failure"));
    let mut encoder = Encoder::default();
    rebuild(&config, false, &mut encoder).unwrap();
    let previous = fs::read(config.index_path()).unwrap();
    let changed = Config::load(
        &config.installation_root.join("bin/skill-finder.exe"),
        config.skills.root.to_str(),
        &Overrides {
            description: Some("After failure".into()),
            ..Overrides::default()
        },
    )
    .unwrap();
    encoder.fail = true;
    assert!(rebuild(&changed, true, &mut encoder).is_err());
    assert_eq!(fs::read(changed.index_path()).unwrap(), previous);
    assert_eq!(
        snapshot_description(&changed).as_deref(),
        Some("Before failure")
    );
}
