use skill_finder::indexing as skill_indexer;

use skill_indexer::preprocess::{PREPROCESSING_VERSION, change_key, normalize, skill_text};

#[test]
fn change_keys_keep_letters_digits_and_word_order() {
    // Canonical normalization, case, and syntax may vary without changing the key.
    for (left, right) in [
        ("Review Rust code!", "review  rust-code"),
        ("é", "e\u{301}"),
        ("C++", "C#"),
    ] {
        assert_eq!(change_key(left), change_key(right));
    }
    for (left, right) in [
        ("Review", "Audit"),
        ("v2", "v3"),
        ("Łódź", "lodz"),
        ("Rust code", "code Rust"),
    ] {
        assert_ne!(change_key(left), change_key(right));
    }
    assert_eq!(change_key("编程 ١²½"), "编程١");
}

#[test]
fn removes_frontmatter_closed_by_yaml_marker_within_first_fifty_lines() {
    // The YAML header is metadata and must not enter semantic text.
    let input = "---\ntitle: Secret\n...\n# Visible";
    assert_eq!(normalize(input), "visible");
}

#[test]
fn retains_frontmatter_without_close_in_first_fifty_lines() {
    // An unclosed or late-closed header is ordinary text by contract.
    let late = format!(
        "---\n{}\n---\nBody",
        (2..=50)
            .map(|n| format!("line{n}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert!(normalize(&late).contains("line50"));
    assert!(normalize("---\ntitle: Open\nBody").contains("title: open"));
}

#[test]
fn removes_frontmatter_closing_on_line_fifty_but_not_line_fifty_one() {
    // The 50-line cap includes the closing delimiter line.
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
    assert_eq!(normalize(&closes_50), "body");
    assert!(normalize(&closes_51).contains("line50 body"));
}

#[test]
fn removes_headings_and_emphasis_while_preserving_the_words() {
    // Markdown styling markers are removed even when unmatched.
    assert_eq!(normalize("## **Bold** and _italic_"), "bold and italic");
    assert_eq!(normalize("#Heading snake_case 3*4"), "heading snakecase 34");
    assert_eq!(normalize("snake_case *open"), "snakecase open");
    assert_eq!(normalize("**outer *inner* outer**"), "outer inner outer");
}

#[test]
fn removes_table_rows_and_separator_lines_without_stripping_inline_pipes() {
    // Only whole table-shaped lines disappear.
    assert_eq!(
        normalize("before\n| A | B |\n|:---|---:|\na | b\nafter"),
        "before a | b after"
    );
}

#[test]
fn removes_only_table_separators_matching_the_spec_pattern() {
    // A separator must begin with a dash or colon after at most one optional pipe.
    assert_eq!(normalize("||---\n- \t-\n---"), "||--- - -");
}

#[test]
fn removes_fence_delimiters_and_preserves_fenced_content() {
    // Code content remains searchable while fence markers disappear.
    assert_eq!(
        normalize("before\n```rust\nlet answer = 42;\n```\nafter"),
        "before let answer = 42; after"
    );
}

#[test]
fn replaces_markdown_links_with_text_and_removes_urls_without_joining_words() {
    // URL removal must preserve adjacent prose boundaries.
    assert_eq!(
        normalize("See [the guide](https://example.test/a) and https://host.test/x now"),
        "see the guide and now"
    );
}

#[test]
fn removes_decoration_and_box_drawing_but_keeps_heading_text() {
    // Decoration-only lines disappear, while meaningful text remains.
    assert_eq!(
        normalize("Heading\n---\n===\n~~~\n***\n────\n│Box│ text"),
        "heading box text"
    );
}

#[test]
fn removes_control_and_zero_width_characters_without_merging_words() {
    // Invisible characters are removed and whitespace boundaries remain stable.
    assert_eq!(
        normalize("one\u{200B}two\nthree\u{0007} four\twords"),
        "onetwo three four words"
    );
}

#[test]
fn collapses_whitespace_trims_and_lowercases() {
    // Normalized output has stable spacing, edges, and case.
    assert_eq!(normalize(" \tMiXeD\n  CASE  "), "mixed case");
}

#[test]
fn normalization_is_idempotent_and_version_is_two() {
    // Stable normalization lets the indexer and finder share versioned output.
    let once = normalize("## Hello **WORLD** https://example.test");
    assert_eq!(normalize(&once), once);
    assert_eq!(PREPROCESSING_VERSION, 2);
}

#[test]
fn assembles_only_the_normalized_description() {
    // Skill names and source bodies must not alter semantic input.
    assert_eq!(
        skill_text("My Skill", "A **description**", "---\nmeta: value\n---"),
        "a description"
    );
    assert_eq!(
        skill_text(
            "Changed Name",
            "A **description**",
            "Completely changed body"
        ),
        "a description"
    );
}

#[test]
fn empty_description_stays_empty_despite_name_and_body() {
    // No other source content may be substituted for an empty description.
    assert_eq!(skill_text("A useful name", "", "# Body"), "");
}
