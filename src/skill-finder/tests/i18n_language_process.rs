use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;

const WARNING: &str = "Warning: Language \"xx\" is not available, so English is used.";

struct Fixture {
    _directory: TempDir,
    binary: PathBuf,
    missing_index: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let directory = TempDir::new().unwrap();
        let binary = directory
            .path()
            .join(format!("skill-finder{}", std::env::consts::EXE_SUFFIX));
        fs::copy(env!("CARGO_BIN_EXE_skill-finder"), &binary).unwrap();
        let missing_index = directory.path().join("missing.sqlite");
        Self {
            _directory: directory,
            binary,
            missing_index,
        }
    }

    /// Runs `list` against an index that does not exist; `language` is the
    /// value of `SKILL_FINDER_LANG`.
    fn list(&self, language: &str, extra: &[&str]) -> Output {
        Command::new(&self.binary)
            .arg("list")
            .arg("--index-path")
            .arg(&self.missing_index)
            .args(extra)
            .env("SKILL_FINDER_LANG", language)
            .stdin(Stdio::null())
            .output()
            .expect("the skill-finder binary should start")
    }

    fn help(&self, language: &str, extra: &[&str]) -> Output {
        Command::new(&self.binary)
            .arg("--help")
            .args(extra)
            .env("SKILL_FINDER_LANG", language)
            .stdin(Stdio::null())
            .output()
            .expect("the skill-finder binary should start")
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
fn an_unsupported_flag_language_warns_once_and_output_stays_english() {
    let fixture = Fixture::new();
    let output = fixture.list("en", &["--lang", "xx"]);
    let text = everything(&output);
    assert_eq!(text.matches(WARNING).count(), 1, "{text}");
    assert!(text.contains("Failed: "), "{text}");
}

#[test]
fn an_unsupported_environment_language_warns_once_and_output_stays_english() {
    let fixture = Fixture::new();
    let output = fixture.list("xx", &[]);
    let text = everything(&output);
    assert_eq!(text.matches(WARNING).count(), 1, "{text}");
    assert!(text.contains("Failed: "), "{text}");
}

#[test]
fn the_flag_beats_the_environment() {
    let fixture = Fixture::new();
    let text = everything(&fixture.list("xx", &["--lang", "en"]));
    assert!(!text.contains("Warning"), "{text}");
}

#[test]
fn a_supported_language_gives_no_warning() {
    let fixture = Fixture::new();
    let text = everything(&fixture.list("en", &["--lang", "en"]));
    assert!(!text.contains("Warning"), "{text}");
}

#[test]
fn help_warns_once_for_an_unsupported_flag_language() {
    let fixture = Fixture::new();
    let text = everything(&fixture.help("en", &["--lang=xx"]));
    assert_eq!(text.matches(WARNING).count(), 1, "{text}");
    assert!(text.contains("--lang"), "{text}");
}
