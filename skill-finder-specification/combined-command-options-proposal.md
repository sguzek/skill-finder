# Combined command contract

## Command contract

The application is one `skill-finder` executable under the [unified utility contract](unified-utility-contract.md). Its invocation is `skill-finder command [options]`; search additionally accepts query arguments. The supported command names are exactly `build`, `rebuild`, `search`, `list`, `stats`, `migrate`. Full command names and unique prefixes are accepted; an exact full name takes precedence over longer matching names.

| Command | Behavior | Example |
| --- | --- | --- |
| `build` | Create a missing index or incrementally refresh the selected index. Reuse compatible unchanged vectors; embed changed/new valid skills and remove deleted/excluded records. Identity/profile changes require complete recomputation under the lifecycle contract. | `skill-finder build --summary` |
| `rebuild` | Recompute all valid discovered skills and atomically replace the selected index. Preserve the prior usable index on failure. | `skill-finder rebuild --summary` |
| `search` | Search the selected existing index using its encoder identity; never build or acquire a model implicitly. | `skill-finder search "python code review" --debug` |
| `list` | List indexed skill names, optionally filtered by name and root/nested scope; never initialize a model or scan sources. | `skill-finder list '[AB]*' --verbose` |
| `stats` | Report the selected index's count, build time/age, encoder, warnings and diagnostic location without initializing a model. | `skill-finder stats` |
| `migrate` | Move the skills of one or more agents from their own skill folders into the skills root, detect identical copies across agents, install the bootstrap skill in each agent folder and run an incremental build. Interactive unless `--dry-run` or `--regex` is given. Defined by the [migrate contract](migrate-contract.md). | `skill-finder migrate --agent claude,codex --dry-run` |

The `rebuild` command itself requests full recomputation. Neither `--rebuild` nor `--force` is needed to select that behavior. Index validation and source-skill validation remain part of the relevant operations; `validate` is not an additional public command in this command set.

## Default search and input dispatch

When no command and no option is supplied, select `search`. Bare query arguments therefore support `skill-finder "python code review"`; with redirected stdin, `skill-finder` accepts the existing JSON object or nonempty array. Selecting default search without any query produces the existing missing-query error, rather than rebuilding, prompting or guessing a query.

When options are supplied, require an explicit command: for example, `skill-finder search "python code review" --debug`. Options without a command fail with an actionable argument error directing the caller to the appropriate command. The top-level `--help`/`-h` request remains a help operation and does not require a command.

Resolve an explicit command before interpreting redirected stdin. Maintenance commands run even when stdin is redirected. The exception is the interactive checklist or confirmation of `migrate`, which needs a terminal; with redirected stdin it fails with an argument error naming `--regex`, `--dry-run` and `--no-confirm` as remedies and never reads the redirected input. For search, JSON stdin overrides positional queries and search-request flags, while configuration/index selectors remain effective. Each positional query remains independent; quote a multiword query to keep it together. Literal queries equal to command names use explicit search, for example `skill-finder search stats`.

One invocation selects one command. Options unsupported by that command fail before provider initialization or mutation. Command names encountered after `search` are query text, not a second operation. Search responses preserve the JSON batch, debug, preparation and supplied-vector contracts.

## Common options

Options apply only to the commands listed below. Help is independent of configuration, standard input, index availability and model availability.

| Option | Scope and effect |
| --- | --- |
| `--config PATH` | All commands; select one required explicit configuration source. Also accepts `--config=PATH`. |
| `--index-path PATH` | `build`, `rebuild`, `search`, `list`, `stats`, `migrate`; select the exact database file. Also accepts `--index-path=PATH`. The model cache follows the selected index directory. |
| `--skills-root PATH` | Source-discovery override for `build` and `rebuild`; it does not change the selected index or model cache. For `migrate` it selects the destination root and, only when it is the sole source of a root, the default index, under the [migrate contract](migrate-contract.md#skills-root-requirement). |
| `--help`, `-h` | Show global or command-specific usage without configuration/provider initialization. |

Options follow the selected command, as in `skill-finder search --config team.toml "code review"`. Missing values and conflicting file selections are argument errors. Secrets remain in environment variables.

## Command options

| Command | Options |
| --- | --- |
| `build`, `rebuild` | `--summary`, `--description TEXT`, `--discovery-depth N`, repeatable `--exclude-path GLOB`, plus applicable common options. |
| `search` | `--top-n N`, `--debug`, `--root-only`, `--all`, `--agent NAME`, plus applicable common options. Per-entry settings remain available in JSON batches. |
| `list` | Optional wildcard pattern, or `--regex PATTERN`; `--root-only`, `--all`, `--verbose`, `--agent NAME`, plus applicable common options. |
| `stats` | `--agent NAME` and applicable common location options. |
| `migrate` | `--agent NAME[,NAME...]` (required), `--regex PATTERN`, `--exclude`, `--dry-run`, `--dry-run-json-report` (a dry run that prints JSON; implies `--dry-run`), `--no-confirm`, `--persist-plan [PATH]` (save the plan to a file; see the [migrate contract](migrate-contract.md#saving-the-plan)), plus applicable common options. In this command `--exclude` is the full name of the negation flag; it is unrelated to the `--exclude-path` option of `build` and `rebuild`. `--dry-run` is an exact name and takes precedence over the longer `--dry-run-json-report`, so `--dry-run` is never ambiguous; shorter prefixes such as `--dry` are ambiguous and fail. Prefix matching uses each command's own vocabulary. |

`--agent NAME` for `search`, `list` and `stats` takes exactly one supported agent name; a comma-separated list is valid only for `migrate`. Its behavior is defined under [agent selection](#agent-selection-for-search-list-and-stats).

Local builds use the application-owned encoder and preparation defined in the [embedding contract](skill-indexer-embedding.md#application-owned-local-encoder). Search cannot override the selected index's embedding space.

## Indexed skill listing and search scope

`list` reads the selected validated index with the same location precedence and read-only access as search. It lists every indexed record by default; `--all` explicitly selects that scope. `--root-only` selects records whose stored `nested` flag is false. Search defaults to root-only; `search --all` includes nested records. These flags are mutually exclusive, repeatable identical selections are accepted, and unsupported command scopes fail before configuration. Search scope is invocation-wide, including redirected JSON, batches, debug and host-supplied vectors. It is not an embedding-identity setting or a persisted configuration value.

Filter search candidates before literal priority, score ordering and each request's result cap; preserve existing ordering/merging within that scope. Nested exact-name matches are eligible only with `--all`. Validate the full original index and supplied-vector dimensions/identity independently of the visibility filter, including when no visible records remain.

Without `--verbose`, `list` writes only names, one per record per line. With `--verbose`, write a tab-separated header `skill`, `description`, `type`, `file`, `agent`, followed by those five fields for every selected record. Type is `root` or `nested` from stored metadata, relative to the record's scope; file is the stored absolute path; agent is `global` or the agent name from the record's scope. Escape backslash, tab, CR and LF in text fields as `\\`, `\t`, `\r`, `\n` so each record stays on one line. Preserve distinct-file records with duplicate names. Sort by name then file in byte order. No result limit or search similarity ranking applies.

`list '[AB]*'` applies a case-insensitive whole-name wildcard using the existing glob syntax. `list --regex '^[AB]'` applies a case-insensitive regular-expression name match, with normal regex anchoring rules and supported inline flags. Quote patterns to prevent shell expansion. Only names are filtered, not descriptions or paths. One wildcard pattern or one regex is allowed per invocation; combining the two is an argument error. Invalid patterns fail with an actionable argument error before configuration or index access. No match produces empty names-only output or just the verbose header, with success and empty stderr.

Regex name filtering supports positive/negative lookahead, lookbehind and backreferences through a portable Rust engine. Existing case-insensitive matching, inline flags, anchoring and wildcard behavior remain applicable. For example, `^(?!al).*` excludes the prefix `al`, while `^(?![aAlL]).*` excludes names whose first letter is `a` or `l`. Invalid syntax remains an argument error before configuration access. Set a per-name backtracking limit of 1,000,000. A runtime regex evaluation failure stops listing with a nonzero error directing the caller to simplify the expression; it must not silently omit records or print a partial result/header. Evaluate every selected candidate successfully before rendering output.

Listing ignores redirected stdin and unused embedding settings, needs no source/model availability or credentials, and never creates index/cache/state files. A missing, corrupt or incompatible selected index fails without fallback beyond the established implicit-selection rules. Root/all flags also remain effective when search consumes JSON stdin; query flags continue to follow existing JSON precedence. Verbose and name-pattern filtering are list-only and do not change search JSON.

Acceptance: a mixed root/nested index lists all records by default, only roots with `--root-only`, and all four columns with `--verbose`. The same index searches roots by default and admits nested matches with `--all`, before applying top_n in every request mode. Root-only results fill their limit even when excluded nested records score higher. Listing more than 100 records is complete. Wildcard `[AB]*` and regex `^[AB]` select matching names independently of case and record type; malformed patterns and conflicting filters/scopes fail without mutation.

## Agent selection for search, list and stats

An index can hold **global** skills and **agent-specific** skills, which come from the agent scope folders (`.claude`, `.codex`, ...) of the skills root under the [discovery module](skill-indexer-discovery.md#agent-scopes). Each record stores its agent, or no agent for a global skill.

- Without `--agent`, `search` and `list` consider global records only.
- `--agent NAME` selects global records plus the records of that agent. An unknown name is an argument error that lists the supported names; a supported name with no records is valid and selects the global records.
- When the selection contains a global record and an agent record of the same name, the agent record hides the global one for that invocation. Hidden records are neither listed, matched literally nor ranked.
- The agent selection combines with root/all scope: apply the root/all filter first, then the agent hiding rule, then literal priority, ranking and the result cap.
- `stats` without `--agent` reports the total and a count per scope; with `--agent NAME` it reports only the global count and that agent's count.
- The selection is invocation-wide, including redirected JSON, batches, debug and host-supplied vectors, like the root/all scope. A JSON request can carry `agent`; see the [protocol module](skill-finder-protocol.md). Validate the full original index independently of this selection.

## Index description

`build` and `rebuild` accept `--description TEXT` and `--description=TEXT`. The value is free-form UTF-8 text describing the skill collection covered by the selected index. Retain its supplied text; it is application metadata, not an embedding input, role parameter or lexical document.

For a new index with no explicit description, store `Global repository of all skills installed at {source root}`, substituting the absolute root actually indexed, including an invocation-only `--skills-root` override. An existing index keeps its saved description when the option is omitted, including an absent description in an older index. An explicitly supplied value replaces the saved text; an explicit empty string clears it. `rebuild` follows the same rules: default only when creating a new index, preservation when replacing an existing index without an explicit description.

Publish the description atomically with the index. A failed build or rebuild preserves the prior description and database. Changing only the description during `build` does not invalidate compatible vectors or force embedding calls. `stats` includes the saved description, and debug responses expose it under the [protocol contract](skill-finder-protocol.md). Description text never affects query preparation, filtering, ranking, vector identity or the skill-record descriptions.

## Source and index locations

`--skills-root PATH` overrides source discovery for `build` and `rebuild`, and selects the destination root of `migrate`. Search, list and stats reject it. This invocation-only override does not relocate the selected index. Use configuration `skills.root` or `SKILL_ROOT` for the persistent library/root-derived index default; use `--index-path PATH` for an exact publication or query destination. Search returns the absolute skill paths recorded in the selected index and does not require source-directory access to load or rank the records.

## Compatibility and abbreviations

Publish one `skill-finder` executable. `--skills-root` is the sole source-root option and `--index-path` is the sole index-file option. Reject the retired spellings `--skill-root`, `--skill-index`, `--index`, `--output` and `--out`, including equals forms. In particular, `--index` must not be accepted as a unique prefix of `--index-path`.

Long options accept unique prefixes within the selected command's supported vocabulary, except retired spellings. Ambiguous or unknown prefixes fail before configuration or mutation. Commands accept unique prefixes among the six commands: `b`, `r`, `se`, `l`, `st` and `m` select build, rebuild, search, list, stats and migrate. Ambiguous `s` fails with code 2 and the matching names before help/configuration/stdin/index/model access. Reject `list-model`, `list-models` and former shortcuts beginning with `list-` as unsupported commands; explicit `search list-model` remains literal query text. A first word matching no command prefix remains bare search text. Option values remain literal and are never expanded.

`--model` is unsupported, including equals forms and former unique prefixes such as `--m` and `--mod`. Reject these as argument errors before configuration, cache lookup, network access, locks or mutation. A model-looking string consumed as the literal value of a supported option remains a value. There are no `status` or `validate` command aliases and no separate `skill-indexer` launcher. A command word can still be searched as text through explicit `search`.

## Detailed help

`skill-finder -h` and `skill-finder --help` work alone and exit zero with plain-text output and empty stderr. Recognize help before loading configuration, reading stdin, inspecting an index or initializing a provider. An unavailable root, invalid configuration or invalid redirected input cannot prevent help. A help-like string supplied as an option value remains a value.

Every global or command-specific help line fits within 70 ASCII character columns. Wrap prose at word boundaries, put option names on their own lines with indented descriptions, and align continuation lines for command/location definitions. Preserve readable section spacing. PowerShell examples exceeding the width use valid continuation syntax between complete arguments or after a pipeline operator; never split an argument or quoted string merely to fit the screen. Full and abbreviated command help show the same canonical topic.

Global help lists all six commands, describes incremental versus full indexing and index-description preservation/defaults, and explains every supported option, command scope, defaults, ranges, repeatability and path resolution. It includes typical PowerShell examples for bare search, explicit search with debug/result limits, incremental build, full rebuild, a separate source with explicit index output, statistics, explicit configuration, JSON batches, agent-selected search and a `migrate --dry-run` preview. Command-specific help includes its accepted options and examples plus applicable common settings. Keep help focused on user actions: omit model names, vector dimensions, export formats, encoder identities, provider internals, cache locks, schema/preprocessing versions and ranking implementation details. Preserve useful usage, scope, defaults, configuration, path selection and examples.

## Acceptance

- `build` reuses unchanged compatible vectors; `rebuild` recomputes them without another force flag.
- `list` and `stats` do not initialize an encoder or change index/model files.
- A new index gets the source-root default description unless overridden; existing descriptions survive both incremental and full builds when the option is omitted. Explicit empty text clears it without changing search ranking.
- Bare query text with no options selects search; search options require the explicit `search` command.
- With no arguments, valid redirected JSON selects search; an interactive invocation without a query returns the existing missing-query diagnostic.
- Redirected stdin never changes `build`, `rebuild`, `list` or `stats` into search.
- `skill-finder search stats` searches for the literal word `stats`; `skill-finder stats` reports index statistics.
- `m` selects `migrate`; `s` remains ambiguous. In `migrate`, `--exclude` is an exact option name, while in `build` and `rebuild` `--exclude` is a prefix of `--exclude-path`.
- `skill-finder search --agent claude` and `skill-finder list --agent claude` return global records plus Claude's, with Claude's record hiding a same-named global record; without `--agent` only global records appear. `search --agent claude,codex` is an argument error.
- Redirected stdin never selects migration items; `migrate` with redirected stdin and neither `--regex` nor `--dry-run` fails with code 2 and changes nothing.
