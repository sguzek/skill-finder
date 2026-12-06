//! One executable for index maintenance, read-only search and standalone help.
#![cfg_attr(not(test), warn(clippy::cognitive_complexity))]

mod checklist;

use skill_finder::{
    app::{self, Input, Outcome},
    cli::{self, Invocation, Operation, SkillScope},
    config::{self, Config},
    help,
    i18n::{self, detect, msg},
    listing, maintenance,
    migrate::{self, MigrateEnv, MigrateError, MigratePlan, MigrateRequest, persist},
    settings,
};
use skill_finder::t;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy)]
enum ErrorOutput {
    Text,
    Json,
    PrettyJson,
}

impl ErrorOutput {
    fn after_cli_parse(self, invocation: &Invocation) -> Self {
        self.with_debug(invocation.pretty_output())
    }

    fn with_debug(self, pretty: bool) -> Self {
        match (self, pretty) {
            (Self::Json, true) => Self::PrettyJson,
            _ => self,
        }
    }

    fn is_pretty(self) -> bool {
        matches!(self, Self::PrettyJson)
    }

    fn failure(self, message: &str, exit_code: i32) -> Outcome {
        match self {
            Self::Text => Outcome {
                line: format!("Failed: {message}"),
                exit_code,
            },
            Self::Json => app::failure(message, exit_code),
            Self::PrettyJson => app::pretty_failure(message, exit_code),
        }
    }
}

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    let code = catch_run(run).unwrap_or_else(emit);
    std::process::exit(code);
}

fn catch_run(
    execute: impl FnOnce(&AtomicBool) -> i32 + std::panic::UnwindSafe,
) -> Result<i32, Outcome> {
    let pretty_errors = AtomicBool::new(false);
    std::panic::catch_unwind(|| execute(&pretty_errors)).map_err(|_| {
        ErrorOutput::Json.with_debug(pretty_errors.into_inner()).failure(
            "The utility stopped because an internal dependency failed. Check the configuration and selected index, then retry the command.",
            1,
        )
    })
}

fn run(pretty_errors: &AtomicBool) -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The configuration is not read yet, so a failure before it is known is printed in the
    // language selected from the flag, the environment and the system alone.
    let early = detect_language(lang_flag(&args).as_deref(), None);
    i18n::init(&early.code);
    let command = match first_command(&args) {
        Ok(command) => command,
        Err(error) => return fail(&error, 2, ErrorOutput::Text),
    };
    if help::requested(&args) {
        warn_unsupported_language(early.unsupported, false);
        return print_help(&args);
    }
    let error_output = match command {
        Some("build" | "rebuild" | "list" | "stats" | "migrate") => ErrorOutput::Text,
        _ => ErrorOutput::Json,
    };
    let redirected = !io::stdin().is_terminal();
    let (invocation, error_output) = match invocation_and_output(args, redirected, error_output) {
        Ok(parsed) => parsed,
        Err((error, output)) => return fail(&error, 2, output),
    };
    // Keep the selected JSON format available if execution unwinds.
    pretty_errors.store(error_output.is_pretty(), Ordering::Relaxed);
    match prepare(&invocation, error_output) {
        Ok((resolved, plan_file)) => execute(
            &invocation,
            &resolved,
            redirected,
            plan_file.as_deref(),
            error_output,
        ),
        Err(code) => code,
    }
}

/// Parse argv together with the error output format for the invocation.
fn invocation_and_output(
    args: Vec<String>,
    redirected: bool,
    output: ErrorOutput,
) -> Result<(Invocation, ErrorOutput), (String, ErrorOutput)> {
    let invocation = cli::parse_with_diagnostics(args, redirected)
        .map_err(|error| (error.message, output.with_debug(error.pretty_output)))?;
    let output = output.after_cli_parse(&invocation);
    Ok((invocation, output))
}

/// The command named by the first argument; no argument means no command.
fn first_command(args: &[String]) -> Result<Option<&'static str>, String> {
    match args.first() {
        Some(word) => help::resolve_command(word),
        None => Ok(None),
    }
}

/// Print the help for the command named first, or the global help.
fn print_help(args: &[String]) -> i32 {
    emit(Outcome {
        line: help::render(help::topic(args)),
        exit_code: 0,
    })
}

/// Check the terminal, plan file, executable location and settings before a command runs.
/// A failure is printed here and its exit code is returned as the error.
fn prepare(
    invocation: &Invocation,
    error_output: ErrorOutput,
) -> Result<(settings::Resolved, Option<PathBuf>), i32> {
    if let Some(error) = terminal_requirement(invocation) {
        return Err(fail(error, 2, ErrorOutput::Text));
    }
    let plan_file = plan_file(invocation)
        .map_err(|error| fail(&error.message, error.exit_code, ErrorOutput::Text))?;
    let binary = binary_location(std::env::current_exe(), error_output)?;
    let env_root = std::env::var("SKILL_ROOT").ok();
    let resolved = settings::load(
        &binary,
        env_root.as_deref(),
        invocation.config.as_deref(),
        invocation.index.as_deref(),
    )
    .map_err(|error| fail(&error, 1, error_output))?;
    apply_language(invocation, &resolved, error_output)?;
    Ok((resolved, plan_file))
}

/// The value of `--lang` in raw arguments, found before the arguments are parsed.
fn lang_flag(args: &[String]) -> Option<String> {
    args.iter().enumerate().find_map(|(index, argument)| match argument.strip_prefix("--lang=") {
        Some(value) => Some(value.to_string()),
        None if argument == "--lang" => args.get(index + 1).cloned(),
        None => None,
    })
}

fn detect_language(flag: Option<&str>, config: Option<&str>) -> detect::Detected {
    let env = std::env::var("SKILL_FINDER_LANG").ok();
    detect::detect(flag, env.as_deref(), config, detect::os_locale().as_deref())
}

/// Selects the language from the flag, the environment, the configuration and the system, and
/// warns once when an explicit choice is not available.
fn apply_language(
    invocation: &Invocation,
    resolved: &settings::Resolved,
    error_output: ErrorOutput,
) -> Result<(), i32> {
    let configured = config::output_language(&resolved.values)
        .map_err(|error| fail(&error, 1, error_output))?;
    let detected = detect_language(invocation.lang.as_deref(), configured.as_deref());
    i18n::init(&detected.code);
    warn_unsupported_language(detected.unsupported, !matches!(error_output, ErrorOutput::Text));
    Ok(())
}

/// Print the unavailable-language warning; JSON commands use standard error to keep their
/// standard output clean.
fn warn_unsupported_language(unsupported: Option<String>, to_stderr: bool) {
    let Some(language) = unsupported else { return };
    let line = format!("Warning: {}", t!(msg::CLI_LANGUAGE_UNSUPPORTED, language = language));
    if to_stderr {
        eprintln!("{line}");
    } else {
        println!("{line}");
    }
}

/// The executable location, or a printed failure with exit code 1.
fn binary_location(
    location: io::Result<PathBuf>,
    error_output: ErrorOutput,
) -> Result<PathBuf, i32> {
    location.map_err(|_| {
        fail(
            "The utility cannot determine its executable location. Check executable access and retry the command.",
            1,
            error_output,
        )
    })
}

/// Where `--persist-plan` will save the plan. Checked before anything else is read, so a
/// location that cannot be written fails at once.
fn plan_file(invocation: &Invocation) -> Result<Option<PathBuf>, persist::PersistError> {
    let Some(requested) = invocation.persist_plan.as_ref() else {
        return Ok(None);
    };
    let cwd = std::env::current_dir().map_err(|_| persist::PersistError {
        exit_code: 1,
        message: "The current folder cannot be read. Run the command from an accessible folder, or give a full --persist-plan path.".into(),
    })?;
    let file = persist::resolve(requested.as_deref(), &cwd)?;
    persist::check_writable(&file)?;
    Ok(Some(file))
}

fn execute(
    invocation: &Invocation,
    resolved: &settings::Resolved,
    redirected: bool,
    plan_file: Option<&Path>,
    error_output: ErrorOutput,
) -> i32 {
    if invocation.operation == Operation::Search {
        return execute_search(invocation, resolved, redirected, error_output);
    }
    if invocation.operation == Operation::Migrate {
        return execute_migrate(invocation, resolved, plan_file);
    }
    match execute_maintenance(invocation, resolved) {
        Ok(code) => code,
        Err(error) => {
            println!("Failed: {error}");
            1
        }
    }
}

fn execute_maintenance(
    invocation: &Invocation,
    resolved: &settings::Resolved,
) -> Result<i32, String> {
    let overrides = skill_finder::indexing::config::Overrides {
        skills_root: invocation.skills_root.clone(),
        description: invocation.description.clone(),
        discovery_depth: invocation.discovery_depth,
        exclude_paths: invocation.exclude_paths.clone(),
        ..Default::default()
    };
    let result = match invocation.operation {
        Operation::Build => maintenance::build(resolved, &overrides, invocation.summary),
        Operation::Rebuild => maintenance::rebuild(
            resolved,
            invocation.description.as_deref(),
            invocation.summary,
        ),
        Operation::List => {
            return listing::list(
                resolved,
                invocation.scope == Some(SkillScope::RootOnly),
                invocation.verbose,
                invocation.pattern.as_deref(),
                invocation.regex.as_deref(),
                invocation.agents.first().map(String::as_str),
            );
        }
        Operation::Stats => {
            return maintenance::stats(resolved, invocation.agents.first().map(String::as_str));
        }
        Operation::Migrate | Operation::Search => {
            unreachable!("search and migrate are dispatched before maintenance")
        }
    };
    if let Ok(0) = result {
        seed_agents(invocation, resolved);
    }
    result
}

/// Write the default agent registry seed when it is missing; a failure is only a warning.
fn seed_agents(invocation: &Invocation, resolved: &settings::Resolved) {
    if let Err(error) = migrate::seed_agents_if_missing(resolved, invocation.config.as_deref()) {
        println!("Warning: the default agent list was not saved to the configuration. {error}");
    }
}

/// The reason a real `migrate` run cannot start without a terminal, checked before any read.
fn terminal_requirement(invocation: &Invocation) -> Option<&'static str> {
    if !needs_terminal(invocation, interactive()) {
        return None;
    }
    Some(
        "Migrate needs a terminal to show its checklist, and redirected input is never read. Run it in a terminal, or add --regex PATTERN to select skills by name, or add --dry-run to preview the plan.",
    )
}

/// Whether a real migrate run without `--regex` must show the checklist, which needs a terminal.
fn needs_terminal(invocation: &Invocation, interactive: bool) -> bool {
    is_real_migrate(invocation) && invocation.regex.is_none() && !interactive
}

/// Whether the command is a `migrate` run that changes files, not a dry run.
fn is_real_migrate(invocation: &Invocation) -> bool {
    invocation.operation == Operation::Migrate && !invocation.dry_run && !invocation.dry_run_json
}

fn interactive() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal()
}

fn execute_migrate(
    invocation: &Invocation,
    resolved: &settings::Resolved,
    plan_file: Option<&Path>,
) -> i32 {
    let env = ProcessEnv::new();
    let mut request = migrate_request(invocation);
    let outcome = if request.dry_run {
        dry_run(invocation, &request, resolved, &env, plan_file)
    } else {
        real_run(&mut request, resolved, &env, plan_file)
    };
    match outcome {
        Ok(code) => code,
        Err(error) => {
            println!("Failed: {}", error.message);
            error.exit_code
        }
    }
}

fn migrate_request(invocation: &Invocation) -> MigrateRequest {
    MigrateRequest {
        agents: invocation.agents.clone(),
        skill_sources: invocation.skill_sources.clone(),
        regex: invocation.regex.clone(),
        exclude: invocation.exclude,
        dry_run: invocation.dry_run || invocation.dry_run_json,
        no_confirm: invocation.no_confirm,
        force_rebuild: invocation.force_rebuild,
        skills_root: invocation.skills_root.clone(),
        index_path: invocation.index.clone(),
        config: invocation.config.clone(),
        unselected: Vec::new(),
    }
}

fn dry_run(
    invocation: &Invocation,
    request: &MigrateRequest,
    resolved: &settings::Resolved,
    env: &ProcessEnv,
    plan_file: Option<&Path>,
) -> Result<i32, MigrateError> {
    let plan = migrate::plan(request, resolved, env)?;
    if let Some(file) = plan_file {
        save_plan(&plan, file)?;
        return Ok(0);
    }
    if invocation.dry_run_json {
        println!("{}", migrate::render_json(&plan));
    } else {
        print!("{}", migrate::render_text(&plan));
    }
    Ok(0)
}

fn real_run(
    request: &mut MigrateRequest,
    resolved: &settings::Resolved,
    env: &ProcessEnv,
    plan_file: Option<&Path>,
) -> Result<i32, MigrateError> {
    if request.regex.is_none() && !choose_skills(request, resolved, env)? {
        return Ok(cancel());
    }
    let plan = migrate::plan(request, resolved, env)?;
    if let Some(file) = plan_file {
        save_plan(&plan, file)?;
    }
    if !confirm_migration(request, &plan, interactive(), ask_confirmation)? {
        return Ok(cancel());
    }
    let report = migrate::execute(&plan, resolved, env)?;
    print!("{}", migrate::render_report(&plan, &report));
    Ok(report.exit_code)
}

/// Print the cancelled notice. Nothing was changed, so the exit code is zero.
fn cancel() -> i32 {
    println!("Cancelled. Nothing was changed.");
    0
}

fn confirm_migration(
    request: &MigrateRequest,
    plan: &MigratePlan,
    terminal: bool,
    mut ask: impl FnMut(&str) -> Result<String, MigrateError>,
) -> Result<bool, MigrateError> {
    if !confirm_rebuild(request, plan, terminal, &mut ask)? {
        return Ok(false);
    }
    if request.no_confirm {
        return Ok(true);
    }
    confirm_moves(plan, terminal, ask)
}

fn confirm_rebuild(
    request: &MigrateRequest,
    plan: &MigratePlan,
    terminal: bool,
    ask: impl FnOnce(&str) -> Result<String, MigrateError>,
) -> Result<bool, MigrateError> {
    const QUESTION: &str = "The index was made by a different encoder, so all skills must be embedded again. Rebuild it first? [Y/n]";
    const NO_TERMINAL: &str = "The index was made by a different encoder, so migrate needs your answer to rebuild it first. Run again with --force-rebuild, or run: skill-finder rebuild";
    if !plan.index.rebuild_first || request.force_rebuild {
        return Ok(true);
    }
    if !terminal {
        return Err(MigrateError::new(2, NO_TERMINAL));
    }
    let answer = ask(QUESTION)?;
    Ok(match answer.trim() {
        "" => answer.ends_with('\n'),
        "y" | "yes" => true,
        _ => false,
    })
}

/// Save the plan for `--persist-plan` and say where it went.
fn save_plan(plan: &MigratePlan, file: &Path) -> Result<(), MigrateError> {
    persist::write(plan, file)?;
    println!("Plan saved to {}", migrate::paths::display(file));
    Ok(())
}

/// Run the interactive checklist; `false` means the user cancelled.
fn choose_skills(
    request: &mut MigrateRequest,
    resolved: &settings::Resolved,
    env: &ProcessEnv,
) -> Result<bool, MigrateError> {
    let rows = migrate::checklist_rows(request, resolved, env)?;
    if rows.is_empty() {
        return Ok(true);
    }
    match checklist::run(rows) {
        Ok(Some(unselected)) => {
            request.unselected = unselected;
            Ok(true)
        }
        Ok(None) => Ok(false),
        Err(error) => Err(MigrateError::new(
            1,
            format!(
                "The checklist could not use the terminal: {error}. Use --regex or --dry-run instead."
            ),
        )),
    }
}

/// Ask the final question. Without a terminal it is an argument error.
fn confirm_moves(
    plan: &MigratePlan,
    terminal: bool,
    ask: impl FnOnce(&str) -> Result<String, MigrateError>,
) -> Result<bool, MigrateError> {
    if !terminal {
        return Err(MigrateError::new(
            2,
            "Migrate needs a terminal to ask for confirmation. Run it in a terminal, or add --no-confirm.",
        ));
    }
    let moves = plan.totals.move_global + plan.totals.move_scope;
    let folders = moves + plan.totals.remove_duplicate;
    let group = if plan.sources.is_empty() {
        "agent"
    } else {
        "source"
    };
    let answer = ask(&format!(
        "Move {moves} skills and remove {folders} folders from the {group} folders? [y/N]"
    ))?;
    Ok(is_yes(&answer))
}

fn ask_confirmation(question: &str) -> Result<String, MigrateError> {
    print!("{question} ");
    let _ = io::stdout().flush();
    let mut answer = String::new();
    io::stdin()
        .read_line(&mut answer)
        .map_err(|error| MigrateError::new(1, format!("The answer could not be read: {error}.")))?;
    Ok(answer)
}

fn is_yes(answer: &str) -> bool {
    matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

/// The real process environment for `migrate`.
struct ProcessEnv {
    installation: PathBuf,
}

impl ProcessEnv {
    fn new() -> Self {
        let installation = std::env::current_exe()
            .ok()
            .and_then(|binary| binary.parent().map(PathBuf::from))
            .unwrap_or_default();
        Self { installation }
    }
}

impl MigrateEnv for ProcessEnv {
    fn var(&self, name: &str) -> Option<String> {
        std::env::var(name).ok().filter(|value| !value.is_empty())
    }

    fn profile_dir(&self) -> Option<PathBuf> {
        ["USERPROFILE", "HOME"]
            .iter()
            .find_map(|name| self.var(name))
            .map(PathBuf::from)
    }

    fn installation_dir(&self) -> PathBuf {
        self.installation.clone()
    }

    fn run_id(&self) -> String {
        use std::hash::{BuildHasher, Hasher};
        let random = std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish();
        format!(
            "{}-{:08x}",
            chrono::Local::now().format("%Y%m%d-%H%M%S"),
            random & 0xffff_ffff
        )
    }
}

fn execute_search(
    invocation: &Invocation,
    resolved: &settings::Resolved,
    redirected: bool,
    error_output: ErrorOutput,
) -> i32 {
    let mut config = match Config::from_settings(resolved) {
        Ok(config) => config,
        Err(error) => return fail(&error, 1, error_output),
    };
    config.root_only = invocation.scope != Some(SkillScope::All);
    config.agent = invocation.agents.first().cloned();
    if !redirected {
        let arguments = search_arguments(&invocation.search_args);
        return emit(app::execute_config(&config, Input::Command(&arguments)));
    }
    let mut request = String::new();
    if io::stdin().read_to_string(&mut request).is_err() {
        return emit(app::failure(
            "The request on standard input cannot be read as UTF-8 text. Send one UTF-8 JSON object with a query field.",
            0,
        ));
    }
    emit(app::execute_config(&config, Input::Json(&request)))
}

fn search_arguments(queries: &[String]) -> Vec<String> {
    // The request parser consumes an optional keyword; retain a literal first query named search.
    std::iter::once("search".to_owned())
        .chain(queries.iter().cloned())
        .collect()
}

fn emit(outcome: Outcome) -> i32 {
    match writeln!(io::stdout().lock(), "{}", outcome.line) {
        Ok(()) => outcome.exit_code,
        Err(_) => 1,
    }
}

fn fail(message: &str, code: i32, output: ErrorOutput) -> i32 {
    emit(output.failure(message, code))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Invocation {
        cli::parse(args.iter().map(|arg| (*arg).to_owned()).collect(), true).unwrap()
    }

    #[test]
    fn one_interactive_debug_flag_selects_pretty_output() {
        // Only an applied, non-repeated debug flag selects pretty JSON.
        let args = ["search", "alpha", "--debug"].map(str::to_owned);
        let interactive = cli::parse(args.to_vec(), false).unwrap();
        assert!(matches!(
            ErrorOutput::Json.after_cli_parse(&interactive),
            ErrorOutput::PrettyJson
        ));
        let redirected = cli::parse(args.to_vec(), true).unwrap();
        assert!(matches!(
            ErrorOutput::Json.after_cli_parse(&redirected),
            ErrorOutput::Json
        ));
        let mut repeated = args.to_vec();
        repeated.push("--debug".into());
        let repeated = cli::parse(repeated, false).unwrap();
        assert!(matches!(
            ErrorOutput::Json.after_cli_parse(&repeated),
            ErrorOutput::Json
        ));
    }

    #[test]
    fn command_parse_errors_honor_one_debug_flag() {
        // Unknown options still report the same error with the requested indentation.
        let args = ["search", "--debug", "--bogus"].map(str::to_owned).to_vec();
        let Err((error, output)) = invocation_and_output(args, false, ErrorOutput::Json) else {
            panic!("unknown option unexpectedly accepted");
        };
        assert_eq!(
            error,
            "The option `--bogus` is not supported by `search`. Remove it or use a supported option. Run `skill-finder search --help` for its options."
        );
        assert!(matches!(output, ErrorOutput::PrettyJson));
    }

    #[test]
    fn a_debug_flag_after_an_invalid_option_still_formats_the_first_error() {
        // Parsing an invalid option does not hide later output controls.
        let args = ["search", "--bogus", "--debug"].map(str::to_owned).to_vec();
        assert!(matches!(
            invocation_and_output(args, false, ErrorOutput::Json),
            Err((_, ErrorOutput::PrettyJson))
        ));
    }

    #[test]
    fn command_parse_errors_stay_compact_without_one_applied_debug_flag() {
        // Redirection, repetition, and a flag-looking option value do not request indentation.
        for (args, redirected) in [
            (&["search", "--debug", "--bogus"][..], true),
            (&["search", "--bogus", "--debug", "--debug"][..], false),
            (&["search", "alpha", "--top-n", "--debug"][..], false),
        ] {
            let args = args.iter().map(|arg| (*arg).to_owned()).collect();
            assert!(matches!(
                invocation_and_output(args, redirected, ErrorOutput::Json),
                Err((_, ErrorOutput::Json))
            ));
        }
    }

    #[test]
    fn an_internal_failure_keeps_the_parsed_debug_format() {
        // An unwinding dependency still returns one error object with the requested formatting.
        for pretty in [false, true] {
            let result = catch_run(|pretty_errors| {
                pretty_errors.store(pretty, Ordering::Relaxed);
                panic!("simulated dependency failure");
            });
            let Err(error) = result else {
                panic!("dependency failure returned success");
            };
            assert_eq!(error.exit_code, 1);
            let value: serde_json::Value = serde_json::from_str(&error.line).unwrap();
            assert_eq!(
                value["error"],
                "The utility stopped because an internal dependency failed. Check the configuration and selected index, then retry the command."
            );
            let expected = if pretty {
                serde_json::to_string_pretty(&value).unwrap()
            } else {
                value.to_string()
            };
            assert_eq!(error.line, expected);
        }
    }

    #[test]
    fn only_y_and_yes_confirm_a_migration() {
        for answer in ["y", "Y\n", " yes ", "YES\r\n"] {
            assert!(is_yes(answer), "{answer:?}");
        }
        for answer in ["", "\n", "n", "no", "yep", "ye", "y y"] {
            assert!(!is_yes(answer), "{answer:?}");
        }
    }

    #[test]
    fn run_ids_are_unique_and_safe_for_folder_names() {
        let env = ProcessEnv::new();
        let (first, second) = (env.run_id(), env.run_id());
        assert_ne!(first, second);
        assert!(first.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    }

    #[test]
    fn the_request_carries_the_invocation_and_dry_run_json_implies_dry_run() {
        let invocation = parse(&[
            "migrate",
            "--agent",
            "claude,codex",
            "--dry-run-json-report",
            "--regex",
            "^a",
            "--exclude",
        ]);
        let request = migrate_request(&invocation);
        assert_eq!(request.agents, ["claude", "codex"]);
        assert!(request.dry_run && request.exclude && !request.no_confirm);
        assert_eq!(request.regex.as_deref(), Some("^a"));
        assert!(request.unselected.is_empty());
    }

    #[test]
    fn a_real_run_without_regex_needs_a_terminal_unless_it_is_a_dry_run() {
        // The test process has no terminal on standard input.
        if io::stdin().is_terminal() {
            return;
        }
        assert!(terminal_requirement(&parse(&["migrate", "--agent", "x"])).is_some());
        assert!(terminal_requirement(&parse(&["migrate", "--agent", "x", "--dry-run"])).is_none());
        assert!(
            terminal_requirement(&parse(&["migrate", "--agent", "x", "--regex", "a"])).is_none()
        );
        assert!(terminal_requirement(&parse(&["build"])).is_none());
    }

    #[test]
    fn a_dry_run_json_report_never_needs_a_terminal() {
        let invocation = parse(&["migrate", "--agent", "x", "--dry-run-json-report"]);
        assert!(terminal_requirement(&invocation).is_none());
    }

    #[test]
    fn the_first_word_names_a_command_or_is_no_command_or_an_error() {
        assert_eq!(first_command(&[]), Ok(None));
        assert_eq!(first_command(&["sta".to_owned()]), Ok(Some("stats")));
    }

    #[test]
    fn only_a_migrate_run_that_changes_files_is_a_real_migrate() {
        assert!(is_real_migrate(&parse(&["migrate", "--agent", "x"])));
        assert!(!is_real_migrate(&parse(&[
            "migrate",
            "--agent",
            "x",
            "--dry-run"
        ])));
        assert!(!is_real_migrate(&parse(&[
            "migrate",
            "--agent",
            "x",
            "--dry-run-json-report"
        ])));
        assert!(!is_real_migrate(&parse(&["build"])));
    }

    #[test]
    fn a_real_migrate_without_regex_needs_a_terminal_only_when_none_is_attached() {
        let plain = parse(&["migrate", "--agent", "x"]);
        assert!(needs_terminal(&plain, false));
        assert!(!needs_terminal(&plain, true));
        let regex = parse(&["migrate", "--agent", "x", "--regex", "a"]);
        assert!(!needs_terminal(&regex, false));
    }

    #[test]
    fn no_confirm_skips_the_final_question_and_carries_on() {
        let request = MigrateRequest {
            no_confirm: true,
            ..Default::default()
        };
        assert_eq!(
            confirm_migration(&request, &MigratePlan::default(), false, |_| unreachable!()),
            Ok(true)
        );
    }

    #[test]
    fn rebuild_confirmation_precedes_moves_and_defaults_to_yes() {
        // Enter confirms the rebuild, while a closed input or a declined answer cancels.
        let plan = MigratePlan {
            index: migrate::IndexPlan {
                rebuild_first: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let request = MigrateRequest {
            no_confirm: true,
            ..Default::default()
        };
        let rebuild_prompt = "The index was made by a different encoder, so all skills must be embedded again. Rebuild it first? [Y/n]";
        for (answer, expected) in [
            ("\n", true),
            ("\r\n", true),
            ("yes\n", true),
            ("", false),
            ("n", false),
            ("Y", false),
            ("maybe", false),
        ] {
            let mut prompts = Vec::new();
            let confirmed = confirm_migration(&request, &plan, true, |prompt| {
                prompts.push(prompt.to_owned());
                Ok(answer.to_owned())
            })
            .unwrap();
            assert_eq!(confirmed, expected, "{answer:?}");
            assert_eq!(prompts, [rebuild_prompt]);
        }
        let mut prompts = Vec::new();
        assert_eq!(
            confirm_migration(&MigrateRequest::default(), &plan, true, |prompt| {
                prompts.push(prompt.to_owned());
                Ok("\n".to_owned())
            }),
            Ok(false)
        );
        assert_eq!(prompts.len(), 2);
        assert_eq!(prompts[0], rebuild_prompt);
        assert_eq!(
            prompts[1],
            "Move 0 skills and remove 0 folders from the agent folders? [y/N]"
        );
        let force = MigrateRequest {
            force_rebuild: true,
            ..Default::default()
        };
        assert!(
            confirm_migration(&force, &plan, true, |prompt| {
                assert!(prompt.starts_with("Move "));
                Ok("y".to_owned())
            })
            .unwrap()
        );
    }

    #[test]
    fn an_unreadable_executable_location_is_exit_one_and_a_known_location_passes() {
        let path = PathBuf::from("skill-finder");
        assert_eq!(
            binary_location(Ok(path.clone()), ErrorOutput::Text),
            Ok(path)
        );
        assert_eq!(
            binary_location(Err(io::Error::other("gone")), ErrorOutput::Text),
            Err(1)
        );
    }

    #[test]
    fn literal_search_survives_dispatch() {
        // Command dispatch consumes one command keyword and leaves the query intact.
        let invocation = cli::parse(vec!["search".into(), "search".into()], false).unwrap();
        let arguments = search_arguments(&invocation.search_args);
        let batch = skill_finder::protocol::parse_command_batch(&arguments, 5).unwrap();
        assert_eq!(batch.requests[0].query, "search");
    }
}
