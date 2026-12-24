# skill-finder interface text, language `en`.
# One section per source module; identifiers keep their module prefix.

## app

app-no-search-entries = The request contains no search entries. Add a query and try again.
app-results-not-serializable = The search results cannot be serialized. Check the published index and run: skill-finder build
app-ranked-skill-unmatched = A ranked skill could not be matched to its indexed record. Rebuild the index by running: skill-finder build
app-batch-entry-error = Batch entry { $position }: { $error }
app-path-unresolved = The { $name } path cannot be resolved. Check the current directory and supply an accessible file path.
app-path-required = The { $option } option requires a nonempty path. Supply a path after the option or as { $option }=PATH.
app-config-conflict = Conflicting configuration file selections were supplied. Choose one { $option } path.
app-index-conflict = Conflicting index file selections were supplied. Choose one { $option } path.

## checklist

checklist-help = Choose skills to move. Up/Down move, Space ticks, a ticks all, Enter confirms, Esc or q cancels.
checklist-ticked-count = { $ticked } of { $total } ticked

## cli
cli-selector-conflict = Select --index-name or --index-path, never both.
cli-transfer-selectors = Use one --source and one different --index-name without --skill-source.

cli-implicit-search-options = Options need an explicit command. Run `skill-finder search` for search options, or choose build, rebuild, list, stats, migrate.
cli-exclude-needs-regex = The --exclude option inverts a pattern. Add a wildcard or --regex PATTERN, or remove --exclude, and run the command again.
cli-list-one-pattern = List accepts one wildcard pattern. Quote a multiword pattern and remove extra arguments.
cli-positional-not-accepted = The `{ $command }` command does not accept positional arguments here. Run `skill-finder { $command } --help` for its options.
cli-option-no-value = The `{ $option }` option does not take a value. Remove the value and run the command again.
cli-option-repeated = The `{ $option }` option was given more than once. Give it once and run the command again.
cli-option-ambiguous = The option `{ $option }` is ambiguous for `{ $command }`. Use one of these full option names: { $names }.
cli-option-unsupported-anywhere = The option `{ $option }` is not supported by `{ $command }`. Remove it or use a supported option. Run `skill-finder { $command } --help` for its options.
cli-option-unsupported-here = The option `{ $option }` is not supported by `{ $command }`. It applies to: { $owners }. Run `skill-finder { $command } --help` for its options.
cli-agent-twice = The --agent option was given twice. Give it once; for migrate, separate names with commas, for example --agent claude,codex.
cli-agent-one-name = The --agent option takes exactly one agent name here, not `{ $raw }`. Only migrate accepts a comma list.
cli-agent-names-invalid = The --agent option needs agent names without spaces or empty entries, such as claude or claude,codex.
cli-agent-repeated = The agent `{ $name }` is repeated in --agent. Name each agent once.
cli-scope-conflict = The --root-only and --all options conflict. Keep one visibility option and retry.
cli-depth-invalid = The discovery depth `{ $raw }` is invalid. Pass a nonnegative integer with `--discovery-depth`; 0 means unlimited.
cli-directory-unresolved = The invocation directory cannot be resolved. Run the command from an accessible directory.
cli-skill-source-missing = The --skill-source option needs a path. Supply an existing readable skill directory.
cli-value-missing = The `{ $option }` option needs a value. Add its path or setting value and run the command again.

## config

config-max-results-out-of-range = output.max_results_default is { $value }, but it must be an integer from 1 to 100. Set it to a value in that range in skill-finder.toml or skill-finder.local.toml.
config-max-results-invalid = output.max_results_default must be an integer from 1 to 100. Set it to a value in that range in skill-finder.toml or skill-finder.local.toml.
config-language-invalid = output.language must be a string. Set it to "auto" or a language code such as "en" in skill-finder.toml or skill-finder.local.toml.
config-root-not-table = The configuration root must be a TOML table. Correct skill-finder.toml or skill-finder.local.toml.
config-skills-not-table = skills must be a table. Correct that section in the selected configuration file.
config-section-not-table = { $name } must be a table. Correct that section in skill-finder.toml or skill-finder.local.toml.

## embed

embed-query-failed = The local model failed to embed the query. Check the cached model files in the models folder (the model.location setting, or models beside the executable).

## errors

errors-missing-query = The request has no "query" field. Add one, for example { "{" }"query": "code review"{ "}" }.
errors-empty-query = The search query is empty. After formatting characters, punctuation, and extra spaces are removed, nothing is left to search for. Send a query with at least one word, for example { "{" }"query": "code review"{ "}" }.
errors-no-command-query = No search query was given. Run: skill-finder search "code review", or send a JSON request on standard input.
errors-invalid-json = The request is not valid JSON ({ $detail }). Send one JSON request object or a nonempty array of search requests, for example [{ "{" }"query":"code review"{ "}" },{ "{" }"query":"write tests"{ "}" }].
errors-invalid-top-level = The request must be a JSON object or a nonempty array of search requests. Send { "{" }"query":"code review"{ "}" } or ["code review","write tests"].
errors-empty-batch = The search batch is empty. Add at least one query string or search request object to the array.
errors-invalid-batch-entry = Batch entry { $position }: expected a query string or search request object. Replace this entry with a string or an object containing query.
errors-top-n = top_n is { $value }, but it must be a whole number from 1 to 100. Send a value in that range, or leave top_n out to use the default of { $default }.
errors-unknown-tool = The tool "{ $value }" is not supported. This finder supports "skill_search". Use that value, or leave the "tool" field out.
errors-no-index = No skill index was found at { $path }. Build one first by running: skill-finder build
errors-selected-missing = The selected index file at { $path } cannot be read. Check the file path and permissions, or build it by running: skill-finder build --index-path "{ $path }"
errors-index-file = The selected index file at { $path } cannot be read or contains invalid metadata. Check the file and permissions, or rebuild it by running: skill-finder build --index-path "{ $path }"
errors-selected-database-schema = The selected database at { $path } uses application schema version { $version }, but this finder requires version { $expected }. Rebuild it by running: skill-finder build --index-path "{ $path }"
errors-capability = The finder cannot read { $path } because the required { $capability } capability is unavailable. Install a compatible skill-finder build with sqlite-vec 0.1.9, then retry. The database was not modified.
errors-vector-version = The database at { $path } requires sqlite-vec { $required }, but this finder provides { $available }. Use a skill-finder build with the stored extension version, or rebuild the database with a compatible skill-finder release.
errors-recovery = The database at { $path } is not a complete standalone snapshot and cannot be opened safely read-only. Rebuild it by running: skill-finder build --index-path "{ $path }". The finder will not recover journals or modify the database.
errors-selected-records = The selected index file at { $path } contains invalid skill records. Rebuild it by running: skill-finder build --index-path "{ $path }"
errors-identity-mismatch = The index at { $path } was built by a different skill-finder version or encoder, so it cannot be searched. Rebuild it by running: skill-finder rebuild --index-path "{ $path }"
errors-missing-model = The local embedding model "{ $model }" is not available at { $path }. Download it by running: skill-finder build
errors-unknown-agent = The agent "{ $value }" is not supported. Use one of: { $list }, or leave the "agent" field out to search global skills only.
errors-none-indexed = (none indexed)
errors-rebuild-missing-source = Skill "{ $name }" was removed from the index because its file is gone: { $path }
errors-rebuild-invalid-source = Skill "{ $name }" was removed from the index because { $path } is no longer a valid skill: { $reason }
errors-no-valid-rebuild-skills = No recorded skill is valid any more, so nothing was changed and the previous index was kept. Run: skill-finder build
errors-stats-identity-warning = warning: this index was made by a different encoder, so search cannot use it. To re-embed it, run: skill-finder rebuild --index-path "{ $path }"
errors-index-lock-busy = Another skill-finder build is already running on this index (lock file { $path }). Nothing was changed. Wait for it to finish, then run again.
errors-model-lock-busy = Another skill-finder build is downloading the model (lock file { $path }). Nothing was changed. Wait for it to finish, then run again.
errors-unsupported-lock = The file system at { $path } does not support file locks, so skill-finder cannot build here. Use --index-path to select a folder on a local disk.

## encoder

encoder-download-failed = The local model { $model } could not be downloaded to { $path }. Check network access and the models folder (the model.location setting, or models beside the executable).
encoder-cache-incomplete = Cached model { $model } is incomplete at { $path }. Move the incomplete cache aside and run skill-finder build to reacquire it.
encoder-activation-failed = Cannot activate cached model { $model } at { $path }. Check the ONNX and tokenizer files, or move the cache aside and run skill-finder build.
encoder-runtime-path-missing = The ONNX Runtime DLL path is unavailable. Set ORT_DYLIB_PATH or place onnxruntime.dll beside the executable.
encoder-runtime-load-failed = The ONNX Runtime library at { $path } could not be loaded. Set ORT_DYLIB_PATH to a compatible runtime DLL.

## help

help-opt-config = (all commands) Use this configuration file. Automatic lookup prefers skill-finder.toml beside SKILL.md, then bin/skill-finder.toml. Apply only its sibling skill-finder.local.toml. An explicit file must exist; no local overlay is loaded beside it.
help-opt-index-name = Select configured indexes by exact name. Default to all in configuration order. Use one destination for migrate. Cannot combine with --index-path.
help-opt-source = Transfer indexed skills to --index-name. Optionally filter by recorded --agent, wildcard or --regex. Preserve scope and refresh both indexes without installing a bootstrap.
help-opt-index-path = (all commands) Select the exact index file. Build can create a missing file; reads fail if it is missing or invalid.
help-opt-skills-root = (build, migrate) Build: select the source folder to scan; this does not move the selected index. Without it, use the configured root or SKILL_ROOT. Migrate: select the destination skills root; it is required when no root is configured. For build, --skills-root "A;B" --skills-root C selects A, B and C.
help-opt-summary = (build, rebuild) Print a summary of processed and reused skills and elapsed processing times. Default off.
help-opt-description = (build, rebuild) Set the index description shown by stats and search --debug. Omit to keep an existing description; --description= clears it. A new index defaults to a description of its source folder.
help-opt-discovery-depth = (build) Scan up to N folder levels (default 1). 0 means unlimited depth.
help-opt-exclude-path = (build) Exclude matching root-relative folders and their descendants. Repeat to add exclusions.
help-opt-top-n = (search) Return 1-100 results per query. Default: output.max_results_default, or 5 when unset.
help-opt-root-only = (list, search) Include root-level skills only. This is the search default.
help-opt-all = (list, search) Include root and nested skills. This is the list default. Cannot combine with --root-only.
help-opt-verbose = (list) Show skill, one-line description, root/nested type, file path and agent. Default: names only. Build and rebuild show repository-relative folders and embedding seconds, separated by a tab. Reused skills show 0.000000 s.
help-opt-regex = (list, migrate) Select names with a regular expression. Matching ignores case. In list it replaces the positional wildcard. In migrate it selects the skills to move and replaces the checklist.
help-opt-exclude = (migrate) With a wildcard or --regex, select the skills whose names do not match.
help-opt-agent = (search, list, stats, migrate) Search, list and stats: use global skills plus the skills of one agent, such as claude. The agent's skill hides a global skill of the same name. Migrate: give names separated by commas, such as claude,codex, or use --skill-source. Repeating a name is an error.
help-opt-skill-source = (migrate) Select a directory that directly contains skill folders. Repeat to select more directories. Use this instead of --agent. A leading ~/ or literal $HOME/ expands to the home directory.
help-opt-dry-run = (migrate) Print the complete plan as text and change nothing. No question is asked and every skill, or every --regex selection, is planned.
help-opt-dry-run-json-report = (migrate) A dry run that prints the plan as one JSON line for external tools. It implies --dry-run.
help-opt-persist-plan = (migrate) Save the plan to a file and carry on; with --dry-run, stop after saving. No PATH: skill-finder.plan.json here. A folder gets that name inside it; a name without an extension gets .json; .txt, .text or .md save the text report, anything else JSON.
help-opt-no-confirm = (migrate) Skip the final confirmation. The checklist and rebuild question still apply.
help-opt-force-rebuild = (migrate) Rebuild an incompatible index before moving skills. Skip the rebuild question.
help-opt-debug = (search) Add query and match diagnostics to the results. Default off.
help-opt-help = Show help without loading settings or reading input.
help-ambiguous-shortcut = The command shortcut `{ $word }` is ambiguous: { $matches }. Use a full command name, or use `skill-finder search` to search literal words.
help-options-heading = Options:
help-agent-paths-heading = Built-in agents and default user skill folders:
help-agent-paths-note = Codex also reads ~/.agents/skills. Use --agent agents for the shared folder. Configuration and environment redirects can select other folders.
help-header =
    skill-finder - find and manage indexed skills

    Usage:
      skill-finder <command> [options]
      skill-finder search <query> [options]
      skill-finder <query>
      skill-finder --help

    Quote multiword queries. Without a command, search is the default.
    With redirected input, search reads a JSON request or array.
    Commands and long options accept unique prefixes. Try b, r, se, l,
    st or m. The command shortcut s is ambiguous. Use full names in
    scripts.
    Options require an explicit command.
help-commands =
    Commands:
      build    Discover skills and create or update the index.
      rebuild  Refresh skills recorded in the selected index.
      search   Find relevant skills in an existing index.
      list     List indexed skill names, with optional filters and details.
      stats    Show the index description, skill count, build time and diagnostics.
      migrate  Move skills from selected folders, then index them.
help-build =
    Usage: skill-finder build [options]

    Create or update the selected index. Process new and changed skills and remove deleted or excluded skills.
help-rebuild =
    Usage: skill-finder rebuild [options]

    Read the source files for skills already in the selected index. Remove missing or invalid skills with a warning. Reuse saved vectors when their descriptions are effectively unchanged and the current encoder can use them. Run skill-finder build to create an index or add new skills. A failed rebuild keeps the previous index available.
help-search =
    Usage: skill-finder search <query> [<query> ...] [options]

    Find relevant skills in the selected index. Quote multiword queries; separate arguments are searched independently. Search defaults to root-level skills; --all includes nested skills. Redirected JSON supplies the search requests; command-line location and scope options still apply.
help-list =
    Usage: skill-finder list [PATTERN] [options]

    List all indexed names by default. --root-only excludes nested skills. Each heading shows the index name, description and path. Without --verbose, rows contain names only. --verbose adds tab-separated skill, one-line description, type (root/nested), file and agent columns.

    Quote a wildcard such as '[AB]*' to match whole names, or use --regex '^[AB]' for a regular expression. Both ignore case. Regex supports lookahead, lookbehind and backreferences. For example, --regex '^(?!al).*' excludes names starting with al. Use one wildcard or one regex. Empty groups retain their headings. If a matching-limit error occurs, simplify the expression.
help-migrate =
    Usage: skill-finder migrate SOURCE_OPTIONS [WILDCARD] [options]

    Select sources with --agent NAME[,NAME...] or repeat --skill-source PATH. Move unique skills and identical copies into the global root. Differing agent copies go to agent scopes. Differing copies selected from explicit folders stay in place. Install the skill-finder bootstrap in each changed source and update the index.

    Without a wildcard, --regex or a dry run, migrate shows a checklist and needs a terminal: arrow keys move, Space ticks, a ticks all, Enter confirms, Escape or q cancels. Without --no-confirm it then asks before it changes anything. Redirected input is never read. A skills root must be set with --skills-root, skills.root, SKILL_ROOT or an existing index. Use --dry-run first to preview every step.

    Links and plugin-managed skills stay in their source folders. The report lists them as skipped and names their owner when known.
help-stats =
    Usage: skill-finder stats [options]

    Show the selected index's human description, overall and per-root skill counts, build time, age, warnings and diagnostic location.
help-common =
    Value options accept --option VALUE or --option=VALUE. Unique prefixes
    are accepted; ambiguous prefixes fail. Option values remain literal.

    Locations:
      Skills: SKILL_ROOT selects one index per semicolon-separated root. A skills.root array combines all roots into one index. Default is the application folder.
      Index:          <first skills root>/skill-finder.index.sqlite
      Configuration:  skill-finder.toml beside SKILL.md, then native bin/ fallback. Only the selected sibling skill-finder.local.toml overrides it. Blank assignments restore defaults.
      Models:         models/ at the application root unless model.location is set.
      Diagnostics:    <selected index file>.state/index.log by default. Set log.path and log.name separately. An empty quoted string disables logging.

    Language:
      Search:         the built-in model is multilingual. Queries and skill descriptions can use English, Polish, German, Spanish, Japanese, Simplified Chinese or Hindi, and each side can use a different language.
      Messages:       the program speaks English. For another language, put a skill-finder.<code>.ftl file in a locales folder beside SKILL.md and set output.language to <code> in the configuration.

    Relative command-line paths use the current working directory.
    Relative index.path settings use the configuration file's directory.
    Without --index-path, index selection uses explicit configuration,
    SKILL_ROOT, adjacent configuration, then the application folder.
    For a read-only skills library, choose a writable --index-path.
help-examples-migrate =
    PowerShell examples:
      skill-finder migrate --source work --index-name archive 'rust-*' `
        --dry-run
      skill-finder migrate --agent claude,codex --dry-run
      skill-finder migrate --skill-source "~/skills" --dry-run
      skill-finder migrate --agent claude --skills-root "./skills"
      skill-finder migrate --agent codex --regex "^(rust|python)-" `
        --no-confirm
      skill-finder migrate --agent claude --dry-run-json-report
help-examples =
    PowerShell examples:
      skill-finder migrate --source work --index-name archive 'rust-*' `
        --dry-run
      skill-finder "rust integration tests"
      skill-finder build --summary
      skill-finder stats --index-name dev,work
      skill-finder rebuild --summary
      skill-finder search "python code review" --top-n 5
      skill-finder search "branching fiction" --all
      skill-finder list "[AB]*" --root-only
      skill-finder list --all --verbose
      skill-finder list --regex "^(?!al).*"
      skill-finder search --agent claude "code review"
      skill-finder migrate --agent claude,codex --dry-run
      skill-finder stats --index-path "./skills.sqlite"
      skill-finder build --skills-root "./team-skills" `
        --index-path "./team.sqlite"
      skill-finder build --description "Platform team skills"
      skill-finder search --debug "rust testing"
      '[{ "{" }"query":"code review"{ "}" },{ "{" }"query":"python"{ "}" }]' |
        skill-finder search --config ".\settings\team.toml"

    Use explicit search for a query that looks like a command:
      skill-finder search stats

## indexing-config

indexing-config-invalid-setting = The configuration contains an invalid setting or value. Check the skills settings in the selected configuration files.
indexing-config-root-unresolvable = Cannot resolve --skills-root from the invocation directory. Supply an accessible skills folder path.
indexing-config-root-relative = skills.root must be an absolute path, but { $path } is relative. Set skills.root or SKILL_ROOT to an absolute folder path.
indexing-config-root-missing = Cannot find the skills folder: { $path } does not exist or cannot be read. Set skills.root in the selected configuration file, or set the SKILL_ROOT environment variable.
indexing-config-unsafe-glob = { $setting } contains an unsafe path glob { $pattern }. Remove absolute paths and parent-directory components.
indexing-config-invalid-glob = { $setting } contains an invalid glob pattern. Correct the pattern syntax in the configuration.
indexing-config-root-not-table = The configuration root must be a TOML table. Correct skill-finder.toml or skill-finder.local.toml.
indexing-config-section-not-table = { $section } must be a table. Correct that section in skill-finder.toml or skill-finder.local.toml.
indexing-config-field-not-string = { $section }.{ $name } must be a string. Correct that setting in skill-finder.toml or skill-finder.local.toml.
indexing-config-field-not-list = { $section }.{ $name } must be an array of strings. Correct that setting in skill-finder.toml or skill-finder.local.toml.
indexing-config-depth-invalid = skills.discovery_depth must be a nonnegative integer. Set it to 0 for unlimited depth or a positive level.

## indexing-database

indexing-database-reason-inconsistent-version-count = has inconsistent schema version or skill count
indexing-database-reason-bad-vectors = contains empty, non-finite, or inconsistent vectors
indexing-database-reason-create-failed = could not be created: { $error }
indexing-database-reason-journal-mode-failed = could not set rollback journal mode: { $error }
indexing-database-reason-schema-failed = schema creation failed: { $error }
indexing-database-reason-transaction-failed = transaction failed: { $error }
indexing-database-reason-duplicate-skill-ids = contains duplicate or invalid stable skill IDs
indexing-database-reason-skill-insert-failed = skill insertion failed: { $error }
indexing-database-reason-vector-insert-failed = vector insertion failed: { $error }
indexing-database-reason-commit-failed = commit failed: { $error }
indexing-database-reason-close-failed = writer connection could not be closed: { $error }
indexing-database-reason-not-a-file = does not exist or is not a file
indexing-database-reason-sidecar = has a SQLite sidecar and is not a standalone snapshot
indexing-database-reason-not-rollback-journal = is not a standalone rollback-journal database
indexing-database-reason-open-failed = could not be opened read-only: { $error }
indexing-database-reason-read-start-failed = could not start a consistent read: { $error }
indexing-database-reason-schema-version = uses schema version { $version }, but this writer needs version { $schema_version }
indexing-database-reason-vec-unavailable = sqlite-vec is unavailable: { $error }
indexing-database-reason-vec-version = uses an incompatible sqlite-vec version
indexing-database-reason-integrity = failed SQLite structural integrity validation
indexing-database-reason-duplicate-metadata-keys = contains duplicate metadata keys
indexing-database-reason-invalid-json-metadata = has invalid JSON metadata: { $error }
indexing-database-reason-missing-metadata = is missing required metadata or has an incompatible extension identity
indexing-database-reason-description-type = contains a non-string index description
indexing-database-reason-storage-profile = uses an incompatible storage profile
indexing-database-reason-skill-id = contains a non-positive skill ID
indexing-database-reason-flags = contains non-boolean skill classification flags
indexing-database-reason-agent-name = contains an invalid agent name
indexing-database-reason-vector-data = contains invalid vector data
indexing-database-reason-name-path = contains an invalid skill name, description, or source path
indexing-database-reason-row-counts = has inconsistent skill or vector row counts
indexing-database-reason-orphan-rows = contains orphan vector rows
indexing-database-reason-build-identity = contains invalid build time or embedding identity
indexing-database-reason-skills-table = does not contain the required skills table with its nullable agent column
indexing-database-reason-vec-table = does not contain the required cosine vec0 table
indexing-database-reason-missing-table = is missing table { $name }: { $error }
indexing-database-reason-dictionary = contains an invalid metadata dictionary definition
indexing-database-reason-unsupported-key = requires an unsupported metadata key
indexing-database-reason-undocumented = has undocumented values or invalid required metadata
indexing-database-failure = SQLite index { $path } { $reason }. { $remedy }
indexing-database-build-remedy = Run skill-finder build to create a usable index.
indexing-database-index-path-remedy = { $reason } Run skill-finder build --index-path "{ $path }" to create a usable index.

## indexing-discovery

indexing-discovery-root-unreadable = Cannot read skills root { $path }. Check that it exists and is accessible.
indexing-discovery-invalid-glob = Invalid discovery glob { $pattern }. Correct the configured path pattern.
indexing-discovery-globs-uncompilable = Cannot compile discovery path patterns. Check exclude_paths and include_dirs.
indexing-discovery-dir-unreadable = Cannot read discovery directory { $path }. Check its permissions and filesystem availability.
indexing-discovery-entry-unreadable = Cannot read an entry in discovery directory { $path }. Check its permissions and filesystem availability.
indexing-discovery-skill-uninspectable = Cannot inspect skill file { $path }. Check its permissions and filesystem availability.
indexing-discovery-skill-unreadable = Cannot read skill file { $path }. Check its permissions and encoding.
indexing-discovery-validation-not-a-file = the path is not a regular file
indexing-discovery-validation-not-utf8 = the file is not valid UTF-8
indexing-discovery-validation-no-frontmatter = missing frontmatter
indexing-discovery-validation-unclosed-frontmatter = the frontmatter is not closed
indexing-discovery-validation-invalid-yaml = the frontmatter is not valid YAML
indexing-discovery-validation-missing-name = the frontmatter has no skill name
indexing-discovery-validation-missing-description = the frontmatter has no skill description
indexing-discovery-validation-name-mismatch = the skill name does not match its folder name
indexing-discovery-validation-failed = the skill file failed validation
indexing-discovery-nested-skill = nested skill
indexing-discovery-duplicate-skill = duplicate of { $winner }; losing path { $loser }
indexing-discovery-in-scope = { $message } in scope { $agent }

## indexing-embed

indexing-embed-partial-cache-failed = The incomplete local model cache at { $path } could not be removed: { $error }. Check access to the models folder.
indexing-embed-download-dir-failed = The model download directory at { $path } could not be created: { $error }. Check access to the models folder.
indexing-embed-models-folder-failed = The models folder { $path } selected by { $setting } cannot be created: { $error }. Set { $setting } to a folder that you can write to, or make this folder writable.
indexing-embed-download-move-failed = The model download could not be moved to { $path }: { $error }. Check access to the models folder.
indexing-embed-download-starting = Download starting: { $model } ({ $repository })
indexing-embed-download-completed = Download completed: { $model }; cache: { $path }
indexing-embed-failure = The local model could not embed the skill descriptions. Check the cached model files in the models folder (the model.location setting, or models beside the executable).

## indexing-index

indexing-index-failed = Failed: { $error }
indexing-index-scopes = Scopes: { $scopes }
indexing-index-scope-entry = { $scope } { $count }
indexing-index-scope-global = global
indexing-index-embedding-progress = Embedding: { $done }/{ $total } skills
indexing-index-done = Done: { $indexed } indexed, { $broken } broken, { $nested } nested, { $duplicate } duplicate
indexing-index-completion-warning = Warning: the index was published, but completion diagnostics could not be written to { $path }: { $error }. Close programs using the log, then check it again.
indexing-index-discovery-found = Discovery: { $count } skills found
indexing-index-no-valid-skills = No valid skills were found under { $root }. Possible causes: the folder is empty, every SKILL.md is invalid, or exclude_paths hides them. Inspect the validation details in { $log }. The previous index was kept.
indexing-index-embedding-failures = { $failed } of { $total } skills could not be embedded, so nothing was published and the previous index was kept. The first failure was { $path }: { $reason }. Read { $log } for every failure, then run: skill-finder build
indexing-index-wrong-vector-count = The embedding batch returned the wrong number of vectors. Check the local model files and run skill-finder build.
indexing-index-bad-vector = The encoder must return { $dimensions } finite values for each skill. Check the local model files.
indexing-index-invalid-snapshot = { $reason } Building the index from source skills.

## indexing-logging

indexing-logging-invalid-severity = Cannot write index log: severity { $severity } is invalid; use INFO, WARN, or ERROR.
indexing-logging-invalid-utf8 = Cannot read index log { $path }: it contains invalid UTF-8; inspect or replace the damaged log file.
indexing-logging-io-error = Cannot { $operation } at { $path }: { $error }; check the path and its permissions, then retry the indexer command.
indexing-logging-op-create-directory = create log directory
indexing-logging-op-open = open log
indexing-logging-op-write = write log
indexing-logging-op-inspect = inspect log
indexing-logging-op-rotate = rotate log
indexing-logging-op-read = read log
indexing-logging-op-remove-rotation = remove old log rotation
indexing-logging-debug = Debug: { $message }

## indexing-publication

indexing-publication-path-error = { $path }: { $error }. Check that the path is accessible and writable and that disk space is available, then retry the command.
indexing-publication-file-in-use = Cannot replace { $file } because another program has it open, probably skill-finder. Close that program, then run: skill-finder build. The previous index was kept.
indexing-publication-replace-failed = Cannot replace { $file }: { $error }. The previous index was kept.

## indexing-summary

indexing-summary-block =
    Summary:
      Model: { $model }
      Vector length: { $dimension }
      Attempted skills: { $attempted }
      Reused skills: { $reused }
      Indexing time per skill (batch-amortized, ms): { $timing }{ "\u000A" }
indexing-summary-not-available = n/a
indexing-summary-timing = min={ $minimum }, max={ $maximum }, average={ $average }
indexing-summary-no-skills-embedded = n/a (no skills embedded)

## listing

listing-two-filters = List accepts one wildcard pattern or --regex. Remove one filter and retry.
listing-wildcard-invalid = The list wildcard pattern is invalid. Supply a valid name pattern such as '[AB]*'.
listing-regex-invalid = The --regex pattern is invalid. Supply a supported expression such as '^[AB]'.
listing-regex-limit = The --regex pattern exceeded the supported matching limit. Simplify the expression and retry.

## main
main-move-index = Move from { $name }? [y/N]
main-overlap = Overlapping source and destination roots
main-invalid-name = Unknown or repeated index name "{ $name }".
main-one-target = Select one target with --index-name.
main-root-outside = Choose a root belonging to the destination index.
main-unset = (not set)
main-group =
    index: { $name }
    description: { $description }
    path: { $path }

main-language-unsupported = Language "{ $language }" is not available, so English is used.
main-failed = Failed: { $message }
main-warning = Warning: { $message }
main-internal-failure = The utility stopped because an internal dependency failed. Check the configuration and selected index, then retry the command.
main-executable-unknown = The utility cannot determine its executable location. Check executable access and retry the command.
main-current-folder-unreadable = The current folder cannot be read. Run the command from an accessible folder, or give a full --persist-plan path.
main-agents-not-saved = Warning: the default agent list was not saved to the configuration. { $error }
main-terminal-needed = Migrate needs a terminal to show its checklist, and redirected input is never read. Run it in a terminal, or add a wildcard or --regex PATTERN to select skills by name, or add --dry-run to preview the plan.
main-cancelled = Cancelled. Nothing was changed.
main-plan-saved = Plan saved to { $path }
main-checklist-terminal-failed = The checklist could not use the terminal: { $error }. Use --regex or --dry-run instead.
main-confirm-terminal-needed = Migrate needs a terminal to ask for confirmation. Run it in a terminal, or add --no-confirm.
main-answer-unreadable = The answer could not be read: { $error }.
main-rebuild-question = The index was made by a different encoder, so all skills must be embedded again. Rebuild it first? [Y/n]
main-rebuild-needs-answer = The index was made by a different encoder, so migrate needs your answer to rebuild it first. Run again with --force-rebuild, or run: skill-finder rebuild
main-move-question-agents = Move { $moves } skills and remove { $folders } folders from the agent folders? [y/N]
main-move-question-sources = Move { $moves } skills and remove { $folders } folders from the source folders? [y/N]
main-stdin-not-utf8 = The request on standard input cannot be read as UTF-8 text. Send one UTF-8 JSON object with a query field.
main-answer-yes = y yes

## maintenance

maintenance-using-model = using: { $model }
maintenance-inferred-root = Using inferred skills root: { $path }
maintenance-failed = Failed: { $error }
maintenance-skills-total = skills: { $total }
maintenance-scope-count = scope { $scope }: { $count }
maintenance-no-index = status: no index found at { $path }. Build one by running: skill-finder build
maintenance-warnings = warnings: { $count }
maintenance-log = log: { $path }
maintenance-description = description: { $text }
maintenance-description-unset = (not set)
maintenance-built = built: { $built }
maintenance-age = age: { $age }
maintenance-model = model: { $model }
maintenance-index-file = index file: { $name }
maintenance-index-location = index location: { $path }
maintenance-no-filename = The selected index path { $path } has no filename. Supply an index file path with --index-path or index.path in skill-finder.toml.
maintenance-cannot-resolve-location = Cannot resolve the selected index location { $path }: { $error }. Check that directory and supply a usable path with --index-path or index.path.
maintenance-age-seconds =
    { $amount ->
        [one] { $amount } second ago
       *[other] { $amount } seconds ago
    }
maintenance-age-minutes =
    { $amount ->
        [one] { $amount } minute ago
       *[other] { $amount } minutes ago
    }
maintenance-age-hours =
    { $amount ->
        [one] { $amount } hour ago
       *[other] { $amount } hours ago
    }
maintenance-age-days =
    { $amount ->
        [one] { $amount } day ago
       *[other] { $amount } days ago
    }

## migrate-checklist

migrate-checklist-only-in = only in { $agent }
migrate-checklist-identical-in = identical in { $agents }
migrate-checklist-differs-explicit = the copy in { $agent } differs from the other sources
migrate-checklist-differs-agents = { $agent }'s copy differs from the other agents

## migrate-classify

migrate-classify-link-in-root = already in the root
migrate-classify-link-elsewhere = owned elsewhere
migrate-classify-link-inside = contains a link

## migrate-execute
migrate-execute-projection = Source remove: { $removed }. Destination add: { $add }, update: { $update }, remove: { $remove }.
migrate-execute-skip = skipped
migrate-execute-scope = global
migrate-execute-rebuild-src = Source index { $name } stale. Retry publication or run build: { $error }
migrate-execute-rebuild-dest = Run build --index-name { $name }: { $error }
migrate-execute-remaining = { $file }: { $error }. Check remaining source copy.
migrate-execute-moved-folder = Moved { $file }
migrate-execute-pending = Published pending snapshot for { $file }
migrate-execute-restore = Source restored: { $file }
migrate-execute-stale = Stale source { $file }. Run build on the source index.
migrate-execute-transfer-file = Invalid source file
migrate-execute-transfer-mismatch = Pending snapshot does not match source.
migrate-execute-transfer-conflict = Conflicting pending source snapshot. Verify the source before rebuilding.
migrate-execute-transfer-check = Destination verification failed
migrate-execute-transfer-exists = Destination already exists
migrate-execute-transfer-verify = Copy verification failed
migrate-execute-transfer-changed = Transfer plan changed. Preview again.
migrate-execute-transfer-unsafe = Unsafe destination
migrate-execute-transfer-invalid = Invalid destination
migrate-execute-transfer-folder = Invalid source folder
migrate-execute-transfer-missing = Missing source index. Run build.

migrate-execute-copy-failed = copy failed: { $error }
migrate-execute-digest-mismatch = the digests do not match
migrate-execute-rename-failed = rename failed: { $error }
migrate-execute-remove-failed = the source could not be removed: { $error }
migrate-execute-rebuild-failed = The index rebuild failed. Fix the rebuild error above and run migrate again.
migrate-execute-bootstrap-missing = The bootstrap source { $path } is missing. Reinstall skill-finder and run migrate again. Nothing was changed.

## migrate-mod

migrate-mod-selector-required = Migrate needs either --agent NAME[,NAME...] or one or more --skill-source PATH options. Choose one source selection, for example: skill-finder migrate --agent claude --dry-run.

## migrate-persist

migrate-persist-missing-folder = Output folder { $path } does not exist. Create it or choose another --persist-plan location.
migrate-persist-not-writeable = Output location { $path } is not writeable. Choose another location with --persist-plan PATH.

## migrate-plan

migrate-plan-differs = differs: { $files }
migrate-plan-index-missing = No index exists at { $path }.
migrate-plan-index-no-index-or-skills = No index exists and there are no skills to index.
migrate-plan-index-different-encoder = The index was made by a different encoder.

## migrate-plan_build

migrate-plan-build-no-root = No skills root is set. Run again with --skills-root PATH, for example: skill-finder migrate --agent claude --skills-root ./skills
migrate-plan-build-exclude-needs-regex = --exclude is valid only with --regex. Add --regex PATTERN or remove --exclude.
migrate-plan-build-regex-invalid = The --regex pattern is invalid. Supply a supported expression such as '^(rust|python)-'.
migrate-plan-build-regex-limit = The --regex pattern exceeded the supported matching limit. Simplify the expression and retry.
migrate-plan-build-agent-overlap = The folder of agent { $agent } ({ $folder }) overlaps the skills root { $root }. Source and destination must be separate folders. Choose another skills root.
migrate-plan-build-bootstrap-name = the skill-finder bootstrap
migrate-plan-build-bootstrap-case = { $name } was not moved. Its name matches the skill-finder bootstrap folder, ignoring upper and lower case. To move it, rename the folder and run migrate again.
migrate-plan-build-not-selected = name not selected by --regex
migrate-plan-build-not-ticked = not ticked
migrate-plan-build-copies-differ = Selected source folders hold different copies of this skill. Select only one copy to move it.
migrate-plan-build-root-differs = the root holds a different skill of this name
migrate-plan-build-in-scope = already in the agent scope
migrate-plan-build-in-root = already in the root
migrate-plan-build-identical-kept = identical copy kept from { $keeper }
migrate-plan-build-plugin-managed = plugin-managed
migrate-plan-build-preview-failed = The index preview is not available: { $message }
migrate-plan-build-agent-missing = Agent { $agent }: the skill folder { $folder } does not exist.
migrate-plan-build-agent-missing-hint = Nothing was changed. If the skills are in another folder, run: skill-finder migrate --skill-source PATH. Migrate then moves the skills from that folder and installs the skill-finder skill there.
migrate-plan-build-agent-redirect = Agent { $agent }: home folder redirected by { $variable } and missing ({ $home }). Skipped; the default folder is not used.
migrate-plan-build-agent-unreadable = Agent { $agent }: cannot read { $folder }: { $why }. Skipped.
migrate-plan-build-agent-same-folder = Agent { $agent } uses the same folder as { $first }. The folder is processed once, under { $first }.
migrate-plan-build-agent-discovered = Agent { $agent } was found automatically. To keep it, add this line to [agents.home]: { $agent } = "{ $relative }"
migrate-plan-build-leftover-temp = A leftover temporary folder from an interrupted run will be removed: { $path }
migrate-plan-build-conflict-stays = { $name } in { $holder } stays in place: { $reason }.
migrate-plan-build-bootstrap-source-missing = The bootstrap source { $path } is missing. A real run stops with exit code 1 before any change.

## migrate-registry

migrate-registry-home-not-table = agents.home must be a table. Correct that section in the selected configuration file.
migrate-registry-home-folder = agents.home.{ $name } must be a relative folder without `..`. Correct that key in the selected configuration file.
migrate-registry-home-name = agents.home.{ $name } is not a valid agent name. Use lowercase letters, digits and hyphens.
migrate-registry-redirect-no-home = agents.redirect.{ $name } has no matching key in agents.home. Add the agent to [agents.home].
migrate-registry-redirect-not-table = agents.redirect must be a table. Correct that section in the selected configuration file.
migrate-registry-redirect-empty = agents.redirect.{ $name } must be a nonempty text value. Correct that key.
migrate-registry-no-profile = Cannot determine the user profile folder. Set USERPROFILE (or HOME) and run again.
migrate-registry-unknown-agent = Unknown agent '{ $first }'. Configured agents: { $configured }. Discovered in this run: { $found }.
migrate-registry-unknown-agent-ambiguous = Found in two places and not used: { $list }.
migrate-registry-unknown-agent-hint = Add the agent to [agents.home] in the configuration to use it.
migrate-registry-none = none
migrate-registry-read-failed = Cannot read { $path }: { $error }
migrate-registry-parse-failed = Cannot parse { $path }: { $error }
migrate-registry-write-failed = Cannot write { $path }: { $error }

## migrate-report_text

migrate-report-text-skill-count =
    { $count ->
        [one] { $count } skill
       *[other] { $count } skills
    }
migrate-report-text-move-count =
    { $count ->
        [one] { $count } move
       *[other] { $count } moves
    }
migrate-report-text-removal-count =
    { $count ->
        [one] { $count } removal
       *[other] { $count } removals
    }
migrate-report-text-stage-heading = Stage { $number } of 7 - { $title }
migrate-report-text-selection-all = all skills; no --regex
migrate-report-text-selection-regex = names matching "{ $pattern }"
migrate-report-text-selection-regex-exclude = names not matching "{ $pattern }"
migrate-report-text-selection-title = Selection ({ $selection })
migrate-report-text-move-global-title = Move to the global root ({ migrate-report-text-skill-count })
migrate-report-text-move-scope-title = Move to agent scopes ({ migrate-report-text-skill-count })
migrate-report-text-remove-title = Remove ({ migrate-report-text-skill-count })
migrate-report-text-not-moved-title = Not moved ({ migrate-report-text-skill-count })
migrate-report-text-other-title = Other changes
migrate-report-text-index-title = Index ({ $mode })
migrate-report-text-index-mode-incremental = incremental; no model download
migrate-report-text-index-mode-none = no build; nothing moves
migrate-report-text-none = none
migrate-report-text-source-counts = { $candidates } candidates, { $selected } selected, { $skipped } skipped
migrate-report-text-agent-line = { $name }  { $counts }{ $note }
migrate-report-text-skills-folder = skills { $folder }
migrate-report-text-home-redirected = home redirected by { $variable }
migrate-report-text-skipped-redirect-missing = home folder redirected by { $variable } and missing; skipped
migrate-report-text-skipped-not-usable = folder not usable; skipped (see warnings)
migrate-report-text-from = From { $folder }
migrate-report-text-to = To { $root }
migrate-report-text-scope-differs = { $name }: differs between { $agents } ({ $files })
migrate-report-text-agents-joined = { $left } and { $right }
migrate-report-text-copy-destination = { $holder } -> { $destination }
migrate-report-text-remove-intro-agent = Identical copy kept in the root; the agent copy is removed after a verified match:
migrate-report-text-remove-intro-source = Identical copy kept in the root; the source copy is removed after a verified match:
migrate-report-text-group-heading = { $title }:
migrate-report-text-group-conflict-explicit = conflict (different copies of the same name)
migrate-report-text-group-conflict-root = conflict (the root holds a different skill of this name; nothing is overwritten)
migrate-report-text-group-link = link or junction (the agent keeps advertising it until its owner removes the link)
migrate-report-text-group-plugin = plugin-managed (registration belongs to the agent and the plugin)
migrate-report-text-group-invalid = invalid
migrate-report-text-group-bootstrap = bootstrap
migrate-report-text-group-unselected = not selected
migrate-report-text-skill-reason = { $name }  ({ $reason })
migrate-report-text-link-owner = { $name } -> { $owner } ({ $reason })
migrate-report-text-link-plain = { $name } ({ $reason })
migrate-report-text-plugin-owner = { $name }  (plugin: { $owner }; keep it registered in { $keeper })
migrate-report-text-plugin-package = { $name }  (plugin package; keep it registered in { $keeper })
migrate-report-text-owning-application = its owning application
migrate-report-text-seed-config = Write the default agent list to { $destination }
migrate-report-text-create-scope-folder = Create scope folder { $destination }
migrate-report-text-create-skills-root = Create skills root { $destination }
migrate-report-text-remove-leftover = Remove leftover temporary folder { $source }
migrate-report-text-install-replaces = Install bootstrap in { $destination } (replaces a different copy; backup in { $backup })
migrate-report-text-install-new = Install bootstrap in { $destination } (new)
migrate-report-text-scope-global = global
migrate-report-text-scope-count = { $scope } { $count }
migrate-report-text-scope-counts = { " " }({ $parts })
migrate-report-text-index-add-count = Add { $count }{ $scopes }
migrate-report-text-index-update-count = Update { $count }{ $scopes }
migrate-report-text-index-remove-count = Remove { $count }{ $scopes }
migrate-report-text-index-counts = { $add }   { $update }   { $remove }
migrate-report-text-index-add-entry = Add { $name }{ $agent }
migrate-report-text-index-update-entry = Update { $name }{ $agent }
migrate-report-text-index-remove-entry = Remove { $name }{ $agent }
migrate-report-text-index-missing-yes = Index missing: yes
migrate-report-text-index-missing-no = Index missing: no
migrate-report-text-index-unusable = Index file exists but cannot be used: { $reason } The build will create a new one from all skills.
migrate-report-text-index-rebuild-first = { $encoder } A real run will ask to rebuild it first, or rebuild it at once with --force-rebuild.
migrate-report-text-index-path = Index path: { $path }
migrate-report-text-model = Model: { $model }
migrate-report-text-model-unknown = unknown
migrate-report-text-summary = Summary: { $global } to global, { $scope } to agent scopes, { $removals }, { $not_moved } not moved.
migrate-report-text-warnings-none = Warnings: none
migrate-report-text-warnings-count = Warnings: { $count }
migrate-report-text-warning-item = - { $message }
migrate-report-text-exit-code-aim = Exit code a real run aims for: { $code }
migrate-report-text-run-for-real = Run for real: { $command }
migrate-report-text-heading-dry-run = DRY RUN - nothing will be changed.
migrate-report-text-heading-plan = PLAN - nothing has been changed yet.
migrate-report-text-command = Command: { $command }
migrate-report-text-skills-root = Skills root: { $root }
migrate-report-text-index = Index: { $path }
migrate-report-text-totals = Totals: { $global } moved to global, { $scope } to agent scopes, { $removed } duplicates removed, { $not_moved } not moved.
migrate-report-text-exit-code = Exit code: { $code }
migrate-report-text-outcome-skipped = { $name }: skipped ({ $reason })
migrate-report-text-outcome = { $name }: { $outcome }
migrate-report-text-extra-outcome = { $key }: { $value }
migrate-report-text-keep-root = To keep this root for search and build, set in the configuration: skills.root = '{ $root }'
migrate-report-text-outcome-moved = moved
migrate-report-text-outcome-removed-duplicate = removed duplicate
migrate-report-text-outcome-skipped-word = skipped
migrate-report-text-outcome-failed = failed
migrate-report-text-note-create-folder = (create folder { $dest })
migrate-report-text-note-config-seed = (configuration seed)
migrate-report-text-note-skill-reason = { $skill } (reason)
migrate-report-text-note-leftover = (leftover { $source })
migrate-report-text-note-bootstrap-backup = (bootstrap backup)
migrate-report-text-note-bootstrap = (bootstrap { $dest })
migrate-report-text-note-closing-build = (closing build)
migrate-report-text-note-failed = failed: { $detail }
migrate-report-text-note-failed-exit-code = failed: exit code { $code }

## migrate-sources

migrate-sources-bootstrap = The --skill-source path { $path } selects the skill-finder bootstrap. Select the containing skills directory.
migrate-sources-administrator = The --skill-source path { $path } selects an administrator skills folder. Supply an existing readable user skill directory.
migrate-sources-invalid = Cannot use --skill-source { $path }. Supply an existing readable skill directory.
migrate-sources-overlap = The --skill-source folder { $path } overlaps { $other }. Choose separate source and destination folders.

## protocol

protocol-query-not-string = The "query" field must be a string. Send a text query, for example { "{" }"query": "code review"{ "}" }.
protocol-agent-not-string = The "agent" field must be a string. Send one agent name, for example { "{" }"query": "code review", "agent": "claude"{ "}" }, or leave the field out.
protocol-multiple-queries = The command contains multiple query arguments. Use parse_command_batch to parse independent searches, or quote a multiword query as one argument.
protocol-batch-entry-error = Batch entry { $position }: { $error }
protocol-debug-not-boolean = The "debug" field must be a boolean. Set it to true or false, or leave it out.
protocol-unknown-argument = The command argument { $argument } is not supported. Run: skill-finder search "code review" [--top-n N], or send a JSON request on standard input.
protocol-duplicate-debug = The --debug flag was provided more than once. Use it only once to enable debug output, or omit it to disable debug output.

## search

search-query-embedding-nonfinite = The query embedding contains a nonfinite value. Retry the search with a valid embedding.
search-skill-embedding-dimension = A skill embedding has a different dimension from the query. Rebuild the index with the configured embedding model.
search-skill-embedding-nonfinite = A skill embedding contains a nonfinite value. Rebuild the index with the configured embedding model.

## settings
settings-collision = Duplicate index name or path for { $name }
settings-name-invalid = Invalid index name '{ $name }'
settings-catalog-path-empty = Empty index.path
settings-catalog-missing = Missing index roots
settings-catalog-empty = Expected at least one index
settings-catalog-mix = Cannot mix [[index]] and legacy locations

settings-folder-unknown = Cannot determine the configuration folder from the binary path. Check the executable path and run the utility again.
settings-skill-root-empty = SKILL_ROOT is empty. Set it to an accessible skills folder or unset the variable.
settings-root-not-table = The configuration root must be a TOML table. Correct the selected configuration file.
settings-section-not-table = { $setting } must be in a table. Correct that section in the selected configuration file.
settings-string-required = { $setting } must be a string. Correct that setting in the selected configuration file.
settings-index-path-empty = index.path is empty. Set it to an index file path in the selected configuration file, or remove the setting to use the default.
settings-model-location-is-file = { $setting } names { $path }, which is a file. Set it to a folder path in the selected configuration file, or remove the setting to use the models folder beside the executable.
settings-cli-path-unresolved = Cannot resolve a command-line path from the invocation directory. Check the current folder and run the utility again.
settings-root-relative = skills.root must be an absolute path, but { $root } is relative. Set skills.root or SKILL_ROOT to an absolute folder path.
settings-selected-unreadable = The explicitly selected configuration file { $path } cannot be read. Check file permissions and encoding, or select another file with --config PATH.
settings-file-unreadable = The configuration file { $path } cannot be read. Check file permissions and encoding, or rename the file to start with defaults.
settings-file-invalid = The configuration file { $path } cannot be read: { $detail } at line { $line }, column { $column }. Fix that line, or rename the file to start with defaults.

settings-root-entry = { $source } entry { $entry } is empty. Supply a nonempty path or remove this entry.
settings-path-env = { $setting } references missing or empty variable { $name }. Set it or change the configured path.

settings-log-name = log.name is invalid. Supply one filename without folder separators or drive prefixes.
settings-no-skills = No valid skills were found under { $root }. Check the skill files and exclusions. The previous index was kept.
settings-embed-failed = { $failed } of { $total } skills could not be embedded, so the previous index was kept. The first failure was { $path }: { $reason }. Correct it and run skill-finder build.
settings-disabled = warnings: unavailable
    log: disabled
settings-skip-build = Warning: skill-finder was skipped during build: { $path }
settings-migrate-help = (migrate) Choose one destination, also accepted as --skills-root. Default to the first configured root. Extra paths are ignored with one warning. The closing build includes configured roots.
settings-extra-roots = Warning: migrate accepts one destination. Using { $path }. Ignored { $count } additional paths.
settings-skip-migrate = Warning: skill-finder was skipped during migration: { $path }
settings-case = The folder name matches skill-finder ignoring ASCII case.
settings-repository = Processing skills repository: { $path }
settings-root = root: { $path }
settings-unavailable = roots: unavailable (run skill-finder build)
settings-invalid-roots = The skill_roots metadata is inconsistent. Run skill-finder build to restore repository ownership.
settings-secondary = Cannot migrate to { $path } inside secondary root { $root }. Choose a different destination with --skill-root.

## Python command help and configuration transfer
python-help =
    Run: python scripts/skill-finder.py <command> [options]
    Python uses the package beside SKILL.md. The bin/ fallback is native
    only. With your approval, interactive build or rebuild can move the
    native configuration into the package root for both runtimes.
python-config = Use this configuration file. Python automatically reads skill-finder.toml and its optional sibling skill-finder.local.toml beside SKILL.md. Files in bin/ cannot be selected. Relative settings use the supplying file's folder.
python-skill-root = (migrate) --skill-root PATH and --skills-root PATH select the destination. The first path wins. Additional paths produce one warning. The closing build includes the configured roots.
python-move = Both runtimes will use the moved settings.
python-move-prompt = Move these configuration files beside SKILL.md? [y/N]
python-incomplete = Python dependency unavailable ({ $name }). From the skill-finder package run python -m pip install -r scripts/requirements.txt


python-index-name = Select configured names separated by commas, or omit for all. Migration needs one destination. Cannot combine with --index-path.
python-source = Move from one index to a named destination. Filter by recorded --agent scopes, a quoted wildcard or --regex. Use --exclude to invert the pattern.
python-transfer-options = Invalid transfer. Use --source NAME with one distinct --index-name destination and no --skill-source.
python-selection = Cannot select { $value }. Check configured names and paths and select each index once.

python-stale = Index state or folder changed at { $path }. Check source and destination copies and run skill-finder build --index-name { $name }.
python-recovered = Published the pending snapshot at { $path }. No files moved.
python-conflict = Conflict at { $path }. Keep both copies.
python-confirm = Move from { $source } to { $destination }?

python-from = Source index { $name } at { $path }
python-to = Destination index { $name } at { $path }
python-wildcard = Names matching { $pattern }
python-wildcard-exclude = Names excluding { $pattern }
