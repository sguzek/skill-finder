//! Locks and safe publication for the index file.
//!
//! Two rules from the index specification live here. First, only one build may change an index
//! at a time, so a build takes an operating-system file lock and never waits for it. Second, a
//! reader must never see a half-written index, so a build writes a finished file in a private
//! working folder and then swaps it into place with one rename.
//!
//! The functions here do not decide what goes into the index. They must not open the database.

use crate::i18n::{msg, t};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::Path;

#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;

// Windows share flags. A process that opens the lock file with only these flags lets others open
// it and try the lock, but the missing delete flag stops anyone deleting it while it is held.
#[cfg(windows)]
const FILE_SHARE_WRITE: u32 = 0x0000_0002;
#[cfg(windows)]
const FILE_SHARE_READ: u32 = 0x0000_0001;

/// Name start of a build's private working folder. Only folders with this exact shape are
/// cleaned up later, so other files in the state folder are never deleted by mistake.
const WORK_PREFIX: &str = ".publication-";
/// Length of the random part of a working folder name.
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

// The lock belongs to the operating system, not to the file. The system frees it when the
// owner process ends, even after a crash. A leftover `.lock` file therefore never blocks a run.
/// Owns the exclusive publication lock until dropped.
#[derive(Debug)]
pub struct IndexLock {
    /// Never read. Holding the open file keeps the lock; closing it (on drop) releases it.
    _file: File,
}

impl IndexLock {
    /// Try to acquire the OS lock at {data}/.lock without waiting.
    pub fn try_acquire(data: &Path) -> Result<Self, LockError> {
        lock_with(data, crate::errors::index_lock_busy)
    }
}

/// Take a non-blocking exclusive lock on `{dir}/.lock`, creating the folder and file if needed.
///
/// A build never waits. If another build holds the lock, waiting could hide a stuck process,
/// so the caller reports it and stops. `busy_message` builds the text for that case.
fn lock_with(data: &Path, busy_message: fn(&Path) -> String) -> Result<IndexLock, LockError> {
    fs::create_dir_all(data).map_err(|error| LockError::Other(path_error(data, error)))?;
    let path = data.join(".lock");
    let file = open_lock_file(&path).map_err(|error| LockError::Other(path_error(&path, error)))?;
    file.try_lock()
        .map_err(|error| classify_lock_error(&path, error, busy_message))?;
    Ok(IndexLock { _file: file })
}

/// Open the lock file without cutting its content, so that opening it never disturbs a holder.
fn open_lock_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    // On Windows deny deletion while still allowing other writers to try the OS lock.
    #[cfg(windows)]
    options.share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
    options.open(path)
}

/// Sort a failed lock attempt into "someone else holds it" and "this disk cannot lock".
/// The user needs a different action for each, so the two are kept apart.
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

/// True when the file system cannot do file locks at all (for example some network disks).
fn lock_is_unsupported(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::Unsupported
        // Windows does not categorize ERROR_INVALID_FUNCTION or ERROR_NOT_SUPPORTED.
        || cfg!(windows) && matches!(error.raw_os_error(), Some(1 | 50))
}

/// Add the path to an I/O error, because the bare system error does not say which file failed.
fn path_error(path: &Path, error: io::Error) -> String {
    t!(
        msg::INDEXING_PUBLICATION_PATH_ERROR,
        path = path.display(),
        error = error.to_string()
    )
}

/// Message for a failed swap of the new index into place.
/// On Windows the usual cause is that another program still has the index file open.
fn replacement_error(file: &str, error: &io::Error) -> String {
    #[cfg(windows)]
    if is_file_sharing_error(error) {
        return t!(msg::INDEXING_PUBLICATION_FILE_IN_USE, file = file);
    }
    #[cfg(not(windows))]
    let _ = file;
    t!(
        msg::INDEXING_PUBLICATION_REPLACE_FAILED,
        file = file,
        error = error.to_string()
    )
}

#[cfg(windows)]
/// Windows reports a file that another program holds open as a sharing violation or a lock
/// violation (codes 32 and 33), or sometimes as "permission denied".
fn is_file_sharing_error(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::PermissionDenied || matches!(error.raw_os_error(), Some(32 | 33))
}

/// Directory for diagnostics, locks and temporary files belonging to one target file.
// The folder sits next to the index file, so the working files are on the same disk as the
// final file. The final rename is then atomic, which does not work between different disks.
pub fn state_dir(index: &Path) -> std::path::PathBuf {
    let mut name = index.as_os_str().to_os_string();
    name.push(".state");
    std::path::PathBuf::from(name)
}

/// Create one writable scratch directory for the database and its working journals.
///
/// The new index is built here, away from the published file. A failed or stopped build then
/// leaves the published index untouched. The `TempDir` value deletes the folder when dropped.
pub(crate) fn working_dir(index: &Path) -> Result<tempfile::TempDir, String> {
    let state = state_dir(index);
    tempfile::Builder::new()
        .prefix(WORK_PREFIX)
        .rand_bytes(WORK_ID_LEN)
        .tempdir_in(&state)
        .map_err(|error| path_error(&state, error))
}

/// Clear the working directories of interrupted runs while holding this index's lock.
///
/// The caller must hold the lock. Without it, this could delete the live folder of a build
/// that is still running.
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

/// True only for a folder whose name has exactly the shape this module creates. Anything else
/// in the state folder (logs, notes) is not ours and must survive cleanup.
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
// Order matters. The data is flushed to disk first, then the rename makes it visible. If the
// program stops in between, the old index is still complete and readable.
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
// This lock is separate from the index lock. Several indexes in one folder share one model
// download, so only one of them may write the model files at a time. Search never takes it.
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
