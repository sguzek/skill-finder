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
    /// `migrate --exclude`: select the skills whose names do not match `regex`.
    pub exclude: bool,
    /// `migrate --dry-run` (also set by `--dry-run-json-report`).
    pub dry_run: bool,
    /// `migrate --dry-run-json-report`: print the dry-run plan as JSON.
    pub dry_run_json: bool,
    /// `migrate --no-confirm`: skip the final confirmation question.
    pub no_confirm: bool,
    /// `migrate --persist-plan [PATH]`: `None` when not requested, `Some(None)` for the default
    /// location, `Some(Some(path))` for the path exactly as typed.
    pub persist_plan: Option<Option<PathBuf>>,
}

impl Default for Invocation {
    fn default() -> Self {
        Self {
            operation: Operation::Search,
            config: None,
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
            exclude: false,
            dry_run: false,
            dry_run_json: false,
            no_confirm: false,
            persist_plan: None,
        }
    }
}

/// Parse command-line arguments, preserving search input separately from startup selectors.
///
/// When stdin is redirected, positional queries and search request controls are ignored because
/// the JSON request owns them; common location selectors remain active.
pub fn parse(args: Vec<String>, redirected: bool) -> Result<Invocation, String> {
    let (operation, explicit_command, mut rest) = select_operation(args)?;
    let mut invocation = Invocation {
        operation,
        explicit_command,
        ..Invocation::default()
    };
    if !explicit_command && rest.iter().any(|arg| arg.starts_with('-')) {
        return Err("Options need an explicit command. Run `skill-finder search` for search options, or choose build, rebuild, list, stats, migrate.".into());
    }
    if !explicit_command {
        invocation.search_args = rest;
        return Ok(invocation);
    }
    parse_options(&mut invocation, &mut rest, redirected)?;
    crate::listing::validate_filter(invocation.pattern.as_deref(), invocation.regex.as_deref())?;
    validate_migrate(&invocation)?;
    if invocation.operation == Operation::Search && redirected {
        invocation.search_args.clear();
    }
    Ok(invocation)
}

fn validate_migrate(invocation: &Invocation) -> Result<(), String> {
    if invocation.operation != Operation::Migrate {
        return Ok(());
    }
    if invocation.agents.is_empty() {
        return Err("Migrate needs --agent NAME[,NAME...]. Name one or more agents, for example: skill-finder migrate --agent claude --dry-run.".into());
    }
    if invocation.exclude && invocation.regex.is_none() {
        return Err("The --exclude option reverses --regex. Add --regex PATTERN, or remove --exclude, and run the command again.".into());
    }
    Ok(())
}

fn select_operation(args: Vec<String>) -> Result<(Operation, bool, Vec<String>), String> {
    let Some(first) = args.first() else {
        return Ok((Operation::Search, false, Vec::new()));
    };
    let command = crate::help::resolve_command(first)?.unwrap_or(first);
    let operation = match command {
        "build" => Operation::Build,
        "rebuild" => Operation::Rebuild,
        "search" => Operation::Search,
        "list" => Operation::List,
        "stats" => Operation::Stats,
        "migrate" => Operation::Migrate,
        "status" | "validate" | "list-models"
            if args.iter().skip(1).any(|arg| arg.starts_with('-')) =>
        {
            return Err(format!(
                "The `{first}` command is not supported. Run `skill-finder --help` and use one of build, rebuild, search, list, stats, migrate."
            ));
        }
        _ => return Ok((Operation::Search, false, args)),
    };
    Ok((operation, true, args[1..].to_vec()))
}

fn parse_options(
    invocation: &mut Invocation,
    args: &mut [String],
    redirected: bool,
) -> Result<(), String> {
    let mut position = 0;
    while position < args.len() {
        let (name, attached) = option_parts(&args[position]);
        if !name.starts_with('-') {
            if invocation.operation == Operation::Search {
                if !redirected {
                    invocation.search_args.push(args[position].clone());
                }
                position += 1;
                continue;
            }
            if invocation.operation == Operation::List {
                if invocation.pattern.replace(args[position].clone()).is_some() {
                    return Err("List accepts one wildcard pattern. Quote a multiword pattern and remove extra arguments.".into());
                }
                position += 1;
                continue;
            }
            return Err(format!(
                "The `{}` command does not accept positional arguments here. Run `skill-finder {} --help` for its options.",
                operation_name(invocation.operation),
                operation_name(invocation.operation)
            ));
        }
        let option = expand_option(invocation.operation, name)?;
        if option == "--persist-plan" {
            let value = optional_value(&option, attached, args, &mut position)?;
            set_persist_plan(invocation, value)?;
            position += 1;
            continue;
        }
        let consumes = option_value(&option);
        let value = if consumes {
            let value = match attached {
                Some(value) if !value.is_empty() || option == "--description" => value.to_owned(),
                Some(_) => return Err(missing_value(&option)),
                None => {
                    position += 1;
                    match args.get(position) {
                        Some(value) => value.clone(),
                        None => return Err(missing_value(&option)),
                    }
                }
            };
            Some(value)
        } else {
            if attached.is_some() {
                return Err(format!(
                    "The `{option}` option does not take a value. Remove the value and run the command again."
                ));
            }
            None
        };
        apply_option(invocation, &option, value, redirected)?;
        position += 1;
    }
    Ok(())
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
    if crate::help::retired_option(option) {
        return Err(format!(
            "The option `{option}` is not supported. Use --index-path for an index file or --skills-root for build/rebuild sources."
        ));
    }
    let accepted = accepted_options(operation);
    if let Some(exact) = accepted.iter().find(|candidate| **candidate == option) {
        return Ok((*exact).to_owned());
    }
    let matches: Vec<&str> = accepted
        .iter()
        .filter(|candidate| candidate.starts_with(option) && option.len() > 1)
        .copied()
        .collect();
    let normalized: Vec<&str> = matches
        .iter()
        .map(|candidate| canonical_option(candidate))
        .fold(Vec::new(), |mut values, candidate| {
            if !values.contains(&candidate) {
                values.push(candidate);
            }
            values
        });
    match normalized.as_slice() {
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

fn canonical_option(option: &str) -> &str {
    option
}

fn option_value(option: &str) -> bool {
    crate::help::option_takes_value(option)
}

fn apply_option(
    invocation: &mut Invocation,
    option: &str,
    value: Option<String>,
    redirected: bool,
) -> Result<(), String> {
    match option {
        "--config" => set_path(&mut invocation.config, option, value),
        "--index-path" => set_path(&mut invocation.index, option, value),
        "--skills-root" => set_path(&mut invocation.skills_root, option, value),
        "--description" => set_description(invocation, value),
        "--root-only" => set_scope(invocation, SkillScope::RootOnly),
        "--all" => set_scope(invocation, SkillScope::All),
        "--verbose" => {
            invocation.verbose = true;
            Ok(())
        }
        "--regex" => set_regex(invocation, value),
        "--agent" => set_agents(invocation, value),
        "--exclude" | "--dry-run" | "--dry-run-json-report" | "--no-confirm" => {
            set_migrate_flag(invocation, option);
            Ok(())
        }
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

fn absolute_path(path: &Path) -> Result<PathBuf, String> {
    let absolute = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()
            .map_err(|_| "The invocation directory cannot be resolved. Run the command from an accessible directory.".to_owned())?
            .join(path)
    };
    let mut clean = PathBuf::new();
    for part in absolute.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                clean.pop();
            }
            other => clean.push(other.as_os_str()),
        }
    }
    Ok(clean)
}

fn missing_value(option: &str) -> String {
    format!(
        "The `{option}` option needs a value. Add its path or setting value and run the command again."
    )
}

fn operation_name(operation: Operation) -> &'static str {
    match operation {
        Operation::Build => "build",
        Operation::Rebuild => "rebuild",
        Operation::Search => "search",
        Operation::List => "list",
        Operation::Stats => "stats",
        Operation::Migrate => "migrate",
    }
}
