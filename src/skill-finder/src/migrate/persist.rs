//! `--persist-plan`: where the plan file goes, its format, and writing it safely.

use super::{MigrateError, MigratePlan, paths, render_text};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// File name used when the user gives no file name.
pub const DEFAULT_NAME: &str = "skill-finder.plan.json";

/// Format of a saved plan, chosen by the file extension.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Format {
    /// The JSON report, indented for reading.
    Json,
    /// The staged text report.
    Text,
}

/// A problem with the plan file location.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PersistError {
    /// Process exit code: 2 for a missing folder, 1 for a location that cannot be written.
    pub exit_code: i32,
    /// Plain, actionable message that names the full path.
    pub message: String,
}

impl From<PersistError> for MigrateError {
    fn from(error: PersistError) -> Self {
        MigrateError::new(error.exit_code, error.message)
    }
}

fn missing_folder(folder: &Path) -> PersistError {
    PersistError {
        exit_code: 2,
        message: format!(
            "Output folder {} does not exist. Create it or choose another --persist-plan location.",
            paths::display(folder)
        ),
    }
}

fn not_writeable(file: &Path) -> PersistError {
    PersistError {
        exit_code: 1,
        message: format!(
            "Output location {} is not writeable. Choose another location with --persist-plan PATH.",
            paths::display(file)
        ),
    }
}

/// Turn what the user typed into the full path of the plan file.
///
/// Order: no location; an existing folder or a trailing separator (default name inside);
/// a name without an extension (`.json` is added); any other name as given. The folder that
/// holds the file must exist.
pub fn resolve(arg: Option<&Path>, cwd: &Path) -> Result<PathBuf, PersistError> {
    let Some(arg) = arg else {
        return Ok(cwd.join(DEFAULT_NAME));
    };
    let typed = arg.to_string_lossy();
    let trailing = typed.ends_with('/') || typed.ends_with('\\');
    let joined = if arg.is_absolute() {
        arg.to_path_buf()
    } else {
        cwd.join(arg)
    };
    let full: PathBuf = joined.components().collect();
    if trailing || full.is_dir() {
        return in_folder(&full);
    }
    let file = if full.extension().is_none() {
        let mut name = full.clone().into_os_string();
        name.push(".json");
        PathBuf::from(name)
    } else {
        full
    };
    let folder = file.parent().map(Path::to_path_buf).unwrap_or_default();
    if !folder.is_dir() {
        return Err(missing_folder(&folder));
    }
    Ok(file)
}

fn in_folder(folder: &Path) -> Result<PathBuf, PersistError> {
    if !folder.is_dir() {
        return Err(missing_folder(folder));
    }
    Ok(folder.join(DEFAULT_NAME))
}

/// Check, before anything else happens, that the plan file can be written.
///
/// Creates and removes a small temporary file in the folder. An existing plan file is only
/// opened for writing without changing it.
pub fn check_writable(file: &Path) -> Result<(), PersistError> {
    let folder = file.parent().unwrap_or_else(|| Path::new("."));
    let probe = folder.join(format!(".skill-finder-probe-{}.tmp", std::process::id()));
    let created = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe);
    if created.is_err() {
        return Err(not_writeable(file));
    }
    drop(created);
    let _ = fs::remove_file(&probe);
    if file.is_dir() {
        return Err(not_writeable(file));
    }
    if file.exists() && fs::OpenOptions::new().write(true).open(file).is_err() {
        return Err(not_writeable(file));
    }
    Ok(())
}

/// The format a file name asks for: `.txt`, `.text` and `.md` give text; everything else JSON.
pub fn format_for(file: &Path) -> Format {
    let extension = file
        .extension()
        .map(|value| value.to_string_lossy().to_ascii_lowercase());
    match extension.as_deref() {
        Some("txt" | "text" | "md") => Format::Text,
        _ => Format::Json,
    }
}

/// Write the plan atomically: a temporary file in the same folder, then a rename.
pub fn write(plan: &MigratePlan, file: &Path) -> Result<(), PersistError> {
    let content = match format_for(file) {
        Format::Text => render_text(plan),
        Format::Json => {
            let mut text = serde_json::to_string_pretty(plan).map_err(|_| not_writeable(file))?;
            text.push('\n');
            text
        }
    };
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let temporary = file.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let written = fs::File::create(&temporary).and_then(|mut handle| {
        handle.write_all(content.as_bytes())?;
        handle.sync_all()
    });
    if written.is_err() || fs::rename(&temporary, file).is_err() {
        let _ = fs::remove_file(&temporary);
        return Err(not_writeable(file));
    }
    Ok(())
}
