//! One executable for index maintenance, read-only search and standalone help.

mod checklist;

use skill_finder::{
    app::{self, Input, Outcome},
    cli::{self, Invocation, Operation, SkillScope},
    config::Config,
    help, listing, maintenance,
    migrate::{self, MigrateEnv, MigrateError, MigratePlan, MigrateRequest, persist},
    settings,
};
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    let code = std::panic::catch_unwind(run).unwrap_or_else(|_| {
        emit(app::failure(
            "The utility stopped because an internal dependency failed. Check the configuration and selected index, then retry the command.",
            1,
        ))
    });
    std::process::exit(code);
}

fn run() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = match args
        .first()
        .map(|word| help::resolve_command(word))
        .transpose()
    {
        Ok(command) => command.flatten(),
        Err(error) => return fail(&error, 2, false),
    };
    if help::requested(&args) {
        return emit(Outcome {
            line: help::render(help::topic(&args)),
            exit_code: 0,
        });
    }
    let search_output = !matches!(
        command,
        Some("build" | "rebuild" | "list" | "stats" | "migrate")
    );
    let redirected = !io::stdin().is_terminal();
    let invocation = match cli::parse(args, redirected) {
        Ok(invocation) => invocation,
        Err(error) => return fail(&error, 2, search_output),
    };
    if let Some(error) = terminal_requirement(&invocation) {
        return fail(error, 2, false);
    }
    let plan_file = match plan_file(&invocation) {
        Ok(file) => file,
        Err(error) => return fail(&error.message, error.exit_code, false),
    };
    let binary = match std::env::current_exe() {
        Ok(binary) => binary,
        Err(_) => {
            return fail(
                "The utility cannot determine its executable location. Check executable access and retry the command.",
                1,
                search_output,
            );
        }
    };
    let env_root = std::env::var("SKILL_ROOT").ok();
    let resolved = match settings::load(
        &binary,
        env_root.as_deref(),
        invocation.config.as_deref(),
        invocation.index.as_deref(),
    ) {
        Ok(resolved) => resolved,
        Err(error) => return fail(&error, 1, search_output),
    };
    execute(&invocation, &resolved, redirected, plan_file.as_deref())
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
) -> i32 {
    if invocation.operation == Operation::Search {
        return execute_search(invocation, resolved, redirected);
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
    match invocation.operation {
        Operation::Build => {
            seed_agents(invocation, resolved);
            maintenance::build(resolved, &overrides, false, invocation.summary)
        }
        Operation::Rebuild => {
            seed_agents(invocation, resolved);
            maintenance::build(resolved, &overrides, true, invocation.summary)
        }
        Operation::List => listing::list(
            resolved,
            invocation.scope == Some(SkillScope::RootOnly),
            invocation.verbose,
            invocation.pattern.as_deref(),
            invocation.regex.as_deref(),
            invocation.agents.first().map(String::as_str),
        ),
        Operation::Stats => {
            maintenance::stats(resolved, invocation.agents.first().map(String::as_str))
        }
        Operation::Migrate | Operation::Search => {
            unreachable!("search and migrate are dispatched before maintenance")
        }
    }
}

/// Write the default agent registry seed when it is missing; a failure is only a warning.
fn seed_agents(invocation: &Invocation, resolved: &settings::Resolved) {
    if let Err(error) = migrate::seed_agents_if_missing(resolved, invocation.config.as_deref()) {
        println!("Warning: the default agent list was not saved to the configuration. {error}");
    }
}

/// The reason a real `migrate` run cannot start without a terminal, checked before any read.
fn terminal_requirement(invocation: &Invocation) -> Option<&'static str> {
    if invocation.operation != Operation::Migrate || invocation.dry_run || invocation.dry_run_json {
        return None;
    }
    if invocation.regex.is_some() || interactive() {
        return None;
    }
    Some(
        "Migrate needs a terminal to show its checklist, and redirected input is never read. Run it in a terminal, or add --regex PATTERN to select skills by name, or add --dry-run to preview the plan.",
    )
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
        regex: invocation.regex.clone(),
        exclude: invocation.exclude,
        dry_run: invocation.dry_run || invocation.dry_run_json,
        no_confirm: invocation.no_confirm,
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
        println!("Cancelled. Nothing was changed.");
        return Ok(0);
    }
    let plan = migrate::plan(request, resolved, env)?;
    if let Some(file) = plan_file {
        save_plan(&plan, file)?;
    }
    let moves = plan.totals.move_global + plan.totals.move_scope;
    let folders = moves + plan.totals.remove_duplicate;
    if !request.no_confirm && !confirm(moves, folders)? {
        println!("Cancelled. Nothing was changed.");
        return Ok(0);
    }
    let report = migrate::execute(&plan, resolved, env)?;
    print!("{}", migrate::render_report(&plan, &report));
    Ok(report.exit_code)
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
fn confirm(moves: usize, folders: usize) -> Result<bool, MigrateError> {
    if !interactive() {
        return Err(MigrateError::new(
            2,
            "Migrate needs a terminal to ask for confirmation. Run it in a terminal, or add --no-confirm.",
        ));
    }
    print!("Move {moves} skills and remove {folders} folders from the agent folders? [y/N] ");
    let _ = io::stdout().flush();
    let mut answer = String::new();
    io::stdin()
        .read_line(&mut answer)
        .map_err(|error| MigrateError::new(1, format!("The answer could not be read: {error}.")))?;
    Ok(is_yes(&answer))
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

fn execute_search(invocation: &Invocation, resolved: &settings::Resolved, redirected: bool) -> i32 {
    let mut config = match Config::from_settings(resolved) {
        Ok(config) => config,
        Err(error) => return emit(app::failure(&error, 1)),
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

fn fail(message: &str, code: i32, search_output: bool) -> i32 {
    if search_output {
        return emit(app::failure(message, code));
    }
    emit(Outcome {
        line: format!("Failed: {message}"),
        exit_code: code,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Invocation {
        cli::parse(args.iter().map(|arg| (*arg).to_owned()).collect(), true).unwrap()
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
    fn literal_search_survives_dispatch() {
        // Command selection and legacy request parsing must consume only one command keyword.
        let invocation = cli::parse(vec!["search".into(), "search".into()], false).unwrap();
        let arguments = search_arguments(&invocation.search_args);
        let batch = skill_finder::protocol::parse_command_batch(&arguments, 5).unwrap();
        assert_eq!(batch.requests[0].query, "search");
    }
}
