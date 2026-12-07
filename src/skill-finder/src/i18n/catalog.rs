//! Fluent catalogues: embedded files, optional run-time overrides and fallbacks.
//!
//! This is the engine behind every text a person reads. The English catalogue is compiled into
//! the executable, so the program always has a complete set of messages. Other languages can be
//! compiled in, or added later as `*.<lang>.ftl` files next to the executable, with no rebuild.
//! It must never fail: a missing or broken message degrades to English, then to the bare
//! message identifier, and never to a panic or an empty line.

use super::args::Arg;
use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use std::fs;
use std::path::Path;
use unic_langid::LanguageIdentifier;

// `build.rs` writes `catalogs.rs` into `OUT_DIR`. It lists every embedded `.ftl` file as
// `(language, file name, text)`, so adding a catalogue file needs no code change.
mod embedded {
    include!(concat!(env!("OUT_DIR"), "/catalogs.rs"));
}

/// The language that always exists and is the last stop before a bare message identifier.
const ENGLISH: &str = "en";

// The `concurrent` bundle can be shared between threads. The global localizer needs that.
type Bundle = FluentBundle<FluentResource>;

/// Messages for one language, with English as the fallback.
///
/// Both bundles are built once, so rendering a message does no file work.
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

/// Whether `dir` holds at least one file named `*.<code>.ftl`.
fn has_override_file(code: &str, dir: &Path) -> bool {
    let suffix = format!(".{code}.ftl");
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries
        .filter_map(Result::ok)
        .any(|entry| entry.file_name().to_string_lossy().ends_with(&suffix))
}

/// Parses a language code. An invalid code gives English so that building a bundle cannot fail.
fn language_id(code: &str) -> LanguageIdentifier {
    code.parse()
        .unwrap_or_else(|_| ENGLISH.parse().expect("valid language"))
}

/// Loads the embedded messages for `code`, then the override files, which win on conflict.
fn build_bundle(code: &str, override_dir: Option<&Path>) -> Bundle {
    let mut bundle = FluentBundle::new_concurrent(vec![language_id(code)]);
    // Fluent would wrap each argument in invisible direction marks. They would show up as stray
    // characters in a terminal and break plain-text comparisons, so they are turned off.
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
    // A resource with syntax errors still carries its valid entries. One bad line in a
    // translation leaves the rest of the file in use.
    let resource = match FluentResource::try_new(text.to_string()) {
        Ok(resource) => resource,
        Err((resource, _)) => resource,
    };
    bundle.add_resource_overriding(resource);
}

/// Adds every `*.<code>.ftl` file in `dir`, in name order so that the result is repeatable.
/// Unreadable files are skipped.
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

/// Converts the caller's named arguments to the type the Fluent library expects.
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

/// Renders `id` from one bundle. `None` means the bundle lacks the message, so the caller
/// can try the next language. Formatting errors are ignored on purpose: the library still
/// returns the best text it could build.
fn format_in(bundle: &Bundle, id: &str, args: &FluentArgs<'_>) -> Option<String> {
    let pattern = bundle.get_message(id)?.value()?;
    let mut errors = Vec::new();
    Some(
        bundle
            .format_pattern(pattern, Some(args), &mut errors)
            .into_owned(),
    )
}
