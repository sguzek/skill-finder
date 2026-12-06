# Finder command module

The [combined command contract](combined-command-options-proposal.md) is authoritative for invocation: incremental indexing is `build`, refreshing the already indexed skills is `rebuild`, indexed skill listing is `list`, index inspection is `stats`. The [unified utility contract](unified-utility-contract.md) defines one `skill-finder` executable; operation behavior and JSON semantics below apply.

## Responsibility

Offer a human command equivalent to the JSON search operation without changing its semantics.

## Required behavior

`[search] <query> [<query> ...] [--top-n N] [--debug] [--agent NAME] [--index-path=PATH] [--config=PATH] [--lang=CODE]` accepts one or more query arguments, an optional per-query result count, an optional agent selection (global skills plus that agent's skills), and startup selection under the [index selection contract](index-selection-contract.md#selecting-paths). Both path options also accept a separate value. `--lang CODE` selects the language of interface text under the [localization contract](localization-contract.md); it does not change search results. Each positional argument is one independent search; quote a multiword query to keep it together. Arguments are never joined into one query. The `search` keyword may be omitted only when no options are supplied: `skill-finder "code review"` and `skill-finder search "code review"` perform the same search. Options require explicit `search`. Both forms use the same request validation, configured defaults, ranking, and JSON responses as standard-input requests. A leading token exactly equal to `search` is interpreted as the command keyword. Unsupported options are errors.

One query argument uses the single-request response shape; multiple query arguments use the [batch contract](skill-finder-protocol.md#batch-search-input). JSON is interpreted only on standard input; command-line query arguments remain literal text, including text starting with `[`. For example, in PowerShell:

```powershell
skill-finder "task"
skill-finder "request one" "request two" "request three"
skill-finder search "rust-testing" "review code" --top-n 3
skill-finder search "review code" --config="./settings/team.toml" --index-path="./indexes/team.sqlite"
'{"query":"review code"}' | skill-finder search --config="./settings/team.toml" --index-path="./indexes/team.sqlite"
```

For a command-line batch, `--top-n` and `--debug` apply to every query. These flags do not impose a combined-result cap. Per-query settings are available through JSON request objects on standard input. `--index-path` selects the one snapshot for the entire batch.

After selecting the search operation, determine its input mode: when standard input is not a terminal (`std::io::IsTerminal`), it reads one complete JSON value, either a request object or an array, from standard input and ignores command-line query and request arguments; otherwise it uses the command arguments. Whitespace and line breaks between JSON array entries are allowed; they do not delimit separate responses. Startup `--index-path` and `--config` selections remain effective in either input mode. The command does not prompt, download a model, or write index data.

## Acceptance conditions

`search <query> --top-n <N>` produces byte-identical standard-output lines to the JSON request `{"tool": "skill_search", "query": "<query>", "top_n": <N>}`. The same holds for error cases. With no arguments, or with only `search`, return the "Command `search` without a query" error from the [finder protocol module](skill-finder-protocol.md). One invocation produces one JSON response and then exits.

Debug output uses the response wrapper and diagnostic fields defined by the [finder protocol module](skill-finder-protocol.md). The `--debug` flag enables the same diagnostics as the JSON `debug` field set to `true`. When `--debug` applies, pretty-print the JSON already produced by the command, changing only its formatting. Every JSON error counts as command output, including argument-parsing errors, so indent it when interactive search arguments contain exactly one `--debug` flag and keep it on one line when input is redirected or the flag is repeated.

Multiple quoted query arguments and the equivalent JSON array on standard input produce byte-identical responses when effective settings and output formatting agree. Bare no-option queries and explicit search both support multiple queries. Pretty-printed arrays are accepted on standard input and still produce exactly one output line. `skill-finder code review` runs two searches, while `skill-finder "code review"` runs one. A blank or invalid later query rejects the whole batch and identifies its one-based entry position.

Search visibility and indexed listing follow the [root/all command contract](combined-command-options-proposal.md#indexed-skill-listing-and-search-scope) and the [agent selection](combined-command-options-proposal.md#agent-selection-for-search-list-and-stats). Scope flags and `--agent` survive redirected input; the JSON request carries the optional `agent` field and records from an agent scope carry `agent`, as defined in the protocol module.
