//! Resolution and validation of directories selected with --skill-source.

use super::{MigrateEnv, MigrateError, paths};
use std::{
    fs,
    path::{Path, PathBuf},
};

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
            format!(
                "The --skill-source path {} selects the skill-finder bootstrap. Select the containing skills directory.",
                paths::display(&folder)
            ),
        ));
    }
    if administrator_folder(&folder, env) {
        return Err(MigrateError::new(
            2,
            format!(
                "The --skill-source path {} selects an administrator skills folder. Supply an existing readable user skill directory.",
                paths::display(&folder)
            ),
        ));
    }
    fs::read_dir(&folder).map_err(|_| invalid_source(&folder))?;
    Ok(folder)
}

fn invalid_source(path: &Path) -> MigrateError {
    MigrateError::new(
        2,
        format!(
            "Cannot use --skill-source {}. Supply an existing readable skill directory.",
            paths::display(path)
        ),
    )
}

#[cfg(windows)]
const HOME_PREFIXES: &[&str] = &["~/", "$HOME/", "~\\", "$HOME\\"];
#[cfg(not(windows))]
const HOME_PREFIXES: &[&str] = &["~/", "$HOME/"];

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

fn administrator_folder(path: &Path, env: &dyn MigrateEnv) -> bool {
    if cfg!(windows) {
        return env.var("ProgramData").is_some_and(|base| {
            let protected = PathBuf::from(base).join("Windsurf").join("skills");
            overlaps(path, &protected)
        });
    }
    overlaps(path, Path::new("/etc/codex/skills"))
}

fn overlaps(a: &Path, b: &Path) -> bool {
    paths::inside(a, b) || paths::inside(b, a)
}

fn reject_overlap(folder: &Path, root: &Path, earlier: &[PathBuf]) -> Result<(), MigrateError> {
    let other = std::iter::once(root)
        .chain(earlier.iter().map(PathBuf::as_path))
        .find(|other| overlaps(folder, other));
    if let Some(other) = other {
        return Err(MigrateError::new(
            2,
            format!(
                "The --skill-source folder {} overlaps {}. Choose separate source and destination folders.",
                paths::display(folder),
                paths::display(other)
            ),
        ));
    }
    Ok(())
}
