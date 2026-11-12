# Shared configuration contract

This is the authoritative location for configuration and request-parameter names, meanings, defaults, ranges, and precedence. Both utilities read `skill-indexer.toml` beside the running binary. A machine-specific `skill-indexer.local.toml` in the same location may override it. `SKILLS_ROOT` overrides `skills.root` after the files are combined; an indexer command-line root override, when supplied, has highest priority. The finder has no root or provider override flags. Index-file selection and the distinction between indexer embedding defaults and finder encoder settings are defined in the [index selection contract](index-selection-contract.md).

A configuration file that exists but cannot be parsed is a startup error with the message `The configuration file {path} cannot be read: {parser message} at line {line}, column {column}. Fix that line, or rename the file to start with defaults.` Neither utility falls back to defaults in that case. An absent file is not an error.

## Skills root inference

When `skills.root` is empty after all sources are combined, both utilities infer the skills root as the parent of the folder that contains the running binary. For a binary at `{root}/bin/skill-indexer`, the root is `{root}`. If the inferred path is not an accessible folder, startup fails with the message `Cannot find the skills folder: {path} does not exist or cannot be read. Set skills.root in skill-indexer.toml, or set the SKILLS_ROOT environment variable.` The module specifications refer to this section and do not restate the rule.

## Common sections

The vector-affecting embedding settings below are indexer build defaults. The finder consumes only the settings assigned to it by the [index selection contract](index-selection-contract.md#finder-encoder-settings).

| Section | Option | Allowed value and effect |
| --- | --- | --- |
| `skills` | `root` | Absolute skills repository path; empty means infer as described in "Skills root inference". |
| `embedding` | `provider` | `local` (default), `ollama`, or `api`; indexer additionally accepts `cli`, finder additionally accepts `external`. |
| `embedding` | `model` | Embedding model identifier; default `BAAI/bge-small-en-v1.5` (384 dimensions). Local execution requires compatible ONNX model/tokenizer artifacts; supported registry models and validated imported bundles follow the [model selection contract](skill-indexer-embedding.md#explicit-model-selection). |
| `embedding` | `ollama_url` | Ollama endpoint; default `http://localhost:11434`. |
| `embedding` | `ollama_model` | Required when provider is `ollama`. |
| `embedding` | `api_url` | Required complete embeddings endpoint when provider is `api`; uses the OpenAI-compatible JSON envelope. |
| `embedding` | `api_key_env` | Required environment-variable name when provider is `api`; the key itself is never stored in configuration. Optional for `cli`, where only its name is supplied to the adapter. |

Additional flat keys in `[embedding]`:

| Option | Allowed value and effect |
| --- | --- |
| `dimensions` | Optional positive integer. Requests API output size and checks vector size for every provider. Does not resize local vectors. |
| `query_prefix` | Optional string. Absence selects the model default; an explicit empty string disables it. BGE-small defaults to `Represent this sentence for searching relevant passages: `. |
| `document_prefix` | String, default empty. Prepended after skill normalization. |
| `document_parameters` | Object/table, default empty. Extra document-role API fields or CLI parameters. |
| `query_parameters` | Object/table, default empty. Extra query-role API fields or host function parameters. |
| `batch_size` | Integer 1–256, default `32`. Maximum changed documents per indexer embedding call. |
| `cli_program` | Required nonempty native executable for indexer `cli`; scripts run through an explicit interpreter. `.bat` and `.cmd` programs are rejected. |
| `cli_args` | String array, default empty; passed literally without a shell. |
| `cli_timeout_seconds` | Positive integer, default `120`; direct-child lifetime per batch. |

Role parameter objects must not contain reserved keys `model`, `input`, `dimensions`, or `encoding_format`. They must not contain credentials. Local embeddings use prefixes and dimension checks; service-specific role parameters are meaningful for API/CLI providers. The BGE-small local default resolves to the quantized `Qdrant/bge-small-en-v1.5-onnx-Q` export used in the baseline benchmark. Provider envelopes, CLI limits, and session behavior are defined in the [embedding provider contract](embedding-provider-contract.md).

In finder `external` mode the host obtains query vectors through its own embedding function; credentials, endpoints, and local model initialization are unnecessary. Published identity supplies the encoder settings. The consuming LLM is independent of this encoder. A finder-local override of `provider = "external"` selects host-managed query embedding without changing the index identity.

The finder also consumes `output.max_results_default` and ignores indexer-only discovery settings. The indexer validates its effective provider and required build settings before indexing. The finder validates the selected index identity and only the transport settings needed for the requested operation; stale indexer model settings or missing unused credentials do not prevent preparation or host-vector search. Neither utility substitutes another encoder. Environment variable secrets must not appear in diagnostics or logs.

Translation of skill text before embedding is reserved for a later version and is not implemented. A `[translation]` section in a configuration file is ignored by both utilities.

## Provider retry policy

Both utilities apply this policy to `ollama` and `api` requests. On a transient failure (HTTP 5xx or a connection error) retry up to three times, waiting 1 s, 4 s, and 15 s before the first, second, and third retry. An HTTP 429 response is retried after the number of seconds in its `Retry-After` header, or 60 s when the header is absent, and counts as one of the three retries. Any other 4xx response is a permanent failure and is not retried. When retries are exhausted the request fails with an explicit error naming the provider.

## Indexer-only discovery options

| Section | Option | Allowed value and effect |
| --- | --- | --- |
| `skills` | `exclude_paths` | Path globs relative to the skills root. A matching file or directory and its descendants are outside discovery. Defaults exclude `.archive`, `.system`, `.git`, `.obsidian`, and `.index` directories at any depth. |
| `skills` | `discovery_depth` | Nonnegative integer; default `1`. `1` scans only direct children of the root, `N` scans up to N levels, and `0` means unlimited traversal. Command-line help text must state "0 means unlimited". |
| `skills` | `include_dirs` | Optional directory-path globs relative to root. A matching directory is treated as one additional skill folder: only its own `SKILL.md` is considered, with no deeper descent, even when it lies beyond the discovery depth. It never overrides `exclude_paths`. Patterns containing `..` are rejected at configuration validation. |

## Finder-only option

| Section | Option | Allowed value and effect |
| --- | --- | --- |
| `output` | `max_results_default` | Maximum search records returned when `top_n` is not specified in the request; integer 1–100, default `5`. |

## Indexer command parameters

| Parameter | Config relationship | Meaning and default |
| --- | --- | --- |
| `--skills-root` | `skills.root` | Overrides files and `SKILLS_ROOT` for that invocation; absent by default. |
| `--output PATH` | No setting | Selects the index file for `rebuild`, `status`, or `validate`; absent uses the default in the [index selection contract](index-selection-contract.md#selecting-paths). Does not change discovery or model-cache roots. |
| `--discovery-depth` | `skills.discovery_depth` | Overrides configured depth for that invocation; absent by default. |
| `--exclude-path` | Adds to `skills.exclude_paths` | Repeatable path glob; absent by default. Exclusions always win over inclusion. |
| `--rebuild` | No setting | Re-embeds every discovered valid skill regardless of MD5; false by default. Supported by `rebuild`. |
| `--summary` | No setting | Prints the detailed run summary defined in the [indexer command module](skill-indexer-commands.md); false by default. Supported by `rebuild`, including forced rebuilds. |
| `--model SELECTOR` | Invocation-only override of `embedding.provider` and `embedding.model` | Selects a local model by cached name, Hugging Face name/repository ID, or local model-file path. Requires `--rebuild` unless the resolved model matches the existing index. `--model ?` lists downloaded models instead of rebuilding and is also valid without a subcommand: `skill-indexer --model '?'`. Defined in the [model selection contract](skill-indexer-embedding.md#explicit-model-selection). Other selectors require the `rebuild` command; absent uses configured settings. |

Indexer long options accept any unique prefix of a supported full option name. Exact full names take precedence. Prefix uniqueness is checked against all known indexer long options, even when an option is unavailable for the current command. For example, `--sum` resolves to `--summary`, while `--s` is ambiguous between `--skills-root` and `--summary`. An ambiguous prefix is an argument error naming the matching options and exits with code 2 before configuration loading or indexing. Unknown prefixes are argument errors. Resolving a prefix does not make an option valid for a command that does not support it. Existing `-h` remains supported; no other single-letter aliases are required.

Only option positions are expanded. Values supplied to options, including paths and globs, remain literal strings. Abbreviation does not apply to command names.

## Finder request parameters

Search fields with command-line equivalents have the same meaning in either input form. Session fields are JSON-only. A request value overrides a configured default for that request only.

`--index PATH` is a startup option defined in the [index selection contract](index-selection-contract.md#selecting-paths). It selects the file for either input form and has no JSON request field.

| JSON field | Command flag | Config relationship | Meaning and default |
| --- | --- | --- | --- |
| `tool` | None | None | Optional `skill_search` (default) or `skill_prepare_query`. |
| `embedding` | None | None | Optional numeric finite nonzero query vector; requires `embedding_parameters`. |
| `embedding_parameters` | None | None | Full identity returned by preparation; required with `embedding`. |
| `query` | Search query argument | None | Required search text. |
| `top_n` | `--top-n` | Overrides `output.max_results_default` | Maximum records returned; absent requests use the configured default. A value outside 1–100 produces the "`top_n` out of range" error from the [finder protocol module](skill-finder-protocol.md). |
| `debug` | `--debug` | None | Optional boolean, default `false`. Enables query diagnostics and diagnostics for each returned match in a single JSON response. |

The indexer rejects exclusion patterns that escape the skills root. Invalid settings produce an explicit error naming the setting and prevent the affected utility from proceeding.
