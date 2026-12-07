//! Everything the indexer needs to build the skill index.
//!
//! The indexer finds skill folders, turns each skill into a vector (an embedding), and stores
//! the result in a SQLite file. The search side of the program only reads that file. This module
//! must not run searches, and it must never change a published index in place.
//!
//! Each sub-module has one job:
//! - `config`: reads and checks the indexer settings.
//! - `discovery`: finds skill folders and reads their text.
//! - `embed`: turns skill text into vectors.
//! - `database`: the SQLite schema and the reads and writes on it.
//! - `index`: the build steps that connect the other parts.
//! - `publication`: locks and the safe replacement of the finished index file.
//! - `logging` and `summary`: diagnostics for the person who runs the build.
pub mod config;
pub mod database;
pub mod discovery;
pub mod embed;
pub mod index;
pub mod logging;
pub use crate::preprocess;
pub mod publication;
pub mod summary;
