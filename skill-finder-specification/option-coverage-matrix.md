# Option coverage matrix

## Purpose

This file lists every command, option and input mode that the specifications define, and the required test coverage. Add a new option here when specifying it. When implementing it, update `tests/option_matrix.rs` to verify that the option parses and appears in the appropriate help.

Sources: [combined command contract](combined-command-options-proposal.md), [migrate contract](migrate-contract.md), [agent registry contract](agent-registry-contract.md), [unified utility contract](unified-utility-contract.md), [configuration contract](config-contract.md), [indexer commands](skill-indexer-commands.md).

## Required tests for every cell

For every option and every command marked `yes`, the test suite has:

1. **Parse**: the long name, the `--opt=value` form where a value exists, and a unique prefix where the command allows it.
2. **Behavior**: an end-to-end test that shows the effect on output or on the files.
3. **Help**: the option appears in that command's help and in the global help where the contract lists it.

For every cell marked `no`, a **rejection** test shows exit code 2, an actionable message, and no file, index or model change. A missing value, a repeated single-value option and a conflicting pair also exit with code 2.

## Matrix

| Option | build | rebuild | search | list | stats | migrate | Value |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `--config PATH` | yes | yes | yes | yes | yes | yes | path |
| `--index-name NAMES` | yes | yes | yes | yes | yes | yes (one destination) | [Exact names](named-indexes.md#selection-and-results) |
| `--index-path PATH` | yes | yes | yes | yes | yes | yes | path |
| `--skills-root PATHS` | yes (repeatable) | no | no | no | no | yes (one destination) | [Ordered paths](config-contract.md#ordered-skills-roots) for build. Migration applies the single destination rule below. |
| `--skill-root PATH` | no | no | no | no | no | yes | [First path wins](migrate-contract.md#skills-root-requirement). Test one warning for lists, repetition and mixed spellings. |
| `--help`, `-h` | yes | yes | yes | yes | yes | yes | none |
| `--summary` (`--sum`) | yes | yes | no | no | no | no | none |
| `--description TEXT` | yes | yes | no | no | no | no | text |
| `--discovery-depth N` | yes | no | no | no | no | no | integer |
| `--exclude-path GLOB` (repeatable) | yes | no | no | no | no | no | glob |
| `--top-n N` | no | no | yes | no | no | no | integer |
| `--debug` | no | no | yes | no | no | no | none |
| `--root-only` | no | no | yes | yes | no | no | none |
| `--all` | no | no | yes | yes | no | no | none |
| `--verbose` | yes | yes | no | yes | no | no | none |
| `--regex PATTERN` | no | no | no | yes | no | yes | pattern |
| `--exclude` | no | no | no | no | no | yes (needs wildcard or regex) | none |
| `--source NAME` | no | no | no | no | no | yes | One source index. Test alone and with agent scope filters. |
| `--agent NAME` | no | no | yes (one) | yes (one) | yes (one) | yes (list) | name or comma list |
| `--skill-source PATH` | no | no | no | no | no | yes (repeatable, instead of `--agent`) | skill directory path |
| `--dry-run` | no | no | no | no | no | yes | none |
| `--dry-run-json-report` | no | no | no | no | no | yes (implies `--dry-run`) | none |
| `--persist-plan [PATH]` | no | no | no | no | no | yes | optional path |
| `--no-confirm` | no | no | no | no | no | yes | none |
| `--force-rebuild` | no | no | no | no | no | yes | none |

Positional input: `search` takes query words; `list` and `migrate` take one optional wildcard pattern. No other command takes positional input.

## Named selection and transfer cases

Exercise both entry points with omitted, single and multiple names, unknown, duplicate and empty names, ambiguous `--index`, conflicting path selection and redirected JSON. Verify [grouping and local replacement](named-indexes.md#acceptance), independent publications and the [migration cases](migrate-contract.md#acceptance) including wildcard and regex inversion, both preview formats and scope preservation.

## Command and input modes

| Mode | Behavior to test |
| --- | --- |
| Command prefixes | Unique prefixes (`b`, `r`, `se`, `l`, `st`, `m`); an exact full name wins; `s` is ambiguous. |
| Options without a command | Exit code 2 with a message that names the commands. |
| Default search | A bare query selects `search`; with redirected stdin a JSON object or array is accepted. |
| Redirected stdin | An explicit maintenance command is not turned into a search; `migrate` without a pattern or dry run exits 2 and never reads the input. |
| JSON search input | Single request and batch; stdin JSON overrides positional queries and search flags; selectors still apply. |
| `SKILL_ROOT` | Selects an ordered semicolon-separated list of roots as the config contract says; `migrate` counts it as an established root. |
| `--opt=value` | Accepted for every value option. |
| Help without configuration | Global and migrate help show all built-in registry names with their default user skill folders. |
| Option prefixes | Unique prefixes expand within each command's vocabulary; `--exclude` is exact in `migrate` and a prefix of `--exclude-path` in `build`; `--dry-run` is exact and beats `--dry-run-json-report`; `--dry` is ambiguous; `--persist-plan` takes an optional value (the next word, unless it starts with `-`), also as `--persist-plan=PATH`, and `--per` is a unique prefix. |

## Required migrate scenarios

Each scenario runs once with `--dry-run` (text and JSON) and once for real. The dry-run plan and the real result must match.

1. Unique skills only.
2. Identical copies in two agents.
3. Differing copies, both selected (scope folders), and one selected (global).
4. Existing destination with an equal digest, and with a different digest (conflict).
5. `--regex`, with and without `--exclude`, including an invalid pattern and an empty selection.
6. Symbolic link, junction, folder that holds a link, `skill-finder`, an invalid skill, a plugin-managed skill.
7. Agent folder missing, redirected by a variable, redirected and missing, two agents at one physical folder, overlap with the root, unknown agent, repeated agent.
8. No established root (exit 2), `--skills-root` as the only source of the root, `SKILL_ROOT`.
9. Bootstrap absent, identical, different (backup), and source missing.
10. Interrupted or failed copy and a safe retry; failed closing build keeps the earlier index usable.
11. A missing index (the closing build creates it) and an existing schema 1 index (the closing build updates it).
12. Search after migration: a global skill, `--agent` scoped skill, and a skill that an agent copy hides.
13. Repeated explicit sources using `--skill-source PATH` and `--skill-source=PATH`, including literal `~/` and `$HOME/` prefixes, Windows separator variants, and paths relative to the invocation directory.
14. Missing sources or combining `--skill-source` with `--source` or `--agent`, duplicate and nested physical source paths, explicit sources overlapping the destination, and an explicit path directly to the bootstrap all fail before any change.
15. The `skill-finder` bootstrap stays in every source, including a mixed-case folder name, a matching filter, or an identical destination copy. Both source selectors report `skip_bootstrap`.
