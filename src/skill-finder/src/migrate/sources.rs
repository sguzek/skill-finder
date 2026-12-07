//! Resolution and validation of directories selected with --skill-source.
//!
//! An explicit source skips the agent registry. The user names the folder that directly holds
//! the skill folders. All sources are checked together, before any change, so that one bad
//! value or one overlap stops the whole run with exit code 2 even when other values are fine.
//! The rules are in the migrate contract, "Explicit source folders".
//!
//! It only reads. It must not change any folder.

use super::{MigrateEnv, MigrateError, paths};
use crate::i18n::{msg, t};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Resolve every value to a real folder and reject overlaps.
///
/// Each source is also compared with the sources before it, so a duplicate or a nested pair
/// fails. A source inside another one would be moved twice or moved into itself.
pub(super) fn resolve(
    values: &[PathBuf],
    root: &Path,
    env: &dyn MigrateEnv,
) -> Result<Vec<PathBuf>, MigrateError> {
    let mut sources = Vec::with_capacity(values.len());
    for value in values {
        let folder = resolve_one(value, env)?;
        reject_overlap(&folder, root, &sources)?;
        sources.push(folder);
    }
    Ok(sources)
}

/// Resolve one value: expand `~/` and `$HOME/`, make it a real absolute folder and refuse the
/// `skill-finder` bootstrap folder and folders that need administrator rights.
fn resolve_one(value: &Path, env: &dyn MigrateEnv) -> Result<PathBuf, MigrateError> {
    let expanded = expand_home(value, env).ok_or_else(|| invalid_source(value))?;
    let folder = expanded.canonicalize().map_err(|_| invalid_source(value))?;
    let folder = paths::strip_verbatim(&folder);
    if folder
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("skill-finder"))
    {
        return Err(MigrateError::new(
            2,
            t!(
                msg::MIGRATE_SOURCES_BOOTSTRAP,
                path = paths::display(&folder)
            ),
        ));
    }
    if administrator_folder(&folder, env) {
        return Err(MigrateError::new(
            2,
            t!(
                msg::MIGRATE_SOURCES_ADMINISTRATOR,
                path = paths::display(&folder)
            ),
        ));
    }
    fs::read_dir(&folder).map_err(|_| invalid_source(&folder))?;
    Ok(folder)
}

/// The error for a value that is missing, unreadable or not a folder.
fn invalid_source(path: &Path) -> MigrateError {
    MigrateError::new(
        2,
        t!(msg::MIGRATE_SOURCES_INVALID, path = paths::display(path)),
    )
}

/// The spellings of the home folder that the program expands itself, when a shell passed them
/// on unchanged (for example from single quotes). Windows also accepts backslashes.
#[cfg(windows)]
const HOME_PREFIXES: &[&str] = &["~/", "$HOME/", "~\\", "$HOME\\"];
#[cfg(not(windows))]
const HOME_PREFIXES: &[&str] = &["~/", "$HOME/"];

/// Replace a leading home prefix with the profile folder. `None` when the value is empty, when
/// no profile folder is known, or when the rest would name another drive.
fn expand_home(value: &Path, env: &dyn MigrateEnv) -> Option<PathBuf> {
    let text = value.to_str().filter(|text| !text.is_empty())?;
    let Some(suffix) = HOME_PREFIXES
        .iter()
        .find_map(|prefix| text.strip_prefix(prefix))
    else {
        return Some(value.to_path_buf());
    };
    let suffix = Path::new(suffix.trim_start_matches(std::path::is_separator));
    if matches!(
        suffix.components().next(),
        Some(std::path::Component::Prefix(_))
    ) {
        return None;
    }
    env.profile_dir().map(|home| home.join(suffix))
}

/// True when the folder is, or contains, a system-wide skill folder that needs administrator
/// rights. The registry contract excludes these folders, and the exclusion also applies here.
fn administrator_folder(path: &Path, env: &dyn MigrateEnv) -> bool {
    if cfg!(windows) {
        return env.var("ProgramData").is_some_and(|base| {
            let protected = PathBuf::from(base).join("Windsurf").join("skills");
            overlaps(path, &protected)
        });
    }
    overlaps(path, Path::new("/etc/codex/skills"))
}

/// True when one folder is the other or lies inside it.
fn overlaps(a: &Path, b: &Path) -> bool {
    paths::inside(a, b) || paths::inside(b, a)
}

/// Refuse a folder that overlaps the skills root or an earlier source.
fn reject_overlap(folder: &Path, root: &Path, earlier: &[PathBuf]) -> Result<(), MigrateError> {
    let other = std::iter::once(root)
        .chain(earlier.iter().map(PathBuf::as_path))
        .find(|other| overlaps(folder, other));
    if let Some(other) = other {
        return Err(MigrateError::new(
            2,
            t!(
                msg::MIGRATE_SOURCES_OVERLAP,
                path = paths::display(folder),
                other = paths::display(other)
            ),
        ));
    }
    Ok(())
}
