//! Pure plain-text command help and help-flag recognition.

const COMMANDS: [&str; 6] = ["build", "rebuild", "search", "list", "stats", "migrate"];
const HELP_WIDTH: usize = 70;
const CONFIG_OPTION: [&str; 1] = ["--config"];

/// One documented option: its help line, the commands that accept it and whether it takes a value.
struct OptionSpec {
    name: &'static str,
    usage: &'static str,
    value: bool,
    commands: &'static [&'static str],
    text: &'static str,
}

const ALL: &[&str] = &["build", "rebuild", "search", "list", "stats", "migrate"];
const INDEXING: &[&str] = &["build", "rebuild"];
const BUILD: &[&str] = &["build"];
const AGENT_COMMANDS: &[&str] = &["search", "list", "stats", "migrate"];

const OPTIONS: [OptionSpec; 23] = [
    OptionSpec {
        name: "--config",
        usage: "--config PATH",
        value: true,
        commands: ALL,
        text: "(all commands) Use this configuration file. Without it, read skill-finder.toml and optional skill-finder.local.toml beside the executable. An explicit file must exist; no local overlay is loaded beside it.",
    },
    OptionSpec {
        name: "--lang",
        usage: "--lang CODE",
        value: true,
        commands: ALL,
        text: "(all commands) Show messages in this language, for example en or pl. Overrides SKILL_FINDER_LANG and output.language. Without any of them, the system language is used; an unavailable language gives English.",
    },
    OptionSpec {
        name: "--index-path",
        usage: "--index-path PATH",
        value: true,
        commands: ALL,
        text: "(all commands) Select the exact index file. Build can create a missing file; reads fail if it is missing or invalid.",
    },
    OptionSpec {
        name: "--skills-root",
        usage: "--skills-root PATH",
        value: true,
        commands: &["build", "migrate"],
        text: "(build, migrate) Build: select the source folder to scan; this does not move the selected index. Without it, use the configured root or SKILL_ROOT. Migrate: select the destination skills root; it is required when no root is configured.",
    },
    OptionSpec {
        name: "--summary",
        usage: "--summary",
        value: false,
        commands: INDEXING,
        text: "(build, rebuild) Print a summary of processed and reused skills and elapsed processing times. Default off.",
    },
    OptionSpec {
        name: "--description",
        usage: "--description TEXT",
        value: true,
        commands: INDEXING,
        text: "(build, rebuild) Set the index description shown by stats and search --debug. Omit to keep an existing description; --description= clears it. A new index defaults to a description of its source folder.",
    },
    OptionSpec {
        name: "--discovery-depth",
        usage: "--discovery-depth N",
        value: true,
        commands: BUILD,
        text: "(build) Scan up to N folder levels (default 1). 0 means unlimited depth.",
    },
    OptionSpec {
        name: "--exclude-path",
        usage: "--exclude-path GLOB",
        value: true,
        commands: BUILD,
        text: "(build) Exclude matching root-relative folders and their descendants. Repeat to add exclusions.",
    },
    OptionSpec {
        name: "--top-n",
        usage: "--top-n N",
        value: true,
        commands: &["search"],
        text: "(search) Return 1-100 results per query. Default: output.max_results_default, or 5 when unset.",
    },
    OptionSpec {
        name: "--root-only",
        usage: "--root-only",
        value: false,
        commands: &["search", "list"],
        text: "(list, search) Include root-level skills only. This is the search default.",
    },
    OptionSpec {
        name: "--all",
        usage: "--all",
        value: false,
        commands: &["search", "list"],
        text: "(list, search) Include root and nested skills. This is the list default. Cannot combine with --root-only.",
    },
    OptionSpec {
        name: "--verbose",
        usage: "--verbose",
        value: false,
        commands: &["list"],
        text: "(list) Show skill, description, root/nested type, file path and agent. Default: names only.",
    },
    OptionSpec {
        name: "--regex",
        usage: "--regex PATTERN",
        value: true,
        commands: &["list", "migrate"],
        text: "(list, migrate) Select names with a regular expression. Matching ignores case. In list it replaces the positional wildcard. In migrate it selects the skills to move and replaces the checklist.",
    },
    OptionSpec {
        name: "--exclude",
        usage: "--exclude",
        value: false,
        commands: &["migrate"],
        text: "(migrate) With --regex, select the skills whose names do not match.",
    },
    OptionSpec {
        name: "--agent",
        usage: "--agent NAME",
        value: true,
        commands: AGENT_COMMANDS,
        text: "(search, list, stats, migrate) Search, list and stats: use global skills plus the skills of one agent, such as claude. The agent's skill hides a global skill of the same name. Migrate: give names separated by commas, such as claude,codex, or use --skill-source. Repeating a name is an error.",
    },
    OptionSpec {
        name: "--skill-source",
        usage: "--skill-source PATH",
        value: true,
        commands: &["migrate"],
        text: "(migrate) Select a directory that directly contains skill folders. Repeat to select more directories. Use this instead of --agent. A leading ~/ or literal $HOME/ expands to the home directory.",
    },
    OptionSpec {
        name: "--dry-run",
        usage: "--dry-run",
        value: false,
        commands: &["migrate"],
        text: "(migrate) Print the complete plan as text and change nothing. No question is asked and every skill, or every --regex selection, is planned.",
    },
    OptionSpec {
        name: "--dry-run-json-report",
        usage: "--dry-run-json-report",
        value: false,
        commands: &["migrate"],
        text: "(migrate) A dry run that prints the plan as one JSON line for external tools. It implies --dry-run.",
    },
    OptionSpec {
        name: "--persist-plan",
        usage: "--persist-plan [PATH]",
        value: false,
        commands: &["migrate"],
        text: "(migrate) Save the plan to a file and carry on; with --dry-run, stop after saving. No PATH: skill-finder.plan.json here. A folder gets that name inside it; a name without an extension gets .json; .txt, .text or .md save the text report, anything else JSON.",
    },
    OptionSpec {
        name: "--no-confirm",
        usage: "--no-confirm",
        value: false,
        commands: &["migrate"],
        text: "(migrate) Skip the final confirmation. The checklist and rebuild question still apply.",
    },
    OptionSpec {
        name: "--force-rebuild",
        usage: "--force-rebuild",
        value: false,
        commands: &["migrate"],
        text: "(migrate) Rebuild an incompatible index before moving skills. Skip the rebuild question.",
    },
    OptionSpec {
        name: "--debug",
        usage: "--debug",
        value: false,
        commands: &["search"],
        text: "(search) Add query and match diagnostics to the results. Default off.",
    },
    OptionSpec {
        name: "--help",
        usage: "-h, --help",
        value: false,
        commands: ALL,
        text: "Show help without loading settings or reading input.",
    },
];

/// The long option names that a command accepts, in help order.
pub fn options_for(command: &str) -> Vec<&'static str> {
    OPTIONS
        .iter()
        .filter(|option| option.name != "--help" && option.commands.contains(&command))
        .map(|option| option.name)
        .collect()
}

/// Whether the named option consumes the next argument as its value.
pub fn option_takes_value(option: &str) -> bool {
    OPTIONS.iter().any(|spec| spec.name == option && spec.value)
}

/// Detect a help flag without treating recognized option values as flags.
pub fn requested(args: &[String]) -> bool {
    let names = value_options(topic(args));
    let names = names.as_slice();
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

fn value_options(command: Option<&str>) -> Vec<&'static str> {
    match command {
        Some(command) => options_for(command),
        None => CONFIG_OPTION.to_vec(),
    }
}

/// Resolve an exact command or unique prefix, retaining literal unknown words for search.
pub fn resolve_command(word: &str) -> Result<Option<&'static str>, String> {
    if word.is_empty() {
        return Ok(None);
    }
    if let Some(exact) = exact_command(word) {
        return Ok(Some(exact));
    }
    shortcut_command(word)
}

/// The command whose full name is exactly the word.
fn exact_command(word: &str) -> Option<&'static str> {
    COMMANDS.iter().copied().find(|command| *command == word)
}

/// Resolve a command prefix; more than one match is an error that names every candidate.
fn shortcut_command(word: &str) -> Result<Option<&'static str>, String> {
    let matches = COMMANDS
        .iter()
        .copied()
        .filter(|command| command.starts_with(word))
        .collect::<Vec<_>>();
    match matches.as_slice() {
        [] => Ok(None),
        [command] => Ok(Some(*command)),
        _ => Err(format!(
            "The command shortcut `{word}` is ambiguous: {}. Use a full command name, or use `skill-finder search` to search literal words.",
            matches.join(", ")
        )),
    }
}

/// Return the canonical help topic selected by a leading command or unique shortcut.
pub fn topic(args: &[String]) -> Option<&str> {
    args.first()
        .and_then(|word| resolve_command(word).ok().flatten())
}

/// Render global or command-focused plain-text help without external access.
pub fn render(command: Option<&str>) -> String {
    // Flat dispatch: the match below only picks the help text of the command; there is no other logic.
    let mut output = String::from(HEADER);
    output.push_str(match command {
        Some("build") => BUILD_HELP,
        Some("rebuild") => REBUILD_HELP,
        Some("search") => SEARCH_HELP,
        Some("list") => LIST_HELP,
        Some("stats") => STATS_HELP,
        Some("migrate") => MIGRATE_HELP,
        _ => COMMAND_HELP,
    });
    output.push_str(&options_section(command));
    output.push_str(COMMON_HELP);
    if matches!(command, None | Some("migrate")) {
        output.push_str(&agent_paths_section());
    }
    output.push_str(match command {
        None => EXAMPLES,
        Some("migrate") => MIGRATE_EXAMPLES,
        Some(_) => "",
    });
    format_help(&output)
}

fn agent_paths_section() -> String {
    let mut section = String::from("Built-in agents and default user skill folders:\n");
    for (agent, home, _) in crate::migrate::registry::SEED {
        section.push_str(&format!("  {agent:<12}  ~/{home}/skills\n"));
    }
    section.push_str(
        "\nCodex also reads ~/.agents/skills. Use --agent agents for the shared folder. \
         Configuration and environment redirects can select other folders.\n\n",
    );
    section
}

fn options_section(command: Option<&str>) -> String {
    let mut section = String::from("Options:\n");
    for option in &OPTIONS {
        if command.is_none_or(|name| option.commands.contains(&name)) {
            section.push_str(&format!("  {}  {}\n", option.usage, option.text));
        }
    }
    section.push('\n');
    section
}

fn format_help(text: &str) -> String {
    let lines = text.lines().flat_map(format_line).collect::<Vec<_>>();
    format!("{}\n", lines.join("\n"))
}

fn format_line(line: &str) -> Vec<String> {
    if line.trim().is_empty() {
        return vec![String::new()];
    }
    if let Some((prefix, body)) = definition(line) {
        if prefix.trim_start().starts_with('-') {
            let mut lines = vec![format!("  {}", prefix.trim())];
            lines.extend(wrap_words(body, "    ", "    "));
            lines.push(String::new());
            return lines;
        }
        return wrap_words(body, prefix, &" ".repeat(prefix.len()));
    }
    let indent = &line[..line.len() - line.trim_start().len()];
    wrap_words(line.trim_start(), indent, indent)
}

fn definition(line: &str) -> Option<(&str, &str)> {
    let (_, body) = line.trim_start().split_once("  ")?;
    let body = body.trim_start();
    Some((&line[..line.len() - body.len()], body))
}

fn wrap_words(text: &str, first: &str, continuation: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = first.to_owned();
    for word in text.split_whitespace() {
        append_word(&mut lines, &mut current, word, continuation);
    }
    lines.push(current);
    lines
}

fn append_word(lines: &mut Vec<String>, current: &mut String, word: &str, indent: &str) {
    let length = current.len() + usize::from(needs_space(current)) + word.len();
    if length > HELP_WIDTH && !current.trim().is_empty() {
        lines.push(std::mem::replace(current, indent.to_owned()));
    }
    if needs_space(current) {
        current.push(' ');
    }
    current.push_str(word);
}

fn needs_space(value: &str) -> bool {
    !value.is_empty() && !value.ends_with(' ')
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
        .collect::<Vec<_>>();
    matches.sort_unstable();
    matches.dedup();
    if matches.len() == 1 {
        return matches.first().copied();
    }
    names.iter().copied().find(|name| *name == argument)
}

const HEADER: &str = r#"skill-finder - find and manage indexed skills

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

"#;

const COMMAND_HELP: &str = r#"Commands:
  build    Discover skills and create or update the index.
  rebuild  Refresh skills recorded in the selected index.
  search   Find relevant skills in an existing index.
  list     List indexed skill names, with optional filters and details.
  stats    Show the index description, skill count, build time and diagnostics.
  migrate  Move skills from selected folders, then index them.

"#;
const BUILD_HELP: &str = "Usage: skill-finder build [options]\n\nCreate or update the selected index. Process new and changed skills and remove deleted or excluded skills.\n\n";
const REBUILD_HELP: &str = "Usage: skill-finder rebuild [options]\n\nRead the source files for skills already in the selected index. Remove missing or invalid skills with a warning. Reuse saved vectors when their descriptions are effectively unchanged and the current encoder can use them. Run skill-finder build to create an index or add new skills. A failed rebuild keeps the previous index available.\n\n";
const SEARCH_HELP: &str = "Usage: skill-finder search <query> [<query> ...] [options]\n\nFind relevant skills in the selected index. Quote multiword queries; separate arguments are searched independently. Search defaults to root-level skills; --all includes nested skills. Redirected JSON supplies the search requests; command-line location and scope options still apply.\n\n";
const LIST_HELP: &str = "Usage: skill-finder list [PATTERN] [options]\n\nList all indexed names by default. --root-only excludes nested skills. Without --verbose, output contains names only. --verbose adds tab-separated skill, description, type (root/nested) and file columns.\n\nQuote a wildcard such as '[AB]*' to match whole names, or use --regex '^[AB]' for a regular expression. Both ignore case. Regex supports lookahead, lookbehind and backreferences. For example, --regex '^(?!al).*' excludes names starting with al. Use one wildcard or one regex. No matches produces empty output, or just the verbose header. If a matching-limit error occurs, simplify the expression.\n\n";
const MIGRATE_HELP: &str = "Usage: skill-finder migrate SOURCE_OPTIONS [options]

Select sources with --agent NAME[,NAME...] or repeat --skill-source PATH. Move unique skills and identical copies into the global root. Differing agent copies go to agent scopes. Differing copies selected from explicit folders stay in place. Install the skill-finder bootstrap in each changed source and update the index.

Without --regex or --dry-run, migrate shows a checklist and needs a terminal: arrow keys move, Space ticks, a ticks all, Enter confirms, Escape or q cancels. Without --no-confirm it then asks before it changes anything. Redirected input is never read. A skills root must be set with --skills-root, skills.root, SKILL_ROOT or an existing index. Use --dry-run first to preview every step.

Links and plugin-managed skills stay in their source folders. The report lists them as skipped and names their owner when known.

";
const STATS_HELP: &str = "Usage: skill-finder stats [options]\n\nShow the selected index's human description, skill count, build time, age, warnings and diagnostic location.\n\n";

const COMMON_HELP: &str = r#"Value options accept --option VALUE or --option=VALUE. Unique prefixes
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

"#;

const MIGRATE_EXAMPLES: &str = r#"PowerShell examples:
  skill-finder migrate --agent claude,codex --dry-run
  skill-finder migrate --skill-source "~/skills" --dry-run
  skill-finder migrate --agent claude --skills-root "./skills"
  skill-finder migrate --agent codex --regex "^(rust|python)-" `
    --no-confirm
  skill-finder migrate --agent claude --dry-run-json-report
"#;

const EXAMPLES: &str = r#"PowerShell examples:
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
  '[{"query":"code review"},{"query":"python"}]' |
    skill-finder search --config ".\settings\team.toml"

Use explicit search for a query that looks like a command:
  skill-finder search stats
"#;

#[cfg(test)]
mod refactor_tests {
    use super::*;

    #[test]
    fn exact_command_finds_only_a_full_command_name() {
        assert_eq!(exact_command("stats"), Some("stats"));
        assert_eq!(exact_command("stat"), None);
    }

    #[test]
    fn shortcut_command_returns_none_for_a_word_that_matches_no_command() {
        assert_eq!(shortcut_command("zz"), Ok(None));
        assert_eq!(shortcut_command("re"), Ok(Some("rebuild")));
    }
}
