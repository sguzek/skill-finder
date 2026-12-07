//! Pure plain-text command help and help-flag recognition.

use crate::i18n::{msg, t};

const COMMANDS: [&str; 6] = ["build", "rebuild", "search", "list", "stats", "migrate"];
const HELP_WIDTH: usize = 70;
const CONFIG_OPTION: [&str; 1] = ["--config"];

/// One documented option: its help line, the commands that accept it and whether it takes a value.
struct OptionSpec {
    name: &'static str,
    usage: &'static str,
    value: bool,
    commands: &'static [&'static str],
    text_id: &'static str,
}

const ALL: &[&str] = &["build", "rebuild", "search", "list", "stats", "migrate"];
const INDEXING: &[&str] = &["build", "rebuild"];
const BUILD: &[&str] = &["build"];
const AGENT_COMMANDS: &[&str] = &["search", "list", "stats", "migrate"];

const OPTIONS: [OptionSpec; 22] = [
    OptionSpec {
        name: "--config",
        usage: "--config PATH",
        value: true,
        commands: ALL,
        text_id: msg::HELP_OPT_CONFIG,
    },
    OptionSpec {
        name: "--index-path",
        usage: "--index-path PATH",
        value: true,
        commands: ALL,
        text_id: msg::HELP_OPT_INDEX_PATH,
    },
    OptionSpec {
        name: "--skills-root",
        usage: "--skills-root PATH",
        value: true,
        commands: &["build", "migrate"],
        text_id: msg::HELP_OPT_SKILLS_ROOT,
    },
    OptionSpec {
        name: "--summary",
        usage: "--summary",
        value: false,
        commands: INDEXING,
        text_id: msg::HELP_OPT_SUMMARY,
    },
    OptionSpec {
        name: "--description",
        usage: "--description TEXT",
        value: true,
        commands: INDEXING,
        text_id: msg::HELP_OPT_DESCRIPTION,
    },
    OptionSpec {
        name: "--discovery-depth",
        usage: "--discovery-depth N",
        value: true,
        commands: BUILD,
        text_id: msg::HELP_OPT_DISCOVERY_DEPTH,
    },
    OptionSpec {
        name: "--exclude-path",
        usage: "--exclude-path GLOB",
        value: true,
        commands: BUILD,
        text_id: msg::HELP_OPT_EXCLUDE_PATH,
    },
    OptionSpec {
        name: "--top-n",
        usage: "--top-n N",
        value: true,
        commands: &["search"],
        text_id: msg::HELP_OPT_TOP_N,
    },
    OptionSpec {
        name: "--root-only",
        usage: "--root-only",
        value: false,
        commands: &["search", "list"],
        text_id: msg::HELP_OPT_ROOT_ONLY,
    },
    OptionSpec {
        name: "--all",
        usage: "--all",
        value: false,
        commands: &["search", "list"],
        text_id: msg::HELP_OPT_ALL,
    },
    OptionSpec {
        name: "--verbose",
        usage: "--verbose",
        value: false,
        commands: &["list"],
        text_id: msg::HELP_OPT_VERBOSE,
    },
    OptionSpec {
        name: "--regex",
        usage: "--regex PATTERN",
        value: true,
        commands: &["list", "migrate"],
        text_id: msg::HELP_OPT_REGEX,
    },
    OptionSpec {
        name: "--exclude",
        usage: "--exclude",
        value: false,
        commands: &["migrate"],
        text_id: msg::HELP_OPT_EXCLUDE,
    },
    OptionSpec {
        name: "--agent",
        usage: "--agent NAME",
        value: true,
        commands: AGENT_COMMANDS,
        text_id: msg::HELP_OPT_AGENT,
    },
    OptionSpec {
        name: "--skill-source",
        usage: "--skill-source PATH",
        value: true,
        commands: &["migrate"],
        text_id: msg::HELP_OPT_SKILL_SOURCE,
    },
    OptionSpec {
        name: "--dry-run",
        usage: "--dry-run",
        value: false,
        commands: &["migrate"],
        text_id: msg::HELP_OPT_DRY_RUN,
    },
    OptionSpec {
        name: "--dry-run-json-report",
        usage: "--dry-run-json-report",
        value: false,
        commands: &["migrate"],
        text_id: msg::HELP_OPT_DRY_RUN_JSON_REPORT,
    },
    OptionSpec {
        name: "--persist-plan",
        usage: "--persist-plan [PATH]",
        value: false,
        commands: &["migrate"],
        text_id: msg::HELP_OPT_PERSIST_PLAN,
    },
    OptionSpec {
        name: "--no-confirm",
        usage: "--no-confirm",
        value: false,
        commands: &["migrate"],
        text_id: msg::HELP_OPT_NO_CONFIRM,
    },
    OptionSpec {
        name: "--force-rebuild",
        usage: "--force-rebuild",
        value: false,
        commands: &["migrate"],
        text_id: msg::HELP_OPT_FORCE_REBUILD,
    },
    OptionSpec {
        name: "--debug",
        usage: "--debug",
        value: false,
        commands: &["search"],
        text_id: msg::HELP_OPT_DEBUG,
    },
    OptionSpec {
        name: "--help",
        usage: "-h, --help",
        value: false,
        commands: ALL,
        text_id: msg::HELP_OPT_HELP,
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
        _ => Err(t!(
            msg::HELP_AMBIGUOUS_SHORTCUT,
            word = word,
            matches = matches.join(", ")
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
    let mut output = t!(msg::HELP_HEADER);
    output.push_str("\n\n");
    output.push_str(&t!(command_help_id(command)));
    output.push_str("\n\n");
    output.push_str(&options_section(command));
    output.push_str(&t!(msg::HELP_COMMON));
    output.push_str("\n\n");
    if matches!(command, None | Some("migrate")) {
        output.push_str(&agent_paths_section());
    }
    output.push_str(&examples_section(command));
    format_help(&output)
}

/// The identifier of the help text that opens the page of a command.
fn command_help_id(command: Option<&str>) -> &'static str {
    match command {
        Some("build") => msg::HELP_BUILD,
        Some("rebuild") => msg::HELP_REBUILD,
        Some("search") => msg::HELP_SEARCH,
        Some("list") => msg::HELP_LIST,
        Some("stats") => msg::HELP_STATS,
        Some("migrate") => msg::HELP_MIGRATE,
        _ => msg::HELP_COMMANDS,
    }
}

fn examples_section(command: Option<&str>) -> String {
    let id = match command {
        None => msg::HELP_EXAMPLES,
        Some("migrate") => msg::HELP_EXAMPLES_MIGRATE,
        Some(_) => return String::new(),
    };
    format!("{}\n", t!(id))
}

fn agent_paths_section() -> String {
    let mut section = format!("{}\n", t!(msg::HELP_AGENT_PATHS_HEADING));
    for (agent, home, _) in crate::migrate::registry::SEED {
        section.push_str(&format!("  {agent:<12}  ~/{home}/skills\n"));
    }
    section.push('\n');
    section.push_str(&t!(msg::HELP_AGENT_PATHS_NOTE));
    section.push_str("\n\n");
    section
}

fn options_section(command: Option<&str>) -> String {
    let mut section = format!("{}\n", t!(msg::HELP_OPTIONS_HEADING));
    for option in &OPTIONS {
        if command.is_none_or(|name| option.commands.contains(&name)) {
            section.push_str(&format!("  {}  {}\n", option.usage, t!(option.text_id)));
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
        return wrap_words(body, prefix, &" ".repeat(prefix.chars().count()));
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
    let length = current.chars().count() + usize::from(needs_space(current)) + word.chars().count();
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

    #[test]
    fn wrapping_counts_characters_not_bytes() {
        // 34 two-byte letters per word: two words fit in 70 columns, three do not.
        let word = "ę".repeat(34);
        let text = format!("{word} {word} {word}");
        let lines = wrap_words(&text, "", "");
        assert_eq!(lines, vec![format!("{word} {word}"), word.clone()]);
    }

    #[test]
    fn a_hanging_indent_is_as_wide_as_its_label_in_characters() {
        let label = "Źródła:  ";
        let long = format!("{label}{}", vec!["słowo"; 20].join(" "));
        let wrapped = format_line(&long);
        let width = label.chars().count();
        assert!(wrapped[1].starts_with(&" ".repeat(width)));
        assert!(!wrapped[1].starts_with(&" ".repeat(width + 1)));
    }
}
