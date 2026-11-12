//! Process entry point for the skill indexer command line.

use std::process;

/// Runs the indexer command and exits with its status code.
fn main() {
    process::exit(skill_indexer::commands::run(std::env::args().skip(1)));
}
