use skill_finder::indexing as skill_indexer;

use skill_indexer::{
    config::{Config, Overrides},
    embed::Embedder,
    index::{build, read_snapshot},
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
        Ok(vec![1.0; 384])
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
fn publishes_a_standalone_database_in_the_skills_root() {
    // New publications are SQLite with description-only input and leave no companion files.
    let (temp, config) = fixture();
    let mut encoder = Encoder::default();
    let built = build(&config, &mut encoder).unwrap();
    let path = config.index_path();
    assert!(fs::read(&path).unwrap().starts_with(b"SQLite format 3\0"));
    assert_eq!(built.manifest.schema_version, 1);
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
    assert_eq!(build(&config, &mut encoder).unwrap().embedded, 0);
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
    build(&config, &mut encoder).unwrap();
    fs::write(
        config.skills.root.join("review/SKILL.md"),
        "---\nname: review\ndescription: Updated skill\n---\n",
    )
    .unwrap();
    let before = fs::read(config.index_path()).unwrap();
    encoder.fail = true;
    assert!(build(&config, &mut encoder).is_err());
    assert_eq!(fs::read(config.index_path()).unwrap(), before);
}

#[test]
fn build_replaces_a_corrupt_index_with_a_current_database() {
    // A corrupt selected index forces fresh vectors and is replaced only on success.
    let (_temp, config) = fixture();
    let index = config.index_path();
    fs::write(&index, b"corrupt").unwrap();
    let mut encoder = Encoder::default();
    let result = build(&config, &mut encoder).unwrap();

    assert_eq!(result.embedded, 1);
    assert_eq!(encoder.inputs, ["review rust code"]);
    assert_eq!(read_snapshot(&index).unwrap().unwrap().0, result.manifest);
}
