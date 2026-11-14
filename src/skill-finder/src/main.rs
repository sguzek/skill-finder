//! One executable for index maintenance, read-only search and standalone help.

use skill_finder::{
    app::{self, Input, Outcome},
    cli::{self, Invocation, Operation},
    config::Config,
    help, maintenance, settings,
};
use std::io::{self, IsTerminal, Read, Write};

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
    if help::requested(&args) {
        return emit(Outcome {
            line: help::render(help::topic(&args)),
            exit_code: 0,
        });
    }
    let search_output = !matches!(
        args.first().map(String::as_str),
        Some("build" | "rebuild" | "stats" | "list-model")
    );
    let redirected = !io::stdin().is_terminal();
    let invocation = match cli::parse(args, redirected) {
        Ok(invocation) => invocation,
        Err(error) => return fail(&error, 2, search_output),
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
    execute(&invocation, &resolved, redirected)
}

fn execute(invocation: &Invocation, resolved: &settings::Resolved, redirected: bool) -> i32 {
    if invocation.operation == Operation::Search {
        return execute_search(invocation, resolved, redirected);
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
        Operation::Build => maintenance::build(resolved, &overrides, false, invocation.summary),
        Operation::Rebuild => maintenance::build(resolved, &overrides, true, invocation.summary),
        Operation::Stats => maintenance::stats(resolved),
        Operation::ListModel => maintenance::list_models(resolved),
        Operation::Search => unreachable!("search is dispatched before maintenance"),
    }
}

fn execute_search(invocation: &Invocation, resolved: &settings::Resolved, redirected: bool) -> i32 {
    let config = match Config::from_settings(resolved) {
        Ok(config) => config,
        Err(error) => return emit(app::failure(&error, 1)),
    };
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

    #[test]
    fn literal_search_survives_dispatch() {
        // Command selection and legacy request parsing must consume only one command keyword.
        let invocation = cli::parse(vec!["search".into(), "search".into()], false).unwrap();
        let arguments = search_arguments(&invocation.search_args);
        let batch = skill_finder::protocol::parse_command_batch(&arguments, 5).unwrap();
        assert_eq!(batch.requests[0].query, "search");
    }
}
