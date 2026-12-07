//! Argument values that can be passed to a localized message.
//!
//! Sits between callers and the message catalogue: callers pass plain Rust values, and the
//! `From` conversions below turn them into the two kinds of value a catalogue message accepts
//! (text or whole number). It must not format values itself. Layout and plural rules belong to
//! the catalogue files, so a translator can change them without a rebuild.

use std::path::{Display, Path};

/// A value for one named placeholder in a message. Only text and whole numbers exist because
/// the catalogue needs nothing else.
#[derive(Debug, Clone, PartialEq)]
pub enum Arg {
    Text(String),
    Int(i64),
}

impl Arg {
    /// Makes a text argument from anything that converts to `String`.
    pub fn text(value: impl Into<String>) -> Self {
        Self::Text(value.into())
    }

    /// Makes a whole-number argument.
    pub fn int(value: i64) -> Self {
        Self::Int(value)
    }
}

impl From<&str> for Arg {
    fn from(value: &str) -> Self {
        Self::text(value)
    }
}

impl From<String> for Arg {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<i64> for Arg {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

// Sizes and counts arrive as `usize` or `u64`. The catalogue has one number type (`i64`).
// A value too large to fit is clamped instead of failing, because a message must never panic.
impl From<usize> for Arg {
    fn from(value: usize) -> Self {
        Self::Int(i64::try_from(value).unwrap_or(i64::MAX))
    }
}

impl From<u64> for Arg {
    fn from(value: u64) -> Self {
        Self::Int(i64::try_from(value).unwrap_or(i64::MAX))
    }
}

// Paths are shown to the user as text. `Path::display` is the lossy, human-readable form.
impl From<Display<'_>> for Arg {
    fn from(value: Display<'_>) -> Self {
        Self::Text(value.to_string())
    }
}

impl From<&Path> for Arg {
    fn from(value: &Path) -> Self {
        Self::Text(value.display().to_string())
    }
}
