use skill_finder::i18n::{Arg, Localizer};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;

const ENGLISH_TEXT: &str = "No skill index was found at";

/// The Polish catalogue is not shipped. It lives in `translations/` and is installed here the way a
/// user installs any language: a file in a `locales` folder beside the executable.
const POLISH_CATALOGUE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/translations/skill-finder.pl.ftl"
);

struct Fixture {
    directory: TempDir,
    binary: PathBuf,
    missing_index: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let directory = TempDir::new().expect("a temporary folder");
        let binary = directory
            .path()
            .join(format!("skill-finder{}", std::env::consts::EXE_SUFFIX));
        fs::copy(env!("CARGO_BIN_EXE_skill-finder"), &binary).expect("copy the binary");
        let missing_index = directory.path().join("skill-finder.index.sqlite");
        Self {
            directory,
            binary,
            missing_index,
        }
    }

    fn locales(&self) -> PathBuf {
        let locales = self.directory.path().join("locales");
        fs::create_dir_all(&locales).expect("create locales");
        locales
    }

    fn install_polish(&self) {
        fs::copy(POLISH_CATALOGUE, self.locales().join("skill-finder.pl.ftl"))
            .expect("copy the Polish catalogue");
    }

    fn config_for(&self, language: &str) -> PathBuf {
        let path = self.directory.path().join(format!("{language}.toml"));
        fs::write(&path, format!("[output]\nlanguage = \"{language}\"\n"))
            .expect("write the config");
        path
    }

    /// Runs `list` with no index in the skills root, using the given configuration file.
    fn list(&self, config: &Path) -> Output {
        Command::new(&self.binary)
            .arg("list")
            .arg("--config")
            .arg(config)
            .env_remove("SKILL_ROOT")
            .stdin(Stdio::null())
            .output()
            .expect("the binary should start")
    }
}

fn everything(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn polish_is_selected_by_the_configuration_once_its_file_is_installed() {
    let fixture = Fixture::new();
    fixture.install_polish();
    let english = fixture.list(&fixture.config_for("en"));
    let polish = fixture.list(&fixture.config_for("pl"));
    let (english_text, polish_text) = (everything(&english), everything(&polish));
    assert!(english_text.contains(ENGLISH_TEXT), "{english_text}");
    assert!(!polish_text.contains(ENGLISH_TEXT), "{polish_text}");
    let path = fixture.missing_index.to_string_lossy();
    assert!(polish_text.contains(path.as_ref()), "{polish_text}");
    assert_eq!(english.status.code(), polish.status.code());
}

#[test]
fn without_the_polish_file_the_utility_falls_back_to_english_with_one_warning() {
    let fixture = Fixture::new();
    let text = everything(&fixture.list(&fixture.config_for("pl")));
    assert_eq!(text.matches("Warning").count(), 1, "{text}");
    assert!(text.contains(ENGLISH_TEXT), "{text}");
}

#[test]
fn a_new_language_needs_no_rebuild() {
    let fixture = Fixture::new();
    fs::write(
        fixture.locales().join("skill-finder.xx.ftl"),
        "errors-no-index = XX-NO-INDEX { $path }\n",
    )
    .expect("write the catalogue");
    let text = everything(&fixture.list(&fixture.config_for("xx")));
    let path = fixture.missing_index.to_string_lossy();
    assert!(text.contains(&format!("XX-NO-INDEX {path}")), "{text}");
    assert!(!text.contains("Warning"), "{text}");
    assert!(text.contains("Failed: "), "{text}");
}

fn translations() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/translations"))
}

fn polish(id: &str, count: i64, name: &str) -> String {
    Localizer::new("pl", Some(translations())).render(id, &[(name, Arg::int(count))])
}

fn assert_forms(id: &str, name: &str, cases: &[(i64, &str)]) {
    for (count, expected) in cases {
        let actual = polish(id, *count, name);
        assert_eq!(&actual, expected, "{id} with {count}");
    }
}

#[test]
fn skill_count_uses_polish_plural_forms() {
    let id = skill_finder::i18n::msg::MIGRATE_REPORT_TEXT_SKILL_COUNT;
    let cases = [
        (1, "1 umiejętność"),
        (2, "2 umiejętności"),
        (4, "4 umiejętności"),
        (5, "5 umiejętności"),
        (12, "12 umiejętności"),
        (22, "22 umiejętności"),
        (25, "25 umiejętności"),
        (112, "112 umiejętności"),
    ];
    assert_forms(id, "count", &cases);
}

#[test]
fn minute_ages_use_polish_plural_forms() {
    let cases = [
        (1, "1 minutę temu"),
        (2, "2 minuty temu"),
        (4, "4 minuty temu"),
        (5, "5 minut temu"),
        (12, "12 minut temu"),
        (22, "22 minuty temu"),
        (25, "25 minut temu"),
        (112, "112 minut temu"),
    ];
    assert_forms("maintenance-age-minutes", "amount", &cases);
}

#[test]
fn hour_ages_use_polish_plural_forms() {
    let cases = [
        (1, "1 godzinę temu"),
        (2, "2 godziny temu"),
        (5, "5 godzin temu"),
        (12, "12 godzin temu"),
        (22, "22 godziny temu"),
        (112, "112 godzin temu"),
    ];
    assert_forms("maintenance-age-hours", "amount", &cases);
}

#[test]
fn second_ages_use_polish_plural_forms() {
    let cases = [
        (1, "1 sekundę temu"),
        (2, "2 sekundy temu"),
        (5, "5 sekund temu"),
        (12, "12 sekund temu"),
        (22, "22 sekundy temu"),
        (112, "112 sekund temu"),
    ];
    assert_forms("maintenance-age-seconds", "amount", &cases);
}

#[test]
fn day_ages_use_polish_plural_forms() {
    let cases = [
        (1, "1 dzień temu"),
        (2, "2 dni temu"),
        (5, "5 dni temu"),
        (12, "12 dni temu"),
        (22, "22 dni temu"),
        (112, "112 dni temu"),
    ];
    assert_forms("maintenance-age-days", "amount", &cases);
}

#[test]
fn answer_words_include_polish_yes() {
    let text = Localizer::new("pl", Some(translations())).render("main-answer-yes", &[]);
    let words: Vec<&str> = text.split_whitespace().collect();
    for word in ["tak", "t", "y", "yes"] {
        assert!(words.contains(&word), "{word} missing in {text}");
    }
}
