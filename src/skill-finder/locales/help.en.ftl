help-opt-config = (all commands) Use this configuration file. Without it, read skill-finder.toml and optional skill-finder.local.toml beside the executable. An explicit file must exist; no local overlay is loaded beside it.
help-opt-lang = (all commands) Show messages in this language, for example en or pl. Overrides SKILL_FINDER_LANG and output.language. Without any of them, the system language is used; an unavailable language gives English.
help-opt-index-path = (all commands) Select the exact index file. Build can create a missing file; reads fail if it is missing or invalid.
help-opt-skills-root = (build, migrate) Build: select the source folder to scan; this does not move the selected index. Without it, use the configured root or SKILL_ROOT. Migrate: select the destination skills root; it is required when no root is configured.
help-opt-summary = (build, rebuild) Print a summary of processed and reused skills and elapsed processing times. Default off.
help-opt-description = (build, rebuild) Set the index description shown by stats and search --debug. Omit to keep an existing description; --description= clears it. A new index defaults to a description of its source folder.
help-opt-discovery-depth = (build) Scan up to N folder levels (default 1). 0 means unlimited depth.
help-opt-exclude-path = (build) Exclude matching root-relative folders and their descendants. Repeat to add exclusions.
help-opt-top-n = (search) Return 1-100 results per query. Default: output.max_results_default, or 5 when unset.
help-opt-root-only = (list, search) Include root-level skills only. This is the search default.
help-opt-all = (list, search) Include root and nested skills. This is the list default. Cannot combine with --root-only.
help-opt-verbose = (list) Show skill, description, root/nested type, file path and agent. Default: names only.
help-opt-regex = (list, migrate) Select names with a regular expression. Matching ignores case. In list it replaces the positional wildcard. In migrate it selects the skills to move and replaces the checklist.
help-opt-exclude = (migrate) With --regex, select the skills whose names do not match.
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

    List all indexed names by default. --root-only excludes nested skills. Without --verbose, output contains names only. --verbose adds tab-separated skill, description, type (root/nested) and file columns.

    Quote a wildcard such as '[AB]*' to match whole names, or use --regex '^[AB]' for a regular expression. Both ignore case. Regex supports lookahead, lookbehind and backreferences. For example, --regex '^(?!al).*' excludes names starting with al. Use one wildcard or one regex. No matches produces empty output, or just the verbose header. If a matching-limit error occurs, simplify the expression.
help-migrate =
    Usage: skill-finder migrate SOURCE_OPTIONS [options]

    Select sources with --agent NAME[,NAME...] or repeat --skill-source PATH. Move unique skills and identical copies into the global root. Differing agent copies go to agent scopes. Differing copies selected from explicit folders stay in place. Install the skill-finder bootstrap in each changed source and update the index.

    Without --regex or --dry-run, migrate shows a checklist and needs a terminal: arrow keys move, Space ticks, a ticks all, Enter confirms, Escape or q cancels. Without --no-confirm it then asks before it changes anything. Redirected input is never read. A skills root must be set with --skills-root, skills.root, SKILL_ROOT or an existing index. Use --dry-run first to preview every step.

    Links and plugin-managed skills stay in their source folders. The report lists them as skipped and names their owner when known.
help-stats =
    Usage: skill-finder stats [options]

    Show the selected index's human description, skill count, build time, age, warnings and diagnostic location.
help-common =
    Value options accept --option VALUE or --option=VALUE. Unique prefixes
    are accepted; ambiguous prefixes fail. Option values remain literal.

    Locations:
      Skills:         skills.root or SKILL_ROOT; otherwise the executable directory.
      Index:          <skills root>/skill-finder.index.sqlite
      Configuration:  skill-finder.toml beside the executable, with optional skill-finder.local.toml overrides.
      Diagnostics:    <selected index file>.state/index.log

    Relative command-line paths use the current working directory.
    Relative index.path settings use the configuration file's directory.
    Without --index-path, index selection uses explicit configuration,
    SKILL_ROOT, adjacent configuration, then the executable directory.
    For a read-only skills library, choose a writable --index-path.
help-examples-migrate =
    PowerShell examples:
      skill-finder migrate --agent claude,codex --dry-run
      skill-finder migrate --skill-source "~/skills" --dry-run
      skill-finder migrate --agent claude --skills-root "./skills"
      skill-finder migrate --agent codex --regex "^(rust|python)-" `
        --no-confirm
      skill-finder migrate --agent claude --dry-run-json-report
help-examples =
    PowerShell examples:
      skill-finder "rust integration tests"
      skill-finder build --summary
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
