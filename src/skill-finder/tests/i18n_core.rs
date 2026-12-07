//! Tests for the localization core: rendering, fallbacks and run-time overrides.

use skill_finder::i18n::{self, Arg, Localizer, msg};
use std::fs;

const NO_INDEX_EN: &str =
    "No skill index was found at C:\\x\\a.sqlite. Build one first by running: skill-finder build";

fn path_args() -> [(&'static str, Arg); 1] {
    [("path", Arg::text("C:\\x\\a.sqlite"))]
}

#[test]
fn renders_named_argument_without_bidi_marks() {
    let text = i18n::render(msg::ERRORS_NO_INDEX, &path_args());
    assert_eq!(text, NO_INDEX_EN);
    assert!(!text.contains('\u{2068}'));
}

#[test]
fn unknown_identifier_falls_back_to_the_identifier() {
    assert_eq!(i18n::render("no-such-id", &[]), "no-such-id");
}

#[test]
fn plural_selects_form_by_count() {
    assert_eq!(
        i18n::render(
            msg::MIGRATE_REPORT_TEXT_SKILL_COUNT,
            &[("count", Arg::int(1))]
        ),
        "1 skill"
    );
    assert_eq!(
        i18n::render(
            msg::MIGRATE_REPORT_TEXT_SKILL_COUNT,
            &[("count", Arg::int(3))]
        ),
        "3 skills"
    );
}

#[test]
fn macro_renders_with_and_without_arguments() {
    let path = std::path::Path::new("C:\\x\\a.sqlite");
    assert_eq!(
        i18n::t!(msg::ERRORS_NO_INDEX, path = path.display()),
        NO_INDEX_EN
    );
    assert_eq!(
        i18n::t!(msg::MIGRATE_REPORT_TEXT_SKILL_COUNT, count = 3usize),
        "3 skills"
    );
    assert_eq!(i18n::t!("plain-unknown"), "plain-unknown");
}

#[test]
fn unknown_language_behaves_like_english() {
    let localizer = Localizer::new("xx", None);
    assert_eq!(
        localizer.render(msg::ERRORS_NO_INDEX, &path_args()),
        NO_INDEX_EN
    );
}

#[test]
fn language_code_is_normalized() {
    let localizer = Localizer::new("EN_us.UTF-8", None);
    assert_eq!(
        localizer.render(msg::ERRORS_NO_INDEX, &path_args()),
        NO_INDEX_EN
    );
}

#[test]
fn override_file_replaces_a_message() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("errors.en.ftl"),
        "errors-no-index = Missing { $path }\n",
    )
    .unwrap();
    let localizer = Localizer::new("en", Some(dir.path()));
    assert_eq!(
        localizer.render(msg::ERRORS_NO_INDEX, &path_args()),
        "Missing C:\\x\\a.sqlite"
    );
}

#[test]
fn override_file_adds_a_new_language() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("errors.pl.ftl"),
        "errors-no-index = Brak indeksu { $path }\n",
    )
    .unwrap();
    let localizer = Localizer::new("pl_PL.UTF-8", Some(dir.path()));
    assert_eq!(
        localizer.render(msg::ERRORS_NO_INDEX, &path_args()),
        "Brak indeksu C:\\x\\a.sqlite"
    );
}

#[test]
fn language_missing_a_message_falls_back_to_english() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("errors.xx.ftl"), "other-id = Inny\n").unwrap();
    let localizer = Localizer::new("xx", Some(dir.path()));
    assert_eq!(
        localizer.render(
            msg::MIGRATE_REPORT_TEXT_SKILL_COUNT,
            &[("count", Arg::int(2))]
        ),
        "2 skills"
    );
    assert_eq!(localizer.render("other-id", &[]), "Inny");
}

#[test]
fn broken_override_entries_are_skipped_without_panic() {
    let dir = tempfile::tempdir().unwrap();
    let broken =
        "errors-no-index = { $path\nmigrate-report-text-skill-count = Skills: { $count }\n";
    fs::write(dir.path().join("broken.en.ftl"), broken).unwrap();
    let localizer = Localizer::new("en", Some(dir.path()));
    assert_eq!(
        localizer.render(msg::ERRORS_NO_INDEX, &path_args()),
        NO_INDEX_EN
    );
    assert_eq!(
        localizer.render(
            msg::MIGRATE_REPORT_TEXT_SKILL_COUNT,
            &[("count", Arg::int(2))]
        ),
        "Skills: 2"
    );
}

#[test]
fn init_with_replaces_the_global_localizer() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("errors.en.ftl"), "global-probe = Probe\n").unwrap();
    i18n::init_with(Localizer::new("en", Some(dir.path())));
    assert_eq!(i18n::render("global-probe", &[]), "Probe");
    i18n::init_with(Localizer::new("en", None));
    assert_eq!(i18n::render("global-probe", &[]), "global-probe");
}
