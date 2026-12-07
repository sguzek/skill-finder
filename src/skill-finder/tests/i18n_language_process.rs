use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;

const WARNING: &str = "Warning: Language \"xx\" is not available, so English is used.";

struct Fixture {
    directory: TempDir,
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
            directory,
            binary,
            missing_index,
        }
    }

    /// Runs `list` against an index that does not exist, with `output.language` set to `language`.
    fn list(&self, language: &str) -> Output {
        let config = self.directory.path().join("language.toml");
        fs::write(&config, format!("[output]\nlanguage = \"{language}\"\n")).unwrap();
        Command::new(&self.binary)
            .arg("list")
            .arg("--config")
            .arg(&config)
            .arg("--index-path")
            .arg(&self.missing_index)
            .env_remove("SKILL_ROOT")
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
fn an_unavailable_configured_language_warns_once_and_output_stays_english() {
    let text = everything(&Fixture::new().list("xx"));
    assert_eq!(text.matches(WARNING).count(), 1, "{text}");
    assert!(text.contains("Failed: "), "{text}");
}

#[test]
fn the_shipped_english_language_gives_no_warning() {
    let text = everything(&Fixture::new().list("en"));
    assert!(!text.contains("Warning"), "{text}");
}

#[test]
fn the_language_option_and_environment_variable_are_not_supported() {
    let fixture = Fixture::new();
    let output = Command::new(&fixture.binary)
        .args(["list", "--lang", "pl"])
        .env("SKILL_FINDER_LANG", "pl")
        .stdin(Stdio::null())
        .output()
        .expect("the skill-finder binary should start");
    assert_eq!(output.status.code(), Some(2));
    assert!(everything(&output).contains("`--lang`"));
}
