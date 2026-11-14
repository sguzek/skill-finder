//! Append-only diagnostics and build warning counts for the skill indexer.

use chrono::{SecondsFormat, Utc};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

const MAX_LOG_BYTES: u64 = 10_485_760;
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

    /// Returns the log file path.
    pub fn path(&self) -> PathBuf {
        self.path.clone()
    }

    /// Appends one RFC3339 UTC record, rotating an oversized current log first.
    pub fn write(&self, severity: &str, path: Option<&str>, message: &str) -> Result<(), String> {
        if !matches!(severity, "INFO" | "WARN" | "ERROR") {
            return Err(format!(
                "Cannot write index log: severity {severity:?} is invalid; use INFO, WARN, or ERROR."
            ));
        }
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| io_error("create log directory", parent, &e))?;
        }
        self.rotate_if_needed()?;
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
            .map_err(|e| io_error("open log", &self.path, &e))?;
        file.write_all(record.as_bytes())
            .map_err(|e| io_error("write log", &self.path, &e))
    }

    /// Counts WARN records in the most recent build bracketed by BUILD START and BUILD COMPLETE.
    pub fn completed_warnings(&self) -> Result<usize, String> {
        let mut completed = None;
        let mut active = false;
        let mut warnings = 0usize;
        for path in self.log_paths() {
            let bytes = match fs::read(&path) {
                Ok(bytes) => bytes,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(io_error("read log", &path, &error)),
            };
            let text = String::from_utf8(bytes).map_err(|_| format!("Cannot read index log {}: it contains invalid UTF-8; inspect or replace the damaged log file.", path.display()))?;
            for line in text.lines() {
                if line.ends_with("[INFO] BUILD START") {
                    active = true;
                    warnings = 0;
                } else if active && line.ends_with("[INFO] BUILD COMPLETE") {
                    completed = Some(warnings);
                    active = false;
                } else if active && line.contains("[WARN]") {
                    warnings += 1;
                } else if active && line.ends_with("[INFO] BUILD FAILED") {
                    active = false;
                }
            }
        }
        Ok(completed.unwrap_or(0))
    }

    fn log_paths(&self) -> [PathBuf; 4] {
        [
            self.path.with_file_name("index.log.3"),
            self.path.with_file_name("index.log.2"),
            self.path.with_file_name("index.log.1"),
            self.path.clone(),
        ]
    }

    fn rotate_if_needed(&self) -> Result<(), String> {
        let size = match fs::metadata(&self.path) {
            Ok(metadata) => metadata.len(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(io_error("inspect log", &self.path, &error)),
        };
        if size <= MAX_LOG_BYTES {
            return Ok(());
        }
        let oldest = self.path.with_file_name(ROTATIONS[2]);
        remove_if_exists(&oldest)?;
        for index in (0..2).rev() {
            let source = self.path.with_file_name(ROTATIONS[index]);
            if source.exists() {
                let destination = self.path.with_file_name(ROTATIONS[index + 1]);
                remove_if_exists(&destination)?;
                fs::rename(&source, &destination)
                    .map_err(|e| io_error("rotate log", &source, &e))?;
            }
        }
        let first = self.path.with_file_name(ROTATIONS[0]);
        remove_if_exists(&first)?;
        fs::rename(&self.path, &first).map_err(|e| io_error("rotate log", &self.path, &e))
    }
}

/// Prints non-sensitive debug output only when `SKILL_INDEXER_DEBUG=1`.
pub fn debug(message: &str) {
    if std::env::var("SKILL_INDEXER_DEBUG").as_deref() == Ok("1") {
        println!("Debug: {message}");
    }
}

fn remove_if_exists(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_error("remove old log rotation", path, &error)),
    }
}

fn io_error(operation: &str, path: &Path, error: &io::Error) -> String {
    format!(
        "Cannot {operation} at {}: {error}; check the path and its permissions, then retry the indexer command.",
        path.display()
    )
}
