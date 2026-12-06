//! Fluent catalogues: embedded files, optional run-time overrides and fallbacks.

use super::args::Arg;
use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use std::fs;
use std::path::Path;
use unic_langid::LanguageIdentifier;

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/catalogs.rs"));
}

const ENGLISH: &str = "en";

type Bundle = FluentBundle<FluentResource>;

/// Messages for one language, with English as the fallback.
pub struct Localizer {
    primary: Bundle,
    english: Bundle,
}

impl Localizer {
    /// Builds a localizer for `lang`. Files in `override_dir` named
    /// `*.<lang>.ftl` replace or extend the embedded messages.
    pub fn new(lang: &str, override_dir: Option<&Path>) -> Self {
        let code = normalize(lang);
        Self {
            primary: build_bundle(&code, override_dir),
            english: build_bundle(ENGLISH, override_dir),
        }
    }

    /// Renders message `id`; falls back to English, then to `id` itself.
    pub fn render(&self, id: &str, args: &[(&str, Arg)]) -> String {
        let fluent = fluent_args(args);
        format_in(&self.primary, id, &fluent)
            .or_else(|| format_in(&self.english, id, &fluent))
            .unwrap_or_else(|| id.to_string())
    }
}

/// `pl_PL.UTF-8` -> `pl`, `PL` -> `pl`; empty input -> English.
fn normalize(lang: &str) -> String {
    match base_code(lang) {
        code if code.is_empty() => ENGLISH.to_string(),
        code => code,
    }
}

/// The lower-case language part of a locale name; empty when there is none.
pub(super) fn base_code(lang: &str) -> String {
    let primary = lang.split(['_', '-', '.', '@']).next().unwrap_or_default();
    primary.trim().to_lowercase()
}

/// Whether an embedded catalogue, or a file in `override_dir`, exists for `code`.
pub(super) fn has_language(code: &str, override_dir: Option<&Path>) -> bool {
    embedded::CATALOGS.iter().any(|(lang, _, _)| *lang == code)
        || override_dir.is_some_and(|dir| has_override_file(code, dir))
}

fn has_override_file(code: &str, dir: &Path) -> bool {
    let suffix = format!(".{code}.ftl");
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries
        .filter_map(Result::ok)
        .any(|entry| entry.file_name().to_string_lossy().ends_with(&suffix))
}

fn language_id(code: &str) -> LanguageIdentifier {
    code.parse()
        .unwrap_or_else(|_| ENGLISH.parse().expect("valid language"))
}

fn build_bundle(code: &str, override_dir: Option<&Path>) -> Bundle {
    let mut bundle = FluentBundle::new_concurrent(vec![language_id(code)]);
    bundle.set_use_isolating(false);
    for (_, _, text) in embedded::CATALOGS
        .iter()
        .filter(|(lang, _, _)| *lang == code)
    {
        add_source(&mut bundle, text);
    }
    if let Some(dir) = override_dir {
        add_override_files(&mut bundle, code, dir);
    }
    bundle
}

/// Adds the valid entries of `text`; broken entries are skipped.
fn add_source(bundle: &mut Bundle, text: &str) {
    let resource = match FluentResource::try_new(text.to_string()) {
        Ok(resource) => resource,
        Err((resource, _)) => resource,
    };
    bundle.add_resource_overriding(resource);
}

fn add_override_files(bundle: &mut Bundle, code: &str, dir: &Path) {
    let suffix = format!(".{code}.ftl");
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<_> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    paths.sort();
    let matching = paths
        .iter()
        .filter(|p| p.to_string_lossy().ends_with(&suffix));
    for text in matching.filter_map(|p| fs::read_to_string(p).ok()) {
        add_source(bundle, &text);
    }
}

fn fluent_args<'a>(args: &'a [(&'a str, Arg)]) -> FluentArgs<'a> {
    let mut fluent = FluentArgs::new();
    for (name, arg) in args {
        fluent.set(*name, fluent_value(arg));
    }
    fluent
}

fn fluent_value(arg: &Arg) -> FluentValue<'_> {
    match arg {
        Arg::Text(text) => FluentValue::from(text.as_str()),
        Arg::Int(number) => FluentValue::from(*number),
    }
}

fn format_in(bundle: &Bundle, id: &str, args: &FluentArgs<'_>) -> Option<String> {
    let pattern = bundle.get_message(id)?.value()?;
    let mut errors = Vec::new();
    Some(
        bundle
            .format_pattern(pattern, Some(args), &mut errors)
            .into_owned(),
    )
}
