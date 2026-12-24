//! Pins the source precedence and error wording of shared settings resolution.
//!
//! Every case uses a temporary folder and passes SKILL_ROOT explicitly, so the real
//! environment and the real user configuration are never read.

use skill_finder::settings::{self, Resolved};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::{TempDir, tempdir};

/// Marker for a case whose selected configuration file is deliberately not created.
const MISSING: &str = "<missing>";

#[derive(Clone, Copy)]
enum Expect {
    /// Resolution succeeds with these root, index and origin flags.
    Found {
        root: &'static str,
        index: &'static str,
        explicit_index: bool,
        inferred_root: bool,
    },
    /// Resolution fails and the message contains this text.
    Failed(&'static str),
}

struct Case {
    name: &'static str,
    /// TOML for the selected file given by `--config`; `MISSING` leaves the file absent.
    explicit: Option<&'static str>,
    /// TOML for `skill-finder.toml` beside the executable.
    adjacent: Option<&'static str>,
    /// TOML for `skill-finder.local.toml` beside the executable.
    local: Option<&'static str>,
    /// Value passed as SKILL_ROOT; `Some("")` is an empty variable.
    env: Option<&'static str>,
    /// Whether a command-line index is passed.
    cli: bool,
    expect: Expect,
}

const CASES: &[Case] = &[
    Case {
        name: "no settings infer the executable folder and its default index",
        explicit: None,
        adjacent: None,
        local: None,
        env: None,
        cli: false,
        expect: Expect::Found {
            root: "{BIN}",
            index: "{BIN}/skill-finder.index.sqlite",
            explicit_index: false,
            inferred_root: true,
        },
    },
    Case {
        name: "SKILL_ROOT selects the root and the default index",
        explicit: None,
        adjacent: None,
        local: None,
        env: Some("{ENV}"),
        cli: false,
        expect: Expect::Found {
            root: "{ENV}",
            index: "{ENV}/skill-finder.index.sqlite",
            explicit_index: false,
            inferred_root: false,
        },
    },
    Case {
        name: "an empty SKILL_ROOT is rejected",
        explicit: None,
        adjacent: None,
        local: None,
        env: Some(""),
        cli: false,
        expect: Expect::Failed(
            "SKILL_ROOT is empty. Set it to an accessible skills folder or unset the variable.",
        ),
    },
    Case {
        name: "a relative SKILL_ROOT resolves from the invocation directory",
        explicit: None,
        adjacent: None,
        local: None,
        env: Some("relative/skills"),
        cli: false,
        expect: Expect::Found {
            root: "{CWD}/relative/skills",
            index: "{CWD}/relative/skills/skill-finder.index.sqlite",
            explicit_index: false,
            inferred_root: false,
        },
    },
    Case {
        name: "the adjacent skills root applies when nothing higher is set",
        explicit: None,
        adjacent: Some("[skills]\nroot = '{ADJ}'\n"),
        local: None,
        env: None,
        cli: false,
        expect: Expect::Found {
            root: "{ADJ}",
            index: "{ADJ}/skill-finder.index.sqlite",
            explicit_index: false,
            inferred_root: false,
        },
    },
    Case {
        name: "SKILL_ROOT outranks the adjacent skills root",
        explicit: None,
        adjacent: Some("[skills]\nroot = '{ADJ}'\n"),
        local: None,
        env: Some("{ENV}"),
        cli: false,
        expect: Expect::Found {
            root: "{ENV}",
            index: "{ENV}/skill-finder.index.sqlite",
            explicit_index: false,
            inferred_root: false,
        },
    },
    Case {
        name: "a relative adjacent root is rejected",
        explicit: None,
        adjacent: Some("[skills]\nroot = 'relative/skills'\n"),
        local: None,
        env: None,
        cli: false,
        expect: Expect::Failed("skills.root must be an absolute path, but {REL} is relative."),
    },
    Case {
        name: "a non-string adjacent root fails when no higher root is set",
        explicit: None,
        adjacent: Some("[skills]\nroot = 5\n"),
        local: None,
        env: None,
        cli: false,
        expect: Expect::Failed(
            "skills.root must be a string. Correct that setting in the selected configuration file.",
        ),
    },
    Case {
        name: "a non-string adjacent root is ignored when SKILL_ROOT is set",
        explicit: None,
        adjacent: Some("[skills]\nroot = 5\n"),
        local: None,
        env: Some("{ENV}"),
        cli: false,
        expect: Expect::Found {
            root: "{ENV}",
            index: "{ENV}/skill-finder.index.sqlite",
            explicit_index: false,
            inferred_root: false,
        },
    },
    Case {
        name: "the adjacent root reports its error before the adjacent index",
        explicit: None,
        adjacent: Some("[skills]\nroot = 5\n[index]\npath = ''\n"),
        local: None,
        env: None,
        cli: false,
        expect: Expect::Failed("skills.root must be a string."),
    },
    Case {
        name: "a local overlay overrides the adjacent skills root",
        explicit: None,
        adjacent: Some("[skills]\nroot = '{ADJ}'\n"),
        local: Some("[skills]\nroot = '{ROOT}'\n"),
        env: None,
        cli: false,
        expect: Expect::Found {
            root: "{ROOT}",
            index: "{ROOT}/skill-finder.index.sqlite",
            explicit_index: false,
            inferred_root: false,
        },
    },
    Case {
        name: "an adjacent index applies with the inferred root when no root is set",
        explicit: None,
        adjacent: Some("[index]\npath = 'db/a.sqlite'\n"),
        local: None,
        env: None,
        cli: false,
        expect: Expect::Found {
            root: "{BIN}",
            index: "{BIN}/db/a.sqlite",
            explicit_index: true,
            inferred_root: true,
        },
    },
    Case {
        name: "a local overlay index resolves beside the executable",
        explicit: None,
        adjacent: None,
        local: Some("[index]\npath = 'local.sqlite'\n"),
        env: None,
        cli: false,
        expect: Expect::Found {
            root: "{BIN}",
            index: "{BIN}/local.sqlite",
            explicit_index: true,
            inferred_root: true,
        },
    },
    Case {
        name: "an adjacent index is ignored when SKILL_ROOT is set",
        explicit: None,
        adjacent: Some("[index]\npath = 'db/a.sqlite'\n"),
        local: None,
        env: Some("{ENV}"),
        cli: false,
        expect: Expect::Found {
            root: "{ENV}",
            index: "{ENV}/skill-finder.index.sqlite",
            explicit_index: false,
            inferred_root: false,
        },
    },
    Case {
        name: "an adjacent index is ignored when the command line gives an index",
        explicit: None,
        adjacent: Some("[index]\npath = 'db/a.sqlite'\n"),
        local: None,
        env: None,
        cli: true,
        expect: Expect::Found {
            root: "{BIN}",
            index: "{CLI}",
            explicit_index: true,
            inferred_root: true,
        },
    },
    Case {
        name: "an empty adjacent index fails when no higher source applies",
        explicit: None,
        adjacent: Some("[index]\npath = ''\n"),
        local: None,
        env: None,
        cli: false,
        expect: Expect::Failed("index.path is empty."),
    },
    Case {
        name: "an empty adjacent index is ignored when SKILL_ROOT is set",
        explicit: None,
        adjacent: Some("[index]\npath = ''\n"),
        local: None,
        env: Some("{ENV}"),
        cli: false,
        expect: Expect::Found {
            root: "{ENV}",
            index: "{ENV}/skill-finder.index.sqlite",
            explicit_index: false,
            inferred_root: false,
        },
    },
    Case {
        name: "a non-string adjacent index fails when no higher source applies",
        explicit: None,
        adjacent: Some("[index]\npath = 3\n"),
        local: None,
        env: None,
        cli: false,
        expect: Expect::Failed(
            "index.path must be a string. Correct that setting in the selected configuration file.",
        ),
    },
    Case {
        name: "a non-string adjacent index is ignored when SKILL_ROOT is set",
        explicit: None,
        adjacent: Some("[index]\npath = 3\n"),
        local: None,
        env: Some("{ENV}"),
        cli: false,
        expect: Expect::Found {
            root: "{ENV}",
            index: "{ENV}/skill-finder.index.sqlite",
            explicit_index: false,
            inferred_root: false,
        },
    },
    Case {
        name: "a non-string adjacent index is ignored when the command line gives an index",
        explicit: None,
        adjacent: Some("[index]\npath = 3\n"),
        local: None,
        env: None,
        cli: true,
        expect: Expect::Found {
            root: "{BIN}",
            index: "{CLI}",
            explicit_index: true,
            inferred_root: true,
        },
    },
    Case {
        name: "a selected config root outranks SKILL_ROOT",
        explicit: Some("[skills]\nroot = '{CFGROOT}'\n"),
        adjacent: None,
        local: None,
        env: Some("{ENV}"),
        cli: false,
        expect: Expect::Found {
            root: "{CFGROOT}",
            index: "{CFGROOT}/skill-finder.index.sqlite",
            explicit_index: false,
            inferred_root: false,
        },
    },
    Case {
        name: "a selected config root outranks an invalid adjacent root",
        explicit: Some("[skills]\nroot = '{CFGROOT}'\n"),
        adjacent: Some("[skills]\nroot = 5\n"),
        local: None,
        env: None,
        cli: false,
        expect: Expect::Found {
            root: "{CFGROOT}",
            index: "{CFGROOT}/skill-finder.index.sqlite",
            explicit_index: false,
            inferred_root: false,
        },
    },
    Case {
        name: "a selected config root suppresses the adjacent root",
        explicit: Some("[skills]\nroot = '{CFGROOT}'\n"),
        adjacent: Some("[skills]\nroot = '{ADJ}'\n"),
        local: None,
        env: None,
        cli: false,
        expect: Expect::Found {
            root: "{CFGROOT}",
            index: "{CFGROOT}/skill-finder.index.sqlite",
            explicit_index: false,
            inferred_root: false,
        },
    },
    Case {
        name: "an invalid adjacent index is ignored when the selected config sets a root",
        explicit: Some("[skills]\nroot = '{CFGROOT}'\n"),
        adjacent: Some("[index]\npath = ''\n"),
        local: None,
        env: None,
        cli: false,
        expect: Expect::Found {
            root: "{CFGROOT}",
            index: "{CFGROOT}/skill-finder.index.sqlite",
            explicit_index: false,
            inferred_root: false,
        },
    },
    Case {
        name: "a selected config index suppresses an invalid adjacent index",
        explicit: Some("[index]\npath = 'cfg.sqlite'\n"),
        adjacent: Some("[index]\npath = 3\n"),
        local: None,
        env: None,
        cli: false,
        expect: Expect::Found {
            root: "{BIN}",
            index: "{CFG}/cfg.sqlite",
            explicit_index: true,
            inferred_root: true,
        },
    },
    Case {
        name: "an empty adjacent root falls back to the executable folder",
        explicit: None,
        adjacent: Some("[skills]\nroot = \n"),
        local: None,
        env: None,
        cli: false,
        expect: Expect::Found {
            root: "{BIN}",
            index: "{BIN}/skill-finder.index.sqlite",
            explicit_index: false,
            inferred_root: true,
        },
    },
    Case {
        name: "a skills table without a root key leaves the root to the adjacent root",
        explicit: Some("[skills]\nkeep = 1\n"),
        adjacent: Some("[skills]\nroot = '{ADJ}'\n"),
        local: None,
        env: None,
        cli: false,
        expect: Expect::Found {
            root: "{ADJ}",
            index: "{ADJ}/skill-finder.index.sqlite",
            explicit_index: false,
            inferred_root: false,
        },
    },
    Case {
        name: "an index table without a path key keeps the default index",
        explicit: Some("[index]\nother = 1\n"),
        adjacent: None,
        local: None,
        env: None,
        cli: false,
        expect: Expect::Found {
            root: "{BIN}",
            index: "{BIN}/skill-finder.index.sqlite",
            explicit_index: false,
            inferred_root: true,
        },
    },
    Case {
        name: "a selected config root suppresses the adjacent index",
        explicit: Some("[skills]\nroot = '{CFGROOT}'\n"),
        adjacent: Some("[index]\npath = 'db/a.sqlite'\n"),
        local: None,
        env: None,
        cli: false,
        expect: Expect::Found {
            root: "{CFGROOT}",
            index: "{CFGROOT}/skill-finder.index.sqlite",
            explicit_index: false,
            inferred_root: false,
        },
    },
    Case {
        name: "a selected config index resolves beside the selected file",
        explicit: Some("[skills]\nroot = '{ROOT}'\n[index]\npath = 'db/custom.sqlite'\n"),
        adjacent: None,
        local: None,
        env: None,
        cli: false,
        expect: Expect::Found {
            root: "{ROOT}",
            index: "{CFG}/db/custom.sqlite",
            explicit_index: true,
            inferred_root: false,
        },
    },
    Case {
        name: "a selected config absolute index keeps its path",
        explicit: Some("[index]\npath = '{TEMP}/absolute.sqlite'\n"),
        adjacent: None,
        local: None,
        env: None,
        cli: false,
        expect: Expect::Found {
            root: "{BIN}",
            index: "{TEMP}/absolute.sqlite",
            explicit_index: true,
            inferred_root: true,
        },
    },
    Case {
        name: "a selected config index outranks an adjacent index",
        explicit: Some("[index]\npath = 'cfg/index.sqlite'\n"),
        adjacent: Some("[index]\npath = 'adj.sqlite'\n"),
        local: None,
        env: None,
        cli: false,
        expect: Expect::Found {
            root: "{BIN}",
            index: "{CFG}/cfg/index.sqlite",
            explicit_index: true,
            inferred_root: true,
        },
    },
    Case {
        name: "a selected config index is ignored when the command line gives an index",
        explicit: Some("[index]\npath = 'x.sqlite'\n"),
        adjacent: None,
        local: None,
        env: None,
        cli: true,
        expect: Expect::Found {
            root: "{BIN}",
            index: "{CLI}",
            explicit_index: true,
            inferred_root: true,
        },
    },
    Case {
        name: "an empty selected index is ignored when the command line gives an index",
        explicit: Some("[index]\npath = ''\n"),
        adjacent: None,
        local: None,
        env: None,
        cli: true,
        expect: Expect::Found {
            root: "{BIN}",
            index: "{CLI}",
            explicit_index: true,
            inferred_root: true,
        },
    },
    Case {
        name: "an empty selected index fails",
        explicit: Some("[index]\npath = ''\n"),
        adjacent: None,
        local: None,
        env: None,
        cli: false,
        expect: Expect::Failed(
            "index.path is empty. Set it to an index file path in the selected configuration file, or remove the setting to use the default.",
        ),
    },
    Case {
        name: "a whitespace-only selected index fails",
        explicit: Some("[index]\npath = '   '\n"),
        adjacent: None,
        local: None,
        env: None,
        cli: false,
        expect: Expect::Failed("index.path is empty."),
    },
    Case {
        name: "an empty selected index reports its error before a relative SKILL_ROOT",
        explicit: Some("[index]\npath = ''\n"),
        adjacent: None,
        local: None,
        env: Some("relative/skills"),
        cli: false,
        expect: Expect::Failed("index.path is empty."),
    },
    Case {
        name: "an empty selected root falls back to SKILL_ROOT",
        explicit: Some("[skills]\nroot = \n"),
        adjacent: None,
        local: None,
        env: Some("{ENV}"),
        cli: false,
        expect: Expect::Found {
            root: "{ENV}",
            index: "{ENV}/skill-finder.index.sqlite",
            explicit_index: false,
            inferred_root: false,
        },
    },
    Case {
        name: "a blank selected root masks the adjacent root",
        explicit: Some("[skills]\nroot = \n"),
        adjacent: Some("[skills]\nroot = '{ADJ}'\n"),
        local: None,
        env: None,
        cli: false,
        expect: Expect::Found {
            root: "{BIN}",
            index: "{BIN}/skill-finder.index.sqlite",
            explicit_index: false,
            inferred_root: true,
        },
    },
    Case {
        name: "an empty selected root with no other root infers the executable folder",
        explicit: Some("[skills]\nroot = \n"),
        adjacent: None,
        local: None,
        env: None,
        cli: false,
        expect: Expect::Found {
            root: "{BIN}",
            index: "{BIN}/skill-finder.index.sqlite",
            explicit_index: false,
            inferred_root: true,
        },
    },
    Case {
        name: "a relative selected root is rejected",
        explicit: Some("[skills]\nroot = 'relative/skills'\n"),
        adjacent: None,
        local: None,
        env: None,
        cli: false,
        expect: Expect::Failed("skills.root must be an absolute path, but {REL} is relative."),
    },
    Case {
        name: "a non-string selected root fails",
        explicit: Some("[skills]\nroot = 5\n"),
        adjacent: None,
        local: None,
        env: None,
        cli: false,
        expect: Expect::Failed(
            "skills.root must be a string. Correct that setting in the selected configuration file.",
        ),
    },
    Case {
        name: "a selected skills value that is not a table fails",
        explicit: Some("skills = 'x'\n"),
        adjacent: None,
        local: None,
        env: None,
        cli: false,
        expect: Expect::Failed(
            "skills.root must be in a table. Correct that section in the selected configuration file.",
        ),
    },
    Case {
        name: "a selected skills value that is not a table fails even with a command-line index",
        explicit: Some("skills = 'x'\n"),
        adjacent: None,
        local: None,
        env: None,
        cli: true,
        expect: Expect::Failed("skills.root must be in a table."),
    },
    Case {
        name: "a non-string selected index fails",
        explicit: Some("[index]\npath = 3\n"),
        adjacent: None,
        local: None,
        env: None,
        cli: false,
        expect: Expect::Failed(
            "index.path must be a string. Correct that setting in the selected configuration file.",
        ),
    },
    Case {
        name: "a selected index that is not a table fails",
        explicit: Some("index = 'x'\n"),
        adjacent: None,
        local: None,
        env: None,
        cli: false,
        expect: Expect::Failed(
            "index.path must be in a table. Correct that section in the selected configuration file.",
        ),
    },
    Case {
        name: "a missing selected file fails with the selected-file wording",
        explicit: Some(MISSING),
        adjacent: None,
        local: None,
        env: None,
        cli: false,
        expect: Expect::Failed(
            "The explicitly selected configuration file {SELECTED} cannot be read.",
        ),
    },
    Case {
        name: "a malformed selected file fails with its path",
        explicit: Some("[skills]\nroot = 'x'\nbroken line\n"),
        adjacent: None,
        local: None,
        env: None,
        cli: false,
        expect: Expect::Failed("The configuration file {SELECTED} cannot be read: "),
    },
    Case {
        name: "a malformed adjacent file fails with its path",
        explicit: None,
        adjacent: Some("[skills\n"),
        local: None,
        env: None,
        cli: false,
        expect: Expect::Failed("The configuration file {ADJFILE} cannot be read: "),
    },
    Case {
        name: "a malformed local overlay fails with its path",
        explicit: None,
        adjacent: None,
        local: Some("[skills\n"),
        env: None,
        cli: false,
        expect: Expect::Failed("The configuration file {LOCALFILE} cannot be read: "),
    },
    Case {
        name: "a selected config table error comes before a relative SKILL_ROOT",
        explicit: Some("skills = 'x'\n"),
        adjacent: None,
        local: None,
        env: Some("relative/skills"),
        cli: false,
        expect: Expect::Failed("skills.root must be in a table."),
    },
];

/// Replacement text for each placeholder used in case definitions.
fn placeholders(temp: &Path) -> Vec<(&'static str, String)> {
    let bin = temp.join("install").join("bin");
    vec![
        (
            "{CWD}",
            std::env::current_dir().unwrap().display().to_string(),
        ),
        ("{BIN}", bin.display().to_string()),
        ("{ROOT}", temp.join("skills").display().to_string()),
        ("{ENV}", temp.join("environment").display().to_string()),
        ("{ADJ}", temp.join("adjacent-skills").display().to_string()),
        (
            "{CFGROOT}",
            temp.join("config-skills").display().to_string(),
        ),
        ("{CFG}", temp.join("config").display().to_string()),
        (
            "{CLI}",
            temp.join("cli").join("chosen.sqlite").display().to_string(),
        ),
        ("{TEMP}", temp.display().to_string()),
        ("{REL}", "relative/skills".to_string()),
        (
            "{SELECTED}",
            temp.join("config")
                .join("selected.toml")
                .display()
                .to_string(),
        ),
        (
            "{ADJFILE}",
            bin.join("skill-finder.toml").display().to_string(),
        ),
        (
            "{LOCALFILE}",
            bin.join("skill-finder.local.toml").display().to_string(),
        ),
    ]
}

fn expand(text: &str, places: &[(&'static str, String)]) -> String {
    places.iter().fold(text.to_string(), |acc, (key, value)| {
        acc.replace(key, value)
    })
}

/// Create the fixture files for a case and run resolution once.
fn outcome(case: &Case) -> (TempDir, Result<Resolved, String>) {
    let temp = tempdir().unwrap();
    let places = placeholders(temp.path());
    let bin = temp.path().join("install").join("bin");
    let binary = bin.join("skill-finder.exe");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(temp.path().join("config")).unwrap();
    let selected = temp.path().join("config").join("selected.toml");
    if let Some(text) = case.explicit
        && text != MISSING
    {
        fs::write(&selected, expand(text, &places)).unwrap();
    }
    if let Some(text) = case.adjacent {
        fs::write(bin.join("skill-finder.toml"), expand(text, &places)).unwrap();
    }
    if let Some(text) = case.local {
        fs::write(bin.join("skill-finder.local.toml"), expand(text, &places)).unwrap();
    }
    let env = case.env.map(|text| expand(text, &places));
    let explicit_path = case.explicit.map(|_| selected.clone());
    let cli_path = case
        .cli
        .then(|| temp.path().join("cli").join("chosen.sqlite"));
    let result = settings::load(
        &binary,
        env.as_deref(),
        explicit_path.as_deref(),
        cli_path.as_deref(),
    );
    (temp, result)
}

/// Compare one case with its expected outcome and describe the first mismatch.
fn check(case: &Case) -> Result<(), String> {
    let (temp, result) = outcome(case);
    let places = placeholders(temp.path());
    match (case.expect, result) {
        (
            Expect::Found {
                root,
                index,
                explicit_index,
                inferred_root,
            },
            Ok(found),
        ) => {
            let expected_root = PathBuf::from(expand(root, &places));
            let expected_index = PathBuf::from(expand(index, &places));
            if found.root != expected_root {
                return Err(format!(
                    "{}: root {:?}, expected {:?}",
                    case.name, found.root, expected_root
                ));
            }
            if found.index_path != expected_index {
                return Err(format!(
                    "{}: index {:?}, expected {:?}",
                    case.name, found.index_path, expected_index
                ));
            }
            if found.explicit_index != explicit_index || found.inferred_root != inferred_root {
                return Err(format!(
                    "{}: explicit_index {}, inferred_root {}",
                    case.name, found.explicit_index, found.inferred_root
                ));
            }
            Ok(())
        }
        (Expect::Failed(text), Err(message)) => {
            let wanted = expand(text, &places);
            if message.contains(&wanted) {
                Ok(())
            } else {
                Err(format!(
                    "{}: error {:?}, expected {:?}",
                    case.name, message, wanted
                ))
            }
        }
        (Expect::Found { .. }, Err(message)) => Err(format!(
            "{}: expected success, got error {:?}",
            case.name, message
        )),
        (Expect::Failed(text), Ok(found)) => Err(format!(
            "{}: expected error containing {:?}, got root {:?}",
            case.name, text, found.root
        )),
    }
}

#[test]
fn precedence_table_matches_the_documented_source_order() {
    // Each source outranks the ones below it; empty values fall through; every error keeps its wording.
    let failures: Vec<String> = CASES.iter().filter_map(|case| check(case).err()).collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn resolved_values_drop_location_keys_and_keep_other_settings() {
    // Location keys are consumed by resolution, while other settings stay for the caller.
    let temp = tempdir().unwrap();
    let bin = temp.path().join("install").join("bin");
    fs::create_dir_all(&bin).unwrap();
    let root = temp.path().join("skills");
    fs::write(
        temp.path().join("selected.toml"),
        format!(
            "[skills]\nroot = {:?}\nkeep = 1\n[index]\npath = 'x.sqlite'\n[output]\nmax_results_default = 7\n",
            root.to_string_lossy()
        ),
    )
    .unwrap();
    fs::write(
        bin.join("skill-finder.toml"),
        "[skills]\ninclude_dirs = ['tools']\n",
    )
    .unwrap();
    let explicit = temp.path().join("selected.toml");
    let resolved = settings::load(
        &bin.join("skill-finder.exe"),
        Some(temp.path().join("env").to_str().unwrap()),
        Some(&explicit),
        None,
    )
    .unwrap();
    assert!(resolved.values.get("index").is_none());
    assert!(resolved.values["skills"].get("root").is_none());
    assert_eq!(resolved.values["skills"]["keep"].as_integer(), Some(1));
    assert_eq!(
        resolved.values["output"]["max_results_default"].as_integer(),
        Some(7)
    );
    assert_eq!(
        resolved.values["skills"]["include_dirs"][0].as_str(),
        Some("tools")
    );
}

#[test]
fn malformed_selected_file_reports_the_line_and_column_of_the_error() {
    // The parse error names the line and column of the bad text, so the user can fix that line.
    let temp = tempdir().unwrap();
    let bin = temp.path().join("install").join("bin");
    fs::create_dir_all(&bin).unwrap();
    let selected = temp.path().join("selected.toml");
    fs::write(&selected, "[skills]\nroot = 'x'\nbroken line\n").unwrap();
    let error =
        settings::load(&bin.join("skill-finder.exe"), None, Some(&selected), None).unwrap_err();
    assert!(
        error.ends_with(
            "at line 3, column 8. Fix that line, or rename the file to start with defaults."
        ),
        "{error}"
    );
}

#[test]
fn installation_and_binary_folders_are_the_executable_folder() {
    // Application storage and the binary folder both come from the executable path.
    let temp = tempdir().unwrap();
    let bin = temp.path().join("install").join("bin");
    fs::create_dir_all(&bin).unwrap();
    let resolved = settings::load(&bin.join("skill-finder.exe"), None, None, None).unwrap();
    assert_eq!(resolved.installation_root, bin);
    assert_eq!(resolved.binary_dir, bin);
}

#[test]
fn binary_without_a_parent_folder_fails_with_the_configuration_folder_message() {
    // A path with no parent folder cannot host configuration, so resolution stops at once.
    let error = settings::load(Path::new("/"), None, None, None).unwrap_err();
    assert!(error.starts_with("Cannot determine the configuration folder from the binary path."));
}
