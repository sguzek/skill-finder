//! Every language catalogue must match the English one, and every message
//! constant must be used by the program.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Languages that may lack some English messages (they fall back to English).
const PARTIAL_LANGUAGES: &[&str] = &[];

/// Message identifier -> the `$variable` names its text uses.
type Catalogue = BTreeMap<String, BTreeSet<String>>;

/// Returns the identifier when the line starts a message.
fn message_id(line: &str) -> Option<&str> {
    let end = line.find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'));
    let id = &line[..end.unwrap_or(line.len())];
    let starts_well = id.starts_with(|c: char| c.is_ascii_lowercase());
    (starts_well && line[id.len()..].trim_start().starts_with('=')).then_some(id)
}

/// Scanner state for [`variables`].
#[derive(Default)]
struct Scan {
    depth: usize,
    in_string: bool,
    name: Option<String>,
    found: BTreeSet<String>,
}

impl Scan {
    fn feed(&mut self, c: char) {
        if self.in_string {
            self.in_string = c != '"';
        } else if self.name.is_some() && (c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            self.name.get_or_insert_with(String::new).push(c);
        } else {
            self.found.extend(self.name.take());
            self.symbol(c);
        }
    }

    fn symbol(&mut self, c: char) {
        match c {
            '{' => self.depth += 1,
            '}' => self.depth = self.depth.saturating_sub(1),
            '"' if self.depth > 0 => self.in_string = true,
            '$' if self.depth > 0 => self.name = Some(String::new()),
            _ => {}
        }
    }
}

/// Collects `$name` variables found inside `{ ... }` placeables.
fn variables(text: &str) -> BTreeSet<String> {
    let mut scan = Scan::default();
    text.chars().for_each(|c| scan.feed(c));
    scan.found.extend(scan.name.take());
    scan.found
}

/// Parses catalogue text into identifier -> variables.
fn parse(text: &str) -> Catalogue {
    let mut bodies: BTreeMap<String, String> = BTreeMap::new();
    let mut current: Option<String> = None;
    for line in text.lines() {
        if let Some(id) = message_id(line) {
            current = Some(id.to_string());
        }
        if let Some(id) = &current {
            let body = bodies.entry(id.clone()).or_default();
            body.push_str(line);
            body.push('\n');
        }
    }
    bodies
        .into_iter()
        .map(|(id, body)| (id, variables(&body)))
        .collect()
}

fn missing_ids(english: &Catalogue, other: &Catalogue) -> Vec<String> {
    english
        .keys()
        .filter(|id| !other.contains_key(*id))
        .cloned()
        .collect()
}

fn extra_ids(english: &Catalogue, other: &Catalogue) -> Vec<String> {
    other
        .keys()
        .filter(|id| !english.contains_key(*id))
        .cloned()
        .collect()
}

fn variable_mismatches(english: &Catalogue, other: &Catalogue) -> Vec<String> {
    let differs =
        |(id, vars): &(&String, &BTreeSet<String>)| english.get(*id).is_some_and(|e| e != *vars);
    other
        .iter()
        .filter(differs)
        .map(|(id, _)| id.clone())
        .collect()
}

/// Describes every way `other` (language `lang`) differs from English.
fn problems(lang: &str, english: &Catalogue, other: &Catalogue, partial: bool) -> Vec<String> {
    let missing = if partial {
        Vec::new()
    } else {
        missing_ids(english, other)
    };
    let tagged = |kind: &str, ids: Vec<String>| -> Vec<String> {
        ids.into_iter()
            .map(|id| format!("{lang}: {kind} `{id}`"))
            .collect()
    };
    let mut all = tagged("missing message", missing);
    all.extend(tagged("message not in English", extra_ids(english, other)));
    all.extend(tagged(
        "different variables in",
        variable_mismatches(english, other),
    ));
    all
}

/// The shipped catalogue folder and the folder of translations that are not shipped.
fn catalogue_dirs() -> [PathBuf; 2] {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    [root.join("locales"), root.join("translations")]
}

/// Returns the language of a `<source>.<lang>.ftl` file name.
fn language_of(name: &str) -> Option<&str> {
    name.strip_suffix(".ftl")?
        .rsplit_once('.')
        .map(|(_, lang)| lang)
}

/// Reads every `<source>.<lang>.ftl` file, merged per language.
fn load_languages() -> BTreeMap<String, Catalogue> {
    let mut languages: BTreeMap<String, Catalogue> = BTreeMap::new();
    for entry in catalogue_dirs()
        .iter()
        .filter_map(|dir| fs::read_dir(dir).ok())
        .flatten()
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(lang) = language_of(&name) else {
            continue;
        };
        let text = fs::read_to_string(entry.path()).expect("read catalogue");
        languages
            .entry(lang.to_string())
            .or_default()
            .extend(parse(&text));
    }
    languages
}

#[test]
fn every_language_matches_english() {
    let languages = load_languages();
    let english = languages.get("en").expect("English catalogue exists");
    let mut all = Vec::new();
    for (lang, catalogue) in languages.iter().filter(|(lang, _)| *lang != "en") {
        all.extend(problems(
            lang,
            english,
            catalogue,
            PARTIAL_LANGUAGES.contains(&lang.as_str()),
        ));
    }
    assert!(all.is_empty(), "catalogue problems:\n{}", all.join("\n"));
}

#[test]
fn checker_reports_a_missing_message() {
    let english = parse("a = one\nb = two\n");
    let other = parse("a = un\n");
    assert_eq!(
        problems("fr", &english, &other, false),
        ["fr: missing message `b`"]
    );
}

#[test]
fn checker_allows_missing_messages_in_partial_languages() {
    let english = parse("a = one\nb = two\n");
    let other = parse("a = un\n");
    assert!(problems("fr", &english, &other, true).is_empty());
}

#[test]
fn checker_reports_an_extra_message() {
    let english = parse("a = one\n");
    let other = parse("a = un\nz = zed\n");
    assert_eq!(
        problems("fr", &english, &other, false),
        ["fr: message not in English `z`"]
    );
}

#[test]
fn checker_reports_a_different_variable() {
    let english = parse("a = Hello { $name }\n");
    let other = parse("a = Bonjour { $nom }\n");
    assert_eq!(
        problems("fr", &english, &other, false),
        ["fr: different variables in `a`"]
    );
}

#[test]
fn variables_include_selectors_and_skip_string_literals() {
    let text = "a =\n    { $count ->\n        [one] { $count } { \"$x\" }\n       *[other] { $n }\n    }\n";
    let found: Vec<String> = variables(text).into_iter().collect();
    assert_eq!(found, ["count", "n"]);
}

/// Constant names of every English message identifier.
fn constant_names() -> Vec<String> {
    let english = load_languages()
        .remove("en")
        .expect("English catalogue exists");
    english
        .keys()
        .map(|id| id.to_uppercase().replace('-', "_"))
        .collect()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read source folder").flatten() {
        let path = entry.path();
        if path.is_dir() && path.file_name().is_some_and(|n| n != "i18n") {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn source_text() -> String {
    let mut files = Vec::new();
    rust_files(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    files
        .iter()
        .map(|f| fs::read_to_string(f).expect("read source"))
        .collect()
}

/// True when `msg::NAME` appears as a whole token.
fn is_referenced(source: &str, name: &str) -> bool {
    let token = format!("msg::{name}");
    source.match_indices(&token).any(|(at, _)| {
        let after = source[at + token.len()..].chars().next();
        !after.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

#[test]
fn reference_check_matches_whole_tokens_only() {
    assert!(is_referenced("t!(msg::ERR_A, x = 1)", "ERR_A"));
    assert!(!is_referenced("t!(msg::ERR_AB)", "ERR_A"));
}

/// The text of every `.rs` file under the crate's `tests` folder.
fn test_text() -> String {
    let mut files = Vec::new();
    rust_files(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests"),
        &mut files,
    );
    files
        .iter()
        .map(|f| fs::read_to_string(f).expect("read test source"))
        .collect()
}

/// The text of every catalogue file, where one message may use another as `{ id }`.
fn catalogue_text() -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("locales");
    fs::read_dir(dir)
        .expect("read locales folder")
        .flatten()
        .map(|entry| fs::read_to_string(entry.path()).expect("read catalogue"))
        .collect()
}

/// True when a catalogue message refers to the message as `{ id }`.
fn is_term_referenced(catalogues: &str, name: &str) -> bool {
    let id = name.to_lowercase().replace('_', "-");
    catalogues.contains(&format!("{{ {id} }}"))
}

#[test]
fn term_check_matches_whole_references_only() {
    assert!(is_term_referenced("a = { err-a } b", "ERR_A"));
    assert!(!is_term_referenced("a = { err-ab }", "ERR_A"));
}

#[test]
fn every_message_constant_is_used() {
    let sources = [source_text(), test_text()];
    let catalogues = catalogue_text();
    let dead: Vec<String> = constant_names()
        .into_iter()
        .filter(|n| !sources.iter().any(|text| is_referenced(text, n)))
        .filter(|n| !is_term_referenced(&catalogues, n))
        .collect();
    assert!(
        dead.is_empty(),
        "message constants used by no program source, test or catalogue message:\n{}",
        dead.join("\n")
    );
}
