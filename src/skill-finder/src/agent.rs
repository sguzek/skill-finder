//! The agent-name rule shared by the finder, the indexer and `migrate`.
//!
//! An "agent" is a coding assistant (for example one that has its own skills folder). Its name
//! is used as a key in the index, in the agent registry and in the `--agent` option. One rule
//! in one place means that a name accepted by one part of the program is never refused by
//! another. This module only checks the shape of a name. Whether the agent exists is checked
//! elsewhere.

/// Returns whether `name` is a well-formed agent name: `[a-z0-9][a-z0-9-]*`.
///
/// Lower-case letters and digits only, with `-` allowed after the first character. The name
/// may be used in file names and command lines, so spaces, upper case and other symbols are
/// refused.
pub fn is_valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}
