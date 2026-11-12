# Indexer discovery module

## Responsibility

Find candidate `SKILL.md` files under the configured skills root, validate each skill's identifying information, and classify records as plain, nested, or duplicate.

## Required behavior

- Select candidate directories according to the depth, inclusion, and exclusion parameters in the [shared configuration contract](config-contract.md). Matching excluded paths and descendants are not read or processed at all, even when another parameter would select them.
- A skill folder must directly contain `SKILL.md`. A valid file is UTF-8 with delimited YAML frontmatter, nonempty `name` and `description`, and a `name` matching the folder name. The comparison is exact after both values are Unicode NFC normalised; it is case-sensitive. The folder name is taken from the directory entry as the filesystem reports it. Unknown frontmatter fields do not affect validity.
- Mark each valid candidate as plain or nested by its directory depth. A direct child of `skills_root` is plain; anything deeper is nested. Mark a losing same-name candidate as duplicate. Every valid discovered skill remains eligible for indexing regardless of classification.
- A broken skill is omitted from index records, with every validation failure reported as a timestamped warning in the selected destination's diagnostic log under the [data contract](data-contract.md#publication-and-recovery). A valid nested or duplicate skill is also reported as a timestamped warning, even though it is indexed. Each indexing run reports every such discovery, including unchanged files.
- Never traverse a symlink cycle or follow a link outside the root. Depth is the number of directory components traversed from the skills root along the path as followed; a symlink to a directory inside the root counts as one level at the place where it is found, regardless of where its target lies.
- Among records with the same name, a plain record wins over a nested one. Among the remaining candidates, the winner is the record whose relative path (forward-slash separated) sorts first in Unicode code-point order. For example `aaa/SKILL.md` wins over `bbb/SKILL.md`. Log a warning naming the winner's path and the loser's path, and mark every losing record duplicate.

## Failure codes

A broken skill is reported with one or more of these codes. When several apply, report them in one warning joined by `; `.

| Code | Meaning |
| --- | --- |
| `not_a_file` | `SKILL.md` exists but is not a regular file. |
| `not_utf8` | The file is not valid UTF-8. |
| `no_frontmatter` | The file does not start with a `---` line. |
| `unclosed_frontmatter` | The opening `---` has no closing `---` or `...`. |
| `invalid_yaml` | The frontmatter is not valid YAML. |
| `missing_name` | `name` is absent or empty. |
| `missing_description` | `description` is absent or empty. |
| `name_mismatch` | `name` does not match the folder name. |

## Acceptance conditions

Fixtures covering valid, malformed, nested, duplicated, linked, and excluded skills produce the expected valid record set and a timestamped warning for every broken, nested, or duplicate discovery. An excluded path is never opened, validated, embedded, logged as a skill, or published, even if an include glob selects it. A similarly named path that does not match the exclusion glob remains eligible.

Two valid records may have the same name but retain distinct relative file paths. The first plain record in path order wins canonical-name selection; if no plain record exists, the first nested record in path order wins.
