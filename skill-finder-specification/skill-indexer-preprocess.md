# Indexer preprocessing module

## Responsibility

Convert a skill document into stable, normalised prose for semantic comparison. The finder applies the same rules to a query string.

## Contract version

These rules are `preprocessing_version` **1**. This integer is recorded in the selected index's `embedding_parameters`. Increase it whenever a step is added, removed, or changed so that any input produces different output. The finder accepts only supported preprocessing versions under the [index selection contract](index-selection-contract.md#finder-encoder-settings).

## Interface

`normalize(input: &str) -> String` applies the twelve steps below to raw text and returns normalised text. Assembly of the embedding text is the caller's job:

- Skill embedding text: take `normalize(name)`, `normalize(description)`, and `normalize(raw SKILL.md content)`, drop any empty part, and join the rest with `". "`. An empty body therefore leaves `"{name}. {description}"` with no trailing separator.
- Query: the finder passes the raw query to `normalize`. Callers do not pre-process input.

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

Tests distinguish headings from decoration, fence delimiters from enclosed content, URLs from adjacent words, and Markdown link text from its URL. A horizontal rule `---` in the middle of a document is not treated as frontmatter. Repeated processing is stable. An empty body still leaves the skill name and description available for embedding, with no trailing period. Uppercase and mixed-case input produces the same output as the equivalent lowercase input.
