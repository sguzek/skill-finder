//! Pins the parsing, validation and identity rules of the search-side configuration.

use skill_finder::config::Config;
use skill_finder::settings::Resolved;
use std::path::PathBuf;

/// Build the settings a caller receives from resolution, with the given values as the file contents.
fn resolved(text: &str) -> Resolved {
    Resolved {
        values: toml::from_str(text).unwrap(),
        root: PathBuf::from("skills"),
        index_path: PathBuf::from("skills/skill-finder.index.sqlite"),
        explicit_index: false,
        log: None,
        verbose: false,
        ignored: 0,
        extra_roots: vec![],
        installation_root: PathBuf::from("install"),
        inferred_root: false,
        binary_dir: PathBuf::from("install"),
        models_folder: PathBuf::from("install/models"),
    }
}

#[test]
fn an_empty_configuration_yields_the_documented_defaults() {
    // Without any file, search uses five results and the default location.
    let loaded = Config::from_settings(&resolved("")).unwrap();
    assert_eq!(loaded.max_results_default, 5);
    assert!(loaded.root_only);
    assert_eq!(loaded.agent, None);
    assert_eq!(loaded.index_path, None);
}

#[test]
fn explicit_index_selection_is_kept_only_when_marked_explicit() {
    // The index path reaches the configuration only when the selection came from a setting.
    let mut settings = resolved("");
    assert_eq!(Config::from_settings(&settings).unwrap().index_path, None);
    settings.explicit_index = true;
    assert_eq!(
        Config::from_settings(&settings).unwrap().index_path,
        Some(PathBuf::from("skills/skill-finder.index.sqlite"))
    );
}

#[test]
fn selected_values_replace_the_defaults() {
    // The configured result limit replaces the default.
    let loaded = Config::from_settings(&resolved("[output]\nmax_results_default = 100\n")).unwrap();
    assert_eq!(loaded.max_results_default, 100);
}

#[test]
fn result_limits_of_one_and_one_hundred_are_accepted() {
    // Both ends of the documented range are valid defaults.
    for limit in [1, 100] {
        let text = format!("[output]\nmax_results_default = {limit}\n");
        assert_eq!(
            Config::from_settings(&resolved(&text))
                .unwrap()
                .max_results_default,
            limit
        );
    }
}

#[test]
fn invalid_consumed_settings_report_their_exact_message() {
    // Each rejected setting names itself and the file to correct, in a fixed check order.
    let cases: &[(&str, &str, &str)] = &[
        (
            "skills is not a table",
            "skills = 'x'\n",
            "skills must be a table. Correct that section in the selected configuration file.",
        ),
        (
            "output is not a table",
            "output = 'x'\n",
            "output must be a table. Correct that section in skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            "a string limit is not an integer",
            "[output]\nmax_results_default = '5'\n",
            "output.max_results_default must be an integer from 1 to 100. Set it to a value in that range in skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            "a negative limit is not an integer",
            "[output]\nmax_results_default = -1\n",
            "output.max_results_default must be an integer from 1 to 100. Set it to a value in that range in skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            "zero is outside the range",
            "[output]\nmax_results_default = 0\n",
            "output.max_results_default is 0, but it must be an integer from 1 to 100. Set it to a value in that range in skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            "101 is outside the range",
            "[output]\nmax_results_default = 101\n",
            "output.max_results_default is 101, but it must be an integer from 1 to 100. Set it to a value in that range in skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            "skills is checked before output",
            "skills = 'x'\noutput = 'x'\n",
            "skills must be a table.",
        ),
    ];
    let failures: Vec<String> = cases
        .iter()
        .filter_map(
            |(name, text, message)| match Config::from_settings(&resolved(text)) {
                Err(error) if error.starts_with(message) => None,
                Err(error) => Some(format!("{name}: {error:?}")),
                Ok(_) => Some(format!("{name}: accepted")),
            },
        )
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_top_level_value_that_is_not_a_table_is_rejected() {
    // Resolution always yields a table, but a value of another kind is refused with the file name.
    let mut settings = resolved("");
    settings.values = toml::Value::String("x".into());
    assert_eq!(
        Config::from_settings(&settings).unwrap_err(),
        "The configuration root must be a TOML table. Correct skill-finder.toml or skill-finder.local.toml."
    );
}
