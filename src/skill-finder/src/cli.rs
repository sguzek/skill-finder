//! Command selection and argument parsing for the combined utility.
//!
//! The program is one executable with six commands (`build`, `rebuild`, `search`, `list`,
//! `stats`, `migrate`). This module reads the raw words from the command line and turns them
//! into one `Invocation` value that says what to do. After that, no other code reads the raw
//! arguments.
//!
//! Rules that this module keeps:
//! - A command may be shortened to a unique prefix (for example `sta` for `stats`).
//! - An option may be shortened to a unique prefix, and may use `--name=value` or
//!   `--name value`.
//! - No command word at all means a search, and a search without a command word accepts no
//!   options, so a query can never be mistaken for an option.
//! - Single-value options may not be repeated, even with the same value.
//! - Paths are made absolute here, against the folder where the user ran the program.
//!
//! It only checks the shape of the arguments. Files, the index and the configuration are
//! out of its reach. Whether a path or an agent exists is checked later. The help texts and the table
//! of options belong to `help`, so the list of options is written in one place only.

use crate::i18n::{msg, t};
use std::path::{Component, Path, PathBuf};

/// An operation selected by the public command interface.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    /// Incrementally create or refresh the selected index.
    Build,
    /// Recompute and replace the selected index.
    Rebuild,
    /// Search the selected published index.
    Search,
    /// Inspect the selected index without acquiring a model.
    Stats,
    /// Enumerate the selected index without embedding.
    List,
    /// Move agent skills into the skills root (see `migrate-contract.md`).
    Migrate,
}

/// Visibility selection shared by indexed listing and search.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SkillScope {
    /// Include only records classified as root-level.
    RootOnly,
    /// Include both root-level and nested records.
    All,
}

/// Parsed command options, with file selectors resolved against the invocation directory.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Invocation {
    /// The selected operation.
    pub operation: Operation,
    /// Explicit application configuration file.
    pub config: Option<PathBuf>,
    /// Explicit published index file.
    pub index: Option<PathBuf>,
    /// Comma-separated index selectors in caller order.
    pub names: Option<String>,
    /// Origin of a transfer between configured indexes.
    pub source: Option<String>,
    /// Source skill library override.
    pub skills_root: Option<PathBuf>,
    /// Additional build roots or ignored migration destinations.
    pub extra_roots: Vec<PathBuf>,
    /// Optional literal description override for indexed skills.
    pub description: Option<String>,
    /// Maximum discovery depth for build operations.
    pub discovery_depth: Option<usize>,
    /// Repeatable excluded source patterns.
    pub exclude_paths: Vec<String>,
    /// Whether build summary output was requested.
    pub summary: bool,
    /// Explicit invocation-wide root/nested scope; defaults depend on operation.
    pub scope: Option<SkillScope>,
    /// Include description, classification and file in listing output.
    pub verbose: bool,
    /// Optional whole-name wildcard for indexed listing.
    pub pattern: Option<String>,
    /// Optional regular expression for indexed listing.
    pub regex: Option<String>,
    /// Search query arguments and normalized request controls.
    pub search_args: Vec<String>,
    /// Whether argv selected an operation by full name or unique prefix.
    pub explicit_command: bool,
    /// Agent names from `--agent`: one name for search, list and stats; a list for migrate.
    pub agents: Vec<String>,
    /// Literal explicit source directories, in argument order.
    pub skill_sources: Vec<PathBuf>,
    /// `migrate --exclude`: select the skills whose names do not match `regex`.
    pub exclude: bool,
    /// `migrate --dry-run` (also set by `--dry-run-json-report`).
    pub dry_run: bool,
    /// `migrate --dry-run-json-report`: print the dry-run plan as JSON.
    pub dry_run_json: bool,
    /// `migrate --no-confirm`: skip the final confirmation question.
    pub no_confirm: bool,
    /// Skip the rebuild question when the selected index uses a different embedding model.
    pub force_rebuild: bool,
    /// `migrate --persist-plan [PATH]`: `None` when not requested, `Some(None)` for the default
    /// location, `Some(Some(path))` for the path exactly as typed.
    pub persist_plan: Option<Option<PathBuf>>,
    /// Whether `--top-n` was given; a second occurrence is an error.
    ///
    /// The value itself is kept in `search_args`, so this flag exists only to detect a repeat.
    /// It is private because no other module needs it.
    top_n_given: bool,
}

// `Default` is written by hand because the default operation is `Search` (a command-less
// invocation is a search), and `Operation` has no natural default of its own.
impl Default for Invocation {
    fn default() -> Self {
        Self {
            operation: Operation::Search,
            config: None,
            index: None,
            names: None,
            source: None,
            skills_root: None,
            extra_roots: vec![],
            description: None,
            discovery_depth: None,
            exclude_paths: Vec::new(),
            summary: false,
            scope: None,
            verbose: false,
            pattern: None,
            regex: None,
            search_args: Vec::new(),
            explicit_command: false,
            agents: Vec::new(),
            skill_sources: Vec::new(),
            exclude: false,
            dry_run: false,
            dry_run_json: false,
            no_confirm: false,
            force_rebuild: false,
            persist_plan: None,
            top_n_given: false,
        }
    }
}

impl Invocation {
    /// Whether one interactive debug flag requests indented JSON.
    ///
    /// Exactly one `--debug` counts. A repeated flag is an error, so it must not also change the
    /// layout of that error. When stdin is redirected `--debug` is not kept in `search_args`,
    /// so a program that reads the output always gets compact JSON.
    pub fn pretty_output(&self) -> bool {
        self.search_args
            .iter()
            .filter(|arg| *arg == "--debug")
            .count()
            == 1
    }
}

/// An argument error and the output format selected by its invocation.
///
/// The error text alone is not enough. A search error is printed as JSON, and the user may
/// have asked for indented JSON, so the caller needs to know the layout even when parsing failed.
#[derive(Debug)]
pub struct ParseError {
    /// The first command-line error.
    pub message: String,
    /// Whether the command requested indented JSON.
    pub pretty_output: bool,
}

impl From<String> for ParseError {
    fn from(message: String) -> Self {
        Self {
            message,
            pretty_output: false,
        }
    }
}

/// Parse command-line arguments, preserving search input separately from startup selectors.
///
/// When stdin is redirected, positional queries and search request controls are ignored because
/// the JSON request owns them; common location selectors remain active.
///
/// `redirected` is true when standard input is not a terminal. That is the signal that a
/// program is sending a JSON request, so the command line must not also supply a query.
pub fn parse(args: Vec<String>, redirected: bool) -> Result<Invocation, String> {
    parse_with_diagnostics(args, redirected).map_err(|error| error.message)
}

/// Parse argv and preserve its JSON output format when an argument is invalid.
///
/// `parse` is the same function with the format thrown away, for callers that only want text.
pub fn parse_with_diagnostics(
    args: Vec<String>,
    redirected: bool,
) -> Result<Invocation, ParseError> {
    let (operation, explicit_command, rest) = select_operation(args)?;
    let mut invocation = Invocation {
        operation,
        explicit_command,
        ..Invocation::default()
    };
    // Without a command word every argument is a query, so options are refused. A dash-prefixed
    // word is then an error and never a silently misread query.
    if !explicit_command {
        return parse_implicit_search(invocation, rest).map_err(ParseError::from);
    }
    parse_options(&mut invocation, &rest, redirected).map_err(|message| ParseError {
        message,
        pretty_output: invocation.pretty_output(),
    })?;
    crate::listing::validate_filter(invocation.pattern.as_deref(), invocation.regex.as_deref())?;
    if invocation.index.is_some() && invocation.names.is_some() {
        return Err(t!(msg::CLI_SELECTOR_CONFLICT).into());
    }
    validate_migrate(&invocation)?;
    if invocation.operation == Operation::Search && redirected {
        invocation.search_args.clear();
    }
    Ok(invocation)
}

/// A command-less invocation is a search; options are not allowed in it.
fn parse_implicit_search(
    mut invocation: Invocation,
    rest: Vec<String>,
) -> Result<Invocation, String> {
    if rest.iter().any(|arg| arg.starts_with('-')) {
        return Err(t!(msg::CLI_IMPLICIT_SEARCH_OPTIONS));
    }
    invocation.search_args = rest;
    Ok(invocation)
}

/// Checks the rules that combine several `migrate` options, after all options are read.
///
/// These rules need the whole command line, so they cannot be checked one option at a time.
fn validate_migrate(invocation: &Invocation) -> Result<(), String> {
    if invocation.operation != Operation::Migrate {
        return Ok(());
    }
    if let Some(src) = &invocation.source {
        if !invocation.skill_sources.is_empty()
            || src.contains(',')
            || invocation
                .names
                .as_ref()
                .is_none_or(|n| n == src || n.contains(','))
        {
            return Err(t!(msg::CLI_TRANSFER_SELECTORS));
        }
    } else {
        crate::migrate::validate_selectors(&invocation.agents, &invocation.skill_sources)?;
    }
    if invocation.exclude && invocation.regex.is_none() && invocation.pattern.is_none() {
        return Err(t!(msg::CLI_EXCLUDE_NEEDS_REGEX));
    }
    Ok(())
}

/// The command names and the operation each one selects.
const COMMANDS: [(&str, Operation); 6] = [
    ("build", Operation::Build),
    ("rebuild", Operation::Rebuild),
    ("search", Operation::Search),
    ("list", Operation::List),
    ("stats", Operation::Stats),
    ("migrate", Operation::Migrate),
];

/// Splits argv into the operation, whether a command word named it, and the other words.
///
/// A first word that is not a command (and not a prefix of one) starts a search query, so
/// the whole list is kept for the search.
fn select_operation(args: Vec<String>) -> Result<(Operation, bool, Vec<String>), String> {
    let Some(first) = args.first() else {
        return Ok((Operation::Search, false, Vec::new()));
    };
    let command = crate::help::resolve_command(first)?.unwrap_or(first);
    let Some(operation) = named_operation(command) else {
        return Ok((Operation::Search, false, args));
    };
    Ok((operation, true, args[1..].to_vec()))
}

/// Find the operation for a command name.
fn named_operation(command: &str) -> Option<Operation> {
    COMMANDS
        .iter()
        .find(|(name, _)| *name == command)
        .map(|(_, operation)| *operation)
}

/// Reads every argument after the command word and records it in the invocation.
///
/// Only the first error is returned, but all words are still read. A `--debug` that comes after
/// the bad word then still decides how that first error is shown.
fn parse_options(
    invocation: &mut Invocation,
    args: &[String],
    redirected: bool,
) -> Result<(), String> {
    let mut position = 0;
    let mut first_result = Ok(());
    while position < args.len() {
        // Read subsequent option roles so debug flags after an error still determine its format.
        let result = parse_argument(invocation, args, &mut position, redirected);
        first_result = first_result.and(result);
        position += 1;
    }
    first_result
}

/// Parse the argument at `position`, advancing past any separate value it consumes.
fn parse_argument(
    invocation: &mut Invocation,
    args: &[String],
    position: &mut usize,
    redirected: bool,
) -> Result<(), String> {
    let (name, attached) = option_parts(&args[*position]);
    if !name.starts_with('-') {
        return parse_positional(invocation, &args[*position], redirected);
    }
    let option = expand_option(invocation.operation, name)?;
    if option == "--persist-plan" {
        let value = optional_value(&option, attached, args, position)?;
        set_persist_plan(invocation, value)
    } else {
        let value = read_option_value(&option, attached, args, position)?;
        apply_option(invocation, &option, value, redirected)
    }
}

/// Handle an argument that is not an option. Search keeps it as a query and list keeps one pattern.
fn parse_positional(
    invocation: &mut Invocation,
    arg: &str,
    redirected: bool,
) -> Result<(), String> {
    match invocation.operation {
        Operation::Search => push_search_query(invocation, arg, redirected),
        Operation::List | Operation::Migrate => set_list_pattern(invocation, arg)?,
        _ => return Err(positional_error(invocation.operation)),
    }
    Ok(())
}

/// Keep a search query, unless the JSON request on stdin owns the query.
fn push_search_query(invocation: &mut Invocation, query: &str, redirected: bool) {
    if !redirected {
        invocation.search_args.push(query.to_owned());
    }
}

/// Store the one wildcard pattern that list accepts; a second one is an error.
fn set_list_pattern(invocation: &mut Invocation, pattern: &str) -> Result<(), String> {
    if invocation.pattern.replace(pattern.to_owned()).is_some() {
        return Err(t!(msg::CLI_LIST_ONE_PATTERN));
    }
    Ok(())
}

/// Explain a positional argument that the command does not accept.
fn positional_error(operation: Operation) -> String {
    t!(
        msg::CLI_POSITIONAL_NOT_ACCEPTED,
        command = operation_name(operation)
    )
}

/// Read the value of an option. An option that takes no value must not have one attached.
fn read_option_value(
    option: &str,
    attached: Option<&str>,
    args: &[String],
    position: &mut usize,
) -> Result<Option<String>, String> {
    if option_value(option) {
        return read_required_value(option, attached, args, position).map(Some);
    }
    if attached.is_some() {
        return Err(t!(msg::CLI_OPTION_NO_VALUE, option = option));
    }
    Ok(None)
}

/// Read a required value: the attached value, or else the next word (which may start with a dash).
fn read_required_value(
    option: &str,
    attached: Option<&str>,
    args: &[String],
    position: &mut usize,
) -> Result<String, String> {
    match attached {
        Some(value) if may_be_empty_value(option, value) => Ok(value.to_owned()),
        Some(_) => Err(missing_value(option)),
        None => read_next_word(option, args, position),
    }
}

/// An attached value must not be empty, except for `--description`, which may be empty.
fn may_be_empty_value(option: &str, value: &str) -> bool {
    !value.is_empty() || option == "--description"
}

/// Read the word after the option, at the position the caller advances to.
fn read_next_word(option: &str, args: &[String], position: &mut usize) -> Result<String, String> {
    *position += 1;
    args.get(*position)
        .cloned()
        .ok_or_else(|| missing_value(option))
}

/// Read the value of an option whose value is optional: the attached value, or the next word
/// unless it is another option. `migrate` has no positional arguments, so this is unambiguous.
fn optional_value(
    option: &str,
    attached: Option<&str>,
    args: &[String],
    position: &mut usize,
) -> Result<Option<String>, String> {
    match attached {
        Some("") => Err(missing_value(option)),
        Some(value) => Ok(Some(value.to_owned())),
        None => match args.get(*position + 1) {
            Some(next) if !next.starts_with('-') => {
                *position += 1;
                Ok(Some(next.clone()))
            }
            _ => Ok(None),
        },
    }
}

/// Records `--persist-plan`. The path is kept as typed, because the plan writer resolves it later
/// against the same folder and may need the original text for its messages.
fn set_persist_plan(invocation: &mut Invocation, value: Option<String>) -> Result<(), String> {
    set_once(
        &mut invocation.persist_plan,
        "--persist-plan",
        value.map(PathBuf::from),
    )
}

/// Splits `--name=value` into the name and the attached value. A word with no `=` has none.
fn option_parts(arg: &str) -> (&str, Option<&str>) {
    match arg.split_once('=') {
        Some((name, value)) => (name, Some(value)),
        None => (arg, None),
    }
}

/// Turns what the user typed into the full option name for this command.
///
/// An exact name always wins, so a full option never becomes ambiguous when a longer one starts
/// with the same letters. Otherwise the text must be a prefix of exactly one option that this
/// command accepts.
fn expand_option(operation: Operation, option: &str) -> Result<String, String> {
    let accepted = accepted_options(operation);
    if let Some(exact) = exact_option(&accepted, option) {
        return Ok(exact.to_owned());
    }
    let matches = prefix_matches(&accepted, option);
    choose_option(operation, option, &matches)
}

/// Find the accepted option whose full name equals the given name.
fn exact_option(accepted: &[&'static str], option: &str) -> Option<&'static str> {
    accepted
        .iter()
        .copied()
        .find(|candidate| *candidate == option)
}

/// List the accepted options that the given name is a prefix of (a lone dash matches nothing).
fn prefix_matches<'a>(accepted: &[&'a str], option: &str) -> Vec<&'a str> {
    accepted
        .iter()
        .copied()
        .filter(|candidate| candidate.starts_with(option) && option.len() > 1)
        .collect()
}

/// Pick the single option a prefix names, or explain why there is none or too many.
fn choose_option(
    operation: Operation,
    option: &str,
    normalized: &[&str],
) -> Result<String, String> {
    match normalized {
        [one] => Ok((*one).to_owned()),
        [] => Err(unsupported_option(operation, option)),
        _ => Err(t!(
            msg::CLI_OPTION_AMBIGUOUS,
            option = option,
            command = operation_name(operation),
            names = normalized.join(", ")
        )),
    }
}

/// The options that a command accepts. The table lives in `help`, so the parser and the help
/// text can never disagree about which options exist.
fn accepted_options(operation: Operation) -> Vec<&'static str> {
    crate::help::options_for(operation_name(operation))
}

/// Explain an option the command does not accept and name the commands that do.
fn unsupported_option(operation: Operation, option: &str) -> String {
    let command = operation_name(operation);
    let owners: Vec<&str> = ["build", "rebuild", "search", "list", "stats", "migrate"]
        .into_iter()
        .filter(|name| crate::help::options_for(name).contains(&option))
        .collect();
    if owners.is_empty() {
        t!(
            msg::CLI_OPTION_UNSUPPORTED_ANYWHERE,
            option = option,
            command = command
        )
    } else {
        t!(
            msg::CLI_OPTION_UNSUPPORTED_HERE,
            option = option,
            command = command,
            owners = owners.join(", ")
        )
    }
}

/// Whether the option takes a value, as the help table says.
fn option_value(option: &str) -> bool {
    crate::help::option_takes_value(option)
}

/// The groups of options that the applier functions handle.
///
/// The groups exist only to keep each applier small and simple. They are not visible to users.
#[derive(Clone, Copy)]
enum OptionGroup {
    Location,
    Listing,
    Migrate,
    Build,
    Search,
}

/// Apply one expanded option by sending it to the applier for its group.
fn apply_option(
    invocation: &mut Invocation,
    option: &str,
    value: Option<String>,
    redirected: bool,
) -> Result<(), String> {
    match option_group(option) {
        OptionGroup::Location => apply_location_option(invocation, option, value),
        OptionGroup::Listing => apply_listing_option(invocation, option, value),
        OptionGroup::Migrate => apply_migrate_option(invocation, option, value),
        OptionGroup::Build => apply_build_option(invocation, option, value),
        OptionGroup::Search => apply_search_option(invocation, option, value, redirected),
    }
}

/// Name the group that owns an expanded option. Unknown names belong to the search group.
fn option_group(option: &str) -> OptionGroup {
    match option {
        "--config" | "--index-name" | "--source" | "--index-path" | "--skill-root"
        | "--skills-root" => OptionGroup::Location,
        "--root-only" | "--all" | "--verbose" | "--regex" => OptionGroup::Listing,
        "--agent"
        | "--skill-source"
        | "--exclude"
        | "--dry-run"
        | "--dry-run-json-report"
        | "--no-confirm"
        | "--force-rebuild" => OptionGroup::Migrate,
        "--description" | "--summary" | "--discovery-depth" | "--exclude-path" => {
            OptionGroup::Build
        }
        _ => OptionGroup::Search,
    }
}

/// Apply a file selector option: the config file, the index file or the skills root.
fn apply_location_option(
    invocation: &mut Invocation,
    option: &str,
    value: Option<String>,
) -> Result<(), String> {
    match option {
        "--config" => set_path(&mut invocation.config, option, value),
        "--index-name" => set_once(&mut invocation.names, option, value.unwrap()),
        "--source" => set_once(&mut invocation.source, option, value.unwrap()),
        "--index-path" => set_path(&mut invocation.index, option, value),
        "--skills-root" | "--skill-root" => {
            add_roots(invocation, option, value.expect("root option"))
        }
        _ => unreachable!("expanded options are exhaustive"),
    }
}

/// Apply a listing option: visibility, verbose output and the regular expression filter.
fn apply_listing_option(
    invocation: &mut Invocation,
    option: &str,
    value: Option<String>,
) -> Result<(), String> {
    match option {
        "--root-only" => set_scope(invocation, SkillScope::RootOnly),
        "--all" => set_scope(invocation, SkillScope::All),
        "--verbose" => {
            invocation.verbose = true;
            Ok(())
        }
        "--regex" => set_regex(invocation, value),
        _ => unreachable!("expanded options are exhaustive"),
    }
}

/// Apply a migrate option: the agent list and the migrate flags.
fn apply_migrate_option(
    invocation: &mut Invocation,
    option: &str,
    value: Option<String>,
) -> Result<(), String> {
    match option {
        "--agent" => set_agents(invocation, value),
        "--skill-source" => {
            invocation
                .skill_sources
                .push(PathBuf::from(value.expect("value options are consumed")));
            Ok(())
        }
        "--exclude"
        | "--dry-run"
        | "--dry-run-json-report"
        | "--no-confirm"
        | "--force-rebuild" => {
            set_migrate_flag(invocation, option);
            Ok(())
        }
        _ => unreachable!("expanded options are exhaustive"),
    }
}

/// Apply a build option: description, summary, discovery depth and excluded paths.
fn apply_build_option(
    invocation: &mut Invocation,
    option: &str,
    value: Option<String>,
) -> Result<(), String> {
    match option {
        "--description" => set_description(invocation, value),
        "--summary" => {
            invocation.summary = true;
            Ok(())
        }
        "--discovery-depth" => set_depth(invocation, value),
        "--exclude-path" => {
            invocation
                .exclude_paths
                .push(value.expect("value options are consumed"));
            Ok(())
        }
        _ => unreachable!("expanded options are exhaustive"),
    }
}

/// Apply a search option: the result count and the debug flag.
fn apply_search_option(
    invocation: &mut Invocation,
    option: &str,
    value: Option<String>,
    redirected: bool,
) -> Result<(), String> {
    match option {
        "--top-n" => set_top_n(invocation, value, redirected),
        "--debug" => {
            if !redirected {
                invocation.search_args.push("--debug".into());
            }
            Ok(())
        }
        _ => unreachable!("expanded options are exhaustive"),
    }
}

/// Sets the on/off flag for a `migrate` option.
///
/// The last arm is `--dry-run-json-report`. It implies `--dry-run`, so a report can never
/// change files.
fn set_migrate_flag(invocation: &mut Invocation, option: &str) {
    match option {
        "--exclude" => invocation.exclude = true,
        "--no-confirm" => invocation.no_confirm = true,
        "--force-rebuild" => invocation.force_rebuild = true,
        "--dry-run" => invocation.dry_run = true,
        _ => {
            invocation.dry_run = true;
            invocation.dry_run_json = true;
        }
    }
}

/// Read `--agent`: one name for search, list and stats, a comma list for migrate.
fn set_agents(invocation: &mut Invocation, value: Option<String>) -> Result<(), String> {
    let raw = value.expect("value options are consumed");
    if !invocation.agents.is_empty() {
        return Err(t!(msg::CLI_AGENT_TWICE));
    }
    let names: Vec<String> = raw.split(',').map(str::to_owned).collect();
    if names.len() > 1 && invocation.operation != Operation::Migrate {
        return Err(t!(msg::CLI_AGENT_ONE_NAME, raw = raw));
    }
    check_agent_names(&names)?;
    invocation.agents = names;
    Ok(())
}

/// Checks the shape of agent names: not empty, no spaces, no repeats.
///
/// Whether the agent is known is checked later. That needs the registry or the index.
fn check_agent_names(names: &[String]) -> Result<(), String> {
    for (index, name) in names.iter().enumerate() {
        if name.is_empty() || name.contains(char::is_whitespace) {
            return Err(t!(msg::CLI_AGENT_NAMES_INVALID));
        }
        if names[..index].iter().any(|earlier| earlier == name) {
            return Err(t!(msg::CLI_AGENT_REPEATED, name = name.as_str()));
        }
    }
    Ok(())
}

/// Records `--regex`. The pattern is only checked later, by `listing::validate_filter`.
fn set_regex(invocation: &mut Invocation, value: Option<String>) -> Result<(), String> {
    let value = value.expect("value options are consumed");
    set_once(&mut invocation.regex, "--regex", value)
}

/// Records `--root-only` or `--all`. The two cannot be mixed, but repeating one is harmless.
fn set_scope(invocation: &mut Invocation, scope: SkillScope) -> Result<(), String> {
    if invocation.scope.is_some_and(|previous| previous != scope) {
        return Err(t!(msg::CLI_SCOPE_CONFLICT));
    }
    invocation.scope = Some(scope);
    Ok(())
}

/// Stores a path option as an absolute path, so later code does not depend on the folder in
/// which the program was started.
fn set_path(slot: &mut Option<PathBuf>, option: &str, value: Option<String>) -> Result<(), String> {
    let value = value.expect("value options are consumed");
    set_once(slot, option, absolute_path(Path::new(&value))?)
}

/// Stores the value of a single-value option. A second occurrence is an error, even with the
/// same value, so every such option follows one rule and a typing slip is never hidden.
fn set_once<T>(slot: &mut Option<T>, option: &str, value: T) -> Result<(), String> {
    if slot.is_some() {
        return Err(t!(msg::CLI_OPTION_REPEATED, option = option));
    }
    *slot = Some(value);
    Ok(())
}

/// Records `--description`, the literal text that replaces each skill description.
fn set_description(invocation: &mut Invocation, value: Option<String>) -> Result<(), String> {
    let value = value.expect("value options are consumed");
    set_once(&mut invocation.description, "--description", value)
}

/// Records `--discovery-depth`, which must be a whole number of zero or more.
fn set_depth(invocation: &mut Invocation, value: Option<String>) -> Result<(), String> {
    let raw = value.expect("value options are consumed");
    let depth = raw
        .parse::<usize>()
        .ok()
        .ok_or_else(|| t!(msg::CLI_DEPTH_INVALID, raw = raw.as_str()))?;
    set_once(&mut invocation.discovery_depth, "--discovery-depth", depth)
}

/// Records `--top-n` for a search. The value is passed on as text to the request parser, which
/// owns the rule for the allowed range. A second `--top-n` is an error.
fn set_top_n(
    invocation: &mut Invocation,
    value: Option<String>,
    redirected: bool,
) -> Result<(), String> {
    let value = value.expect("value options are consumed");
    if std::mem::replace(&mut invocation.top_n_given, true) {
        return Err(t!(msg::CLI_OPTION_REPEATED, option = "--top-n"));
    }
    if !redirected {
        invocation.search_args.extend(["--top-n".into(), value]);
    }
    Ok(())
}

/// Resolve a path against the invocation directory and remove `.` and `..` segments.
///
/// This is done in text, without asking the file system. The file may not exist yet, for
/// example a new index path, so the path cannot be looked up on disk.
fn absolute_path(path: &Path) -> Result<PathBuf, String> {
    let absolute = anchored_path(path)?;
    Ok(remove_dot_segments(&absolute))
}

/// Return the path itself when absolute, otherwise the path joined to the invocation directory.
fn anchored_path(path: &Path) -> Result<PathBuf, String> {
    if path.is_absolute() {
        return Ok(path.to_owned());
    }
    let current = std::env::current_dir().map_err(|_| t!(msg::CLI_DIRECTORY_UNRESOLVED))?;
    Ok(current.join(path))
}

/// Rebuild a path without `.` segments, and with each `..` removing the segment before it.
fn remove_dot_segments(absolute: &Path) -> PathBuf {
    let mut clean = PathBuf::new();
    for part in absolute.components() {
        push_component(&mut clean, part);
    }
    clean
}

/// Add one path component to a cleaned path, applying the `.` and `..` rules.
fn push_component(clean: &mut PathBuf, part: Component<'_>) {
    match part {
        Component::CurDir => {}
        Component::ParentDir => {
            clean.pop();
        }
        other => clean.push(other.as_os_str()),
    }
}

/// The error for an option that needs a value and got none.
fn missing_value(option: &str) -> String {
    if option == "--skill-source" {
        return t!(msg::CLI_SKILL_SOURCE_MISSING);
    }
    t!(msg::CLI_VALUE_MISSING, option = option)
}

/// The command word for an operation, the reverse of `COMMANDS`.
fn operation_name(operation: Operation) -> &'static str {
    // Flat dispatch: one arm per command, each arm only its name. It reads as one table, so it
    // is not split.
    match operation {
        Operation::Build => "build",
        Operation::Rebuild => "rebuild",
        Operation::Search => "search",
        Operation::List => "list",
        Operation::Stats => "stats",
        Operation::Migrate => "migrate",
    }
}

fn add_roots(invocation: &mut Invocation, option: &str, value: String) -> Result<(), String> {
    for raw in value.split(';') {
        if invocation.operation == Operation::Migrate && invocation.skills_root.is_some() {
            invocation.extra_roots.push(raw.into());
            continue;
        }
        let path = crate::settings::split_roots(raw, option)?.remove(0);
        if invocation.skills_root.is_some() {
            invocation.extra_roots.push(path);
        } else {
            invocation.skills_root = Some(path);
        }
    }
    Ok(())
}
#[cfg(test)]
mod named_cli {
    /// All explicit commands expose the same selector.
    #[test]
    fn named_options() {
        for command in ["search", "list", "stats", "build", "rebuild", "migrate"] {
            let mut args = vec![command.to_owned(), "--index-name=work".to_owned()];
            if command == "migrate" {
                args.extend(["--source=personal".into(), "test*".into()])
            }
            super::parse(args, false).unwrap();
            assert!(crate::help::render(Some(command)).contains("--index-name"));
        }
    }
}
