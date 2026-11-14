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
    /// List models already present in the application cache.
    ListModel,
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
    /// Search query arguments and normalized request controls.
    pub search_args: Vec<String>,
    /// Whether an exact operation command appeared in argv.
    pub explicit_command: bool,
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
            search_args: Vec::new(),
            explicit_command: false,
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
        return Err("Options need an explicit command. Run `skill-finder search` for search options, or choose build, rebuild, stats, or list-model.".into());
    }
    if !explicit_command {
        invocation.search_args = rest;
        return Ok(invocation);
    }
    parse_options(&mut invocation, &mut rest, redirected)?;
    if invocation.operation == Operation::Search && redirected {
        invocation.search_args.clear();
    }
    Ok(invocation)
}

fn select_operation(args: Vec<String>) -> Result<(Operation, bool, Vec<String>), String> {
    let Some(first) = args.first() else {
        return Ok((Operation::Search, false, Vec::new()));
    };
    let operation = match first.as_str() {
        "build" => Operation::Build,
        "rebuild" => Operation::Rebuild,
        "search" => Operation::Search,
        "stats" => Operation::Stats,
        "list-model" => Operation::ListModel,
        "status" | "validate" | "list-models"
            if args.iter().skip(1).any(|arg| arg.starts_with('-')) =>
        {
            return Err(format!(
                "The `{first}` command is not supported. Run `skill-finder --help` and use one of build, rebuild, search, stats, or list-model."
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
            return Err(format!(
                "The `{}` command does not accept positional arguments here. Run `skill-finder {} --help` for its options.",
                operation_name(invocation.operation),
                operation_name(invocation.operation)
            ));
        }
        let option = expand_option(invocation.operation, name)?;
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

fn option_parts(arg: &str) -> (&str, Option<&str>) {
    match arg.split_once('=') {
        Some((name, value)) => (name, Some(value)),
        None => (arg, None),
    }
}

fn expand_option(operation: Operation, option: &str) -> Result<String, String> {
    let accepted = accepted_options(operation);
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
        [] => Err(format!(
            "The option `{option}` is not supported by `{}`. Run `skill-finder {} --help` and remove it or use a supported option.",
            operation_name(operation),
            operation_name(operation)
        )),
        _ => Err(format!(
            "The option `{option}` is ambiguous for `{}`. Use one of these full option names: {}.",
            operation_name(operation),
            normalized.join(", ")
        )),
    }
}

fn accepted_options(operation: Operation) -> &'static [&'static str] {
    match operation {
        Operation::Build | Operation::Rebuild => &[
            "--config",
            "--index-path",
            "--skill-index",
            "--index",
            "--output",
            "--out",
            "--skill-root",
            "--skills-root",
            "--description",
            "--summary",
            "--discovery-depth",
            "--exclude-path",
        ],
        Operation::Search => &[
            "--config",
            "--index-path",
            "--skill-index",
            "--index",
            "--output",
            "--out",
            "--top-n",
            "--debug",
        ],
        Operation::Stats => &[
            "--config",
            "--index-path",
            "--skill-index",
            "--index",
            "--output",
            "--out",
        ],
        Operation::ListModel => &["--config"],
    }
}

fn canonical_option(option: &str) -> &str {
    match option {
        "--skill-index" | "--index" | "--output" | "--out" => "--index-path",
        "--skills-root" => "--skill-root",
        _ => option,
    }
}

fn option_value(option: &str) -> bool {
    matches!(
        option,
        "--config"
            | "--index-path"
            | "--skill-index"
            | "--skill-root"
            | "--skills-root"
            | "--description"
            | "--discovery-depth"
            | "--exclude-path"
            | "--top-n"
    )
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
        "--skill-root" => set_path(&mut invocation.skills_root, option, value),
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
        Operation::Stats => "stats",
        Operation::ListModel => "list-model",
    }
}
