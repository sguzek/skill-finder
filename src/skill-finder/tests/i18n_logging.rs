//! The log markers are machine contracts and do not depend on the language.

use skill_finder::i18n::{self, Localizer};
use skill_finder::indexing::logging::Logger;

#[test]
fn build_markers_count_warnings_with_english_localizer() {
    i18n::init_with(Localizer::new("en", None));
    let dir = tempfile::tempdir().unwrap();
    let logger = Logger::new(dir.path());
    logger.write("INFO", None, "BUILD START").unwrap();
    logger.write("WARN", Some("a/SKILL.md"), "first").unwrap();
    logger.write("WARN", Some("b/SKILL.md"), "second").unwrap();
    logger.write("INFO", None, "BUILD COMPLETE").unwrap();
    assert_eq!(logger.completed_warnings().unwrap(), 2);
}

#[test]
fn invalid_severity_and_invalid_utf8_texts() {
    i18n::init_with(Localizer::new("en", None));
    let dir = tempfile::tempdir().unwrap();
    let logger = Logger::new(dir.path());
    assert_eq!(
        logger.write("FATAL", None, "x").unwrap_err(),
        "Cannot write index log: severity \"FATAL\" is invalid; use INFO, WARN, or ERROR."
    );
    std::fs::write(logger.path(), [0xff, 0xfe]).unwrap();
    assert_eq!(
        logger.completed_warnings().unwrap_err(),
        format!(
            "Cannot read index log {}: it contains invalid UTF-8; inspect or replace the damaged log file.",
            logger.path().display()
        )
    );
}
