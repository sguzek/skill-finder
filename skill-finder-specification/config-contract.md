# Shared configuration contract

This is the authoritative location for configuration and request-parameter names, meanings, defaults, ranges, and precedence. All operations of the single `skill-finder` utility support `--index-path=PATH` and `--config=PATH`, also accepting the separate-value forms `--index-path PATH` and `--config PATH`. These options follow an explicit command and may appear before or after search query arguments and remain effective for redirected standard input. The [index selection contract](index-selection-contract.md) defines publication and encoder-selection behavior.

Indexing and search settings are resolved by the same configuration loader. Operation selection does not choose another file, installation root or model cache. The [combined command contract](combined-command-options-proposal.md) defines the selected commands and default-search dispatch. The command contract defines indexing-only source overrides, index-file selection and the supported option scopes.

## Configuration and location precedence

Apply the following sources from highest to lowest priority. For root and index selection, use the first tier supplying the relevant path or root; a higher-tier root supplies the default index in that root before considering lower-tier index settings.

| Priority | Source | Root and index selection |
| --- | --- | --- |
| 1 | `--index-path=PATH` | Select this exact index file; source-library selection is unchanged. |
| 2 | Configuration selected by `--config=PATH` | Use its `index.path` when supplied; otherwise its nonempty `skills.root` selects `{skills.root}/skill-finder.index.sqlite`. Settings absent from this file may come from lower tiers. |
| 3 | `SKILL_ROOT=PATH` | Select this skills root and `{SKILL_ROOT}/skill-finder.index.sqlite`, ahead of executable-adjacent configuration. |
| 4 | Executable-adjacent configuration | Read `skill-finder.toml` and then optional `skill-finder.local.toml` beside the running executable. Use the combined `index.path`, or its nonempty `skills.root` with the default filename. |
| 5 | No applicable configuration or environment root | Derive the root from the running executable's containing directory and select `skill-finder.index.sqlite` directly in that directory. |

Within a configuration source, an explicit `index.path` is more precise than the default computed from its `skills.root`. At tier 4, merge the adjacent files by setting: the local file overrides values present in the main file while preserving main-file settings it omits. The file named by `--config` is the explicit source; do not infer an additional local file beside that selected path. Other configuration values resolve by setting: an explicit configuration value overrides the adjacent files; an absent value may use a lower-tier value or its documented default. `SKILL_ROOT` supplies a root, not embedding or result settings. An indexer `--skills-root` override continues to control source discovery only and does not change this index-selection precedence.

Resolve relative CLI values for both new options from the invocation's working directory. Resolve a relative `index.path` from the directory containing the configuration file that supplied it, including an explicit `--config` file. Retain this origin when combining settings. Do not search the working directory for configuration automatically. Executable-adjacent lookup uses the running binary's folder, independent of the working directory; every operation resolves this same configuration through the [unified utility contract](unified-utility-contract.md#configuration-and-locations).

The configured or derived skills root selects source content and the default index location. `SKILL_ROOT` does not select a configuration file. Its effect on the model cache follows the selected index. Model-cache and runtime locations follow the [installation and storage contract](installation-and-storage.md).

A configuration file that exists but cannot be parsed is a startup error with the message `The configuration file {path} cannot be read: {parser message} at line {line}, column {column}. Fix that line, or rename the file to start with defaults.` The utility does not fall back to defaults in that case. Missing optional adjacent files are not errors. An explicitly selected `--config` file must exist and be readable; a missing, unreadable or malformed file fails startup with its path and an actionable remedy, without silently loading another file instead. Empty path-option values and an empty `SKILL_ROOT` are invalid; an explicit empty `--description` is permitted to clear collection metadata; an unset variable contributes no value.

## Skills root inference

When no source supplies a nonempty `skills.root` or `SKILL_ROOT`, all operations use the directory containing the single running executable: for `{root}/skill-finder.exe`, the derived root is `{root}` and the index is `{root}/skill-finder.index.sqlite`. There is no additional ascent to the parent of that directory. Before source discovery, indexing rejects a root that is not an accessible folder with the message `Cannot find the skills folder: {path} does not exist or cannot be read. Set skills.root in the selected configuration file, or set the SKILL_ROOT environment variable.` Search and index inspection do not require the source directory to be readable or present; absolute skill-file locations are stored in the selected index. `migrate` does not accept this inferred root: it requires an established root under the [migrate contract](migrate-contract.md#skills-root-requirement).

## Common sections

The vector-affecting embedding settings below are indexer build defaults. The finder consumes only the settings assigned to it by the [index selection contract](index-selection-contract.md#finder-encoder-settings).

| Section | Option | Allowed value and effect |
| --- | --- | --- |
| `skills` | `root` | Absolute skills repository path. An empty value contributes no root at that tier; if no source supplies a root, use "Skills root inference". |
| `index` | `path` | Optional nonempty index-file path shared by all operations. Relative paths resolve from the file supplying this value. It overrides that source's root-derived default and participates in the location precedence above. `--index-path` overrides it. A selected missing or invalid finder index never falls back to another index. |
| `embedding` | `provider` | `local` (default), `ollama`, or `api`; indexer additionally accepts `cli`, finder additionally accepts `external`. |
| `embedding` | `model` | Embedding model identifier; default `BAAI/bge-small-en-v1.5` (384 dimensions). Local execution requires compatible ONNX model/tokenizer artifacts; local build compatibility follows the [application-owned encoder contract](skill-indexer-embedding.md#application-owned-local-encoder). |
| `embedding` | `ollama_url` | Ollama endpoint; default `http://localhost:11434`. |
| `embedding` | `ollama_model` | Required when provider is `ollama`. |
| `embedding` | `api_url` | Required complete embeddings endpoint when provider is `api`; uses the OpenAI-compatible JSON envelope. |
| `embedding` | `api_key_env` | Required environment-variable name when provider is `api`; the key itself is never stored in configuration. Optional for `cli`, where only its name is supplied to the adapter. |

Additional flat keys in `[embedding]`:

| Option | Allowed value and effect |
| --- | --- |
| `dimensions` | Optional positive integer. Requests API output size and checks vector size for every provider. Does not resize local vectors. |
| `query_prefix` | Optional string. Local builds require the application-owned BGE-small prefix `Represent this sentence for searching relevant passages: `; omission selects it. Compatibility providers retain explicit prefixes, including an empty string to disable one. |
| `document_prefix` | String, default empty. Prepended after skill normalization. |
| `document_parameters` | Object/table, default empty. Extra document-role API fields or CLI parameters. |
| `query_parameters` | Object/table, default empty. Extra query-role API fields or host function parameters. |
| `batch_size` | Integer 1–256, default `32`. Maximum changed documents per indexer embedding call. |
| `cli_program` | Required nonempty native executable for indexer `cli`; scripts run through an explicit interpreter. `.bat` and `.cmd` programs are rejected. |
| `cli_args` | String array, default empty; passed literally without a shell. |
| `cli_timeout_seconds` | Positive integer, default `120`; direct-child lifetime per batch. |

Role parameter objects must not contain reserved keys `model`, `input`, `dimensions`, or `encoding_format`. They must not contain credentials. Local embeddings use prefixes and dimension checks; service-specific role parameters are meaningful for API/CLI providers. The BGE-small local default resolves to the quantized `Qdrant/bge-small-en-v1.5-onnx-Q` export used in the baseline benchmark. Provider envelopes, CLI limits, and session behavior are defined in the [embedding provider contract](embedding-provider-contract.md).

In finder `external` mode the host obtains query vectors through its own embedding function; credentials, endpoints, and local model initialization are unnecessary. Published identity supplies the encoder settings. The consuming LLM is independent of this encoder. A finder-local override of `provider = "external"` selects host-managed query embedding without changing the index identity.

The finder also consumes `output.max_results_default` and ignores indexer-only discovery settings. The indexer validates its effective provider and required build settings before indexing. The finder validates the selected index identity and only the transport settings needed for the requested operation; stale indexer model settings or missing unused credentials do not prevent preparation or host-vector search. No operation substitutes another encoder. Environment variable secrets must not appear in diagnostics or logs.

## Supported agents

Agents are configured in two sections, defined in the [agent registry contract](agent-registry-contract.md): `[agents.home]` (agent name to home folder relative to the profile) and the optional `[agents.redirect]` (agent name to an environment variable, optionally with a relative path). No agent name or folder is fixed in the program. The commands `build`, `rebuild` and `migrate` write the default seed into the selected configuration file when no configuration exists, or append it when the file has no `[agents.home]`; an existing `[agents.home]` is never changed. `search`, `list` and `stats` never write. The scope folder in the skills root is always `.<agent name>` and is not configurable.

Translation of skill text before embedding is reserved for a later version and is not implemented. A `[translation]` section in a configuration file is ignored by all operations.

## Local build encoder compatibility

Normal local builds use the application-owned BGE-small encoder under the [embedding contract](skill-indexer-embedding.md#application-owned-local-encoder). The legacy `embedding.model` key is accepted only when it names this encoder or its established registry alias. A different local model, incompatible dimensions, altered query/document prefixes or nonempty role parameters fail before model lookup, acquisition or publication, naming the setting and directing the caller to remove it. Explicit values equal to the application defaults remain accepted. Batch size and transport-only settings do not select a new embedding space.

Existing API, Ollama, CLI and external-session contracts remain compatibility interfaces; this change does not redesign their providers or stored identities. Search continues to honor the selected index's exact encoder and query preparation, including older non-default indexes, without substituting the production default. Inspection and search do not reject unused build settings.

## Provider retry policy

Indexing and search apply this policy to `ollama` and `api` requests. On a transient failure (HTTP 5xx or a connection error) retry up to three times, waiting 1 s, 4 s, and 15 s before the first, second, and third retry. An HTTP 429 response is retried after the number of seconds in its `Retry-After` header, or 60 s when the header is absent, and counts as one of the three retries. Any other 4xx response is a permanent failure and is not retried. When retries are exhausted the request fails with an explicit error naming the provider.

## Indexer-only discovery options

| Section | Option | Allowed value and effect |
| --- | --- | --- |
| `skills` | `exclude_paths` | Path globs relative to the skills root. A matching file or directory and its descendants are outside discovery. Defaults exclude `.archive`, `.system`, `.git`, `.obsidian`, and `.index` directories at any depth. Agent scope folders such as `.claude` are not in the default list; a user pattern that matches one excludes that whole scope. |
| `skills` | `discovery_depth` | Nonnegative integer; default `1`. `1` scans only direct children of the root, `N` scans up to N levels, and `0` means unlimited traversal. Command-line help text must state "0 means unlimited". |
| `skills` | `include_dirs` | Optional directory-path globs relative to root. A matching directory is treated as one additional skill folder: only its own `SKILL.md` is considered, with no deeper descent, even when it lies beyond the discovery depth. It never overrides `exclude_paths`. Patterns containing `..` are rejected at configuration validation. |

## Finder-only option

| Section | Option | Allowed value and effect |
| --- | --- | --- |
| `output` | `max_results_default` | Maximum records returned by each search when `top_n` is omitted, including batch entries; integer 1–100, default `5`. |

## Indexing command parameters

The [combined command contract](combined-command-options-proposal.md#command-options) defines accepted command options. `build` is incremental; `rebuild` recomputes every vector without a force flag. Both accept `--summary`, `--discovery-depth N` and repeatable `--exclude-path GLOB`.

`--skills-root PATH` overrides source discovery for indexing, and selects the destination root of `migrate`. It never changes index selection, except that `migrate` uses it for the default index when no other source supplies a root. `--index-path PATH` selects the exact database for indexing, searching or statistics. No aliases are supported. Conflicting selectors are argument errors.

Option names accept unique prefixes within the selected command's supported vocabulary. Full supported names take precedence; retired spellings remain rejected. Command prefixes follow the combined command contract; option values remain literal; ambiguous and unknown prefixes fail with code 2 before configuration or indexing. `-h` is the help alias.

## Finder request parameters

Search fields with command-line equivalents have the same meaning in either input form. Session fields are JSON-only. A request value overrides a configured default for that request only.

The finder accepts one query per positional command-line argument, or a single request object or nonempty JSON array on standard input under the [batch input contract](skill-finder-protocol.md#batch-search-input). Array entries can be query strings or search request objects. Command-line `--top-n` and `--debug` apply to every positional query; otherwise configured defaults apply. Standard-input arrays carry per-entry settings and ignore command-line request flags under the [input-mode rules](skill-finder-commands.md). Each entry's `top_n` limits that search before merging; the [combined result](skill-finder-search.md#combined-batch-results) has no additional global cap.

`--index-path=PATH` and `--config=PATH` are shared startup options under the precedence above, with separate-value forms also supported. They remain effective for either input form and have no JSON request fields. Redirected stdin takes precedence over query arguments, not over these startup options.

New published indexes are SQLite databases, with default filename `skill-finder.index.sqlite` directly in the selected root. Selecting one through configuration or `--index-path` uses the [read-only storage contract](sqlite-storage-contract.md#read-only-finder-access). SQLite/sqlite-vec capabilities and versions come from the supported application build and database metadata, not arbitrary library paths in configuration.

| JSON field | Command flag | Config relationship | Meaning and default |
| --- | --- | --- | --- |
| `tool` | None | None | Optional `skill_search` (default) or `skill_prepare_query`. |
| `embedding` | None | None | Optional numeric finite nonzero query vector; requires `embedding_parameters`. |
| `embedding_parameters` | None | None | Full identity returned by preparation; required with `embedding`. |
| `query` | Search query argument | None | Required search text. |
| `top_n` | `--top-n` | Overrides `output.max_results_default` | Maximum records returned by one search, including each batch entry; absent requests use the configured default. A value outside 1–100 produces the "`top_n` out of range" error from the [finder protocol module](skill-finder-protocol.md). |
| `debug` | `--debug` | None | Optional boolean, default `false`. Enables query diagnostics and diagnostics for each returned match in a single JSON response. |

The indexer rejects exclusion patterns that escape the skills root. Invalid settings produce an explicit error naming the setting and prevent the affected utility from proceeding.

## Configuration and location acceptance

- Given conflicting CLI, explicit-file, environment and adjacent-file destinations, all operations select the CLI `--index-path` file.
- Without that option, `index.path` or `skills.root` supplied by `--config` wins over `SKILL_ROOT` and adjacent-file settings. A file supplying neither path nor root leaves index selection to the next applicable tier.
- Without a relevant explicit-file setting, `SKILL_ROOT` wins even when adjacent configuration supplies an `index.path` or another root.
- With no higher-tier selector, adjacent `index.path` overrides its root-derived default. With no root or path setting at all, a binary at `{installation}/skill-finder.exe` selects `{installation}/skill-finder.index.sqlite`; indexing and search select the same file.
- Changing the working directory changes resolution of relative CLI paths only; it does not change executable-derived defaults or paths relative to an already selected configuration file.
- Both equals and separate-value option forms select identical settings, including when the finder consumes redirected JSON. An invalid explicit config or selected index produces an error without fallback or file creation by the finder.

Invocation root/all scope is defined by the [command contract](combined-command-options-proposal.md#indexed-skill-listing-and-search-scope), not persisted embedding/configuration state. Search defaults to root-only and list defaults to all records. These command options remain effective with redirected search JSON.
