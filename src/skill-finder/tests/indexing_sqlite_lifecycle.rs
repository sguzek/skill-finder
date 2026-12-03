use skill_finder::indexing as skill_indexer;

use skill_indexer::{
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
        self.inputs.push(text.into());
        if self.fail {
            return Err("Injected encoder failure. Retry with a working encoder.".into());
        }
        Ok(vec![1.0; skill_indexer::config::LOCAL_DIMENSIONS])
    }
}

fn fixture() -> (tempfile::TempDir, Config) {
    let temp = tempfile::tempdir().unwrap();
    fs::create_dir_all(temp.path().join("install/bin")).unwrap();
    let source = temp.path().join("library/review");
    fs::create_dir_all(&source).unwrap();
    fs::write(
        source.join("SKILL.md"),
        "---\nname: review\ndescription: Review Rust code\n---\nPRIVATE BODY\n",
    )
    .unwrap();
    let config = Config::load(
        &temp.path().join("install/bin/skill-finder.exe"),
        temp.path().join("library").to_str(),
        &Overrides::default(),
    )
    .unwrap();
    (temp, config)
}

#[test]
fn publishes_standalone_database_outside_library() {
    // New publications are SQLite with description-only input and never create source storage.
    let (temp, config) = fixture();
    let mut encoder = Encoder::default();
    let built = rebuild(&config, false, &mut encoder).unwrap();
    let path = config.index_path();
    assert!(fs::read(&path).unwrap().starts_with(b"SQLite format 3\0"));
    assert_eq!(built.manifest.schema_version, 5);
    let connection = rusqlite::Connection::open(&path).unwrap();
    let description: String = connection
        .query_row(
            "SELECT value FROM metadata WHERE key='description'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        serde_json::from_str::<String>(&description).unwrap(),
        format!(
            "Global repository of all skills installed at {}",
            config.skills.root.display()
        )
    );
    drop(connection);
    assert_eq!(encoder.inputs, ["review rust code"]);
    assert!(!temp.path().join("library/.index").exists());
    let (_, records) = read_snapshot(&path).unwrap().unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(rebuild(&config, false, &mut encoder).unwrap().embedded, 0);
    assert_eq!(encoder.inputs.len(), 1);
    for suffix in ["-wal", "-shm", "-journal"] {
        assert!(!std::path::PathBuf::from(format!("{}{suffix}", path.display())).exists());
    }
}

#[test]
fn failed_embedding_preserves_database() {
    // A failed new snapshot cannot mutate the currently searchable database.
    let (_temp, config) = fixture();
    let mut encoder = Encoder::default();
    rebuild(&config, false, &mut encoder).unwrap();
    let before = fs::read(config.index_path()).unwrap();
    encoder.fail = true;
    assert!(rebuild(&config, true, &mut encoder).is_err());
    assert_eq!(fs::read(config.index_path()).unwrap(), before);
}

#[test]
fn json_destination_requires_distinct_database() {
    // A legacy JSON artifact is preserved rather than overwritten with another format.
    let (temp, mut config) = fixture();
    let path = temp.path().join("prior.json");
    let bytes = b"{\"schema_version\":3}";
    fs::write(&path, bytes).unwrap();
    config.output = Some(path.clone());
    let error = rebuild(&config, true, &mut Encoder::default()).unwrap_err();
    assert!(
        error.contains("SQLite") && error.contains("--index-path"),
        "{error}"
    );
    assert_eq!(fs::read(path).unwrap(), bytes);
}
