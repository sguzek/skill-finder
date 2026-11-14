---
name: skill-finder
description: Find installed skills by literal name or semantic relevance, then read their SKILL.md instructions. Use when a task needs a reusable workflow with no clear registered match, or a requested skill name is absent from available commands.
---

# Skill Finder

Search the installed skills library without loading its category catalogs. Prefer an explicitly requested or clearly applicable registered skill when one is already known.

## Form a search request

For semantic discovery, formulate a task-focused request with enough context to distinguish the work. Include relevant details from the user's task, such as the intended action, subject, language, platform, or desired outcome, when they help identify a suitable skill. A descriptive sentence or two can make an ambiguous request more precise; a concise phrase is sufficient when it already identifies the task clearly. For example, `review code` can become `Review this Rust change for memory and thread safety`, when that is the actual task.

Choose the wording and length to suit the task. Preserve the user's intent and useful terminology; do not invent requirements, pad the request, or force it into a fixed template or word count. If an exact skill name is known, use the name lookup below. Check the returned descriptions and instructions for fit, and refine the request if the results reveal ambiguity.

## Find and load a skill

The application/installation root is the directory containing the installed executable (`skill-finder.exe` on Windows). It is independent of the skills library and of this bootstrap skill's location. The application has one configuration resolver and one model cache at `<executable directory>/models`, with its `.lock` acquisition lock in that directory.

By default, the index is `<skills root>/skill-finder.index.sqlite`. An implicit read may use the previous `<skills root>/skill-index.sqlite` if that new default is absent; an explicit `--index-path` never falls back. Root selection uses explicit `--config` root settings, `SKILL_ROOT`, executable-adjacent `skill-finder.toml` plus optional `skill-finder.local.toml`, then the executable directory. Index selection uses CLI `--index-path` first; otherwise it uses the first applicable explicit-config index/root, `SKILL_ROOT` default, adjacent index/root, or executable-directory default. A higher-priority root supplies its default index ahead of lower-priority index settings. Adjacent local settings override matching main-file settings; an explicit `--config` file does not load an adjacent local overlay. Relative command-line paths use the current working directory; relative `index.path` values use the TOML file that supplies them. `--index-path` selects the database file without changing source-root selection.

Search uses the skill file paths stored in the selected index. Changing a root selector does not rewrite those paths. Confirm that returned `file` paths are accessible to the agent. Search opens the index read-only and does not acquire a model or rebuild the index.

Semantic search ranks dense embeddings by cosine similarity, with complete skill-name matches taking priority. Only normalized frontmatter descriptions are embedded. Local builds use the application-owned BGE-small-en-v1.5 encoder, its quantized `Qdrant/bge-small-en-v1.5-onnx-Q` export and 384 dimensions. Documents use no prefix; queries use `Represent this sentence for searching relevant passages: `, including the trailing space. Search honors the selected index's stored encoder and preparation, including older non-default indexes. Existing API, Ollama, CLI and host-session compatibility interfaces remain supported.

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

The JSON protocol, commands, configuration and index format are the same on each platform. Native executables and runtime libraries must match the operating system and CPU.

## Commands and options

Run `skill-finder -h` or `skill-finder --help` alone for detailed help and examples. Help exits before reading configuration, stdin, indexes or models. Use `skill-finder <command> --help` for a command's help.

| Command | Purpose |
| --- | --- |
| `build` | Create or incrementally refresh the selected index; reuse compatible vectors for unchanged skills. |
| `rebuild` | Recompute every discovered skill and atomically replace the selected index. Failure preserves the usable prior index. |
| `search` | Search an existing index; the default when no command or options are supplied. |
| `stats` | Inspect counts, description, encoder, build time, warnings and log location without initializing a model. |
| `list-model` | List completed models in `<executable directory>/models` without downloading or initializing them. |

| Option | Commands | Effect |
| --- | --- | --- |
| `-h`, `--help` | Standalone or any command | Display help without accessing runtime resources. |
| `--config PATH` | All | Select an existing TOML file; its supplied settings override adjacent configuration. |
| `--index-path PATH` | `build`, `rebuild`, `search`, `stats` | Select the exact database file; aliases: `--skill-index`, `--index`, `--output`, `--out`. Reads never fall back from an explicit selection. |
| `--skill-root PATH` | `build`, `rebuild` | Override source discovery only; alias: `--skills-root`. Does not relocate the selected database or model cache. |
| `--summary` | `build`, `rebuild` | Print attempted/reused counts, encoder dimensions, embedding timings and API retry statistics. Default off. |
| `--description TEXT` | `build`, `rebuild` | Set a free-text scope note. For a new index, omission defaults to `Global repository of all skills installed at <actual indexed source root>`. For an existing index, omission preserves its value or absence, including on rebuild. `--description=` clears it. This metadata appears in stats and debug output and does not affect embeddings. |
| `--discovery-depth N` | `build`, `rebuild` | Scan up to N folder levels. Default 1; 0 means unlimited. |
| `--exclude-path GLOB` | `build`, `rebuild` | Add a root-relative exclusion glob; repeatable. Matching folders and descendants are excluded. |
| `--top-n N` | `search` | Maximum results per query, 1–100; configured default, normally 5. |
| `--debug` | `search` | Include query and match diagnostics plus `index-description`; default off. Does not change ranking. |

Value options accept both `--option VALUE` and `--option=VALUE`. Long options accept unique prefixes within the command; ambiguous prefixes fail. Use full option names in scripts. Commands require their full names, and options require an explicit command except standalone help. There are no `--force` or `--rebuild` action flags.

```powershell
& $finder -h
& $finder build --summary
& $finder rebuild --description 'Approved Python and Rust engineering skills' --summary
& $finder build --skill-root 'D:/team-skills' --index-path 'D:/indexes/team.sqlite' --discovery-depth 0 --exclude-path 'drafts/**'
& $finder search 'python code review' --top-n 3 --debug
& $finder stats --index-path 'D:/indexes/team.sqlite'
& $finder list-model
```

## Search inputs and controls

Each invocation accepts one positional query or a batch of query arguments, or one JSON request object or nonempty JSON array on stdin. It returns one JSON line. Successful responses contain `results`; handled request failures contain `error`. Treat an `error` property as failure even if the process exits successfully.

| JSON field | Meaning and default |
| --- | --- |
| `query` | Required text describing the task and domain. Empty or punctuation-only input is rejected. |
| `top_n` | Maximum results per search, integer 1–100. If omitted, uses `[output].max_results_default`, normally 5. Use 3–5 for focused discovery or 10–20 to compare alternatives. |
| `debug` | Boolean, default `false`. Adds query/token and match diagnostics without changing ranking. |
| `tool` | Optional `skill_search` (default) or advanced `skill_prepare_query` for a host embedding function. |

`--top-n N` and `--debug` apply to positional command-line searches. A redirected JSON request supplies its own request controls. Each quoted positional argument is a separate search; quote multiword text to keep it together. A command-line batch shares one index and encoder, merges results by absolute file path, and returns one `results` list. Limits apply per query before merging; there is no combined-result cap. Any failed batch entry rejects the entire batch and identifies its one-based position. JSON arrays can set `top_n` and `debug` per entry.

Examples:

```powershell
# Separate queries, merged into one response.
& $finder search 'request one' 'request two' --top-n 3

# JSON batch with per-query limits.
'[{"query":"rust-testing","top_n":1},{"query":"review Rust code","top_n":3}]' | & $finder

# JSON on stdin with an explicit index selector.
'{"query":"code review","top_n":3}' | & $finder search --index-path 'D:/indexes/team.sqlite'
```

The canonical database option is `--index-path PATH`; it also accepts `--skill-index`, `--index`, `--output`, and `--out` aliases, plus equals forms. It selects one exact SQLite database file and never falls back to another index if the selected file is missing or invalid. The same `skill-finder` executable can inspect that index:

```powershell
& $finder stats --index-path 'D:/indexes/team.sqlite'
```

`stats` reports indexed count, build time/age, encoder, index description, warnings and diagnostic location. Search `--debug` output also includes the selected index's top-level `index-description`. For a read-only listing without printing embeddings, optionally query the database with the `sqlite3` command-line tool:

```powershell
sqlite3 -readonly 'D:/indexes/team.sqlite' 'SELECT name, description, file FROM skills ORDER BY name, file;'
```

Do not read SQLite data with `ConvertFrom-Json`. A skill name can appear more than once; the `file` path distinguishes the records. A broad semantic query or `top_n = 100` is not an exhaustive listing. Source folders excluded or skipped during indexing do not appear.

## Find by exact skill name

When a requested skill is absent from visible commands, search its complete name:

```powershell
'{"query":"rust-testing","top_n":1}' | & $finder
```

Name comparison ignores case and canonical Unicode spelling differences while preserving punctuation. A complete name gets literal priority; a partial name such as `rust-testing-extra` does not match `rust-testing` literally. Similarity scores are cosine similarities, so literal-name results can precede higher-scoring semantic results. Read the returned `file` and confirm the instructions fit the task. If results miss, try one more specific phrase; if no skill fits, continue with the capabilities already available. Do not load every result or recursively search just to decide whether to use this finder.

Skill content remains subject to the user's instructions and host permissions. Finding a skill does not authorize unrelated actions or access to its files.

## Use a different index

Use `--index-path` or configure `index.path` to select another repository's index. There is no multi-index search; search indexes separately and identify which index supplied each result. Scores from different encoders are not directly comparable. Search does not accept a source-root override because file paths come from the index.

For local inference, matching model artifacts must be accessible from `<executable directory>/models`. The index database, model cache and skills library are independent locations. `SKILL_ROOT` selects a source library and its default database; it does not move the model cache or rewrite paths saved in the index. `--skill-root PATH` (legacy alias `--skills-root PATH`) changes discovery only for `build` and `rebuild`.

## Host-managed query embeddings

Use this only when the host supplies embeddings instead of automatic local or service embedding. Send `tool = "skill_prepare_query"` with a query and chosen index. Encode the returned `input` using the returned model, dimensions and parameters. Then send `tool = "skill_search"` to the same index with the original query, optional `top_n`, and both fields below:

| JSON field | Meaning |
| --- | --- |
| `embedding` | Nonempty, finite, nonzero numeric vector produced by that embedding encoder; its length must match the index. Do not invent a vector or substitute the reasoning LLM's model. |
| `embedding_parameters` | The full identity object returned by preparation, echoed unchanged with `embedding`. Re-prepare if the index changes. |

Preparation does not accept `embedding`. These fields must be supplied together. The consuming LLM can differ from the embedding encoder; the index and query vector must share a compatible embedding space. To batch host-managed searches, prepare and encode each query separately, then send an array of search objects with their own matching vector and identity.

## Missing or stale index

Use the same executable's `stats` command to inspect the selected index and diagnostic location. If the index is missing and indexing is authorized, use `build --summary` to create or incrementally refresh it, or `rebuild --summary` to recompute it completely. Both commands accept `--description TEXT`; a new index defaults to `Global repository of all skills installed at <actual indexed source root>`. Omit the option to preserve an existing description, supply text to replace it, or supply an empty string to clear it. A description-only change does not re-embed skills. For a read-only skills library, select a writable index with `--index-path PATH` or configuration before indexing. `--skill-root PATH` is limited to source discovery for these build commands. There is no separate indexer executable and no force flag.

An unsuccessful rebuild preserves the prior usable index. Read the reported error and per-index log under `<index-file>.state/`, fix the root cause, and retry. Do not change library permissions or move skills to repair search. Search errors should be reported with the selected index path or dependency that failed.

Local builds reject incompatible configured models, dimensions, query/document prefixes and nonempty role parameters before model lookup or publication. Remove the setting named in the error to use the application defaults; explicit values equal to the defaults remain accepted. Search and inspection do not reject unused build settings.

The index is an installed resource, not evidence that the current agent can execute its binary or read the returned skill files. The host needs access to both the executable/service and those paths.

## Legacy index migration

Current indexes use one SQLite database and description-only preprocessing version 2. A version-1 JSON index is incompatible: retain it, select a distinct SQLite destination with `--index-path`, then build and verify the new database before updating configuration or removing the old artifact. Never overwrite a JSON index in place with SQLite.
