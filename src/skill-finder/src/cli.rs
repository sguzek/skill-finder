//! Command selection and argument parsing for the combined utility.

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
    /// Output language from `--lang`.
    pub lang: Option<String>,
    /// Explicit published index file.
    pub index: Option<PathBuf>,
    /// Source skill library override.
    pub skills_root: Option<PathBuf>,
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
    /// Skip the rebuild question when the selected index uses a different encoder.
    pub force_rebuild: bool,
    /// `migrate --persist-plan [PATH]`: `None` when not requested, `Some(None)` for the default
    /// location, `Some(Some(path))` for the path exactly as typed.
    pub persist_plan: Option<Option<PathBuf>>,
}

impl Default for Invocation {
    fn default() -> Self {
        Self {
            operation: Operation::Search,
            config: None,
            lang: None,
            index: None,
            skills_root: None,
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
        }
    }
}

impl Invocation {
    /// Whether one interactive debug flag requests indented JSON.
    pub fn pretty_output(&self) -> bool {
        self.search_args
            .iter()
            .filter(|arg| *arg == "--debug")
            .count()
            == 1
    }
}

/// An argument error and the output format selected by its invocation.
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
pub fn parse(args: Vec<String>, redirected: bool) -> Result<Invocation, String> {
    parse_with_diagnostics(args, redirected).map_err(|error| error.message)
}

/// Parse argv and preserve its JSON output format when an argument is invalid.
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
    if !explicit_command {
        return parse_implicit_search(invocation, rest).map_err(ParseError::from);
    }
    parse_options(&mut invocation, &rest, redirected).map_err(|message| ParseError {
        message,
        pretty_output: invocation.pretty_output(),
    })?;
    crate::listing::validate_filter(invocation.pattern.as_deref(), invocation.regex.as_deref())?;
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
        return Err("Options need an explicit command. Run `skill-finder search` for search options, or choose build, rebuild, list, stats, migrate.".into());
    }
    invocation.search_args = rest;
    Ok(invocation)
}

fn validate_migrate(invocation: &Invocation) -> Result<(), String> {
    if invocation.operation != Operation::Migrate {
        return Ok(());
    }
    crate::migrate::validate_selectors(&invocation.agents, &invocation.skill_sources)?;
    if invocation.exclude && invocation.regex.is_none() {
        return Err("The --exclude option reverses --regex. Add --regex PATTERN, or remove --exclude, and run the command again.".into());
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
        Operation::List => set_list_pattern(invocation, arg)?,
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
        return Err("List accepts one wildcard pattern. Quote a multiword pattern and remove extra arguments.".into());
    }
    Ok(())
}

/// Explain a positional argument that the command does not accept.
fn positional_error(operation: Operation) -> String {
    format!(
        "The `{}` command does not accept positional arguments here. Run `skill-finder {} --help` for its options.",
        operation_name(operation),
        operation_name(operation)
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
        return Err(format!(
            "The `{option}` option does not take a value. Remove the value and run the command again."
        ));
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

fn set_persist_plan(invocation: &mut Invocation, value: Option<String>) -> Result<(), String> {
    let requested = Some(value.map(PathBuf::from));
    if invocation.persist_plan.is_some() && invocation.persist_plan != requested {
        return Err("The `--persist-plan` option was given twice with different locations. Keep one location and run the command again.".into());
    }
    invocation.persist_plan = requested;
    Ok(())
}

fn option_parts(arg: &str) -> (&str, Option<&str>) {
    match arg.split_once('=') {
        Some((name, value)) => (name, Some(value)),
        None => (arg, None),
    }
}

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
        _ => Err(format!(
            "The option `{option}` is ambiguous for `{}`. Use one of these full option names: {}.",
            operation_name(operation),
            normalized.join(", ")
        )),
    }
}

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
    let advice = if owners.is_empty() {
        "Remove it or use a supported option.".to_owned()
    } else {
        format!("It applies to: {}.", owners.join(", "))
    };
    format!(
        "The option `{option}` is not supported by `{command}`. {advice} Run `skill-finder {command} --help` for its options."
    )
}

fn option_value(option: &str) -> bool {
    crate::help::option_takes_value(option)
}

/// The groups of options that the applier functions handle.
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
        "--config" | "--index-path" | "--skills-root" | "--lang" => OptionGroup::Location,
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
        "--index-path" => set_path(&mut invocation.index, option, value),
        "--skills-root" => set_path(&mut invocation.skills_root, option, value),
        "--lang" => set_language(invocation, value),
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
        return Err("The --agent option was given twice. Give it once; for migrate, separate names with commas, for example --agent claude,codex.".into());
    }
    let names: Vec<String> = raw.split(',').map(str::to_owned).collect();
    if names.len() > 1 && invocation.operation != Operation::Migrate {
        return Err(format!(
            "The --agent option takes exactly one agent name here, not `{raw}`. Only migrate accepts a comma list."
        ));
    }
    check_agent_names(&names)?;
    invocation.agents = names;
    Ok(())
}

fn check_agent_names(names: &[String]) -> Result<(), String> {
    for (index, name) in names.iter().enumerate() {
        if name.is_empty() || name.contains(char::is_whitespace) {
            return Err("The --agent option needs agent names without spaces or empty entries, such as claude or claude,codex.".into());
        }
        if names[..index].iter().any(|earlier| earlier == name) {
            return Err(format!(
                "The agent `{name}` is repeated in --agent. Name each agent once."
            ));
        }
    }
    Ok(())
}

fn set_regex(invocation: &mut Invocation, value: Option<String>) -> Result<(), String> {
    if invocation.regex.is_some() && invocation.regex != value {
        return Err(
            "Only one --regex expression is accepted. Remove the conflicting filter and retry."
                .into(),
        );
    }
    invocation.regex = value;
    Ok(())
}

fn set_scope(invocation: &mut Invocation, scope: SkillScope) -> Result<(), String> {
    if invocation.scope.is_some_and(|previous| previous != scope) {
        return Err(
            "The --root-only and --all options conflict. Keep one visibility option and retry."
                .into(),
        );
    }
    invocation.scope = Some(scope);
    Ok(())
}

fn set_path(slot: &mut Option<PathBuf>, option: &str, value: Option<String>) -> Result<(), String> {
    let value = value.expect("value options are consumed");
    let path = absolute_path(Path::new(&value))?;
    if let Some(previous) = slot {
        if previous != &path {
            return Err(format!(
                "The `{option}` selection conflicts with `{}`. Keep one absolute file selection and run the command again.",
                previous.display()
            ));
        }
    } else {
        *slot = Some(path);
    }
    Ok(())
}

fn set_language(invocation: &mut Invocation, value: Option<String>) -> Result<(), String> {
    let value = value.expect("value options are consumed");
    match &invocation.lang {
        Some(previous) if previous != &value => Err(format!(
            "The `--lang` selection conflicts with `{previous}`. Keep one language and run the command again."
        )),
        _ => {
            invocation.lang = Some(value);
            Ok(())
        }
    }
}

fn set_description(invocation: &mut Invocation, value: Option<String>) -> Result<(), String> {
    let value = value.expect("value options are consumed");
    match &invocation.description {
        Some(previous) if previous != &value => Err(
            "The `--description` value conflicts with the earlier value. Keep one description and run the command again.".into(),
        ),
        _ => {
            invocation.description = Some(value);
            Ok(())
        }
    }
}

fn set_depth(invocation: &mut Invocation, value: Option<String>) -> Result<(), String> {
    let raw = value.expect("value options are consumed");
    let depth = raw.parse::<usize>().ok()
        .ok_or_else(|| format!("The discovery depth `{raw}` is invalid. Pass a nonnegative integer with `--discovery-depth`; 0 means unlimited."))?;
    invocation.discovery_depth = Some(depth);
    Ok(())
}

fn set_top_n(
    invocation: &mut Invocation,
    value: Option<String>,
    redirected: bool,
) -> Result<(), String> {
    let value = value.expect("value options are consumed");
    if !redirected {
        value.parse::<usize>().ok().filter(|count| (1..=100).contains(count))
            .ok_or_else(|| format!("The result count `{value}` is invalid. Pass a number from 1 through 100 with `--top-n`."))?;
        invocation.search_args.extend(["--top-n".into(), value]);
    }
    Ok(())
}

/// Resolve a path against the invocation directory and remove `.` and `..` segments.
fn absolute_path(path: &Path) -> Result<PathBuf, String> {
    let absolute = anchored_path(path)?;
    Ok(remove_dot_segments(&absolute))
}

/// Return the path itself when absolute, otherwise the path joined to the invocation directory.
fn anchored_path(path: &Path) -> Result<PathBuf, String> {
    if path.is_absolute() {
        return Ok(path.to_owned());
    }
    let current = std::env::current_dir().map_err(|_| {
        "The invocation directory cannot be resolved. Run the command from an accessible directory.".to_owned()
    })?;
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

fn missing_value(option: &str) -> String {
    if option == "--skill-source" {
        return "The --skill-source option needs a path. Supply an existing readable skill directory.".into();
    }
    format!(
        "The `{option}` option needs a value. Add its path or setting value and run the command again."
    )
}

fn operation_name(operation: Operation) -> &'static str {
    // Flat dispatch: one arm per command, each arm only its name. It reads as one table, so it is not split.
    match operation {
        Operation::Build => "build",
        Operation::Rebuild => "rebuild",
        Operation::Search => "search",
        Operation::List => "list",
        Operation::Stats => "stats",
        Operation::Migrate => "migrate",
    }
}
