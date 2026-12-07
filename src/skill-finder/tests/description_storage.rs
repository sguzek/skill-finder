use rusqlite::Connection;
use skill_finder::indexing::{
    config::{Config, Overrides},
    embed::Embedder,
    index::{build, read_snapshot, reembed_existing},
    summary::RebuildStats,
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
        Ok(vec![1.0; 768])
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
    // Default metadata names the selected source root and does not enter encoder input.
    let (_temp, config) = fixture(None);
    let mut encoder = Encoder::default();
    let built = build(&config, &mut encoder).unwrap();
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

    let mut changed = config.clone();
    changed.description = Some("Team library".into());
    let result = build(&changed, &mut encoder).unwrap();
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
    build(&config, &mut encoder).unwrap();
    let mut no_override = config.clone();
    no_override.description = None;
    build(&no_override, &mut encoder).unwrap();
    assert_eq!(
        snapshot_description(&no_override).as_deref(),
        Some("Catalog for review")
    );
    reembed_existing(&no_override, &mut encoder, &mut RebuildStats::default()).unwrap();
    assert_eq!(
        snapshot_description(&no_override).as_deref(),
        Some("Catalog for review")
    );
    let mut replaced = config.clone();
    replaced.description = Some("Replacement repository".into());
    reembed_existing(&replaced, &mut encoder, &mut RebuildStats::default()).unwrap();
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
    build(&config, &mut encoder).unwrap();
    let mut cleared = config.clone();
    cleared.description = Some(String::new());
    reembed_existing(&cleared, &mut encoder, &mut RebuildStats::default()).unwrap();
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
fn absent_optional_description_stays_absent() {
    // A current index without optional metadata is preserved without inventing a default.
    let (_temp, config) = fixture(None);
    let mut encoder = Encoder::default();
    build(&config, &mut encoder).unwrap();
    let connection = Connection::open(config.index_path()).unwrap();
    connection
        .execute("DELETE FROM metadata WHERE key='description'", [])
        .unwrap();
    connection
        .execute("DELETE FROM metadata_keys WHERE key='description'", [])
        .unwrap();
    drop(connection);

    build(&config, &mut encoder).unwrap();
    assert_eq!(snapshot_description(&config), None);
}

#[test]
fn non_string_description_is_rejected() {
    // Optional description metadata has a strict JSON string type.
    let (_temp, config) = fixture(Some("Catalog"));
    build(&config, &mut Encoder::default()).unwrap();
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
    // An encoder failure before publication leaves the old database bytes and description intact.
    let (_temp, config) = fixture(Some("Before failure"));
    let mut encoder = Encoder::default();
    build(&config, &mut encoder).unwrap();
    let previous = fs::read(config.index_path()).unwrap();
    let mut changed = config.clone();
    changed.description = Some("After failure".into());
    fs::write(
        config.skills.root.join("review/SKILL.md"),
        "---\nname: review\ndescription: Audit Rust code\n---\nPRIVATE BODY\n",
    )
    .unwrap();
    encoder.fail = true;
    assert!(reembed_existing(&changed, &mut encoder, &mut RebuildStats::default()).is_err());
    assert_eq!(
        encoder.inputs.last().map(String::as_str),
        Some("audit rust code")
    );
    assert_eq!(fs::read(changed.index_path()).unwrap(), previous);
    assert_eq!(
        snapshot_description(&changed).as_deref(),
        Some("Before failure")
    );
}
