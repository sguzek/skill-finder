//! Finder process entry point: one request, one JSON line, no stderr.
use skill_finder::app::{self, Input, Outcome};
use std::io::{self, IsTerminal, Read, Write};

fn main() {
    // Panic payloads may contain caller data; the protocol uses a generic JSON error instead.
    std::panic::set_hook(Box::new(|_| {}));
    let outcome = std::panic::catch_unwind(run).unwrap_or_else(|_| {
        app::failure("The finder stopped because an internal dependency failed. Check the configuration and index, then retry the search.", 1)
    });
    let code = match writeln!(io::stdout().lock(), "{}", outcome.line) {
        Ok(()) => outcome.exit_code,
        Err(_) => 1,
    };
    std::process::exit(code);
}

fn run() -> Outcome {
    let binary = match std::env::current_exe() {
        Ok(path) => path,
        Err(_) => {
            return app::failure(
                "The finder cannot determine its executable location. Check that the executable is accessible, then run it again.",
                1,
            );
        }
    };
    let root = std::env::var("SKILLS_ROOT").ok();
    let config = match skill_finder::config::Config::load(&binary, root.as_deref()) {
        Ok(config) => config,
        Err(error) => return app::failure(&error, 1),
    };
    let (index, args) = match app::startup_args(std::env::args().skip(1).collect()) {
        Ok(parsed) => parsed,
        Err(error) => return app::failure(&error, 1),
    };
    if io::stdin().is_terminal() {
        return app::execute_at(&config, Input::Command(&args), index.as_deref());
    }
    let mut request = String::new();
    if io::stdin().read_to_string(&mut request).is_err() {
        return app::failure(
            "The request on standard input cannot be read as UTF-8 text. Send one UTF-8 JSON object with a query field.",
            0,
        );
    }
    app::execute_at(&config, Input::Json(&request), index.as_deref())
}
