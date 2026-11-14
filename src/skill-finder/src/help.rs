//! Pure plain-text command help and help-flag recognition.

const COMMANDS: [&str; 5] = ["build", "rebuild", "search", "stats", "list-model"];
const CONFIG_OPTION: [&str; 1] = ["--config"];
const LOCATION_OPTIONS: [&str; 6] = [
    "--config",
    "--index-path",
    "--skill-index",
    "--index",
    "--output",
    "--out",
];
const BUILD_OPTIONS: [&str; 11] = [
    "--config",
    "--index-path",
    "--skill-index",
    "--index",
    "--output",
    "--out",
    "--skill-root",
    "--skills-root",
    "--description",
    "--discovery-depth",
    "--exclude-path",
];
const SEARCH_OPTIONS: [&str; 7] = [
    "--config",
    "--index-path",
    "--skill-index",
    "--index",
    "--output",
    "--out",
    "--top-n",
];

/// Detect a help flag without treating recognized option values as flags.
pub fn requested(args: &[String]) -> bool {
    let names = value_options(topic(args));
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        if matches!(argument, "-h" | "--help") {
            return true;
        }
        if consumes_value(argument, names) && index + 1 < args.len() {
            index += 1;
        }
        index += 1;
    }
    false
}

fn value_options(command: Option<&str>) -> &'static [&'static str] {
    match command {
        Some("build" | "rebuild") => &BUILD_OPTIONS,
        Some("search") => &SEARCH_OPTIONS,
        Some("stats") => &LOCATION_OPTIONS,
        Some("list-model") => &CONFIG_OPTION,
        _ => &CONFIG_OPTION,
    }
}

/// Return a recognized command only when it is the first argument.
pub fn topic(args: &[String]) -> Option<&str> {
    args.first()
        .map(String::as_str)
        .filter(|candidate| COMMANDS.contains(candidate))
}

/// Render global or command-focused plain-text help without external access.
pub fn render(command: Option<&str>) -> String {
    let mut output = String::from(HEADER);
    match command {
        Some("build") => output.push_str(BUILD_HELP),
        Some("rebuild") => output.push_str(REBUILD_HELP),
        Some("search") => output.push_str(SEARCH_HELP),
        Some("stats") => output.push_str(STATS_HELP),
        Some("list-model") => output.push_str(LIST_MODEL_HELP),
        _ => output.push_str(COMMAND_HELP),
    }
    output.push_str(COMMON_HELP);
    if command.is_none() {
        output.push_str(EXAMPLES);
    }
    output
}

fn consumes_value(argument: &str, names: &[&'static str]) -> bool {
    !argument.contains('=') && resolve_option(argument, names).is_some_and(option_takes_value)
}

fn resolve_option(argument: &str, names: &[&'static str]) -> Option<&'static str> {
    if !argument.starts_with("--") {
        return None;
    }
    let mut matches = names
        .iter()
        .copied()
        .filter(|name| name.starts_with(argument))
        .map(canonical_option)
        .collect::<Vec<_>>();
    matches.sort_unstable();
    matches.dedup();
    if matches.len() == 1 {
        return matches.first().copied();
    }
    names.iter().copied().find(|name| *name == argument)
}

fn canonical_option(option: &str) -> &str {
    match option {
        "--skill-index" | "--index" | "--output" | "--out" => "--index-path",
        "--skills-root" => "--skill-root",
        _ => option,
    }
}

fn option_takes_value(option: &str) -> bool {
    matches!(
        option,
        "--config"
            | "--index-path"
            | "--skill-index"
            | "--index"
            | "--output"
            | "--out"
            | "--skill-root"
            | "--skills-root"
            | "--description"
            | "--discovery-depth"
            | "--exclude-path"
            | "--top-n"
    )
}

const HEADER: &str = "skill-finder - find skills with one local index\n\nUsage:\n  skill-finder <command> [options] [query ...]\n  skill-finder <query> [<query> ...]\n  skill-finder                         Read one JSON request object or array from redirected stdin\n  skill-finder --help                  Show this help\n\nCommands require their full names. Options require an explicit command. With no command or options, skill-finder uses search; provide a query or redirected JSON input.\n\n";

const COMMAND_HELP: &str = "Commands:\n  build       Incrementally create or refresh the selected index. Reuse compatible vectors for unchanged skills; index changed and new valid skills, and remove deleted or excluded records.\n  rebuild     Recompute all valid discovered skills and atomically replace the selected index. This command is the full rebuild; no force flag is needed. A failed rebuild preserves the previous usable index.\n  search      Search the selected existing index using the encoder identity stored in that index. It does not download a model or rebuild an index.\n  stats       Report selected-index counts, saved collection description, build time and age, encoder, warnings, and diagnostic location without loading a model.\n  list-model  Show completed models in the application cache without network access, downloading, model initialization, or inference.\n\n";
const BUILD_HELP: &str = "Usage: skill-finder build [options]\n\nIncrementally refresh the selected index. Unchanged compatible vectors are reused. Local indexing uses the application-owned BAAI/bge-small-en-v1.5 encoder.\n\n";
const REBUILD_HELP: &str = "Usage: skill-finder rebuild [options]\n\nRecompute every valid discovered skill and atomically replace the selected index. No --force or --rebuild flag is needed. If rebuilding fails, the previous usable index remains available.\n\n";
const SEARCH_HELP: &str = "Usage: skill-finder search <query> [<query> ...] [options]\n\nSearch each positional query independently in the selected existing index. Quote multiword queries. Redirected JSON input overrides positional queries and request flags; location selectors still apply. Search never downloads a model or rebuilds the index.\n\n";
const STATS_HELP: &str = "Usage: skill-finder stats [options]\n\nInspect the selected index, including its human description, without initializing an encoder or changing index or model files.\n\n";
const LIST_MODEL_HELP: &str = "Usage: skill-finder list-model [--config PATH]\n\nList completed models from the single application model cache. This read-only command does not access the network, acquire a model, initialize an encoder, or run inference.\n\n";

const COMMON_HELP: &str = r#"Options:
  --config PATH             (all commands) Select the explicit configuration file. Also accepts --config=PATH. Without it, skill-finder.toml and optional skill-finder.local.toml are read beside the executable. The selected file must exist and be valid TOML; its values override matching adjacent settings, while omitted values retain lower-priority settings. No local overlay is read beside the selected file.
  --index-path PATH         (build, rebuild, search, stats) Select this exact index file. Also accepts --index-path=PATH and aliases --skill-index, --index, --output, --out. A missing file may be created by build; search never falls back to another index. Without this option, resolve index.path or the root-derived default using explicit configuration, SKILL_ROOT, adjacent settings, then the executable directory. This does not move the model cache.
  --skill-root PATH         (build, rebuild) Override the configured skills root for discovery only. Also accepts the compatibility alias --skills-root. Without it, use the configured root or SKILL_ROOT. It does not select the index path or library used by search and stats.
  --summary                 (build, rebuild) Print a run summary; default off. It includes provider/model, vector length, attempted and reused skills, batch-amortized min/max/average embedding time, and API failure/retry counts when using the API provider.
  --description TEXT        (build, rebuild) Set the index's human scope note; shown by stats and search --debug. New-index default: Global repository of all skills installed at <actual indexed source root>. If omitted for an existing index, keep its description; supplied text replaces it; --description= clears it. This note does not affect embeddings or re-embedding decisions.
  --discovery-depth N       (build, rebuild) Scan up to N folder levels; nonnegative integer, default 1. 0 means unlimited.
  --exclude-path GLOB       (build, rebuild) Add a root-relative path glob to configured exclusions; repeatable. Matching folders and their descendants are excluded; exclusions override inclusions.
  --top-n N                 (search) Return N results per query; integer 1-100. Defaults to output.max_results_default, which is 5 when unset.
  --debug                   (search) Show the original query, query subword tokens and tokenization method, tokens for each result, and the index description. Default off; does not change ranking.
  -h, --help                Show help without loading configuration, initializing a provider, or reading stdin.

Local build and rebuild use BAAI/bge-small-en-v1.5 with 384 dimensions and the supported quantized export. Search uses the encoder identity stored in its selected index.

Unique prefixes of long options are accepted; ambiguous prefixes are errors. Option values are literal strings and are not expanded as options.
Relative command-line paths are resolved from the current working directory. A relative index.path in a configuration file is resolved from that file's directory.

Default locations:
  Application:   The directory containing skill-finder.exe, independent of the current working directory.
  Models:        <executable directory>/models, shared by build, rebuild, search and list-model.
  Skills root:   skills.root or SKILL_ROOT; if neither is set, the executable directory.
  Index:         <selected skills root>/skill-finder.index.sqlite, directly in that root.
  Configuration: <executable directory>/skill-finder.toml, then optional skill-finder.local.toml beside it.
  Diagnostics:   <selected index file>.state/index.log; the publication lock is in that same .state folder.
  Model lock:    <executable directory>/models/.lock, used only for model acquisition.

  Example: with skill-finder.exe in D:\tools\skill-finder and SKILL_ROOT=D:\skills:
    Models: D:\tools\skill-finder\models
    Index:  D:\skills\skill-finder.index.sqlite
  With no root setting, that example instead uses D:\tools\skill-finder\skill-finder.index.sqlite.

Location overrides and input:
  All commands use one configuration resolver. --index-path selects the exact database file without fallback and does not move models. --skill-root affects build/rebuild source discovery only; it does not move the selected index. --config selects configuration from another file.
  Without --index-path, index selection uses the first applicable explicit-config index/root, SKILL_ROOT, adjacent-config index/root, then executable-directory default. A higher-priority root supplies its default index before a lower-priority index setting.
  When the implicit default is absent, reads can use the previous skill-index.sqlite or supported legacy locations. New builds publish skill-finder.index.sqlite. Search uses the encoder identity and absolute skill paths stored in the selected index.
  The skills library can be read-only when build or rebuild writes to an explicit --index-path in a writable location.
  Configure the library used by search and stats with skills.root or SKILL_ROOT. Search reads paths stored in the index and does not need --skill-root.
  Redirected stdin is read only by search as one JSON request object or nonempty array, producing one JSON response line. Maintenance commands still run when stdin is redirected.
  Search does not acquire a model or rebuild an index automatically. list-model is read-only. Keep provider credentials in environment variables.

"#;

const EXAMPLES: &str = r#"PowerShell examples:
  skill-finder "rust integration tests"
  skill-finder build --summary
  skill-finder rebuild --summary
  skill-finder search "python code review" --top-n 5
  skill-finder search stats
  skill-finder stats --index-path "D:\indexes\skills.sqlite"
  skill-finder list-model
  skill-finder build --description "Approved skills for the platform team; use when relevant."
  skill-finder build --skill-root "D:\team-skills" --index-path "D:\indexes\team.sqlite"
  skill-finder rebuild --config ".\settings\team.toml" --summary
  skill-finder search --debug "rust testing"
  '[{"query":"code review"},{"query":"python"}]' | skill-finder search --config ".\settings\team.toml"

The command word is literal query text after search: `skill-finder search stats` searches for "stats".
"#;
