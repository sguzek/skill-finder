//! Path helpers: canonical comparison, link detection and display forms.
//!
//! `migrate` decides on paths whether two folders overlap, whether a folder is a link and
//! whether two agents share a folder. A wrong answer could move a folder into itself or delete
//! the wrong thing. So these checks compare real, normalised paths and not the text that a
//! user typed. On Windows the comparison also ignores case and separators.
//!
//! The helpers only read. They must not change the disk.

use std::path::{Path, PathBuf};

/// Remove the Windows extended-length prefix, keeping UNC paths as `\\server\share`.
///
/// `canonicalize` adds the prefix on Windows. Without removal the same folder would print and
/// compare in two different ways.
pub fn strip_verbatim(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path.to_path_buf()
}

/// Canonical form of a path. A missing tail is resolved against its nearest existing ancestor.
///
/// The skills root may not exist yet, but overlap checks must still work for it.
pub fn canonical(path: &Path) -> PathBuf {
    if let Ok(found) = path.canonicalize() {
        return strip_verbatim(&found);
    }
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut current = path.to_path_buf();
    while let Some(name) = current.file_name().map(ToOwned::to_owned) {
        tail.push(name);
        current.pop();
        if let Ok(found) = current.canonicalize() {
            let mut rebuilt = strip_verbatim(&found);
            rebuilt.extend(tail.iter().rev());
            return rebuilt;
        }
    }
    path.to_path_buf()
}

/// Comparison key: canonical, and lowercase on Windows.
///
/// Windows paths ignore case, so `C:\Skills` and `c:\skills` must give one key.
pub fn key(path: &Path) -> PathBuf {
    let canon = canonical(path);
    if cfg!(windows) {
        let lowered = canon.to_string_lossy().replace('/', "\\").to_lowercase();
        return PathBuf::from(lowered);
    }
    canon
}

/// True when both paths name the same folder.
pub fn same(a: &Path, b: &Path) -> bool {
    key(a) == key(b)
}

/// True when `child` equals `parent` or lies below it.
pub fn inside(child: &Path, parent: &Path) -> bool {
    key(child).starts_with(key(parent))
}

/// True for a symbolic link, and on Windows for a junction (reparse point).
///
/// A linked skill belongs to its owner and is never moved, so this check must catch every
/// kind of link. The attribute check is needed because a junction is not a symbolic link
/// in the eyes of the standard library.
pub fn is_link(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return true;
    }
    reparse_point(&meta)
}

/// Windows: a folder with the reparse point attribute (bit `0x400`) is a junction or a link.
#[cfg(windows)]
fn reparse_point(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & 0x400 != 0
}

/// Only Windows has junctions. Symbolic links are found by the check above.
#[cfg(not(windows))]
fn reparse_point(_meta: &std::fs::Metadata) -> bool {
    false
}

/// True when a redirect value is an absolute drive, UNC or root path.
///
/// A relative value would depend on the folder the command runs in, so the registry ignores it.
pub fn is_absolute_value(value: &str) -> bool {
    !value.is_empty() && Path::new(value).is_absolute()
}

/// Normal display form of a path, with the extended-length prefix removed.
pub fn display(path: &Path) -> String {
    strip_verbatim(path).to_string_lossy().into_owned()
}

/// The path with the platform's separators, so joined paths never mix `/` and `\`.
///
/// Paths from the configuration use `/`. Mixed separators would break text comparison of paths.
pub fn native(path: &Path) -> PathBuf {
    if cfg!(windows) {
        return PathBuf::from(path.to_string_lossy().replace('/', "\\"));
    }
    path.to_path_buf()
}

/// Display form with forward slashes. Used where a path is stored in the index.
pub fn slashes(path: &Path) -> String {
    display(path).replace('\\', "/")
}
