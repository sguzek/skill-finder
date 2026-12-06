use skill_finder::i18n::{Arg, Localizer};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;

const ENGLISH_TEXT: &str = "No skill index was found at";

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

    fn write_config(&self, name: &str, text: &str) -> PathBuf {
        let path = self.directory.path().join(name);
        fs::write(&path, text).expect("write the config");
        path
    }

    /// Runs `list` with no index in the skills root with the given language sources.
    fn list(&self, env: Option<&str>, config: &Path, extra: &[&str]) -> Output {
        let mut command = Command::new(&self.binary);
        command
            .arg("list")
            .arg("--config")
            .arg(config)
            .args(extra)
            .env_remove("SKILL_FINDER_LANG")
            .env_remove("SKILL_ROOT")
            .stdin(Stdio::null());
        if let Some(value) = env {
            command.env("SKILL_FINDER_LANG", value);
        }
        command.output().expect("the binary should start")
    }

    fn plain_config(&self) -> PathBuf {
        self.write_config("plain.toml", "")
    }
}

fn everything(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn assert_polish(fixture: &Fixture, english: &Output, polish: &Output) {
    let (english_text, polish_text) = (everything(english), everything(polish));
    assert_ne!(english_text, polish_text);
    assert!(english_text.contains(ENGLISH_TEXT), "{english_text}");
    assert!(!polish_text.contains(ENGLISH_TEXT), "{polish_text}");
    let path = fixture.missing_index.to_string_lossy();
    assert!(polish_text.contains(path.as_ref()), "{polish_text}");
    assert_eq!(english.status.code(), polish.status.code());
}

#[test]
fn polish_selects_the_catalogue_by_flag() {
    let fixture = Fixture::new();
    let config = fixture.plain_config();
    let english = fixture.list(None, &config, &["--lang", "en"]);
    let polish = fixture.list(None, &config, &["--lang", "pl"]);
    assert_polish(&fixture, &english, &polish);
}

#[test]
fn environment_and_config_select_polish() {
    let fixture = Fixture::new();
    let plain = fixture.plain_config();
    let english = fixture.list(None, &plain, &["--lang", "en"]);
    let by_env = fixture.list(Some("pl"), &plain, &[]);
    assert_polish(&fixture, &english, &by_env);
    let polish_config = fixture.write_config("polish.toml", "[output]\nlanguage = \"pl\"\n");
    let by_config = fixture.list(None, &polish_config, &[]);
    assert_polish(&fixture, &english, &by_config);
}

#[test]
fn the_flag_beats_the_environment_for_polish() {
    let fixture = Fixture::new();
    let config = fixture.plain_config();
    let output = fixture.list(Some("pl"), &config, &["--lang", "en"]);
    let text = everything(&output);
    assert!(text.contains(ENGLISH_TEXT), "{text}");
}

#[test]
fn the_environment_beats_the_config_for_polish() {
    let fixture = Fixture::new();
    let config = fixture.write_config("polish.toml", "[output]\nlanguage = \"pl\"\n");
    let output = fixture.list(Some("en"), &config, &[]);
    let text = everything(&output);
    assert!(text.contains(ENGLISH_TEXT), "{text}");
}

#[test]
fn unknown_language_falls_back_to_english_with_one_warning() {
    let fixture = Fixture::new();
    let config = fixture.plain_config();
    let text = everything(&fixture.list(None, &config, &["--lang", "xx"]));
    assert_eq!(text.matches("Warning").count(), 1, "{text}");
    assert!(text.contains(ENGLISH_TEXT), "{text}");
}

#[test]
fn a_new_language_needs_no_rebuild() {
    let fixture = Fixture::new();
    let locales = fixture.directory.path().join("locales");
    fs::create_dir(&locales).expect("create locales");
    fs::write(
        locales.join("errors.xx.ftl"),
        "err-no-index = XX-NO-INDEX { $path }\n",
    )
    .expect("write the catalogue");
    let config = fixture.plain_config();
    let text = everything(&fixture.list(None, &config, &["--lang", "xx"]));
    let path = fixture.missing_index.to_string_lossy();
    assert!(text.contains(&format!("XX-NO-INDEX {path}")), "{text}");
    assert!(!text.contains("Warning"), "{text}");
    assert!(text.contains("Failed: "), "{text}");
}

fn polish(id: &str, count: i64, name: &str) -> String {
    Localizer::new("pl", None).render(id, &[(name, Arg::int(count))])
}

fn assert_forms(id: &str, name: &str, cases: &[(i64, &str)]) {
    for (count, expected) in cases {
        let actual = polish(id, *count, name);
        assert_eq!(&actual, expected, "{id} with {count}");
    }
}

#[test]
fn skill_count_uses_polish_plural_forms() {
    let id = skill_finder::i18n::msg::MIGRATE_SKILL_COUNT;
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
    let text = Localizer::new("pl", None).render("main-answer-yes", &[]);
    let words: Vec<&str> = text.split_whitespace().collect();
    for word in ["tak", "t", "y", "yes"] {
        assert!(words.contains(&word), "{word} missing in {text}");
    }
}
