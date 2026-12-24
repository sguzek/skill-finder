//! `--persist-plan`: where the plan file goes, its format, and writing it safely.
//!
//! A saved plan lets a person or a tool review a plan later, even for a run that was cancelled
//! or that failed. The rules for the location and the format are in the migrate contract,
//! section "Saving the plan".
//!
//! The location is checked early, before the checklist and before planning, so that a bad
//! path fails at once and not after the user has answered questions. The write is atomic, so
//! a reader never sees a half-written file. This module must not create folders and must not
//! change an existing plan file during the early check.

use super::{MigrateError, MigratePlan, paths, render_text};
use crate::i18n::{msg, t};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// File name used when the user gives no file name, or gives only a folder.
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
///
/// It has its own type because the two failures have different codes: a missing folder is a
/// mistake in the arguments (2), and a location that cannot be written is a failure of the
/// environment (1).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PersistError {
    /// Process exit code: 2 for a missing folder, 1 for a location that cannot be written.
    pub exit_code: i32,
    /// Plain, actionable message that names the full path.
    pub message: String,
}

/// Lets the caller use `?` and return the same error type as the rest of `migrate`.
impl From<PersistError> for MigrateError {
    fn from(error: PersistError) -> Self {
        MigrateError::new(error.exit_code, error.message)
    }
}

/// The error for a folder that does not exist. `migrate` never creates it.
fn missing_folder(folder: &Path) -> PersistError {
    PersistError {
        exit_code: 2,
        message: t!(
            msg::MIGRATE_PERSIST_MISSING_FOLDER,
            path = paths::display(folder)
        ),
    }
}

/// The error for a location that cannot be written. It names the file, as the contract asks.
fn not_writeable(file: &Path) -> PersistError {
    PersistError {
        exit_code: 1,
        message: t!(
            msg::MIGRATE_PERSIST_NOT_WRITEABLE,
            path = paths::display(file)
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
    let full = full_path(arg, cwd);
    if is_folder_request(arg, &full) {
        return in_folder(&full);
    }
    let file = with_json_extension(full);
    let folder = file.parent().map(Path::to_path_buf).unwrap_or_default();
    if !folder.is_dir() {
        return Err(missing_folder(&folder));
    }
    Ok(file)
}

/// The typed location made full: relative locations join the current folder; `.` parts drop out.
fn full_path(arg: &Path, cwd: &Path) -> PathBuf {
    let joined = if arg.is_absolute() {
        arg.to_path_buf()
    } else {
        cwd.join(arg)
    };
    joined.components().collect()
}

/// True when the typed text ends with a separator, or the full location is an existing folder.
fn is_folder_request(arg: &Path, full: &Path) -> bool {
    let typed = arg.to_string_lossy();
    let trailing = typed.ends_with('/') || typed.ends_with('\\');
    trailing || full.is_dir()
}

/// Adds `.json` to a location that has no extension; any other location is returned unchanged.
fn with_json_extension(full: PathBuf) -> PathBuf {
    if full.extension().is_none() {
        let mut name = full.into_os_string();
        name.push(".json");
        PathBuf::from(name)
    } else {
        full
    }
}

/// The default file name inside an existing folder.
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
    if !probe_folder_writable(folder) || file.is_dir() || existing_file_is_locked(file) {
        return Err(not_writeable(file));
    }
    Ok(())
}

/// True when a temporary file can be created in the folder. The probe file is removed again.
fn probe_folder_writable(folder: &Path) -> bool {
    let probe = folder.join(format!(".skill-finder-probe-{}.tmp", std::process::id()));
    let created = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe);
    if created.is_err() {
        return false;
    }
    drop(created);
    let _ = fs::remove_file(&probe);
    true
}

/// True when the file exists but cannot be opened for writing.
fn existing_file_is_locked(file: &Path) -> bool {
    file.exists() && fs::OpenOptions::new().write(true).open(file).is_err()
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
///
/// The temporary file is in the same folder so that the rename stays on one disk and is atomic.
/// An old plan file is replaced only when the new one is complete. A failure removes the
/// temporary file and leaves the old file as it was.
pub fn write(plan: &MigratePlan, file: &Path) -> Result<(), PersistError> {
    let content = match format_for(file) {
        Format::Text => render_text(plan),
        Format::Json => {
            let mut text = serde_json::to_string_pretty(plan).map_err(|_| not_writeable(file))?;
            text.push('\n');
            text
        }
    };
    write_content(file, &content)
}
/// Save rendered plan content atomically.
pub fn write_content(file: &Path, content: &str) -> Result<(), PersistError> {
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

#[cfg(test)]
mod refactor_tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn full_path_joins_a_relative_location_to_the_current_folder_and_drops_dot_parts() {
        let cwd = Path::new("base");
        assert_eq!(
            full_path(Path::new("a/./b"), cwd),
            Path::new("base").join("a").join("b")
        );
    }

    #[test]
    fn full_path_keeps_an_absolute_location_and_ignores_the_current_folder() {
        let tmp = TempDir::new().unwrap();
        let target = tmp.path().join("x.json");
        assert_eq!(full_path(&target, Path::new("elsewhere")), target);
    }

    #[test]
    fn a_trailing_separator_makes_a_folder_request_even_when_the_folder_is_missing() {
        assert!(is_folder_request(
            Path::new("missing/"),
            Path::new("missing")
        ));
        assert!(is_folder_request(
            Path::new("missing\\"),
            Path::new("missing")
        ));
    }

    #[test]
    fn an_existing_folder_without_a_separator_is_a_folder_request() {
        let tmp = TempDir::new().unwrap();
        assert!(is_folder_request(Path::new("plan"), tmp.path()));
    }

    #[test]
    fn a_missing_name_without_a_separator_is_not_a_folder_request() {
        let tmp = TempDir::new().unwrap();
        assert!(!is_folder_request(
            Path::new("nothere"),
            &tmp.path().join("nothere")
        ));
    }

    #[test]
    fn a_name_without_an_extension_gets_json_and_a_name_with_one_is_kept() {
        assert_eq!(
            with_json_extension(PathBuf::from("plan")),
            PathBuf::from("plan.json")
        );
        assert_eq!(
            with_json_extension(PathBuf::from("a.txt")),
            PathBuf::from("a.txt")
        );
    }

    #[test]
    fn the_probe_is_writable_in_an_ordinary_folder_and_leaves_nothing_behind() {
        let tmp = TempDir::new().unwrap();
        assert!(probe_folder_writable(tmp.path()));
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
    }

    #[test]
    fn the_probe_fails_for_a_missing_folder() {
        let tmp = TempDir::new().unwrap();
        assert!(!probe_folder_writable(&tmp.path().join("missing")));
    }

    #[test]
    fn a_missing_file_is_not_locked() {
        let tmp = TempDir::new().unwrap();
        assert!(!existing_file_is_locked(&tmp.path().join("missing.json")));
    }

    #[test]
    fn a_read_only_existing_file_is_locked() {
        let tmp = TempDir::new().unwrap();
        let file = tmp.path().join("plan.json");
        fs::write(&file, "x").unwrap();
        let mut permissions = fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&file, permissions).unwrap();
        assert!(existing_file_is_locked(&file));
        let mut permissions = fs::metadata(&file).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        fs::set_permissions(&file, permissions).unwrap();
    }

    #[test]
    fn a_folder_given_as_the_plan_file_is_not_writeable_with_exit_one() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path().join("plan.json");
        fs::create_dir(&dir).unwrap();
        let error = check_writable(&dir).unwrap_err();
        assert_eq!(error.exit_code, 1);
        assert_eq!(
            error.message,
            format!(
                "Output location {} is not writeable. Choose another location with --persist-plan PATH.",
                dir.display()
            )
        );
    }
}
