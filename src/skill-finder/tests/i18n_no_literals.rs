//! Enforcement test: user-facing English text lives in the Fluent catalogues.
//!
//! The scanner reads every `src/**/*.rs` file except `src/i18n/**` and flags string
//! literals that look like prose. Reviewed exceptions live in `tests/i18n_allowlist.txt`.

use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

const ALLOWLIST: &str = include_str!("i18n_allowlist.txt");
const LEGITIMATE_MARKER: &str = "# == LEGITIMATE ==";
const PENDING_MARKER: &str = "# == PENDING CONVERSION ==";

/// Calls whose arguments are programmer errors, never shown as user text.
const PROGRAMMER_CALLS: [&str; 9] = [
    "expect",
    "expect_err",
    "unreachable",
    "panic",
    "todo",
    "unimplemented",
    "assert",
    "assert_eq",
    "assert_ne",
];

/// Calls that produce output or error text: any letter in their literals is flagged.
const OUTPUT_CALLS: [&str; 10] = [
    "println", "eprintln", "print", "eprint", "format", "write", "writeln", "map_err", "Err",
    "anyhow",
];

static WORD_PAIR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("[A-Za-z]+ [A-Za-z]+").expect("word pair regex"));
static PLACEHOLDER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{[^{}]*\}").expect("placeholder regex"));

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Str,
    Ident,
    Punct,
}

#[derive(Clone, Debug)]
struct Tok {
    kind: Kind,
    text: String,
    line: usize,
}

/// A string literal that the scanner flags.
#[derive(Clone, Debug)]
struct Hit {
    line: usize,
    text: String,
}

struct Lexer {
    c: Vec<char>,
    i: usize,
    line: usize,
    out: Vec<Tok>,
}

fn unescape(e: char) -> char {
    match e {
        'n' => '\n',
        't' => '\t',
        'r' => '\r',
        '0' => '\0',
        _ => e,
    }
}

impl Lexer {
    fn peek(&self, off: usize) -> char {
        self.c.get(self.i + off).copied().unwrap_or('\0')
    }

    fn at_end(&self) -> bool {
        self.i >= self.c.len()
    }

    fn starts(&self, s: &str) -> bool {
        s.chars().enumerate().all(|(k, ch)| self.peek(k) == ch)
    }

    fn push(&mut self, kind: Kind, text: String, line: usize) {
        self.out.push(Tok { kind, text, line });
    }

    fn advance(&mut self) -> char {
        let ch = self.peek(0);
        self.line += usize::from(ch == '\n');
        self.i += 1;
        ch
    }

    fn run(mut self) -> Vec<Tok> {
        while !self.at_end() {
            let _ = self.whitespace()
                || self.line_comment()
                || self.block_comment()
                || self.raw_string()
                || self.string()
                || self.quote()
                || self.ident()
                || self.punct();
        }
        self.out
    }

    fn whitespace(&mut self) -> bool {
        let blank = self.peek(0).is_whitespace();
        if blank {
            self.advance();
        }
        blank
    }

    fn line_comment(&mut self) -> bool {
        let found = self.starts("//");
        while found && !self.at_end() && self.peek(0) != '\n' {
            self.i += 1;
        }
        found
    }

    fn block_step(&mut self, depth: usize) -> usize {
        let (width, next) = if self.starts("/*") {
            (2, depth + 1)
        } else if self.starts("*/") {
            (2, depth - 1)
        } else {
            (1, depth)
        };
        self.line += usize::from(self.peek(0) == '\n');
        self.i += width;
        next
    }

    fn block_comment(&mut self) -> bool {
        let found = self.starts("/*");
        let mut depth = usize::from(found);
        while depth > 0 && !self.at_end() {
            depth = self.block_step(depth);
        }
        found
    }

    fn skip_continuation(&mut self) {
        while self.peek(0).is_whitespace() {
            self.advance();
        }
    }

    fn string_char(&mut self, text: &mut String) {
        let ch = self.advance();
        if ch != '\\' {
            text.push(ch);
            return;
        }
        let escaped = self.advance();
        if escaped == '\n' {
            self.skip_continuation();
        } else {
            text.push(unescape(escaped));
        }
    }

    fn string(&mut self) -> bool {
        let skip = match (self.peek(0), self.peek(1)) {
            ('"', _) => 0,
            ('b', '"') => 1,
            _ => return false,
        };
        let line = self.line;
        self.i += skip + 1;
        let mut text = String::new();
        while !self.at_end() && self.peek(0) != '"' {
            self.string_char(&mut text);
        }
        self.i += 1;
        self.push(Kind::Str, text, line);
        true
    }

    /// Returns `(hash count, length of the opening delimiter)` at a raw string start.
    fn raw_open(&self) -> Option<(usize, usize)> {
        let prefix = usize::from(self.peek(0) == 'b');
        if self.peek(prefix) != 'r' {
            return None;
        }
        let mut hashes = 0;
        while self.peek(prefix + 1 + hashes) == '#' {
            hashes += 1;
        }
        (self.peek(prefix + 1 + hashes) == '"').then_some((hashes, prefix + hashes + 2))
    }

    fn raw_string(&mut self) -> bool {
        let Some((hashes, open)) = self.raw_open() else {
            return false;
        };
        let terminator = format!("\"{}", "#".repeat(hashes));
        let line = self.line;
        self.i += open;
        let mut text = String::new();
        while !self.at_end() && !self.starts(&terminator) {
            text.push(self.advance());
        }
        self.i += terminator.len();
        self.push(Kind::Str, text, line);
        true
    }

    /// Skips a character literal; a lifetime only loses its quote.
    fn quote(&mut self) -> bool {
        if self.peek(0) != '\'' {
            return false;
        }
        if self.peek(1) == '\\' {
            self.i += 3;
            while !self.at_end() && self.peek(0) != '\'' {
                self.i += 1;
            }
            self.i += 1;
        } else if self.peek(2) == '\'' {
            self.i += 3;
        } else {
            self.i += 1;
        }
        true
    }

    fn ident(&mut self) -> bool {
        let is_word = |ch: char| ch.is_alphanumeric() || ch == '_';
        if !is_word(self.peek(0)) {
            return false;
        }
        let line = self.line;
        let mut text = String::new();
        while is_word(self.peek(0)) {
            text.push(self.advance());
        }
        self.push(Kind::Ident, text, line);
        true
    }

    fn punct(&mut self) -> bool {
        let line = self.line;
        let ch = self.advance();
        self.push(Kind::Punct, ch.to_string(), line);
        true
    }
}

fn lex(src: &str) -> Vec<Tok> {
    let lexer = Lexer {
        c: src.chars().collect(),
        i: 0,
        line: 1,
        out: Vec::new(),
    };
    lexer.run()
}

fn matches_at(toks: &[Tok], at: usize, pattern: &[&str]) -> bool {
    pattern.iter().enumerate().all(|(k, p)| {
        toks.get(at + k)
            .is_some_and(|t| t.kind != Kind::Str && t.text == *p)
    })
}

/// Length of a `#[test]` or `#[cfg(test)]` attribute at `at`, or 0.
fn test_attr_len(toks: &[Tok], at: usize) -> usize {
    if matches_at(toks, at, &["#", "[", "test", "]"]) {
        4
    } else if matches_at(toks, at, &["#", "[", "cfg", "(", "test", ")", "]"]) {
        7
    } else {
        0
    }
}

fn depth_change(tok: &Tok) -> i32 {
    match (tok.kind, tok.text.as_str()) {
        (Kind::Punct, "(" | "[") => 1,
        (Kind::Punct, ")" | "]") => -1,
        _ => 0,
    }
}

/// Index just after the closing brace that matches the `{` at `open`.
fn brace_end(toks: &[Tok], open: usize) -> usize {
    let mut depth = 0i32;
    for (k, tok) in toks.iter().enumerate().skip(open) {
        let is_punct = tok.kind == Kind::Punct;
        depth += i32::from(is_punct && tok.text == "{") - i32::from(is_punct && tok.text == "}");
        if depth == 0 {
            return k + 1;
        }
    }
    toks.len()
}

/// Index just after the item that starts at `start` (ends at `;` or a matching `}`).
fn item_end(toks: &[Tok], start: usize) -> usize {
    let mut depth = 0;
    for (k, tok) in toks.iter().enumerate().skip(start) {
        depth += depth_change(tok);
        let top = depth == 0 && tok.kind == Kind::Punct;
        if top && tok.text == ";" {
            return k + 1;
        }
        if top && tok.text == "{" {
            return brace_end(toks, k);
        }
    }
    toks.len()
}

fn strip_tests(toks: &[Tok]) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        let attr = test_attr_len(toks, i);
        if attr == 0 {
            out.push(toks[i].clone());
            i += 1;
        } else {
            i = item_end(toks, i + attr);
        }
    }
    out
}

fn is_punct(tok: &Tok, text: &str) -> bool {
    tok.kind == Kind::Punct && tok.text == text
}

/// Name of the call or macro whose bracket opens at `at`; `#` for attributes.
fn callee_name(toks: &[Tok], at: usize) -> String {
    let before = |n: usize| at.checked_sub(n).map(|k| &toks[k]);
    let Some(prev) = before(1) else {
        return String::new();
    };
    let attr = is_punct(&toks[at], "[")
        && (is_punct(prev, "#")
            || (is_punct(prev, "!") && before(2).is_some_and(|t| is_punct(t, "#"))));
    let named = |t: &Tok| t.kind == Kind::Ident;
    match (attr, prev) {
        (true, _) => "#".to_string(),
        (_, p) if named(p) => p.text.clone(),
        (_, p) if is_punct(p, "!") => before(2)
            .filter(|t| named(t))
            .map(|t| t.text.clone())
            .unwrap_or_default(),
        _ => String::new(),
    }
}

fn track_brackets(toks: &[Tok], at: usize, stack: &mut Vec<String>) {
    let text = toks[at].text.as_str();
    if matches!(text, "(" | "[" | "{") {
        stack.push(callee_name(toks, at));
    } else if matches!(text, ")" | "]" | "}") {
        stack.pop();
    }
}

fn without_placeholders(text: &str) -> String {
    PLACEHOLDER.replace_all(text, "").into_owned()
}

fn is_programmer_context(stack: &[String]) -> bool {
    stack.iter().any(|name| {
        name == "#" || PROGRAMMER_CALLS.contains(&name.as_str()) || name.starts_with("debug_assert")
    })
}

fn is_flagged(text: &str, stack: &[String]) -> bool {
    if is_programmer_context(stack) {
        return false;
    }
    let plain = without_placeholders(text);
    let in_output = stack
        .iter()
        .any(|name| OUTPUT_CALLS.contains(&name.as_str()));
    WORD_PAIR.is_match(&plain) || (in_output && plain.chars().any(|ch| ch.is_ascii_alphabetic()))
}

fn find_hits(src: &str) -> Vec<Hit> {
    let toks = strip_tests(&lex(src));
    let mut stack: Vec<String> = Vec::new();
    let mut hits = Vec::new();
    for (at, tok) in toks.iter().enumerate() {
        if tok.kind == Kind::Punct {
            track_brackets(&toks, at, &mut stack);
        } else if tok.kind == Kind::Str && is_flagged(&tok.text, &stack) {
            hits.push(Hit {
                line: tok.line,
                text: tok.text.clone(),
            });
        }
    }
    hits
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(dir).expect("read source directory");
    for entry in entries {
        let path = entry.expect("directory entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// Every hit in non-test source outside `src/i18n/`, as `(path relative to src, hit)`.
fn scan_source_tree() -> Vec<(String, Hit)> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    files.sort();
    let mut all = Vec::new();
    for file in files {
        let rel = file
            .strip_prefix(&src)
            .expect("under src")
            .to_string_lossy()
            .replace('\\', "/");
        if rel.starts_with("i18n/") {
            continue;
        }
        let text = fs::read_to_string(&file).expect("read source file");
        all.extend(find_hits(&text).into_iter().map(|hit| (rel.clone(), hit)));
    }
    all
}

#[derive(Debug, PartialEq)]
enum Section {
    Legitimate,
    Pending,
}

#[derive(Debug)]
struct Entry {
    section: Section,
    file: String,
    text: String,
    reason: String,
}

impl Entry {
    fn matches(&self, file: &str, text: &str) -> bool {
        if self.file != file {
            return false;
        }
        match self.text.strip_suffix('…') {
            Some(prefix) => escaped(text).starts_with(prefix),
            None => escaped(text) == self.text,
        }
    }
}

/// The allow-list spelling of a literal: line breaks and tabs written as escapes.
fn escaped(text: &str) -> String {
    text.replace('\0', "\\0")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
        .replace('\t', "\\t")
}

fn parse_entry(section: Section, line: &str) -> Entry {
    let (file, rest) = line
        .split_once(" | ")
        .expect("entry needs `file | literal | reason`");
    let (text, reason) = rest.rsplit_once(" | ").expect("entry needs a reason");
    assert!(!reason.trim().is_empty(), "empty reason in: {line}");
    Entry {
        section,
        file: file.trim().to_string(),
        text: text.to_string(),
        reason: reason.trim().to_string(),
    }
}

fn parse_allowlist(src: &str) -> Vec<Entry> {
    let mut section = Section::Legitimate;
    let mut entries = Vec::new();
    for line in src.lines().filter(|l| !l.trim().is_empty()) {
        if line == LEGITIMATE_MARKER {
            section = Section::Legitimate;
        } else if line == PENDING_MARKER {
            section = Section::Pending;
        } else if !line.starts_with('#') {
            let current = if section == Section::Pending {
                Section::Pending
            } else {
                Section::Legitimate
            };
            entries.push(parse_entry(current, line));
        }
    }
    entries
}

fn render_hit(file: &str, hit: &Hit) -> String {
    format!("src/{file}:{}: \"{}\"", hit.line, escaped(&hit.text))
}

#[test]
fn no_unlisted_user_facing_literals() {
    let entries = parse_allowlist(ALLOWLIST);
    let unlisted: Vec<String> = scan_source_tree()
        .iter()
        .filter(|(file, hit)| !entries.iter().any(|e| e.matches(file, &hit.text)))
        .map(|(file, hit)| render_hit(file, hit))
        .collect();
    assert!(
        unlisted.is_empty(),
        "user-facing literals must move to a Fluent catalogue (t!(msg::X)) or be reviewed into tests/i18n_allowlist.txt:\n{}",
        unlisted.join("\n")
    );
}

#[test]
fn allowlist_has_no_stale_entries() {
    let hits = scan_source_tree();
    let stale: Vec<String> = parse_allowlist(ALLOWLIST)
        .iter()
        .filter(|e| !hits.iter().any(|(file, hit)| e.matches(file, &hit.text)))
        .map(|e| format!("{} | {} | {}", e.file, e.text, e.reason))
        .collect();
    assert!(
        stale.is_empty(),
        "stale allow-list entries:\n{}",
        stale.join("\n")
    );
}

#[test]
#[ignore = "enable when the pending conversions are done"]
fn pending_conversions_are_empty() {
    let pending: Vec<String> = parse_allowlist(ALLOWLIST)
        .iter()
        .filter(|e| e.section == Section::Pending)
        .map(|e| format!("{} | {} | {}", e.file, e.text, e.reason))
        .collect();
    assert!(
        pending.is_empty(),
        "pending conversions:\n{}",
        pending.join("\n")
    );
}

fn texts(src: &str) -> Vec<String> {
    find_hits(src).into_iter().map(|h| h.text).collect()
}

#[test]
fn scanner_ignores_comments() {
    let src = "// say hello there\n/// doc hello there\n//! more words here\n/* block hello there */\nfn f() {}\n";
    assert!(texts(src).is_empty());
}

#[test]
fn scanner_ignores_test_modules_and_test_functions() {
    let src = "#[cfg(test)]\nmod tests {\n    fn f() { let _ = \"Hello there\"; }\n}\n#[test]\nfn t() { let _ = \"Hello there\"; }\n";
    assert!(texts(src).is_empty());
}

#[test]
fn scanner_flags_prose_after_a_test_module() {
    let src = "#[cfg(test)]\nmod tests { fn f() { let _ = \"a b\"; } }\nfn g() { let _ = \"Hello there\"; }\n";
    assert_eq!(texts(src), vec!["Hello there".to_string()]);
}

#[test]
fn scanner_flags_println_with_line_number() {
    let hits = find_hits("fn f() {\n    println!(\"Hello there\");\n}\n");
    assert_eq!((hits[0].line, hits[0].text.as_str()), (2, "Hello there"));
}

#[test]
fn scanner_flags_single_word_in_output_call_only() {
    assert_eq!(
        texts("fn f() { println!(\"Done\"); let _ = \"Done\"; }"),
        vec!["Done".to_string()]
    );
}

#[test]
fn scanner_handles_raw_strings() {
    let src = "fn f() { let _ = r#\"say \"hi\" to all\"#; let _ = r\"plain raw words\"; }";
    assert_eq!(
        texts(src),
        vec![
            "say \"hi\" to all".to_string(),
            "plain raw words".to_string()
        ]
    );
}

#[test]
fn scanner_handles_escaped_quotes_chars_and_lifetimes() {
    let src = "fn f<'a>(x: &'a str) { let _ = '\"'; let _ = \"\\\"hi\\\" to all\"; let _ = x; }";
    assert_eq!(texts(src), vec!["\"hi\" to all".to_string()]);
}

#[test]
fn scanner_ignores_programmer_error_messages() {
    let src = "fn f() { x.expect(\"value must be set\"); panic!(\"bad state here\"); assert!(a, \"not true here\"); unreachable!(\"never ever\"); }";
    assert!(texts(src).is_empty());
}

#[test]
fn scanner_ignores_attributes_and_placeholders() {
    let src =
        "#[allow(clippy::x, reason = \"some reason words\")]\nfn f() { println!(\"{x} {y}\"); }";
    assert!(texts(src).is_empty());
}
