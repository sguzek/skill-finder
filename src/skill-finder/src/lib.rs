//! Skill indexing and read-only search in one application.
#![cfg_attr(not(test), warn(clippy::cognitive_complexity))]
pub mod agent;
pub mod app;
pub mod cli;
pub mod config;
pub mod database;
pub mod embed;
pub mod errors;
mod granite;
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
