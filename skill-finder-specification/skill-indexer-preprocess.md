# Indexer preprocessing module

## Responsibility

Convert a skill's frontmatter description into stable, normalised prose for semantic comparison. The finder applies the same normalization rules to a query string.

## Contract version

These rules are `preprocessing_version` **2**. This integer is recorded in the selected index's `embedding_parameters`. Increase it whenever input selection or normalization changes so that any input produces different output. The finder accepts only supported preprocessing versions under the [index selection contract](index-selection-contract.md#finder-encoder-settings).

## Interface

`normalize(input: &str) -> String` applies the twelve steps below to raw text and returns normalised text. The indexer and finder pass that text to the [encoder's input preparation](skill-indexer-embedding.md#text-preparation).

- Stored skill embedding text is `normalize(description)`, where `description` is the parsed YAML frontmatter value. Do not append the skill name, body, headings, examples, paths, other metadata, or synthetic separators. Do not substitute other skill content when the normalized description is empty.
- Query: the finder passes the raw query to `normalize`. Callers do not pre-process input.

The published `name` remains available for literal-name matching as a separate metadata field. It contributes to semantic input only if its text already occurs within the description itself. Reading the source file for discovery or validation does not make its other content eligible for semantic encoding.

## Required behavior

Apply the following steps in order. Steps that target structures absent from plain text (frontmatter, fences, tables) are no-ops and do not need special handling.

1. Remove YAML frontmatter. It exists only when the first line is exactly `---`. It ends at the next line that is exactly `---` or `...`, which must occur within the first 50 lines. If no closing line is found, there is no frontmatter and nothing is removed. The delimiter lines are removed with the content between them.
2. Remove heading markers (`#`), preserving heading text.
3. Remove emphasis markers (`**`, `*`, `__`, `_`).
4. Remove table rows: any line whose trimmed text starts and ends with `|`, and any separator line matching `^\|?\s*[-:]+[-| :]*\|?$`. Other lines are left unchanged, even if they contain `|`.
5. Remove code fence delimiter lines (lines beginning with ` ``` `); preserve content between fences.
6. Remove URLs. First replace Markdown links `[text](url)` with `text`. Then remove every match of `https?://\S+`.
7. Remove decoration lines: lines made only of three or more repetitions of one of `-`, `=`, `~`, `*`, or made only of box-drawing characters (U+2500–U+257F).
8. Remove box-drawing Unicode characters (U+2500–U+257F).
9. Remove non-printable, control, and zero-width characters.
10. Collapse all whitespace runs to a single space.
11. Trim leading and trailing whitespace.
12. Lowercase the result.

Processing the same input twice must give the same result.

## Change key

`change_key(text: &str) -> String` decides whether a skill's prepared text changed in a way that needs a new vector. `build` and `rebuild` compare the key of the freshly prepared text with the key of the stored `embedding_text` under the [lifecycle rules](skill-indexer-index.md). Equal keys, with an equal identity, mean the stored vector is reused.

1. Apply Unicode normalization form NFC.
2. Convert to Unicode lowercase.
3. Keep only Unicode letters and digits. Drop every other character: spaces, punctuation, symbols, emoji, box-drawing characters and ASCII art.

Word order is kept. Accents are not folded: `ç`, `ą`, `ę` and `ł` stay different from `c`, `a`, `e` and `l`. Both spellings of an accented letter (one character, or a base letter plus a combining mark) give the same key because of step 1. Digits count, so `v2` and `v3` have different keys. Scripts without case, such as Chinese, Japanese and Korean, are kept as they are.

The key is computed when it is needed from the two texts. It is never stored, so a later change of this rule leaves no stale stored value. The key is not part of the preprocessing version: a change of this rule does not require a new `preprocessing_version`, because it never changes an embedding input.

Known limit: dropping symbols makes `C++` and `C#` both give `c`. Descriptions are long, so the other words almost always differ.

## Acceptance conditions

Normalization tests distinguish headings from decoration, fence delimiters from enclosed content, URLs from adjacent words, and Markdown link text from its URL. A horizontal rule `---` in a text value is not treated as frontmatter. Repeated processing is stable. Uppercase and mixed-case input produces the same output as the equivalent lowercase input.

Given the description `Review Rust code`, the stored embedding text is `review rust code`. Changing only the skill name or body while retaining that description produces identical embedding input; changing the description can change it. Empty and nonempty bodies produce the same input for identical descriptions. The semantic input is always description-only. Change-key tests: `Review Rust code!` and `review  rust-code` have equal keys; `Review Rust code` and `Audit Rust code` do not; `v2` and `v3` do not; `Łódź` and `lodz` do not; `é` written as one character and as `e` plus a combining acute accent have equal keys; `C++` and `C#` have equal keys (known limit).
