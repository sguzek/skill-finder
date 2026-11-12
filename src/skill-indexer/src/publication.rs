//! Locking, recovery, and transactional publication of the index file pair.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
#[cfg(not(windows))]
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;

#[cfg(windows)]
const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
#[cfg(windows)]
const FILE_SHARE_READ: u32 = 0x0000_0001;

const SKILLS: &str = "skills.json";
const MANIFEST: &str = "manifest.json";
const SKILLS_TMP: &str = "skills.json.tmp";
const MANIFEST_TMP: &str = "manifest.json.tmp";
const JOURNAL: &str = ".publication-journal";
const JOURNAL_TMP: &str = ".publication-journal.tmp";
const SKILLS_BACKUP: &str = ".skills.json.backup";
const MANIFEST_BACKUP: &str = ".manifest.json.backup";
const SKILLS_RESTORE: &str = ".skills.json.restore";
const MANIFEST_RESTORE: &str = ".manifest.json.restore";

/// Owns the exclusive publication lock until dropped.
#[derive(Debug)]
pub struct IndexLock {
    #[cfg(not(windows))]
    path: PathBuf,
    #[cfg(not(windows))]
    token: String,
    _file: File,
}

impl IndexLock {
    /// Acquire `{data}/.lock`, waiting at most `timeout` for another owner.
    pub fn acquire(data: &Path, timeout: Duration) -> Result<Self, String> {
        fs::create_dir_all(data).map_err(|error| path_error(data, error))?;
        let path = data.join(".lock");
        let token = format!(
            "{}:{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let deadline = Instant::now() + timeout;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(windows)]
        options
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE);
        loop {
            match options.open(&path) {
                Ok(mut file) => {
                    if let Err(error) = file
                        .write_all(token.as_bytes())
                        .and_then(|()| file.sync_all())
                    {
                        drop(file);
                        #[cfg(not(windows))]
                        let _ = fs::remove_file(&path);
                        return Err(path_error(&path, error));
                    }
                    return Ok(Self {
                        #[cfg(not(windows))]
                        path,
                        #[cfg(not(windows))]
                        token,
                        _file: file,
                    });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    if Instant::now() >= deadline {
                        return Err(format!(
                            "Another skill-indexer rebuild is running (lock file {}). Wait for it to finish, then run again. If no other rebuild is running, delete that lock file and run again.",
                            path.display()
                        ));
                    }
                    thread::sleep(Duration::from_millis(10).min(timeout));
                }
                Err(error) => return Err(path_error(&path, error)),
            }
        }
    }
}

impl Drop for IndexLock {
    fn drop(&mut self) {
        #[cfg(not(windows))]
        if fs::read(&self.path).is_ok_and(|bytes| bytes == self.token.as_bytes()) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Restore the previous file pair if an earlier process stopped mid-publish.
///
/// The caller must hold the index lock while recovering.
pub fn recover(data: &Path) -> Result<(), String> {
    let journal = data.join(JOURNAL);
    if !journal.exists() {
        return Ok(());
    }
    let flags = fs::read_to_string(&journal).map_err(|error| path_error(&journal, error))?;
    let mut present = flags.lines();
    let skills_existed = parse_flag(present.next(), &journal)?;
    let manifest_existed = parse_flag(present.next(), &journal)?;
    restore(data, SKILLS, SKILLS_BACKUP, SKILLS_RESTORE, skills_existed)?;
    restore(
        data,
        MANIFEST,
        MANIFEST_BACKUP,
        MANIFEST_RESTORE,
        manifest_existed,
    )?;
    remove_named(data, JOURNAL)?;
    let _ = cleanup_backups(data);
    Ok(())
}

/// Publish the new pair. The caller must hold the index lock and recover first.
pub fn publish(data: &Path, skills: &[u8], manifest: &[u8]) -> Result<(), String> {
    publish_with(data, skills, manifest, |from, to| fs::rename(from, to))
}

pub(crate) fn publish_with<F>(
    data: &Path,
    skills: &[u8],
    manifest: &[u8],
    mut replace: F,
) -> Result<(), String>
where
    F: FnMut(&Path, &Path) -> io::Result<()>,
{
    let had_skills = data.join(SKILLS).exists();
    prepare(data, skills, manifest)?;
    let moves = [(SKILLS_TMP, SKILLS), (MANIFEST_TMP, MANIFEST)];
    for (index, (source, destination)) in moves.into_iter().enumerate() {
        if let Err(error) = replace(&data.join(source), &data.join(destination)) {
            let message = replacement_error(destination, &error);
            if index == 0 {
                remove_named(data, JOURNAL)?;
                let _ = cleanup_backups(data);
            } else if let Err(rollback_error) =
                restore(data, SKILLS, SKILLS_BACKUP, SKILLS_RESTORE, had_skills)
            {
                return Err(format!("{message} Rollback failed: {rollback_error}"));
            } else if let Err(cleanup_error) = remove_named(data, JOURNAL) {
                return Err(format!(
                    "{message} Rollback succeeded but cleanup failed: {cleanup_error}"
                ));
            } else {
                let _ = cleanup_backups(data);
            }
            cleanup_temps(data)
                .map_err(|cleanup_error| format!("{message} Cleanup failed: {cleanup_error}"))?;
            return Err(message);
        }
    }
    if let Err(error) = remove_named(data, JOURNAL) {
        if let Err(rollback_error) = recover(data) {
            return Err(format!("{error}; rollback failed: {rollback_error}"));
        }
        return Err(with_cleanup(error, cleanup_temps(data)));
    }
    let _ = cleanup_backups(data);
    Ok(())
}

pub(crate) fn prepare(data: &Path, skills: &[u8], manifest: &[u8]) -> Result<(), String> {
    fs::create_dir_all(data).map_err(|error| path_error(data, error))?;
    cleanup_temps(data)?;
    cleanup_backups(data)?;
    if let Err(error) = write_synced(&data.join(SKILLS_TMP), skills) {
        return Err(with_cleanup(error, cleanup_temps(data)));
    }
    if let Err(error) = write_synced(&data.join(MANIFEST_TMP), manifest) {
        return Err(with_cleanup(error, cleanup_temps(data)));
    }
    let has_skills = data.join(SKILLS).exists();
    let has_manifest = data.join(MANIFEST).exists();
    let backup_result = create_backups(data, has_skills, has_manifest);
    if let Err(error) = backup_result {
        let cleanup = cleanup_backups(data).and(cleanup_temps(data));
        return Err(with_cleanup(error, cleanup));
    }
    let journal_tmp = data.join(JOURNAL_TMP);
    let journal = data.join(JOURNAL);
    let contents = format!("{}\n{}\n", bit(has_skills), bit(has_manifest));
    if let Err(error) = write_synced(&journal_tmp, contents.as_bytes()) {
        let cleanup = cleanup_backups(data).and(cleanup_temps(data));
        return Err(with_cleanup(error, cleanup));
    }
    if let Err(error) = fs::rename(&journal_tmp, &journal) {
        let cleanup = cleanup_backups(data).and(cleanup_temps(data));
        return Err(with_cleanup(path_error(&journal, error), cleanup));
    }
    Ok(())
}

fn create_backups(data: &Path, has_skills: bool, has_manifest: bool) -> Result<(), String> {
    if has_skills {
        copy_published(data, SKILLS, SKILLS_BACKUP)?;
    }
    if has_manifest {
        copy_published(data, MANIFEST, MANIFEST_BACKUP)?;
    }
    Ok(())
}

fn write_synced(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = File::create(path).map_err(|error| path_error(path, error))?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| path_error(path, error))
}

fn copy_synced(source: &Path, destination: &Path) -> Result<(), String> {
    fs::copy(source, destination).map_err(|error| path_error(destination, error))?;
    OpenOptions::new()
        .write(true)
        .open(destination)
        .and_then(|file| file.sync_all())
        .map_err(|error| path_error(destination, error))
}

fn copy_published(data: &Path, name: &str, backup: &str) -> Result<(), String> {
    let source = data.join(name);
    let destination = data.join(backup);
    fs::copy(&source, &destination).map_err(|error| {
        if is_file_sharing_error(&error) {
            replacement_error(name, &error)
        } else {
            path_error(&source, error)
        }
    })?;
    OpenOptions::new()
        .write(true)
        .open(&destination)
        .and_then(|file| file.sync_all())
        .map_err(|error| path_error(&destination, error))
}

fn restore(
    data: &Path,
    destination: &str,
    backup: &str,
    restore_tmp: &str,
    existed: bool,
) -> Result<(), String> {
    let target = data.join(destination);
    if existed {
        if matches!(
            (fs::read(&target), fs::read(data.join(backup))),
            (Ok(current), Ok(previous)) if current == previous
        ) {
            return Ok(());
        }
        let staged = data.join(restore_tmp);
        copy_synced(&data.join(backup), &staged)?;
        fs::rename(&staged, &target).map_err(|error| path_error(&target, error))
    } else if target.exists() {
        remove_named(data, destination)
    } else {
        Ok(())
    }
}

fn remove_named(data: &Path, name: &str) -> Result<(), String> {
    let path = data.join(name);
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(path_error(&path, error)),
    }
}

fn cleanup_temps(data: &Path) -> Result<(), String> {
    for name in [
        SKILLS_TMP,
        MANIFEST_TMP,
        JOURNAL_TMP,
        SKILLS_RESTORE,
        MANIFEST_RESTORE,
    ] {
        remove_named(data, name)?;
    }
    Ok(())
}

fn cleanup_backups(data: &Path) -> Result<(), String> {
    for name in [SKILLS_BACKUP, MANIFEST_BACKUP] {
        remove_named(data, name)?;
    }
    Ok(())
}

fn with_cleanup(error: String, cleanup: Result<(), String>) -> String {
    match cleanup {
        Ok(()) => error,
        Err(cleanup_error) => format!("{error}; cleanup failed: {cleanup_error}"),
    }
}

fn bit(value: bool) -> &'static str {
    if value { "1" } else { "0" }
}

fn parse_flag(line: Option<&str>, journal: &Path) -> Result<bool, String> {
    match line {
        Some("0") => Ok(false),
        Some("1") => Ok(true),
        _ => Err(format!(
            "{}: invalid publication recovery journal",
            journal.display()
        )),
    }
}

fn path_error(path: &Path, error: io::Error) -> String {
    format!(
        "{}: {error}. Check that the path is accessible and writable and that disk space is available, then run: skill-indexer rebuild.",
        path.display()
    )
}

fn replacement_error(file: &str, error: &io::Error) -> String {
    #[cfg(windows)]
    if is_file_sharing_error(error) {
        return format!(
            "Cannot replace {file} because another program has it open, probably skill-finder. Close that program, then run: skill-indexer rebuild. The previous index was kept."
        );
    }
    #[cfg(not(windows))]
    let _ = file;
    format!("Cannot replace {file}: {error}. The previous index was kept.")
}

fn is_file_sharing_error(error: &io::Error) -> bool {
    #[cfg(windows)]
    {
        error.kind() == io::ErrorKind::PermissionDenied
            || matches!(error.raw_os_error(), Some(32 | 33))
    }
    #[cfg(not(windows))]
    {
        error.kind() == io::ErrorKind::PermissionDenied
    }
}

/// Directory for diagnostics, locks and adapter temporary files belonging to one target file.
pub fn state_dir(index: &Path) -> std::path::PathBuf {
    let mut name = index.as_os_str().to_os_string();
    name.push(".state");
    std::path::PathBuf::from(name)
}

/// Atomically replace a single index file, keeping the prior file on any staging failure.
pub fn publish_file(index: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = index.parent().ok_or_else(|| {
        "Cannot resolve the index output directory. Supply an accessible --output file path."
            .to_owned()
    })?;
    fs::create_dir_all(parent).map_err(|error| path_error(parent, error))?;
    let state = state_dir(index);
    fs::create_dir_all(&state).map_err(|error| path_error(&state, error))?;
    let mut staged =
        tempfile::NamedTempFile::new_in(&state).map_err(|error| path_error(&state, error))?;
    staged
        .write_all(bytes)
        .and_then(|()| staged.as_file().sync_all())
        .map_err(|error| path_error(index, error))?;
    staged
        .persist(index)
        .map_err(|error| replacement_error(&index.display().to_string(), &error.error))?;
    Ok(())
}

/// Serialize writes to the model cache shared by all output files under a skills root.
pub fn model_lock(root: &Path) -> Result<IndexLock, String> {
    IndexLock::acquire(&root.join(".index/model-cache"), Duration::from_secs(30))
}
