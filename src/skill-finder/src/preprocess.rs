//! Text normalization applied to a skill before it is embedded.
//!
//! Skill files are Markdown with front matter, tables, links and decoration. The model should
//! see only the words. This file strips the markup and lowercases the rest, so the same
//! description always gives the same text and the same vector. The rules are fixed: any change
//! to the output changes the vectors, so it must raise [`PREPROCESSING_VERSION`]. The
//! version is stored in the index, and a search refuses an index built with another one.
//! This file must not read files or know about skills. It only maps text to text.

use std::iter::Peekable;
use std::str::Chars;
use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::UnicodeNormalization;

/// Version of the stable text normalization rules used for skill embeddings.
/// Raise it whenever [`normalize`] could return different text for the same input.
pub const PREPROCESSING_VERSION: u32 = 2;

/// Compare prepared descriptions without punctuation, decoration, spaces or case.
///
/// Two texts with the same key count as "not changed", so a skill is not embedded again for
/// a cosmetic edit. NFC first makes composed and decomposed accents compare equal.
pub fn change_key(text: &str) -> String {
    // `LazyLock` compiles the pattern once, on first use, and shares it afterwards.
    static NON_LETTER_OR_DIGIT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[^\p{L}\p{Nd}]").expect("valid Unicode categories"));
    let normalized = text.nfc().collect::<String>().to_lowercase();
    NON_LETTER_OR_DIGIT
        .replace_all(&normalized, "")
        .into_owned()
}

/// Normalizes Markdown and plain text into stable lowercase prose.
///
/// The result is the exact text that is embedded and stored with the record. The steps run
/// line by line first (front matter, headings, emphasis, tables, fences), then on the joined
/// text (links, URLs, box drawing), and last collapse all white space to single spaces.
pub fn normalize(input: &str) -> String {
    let source = remove_frontmatter(input);
    let lines = source
        .lines()
        .map(remove_heading_markers)
        .map(|line| remove_emphasis_markers(&line))
        .filter_map(filter_structural_line)
        .collect::<Vec<_>>()
        .join(" ");
    let text = remove_markdown_links(&lines);
    let text = remove_urls(&text);
    let text = remove_box_drawing(&text);
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Drops a leading `---` block (at most 49 lines of metadata). An unclosed block is not
/// front matter, so the input is returned unchanged rather than losing the whole file.
fn remove_frontmatter(input: &str) -> &str {
    let mut lines = input.split_inclusive('\n');
    if lines
        .next()
        .is_none_or(|line| line.trim_end_matches(['\r', '\n']) != "---")
    {
        return input;
    }
    let mut consumed = input.find('\n').map_or(input.len(), |index| index + 1);
    for line in lines.take(49) {
        consumed += line.len();
        let line = line.trim_end_matches(['\r', '\n']);
        if line == "---" || line == "..." {
            return &input[consumed..];
        }
    }
    input
}

/// Drops lines that carry layout and no prose: tables, code fences and rules.
fn filter_structural_line(line: String) -> Option<String> {
    if is_table_line(&line) || is_fence_or_decoration(&line) {
        return None;
    }
    Some(line)
}

/// Tells whether a line is a pipe table row or a table separator.
fn is_table_line(line: &str) -> bool {
    let trimmed = line.trim();
    (trimmed.starts_with('|') && trimmed.ends_with('|')) || is_table_separator(line)
}

/// Tells whether a line is a code fence marker or a decoration rule.
fn is_fence_or_decoration(line: &str) -> bool {
    line.starts_with("```") || is_decoration(line.trim())
}

/// Tells whether a line is the `---|---` row under a table header.
fn is_table_separator(line: &str) -> bool {
    let mut chars = line.chars().peekable();
    skip_char(&mut chars, '|');
    skip_run(&mut chars, char::is_whitespace);
    let prefix_len = skip_run(&mut chars, |ch| matches!(ch, '-' | ':'));
    if prefix_len == 0 {
        return false;
    }
    skip_run(&mut chars, |ch| matches!(ch, '-' | '|' | ' ' | ':'));
    skip_char(&mut chars, '|');
    chars.next().is_none()
}

/// Consumes the next character when it equals `expected`.
fn skip_char(chars: &mut Peekable<Chars<'_>>, expected: char) {
    if chars.peek() == Some(&expected) {
        chars.next();
    }
}

/// Consumes characters while `accepts` holds and returns how many were consumed.
fn skip_run(chars: &mut Peekable<Chars<'_>>, accepts: impl Fn(char) -> bool) -> usize {
    let mut count = 0;
    while chars.peek().is_some_and(|&ch| accepts(ch)) {
        chars.next();
        count += 1;
    }
    count
}

/// Tells whether a line is a horizontal rule (three or more of one rule character) or a line
/// of box drawing characters.
fn is_decoration(line: &str) -> bool {
    let mut chars = line.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    let allowed = is_ascii_rule(first, chars.clone());
    let box_line = is_box_rule(first, chars);
    (allowed && line.chars().count() >= 3) || box_line
}

/// Tells whether the rest of the line repeats the rule character `first`.
fn is_ascii_rule(first: char, rest: Chars<'_>) -> bool {
    matches!(first, '-' | '=' | '~' | '*') && rest.clone().all(|c| c == first)
}

/// Tells whether the rest of the line is made of box drawing characters.
fn is_box_rule(first: char, mut rest: Chars<'_>) -> bool {
    is_box_drawing(first) && rest.all(is_box_drawing)
}

/// Removes the leading `#` marks of a heading but keeps its text and indentation.
fn remove_heading_markers(line: &str) -> String {
    let indent = line.len() - line.trim_start().len();
    let heading = &line[indent..];
    let marker_len = heading.chars().take_while(|&c| c == '#').count();
    if (1..=6).contains(&marker_len) {
        format!("{}{}", &line[..indent], heading[marker_len..].trim_start())
    } else {
        line.to_owned()
    }
}

/// Removes `*` and `_` so bold and italic text reads as plain words.
fn remove_emphasis_markers(line: &str) -> String {
    line.chars().filter(|&ch| ch != '*' && ch != '_').collect()
}

/// Turns `[text](target)` into `text`. The target is a path or address, not prose.
/// A bracket without a full link is kept as written.
fn remove_markdown_links(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let Some(mid) = rest[open + 1..].find("](") else {
            out.push_str(&rest[open..]);
            return out;
        };
        let mid = open + 1 + mid;
        let Some(close) = rest[mid + 2..].find(')') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let close = mid + 2 + close;
        out.push_str(&rest[open + 1..mid]);
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

/// Removes `http://` and `https://` addresses up to the next white space.
fn remove_urls(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest
        .find("http://")
        .into_iter()
        .chain(rest.find("https://"))
        .min()
    {
        out.push_str(&rest[..start]);
        let end = rest[start..]
            .find(char::is_whitespace)
            .map_or(rest.len(), |n| start + n);
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// Removes box drawing and invisible characters, and turns other control characters into
/// spaces so that the words around them stay apart.
fn remove_box_drawing(input: &str) -> String {
    input.chars().filter_map(keep_or_space).collect()
}

/// Maps one character to the output: removed, a space, or itself.
fn keep_or_space(ch: char) -> Option<char> {
    if is_removed_char(ch) {
        None
    } else if ch.is_control() {
        Some(' ')
    } else {
        Some(ch)
    }
}

/// Tells whether a character is dropped from the output entirely.
fn is_removed_char(ch: char) -> bool {
    is_box_drawing(ch) || is_zero_width(ch) || (ch.is_control() && !ch.is_whitespace())
}

/// The Unicode box drawing block, used by text diagrams.
fn is_box_drawing(c: char) -> bool {
    ('\u{2500}'..='\u{257F}').contains(&c)
}
/// Invisible characters (zero-width and direction marks) that would change the text
/// without being readable.
fn is_zero_width(c: char) -> bool {
    matches!(c, '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}')
}

#[cfg(test)]
mod refactor_tests {
    use super::*;

    #[test]
    fn table_separator_accepts_leading_pipe_and_leading_spaces() {
        assert!(is_table_separator("|---"));
        assert!(is_table_separator("  :--  --"));
    }

    #[test]
    fn table_separator_rejects_empty_or_missing_dash_prefix() {
        assert!(!is_table_separator(""));
        assert!(!is_table_separator("|| -"));
        assert!(!is_table_separator("x--"));
    }

    #[test]
    fn table_separator_rejects_text_after_the_dash_run() {
        assert!(!is_table_separator("--- x"));
        assert!(is_table_separator("-|-"));
    }

    #[test]
    fn decoration_accepts_three_or_more_repeated_rule_characters() {
        assert!(is_decoration("---"));
        assert!(is_decoration("***"));
        assert!(!is_decoration("--"));
        assert!(!is_decoration("~~"));
    }

    #[test]
    fn decoration_rejects_empty_and_mixed_rule_lines() {
        assert!(!is_decoration(""));
        assert!(!is_decoration("-=-"));
        assert!(!is_decoration("-x-"));
    }

    #[test]
    fn decoration_accepts_box_drawing_rule_lines_only() {
        assert!(is_decoration("────"));
        assert!(!is_decoration("─x─"));
    }

    #[test]
    fn structural_filter_drops_table_rows_separators_fences_and_rules() {
        assert_eq!(filter_structural_line("| a |".to_owned()), None);
        assert_eq!(filter_structural_line("-|-".to_owned()), None);
        assert_eq!(filter_structural_line("```rust".to_owned()), None);
        assert_eq!(filter_structural_line("  ---".to_owned()), None);
        assert_eq!(
            filter_structural_line("| a".to_owned()),
            Some("| a".to_owned())
        );
        assert_eq!(
            filter_structural_line("  text".to_owned()),
            Some("  text".to_owned())
        );
    }

    #[test]
    fn box_drawing_removal_drops_invisible_characters_and_turns_tabs_into_spaces() {
        assert_eq!(remove_box_drawing("a─b"), "ab");
        assert_eq!(remove_box_drawing("a\tb"), "a b");
        assert_eq!(remove_box_drawing("a\u{7}b"), "ab");
        assert_eq!(remove_box_drawing("a\u{200B}b"), "ab");
        assert_eq!(remove_box_drawing("a\u{a0}b"), "a\u{a0}b");
    }

    #[test]
    fn skip_char_consumes_the_expected_character_only() {
        let mut chars = "|x".chars().peekable();
        skip_char(&mut chars, '|');
        assert_eq!(chars.next(), Some('x'));
        let mut other = "x".chars().peekable();
        skip_char(&mut other, '|');
        assert_eq!(other.next(), Some('x'));
    }

    #[test]
    fn skip_run_consumes_matching_characters_and_counts_them() {
        let mut chars = "--:x".chars().peekable();
        assert_eq!(skip_run(&mut chars, |ch| matches!(ch, '-' | ':')), 3);
        assert_eq!(chars.next(), Some('x'));
    }

    #[test]
    fn table_line_is_a_pipe_row_or_a_separator() {
        assert!(is_table_line("| a |"));
        assert!(is_table_line("-|-"));
        assert!(!is_table_line("| a"));
    }

    #[test]
    fn fence_or_decoration_matches_code_fences_and_rules() {
        assert!(is_fence_or_decoration("```rust"));
        assert!(is_fence_or_decoration("---"));
        assert!(!is_fence_or_decoration("text"));
    }

    #[test]
    fn ascii_rule_needs_repeated_rule_characters_after_the_first() {
        assert!(is_ascii_rule('-', "--".chars()));
        assert!(!is_ascii_rule('-', "=-".chars()));
        assert!(!is_ascii_rule('x', "xx".chars()));
    }

    #[test]
    fn box_rule_needs_only_box_drawing_characters() {
        assert!(is_box_rule('─', "──".chars()));
        assert!(!is_box_rule('─', "x".chars()));
        assert!(!is_box_rule('x', "x".chars()));
    }

    #[test]
    fn keep_or_space_drops_removable_characters_and_spaces_other_controls() {
        assert_eq!(keep_or_space('a'), Some('a'));
        assert_eq!(keep_or_space('\t'), Some(' '));
        assert_eq!(keep_or_space('─'), None);
        assert_eq!(keep_or_space('\u{7}'), None);
    }

    #[test]
    fn removable_character_covers_box_drawing_zero_width_and_non_space_controls() {
        assert!(!is_removed_char('x'));
        assert!(!is_removed_char('\t'));
        assert!(is_removed_char('─'));
        assert!(is_removed_char('\u{200B}'));
        assert!(is_removed_char('\u{7}'));
    }
}
