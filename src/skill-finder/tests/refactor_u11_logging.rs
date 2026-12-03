use skill_finder::indexing as skill_indexer;

use skill_indexer::logging::Logger;
use std::{fs, path::Path};
use tempfile::tempdir;

fn logger(root: &Path) -> Logger {
    Logger::new(&root.join(".index").join("data"))
}

fn write_text(logger: &Logger, text: &str) {
    fs::create_dir_all(logger.path().parent().unwrap()).unwrap();
    fs::write(logger.path(), text).unwrap();
}

#[test]
fn reading_a_build_count_with_no_log_files_gives_zero() {
    let dir = tempdir().unwrap();
    let logger = logger(dir.path());
    assert_eq!(logger.completed_warnings().unwrap(), 0);
}

#[test]
fn a_log_path_that_cannot_be_read_reports_the_read_error() {
    let dir = tempdir().unwrap();
    let logger = logger(dir.path());
    fs::create_dir_all(logger.path()).unwrap();
    let err = logger.completed_warnings().unwrap_err();
    assert!(err.starts_with("Cannot read log at "), "{err}");
}

#[test]
fn a_second_build_start_resets_the_warning_count() {
    let dir = tempdir().unwrap();
    let logger = logger(dir.path());
    write_text(
        &logger,
        "x [INFO] BUILD START\nx [WARN] a\nx [INFO] BUILD START\nx [WARN] b\nx [INFO] BUILD COMPLETE\n",
    );
    assert_eq!(logger.completed_warnings().unwrap(), 1);
}

#[test]
fn a_failed_build_does_not_count_its_later_warnings() {
    let dir = tempdir().unwrap();
    let logger = logger(dir.path());
    write_text(
        &logger,
        "x [INFO] BUILD START\nx [WARN] a\nx [INFO] BUILD FAILED\nx [WARN] b\nx [INFO] BUILD COMPLETE\n",
    );
    assert_eq!(logger.completed_warnings().unwrap(), 0);
}

#[test]
fn a_build_complete_without_an_active_build_is_ignored() {
    let dir = tempdir().unwrap();
    let logger = logger(dir.path());
    write_text(
        &logger,
        "x [INFO] BUILD START\nx [WARN] a\nx [INFO] BUILD COMPLETE\nx [INFO] BUILD START\nx [WARN] b\nx [WARN] c\nx [INFO] BUILD FAILED\nx [INFO] BUILD COMPLETE\n",
    );
    assert_eq!(logger.completed_warnings().unwrap(), 1);
}

#[test]
fn a_second_build_complete_after_the_first_one_is_ignored() {
    let dir = tempdir().unwrap();
    let logger = logger(dir.path());
    write_text(
        &logger,
        "x [INFO] BUILD START\nx [WARN] a\nx [INFO] BUILD COMPLETE\nx [WARN] b\nx [INFO] BUILD COMPLETE\n",
    );
    assert_eq!(logger.completed_warnings().unwrap(), 1);
}

#[test]
fn a_rotation_whose_oldest_archive_cannot_be_removed_reports_the_removal() {
    let dir = tempdir().unwrap();
    let logger = logger(dir.path());
    fs::create_dir_all(logger.path().parent().unwrap()).unwrap();
    fs::write(logger.path(), vec![b'x'; 10_485_761]).unwrap();
    let blocked = logger.path().with_file_name("index.log.3");
    fs::create_dir_all(&blocked).unwrap();
    fs::write(blocked.join("child.txt"), b"blocking").unwrap();

    let err = logger.write("INFO", None, "after rotation").unwrap_err();

    assert!(
        err.starts_with("Cannot remove old log rotation at "),
        "{err}"
    );
}

#[test]
fn rotation_with_no_second_archive_moves_only_the_first_archive() {
    let dir = tempdir().unwrap();
    let logger = logger(dir.path());
    fs::create_dir_all(logger.path().parent().unwrap()).unwrap();
    fs::write(logger.path(), vec![b'x'; 10_485_761]).unwrap();
    fs::write(logger.path().with_file_name("index.log.1"), "one").unwrap();

    logger.write("INFO", None, "after rotation").unwrap();

    assert_eq!(
        fs::read_to_string(logger.path().with_file_name("index.log.2")).unwrap(),
        "one"
    );
    assert!(!logger.path().with_file_name("index.log.3").exists());
    assert!(
        fs::read_to_string(logger.path())
            .unwrap()
            .contains("after rotation")
    );
}
