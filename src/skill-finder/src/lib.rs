//! Skill indexing and read-only search in one application.
//!
//! This is the library half of the `skill-finder` crate. The program has two parts: a thin
//! binary (`main.rs`) that reads the command line and talks to the terminal, and this
//! library, which holds all the real logic. The split keeps the logic testable without
//! starting a process, and it lets tests call the same functions that the program calls.
//!
//! The modules fall in three rough groups:
//! - Reading a request and answering it: `cli`, `help`, `protocol`, `errors`, `i18n`, `app`.
//! - Changing the index or the skill folders: `indexing`, `maintenance`, `migrate`.
//! - Reading a published index: `snapshot`, `search`, `listing`, `database`.
//!
//! Search must never change the index or the files on disk. Only `build`, `rebuild` and
//! `migrate` may write.

// Clippy (the Rust style checker) warns when a function has too many branches. The rule is
// off in tests, where long checks are fine. It keeps the program code in small steps.
#![cfg_attr(not(test), warn(clippy::cognitive_complexity))]
pub mod agent;
pub mod app;
pub mod cli;
pub mod config;
pub mod database;
pub mod embed;
mod encoder;
pub mod errors;
pub mod help;
pub mod i18n;
pub mod indexing;
pub mod listing;
pub mod maintenance;
pub mod migrate;
pub mod preprocess;
pub mod protocol;
pub mod search;
pub mod settings;
pub mod snapshot;
