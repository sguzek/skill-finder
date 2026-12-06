use skill_finder::i18n::detect::{Detected, detect, detect_with};

fn only_en_and_pl(code: &str) -> bool {
    matches!(code, "en" | "pl")
}

fn chosen(
    flag: Option<&str>,
    env: Option<&str>,
    config: Option<&str>,
    os: Option<&str>,
) -> Detected {
    detect_with(flag, env, config, os, only_en_and_pl)
}

fn code(detected: &Detected) -> &str {
    &detected.code
}

#[test]
fn flag_beats_every_other_source() {
    let detected = chosen(Some("pl"), Some("en"), Some("en"), Some("en"));
    assert_eq!(code(&detected), "pl");
    assert_eq!(detected.unsupported, None);
}

#[test]
fn environment_beats_config_and_os() {
    assert_eq!(
        code(&chosen(None, Some("pl"), Some("en"), Some("en"))),
        "pl"
    );
}

#[test]
fn config_beats_os() {
    assert_eq!(code(&chosen(None, None, Some("pl"), Some("en"))), "pl");
}

#[test]
fn os_locale_is_used_when_nothing_else_is_set() {
    assert_eq!(code(&chosen(None, None, None, Some("pl"))), "pl");
}

#[test]
fn english_is_the_last_resort() {
    let detected = chosen(None, None, None, None);
    assert_eq!(code(&detected), "en");
    assert_eq!(detected.unsupported, None);
}

#[test]
fn locale_names_are_normalized_to_the_language() {
    assert_eq!(code(&chosen(None, None, None, Some("pl_PL.UTF-8"))), "pl");
    assert_eq!(code(&chosen(Some("PL"), None, None, None)), "pl");
    assert_eq!(code(&chosen(Some("pl-PL"), None, None, None)), "pl");
}

#[test]
fn auto_empty_c_and_posix_are_skipped() {
    for skipped in ["auto", "AUTO", "", "C", "c", "POSIX", "posix", "C.UTF-8"] {
        let detected = chosen(Some(skipped), Some(skipped), Some(skipped), Some("pl"));
        assert_eq!(code(&detected), "pl", "{skipped:?} must be skipped");
        assert_eq!(detected.unsupported, None);
    }
}

#[test]
fn unsupported_explicit_choice_falls_back_and_is_reported() {
    for (flag, env, config) in [
        (Some("xx"), None, None),
        (None, Some("xx"), None),
        (None, None, Some("xx")),
    ] {
        let detected = chosen(flag, env, config, Some("pl"));
        assert_eq!(code(&detected), "en");
        assert_eq!(detected.unsupported.as_deref(), Some("xx"));
    }
}

#[test]
fn unsupported_os_locale_falls_back_silently() {
    let detected = chosen(None, None, None, Some("xx_XX.UTF-8"));
    assert_eq!(code(&detected), "en");
    assert_eq!(detected.unsupported, None);
}

#[test]
fn the_report_keeps_the_original_spelling() {
    let detected = chosen(Some("xx_XX.UTF-8"), None, None, None);
    assert_eq!(detected.unsupported.as_deref(), Some("xx_XX.UTF-8"));
}

#[test]
fn embedded_english_is_available_and_unknown_codes_are_not() {
    assert_eq!(code(&detect(Some("en"), None, None, None)), "en");
    let detected = detect(Some("xx"), None, None, None);
    assert_eq!(detected.unsupported.as_deref(), Some("xx"));
}

fn table(text: &str) -> toml::Value {
    toml::from_str(text).unwrap()
}

#[test]
fn config_language_is_read_from_the_output_table() {
    use skill_finder::config::output_language;
    assert_eq!(
        output_language(&table("[output]\nlanguage = \"pl\"")),
        Ok(Some("pl".into()))
    );
    assert_eq!(
        output_language(&table("[output]\nmax_results_default = 3")),
        Ok(None)
    );
    assert_eq!(output_language(&table("")), Ok(None));
}

#[test]
fn config_language_must_be_a_string() {
    use skill_finder::config::output_language;
    let error = output_language(&table("[output]\nlanguage = 3")).unwrap_err();
    assert!(
        error.starts_with("output.language must be a string."),
        "{error}"
    );
}
