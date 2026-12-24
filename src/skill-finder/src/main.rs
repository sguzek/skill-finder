//! One executable for index maintenance, read-only search and standalone help.
//!
//! This is the only place where the program touches the outside world: it reads the
//! command line, standard input and environment variables, prints to the terminal and sets the
//! exit code. All the real work is in the library (`lib.rs`) and returns plain values, so
//! it can be tested without a process.
//!
//! The flow is: pick a language, handle help, parse the arguments, load the settings, then run
//! one of three paths (search, `migrate`, or index maintenance and listing).
//!
//! Exit codes: 0 for success and for handled search errors (the JSON `error` field carries the
//! reason), 1 for a failure while running, 2 for bad arguments.
//!
//! Search prints JSON and must keep standard output clean for the program that reads it. The
//! maintenance commands print text for a person. This is why there are two error styles below.

// Clippy warns when a function has too many branches. It is off in tests, where long checks
// are fine.
#![cfg_attr(not(test), warn(clippy::cognitive_complexity))]

// The interactive skill checklist for `migrate`. It needs a terminal, so it stays with the
// binary and is not part of the testable library.
mod checklist;

use skill_finder::t;
use skill_finder::{
    app::{self, Input, Outcome},
    cli::{self, Invocation, Operation, SkillScope},
    config::{self, Config},
    help,
    i18n::{self, detect, msg},
    listing, maintenance,
    migrate::{self, MigrateEnv, MigrateError, MigratePlan, MigrateRequest, persist},
    settings::{self, Target, Warnings},
};
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// How a failure is shown to the caller.
///
/// A person who runs `build` wants a sentence. A program that calls `search` wants a JSON
/// object with an `error` field. The style is chosen once, from the command, so every failure
/// of that command looks the same, even a failure that happens very early.
#[derive(Clone, Copy)]
enum ErrorOutput {
    /// A plain sentence, for the maintenance commands.
    Text,
    /// Compact JSON, for search. This is the default for a program caller.
    Json,
    /// Indented JSON, selected by one `--debug` flag on an interactive search.
    PrettyJson,
}

impl ErrorOutput {
    /// Upgrades the style to indented JSON when the parsed command asked for it.
    fn after_cli_parse(self, invocation: &Invocation) -> Self {
        self.with_debug(invocation.pretty_output())
    }

    /// Only JSON can become indented JSON. A text error never changes style.
    fn with_debug(self, pretty: bool) -> Self {
        match (self, pretty) {
            (Self::Json, true) => Self::PrettyJson,
            _ => self,
        }
    }

    /// Whether the style is indented JSON. It is stored for the crash handler (see `catch_run`).
    fn is_pretty(self) -> bool {
        matches!(self, Self::PrettyJson)
    }

    /// Builds the final output for a failure in this style.
    fn failure(self, message: &str, exit_code: i32) -> Outcome {
        match self {
            Self::Text => Outcome {
                line: t!(msg::MAIN_FAILED, message = message),
                exit_code,
            },
            Self::Json => app::failure(message, exit_code),
            Self::PrettyJson => app::pretty_failure(message, exit_code),
        }
    }
}

fn main() {
    // A panic (an unexpected crash inside a dependency) would normally print a stack trace to
    // standard error. That text is not a stable answer for a caller, so it is silenced here and
    // `catch_run` turns the crash into one clean error message instead.
    std::panic::set_hook(Box::new(|_| {}));
    let code = catch_run(run).unwrap_or_else(emit);
    // The program calls `exit` so that the exact code reaches the caller.
    std::process::exit(code);
}

/// Runs the program and turns a panic into a normal failure answer with exit code 1.
///
/// A caller that expects JSON must never get a crash dump instead. `pretty_errors` is a shared
/// flag that `run` sets as soon as it knows the output style. An atomic is used because the
/// closure may be unwound, and the flag has to survive that and stay readable afterwards.
fn catch_run(
    execute: impl FnOnce(&AtomicBool) -> i32 + std::panic::UnwindSafe,
) -> Result<i32, Outcome> {
    let pretty_errors = AtomicBool::new(false);
    std::panic::catch_unwind(|| execute(&pretty_errors)).map_err(|_| {
        ErrorOutput::Json
            .with_debug(pretty_errors.into_inner())
            .failure(&t!(msg::MAIN_INTERNAL_FAILURE), 1)
    })
}

/// The whole program, from argv to exit code.
///
/// The order matters. The language is chosen first, with a guess from the system alone, so
/// that even the earliest error is in a language the user can read. Help is handled before
/// parsing, so `--help` works even when the rest of the line is wrong.
fn run(pretty_errors: &AtomicBool) -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The configuration is not read yet, so a failure before it is known is printed in the
    // language of the system alone.
    let early = detect_language(None);
    i18n::init(&early.code);
    let command = match first_command(&args) {
        Ok(command) => command,
        Err(error) => return fail(&error, 2, ErrorOutput::Text),
    };
    if help::requested(&args) {
        warn_unsupported_language(early.unsupported, Warnings::Print);
        return print_help(&args);
    }
    // Any other first word is a search, so it gets the JSON style that program callers expect.
    let error_output = match command {
        Some("build" | "rebuild" | "list" | "stats" | "migrate") => ErrorOutput::Text,
        _ => ErrorOutput::Json,
    };
    // Redirected input (not a terminal) is the signal that a program is calling and will
    // send a JSON request. A person at a terminal types the query as arguments.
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
) -> Result<(Vec<Target>, Option<PathBuf>), i32> {
    if let Some(error) = terminal_requirement(invocation) {
        return Err(fail(&error, 2, ErrorOutput::Text));
    }
    let plan_file = plan_file(invocation)
        .map_err(|error| fail(&error.message, error.exit_code, ErrorOutput::Text))?;
    let binary = binary_location(std::env::current_exe(), error_output)?;
    let env_root = std::env::var("SKILL_ROOT").ok();
    let warnings = warnings_for(invocation);
    let mut targets = settings::load_all(
        &binary,
        env_root.as_deref(),
        invocation.config.as_deref(),
        invocation.index.as_deref(),
        warnings,
    )
    .map_err(|error| fail(&error, 1, error_output))?;
    select_targets(invocation, &mut targets).map_err(|e| fail(&e, 2, error_output))?;
    for target in &mut targets {
        let resolved = &mut target.resolved;
        resolved.verbose = invocation.verbose;
        if invocation.operation == Operation::Build && invocation.skills_root.is_some() {
            resolved.extra_roots.clone_from(&invocation.extra_roots);
        }
        if invocation.operation == Operation::Migrate {
            resolved.ignored = invocation.extra_roots.len();
        }
    }
    apply_language(&targets[0].resolved, error_output, warnings)?;
    Ok((targets, plan_file))
}
fn select_targets(i: &Invocation, items: &mut Vec<Target>) -> Result<(), String> {
    if let Some(names) = &i.names {
        let mut seen = std::collections::HashSet::new();
        for n in names.split(',').chain(i.source.as_deref()) {
            if n.is_empty() || !seen.insert(n) || !items.iter().any(|t| t.name == n) {
                return Err(t!(msg::MAIN_INVALID_NAME, name = n));
            }
        }
        items.retain(|t| seen.contains(t.name.as_str()));
    }
    if items[0].ambiguous
        && i.skills_root.is_none()
        && matches!(i.operation, Operation::Build | Operation::Migrate)
    {
        return Err(t!(msg::MAIN_ONE_TARGET));
    }
    if items.len() > 1
        && (i.operation == Operation::Migrate && i.source.is_none()
            || i.skills_root.is_some() && i.operation == Operation::Build)
    {
        return Err(t!(msg::MAIN_ONE_TARGET));
    }
    if i.operation == Operation::Migrate {
        select_destination(i, items)?
    }
    Ok(())
}
fn select_destination(i: &Invocation, items: &mut [Target]) -> Result<(), String> {
    items.sort_by_key(|t| i.source.as_ref() == Some(&t.name));
    if i.source.is_some() {
        let a = &items[0].resolved;
        let b = &items[1].resolved;
        for p in std::iter::once(&a.root).chain(&a.extra_roots) {
            for q in std::iter::once(&b.root).chain(&b.extra_roots) {
                if migrate::paths::key(p).starts_with(migrate::paths::key(q))
                    || migrate::paths::key(q).starts_with(migrate::paths::key(p))
                {
                    return Err(t!(msg::MAIN_OVERLAP));
                }
            }
        }
    }
    let t = &items[0];
    let r = &t.resolved;
    if t.registered
        && i.skills_root
            .as_ref()
            .is_some_and(|p| p != &r.root && !r.extra_roots.contains(p))
    {
        return Err(t!(msg::MAIN_ROOT_OUTSIDE));
    }
    Ok(())
}

/// The `search` command never writes to standard error, so it loads its settings silently.
/// Every other command prints its warnings.
fn warnings_for(invocation: &Invocation) -> Warnings {
    match invocation.operation {
        Operation::Search => Warnings::Silent,
        _ => Warnings::Print,
    }
}

/// Chooses the output language from the configured value, if any, and the system language.
fn detect_language(config: Option<&str>) -> detect::Detected {
    detect::detect(config, detect::os_locale().as_deref())
}

/// Selects the language from the configuration and the system, and warns once when the
/// configured language is not available. The `search` command stays silent.
fn apply_language(
    resolved: &settings::Resolved,
    error_output: ErrorOutput,
    warnings: Warnings,
) -> Result<(), i32> {
    let configured =
        config::output_language(&resolved.values).map_err(|error| fail(&error, 1, error_output))?;
    let detected = detect_language(configured.as_deref());
    i18n::init(&detected.code);
    warn_unsupported_language(detected.unsupported, warnings);
    Ok(())
}

/// Print the unavailable-language warning on standard output, unless the command is silent.
fn warn_unsupported_language(unsupported: Option<String>, warnings: Warnings) {
    let Some(language) = unsupported else { return };
    if warnings == Warnings::Silent {
        return;
    }
    let line = t!(
        msg::MAIN_WARNING,
        message = t!(msg::MAIN_LANGUAGE_UNSUPPORTED, language = language)
    );
    println!("{line}");
}

/// The executable location, or a printed failure with exit code 1.
fn binary_location(
    location: io::Result<PathBuf>,
    error_output: ErrorOutput,
) -> Result<PathBuf, i32> {
    location.map_err(|_| fail(&t!(msg::MAIN_EXECUTABLE_UNKNOWN), 1, error_output))
}

/// Where `--persist-plan` will save the plan. Checked before anything else is read, so a
/// location that cannot be written fails at once.
fn plan_file(invocation: &Invocation) -> Result<Option<PathBuf>, persist::PersistError> {
    let Some(requested) = invocation.persist_plan.as_ref() else {
        return Ok(None);
    };
    let cwd = std::env::current_dir().map_err(|_| persist::PersistError {
        exit_code: 1,
        message: t!(msg::MAIN_CURRENT_FOLDER_UNREADABLE),
    })?;
    let file = persist::resolve(requested.as_deref(), &cwd)?;
    persist::check_writable(&file)?;
    Ok(Some(file))
}

/// Sends the parsed command to its path: search, `migrate`, or maintenance and listing.
fn execute(
    invocation: &Invocation,
    targets: &[Target],
    redirected: bool,
    plan_file: Option<&Path>,
    error_output: ErrorOutput,
) -> i32 {
    let resolved = &targets[0].resolved;
    if invocation.operation == Operation::Search {
        return execute_search(invocation, targets, redirected, error_output);
    }
    if invocation.operation == Operation::Migrate {
        if invocation.source.is_some() {
            return match run_transfer(invocation, targets, plan_file) {
                Ok(code) => code,
                Err(e) => fail(&e, 1, error_output),
            };
        }
        return execute_migrate(invocation, resolved, plan_file);
    }
    targets
        .iter()
        .map(|target| run_target(invocation, target))
        .max()
        .unwrap_or(1)
}
fn run_target(i: &Invocation, target: &Target) -> i32 {
    let mut invocation = i.clone();
    let resolved = &target.resolved;
    if invocation.description.is_none() {
        invocation.description.clone_from(&target.description);
    }
    if target.registered || matches!(i.operation, Operation::List | Operation::Stats) {
        println!(
            "{}",
            t!(
                msg::MAIN_GROUP,
                name = target.name.as_str(),
                description = target
                    .description
                    .as_deref()
                    .unwrap_or(&t!(msg::MAIN_UNSET)),
                path = migrate::paths::slashes(&migrate::paths::canonical(&resolved.index_path))
            )
        );
    }
    match execute_maintenance(&invocation, resolved) {
        Ok(code) => code,
        Err(error) => {
            println!("{}", t!(msg::MAIN_FAILED, message = error));
            1
        }
    }
}

/// Runs `build`, `rebuild`, `list` or `stats`. These are the commands for a person, so a
/// failure is printed as text. The `Ok` value is the exit code.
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
    // The agent registry is seeded only after a build that fully succeeded, so a failed first
    // build leaves no half-set-up files behind.
    if let Ok(0) = result {
        seed_agents(invocation, resolved);
    }
    result
}

/// Write the default agent registry seed when it is missing; a failure is only a warning.
fn seed_agents(invocation: &Invocation, resolved: &settings::Resolved) {
    if let Err(error) = migrate::seed_agents_if_missing(resolved, invocation.config.as_deref()) {
        println!("{}", t!(msg::MAIN_AGENTS_NOT_SAVED, error = error));
    }
}

/// The reason a real `migrate` run cannot start without a terminal, checked before any read.
fn terminal_requirement(invocation: &Invocation) -> Option<String> {
    needs_terminal(invocation, interactive()).then(|| t!(msg::MAIN_TERMINAL_NEEDED))
}

/// Whether a real migrate run without `--regex` must show the checklist, which needs a terminal.
fn needs_terminal(invocation: &Invocation, interactive: bool) -> bool {
    is_real_migrate(invocation)
        && invocation.pattern.is_none()
        && invocation.regex.is_none()
        && !interactive
}

/// Whether the command is a `migrate` run that changes files.
fn is_real_migrate(invocation: &Invocation) -> bool {
    invocation.operation == Operation::Migrate && !invocation.dry_run && !invocation.dry_run_json
}

/// Whether a person is at the keyboard: both input and output are a terminal. A question can
/// only be asked when this is true.
fn interactive() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal()
}

/// Runs `migrate`, which moves skill folders and so is the only command besides the build
/// commands that changes files. A dry run only plans. A real run asks the user first.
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
            println!("{}", t!(msg::MAIN_FAILED, message = error.message));
            error.exit_code
        }
    }
}

/// Copies the parsed options into the request type of the `migrate` library. A JSON dry run
/// is also a dry run, so no option combination can move files by accident.
fn migrate_request(invocation: &Invocation) -> MigrateRequest {
    MigrateRequest {
        agents: invocation.agents.clone(),
        skill_sources: invocation.skill_sources.clone(),
        wildcard: invocation.pattern.clone(),
        index_name: invocation.names.clone(),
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

/// Shows what `migrate` would do and changes nothing. It never asks a question.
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

/// Runs `migrate` for real: choose skills, plan, confirm, then execute.
///
/// The user can cancel at the checklist or at a question. A cancel changes nothing and exits
/// with 0. `request` is mutable because the checklist records the skills the user left out.
fn real_run(
    request: &mut MigrateRequest,
    resolved: &settings::Resolved,
    env: &ProcessEnv,
    plan_file: Option<&Path>,
) -> Result<i32, MigrateError> {
    if request.regex.is_none()
        && request.wildcard.is_none()
        && !choose_skills(request, resolved, env)?
    {
        return Ok(cancel());
    }
    let plan = migrate::plan(request, resolved, env)?;
    if let Some(file) = plan_file {
        save_plan(&plan, file)?;
    }
    for warning in plan
        .warnings
        .iter()
        .filter(|w| w.code == "extra_skill_roots")
    {
        println!("{}", warning.message);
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
    println!("{}", t!(msg::MAIN_CANCELLED));
    0
}

/// Asks the questions that stand between the plan and the first change to a file.
///
/// The caller passes `ask` in, so that tests can give answers without a terminal.
/// The rebuild question comes before the move question, because a rebuild is needed first.
/// `--no-confirm` skips only the move question. It does not skip the rebuild question, unless
/// `--force-rebuild` also answers that one.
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

/// Asks whether to rebuild the index first, when the index was made by a different model.
///
/// The default is yes, because Enter normally means "go on" and a rebuild is safe. An empty
/// answer from a closed input (no newline) is a no, so a pipe that ends cannot approve it.
/// Without a terminal there is nobody to ask, so this is an argument error.
fn confirm_rebuild(
    request: &MigrateRequest,
    plan: &MigratePlan,
    terminal: bool,
    ask: impl FnOnce(&str) -> Result<String, MigrateError>,
) -> Result<bool, MigrateError> {
    if !plan.index.rebuild_first || request.force_rebuild {
        return Ok(true);
    }
    if !terminal {
        return Err(MigrateError::new(2, t!(msg::MAIN_REBUILD_NEEDS_ANSWER)));
    }
    let answer = ask(&t!(msg::MAIN_REBUILD_QUESTION))?;
    Ok(if answer.trim().is_empty() {
        answer.ends_with('\n')
    } else {
        is_yes(&answer)
    })
}

/// Save the plan for `--persist-plan` and say where it went.
fn save_plan(plan: &MigratePlan, file: &Path) -> Result<(), MigrateError> {
    persist::write(plan, file)?;
    println!(
        "{}",
        t!(msg::MAIN_PLAN_SAVED, path = migrate::paths::display(file))
    );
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
            t!(
                msg::MAIN_CHECKLIST_TERMINAL_FAILED,
                error = error.to_string()
            ),
        )),
    }
}

/// Ask the final question. Without a terminal it is an argument error.
///
/// The default here is no (only a yes word confirms). Moving files cannot be undone easily, so
/// a stray Enter must not start it.
fn confirm_moves(
    plan: &MigratePlan,
    terminal: bool,
    ask: impl FnOnce(&str) -> Result<String, MigrateError>,
) -> Result<bool, MigrateError> {
    if !terminal {
        return Err(MigrateError::new(2, t!(msg::MAIN_CONFIRM_TERMINAL_NEEDED)));
    }
    let moves = plan.totals.move_global + plan.totals.move_scope;
    let folders = moves + plan.totals.remove_duplicate;
    let question = if plan.sources.is_empty() {
        t!(
            msg::MAIN_MOVE_QUESTION_AGENTS,
            moves = moves,
            folders = folders
        )
    } else {
        t!(
            msg::MAIN_MOVE_QUESTION_SOURCES,
            moves = moves,
            folders = folders
        )
    };
    let answer = ask(&question)?;
    Ok(is_yes(&answer))
}

/// Prints a question and reads one line of the answer from the terminal.
///
/// Output is flushed by hand because a question has no newline, and a line-buffered terminal
/// would otherwise hold it back until after the user answers.
fn ask_confirmation(question: &str) -> Result<String, MigrateError> {
    print!("{question} ");
    let _ = io::stdout().flush();
    let mut answer = String::new();
    io::stdin().read_line(&mut answer).map_err(|error| {
        MigrateError::new(
            1,
            t!(msg::MAIN_ANSWER_UNREADABLE, error = error.to_string()),
        )
    })?;
    Ok(answer)
}

/// The words that count as a yes answer: `y` and `yes` in every language, plus the
/// words of the selected language.
fn yes_words() -> Vec<String> {
    let mut words = vec!["y".to_owned(), "yes".to_owned()];
    for word in t!(msg::MAIN_ANSWER_YES)
        .split_whitespace()
        .map(str::to_lowercase)
    {
        if !words.contains(&word) {
            words.push(word);
        }
    }
    words
}

/// Whether the answer is a yes word, ignoring case and surrounding space.
fn is_yes(answer: &str) -> bool {
    let answer = answer.trim().to_lowercase();
    yes_words().contains(&answer)
}

/// The real process environment for `migrate`.
///
/// `migrate` reads the environment only through the `MigrateEnv` trait (a list of required
/// methods). Tests then supply a fake environment, and the real one lives here
/// in the binary, next to the other process access.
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
        // The id names one `migrate` run and is safe in a folder name. The time makes it
        // sortable. The random part keeps two runs in the same second apart. `RandomState`
        // gives a random number from the standard library, so no extra crate is needed.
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

/// Runs a search. This path is read-only.
///
/// With a terminal, the query comes from the arguments. With redirected input, the query is
/// the JSON request on standard input. A search error is a JSON answer with exit code 0 (see
/// `app`), so the calling program can read the reason.
fn execute_search(
    invocation: &Invocation,
    targets: &[Target],
    redirected: bool,
    error_output: ErrorOutput,
) -> i32 {
    let mut config = match Config::from_settings(&targets[0].resolved) {
        Ok(config) => config,
        Err(error) => return fail(&error, 1, error_output),
    };
    config.root_only = invocation.scope != Some(SkillScope::All);
    config.agent = invocation.agents.first().cloned();
    if !redirected {
        let arguments = search_arguments(&invocation.search_args);
        return emit(app::execute_selected(
            &config,
            Input::Command(&arguments),
            None,
            targets,
        ));
    }
    let mut request = String::new();
    if io::stdin().read_to_string(&mut request).is_err() {
        return emit(app::failure(&t!(msg::MAIN_STDIN_NOT_UTF8), 0));
    }
    emit(app::execute_selected(
        &config,
        Input::Json(&request),
        None,
        targets,
    ))
}

/// Builds the word list for the search request parser.
///
/// The parser drops one leading `search` word. A first word is always added, so a query that
/// is itself the word `search` is not lost.
fn search_arguments(queries: &[String]) -> Vec<String> {
    // The request parser consumes an optional keyword; retain a literal first query named search.
    std::iter::once("search".to_owned())
        .chain(queries.iter().cloned())
        .collect()
}

/// Prints a finished answer to standard output and returns the exit code to use.
///
/// If the output cannot be written (for example the reader closed the pipe), the exit code is
/// 1, so the failure is not hidden behind a success code.
fn emit(outcome: Outcome) -> i32 {
    match writeln!(io::stdout().lock(), "{}", outcome.line) {
        Ok(()) => outcome.exit_code,
        Err(_) => 1,
    }
}

/// Prints a failure in the chosen style and returns its exit code.
fn fail(message: &str, code: i32, output: ErrorOutput) -> i32 {
    emit(output.failure(message, code))
}

fn run_transfer(i: &Invocation, targets: &[Target], file: Option<&Path>) -> Result<i32, String> {
    use migrate::transfer;
    let mut selection = vec![];
    let dry = i.dry_run || i.dry_run_json;
    if !dry && transfer::recover(&targets[1].resolved.index_path)? {
        return Ok(0);
    }
    let mut plan = transfer::plan(i, targets, &selection)?;
    if !dry && i.pattern.is_none() && i.regex.is_none() && !plan.source_index.remove.is_empty() {
        let rows = plan
            .base
            .skills
            .iter()
            .filter(|s| s.destination.is_some())
            .map(|s| migrate::ChecklistRow {
                name: s.name.clone(),
                agents: vec![s.source.clone()],
                class: s.class,
                label: s.source.clone(),
            })
            .collect();
        let Some(skipped) = checklist::run(rows).map_err(|e| e.to_string())? else {
            return Ok(cancel());
        };
        selection = skipped;
        plan = transfer::plan(i, targets, &selection)?;
    }
    if let Some(file) = file {
        let json = matches!(persist::format_for(file), persist::Format::Json);
        persist::write_content(file, &plan.render(json)).map_err(|e| e.message)?;
    }
    if dry {
        if file.is_none() {
            println!("{}", plan.render(i.dry_run_json))
        }
        return Ok(0);
    }
    println!("{}", plan.render(false));
    if plan.source_index.remove.is_empty() {
        return Ok(0);
    }
    match confirm_rebuild(
        &migrate_request(i),
        &plan.base,
        interactive(),
        ask_confirmation,
    ) {
        Ok(true) => {}
        Ok(false) => return Ok(cancel()),
        Err(e) => return Ok(fail(&e.message, e.exit_code, ErrorOutput::Text)),
    }
    if !i.no_confirm {
        if !interactive() {
            return Ok(fail(
                &t!(msg::MAIN_CONFIRM_TERMINAL_NEEDED),
                2,
                ErrorOutput::Text,
            ));
        }
        if !is_yes(
            &ask_confirmation(&t!(
                msg::MAIN_MOVE_INDEX,
                name = plan.source_index_name.as_str()
            ))
            .map_err(|e| e.message)?,
        ) {
            return Ok(cancel());
        }
    }
    transfer::execute(i, targets, &selection, &plan).map(|()| 0)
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
    fn the_english_catalogue_lists_y_and_yes_as_the_yes_words() {
        assert_eq!(yes_words(), ["y", "yes"]);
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
            ("Y", true),
            ("YES", true),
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
