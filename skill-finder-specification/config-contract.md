# Shared configuration contract

This is the authoritative location for configuration and request-parameter names, meanings, defaults, ranges, and precedence. All operations of the single `skill-finder` utility support `--index-path=PATH` and `--config=PATH`, also accepting the separate-value forms `--index-path PATH` and `--config PATH`. These options follow an explicit command and may appear before or after search query arguments and remain effective for redirected standard input. The [index selection contract](index-selection-contract.md) defines publication and encoder-selection behavior.

Indexing and search settings are resolved by the same configuration loader. Operation selection does not choose another file, installation root or models folder. The [combined command contract](combined-command-options-proposal.md) defines the selected commands and default-search dispatch. The command contract defines indexing-only source overrides, index-file selection and the supported option scopes.

## Configuration and location precedence

[Named indexes](named-indexes.md) defines repeated `[[index]]` tables, whole-definition local replacement and selection with `--index-name`. The following single-file defaults apply per target.

Apply the following sources from highest to lowest priority. For root and index selection, use the first tier supplying the relevant path or root; a higher-tier root supplies the default index in that root before considering lower-tier index settings.

| Priority | Source | Root and index selection |
| --- | --- | --- |
| 1 | `--index-path=PATH` | Select this exact index file; source-library selection is unchanged. |
| 2 | Configuration selected by `--config=PATH` | Use its repeated index definitions when present. Otherwise use its `index.path` when supplied; otherwise its nonempty `skills.root` selects `{first_root}/skill-finder.index.sqlite`. Settings absent from this file may come from lower tiers. |
| 3 | `SKILL_ROOT` | Select one default index per distinct root, ahead of automatically selected configuration. |
| 4 | Automatic configuration | Select one main file and its sibling overlay as described below. Use the merged named definitions when present. Otherwise use the combined `index.path`, or its nonempty `skills.root` with the default filename. |
| 5 | No applicable configuration or environment root | Derive the root from the application root and select `skill-finder.index.sqlite` directly in that directory. |

For both Rust and Python, locate the package relative to the actual entry point in `bin/` or `scripts/`. Its parent directory containing `SKILL.md` is the package root. For automatic lookup, select `<package>/skill-finder.toml` first. If absent, only the native executable may select `<package>/bin/skill-finder.toml`. Python may detect native settings for [optional migration](#python-configuration-migration). It never loads them in place as active settings. Python rejects `--config` targeting a file in that directory before reading it. A standalone native executable without a package uses its own directory. Never search the caller’s directory, the Python interpreter directory or unrelated ancestors.

Read only the chosen main file and its optional sibling `skill-finder.local.toml`. Throughout these contracts, adjacent configuration means this selected pair. A package-root main file shadows the entire bin pair, including keys missing from the package file. A malformed or unreadable selected file fails startup. When no applicable main file exists, use the application root for generation and overlay lookup. Only the native executable may update a selected bin configuration. Explicit `--config` and `SKILL_ROOT` keep their stated priorities.

Within a configuration source, an explicit `index.path` is more precise than the default computed from its `skills.root`. At tier 4, merge repeated index tables by name under the [named index rules](named-indexes.md#definitions-and-defaults). For other settings merge the adjacent files by setting: the local file overrides values present in the main file while preserving main-file settings it omits. The file named by `--config` is the explicit source; do not infer an additional local file beside that selected path. Other configuration values resolve by setting: an explicit configuration value overrides the adjacent files; an absent value may use a lower-tier value or its documented default. `SKILL_ROOT` supplies a root only. An indexer `--skills-root` override continues to control source discovery only and does not change this index-selection precedence.

Resolve relative CLI values for both new options from the invocation's working directory. Resolve a relative `index.path` from the directory containing the configuration file that supplied it, including an explicit `--config` file. Retain this origin when combining settings. Do not search the working directory for configuration automatically. Every operation resolves this same configuration through the [unified utility contract](unified-utility-contract.md#configuration-and-locations).

The configured or derived skills root selects source content and the default index location. `SKILL_ROOT` does not select a configuration file. `SKILL_ROOT` and the selected index do not change the models folder. The models folder follows `model.location` under [Model location](#model-location); runtime locations follow the [installation and storage contract](installation-and-storage.md).

A configuration file that exists but cannot be parsed is a startup error with the message `The configuration file {path} cannot be read: {parser message} at line {line}, column {column}. Fix that line, or rename the file to start with defaults.` The utility does not fall back to defaults in that case. Missing optional adjacent files are not errors. An explicitly selected `--config` file must exist and be readable; a missing, unreadable or malformed file fails startup with its path and an actionable remedy, without silently loading another file instead. Empty CLI path-option values and an empty `SKILL_ROOT` are invalid; an explicit empty `--description` is permitted to clear collection metadata; an unset variable contributes no value.

## Python configuration migration

When the shared `skill-finder.toml` is absent and `bin/skill-finder.toml` exists, Python may offer to move the native configuration beside `SKILL.md`. Only offer this during interactive `build` or `rebuild` with a terminal for input and prompts, no explicit `--config`, and a writable package directory. This is the sole exception to noninteractive indexing. Help, search, list, stats, skill migration, redirected input and unattended runs never prompt or move settings.

Before consent, check existence, permissions and conflicts only. Include the sibling `bin/skill-finder.local.toml` when present. Show the source and destination paths, explain that both runtimes will use the moved settings, and ask `Move these configuration files beside SKILL.md? [y/N]`. Only an explicit `y` or `yes`, ignoring case, authorizes the move. Declining, blank input, EOF, an unavailable terminal, a read-only location or an existing destination leaves the native files intact. Continue with normal Python sources and defaults. While migration is pending, suppress automatic creation of a shared main file that would mask the native settings.

After approval, validate the files, preserve comments and settings, and rebase relative paths to keep their original targets. If preservation is impossible, stop the move and report the affected setting. Recheck permissions and conflicts before committing. Never overwrite a destination. Verify the complete shared pair before removing the originals. Recover from failure or interruption without losing either file or leaving a partial configuration active. Report failures with the affected paths. On success, load the shared configuration for this invocation. Subsequent runs use it without prompting.

## Generated configuration and defaults

When [initialisation](agent-registry-contract.md#initialisation) creates `skill-finder.toml`, include every supported fixed option exactly once, followed by both populated agent seed tables. Include comments describing each option's purpose, default and accepted type, with examples of nonempty integers, arrays and paths. Include a commented example showing that `[[index]]` may repeat, that only `roots` is required, and that users must remove the legacy `[index]` table before enabling the example in the same file. The following excerpt shows the initial values of the fixed settings.

```text
[skills]
root =  # Example: ["D:/Skill Root 1", "D:/Skill Root 2"]
exclude_paths =  # Use the default exclusions
include_dirs =
discovery_depth =

# Repeat [[index]] for each index. Remove [index] and its path before enabling.
# [[index]]
# roots = ['D:/skills/development']
# name = "development"  # Defaults to the first root folder name
# description = "Development skills"
# path = 'D:/indexes/dev.sqlite'

[index]
path =

[model]
location =

[log]
path =
name =  # Use index.log

[output]
max_results_default =
language =
```

Skill Finder extends TOML with blank assignments. At a key assignment, `key=`, `key =    ` and `key = # comment` select the documented default without a warning. Only spaces or tabs may precede the optional comment after `=`. The assignment ends on that line. Standard TOML parsers reject this extension. Recognise it only at an assignment boundary, preserving quoted text, multiline strings, comments, arrays and normal syntax errors.

An omitted key inherits from lower sources. A blank assignment masks lower configuration values for that key alone. For `skills.root` and `index.path`, remove masked values before applying the root and index tiers. `SKILL_ROOT` retains its priority. Agent entries use the [registry defaults](agent-registry-contract.md#initialisation).

Quoted empty strings (`""` or `''`) and empty arrays (`[]`) are explicit values subject to the setting's type and constraints. `exclude_paths = []` clears all exclusions configured through that setting. `exclude_paths =` restores the default exclusions. The default for `include_dirs` adds no directories. Reject quoted empty strings for integer and array settings and for paths requiring a file or folder, except for the log controls below.

## Environment variables in paths

For `skills.root`, `index.path`, `model.location` and `log.path`, expand each `%NAME%` in the selected nonempty string once using the process environment before validating or resolving the path. Use host variable-name case rules. Leave unmatched percent signs literal. If a referenced variable is missing or empty, fail the affected command with the setting and variable name before creating files. Resolve a relative result against the supplying file's directory where relative paths are allowed. `skills.root` must expand to an absolute path. `log.name` remains a literal filename.

## Ordered skills roots

Each index has its own ordered list of source repositories. A single path is a one-element list. The first root is the primary root wherever a default index location or migration destination requires one directory.

| Source | Accepted form |
| --- | --- |
| `skills.root` in TOML | One absolute path string or an ordered array of absolute path strings, for example `root = ["D:/team", "D:/personal"]` under `[skills]`. Expand environment variables per entry. |
| `SKILL_ROOT` | One path or a semicolon-separated list on every platform, for example `D:/team;D:/personal`. |
| `--skills-root` on `build` | Repeatable. Each occurrence accepts one path or a semicolon-separated list in either option syntax. Split each value, then concatenate in command-line order. Quote lists in shells that interpret semicolons. |

The highest-priority applicable root source supplies the whole list. A `build` command-line list replaces all configured and environment roots for discovery. Resolve index selection separately under [location precedence](#configuration-and-location-precedence), including the [migration exception](migrate-contract.md#skills-root-requirement). Each root-derived index uses its own first root. An explicit index path selects one database under the [single-target rules](named-indexes.md#selection-and-results).

Split only environment and command-line lists, trimming surrounding spaces and tabs per segment. Preserve embedded spaces and drive-letter colons. Resolve relative CLI and environment entries from the invocation directory. Reject empty segments, empty array elements and an empty root array with a diagnostic identifying the source and entry. A [blank assignment](#generated-configuration-and-defaults) retains its reset semantics.

For discovery, resolve directories to physical locations and keep the first occurrence of each directory. Validate all roots before publishing. An inaccessible root fails the build and preserves the previous index. Search, list and stats can read the combined index without access to the repositories.

## Skills root inference

When no source supplies a named definition, nonempty `skills.root` or `SKILL_ROOT`, all operations use the application root. For `{root}/bin/skill-finder.exe` or `{root}/scripts/skill-finder.py`, the derived root is `{root}` and the index is `{root}/skill-finder.index.sqlite`. There is no additional ascent to the parent of that directory. Before source discovery, indexing rejects a root that is not an accessible folder with the message `Cannot find the skills folder: {path} does not exist or cannot be read. Set skills.root in the selected configuration file, or set the SKILL_ROOT environment variable.` Search and index inspection do not require the source directory to be readable or present; absolute skill-file locations are stored in the selected index. `migrate` does not accept this inferred root: it requires an established root under the [migrate contract](migrate-contract.md#skills-root-requirement).

## Common sections

The encoder is built into the application and has no configuration setting. Only the folder that holds its files is configurable, through `model.location`. The [embedding module](skill-indexer-embedding.md#application-owned-local-encoder) defines it.

| Section | Option | Allowed value and effect |
| --- | --- | --- |
| `skills` | `root` | One path or an array under [ordered skills roots](#ordered-skills-roots). A blank assignment contributes no root at that tier; if no source supplies a root, use "Skills root inference". |
| `[[index]]` | `roots`, `name`, `description`, `path` | [Repeatable definitions and defaults](named-indexes.md#definitions-and-defaults). |
| `index` | `path` | Optional index-file path shared by all operations. Relative paths resolve from the file supplying this value. It overrides that source's root-derived default and participates in the location precedence above. `--index-path` overrides it. A selected missing or invalid finder index never falls back to another index. |

## Model location

| Section | Option | Allowed value and effect |
| --- | --- | --- |
| `model` | `location` | Optional path of the folder that holds the model files. All operations read it. Relative paths resolve from the folder of the configuration file that supplies the value. An absent value selects `models/` at the application root. A blank assignment selects the same default. |

The models folder holds `{sanitised_model_name}/` model folders and the acquisition lock, as the [embedding module](skill-indexer-embedding.md#model-file-location-and-acquisition) defines. The value is resolved by setting, not by the root and index tiers above: the file named by `--config` supplies it first, then the selected main file and sibling overlay (`skill-finder.local.toml` overrides `skill-finder.toml`), then the default. `--index-path`, `SKILL_ROOT` and `skills.root` have no effect on it. The folder need not exist when the setting is read. `build` and `rebuild` create it when they download the model. Search never creates it. A value that names an existing file, or a folder that cannot be created, is a startup error that names the setting and the path. The generated configuration uses `location =` in `[model]`.

The finder also consumes `output.max_results_default` and `output.language`, and ignores indexer-only discovery settings. The indexer validates its build settings before indexing. The finder compares the selected index identity with the built-in identity before searching. No operation substitutes another encoder.

## Diagnostic log destination

After configuration precedence, an explicit empty string for either `log.name` or `log.path` disables file logging. Check this before expanding or validating the other log setting. This rule governs all diagnostic log obligations in the indexing contracts, including builds invoked by `migrate`. While disabled, skip log directory creation and all log reads, writes and rotations. Preserve console warnings, errors and exit codes. Omit instructions to inspect a log and any log path from messages. `stats` reports `log: disabled` and `warnings: unavailable`. The following destination rules apply when logging is enabled.

| Section | Option | Allowed value and effect |
| --- | --- | --- |
| `log` | `name` | Optional filename, including any extension the user wants. It must be a single valid filename for the host filesystem, excluding `.` and `..`, drive prefixes, and `/` or `\` separators. Use it verbatim. The default is `index.log`. |
| `log` | `path` | Optional directory path for the active log and its rotations. A relative path resolves from the configuration file that supplies it. The default is the [selected index's state directory](index-selection-contract.md#selecting-paths). |

Resolve each key independently in descending priority from the file selected by `--config`, then `skill-finder.local.toml`, then `skill-finder.toml`, then the key's default. Combine the resulting directory and filename. `build`, `rebuild`, and `stats` use that destination, including builds and rebuilds invoked by `migrate`. The filename controls the extension, and [rotation](data-contract.md#publication-and-recovery) preserves the extension of a custom filename.

```toml
[log]
path = "../diagnostics"
name = "team-index.txt"
```

`build` and `rebuild` create the log directory when needed for the first write. `stats` reads the resolved log files without creating them or their directory. Reject an invalid value with an error naming the setting. If the selected destination cannot be used, report the affected path. Only the resolved destination is used for log I/O.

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
| `output` | `max_results_default` | Maximum records returned by each search when `top_n` is omitted, including batch entries; integer 1â€“100, default `5`. |

## Interface language

| Section | Option | Allowed value and effect |
| --- | --- | --- |
| `output` | `language` | Language code such as `en` or `pl`, or `auto`. `auto` or an absent value uses the next source. All operations read it. |

The utility language is chosen in this order: `output.language`, the operating-system locale, then `en`. There is no command-line option or dedicated environment variable for it. The shipped message catalogue is English. The [localization contract](localization-contract.md) defines the fallback rules and the boundary between messages and semantic search.

## Indexing command parameters

The [combined command contract](combined-command-options-proposal.md#command-options) defines accepted command options. `build` discovers skills and updates the index incrementally; `rebuild` re-reads the skills already indexed and never discovers or adds skills. Both accept `--verbose`, `--summary` and `--description TEXT`. Only `build` accepts `--skills-root`, `--discovery-depth N` and repeatable `--exclude-path GLOB`.

Repeatable `--skills-root` selects the [ordered skills roots](#ordered-skills-roots) for `build`. For `migrate`, `--skill-root` (also accepted as `--skills-root`) selects [one destination](migrate-contract.md#skills-root-requirement). `--index-path PATH` selects the exact database. Conflicting index selectors are argument errors.

Option names accept unique prefixes within the selected command's supported vocabulary. Full supported names take precedence. Command prefixes follow the combined command contract; option values remain literal; ambiguous and unknown prefixes fail with code 2 before configuration or indexing. `-h` is the help alias.

## Finder request parameters

Search fields with command-line equivalents have the same meaning in either input form. Session fields are JSON-only. A request value overrides a configured default for that request only.

The finder accepts one query per positional command-line argument, or a single request object or nonempty JSON array on standard input under the [batch input contract](skill-finder-protocol.md#batch-search-input). Array entries can be query strings or search request objects. Command-line `--top-n` and `--debug` apply to every positional query; otherwise configured defaults apply. Standard-input arrays carry per-entry settings and ignore command-line request flags under the [input-mode rules](skill-finder-commands.md). Each entry's `top_n` limits that search before merging; the [combined result](skill-finder-search.md#combined-batch-results) has no additional global cap.

`--index-name=NAME[,NAME...]`, `--index-path=PATH` and `--config=PATH` are shared startup options under the precedence above, with separate-value forms also supported. They remain effective for either input form and have no JSON request fields. Redirected stdin takes precedence over query arguments. These startup options keep their own precedence.

New published indexes are SQLite databases, with default filename `skill-finder.index.sqlite` directly in the selected root. Selecting one through configuration or `--index-path` uses the [read-only storage contract](sqlite-storage-contract.md#read-only-finder-access). SQLite/sqlite-vec capabilities and versions come from the supported application build and database metadata only.

| JSON field | Command flag | Config relationship | Meaning and default |
| --- | --- | --- | --- |
| `tool` | None | None | Optional `skill_search` (the only value; default). |
| `query` | Search query argument | None | Required search text. |
| `top_n` | `--top-n` | Overrides `output.max_results_default` | Maximum records returned by one search, including each batch entry; absent requests use the configured default. A value outside 1â€“100 produces the "`top_n` out of range" error from the [finder protocol module](skill-finder-protocol.md). |
| `debug` | `--debug` | None | Optional boolean, default `false`. Enables query diagnostics and diagnostics for each returned match in a single JSON response. |

The indexer rejects exclusion patterns that escape the skills root. Invalid settings produce an explicit error naming the setting and prevent the affected utility from proceeding.

## Configuration and location acceptance

- Launch both entry points from outside the package. With conflicting main files, a root-level `index.path = "team.sqlite"` selects `<package>/team.sqlite` even when the bin overlay supplies another path. Remove the package main file and verify that only the native executable uses the bin pair, with relative values based in `bin/`. Python uses its normal remaining sources and defaults. A malformed bin file affects Python only during an approved migration. Test approval, refusal, noninteractive execution, read-only folders, overlay collisions and interrupted moves. A malformed package main file must report its own path even when the bin file is valid.

- With no higher selectors, `SKILL_ROOT=D:/A;D:/B` and TOML `root = ["D:/A", "D:/B"]` select the same repositories. The environment creates separate targets A and B. The legacy TOML array selects one combined target in A.
- `build --skills-root "D:/A;D:/B" --skills-root=D:/C --skills-root D:/A` discovers A, B and C once each, in that order. The same selection is possible with three separate occurrences or one quoted list. Lower-priority sources add no repositories.
- Reject `D:/A;;D:/B`, `;D:/A` and `D:/A;` in either list input. A missing second repository cannot cause records to disappear through partial publication.

- Given conflicting CLI, explicit-file, environment and adjacent-file destinations, all operations select the CLI `--index-path` file.
- Without that option, named definitions, `index.path` or `skills.root` supplied by `--config` wins over `SKILL_ROOT` and adjacent-file settings. A file supplying neither path nor root leaves index selection to the next applicable tier.
- Without a relevant explicit-file setting, `SKILL_ROOT` wins even when adjacent configuration supplies an `index.path` or another root.
- With no higher-tier selector, adjacent `index.path` overrides its root-derived default. With no root or path setting at all, a packaged binary at `{installation}/bin/skill-finder.exe` selects `{installation}/skill-finder.index.sqlite`; indexing and search select the same file.
- Changing the working directory changes resolution of relative CLI paths only; it does not change executable-derived defaults or paths relative to an already selected configuration file.
- With no `model.location` in any source, every operation uses `models/` at the application root, whatever the working directory, index file or `SKILL_ROOT`.
- With `model.location = "../shared-models"` in the `--config` file, a relative path resolves from that file's folder and build, rebuild and search all use it. A `model.location` in `skill-finder.local.toml` overrides the one in `skill-finder.toml`.
- A blank assignment for `model.location` in the `--config` file or in an adjacent file selects `models/` at the application root without a warning, even when a lower source sets a folder.
- A `model.location` that names an existing file produces a startup error naming the setting and path.
- For a fixed selected index, `build` and `rebuild` write the active log to the destination in the table below, and `stats` reports its absolute path. The index and its lock use their normal selected paths in each case.

  | Effective `[log]` settings | Active log |
  | --- | --- |
  | Neither key supplied | `{index_state}/index.log` |
  | Only `name = "team-index.txt"` | `{index_state}/team-index.txt` |
  | Only `path = "diagnostics"` | `{config_dir}/diagnostics/index.log` |
  | `path = "diagnostics"` and `name = "team-index.txt"` | `{config_dir}/diagnostics/team-index.txt` |

- When an explicit `--config` file supplies `name` and `skill-finder.local.toml` supplies a relative `path`, the effective filename comes from the explicit file and the directory resolves from the local file's directory, regardless of the working directory.
- `log.name = "nested/team-index.txt"` fails before log writes or index publication. With `log.name =` and `log.path = "%TEMP%/logs"`, a process with `TEMP` set to `C:/Temp` on Windows uses `C:/Temp/logs/index.log`. An unset `TEMP` produces an error naming `log.path` and `TEMP`.
- With a lower-priority custom name and directory, setting only `log.path =` in the explicit file restores the state directory and inherits the custom filename.
- With either `name = ""` or `path = ""` under `[log]`, run a build that generates a warning, then `stats`. Existing logs remain untouched, no new log files or directories appear, and the report shows disabled logging and an unavailable warning count.
- `discovery_depth=`, `discovery_depth =   # default` and a tab after the equals sign all select `1`. `discovery_depth = ""` is a type error. `name = "a # b.txt"` preserves the entire quoted filename.
- Loading a newly generated file with no overrides gives the same settings as running without a file, including discovery depth `1`, default exclusions and a search limit of `5`.
- Both equals and separate-value option forms select identical settings, including when the finder consumes redirected JSON. An invalid explicit config or selected index produces an error without fallback or file creation by the finder.

Invocation root/all scope is defined by the [command contract](combined-command-options-proposal.md#indexed-skill-listing-and-search-scope). Search defaults to root-only and list defaults to all records. These command options remain effective with redirected search JSON.
