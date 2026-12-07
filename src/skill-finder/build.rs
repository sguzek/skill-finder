//! Build script: generates the message identifier constants and the list of
//! embedded catalogue files from the `locales` folder.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs};

const LOCALES: &str = "locales";

fn main() {
    println!("cargo:rerun-if-changed={LOCALES}");
    let files = catalogue_files();
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR is set by cargo"));
    fs::write(out.join("msg_ids.rs"), id_constants(&files)).expect("write msg_ids.rs");
    fs::write(out.join("catalogs.rs"), catalogue_list(&files)).expect("write catalogs.rs");
}

/// One catalogue file: `<source>.<lang>.ftl`.
struct Catalogue {
    language: String,
    file_name: String,
    path: PathBuf,
}

/// Splits `<source>.<lang>.ftl` and returns the language part.
fn language_of(file_name: &str) -> Option<&str> {
    let stem = file_name.strip_suffix(".ftl")?;
    stem.rsplit_once('.').map(|(_, language)| language)
}

fn catalogue_files() -> Vec<Catalogue> {
    let root = Path::new(&env::var("CARGO_MANIFEST_DIR").expect("manifest dir")).join(LOCALES);
    let entries =
        fs::read_dir(&root).unwrap_or_else(|e| panic!("cannot read {}: {e}", root.display()));
    let mut files: Vec<Catalogue> = entries
        .filter_map(Result::ok)
        .filter_map(|e| catalogue(&e.path()))
        .collect();
    files.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    files
}

fn catalogue(path: &Path) -> Option<Catalogue> {
    let file_name = path.file_name()?.to_str()?.to_string();
    let language = language_of(&file_name)?.to_string();
    Some(Catalogue {
        language,
        file_name,
        path: path.to_path_buf(),
    })
}

/// Returns the identifier when the line starts a message: `^[a-z][a-z0-9-]*\s*=`.
fn message_id(line: &str) -> Option<&str> {
    let end = line.find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'));
    let id = &line[..end.unwrap_or(line.len())];
    let starts_well = id.starts_with(|c: char| c.is_ascii_lowercase());
    let assigned = line[id.len()..].trim_start().starts_with('=');
    (starts_well && assigned).then_some(id)
}

fn english_ids(files: &[Catalogue]) -> BTreeMap<String, String> {
    let mut ids = BTreeMap::new();
    for file in files.iter().filter(|f| f.language == "en") {
        let text = fs::read_to_string(&file.path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", file.file_name));
        record_ids(&mut ids, &file.file_name, &text);
    }
    ids
}

/// Records every identifier of one catalogue and checks the naming rule: an identifier starts
/// with the name of the `## <module>` heading above it, so a reader finds a message by the
/// Rust file that uses it.
fn record_ids(ids: &mut BTreeMap<String, String>, file_name: &str, text: &str) {
    let mut module = String::new();
    for line in text.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            module = heading.trim().replace('_', "-");
        } else if let Some(id) = message_id(line) {
            check_prefix(id, &module, file_name);
            remember(ids, id, file_name);
        }
    }
}

/// Stops the build when an identifier does not start with its module heading.
fn check_prefix(id: &str, module: &str, file_name: &str) {
    let prefix = format!("{module}-");
    if module.is_empty() || !id.starts_with(&prefix) {
        panic!(
            "message identifier `{id}` in {file_name} must start with `{prefix}` (the `## <module>` heading above it)"
        );
    }
}

/// Stores one identifier and stops the build when two catalogue files define it.
fn remember(ids: &mut BTreeMap<String, String>, id: &str, file_name: &str) {
    if let Some(first) = ids.insert(id.to_string(), file_name.to_string()) {
        panic!("duplicate message identifier `{id}` in {first} and {file_name}");
    }
}

fn id_constants(files: &[Catalogue]) -> String {
    let mut code = String::new();
    for id in english_ids(files).keys() {
        let name = id.to_uppercase().replace('-', "_");
        writeln!(code, "pub const {name}: &str = \"{id}\";").expect("write to string");
    }
    code
}

fn catalogue_list(files: &[Catalogue]) -> String {
    let mut code = String::from("pub static CATALOGS: &[(&str, &str, &str)] = &[\n");
    for file in files {
        let path = file.path.to_string_lossy();
        let line = format!(
            "    ({:?}, {:?}, include_str!({path:?})),\n",
            file.language, file.file_name
        );
        code.push_str(&line);
    }
    code.push_str("];\n");
    code
}
