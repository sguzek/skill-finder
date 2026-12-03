//! Pinned outputs of the text preparation in both preprocessing copies.
//! Every expected value was computed by running the original code.

use skill_finder::indexing::preprocess as indexing;
use skill_finder::preprocess as search;

/// (input, normalized output). Both copies share `normalize`, so both must match this table.
const NORMALIZE_TABLE: &[(&str, &str)] = &[
    ("", ""),
    (" \t\n\r\n  ", ""),
    ("Hello World", "hello world"),
    (
        "Caf\u{e9} na\u{ef}ve r\u{e9}sum\u{e9}",
        "caf\u{e9} na\u{ef}ve r\u{e9}sum\u{e9}",
    ),
    (
        "Cafe\u{301} nai\u{308}ve re\u{301}sume\u{301}",
        "cafe\u{301} nai\u{308}ve re\u{301}sume\u{301}",
    ),
    ("\u{dc}ber gr\u{fc}n", "\u{fc}ber gr\u{fc}n"),
    ("U\u{308}ber gru\u{308}n", "u\u{308}ber gru\u{308}n"),
    (
        "日本語 テキスト Ελληνικά Русский العربية",
        "日本語 テキスト ελληνικά русский العربية",
    ),
    (
        "🚀 Launch 👍🏽 family 👨\u{200d}👩\u{200d}👧 done",
        "🚀 launch 👍🏽 family 👨👩👧 done",
    ),
    (
        "e\u{301}\u{302}\u{323} stacked marks",
        "e\u{301}\u{302}\u{323} stacked marks",
    ),
    (
        "a\u{200B}b\u{FEFF}c\u{2060}d\u{202E}e\u{180E}f\u{200D}g",
        "abcdefg",
    ),
    (
        "a\u{0007}b\u{0000}c\u{001b}[31mred\u{001b}[0m",
        "abc[31mred[0m",
    ),
    ("x\u{000B}y\u{000C}z\u{0085}w", "x y z w"),
    ("tab\there\nnew\r\nline\rcr", "tab here new line cr"),
    ("a\u{00A0}b\u{3000}c\u{2003}d", "a b c d"),
    ("┌──┐\n│ box │\n└──┘", "box"),
    ("═══ \n╔═╗ text ╚═╝", "text"),
    ("---\ntitle: x\n---\nbody", "body"),
    ("---\r\nkey: v\r\n...\r\nbody\r\n", "body"),
    (
        "---\ntitle: open\nbody no close",
        "title: open body no close",
    ),
    ("---\nk: v\n---", ""),
    ("---", ""),
    ("## **Bold** and _italic_", "bold and italic"),
    ("#Heading snake_case 3*4", "heading snakecase 34"),
    ("snake_case *open", "snakecase open"),
    ("**outer *inner* outer**", "outer inner outer"),
    (
        "# H1\n###### H6\n####### H7\n#nospace\n   ## indented\n#",
        "h1 h6 ####### h7 nospace indented",
    ),
    (
        "before\n| A | B |\n|:---|---:|\na | b\nafter",
        "before a | b after",
    ),
    ("||---\n- \t-\n---", "||--- - -"),
    ("|:---:|\n-:|\n: - :\n--- |\n | x |", ""),
    ("-|-\n:-\n-\n:", ""),
    (
        "before\n```rust\nlet answer = 42;\n```\nafter",
        "before let answer = 42; after",
    ),
    ("  ```indented fence\n```", "```indented fence"),
    (
        "Heading\n---\n===\n~~~\n***\n────\n│Box│ text",
        "heading box text",
    ),
    ("-----\n--\n-=-\n~~~~\n═══\n*-*\n\u{2500}x", "-=- x"),
    (
        "See [the guide](https://example.test/a) and https://host.test/x now",
        "see the guide and now",
    ),
    ("[a](http://x) and [b](https://y", "a and [b]("),
    ("[unclosed](", "[unclosed]("),
    ("text [a] b [x](y)z", "text a] b [xz"),
    ("see https://a.test/x now", "see now"),
    ("http://a.test\nnext https://b.test/c\tend", "next end"),
    (
        "one\u{200B}two\nthree\u{0007} four\twords",
        "onetwo three four words",
    ),
    (" \tMiXeD\n  CASE  ", "mixed case"),
    ("## Hello **WORLD** https://example.test", "hello world"),
    ("word\u{00a0}\u{2028}\u{2029}sep", "word sep"),
    ("|---\n  :--\n |:- \n| - \n", "|:-"),
    ("x |\n| y\nz", "x | | y z"),
    ("==\n~~\n- -\n~~~", "== ~~"),
    ("-x-\n-=-\n--a", "-x- -=- --a"),
    ("a\n:\n-", "a"),
    ("|", ""),
    ("--- x", "--- x"),
    ("x\n\n---\n", "x"),
    ("a\tb\u{85}c\u{7}d", "a b cd"),
];

/// (name, description, raw body, search skill_text, indexing skill_text).
const SKILL_TABLE: &[(&str, &str, &str, &str, &str)] = &[
    ("", "", "", "", ""),
    (
        "My Skill",
        "A **description**",
        "---\nmeta: value\n---",
        "my skill. a description",
        "a description",
    ),
    ("", "  A tool  ", "# Body", "a tool. body", "a tool"),
    ("A useful name", "", "# Body", "a useful name. body", ""),
    (
        "Name",
        "Caf\u{e9} **x**",
        "body text",
        "name. caf\u{e9} x. body text",
        "caf\u{e9} x",
    ),
    ("名前", "説明 ─ box", "", "名前. 説明 box", "説明 box"),
    (
        "n",
        "d",
        "raw with https://x.test end",
        "n. d. raw with end",
        "d",
    ),
    (
        "Changed Name",
        "A **description**",
        "Completely changed body",
        "changed name. a description. completely changed body",
        "a description",
    ),
];

/// Long or frontmatter-boundary inputs: (input, output length, output FNV-1a hash).
fn dynamic_cases() -> Vec<(String, usize, u64)> {
    let closes_50 = format!(
        "---\n{}\n---\nBody",
        (2..50)
            .map(|n| format!("line{n}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let closes_51 = format!(
        "---\n{}\n---\nBody",
        (2..=50)
            .map(|n| format!("line{n}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let long = "Lorem **ipsum** dolor [sit](https://x.test/a) amet ─ 日本 ".repeat(120);
    vec![
        (closes_50, 4, 14_793_735_007_222_968_981),
        (closes_51, 339, 775_135_134_792_476_206),
        (long, 4079, 13_959_260_055_021_486_855),
    ]
}

fn fnv1a(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[test]
fn search_normalize_matches_pinned_outputs_for_every_table_input() {
    for (input, expected) in NORMALIZE_TABLE {
        assert_eq!(search::normalize(input), *expected, "input {input:?}");
    }
}

#[test]
fn indexing_normalize_matches_pinned_outputs_for_every_table_input() {
    for (input, expected) in NORMALIZE_TABLE {
        assert_eq!(indexing::normalize(input), *expected, "input {input:?}");
    }
}

#[test]
fn search_normalize_matches_pinned_length_and_hash_for_long_and_boundary_inputs() {
    for (input, length, hash) in dynamic_cases() {
        let output = search::normalize(&input);
        assert_eq!(output.len(), length);
        assert_eq!(fnv1a(&output), hash);
    }
}

#[test]
fn indexing_normalize_matches_pinned_length_and_hash_for_long_and_boundary_inputs() {
    for (input, length, hash) in dynamic_cases() {
        let output = indexing::normalize(&input);
        assert_eq!(output.len(), length);
        assert_eq!(fnv1a(&output), hash);
    }
}

#[test]
fn search_skill_text_uses_name_description_and_body_as_pinned() {
    for (name, description, raw, expected, _) in SKILL_TABLE {
        assert_eq!(search::skill_text(name, description, raw), *expected);
    }
}

#[test]
fn indexing_skill_text_uses_only_the_description_as_pinned() {
    for (name, description, raw, _, expected) in SKILL_TABLE {
        assert_eq!(indexing::skill_text(name, description, raw), *expected);
    }
}

#[test]
fn both_copies_report_preprocessing_version_two() {
    assert_eq!(search::PREPROCESSING_VERSION, 2);
    assert_eq!(indexing::PREPROCESSING_VERSION, 2);
}
