use skill_finder::i18n::detect::{Detected, detect, detect_with};

fn only_en_and_pl(code: &str) -> bool {
    matches!(code, "en" | "pl")
}

fn chosen(config: Option<&str>, os: Option<&str>) -> Detected {
    detect_with(config, os, only_en_and_pl)
}

fn code(detected: &Detected) -> &str {
    &detected.code
}

#[test]
fn config_beats_os() {
    let detected = chosen(Some("pl"), Some("en"));
    assert_eq!(code(&detected), "pl");
    assert_eq!(detected.unsupported, None);
}

#[test]
fn os_locale_is_used_when_the_config_has_no_language() {
    assert_eq!(code(&chosen(None, Some("pl"))), "pl");
}

#[test]
fn english_is_the_last_resort() {
    let detected = chosen(None, None);
    assert_eq!(code(&detected), "en");
    assert_eq!(detected.unsupported, None);
}

#[test]
fn locale_names_are_normalized_to_the_language() {
    assert_eq!(code(&chosen(None, Some("pl_PL.UTF-8"))), "pl");
    assert_eq!(code(&chosen(Some("PL"), None)), "pl");
    assert_eq!(code(&chosen(Some("pl-PL"), None)), "pl");
}

#[test]
fn auto_empty_c_and_posix_are_skipped() {
    for skipped in ["auto", "AUTO", "", "C", "c", "POSIX", "posix", "C.UTF-8"] {
        let detected = chosen(Some(skipped), Some("pl"));
        assert_eq!(code(&detected), "pl", "{skipped:?} must be skipped");
        assert_eq!(detected.unsupported, None);
    }
}

#[test]
fn an_unavailable_configured_language_falls_back_and_is_reported() {
    let detected = chosen(Some("xx"), Some("pl"));
    assert_eq!(code(&detected), "en");
    assert_eq!(detected.unsupported.as_deref(), Some("xx"));
}

#[test]
fn unsupported_os_locale_falls_back_silently() {
    let detected = chosen(None, Some("xx_XX.UTF-8"));
    assert_eq!(code(&detected), "en");
    assert_eq!(detected.unsupported, None);
}

#[test]
fn the_report_keeps_the_original_spelling() {
    let detected = chosen(Some("xx_XX.UTF-8"), None);
    assert_eq!(detected.unsupported.as_deref(), Some("xx_XX.UTF-8"));
}

#[test]
fn only_embedded_english_is_available_without_an_override_folder() {
    assert_eq!(code(&detect(Some("en"), None)), "en");
    let detected = detect(Some("xx"), None);
    assert_eq!(detected.unsupported.as_deref(), Some("xx"));
}

fn table(text: &str) -> toml::Value {
    toml::from_str(text).unwrap()
}

#[test]
fn config_language_is_read_from_the_output_table() {
    use skill_finder::config::output_language;
    assert_eq!(
        output_language(&table(
            "[output]
language = \"pl\""
        )),
        Ok(Some("pl".into()))
    );
    assert_eq!(
        output_language(&table(
            "[output]
max_results_default = 3"
        )),
        Ok(None)
    );
    assert_eq!(output_language(&table("")), Ok(None));
}

#[test]
fn config_language_must_be_a_string() {
    use skill_finder::config::output_language;
    let error = output_language(&table(
        "[output]
language = 3",
    ))
    .unwrap_err();
    assert!(
        error.starts_with("output.language must be a string."),
        "{error}"
    );
}
