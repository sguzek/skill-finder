//! Locking and atomic publication of the selected SQLite index.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::Path;

#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;

#[cfg(windows)]
const FILE_SHARE_WRITE: u32 = 0x0000_0002;
#[cfg(windows)]
const FILE_SHARE_READ: u32 = 0x0000_0001;

const WORK_PREFIX: &str = ".publication-";
const WORK_ID_LEN: usize = 8;

/// Why a destination or model-cache lock could not be taken.
#[derive(Debug)]
pub enum LockError {
    /// Another process or file handle is holding the lock.
    Busy(String),
    /// The lock could not be opened or the file system could not lock it.
    Other(String),
}

impl std::fmt::Display for LockError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Busy(message) | Self::Other(message) => formatter.write_str(message),
        }
    }
}

/// Owns the exclusive publication lock until dropped.
#[derive(Debug)]
pub struct IndexLock {
    _file: File,
}

impl IndexLock {
    /// Try to acquire the OS lock at {data}/.lock without waiting.
    pub fn try_acquire(data: &Path) -> Result<Self, LockError> {
        lock_with(data, crate::errors::index_lock_busy)
    }
}

fn lock_with(data: &Path, busy_message: fn(&Path) -> String) -> Result<IndexLock, LockError> {
    fs::create_dir_all(data).map_err(|error| LockError::Other(path_error(data, error)))?;
    let path = data.join(".lock");
    let file = open_lock_file(&path).map_err(|error| LockError::Other(path_error(&path, error)))?;
    file.try_lock()
        .map_err(|error| classify_lock_error(&path, error, busy_message))?;
    Ok(IndexLock { _file: file })
}

fn open_lock_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    // On Windows deny deletion while still allowing other writers to try the OS lock.
    #[cfg(windows)]
    options.share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
    options.open(path)
}

fn classify_lock_error(
    path: &Path,
    error: TryLockError,
    busy_message: fn(&Path) -> String,
) -> LockError {
    match error {
        TryLockError::WouldBlock => LockError::Busy(busy_message(path)),
        TryLockError::Error(error) if lock_is_unsupported(&error) => {
            LockError::Other(crate::errors::unsupported_lock(path))
        }
        TryLockError::Error(error) => LockError::Other(path_error(path, error)),
    }
}

fn lock_is_unsupported(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::Unsupported
        // Windows does not categorize ERROR_INVALID_FUNCTION or ERROR_NOT_SUPPORTED.
        || cfg!(windows) && matches!(error.raw_os_error(), Some(1 | 50))
}

fn path_error(path: &Path, error: io::Error) -> String {
    format!(
        "{}: {error}. Check that the path is accessible and writable and that disk space is available, then retry the command.",
        path.display()
    )
}

fn replacement_error(file: &str, error: &io::Error) -> String {
    #[cfg(windows)]
    if is_file_sharing_error(error) {
        return format!(
            "Cannot replace {file} because another program has it open, probably skill-finder. Close that program, then run: skill-finder build. The previous index was kept."
        );
    }
    #[cfg(not(windows))]
    let _ = file;
    format!("Cannot replace {file}: {error}. The previous index was kept.")
}

#[cfg(windows)]
fn is_file_sharing_error(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::PermissionDenied || matches!(error.raw_os_error(), Some(32 | 33))
}

/// Directory for diagnostics, locks and temporary files belonging to one target file.
pub fn state_dir(index: &Path) -> std::path::PathBuf {
    let mut name = index.as_os_str().to_os_string();
    name.push(".state");
    std::path::PathBuf::from(name)
}

/// Create one writable scratch directory for the database and its working journals.
pub(crate) fn working_dir(index: &Path) -> Result<tempfile::TempDir, String> {
    let state = state_dir(index);
    tempfile::Builder::new()
        .prefix(WORK_PREFIX)
        .rand_bytes(WORK_ID_LEN)
        .tempdir_in(&state)
        .map_err(|error| path_error(&state, error))
}

/// Clear the working directories of interrupted runs while holding this index's lock.
pub(crate) fn clean_working_dirs(state: &Path) -> Result<(), String> {
    for entry in fs::read_dir(state).map_err(|error| path_error(state, error))? {
        let entry = entry.map_err(|error| path_error(state, error))?;
        let path = entry.path();
        if is_working_dir(&entry).map_err(|error| path_error(&path, error))? {
            fs::remove_dir_all(&path).map_err(|error| path_error(&path, error))?;
        }
    }
    Ok(())
}

fn is_working_dir(entry: &fs::DirEntry) -> io::Result<bool> {
    let name = entry.file_name();
    let matches_name = name
        .to_str()
        .and_then(|name| name.strip_prefix(WORK_PREFIX))
        .is_some_and(|id| {
            id.len() == WORK_ID_LEN && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
        });
    Ok(matches_name && entry.file_type()?.is_dir())
}

/// Flush and atomically replace the selected file with a closed SQLite snapshot.
pub(crate) fn publish_file(index: &Path, staged: &Path) -> Result<(), String> {
    OpenOptions::new()
        .write(true)
        .open(staged)
        .and_then(|file| file.sync_all())
        .map_err(|error| path_error(staged, error))?;
    fs::rename(staged, index)
        .map_err(|error| replacement_error(&index.display().to_string(), &error))
}

/// Serialize model cache writes for indexes in the same directory.
pub fn model_lock(root: &Path) -> Result<IndexLock, LockError> {
    lock_with(&root.join("models"), crate::errors::model_lock_busy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn windows_unsupported_lock_errors_have_a_local_disk_remedy() {
        // Windows can return these error codes without assigning ErrorKind::Unsupported.
        let path = Path::new("remote").join(".lock");
        for code in [1, 50] {
            let error = classify_lock_error(
                &path,
                TryLockError::Error(io::Error::from_raw_os_error(code)),
                crate::errors::index_lock_busy,
            );
            assert!(matches!(
                error,
                LockError::Other(message) if message == crate::errors::unsupported_lock(&path)
            ));
        }
    }

    #[test]
    fn unsupported_file_locks_have_a_local_disk_remedy() {
        // Filesystem support errors name the failed lock and an actionable destination.
        let path = Path::new("remote").join(".lock");
        let error = classify_lock_error(
            &path,
            TryLockError::Error(io::Error::from(io::ErrorKind::Unsupported)),
            crate::errors::index_lock_busy,
        );

        assert!(matches!(error, LockError::Other(_)));
        assert_eq!(
            error.to_string(),
            format!(
                "The file system at {} does not support file locks, so skill-finder cannot build here. Use --index-path to select a folder on a local disk.",
                path.display()
            ),
        );
    }

    #[test]
    fn cleans_only_working_directories_for_the_locked_index() {
        let root = tempfile::tempdir().unwrap();
        let index = root.path().join("skills.sqlite");
        let state = state_dir(&index);
        let _lock = IndexLock::try_acquire(&state).unwrap();
        let leftover = working_dir(&index).unwrap().keep();
        fs::write(leftover.join("index.sqlite-journal"), b"interrupted").unwrap();
        let other = state.join("notes");
        fs::create_dir(&other).unwrap();
        let log = state.join("index.log");
        fs::write(&log, b"previous build").unwrap();

        clean_working_dirs(&state).unwrap();

        assert!(!leftover.exists());
        assert!(other.is_dir());
        assert_eq!(fs::read(log).unwrap(), b"previous build");
    }
}
