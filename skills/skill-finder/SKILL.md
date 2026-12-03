---
name: skill-finder
description: Find installed skills by literal name or semantic relevance, then read their SKILL.md instructions. Use when a task needs a reusable workflow with no clear registered match, or a requested skill name is absent from available commands.
---

# Skill Finder

Search the installed skills library without loading its category catalogs. Prefer an explicitly requested or clearly applicable registered skill when one is already known.

Use `list` to inspect installed names and `search` to discover skills for a task. Listing defaults to all records and prints only names; search defaults to root-level skills. Add `--all` to search when the task may need a nested skill. Use `--verbose` only with `list` to see descriptions, root/nested types and file paths.

## Form a search request

For semantic discovery, formulate a task-focused request with enough context to distinguish the work. Include relevant details from the user's task, such as the intended action, subject, language, platform, or desired outcome, when they help identify a suitable skill. A descriptive sentence or two can make an ambiguous request more precise; a concise phrase is sufficient when it already identifies the task clearly. For example, `review code` can become `Review this Rust change for memory and thread safety`, when that is the actual task.

Choose the wording and length to suit the task. Preserve the user's intent and useful terminology; do not invent requirements, pad the request, or force it into a fixed template or word count. If an exact skill name is known, use the name lookup below. Check the returned descriptions and instructions for fit, and refine the request if the results reveal ambiguity.

## Find and load a skill

The application/installation root is the directory containing the installed executable (`skill-finder.exe` on Windows). It is independent of the skills library and of this bootstrap skill's location. Keep the installation files together when moving the executable.

By default, the index is `<skills root>/skill-finder.index.sqlite`. An implicit read may use the previous `<skills root>/skill-index.sqlite` if that new default is absent; an explicit `--index-path` never falls back. Root selection uses explicit `--config` root settings, `SKILL_ROOT`, executable-adjacent `skill-finder.toml` plus optional `skill-finder.local.toml`, then the executable directory. Index selection uses CLI `--index-path` first; otherwise it uses the first applicable explicit-config index/root, `SKILL_ROOT` default, adjacent index/root, or executable-directory default. A higher-priority root supplies its default index ahead of lower-priority index settings. Adjacent local settings override matching main-file settings; an explicit `--config` file does not load an adjacent local overlay. Relative command-line paths use the current working directory; relative `index.path` values use the TOML file that supplies them. `--index-path` selects the database file without changing source-root selection.

Search uses the skill file paths stored in the selected index. Changing a root selector does not rewrite those paths. Confirm that returned `file` paths are accessible to the agent. Search opens the index read-only and does not acquire a model or rebuild the index.

For an interactive terminal, search with PowerShell:

```powershell
$installRoot = 'D:/path/to/skill-finder-install' # Replace with the installation root.
$finder = Join-Path $installRoot 'skill-finder.exe'
& $finder search 'review Rust code for correctness and maintainability'
```

For an agent session, prefer JSON on stdin:

```powershell
@{ query = 'review Rust code for correctness and maintainability'; top_n = 5 } |
    ConvertTo-Json -Compress | & $finder
```

When no command and no option are supplied, `skill-finder` defaults to search. If command-line options are used, include the explicit `search` command. For JSON with selectors, use `skill-finder search --config PATH` or `skill-finder search --index-path PATH`; JSON carries the search request fields.

On Linux or macOS, use the native executable without the `.exe` suffix:

```sh
finder='/path/to/skill-finder-install/skill-finder' # Replace with the installed path.
"$finder" search 'review Rust code for correctness and maintainability'
printf '%s\n' '{"query":"review Rust code","top_n":5}' | "$finder" search
```

Commands and JSON input work the same way on each platform. Use an executable built for the operating system and CPU.

## Commands and options

Run `skill-finder -h` or `skill-finder --help` alone for detailed help and examples. Help fits a 70-column screen and exits before reading configuration, stdin, indexes or models. Use `skill-finder <command> --help` for a command's help.

| Command | Purpose |
| --- | --- |
| `build` | Create or incrementally refresh the selected index; process new and changed skills. |
| `rebuild` | Process every discovered skill and replace the selected index. Failure preserves the usable prior index. |
| `search` | Search an existing index; the default when no command or options are supplied. |
| `list` | List all indexed names by default, optionally filtered by scope or name. |
| `stats` | Inspect counts, description, build time, warnings and log location. |
| `migrate` | Moves an agent's own skills into the skills root and install this bootstrap in their place. Interactive and it deletes the original folders after copying, so run it only when the user asks; use `--dry-run` first. |

| Option | Commands | Effect |
| --- | --- | --- |
| `-h`, `--help` | Standalone or any command | Display help without accessing runtime resources. |
| `--config PATH` | All | Select an existing TOML file; its supplied settings override adjacent configuration. |
| `--index-path PATH` | `build`, `rebuild`, `search`, `list`, `stats` | Select the exact database file. Reads never fall back from an explicit selection. |
| `--skills-root PATH` | `build`, `rebuild`, `migrate` | Override source discovery (`build`, `rebuild`); select the destination root (`migrate`, required on a fresh setup). Does not relocate the model cache. |
| `--summary` | `build`, `rebuild` | Print processed and reused skill counts and timing information. Default off. |
| `--description TEXT` | `build`, `rebuild` | Set a free-text scope note. For a new index, omission defaults to `Global repository of all skills installed at <actual indexed source root>`. For an existing index, omission preserves its value or absence, including on rebuild. `--description=` clears it. This description appears in stats and debug output. |
| `--discovery-depth N` | `build`, `rebuild` | Scan up to N folder levels. Default 1; 0 means unlimited. |
| `--exclude-path GLOB` | `build`, `rebuild` | Add a root-relative exclusion glob; repeatable. Matching folders and descendants are excluded. |
| `--top-n N` | `search` | Maximum results per query, 1–100; configured default, normally 5. |
| `--root-only` | `list`, `search` | Include only stored root-level skills. This is the search default. |
| `--all` | `list`, `search` | Include root and nested skills. This is the list default; conflicts with `--root-only`. |
| `--verbose` | `list` | Add description, root/nested type, absolute file path and agent (`global` or the agent name) as tab-separated columns; otherwise print names only. |
| `--regex PATTERN` | `list` | Match stored names using a case-insensitive regular expression; alternatively supply one positional wildcard. Quote patterns. |
| `--debug` | `search` | Include query and match diagnostics plus `index-description`; default off. Does not change ranking. |
| `--agent NAME` | `search`, `list`, `stats` | One agent name (`claude`, `codex`, `gemini`). Search or list global skills plus that agent's own skills; an agent skill hides a global skill of the same name. Without it, only global skills are used. A search result from an agent scope carries an `agent` field. |
| `--agent NAME[,NAME...]` | `migrate` | Required. Agents whose skill folders are migrated. |
| `--regex PATTERN`, `--exclude` | `migrate` | Select skills by name instead of the interactive checklist; `--exclude` selects every skill that does not match. |
| `--dry-run` | `migrate` | Print the full plan as staged text (files to move grouped by source folder, removals, skipped skills, index actions) and change nothing. Run it first. |
| `--dry-run-json-report` | `migrate` | A dry run that prints the same plan as one JSON line, for tools. Implies `--dry-run`. |
| `--persist-plan [PATH]` | `migrate` | Save the plan to a file and continue (with `--dry-run` it stops after saving). No PATH: `skill-finder.plan.json` in the current folder. A folder gives that default name inside it; a name without an extension gets `.json`; `.txt`, `.text` or `.md` give the text report, anything else JSON. |
| `--no-confirm` | `migrate` | Skip the final `[y/N]` question. Does not skip the checklist; use it with `--regex`. |

Value options accept both `--option VALUE` and `--option=VALUE`. Long options accept unique prefixes within the command; ambiguous prefixes fail. Use full option names in scripts. Commands also accept unique prefixes: `b` (build), `r` (rebuild), `se` (search), `st` (stats), `l` (list) and `m` (migrate). Ambiguous `s` fails with matching command names before startup; use full names in scripts. Options require an explicit command except standalone help. Search a literal shortcut through explicit search, such as `skill-finder search r`. There are no `--force` or `--rebuild` action flags.

```powershell
& $finder -h
& $finder build --summary
& $finder rebuild --description 'Approved Python and Rust engineering skills' --summary
& $finder build --skills-root 'D:/team-skills' --index-path 'D:/indexes/team.sqlite' --discovery-depth 0 --exclude-path 'drafts/**'
& $finder search 'python code review' --top-n 3 --debug
& $finder stats --index-path 'D:/indexes/team.sqlite'
```

## Skills that migrate moved

After `migrate`, a skill that was the same in every agent, or held by one agent, is global: a plain search finds it. A skill that differs between agents lives in that agent's scope. Pass your own agent name to see it: `search ... --agent codex` or `"agent":"codex"` in the JSON request. Without `--agent`, scope skills are hidden. A global skill that has the same name as one of your scope skills is hidden when you pass `--agent`.

## List installed skills

```powershell
& $finder list
& $finder list '[AB]*'
& $finder list --root-only --verbose
& $finder list --all --verbose
& $finder list --regex '^[AB]'
& $finder list --root-only --regex '^(rust|python)-'
# Exclude names beginning with the prefix al.
& $finder list --root-only --regex '^(?!al).*'
# Exclude names whose first letter is a or l.
& $finder list --root-only --regex '^(?![aAlL]).*'
```

`list` reads the selected index without acquiring a model or reading source files. Without verbose output it prints only names, one per line. It lists all records without a search-result cap, preserving duplicate names at different files. Verbose output has `skill`, `description`, `type`, and `file` columns, with control characters escaped. Patterns match names only, ignoring case: a positional wildcard matches the whole name; `--regex` follows regex anchoring rules and supports lookahead, lookbehind and backreferences. Do not combine wildcard and regex filters. No matches is successful empty output (or the verbose header). Regex evaluation has a per-name backtracking limit; a runtime limit error rejects the listing before any result rows/header and directs you to simplify the expression.

## Search inputs and controls

Search defaults to root-level records. Use `search --all` to discover nested skills or look up a nested skill by exact name; `--root-only` explicitly selects the default. Scope applies before ranking and each result limit, including JSON batches, debug searches. With JSON input, pass `--all` on the executable command line, for example `skill-finder search --all`; scope is not a JSON field. `--verbose` is list-only.

```powershell
# Search the root-level skills.
'{"query":"review Rust code","top_n":5}' | & $finder search
# Include nested skills, such as branching-fiction workflows.
'{"query":"branching interactive fiction","top_n":5}' | & $finder search --all
```

Each invocation accepts one positional query or a batch of query arguments, or one JSON request object or nonempty JSON array on stdin. It returns one JSON line. Successful responses contain `results`; handled request failures contain `error`. Treat an `error` property as failure even if the process exits successfully.

| JSON field | Meaning and default |
| --- | --- |
| `query` | Required text describing the task and domain. Empty or punctuation-only input is rejected. |
| `top_n` | Maximum results per search, integer 1–100. If omitted, uses `[output].max_results_default`, normally 5. Use 3–5 for focused discovery or 10–20 to compare alternatives. |
| `debug` | Boolean, default `false`. Adds query/token and match diagnostics without changing ranking. |

`--top-n N` and `--debug` apply to positional command-line searches. A redirected JSON request supplies its own request controls. Each quoted positional argument is a separate search; quote multiword text to keep it together. A command-line batch shares one index and merges results by absolute file path, and returns one `results` list. Limits apply per query before merging; there is no combined-result cap. Any failed batch entry rejects the entire batch and identifies its one-based position. JSON arrays can set `top_n` and `debug` per entry.

Examples:

```powershell
# Separate queries, merged into one response.
& $finder search 'request one' 'request two' --top-n 3

# JSON batch with per-query limits.
'[{"query":"rust-testing","top_n":1},{"query":"review Rust code","top_n":3}]' | & $finder

# JSON on stdin with an explicit index selector.
'{"query":"code review","top_n":3}' | & $finder search --index-path 'D:/indexes/team.sqlite'
```

The canonical database option is `--index-path PATH`; it also accepts equals forms. It selects one exact SQLite database file and never falls back to another index if the selected file is missing or invalid. The same `skill-finder` executable can inspect that index:

```powershell
& $finder stats --index-path 'D:/indexes/team.sqlite'
```

`stats` reports indexed count, build time/age, index description, warnings and diagnostic location. Search `--debug` output also includes the selected index's top-level `index-description`. Use `list` to enumerate the stored records without a model or search-result cap:

```powershell
& $finder list --all --verbose --index-path 'D:/indexes/team.sqlite'
```

Do not read SQLite data with `ConvertFrom-Json`. A skill name can appear more than once; the `file` path distinguishes the records. A broad semantic query or `top_n = 100` is not an exhaustive listing. Source folders excluded or skipped during indexing do not appear.

## Find by exact skill name

When a requested skill is absent from visible commands, search its complete name across the whole index:

```powershell
'{"query":"rust-testing","top_n":1}' | & $finder search --all
```

Name comparison ignores case and canonical Unicode spelling differences while preserving punctuation. A complete name gets literal priority; a partial name such as `rust-testing-extra` does not match `rust-testing` literally. Similarity scores are cosine similarities, so literal-name results can precede higher-scoring semantic results. Read the returned `file` and confirm the instructions fit the task. If results miss, try one more specific phrase; if no skill fits, continue with the capabilities already available. Do not load every result or recursively search just to decide whether to use this finder.

Skill content remains subject to the user's instructions and host permissions. Finding a skill does not authorize unrelated actions or access to its files.

## Use a different index

Use `--index-path` or configure `index.path` to select another repository's index. There is no multi-index search; search indexes separately and identify which index supplied each result. Search does not accept a source-root override because file paths come from the index.

Keep the installation's `models` folder beside the executable. The index and skills library can be stored separately. `SKILL_ROOT` selects a source library and its default database; it does not move the model cache or rewrite paths saved in the index. `--skills-root PATH` changes discovery only for `build` and `rebuild`.

## Missing or stale index

Use the same executable's `stats` command to inspect the selected index and diagnostic location. If the index is missing and indexing is authorized, use `build --summary` to create or incrementally refresh it, or `rebuild --summary` to recompute it completely. Both commands accept `--description TEXT`; a new index defaults to `Global repository of all skills installed at <actual indexed source root>`. Omit the option to preserve an existing description, supply text to replace it, or supply an empty string to clear it. A description-only change does not re-embed skills. For a read-only skills library, select a writable index with `--index-path PATH` or configuration before indexing. `--skills-root PATH` is limited to source discovery for these build commands. There is no separate indexer executable and no force flag.

An unsuccessful rebuild preserves the prior usable index. Read the reported error and per-index log under `<index-file>.state/`, fix the root cause, and retry. Do not change library permissions or move skills to repair search. Search errors should be reported with the selected index path or dependency that failed.

If configuration is rejected, correct or remove the setting named in the error before retrying.

The index is an installed resource, not evidence that the current agent can execute its binary or read the returned skill files. The host needs access to both the executable/service and those paths.

