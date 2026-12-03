mod agent_support;
use agent_support::{Row, write, write_with_version};
use skill_finder::database;
use tempfile::tempdir;

#[test]
fn schema_five_database_opens_and_exposes_the_agent_column() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("index.sqlite");
    write(
        &path,
        &[
            Row::global("review", vec![1.0, 0.0]),
            Row::agent("review", "claude", vec![0.0, 1.0]),
        ],
    );
    let (records, _, _) = database::open(&path).unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].agent, None);
    assert_eq!(records[1].agent.as_deref(), Some("claude"));
}

#[test]
fn schema_four_database_is_rejected_with_the_version_five_message() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("index.sqlite");
    write_with_version(&path, &[Row::global("review", vec![1.0, 0.0])], 4);
    let error = database::open(&path).err().unwrap();
    assert_eq!(
        error,
        format!(
            "The selected database at {0} uses application schema version 4, but this finder requires version 5. Rebuild it by running: skill-finder rebuild --index-path \"{0}\". If the database schema is newer, update skill-finder instead.",
            path.display()
        )
    );
}

#[test]
fn schema_six_database_is_rejected_as_unsupported() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("index.sqlite");
    write_with_version(&path, &[Row::global("review", vec![1.0, 0.0])], 6);
    let error = database::open(&path).err().unwrap();
    assert!(error.contains("schema version 6"), "{error}");
    assert!(error.contains("requires version 5"), "{error}");
}

#[test]
fn schema_five_database_without_the_agent_column_is_invalid() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("index.sqlite");
    write_with_version(&path, &[Row::global("review", vec![1.0, 0.0])], 4);
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch("PRAGMA user_version=5").unwrap();
    drop(c);
    let error = database::open(&path).err().unwrap();
    assert!(error.contains("invalid metadata"), "{error}");
}

#[test]
fn agent_value_that_is_not_a_valid_agent_name_is_an_invalid_record() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("index.sqlite");
    write(&path, &[Row::agent("review", "claude", vec![1.0, 0.0])]);
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute("UPDATE skills SET agent='Bad Name'", []).unwrap();
    drop(c);
    let error = database::open(&path).err().unwrap();
    assert!(error.contains("invalid skill records"), "{error}");
}

#[test]
fn opening_a_schema_five_database_leaves_no_companion_files() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("index.sqlite");
    write(&path, &[Row::global("review", vec![1.0, 0.0])]);
    drop(database::open(&path).unwrap());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}
