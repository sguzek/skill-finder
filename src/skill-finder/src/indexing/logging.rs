//! The indexer's log file: one place where a build records what went wrong and why.
//!
//! The console shows only short messages. Details for each broken or failed skill go to
//! `index.log` in the index's state folder, so the user can read them later. The log is append-only
//! and has a size limit, so it cannot fill the disk. The `stats` command reads the same file to
//! report the warnings of the last completed build.
//!
//! This module only writes and reads log text. It must not decide what counts as a warning.

use crate::i18n::{msg, t};
use chrono::{SecondsFormat, Utc};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Size at which the current log moves to an archive. About 10 MiB.
const MAX_LOG_BYTES: u64 = 10_485_760;
/// Archive names, newest first. With the current log, at most four files exist.
const ROTATIONS: [&str; 3] = ["index.log.1", "index.log.2", "index.log.3"];

/// Writes timestamped indexer diagnostics and reads warnings from the last completed build.
pub struct Logger {
    path: PathBuf,
}

impl Logger {
    /// Creates a logger for `{data}/index.log`.
    pub fn new(data: &Path) -> Self {
        Self {
            path: data.join("index.log"),
        }
    }

    /// Use the configured file, or suppress all file access.
    pub fn selected(path: Option<&Path>) -> Self {
        Self {
            path: path.unwrap_or(Path::new("")).to_owned(),
        }
    }
    /// Whether diagnostics can be written to a file.
    pub fn enabled(&self) -> bool {
        !self.path.as_os_str().is_empty()
    }
    fn archive(&self, index: usize) -> PathBuf {
        if self.path.ends_with("index.log") {
            return self.path.with_file_name(ROTATIONS[index]);
        }
        let mut name = self.path.file_stem().unwrap_or_default().to_owned();
        name.push(format!("-{}", index + 1));
        if let Some(ext) = self.path.extension() {
            name.push(".");
            name.push(ext);
        }
        self.path.with_file_name(name)
    }
    /// Returns the log file path.
    pub fn path(&self) -> PathBuf {
        self.path.clone()
    }

    /// Appends one RFC3339 UTC record, rotating an oversized current log first.
    pub fn write(&self, severity: &str, path: Option<&str>, message: &str) -> Result<(), String> {
        if !self.enabled() {
            return Ok(());
        }
        if !matches!(severity, "INFO" | "WARN" | "ERROR") {
            return Err(t!(
                msg::INDEXING_LOGGING_INVALID_SEVERITY,
                severity = format!("{severity:?}")
            ));
        }
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| io_error(msg::INDEXING_LOGGING_OP_CREATE_DIRECTORY, parent, &e))?;
        }
        self.rotate_if_needed()?;
        self.append(severity, path, message)
    }

    /// Append the contention warning without rotating a log another writer owns.
    ///
    /// A build that lost the lock race must not rename the log: the winning build is writing it.
    /// A failed write is ignored because the caller is already stopping with a clearer error.
    pub(crate) fn write_lock_warning(&self, message: &str) {
        if !self.enabled() {
            return;
        }
        let _ = self.append("WARN", None, message);
    }

    /// Write one line at the end of the log, creating the file if needed.
    fn append(&self, severity: &str, path: Option<&str>, message: &str) -> Result<(), String> {
        let timestamp = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let record = match path {
            Some(skill_path) => format!("{timestamp} [{severity}] {skill_path}: {message}\n"),
            None => format!("{timestamp} [{severity}] {message}\n"),
        };
        use std::io::Write;
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(|e| io_error(msg::INDEXING_LOGGING_OP_OPEN, &self.path, &e))?;
        file.write_all(record.as_bytes())
            .map_err(|e| io_error(msg::INDEXING_LOGGING_OP_WRITE, &self.path, &e))
    }

    /// Counts WARN records in the most recent build bracketed by BUILD START and BUILD COMPLETE.
    ///
    /// A build that failed or is still running does not count, because the published index
    /// comes from the last build that completed. Archives are read oldest first so that a build
    /// split by a rotation is still counted whole.
    pub fn completed_warnings(&self) -> Result<usize, String> {
        if !self.enabled() {
            return Ok(0);
        }
        let mut scan = BuildScan::default();
        for path in self.log_paths() {
            let Some(text) = read_log_text(&path)? else {
                continue;
            };
            for line in text.lines() {
                scan.apply(line);
            }
        }
        Ok(scan.completed.unwrap_or(0))
    }

    /// The four log files, oldest first, so lines are read in the order they were written.
    fn log_paths(&self) -> [PathBuf; 4] {
        [
            self.archive(2),
            self.archive(1),
            self.archive(0),
            self.path.clone(),
        ]
    }

    /// Start a new log file when the current one is over the size limit.
    fn rotate_if_needed(&self) -> Result<(), String> {
        let Some(size) = self.current_size()? else {
            return Ok(());
        };
        if size <= MAX_LOG_BYTES {
            return Ok(());
        }
        self.rotate()
    }

    /// Size of the current log in bytes; `None` when the log does not exist yet.
    fn current_size(&self) -> Result<Option<u64>, String> {
        match fs::metadata(&self.path) {
            Ok(metadata) => Ok(Some(metadata.len())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(io_error(
                msg::INDEXING_LOGGING_OP_INSPECT,
                &self.path,
                &error,
            )),
        }
    }

    /// Drops the oldest archive, moves each newer archive one slot older, and moves the current
    /// log to the first slot.
    fn rotate(&self) -> Result<(), String> {
        let oldest = self.archive(2);
        remove_if_exists(&oldest)?;
        for index in (0..2).rev() {
            self.shift_rotation(index)?;
        }
        let first = self.archive(0);
        remove_if_exists(&first)?;
        fs::rename(&self.path, &first)
            .map_err(|e| io_error(msg::INDEXING_LOGGING_OP_ROTATE, &self.path, &e))
    }

    /// Moves archive `index` one slot older when it exists.
    fn shift_rotation(&self, index: usize) -> Result<(), String> {
        let source = self.archive(index);
        if !source.exists() {
            return Ok(());
        }
        let destination = self.archive(index + 1);
        remove_if_exists(&destination)?;
        fs::rename(&source, &destination)
            .map_err(|e| io_error(msg::INDEXING_LOGGING_OP_ROTATE, &source, &e))
    }
}

/// Reads one log file as text; `None` when the file does not exist.
fn read_log_text(path: &Path) -> Result<Option<String>, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(io_error(msg::INDEXING_LOGGING_OP_READ, path, &error)),
    };
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| t!(msg::INDEXING_LOGGING_INVALID_UTF8, path = path.display()))
}

/// Tracks the build markers while the log lines are read in order.
#[derive(Default)]
struct BuildScan {
    /// Warning count of the last build that completed.
    completed: Option<usize>,
    /// Whether a build has started and not yet completed or failed.
    active: bool,
    /// WARN records seen in the active build.
    warnings: usize,
}

impl BuildScan {
    /// Applies one log line: a start resets the count, other markers apply only inside a build.
    fn apply(&mut self, line: &str) {
        if line.ends_with("[INFO] BUILD START") {
            self.active = true;
            self.warnings = 0;
        } else if self.active {
            self.apply_inside_build(line);
        }
    }

    /// Applies one line that is read while a build is active.
    fn apply_inside_build(&mut self, line: &str) {
        if line.ends_with("[INFO] BUILD COMPLETE") {
            self.completed = Some(self.warnings);
            self.active = false;
        } else if line.contains("[WARN]") {
            self.warnings += 1;
        } else if line.ends_with("[INFO] BUILD FAILED") {
            self.active = false;
        }
    }
}

// Debug text goes to the console only when the user asks for it. It must contain nothing
// sensitive.
/// Prints non-sensitive debug output only when `SKILL_INDEXER_DEBUG=1`.
pub fn debug(message: &str) {
    if std::env::var("SKILL_INDEXER_DEBUG").as_deref() == Ok("1") {
        println!("{}", t!(msg::INDEXING_LOGGING_DEBUG, message = message));
    }
}

/// Delete a file. A file that is already gone counts as success, because the aim is "not there".
fn remove_if_exists(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_error(
            msg::INDEXING_LOGGING_OP_REMOVE_ROTATION,
            path,
            &error,
        )),
    }
}

/// `operation_id` is the message id of the operation name, translated as a whole.
fn io_error(operation_id: &str, path: &Path, error: &io::Error) -> String {
    t!(
        msg::INDEXING_LOGGING_IO_ERROR,
        operation = t!(operation_id),
        path = path.display(),
        error = error.to_string()
    )
}
