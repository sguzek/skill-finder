use skill_finder::indexing as skill_indexer;

use skill_indexer::logging::Logger;
use std::{fs, path::Path};
use tempfile::tempdir;

fn logger(root: &Path) -> Logger {
    Logger::new(&root.join(".index").join("data"))
}

#[test]
fn writes_timestamped_lines_with_optional_path() {
    // Each record carries UTC time, severity, and the optional skill path.
    let dir = tempdir().unwrap();
    let logger = logger(dir.path());
    logger
        .write("WARN", Some("nested/SKILL.md"), "invalid metadata")
        .unwrap();
    logger.write("INFO", None, "BUILD START").unwrap();
    let text = fs::read_to_string(logger.path()).unwrap();
    assert!(text.contains(" [WARN] nested/SKILL.md: invalid metadata\n"));
    assert!(text.contains(" [INFO] BUILD START\n"));
    assert!(text.lines().all(|line| line.contains("Z [")));
}

#[test]
fn counts_warnings_only_in_latest_completed_build_across_rotations() {
    // A completed build's markers and warnings may be distributed over rotated files.
    let dir = tempdir().unwrap();
    let logger = logger(dir.path());
    fs::create_dir_all(logger.path().parent().unwrap()).unwrap();
    fs::write(
        logger.path().with_file_name("index.log.3"),
        "2026-01-01T00:00:00Z [INFO] BUILD START\n2026-01-01T00:00:01Z [WARN] old\n",
    )
    .unwrap();
    fs::write(logger.path().with_file_name("index.log.2"), "2026-01-01T00:00:02Z [INFO] BUILD COMPLETE\n2026-01-01T00:00:03Z [INFO] BUILD START\n2026-01-01T00:00:04Z [WARN] first\n").unwrap();
    fs::write(logger.path().with_file_name("index.log.1"), "2026-01-01T00:00:05Z [WARN] second\n2026-01-01T00:00:06Z [INFO] BUILD COMPLETE\n2026-01-01T00:00:07Z [INFO] BUILD START\n2026-01-01T00:00:08Z [WARN] failed run\n2026-01-01T00:00:09Z [INFO] BUILD FAILED\n").unwrap();
    fs::write(logger.path(), "").unwrap();
    assert_eq!(logger.completed_warnings().unwrap(), 2);
}

#[test]
fn ignores_warnings_until_a_build_completes() {
    // Incomplete or failed later runs do not displace the last completed build.
    let dir = tempdir().unwrap();
    let logger = logger(dir.path());
    logger.write("INFO", None, "BUILD START").unwrap();
    logger.write("WARN", None, "valid nested skill").unwrap();
    logger.write("INFO", None, "BUILD COMPLETE").unwrap();
    logger.write("INFO", None, "BUILD START").unwrap();
    logger.write("WARN", None, "failed build warning").unwrap();
    logger.write("INFO", None, "BUILD FAILED").unwrap();
    logger
        .write("WARN", None, "validate warning outside build")
        .unwrap();
    assert_eq!(logger.completed_warnings().unwrap(), 1);
}

#[test]
fn rotation_keeps_three_archives_and_starts_new_log() {
    // Oversized logs rotate before the next write, retaining only three generations.
    let dir = tempdir().unwrap();
    let logger = logger(dir.path());
    fs::create_dir_all(logger.path().parent().unwrap()).unwrap();
    fs::write(logger.path(), vec![b'x'; 10_485_761]).unwrap();
    for (suffix, content) in [(".1", "one"), (".2", "two"), (".3", "three")] {
        fs::write(
            logger.path().with_file_name(format!("index.log{suffix}")),
            content,
        )
        .unwrap();
    }
    logger.write("INFO", None, "after rotation").unwrap();
    assert_eq!(
        fs::read_to_string(logger.path().with_file_name("index.log.3")).unwrap(),
        "two"
    );
    assert_eq!(
        fs::read_to_string(logger.path().with_file_name("index.log.2")).unwrap(),
        "one"
    );
    assert_eq!(
        fs::read_to_string(logger.path().with_file_name("index.log.1"))
            .unwrap()
            .len(),
        10_485_761
    );
    assert!(
        fs::read_to_string(logger.path())
            .unwrap()
            .contains("after rotation")
    );
}

#[test]
fn does_not_rotate_at_exact_size_limit() {
    // The documented strict greater-than threshold preserves a log exactly at 10 MiB.
    let dir = tempdir().unwrap();
    let logger = logger(dir.path());
    fs::create_dir_all(logger.path().parent().unwrap()).unwrap();
    fs::write(logger.path(), vec![b'x'; 10_485_760]).unwrap();
    logger.write("INFO", None, "at threshold").unwrap();
    assert!(!logger.path().with_file_name("index.log.1").exists());
    assert!(
        fs::read_to_string(logger.path())
            .unwrap()
            .ends_with("[INFO] at threshold\n")
    );
}

#[test]
fn malformed_utf8_is_reported() {
    // Corrupt log bytes return an error instead of appearing to contain no warnings.
    let dir = tempdir().unwrap();
    let logger = logger(dir.path());
    fs::create_dir_all(logger.path().parent().unwrap()).unwrap();
    fs::write(logger.path(), [0xff, 0xfe]).unwrap();
    assert!(
        logger
            .completed_warnings()
            .unwrap_err()
            .contains("index.log")
    );
}

#[test]
fn logger_path_is_under_index_data() {
    // The diagnostic file stays in the indexer's data directory.
    let dir = tempdir().unwrap();
    let logger = logger(dir.path());
    assert!(logger.path().ends_with(Path::new(".index/data/index.log")));
}
