# Shared configuration contract

This is the authoritative location for configuration and request-parameter names, meanings, defaults, ranges, and precedence. All operations of the single `skill-finder` utility support `--index-path=PATH` and `--config=PATH`, also accepting the separate-value forms `--index-path PATH` and `--config PATH`. These options follow an explicit command and may appear before or after search query arguments and remain effective for redirected standard input. The [index selection contract](index-selection-contract.md) defines publication and encoder-selection behavior.

Indexing and search settings are resolved by the same configuration loader. Operation selection does not choose another file, installation root or models folder. The [combined command contract](combined-command-options-proposal.md) defines the selected commands and default-search dispatch. The command contract defines indexing-only source overrides, index-file selection and the supported option scopes.

## Configuration and location precedence

Apply the following sources from highest to lowest priority. For root and index selection, use the first tier supplying the relevant path or root; a higher-tier root supplies the default index in that root before considering lower-tier index settings.

| Priority | Source | Root and index selection |
| --- | --- | --- |
| 1 | `--index-path=PATH` | Select this exact index file; source-library selection is unchanged. |
| 2 | Configuration selected by `--config=PATH` | Use its `index.path` when supplied; otherwise its nonempty `skills.root` selects `{skills.root}/skill-finder.index.sqlite`. Settings absent from this file may come from lower tiers. |
| 3 | `SKILL_ROOT=PATH` | Select this skills root and `{SKILL_ROOT}/skill-finder.index.sqlite`, ahead of executable-adjacent configuration. |
| 4 | Executable-adjacent configuration | Read `skill-finder.toml` and then optional `skill-finder.local.toml` beside the running executable. Use the combined `index.path`, or its nonempty `skills.root` with the default filename. |
| 5 | No applicable configuration or environment root | Derive the root from the running executable's containing directory and select `skill-finder.index.sqlite` directly in that directory. |

Within a configuration source, an explicit `index.path` is more precise than the default computed from its `skills.root`. At tier 4, merge the adjacent files by setting: the local file overrides values present in the main file while preserving main-file settings it omits. The file named by `--config` is the explicit source; do not infer an additional local file beside that selected path. Other configuration values resolve by setting: an explicit configuration value overrides the adjacent files; an absent value may use a lower-tier value or its documented default. `SKILL_ROOT` supplies a root only. An indexer `--skills-root` override continues to control source discovery only and does not change this index-selection precedence.

Resolve relative CLI values for both new options from the invocation's working directory. Resolve a relative `index.path` from the directory containing the configuration file that supplied it, including an explicit `--config` file. Retain this origin when combining settings. Do not search the working directory for configuration automatically. Executable-adjacent lookup uses the running binary's folder, independent of the working directory; every operation resolves this same configuration through the [unified utility contract](unified-utility-contract.md#configuration-and-locations).

The configured or derived skills root selects source content and the default index location. `SKILL_ROOT` does not select a configuration file. `SKILL_ROOT` and the selected index do not change the models folder. The models folder follows `model.location` under [Model location](#model-location); runtime locations follow the [installation and storage contract](installation-and-storage.md).

A configuration file that exists but cannot be parsed is a startup error with the message `The configuration file {path} cannot be read: {parser message} at line {line}, column {column}. Fix that line, or rename the file to start with defaults.` The utility does not fall back to defaults in that case. Missing optional adjacent files are not errors. An explicitly selected `--config` file must exist and be readable; a missing, unreadable or malformed file fails startup with its path and an actionable remedy, without silently loading another file instead. Empty path-option values and an empty `SKILL_ROOT` are invalid; an explicit empty `--description` is permitted to clear collection metadata; an unset variable contributes no value.

## Skills root inference

When no source supplies a nonempty `skills.root` or `SKILL_ROOT`, all operations use the directory containing the single running executable: for `{root}/skill-finder.exe`, the derived root is `{root}` and the index is `{root}/skill-finder.index.sqlite`. There is no additional ascent to the parent of that directory. Before source discovery, indexing rejects a root that is not an accessible folder with the message `Cannot find the skills folder: {path} does not exist or cannot be read. Set skills.root in the selected configuration file, or set the SKILL_ROOT environment variable.` Search and index inspection do not require the source directory to be readable or present; absolute skill-file locations are stored in the selected index. `migrate` does not accept this inferred root: it requires an established root under the [migrate contract](migrate-contract.md#skills-root-requirement).

## Common sections

The encoder is built into the application and has no configuration setting. Only the folder that holds its files is configurable, through `model.location`. The [embedding module](skill-indexer-embedding.md#application-owned-local-encoder) defines it.

| Section | Option | Allowed value and effect |
| --- | --- | --- |
| `skills` | `root` | Absolute skills repository path. An empty value contributes no root at that tier; if no source supplies a root, use "Skills root inference". |
| `index` | `path` | Optional nonempty index-file path shared by all operations. Relative paths resolve from the file supplying this value. It overrides that source's root-derived default and participates in the location precedence above. `--index-path` overrides it. A selected missing or invalid finder index never falls back to another index. |

## Model location

| Section | Option | Allowed value and effect |
| --- | --- | --- |
| `model` | `location` | Optional nonempty path of the folder that holds the model files. All operations read it. Relative paths resolve from the folder of the configuration file that supplies the value. An absent value selects `models/` in the installation root, which is the folder beside the executable. A value that is present but empty is a mistake: the operation uses that default folder. Every operation except `search` also prints a warning once on standard error (`The setting model.location is empty, so the models folder {path} is used. Set a folder path, or remove the setting.`). `search` uses the default folder silently, because it never writes to standard error. |

The models folder holds `{sanitised_model_name}/` model folders and the acquisition lock, as the [embedding module](skill-indexer-embedding.md#model-file-location-and-acquisition) defines. The value is resolved by setting, not by the root and index tiers above: the file named by `--config` supplies it first, then the merged executable-adjacent files (`skill-finder.local.toml` overrides `skill-finder.toml`), then the default. A present but empty value in the first source that sets the key selects the default folder, and the lower sources are not consulted. `--index-path`, `SKILL_ROOT` and `skills.root` have no effect on it. The folder need not exist when the setting is read. `build` and `rebuild` create it when they download the model. Search never creates it. A value that names an existing file, or a folder that cannot be created, is a startup error that names the setting and the path. The shipped configuration leaves `model.location` absent, so the default applies.

The finder also consumes `output.max_results_default` and `output.language`, and ignores indexer-only discovery settings. The indexer validates its build settings before indexing. The finder compares the selected index identity with the built-in identity before searching. No operation substitutes another encoder.

## Supported agents

Agents are configured in two sections, defined in the [agent registry contract](agent-registry-contract.md): `[agents.home]` (agent name to home folder relative to the profile) and the optional `[agents.redirect]` (agent name to an environment variable, optionally with a relative path). No agent name or folder is fixed in the program. The [registry initialization rules](agent-registry-contract.md#initialisation) define when commands write the default seed to the selected configuration. The scope folder in the skills root is always `.<agent name>` and is not configurable.

Interface text has its own language setting, `output.language`, under the [localization contract](localization-contract.md). That setting does not translate skill text. Translation of skill text before embedding is reserved for a later version and is not implemented. A `[translation]` section in a configuration file is ignored by all operations.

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

## Interface language

| Section | Option | Allowed value and effect |
| --- | --- | --- |
| `output` | `language` | Language code such as `en` or `pl`, or `auto`. `auto` or an absent value uses the next source. All operations read it. |

The utility language is chosen in this order: `output.language`, the operating-system locale, then `en`. There is no command-line option or dedicated environment variable for it. The shipped message catalogue is English. The [localization contract](localization-contract.md) defines the fallback rules and the boundary between messages and semantic search.

## Indexing command parameters

The [combined command contract](combined-command-options-proposal.md#command-options) defines accepted command options. `build` discovers skills and updates the index incrementally; `rebuild` re-reads the skills already indexed and never discovers or adds skills. Both accept `--summary` and `--description TEXT`. Only `build` accepts `--skills-root`, `--discovery-depth N` and repeatable `--exclude-path GLOB`.

`--skills-root PATH` overrides source discovery for indexing, and selects the destination root of `migrate`. It never changes index selection, except that `migrate` uses it for the default index when no other source supplies a root. `--index-path PATH` selects the exact database for indexing, searching or statistics. No aliases are supported. Conflicting selectors are argument errors.

Option names accept unique prefixes within the selected command's supported vocabulary. Full supported names take precedence. Command prefixes follow the combined command contract; option values remain literal; ambiguous and unknown prefixes fail with code 2 before configuration or indexing. `-h` is the help alias.

## Finder request parameters

Search fields with command-line equivalents have the same meaning in either input form. Session fields are JSON-only. A request value overrides a configured default for that request only.

The finder accepts one query per positional command-line argument, or a single request object or nonempty JSON array on standard input under the [batch input contract](skill-finder-protocol.md#batch-search-input). Array entries can be query strings or search request objects. Command-line `--top-n` and `--debug` apply to every positional query; otherwise configured defaults apply. Standard-input arrays carry per-entry settings and ignore command-line request flags under the [input-mode rules](skill-finder-commands.md). Each entry's `top_n` limits that search before merging; the [combined result](skill-finder-search.md#combined-batch-results) has no additional global cap.

`--index-path=PATH` and `--config=PATH` are shared startup options under the precedence above, with separate-value forms also supported. They remain effective for either input form and have no JSON request fields. Redirected stdin takes precedence over query arguments. These startup options keep their own precedence.

New published indexes are SQLite databases, with default filename `skill-finder.index.sqlite` directly in the selected root. Selecting one through configuration or `--index-path` uses the [read-only storage contract](sqlite-storage-contract.md#read-only-finder-access). SQLite/sqlite-vec capabilities and versions come from the supported application build and database metadata only.

| JSON field | Command flag | Config relationship | Meaning and default |
| --- | --- | --- | --- |
| `tool` | None | None | Optional `skill_search` (the only value; default). |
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
- With no `model.location` in any source, every operation uses `models/` beside the executable, whatever the working directory, index file or `SKILL_ROOT`.
- With `model.location = "../shared-models"` in the `--config` file, a relative path resolves from that file's folder and build, rebuild and search all use it. A `model.location` in `skill-finder.local.toml` overrides the one in `skill-finder.toml`.
- An empty `model.location` in the `--config` file or in an adjacent file selects `models/` beside the executable (with the warning, except for `search`), even when a lower source sets a folder.
- A `model.location` that names an existing file produces a startup error naming the setting and path.
- Both equals and separate-value option forms select identical settings, including when the finder consumes redirected JSON. An invalid explicit config or selected index produces an error without fallback or file creation by the finder.

Invocation root/all scope is defined by the [command contract](combined-command-options-proposal.md#indexed-skill-listing-and-search-scope). Search defaults to root-only and list defaults to all records. These command options remain effective with redirected search JSON.
