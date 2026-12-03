# Indexer preprocessing module

## Responsibility

Convert a skill's frontmatter description into stable, normalised prose for semantic comparison. The finder applies the same normalization rules to a query string.

## Contract version

These rules are `preprocessing_version` **2**. This integer is recorded in the selected index's `embedding_parameters`. Increase it whenever input selection or normalization changes so that any input produces different output. Version-1 document vectors are incompatible with this description-only contract and require a complete rebuild; they must not be reused or relabelled as version 2. The finder accepts only supported preprocessing versions under the [index selection contract](index-selection-contract.md#finder-encoder-settings).

## Interface

`normalize(input: &str) -> String` applies the twelve steps below to raw text and returns normalised text. Assembly of the embedding text is the caller's job:

- Skill embedding text: use only `normalize(description)`, where `description` is the parsed YAML frontmatter value. The configured document prefix is applied afterward under the [provider contract](embedding-provider-contract.md#prepared-input-and-identity). Do not append the skill name, body, headings, examples, paths, other metadata, or synthetic separators. Do not substitute other skill content when the normalized description is empty.
- Query: the finder passes the raw query to `normalize`. Callers do not pre-process input.

The published `name` remains available for literal-name matching as a separate metadata field. It contributes to semantic input only if its text already occurs within the description itself. Reading the source file for discovery, validation, or digest calculation does not make its other content eligible for semantic encoding.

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

## Acceptance conditions

Normalization tests distinguish headings from decoration, fence delimiters from enclosed content, URLs from adjacent words, and Markdown link text from its URL. A horizontal rule `---` in a text value is not treated as frontmatter. Repeated processing is stable. Uppercase and mixed-case input produces the same output as the equivalent lowercase input.

Given the description `Review Rust code` and an empty document prefix, the exact document embedding input is `review rust code`. Changing only the skill name or body while retaining that description produces identical embedding input; changing the description can change it. Empty and nonempty bodies produce the same input for identical descriptions. A nonempty configured prefix is prepended exactly once. Source-file digest changes may still trigger re-embedding under the lifecycle rules, but the semantic input remains description-only. Version-1 vectors are never reused in a version-2 build, even for unchanged source digests.
