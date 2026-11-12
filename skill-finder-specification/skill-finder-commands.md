# Finder command module

## Responsibility

Offer a human command equivalent to the JSON search operation without changing its semantics.

## Required behavior

`[search] <query> [--top-n N] [--debug] [--index PATH]` accepts a query string, an optional result count, and index selection under the [index selection contract](index-selection-contract.md#selecting-paths). The leading `search` keyword is optional: `skill-finder "code review"` and `skill-finder search "code review"` perform the same search. Positional query words are joined with spaces. Both forms use the same request validation, configured defaults, ranking, and JSON responses as standard-input requests. A leading token exactly equal to `search` is interpreted as the command keyword. Unsupported options remain errors.

The finder decides its input mode at startup: when standard input is not a terminal (`std::io::IsTerminal`), it reads one JSON request from standard input and ignores command-line query and request arguments; otherwise it uses the command arguments. The startup `--index` selection remains effective in either input mode. The command does not prompt, download a model, or write index data.

## Acceptance conditions

Both `<query> --top-n <N>` and `search <query> --top-n <N>` produce byte-identical standard-output lines to the JSON request `{"tool": "skill_search", "query": "<query>", "top_n": <N>}`. The same holds for error cases. With no arguments, or with only `search`, return the "Command `search` without a query" error from the [finder protocol module](skill-finder-protocol.md). One invocation produces one JSON response and then exits.

Debug output uses the response wrapper and diagnostic fields defined by the [finder protocol module](skill-finder-protocol.md). The --debug flag is equivalent to JSON debug set to true in either command form.
