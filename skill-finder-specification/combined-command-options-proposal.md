# Combined command contract

## Command contract

The application is the `skill-finder` utility under the [unified utility contract](unified-utility-contract.md). Its invocation is `skill-finder command [options]`; search additionally accepts query arguments. The supported command names are exactly `build`, `rebuild`, `search`, `list`, `stats`, `migrate`. Full command names and unique prefixes are accepted; an exact full name takes precedence over longer matching names.

| Command | Behavior | Example |
| --- | --- | --- |
| `build` | Create a missing index or incrementally refresh the selected index. Reuse a vector when the [change key](skill-indexer-preprocess.md#change-key) of the embedding text is unchanged and the identity matches; embed changed/new valid skills and remove deleted/excluded records. A mismatch between the recorded embedding identity or profile and the built-in one re-embeds every discovered skill. | `skill-finder build --summary` |
| `rebuild` | Re-read every skill recorded in the selected index with the current rules, re-embed only when the change key or identity differs, remove skills whose file is gone or invalid (with a warning), and atomically replace the index. It never discovers or adds skills and applies no exclusions. Fail with the remedy to run `build` when the index is missing, corrupt or of another schema version, or when no recorded skill remains valid. Preserve the prior usable index on failure. | `skill-finder rebuild --summary` |
| `search` | Search the selected existing index using its encoder identity; never build or acquire a model implicitly. | `skill-finder search "python code review" --debug` |
| `list` | List indexed skill names, optionally filtered by name and root/nested scope; never initialize a model or scan sources. | `skill-finder list '[AB]*' --verbose` |
| `stats` | Report [overall and per-root counts](skill-indexer-commands.md#statistics-by-skills-root), build time/age, encoder, warnings and diagnostic location without initializing a model. | `skill-finder stats` |
| `migrate` | Move skills from agent folders, explicit folders or one named index to one destination. Use a wildcard or regex to bypass the checklist. Defined by the [migrate contract](migrate-contract.md). | `skill-finder migrate --agent claude,codex --dry-run` |

The `rebuild` command re-reads the skills already indexed and never discovers or adds skills; `build` discovers, adds and applies exclusions. Index validation and source-skill validation are part of the relevant operations.

## Default search and input dispatch

When no command and no option is supplied, select `search`. Bare query arguments therefore support `skill-finder "python code review"`; with redirected stdin, `skill-finder` accepts the existing JSON object or nonempty array. Selecting default search without any query produces the existing missing-query error.

When options are supplied, require an explicit command: for example, `skill-finder search "python code review" --debug`. Options without a command fail with an actionable argument error directing the caller to the appropriate command. The top-level `--help`/`-h` request remains a help operation and does not require a command.

Resolve an explicit command before interpreting redirected stdin. Maintenance commands run even when stdin is redirected. The exception is the interactive checklist or confirmation of `migrate`, which needs a terminal; with redirected stdin it fails with an argument error naming `--regex`, `--dry-run`, `--no-confirm` and, for the rebuild question, `--force-rebuild` as remedies and never reads the redirected input. For search, JSON stdin overrides positional queries and search-request flags, while configuration/index selectors remain effective. Each positional query remains independent; quote a multiword query to keep it together. Literal queries equal to command names use explicit search, for example `skill-finder search stats`.

One invocation selects one command. Options unsupported by that command fail before model initialization or mutation. Command names encountered after `search` are query text. Search responses follow the JSON batch and debug contracts.

## Common options

Options apply only to the commands listed below. Help is independent of configuration, standard input, index availability and model availability.

| Option | Scope and effect |
| --- | --- |
| `--config PATH` | All commands; select one required explicit configuration source. Also accepts `--config=PATH`. |
| `--index-name NAME[,NAME...]` | All commands. Apply [named selection](named-indexes.md#selection-and-results). Migration accepts one destination name. |
| `--index-path PATH` | `build`, `rebuild`, `search`, `list`, `stats`, `migrate`; select the exact database file. Also accepts `--index-path=PATH`. The models folder does not depend on it. |
| `--skills-root PATHS` (repeatable) | `build` accepts [ordered roots](config-contract.md#ordered-skills-roots) by repetition, semicolon-separated values or both. |
| `--skill-root PATH` | `migrate` accepts [one destination](migrate-contract.md#skills-root-requirement), also spelled `--skills-root PATH`. |
| `--help`, `-h` | Show global or command-specific usage without configuration or model initialization. |

Options follow the selected command, as in `skill-finder search --config team.toml "code review"`. Missing values and conflicting file selections are argument errors.

## Command options

| Command | Options |
| --- | --- |
| `build` | [`--verbose`](skill-indexer-commands.md#verbose-skill-folders), `--summary`, `--description TEXT`, repeatable `--skills-root PATHS`, `--discovery-depth N`, repeatable `--exclude-path GLOB`, plus applicable common options. |
| `rebuild` | [`--verbose`](skill-indexer-commands.md#verbose-skill-folders), `--summary`, `--description TEXT`, plus applicable common options (`--config`, `--index-path`, `--index-name`). It rejects the discovery options above. |
| `search` | `--top-n N`, `--debug`, `--root-only`, `--all`, `--agent NAME`, plus applicable common options. Per-entry settings remain available in JSON batches. |
| `list` | Optional wildcard pattern, or `--regex PATTERN`; `--root-only`, `--all`, `--verbose`, `--agent NAME`, plus applicable common options. |
| `stats` | `--agent NAME` and applicable common location options. |
| `migrate` | Select one [index source](migrate-contract.md#index-sources-and-destinations) with `--source NAME` and optionally restrict it to recorded versions with `--agent NAME[,NAME...]`. For folder sources use `--agent NAME[,NAME...]` or repeatable [`--skill-source PATH`](migrate-contract.md#explicit-source-folders). Accepts a positional wildcard or `--regex PATTERN`, plus `--exclude`, `--dry-run`, `--dry-run-json-report` (a dry run that prints JSON; implies `--dry-run`), `--no-confirm`, `--force-rebuild` (rebuild an index made by a different encoder without asking; see the [migrate contract](migrate-contract.md#plan-and-confirmation)), `--persist-plan [PATH]` (save the plan to a file; see the [migrate contract](migrate-contract.md#saving-the-plan)), plus applicable common options. In this command `--exclude` is the full name of the negation flag; it is unrelated to the `--exclude-path` option of `build` and `rebuild`. `--dry-run` is an exact name and takes precedence over the longer `--dry-run-json-report`, so `--dry-run` is never ambiguous; shorter prefixes such as `--dry` are ambiguous and fail. Prefix matching uses each command's own vocabulary. |

`--agent NAME` for `search`, `list` and `stats` takes exactly one supported agent name; a comma-separated list is valid only for `migrate`. Its behavior is defined under [agent selection](#agent-selection-for-search-list-and-stats).

Builds use the built-in encoder and preparation defined in the [embedding contract](skill-indexer-embedding.md#application-owned-local-encoder).

## Indexed skill listing and search scope

`list` reads the selected validated index with the same location precedence and read-only access as search. It lists every indexed record by default; `--all` explicitly selects that scope. `--root-only` selects records whose stored `nested` flag is false. Search defaults to root-only; `search --all` includes nested records. These flags are mutually exclusive, repeatable identical selections are accepted, and unsupported command scopes fail before configuration. Search scope is invocation-wide, including redirected JSON, batches and debug. It applies to the invocation only.

Filter search candidates before literal priority, score ordering and each request's result cap; preserve existing ordering/merging within that scope. Nested exact-name matches are eligible only with `--all`. Validate the full original index independently of the visibility filter, including when no visible records remain.

Within each [index group](named-indexes.md#selection-and-results), without `--verbose`, `list` writes only names, one per record per line. With `--verbose`, write a tab-separated header `skill`, `description`, `type`, `file`, `agent`, followed by those five fields for every selected record. For `description`, use the indexed `SKILL.md` frontmatter description. For display only, trim leading and trailing whitespace and replace each internal run of whitespace, including tabs and line breaks, with one space before escaping fields. Preserve case, punctuation and the full text. Type is `root` or `nested` from stored metadata, relative to the record's scope; file is the stored absolute path; agent is `global` or the agent name from the record's scope. Escape backslash, tab, CR and LF in text fields as `\\`, `\t`, `\r`, `\n` so each record stays on one line. Preserve distinct-file records with duplicate names. Sort by name then file in byte order. No result limit or search similarity ranking applies.

`list '[AB]*'` applies a case-insensitive whole-name wildcard using the existing glob syntax. `list --regex '^[AB]'` applies a case-insensitive regular-expression name match, with normal regex anchoring rules and supported inline flags. Quote patterns to prevent shell expansion. Only names are filtered. One wildcard pattern or one regex is allowed per invocation; combining the two is an argument error. Invalid patterns fail with an actionable argument error before configuration or index access. For an empty group retain its index heading and, in verbose mode, its column header, with success and empty stderr.

Regex name filtering supports positive/negative lookahead, lookbehind and backreferences through a portable Rust engine. Existing case-insensitive matching, inline flags, anchoring and wildcard behavior remain applicable. For example, `^(?!al).*` excludes the prefix `al`, while `^(?![aAlL]).*` excludes names whose first letter is `a` or `l`. Invalid syntax remains an argument error before configuration access. Set a per-name backtracking limit of 1,000,000. A runtime regex evaluation failure stops listing with a nonzero error directing the caller to simplify the expression; it must not silently omit records or print a partial result/header. Evaluate every selected candidate successfully before rendering output.

Listing ignores redirected stdin, needs no source or model availability, and never creates index/cache/state files. A missing, corrupt or unsupported selected index fails without fallback to another file. Root/all flags also remain effective when search consumes JSON stdin; query flags continue to follow existing JSON precedence. Name-pattern filtering is exclusive to `list`. Search rejects `--verbose`.

Acceptance: a mixed root/nested index lists all records by default, only roots with `--root-only`, and all five columns with `--verbose`. Given an indexed description containing `Review`, a line break, indentation and `code.`, the second field reads `Review code.` even when the source file is unavailable. The same index searches roots by default and admits nested matches with `--all`, before applying top_n in every request mode. Root-only results fill their limit even when excluded nested records score higher. Listing more than 100 records is complete. Wildcard `[AB]*` and regex `^[AB]` select matching names independently of case and record type; malformed patterns and conflicting filters/scopes fail without mutation.

## Agent selection for search, list and stats

An index can hold **global** skills and **agent-specific** skills, which come from the agent scope folders (`.claude`, `.codex`, ...) of the skills root under the [discovery module](skill-indexer-discovery.md#agent-scopes). Each record stores its agent, or no agent for a global skill.

- Without `--agent`, `search` and `list` consider global records only.
- `--agent NAME` selects global records plus the records of that agent. An unknown name is an argument error that lists the supported names; a supported name with no records is valid and selects the global records.
- When the selection contains a global record and an agent record of the same name, the agent record hides the global one for that invocation. Hidden records are neither listed, matched literally nor ranked.
- The agent selection combines with root/all scope: apply the root/all filter first, then the agent hiding rule, then literal priority, ranking and the result cap.
- `stats` without `--agent` reports totals and scope counts overall and per repository. With `--agent NAME`, include only global records and that agent’s records in both breakdowns.
- The selection is invocation-wide, including redirected JSON, batches and debug, like the root/all scope. A JSON request can carry `agent`; see the [protocol module](skill-finder-protocol.md). Validate the full original index independently of this selection.

## Index description

`build` and `rebuild` accept `--description TEXT` and `--description=TEXT`. The value is free-form UTF-8 text describing the skill collection covered by the selected index. Retain its supplied text; it is application metadata only.

For a new index with no explicit description, store `Global repository of all skills installed at {source root}`, substituting the absolute root actually indexed, including an invocation-only `--skills-root` override. An existing index keeps its saved description when the option is omitted. An explicitly supplied value replaces the saved text; an explicit empty string clears it. `rebuild` keeps the saved description unless `--description` is given; it never creates a new index.

Publish the description atomically with the index. A failed build or rebuild preserves the prior description and database. Changing only the description during `build` does not invalidate vectors or force embedding calls. `stats` includes the saved description, and debug responses expose it under the [protocol contract](skill-finder-protocol.md). Description text never affects query preparation, filtering, ranking, vector identity or the skill-record descriptions.

## Source and index locations

Build help shows `--skills-root "A;B" --skills-root C` as equivalent to three separate occurrences. Migration help documents `--skill-root PATH` and the warning for extra paths. Other commands reject both root options. For `build` this invocation-only override preserves the selected index location. Use configuration `skills.root` or `SKILL_ROOT` for the persistent library/root-derived index default; use `--index-path PATH` for an exact publication or query destination. Search returns the absolute skill paths recorded in the selected index and does not require source-directory access to load or rank the records.

## Abbreviations

Only `migrate` accepts the singular `--skill-root` spelling. Both spellings select one migration destination. `--index-path` selects the index file.

For all six commands, `--index` is ambiguous. Use `--index-n` for names or `--index-p` for a path. Help shows both selectors, default selection and a filtered index transfer example in migration help.

Long options accept unique prefixes within the selected command's supported vocabulary. Ambiguous or unknown prefixes fail before configuration or mutation. Commands accept unique prefixes among the six commands: `b`, `r`, `se`, `l`, `st` and `m` select build, rebuild, search, list, stats and migrate. Ambiguous `s` fails with code 2 and the matching names before help/configuration/stdin/index/model access. A first word matching no command prefix remains bare search text. Option values remain literal except for the home-directory prefixes defined for [`migrate --skill-source`](migrate-contract.md#explicit-source-folders).

## Detailed help

Both entry points expose the same command vocabulary. Global and applicable command help describe repeated and semicolon-separated build roots, migration's first-path rule and warning for extras, the difference between discovery and index selection, and the fields printed by each verbose mode. Configuration help gives the shared file location, native-only fallback and explicit overrides. Help works without an index, configured library or downloaded model. Installer switches belong to [installer help](installation-and-storage.md#setup-interface-decision) only.

`skill-finder -h` and `skill-finder --help` work alone and exit zero with plain-text output and empty stderr. Recognize help before loading configuration, reading stdin, inspecting an index or initializing a model. An unavailable root, invalid configuration or invalid redirected input cannot prevent help. A help-like string supplied as an option value remains a value.

Every global or command-specific help line fits within 70 ASCII character columns. Wrap prose at word boundaries, put option names on their own lines with indented descriptions, and align continuation lines for command/location definitions. Preserve readable section spacing. PowerShell examples exceeding the width use valid continuation syntax between complete arguments or after a pipeline operator; never split an argument or quoted string merely to fit the screen. Full and abbreviated command help show the same canonical topic.

Global help and every command's help explain that queries and descriptions may use different languages and show how to add a message language under the [localization contract](localization-contract.md). Global help lists all six commands, describes `build` versus `rebuild` and index-description preservation/defaults, and explains every supported option, command scope, defaults, ranges, repeatability and path resolution. It includes typical PowerShell examples for bare search, explicit search with debug/result limits, incremental build, rebuild, a separate source with explicit index output, statistics, explicit configuration, JSON batches, agent-selected search and a `migrate --dry-run` preview. Command-specific help includes its accepted options and examples plus applicable common settings. Keep help focused on user actions: omit model names, vector dimensions, export formats, encoder identities, cache locks, schema/preprocessing versions and ranking implementation details. Preserve useful usage, scope, defaults, configuration, path selection and examples.

## Acceptance

- `build` and `rebuild` reuse a vector only when the change key is unchanged and the identity matches; `rebuild` never discovers or adds skills and needs no force flag.
- `list` and `stats` do not initialize an encoder or change index/model files.
- A new index gets the source-root default description unless overridden; existing descriptions survive both `build` and `rebuild` when the option is omitted. Explicit empty text clears it without changing search ranking.
- Bare query text with no options selects search; search options require the explicit `search` command.
- With no arguments, valid redirected JSON selects search; an interactive invocation without a query returns the existing missing-query diagnostic.
- Redirected stdin never changes `build`, `rebuild`, `list` or `stats` into search.
- `skill-finder search stats` searches for the literal word `stats`; `skill-finder stats` reports index statistics.
- `m` selects `migrate`; `s` remains ambiguous. In `migrate`, `--exclude` is an exact option name, while in `build` `--exclude` is a prefix of `--exclude-path`; `rebuild` has no `--exclude-path`.
- `skill-finder search --agent claude` and `skill-finder list --agent claude` return global records plus Claude's, with Claude's record hiding a same-named global record; without `--agent` only global records appear. `search --agent claude,codex` is an argument error.
- Redirected stdin never selects migration items; `migrate` with redirected stdin and neither a pattern nor a dry run fails with code 2 and changes nothing.
