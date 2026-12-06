//! Choosing the output language from the command line, the environment, the
//! configuration and the operating system.

use super::catalog::base_code;

const ENGLISH: &str = "en";

/// The language to use and, when an explicit choice was not available, the
/// original text of that choice (for one warning).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detected {
    pub code: String,
    pub unsupported: Option<String>,
}

/// Picks the language: the first usable value of `flag`, `env` and `config`
/// (in that order) wins, then `os`, then English. An unavailable explicit
/// choice falls back to English and is reported; an unavailable operating
/// system locale falls back silently.
pub fn detect(
    flag: Option<&str>,
    env: Option<&str>,
    config: Option<&str>,
    os: Option<&str>,
) -> Detected {
    detect_with(flag, env, config, os, super::is_available)
}

/// Like [`detect`], with the availability check supplied by the caller.
pub fn detect_with(
    flag: Option<&str>,
    env: Option<&str>,
    config: Option<&str>,
    os: Option<&str>,
    available: impl Fn(&str) -> bool,
) -> Detected {
    if let Some(explicit) = [flag, env, config]
        .into_iter()
        .flatten()
        .find(|v| usable(v))
    {
        return explicit_choice(explicit, &available);
    }
    let code = os
        .filter(|value| usable(value))
        .map(base_code)
        .filter(|code| available(code))
        .unwrap_or_else(|| ENGLISH.to_string());
    Detected {
        code,
        unsupported: None,
    }
}

fn explicit_choice(value: &str, available: &impl Fn(&str) -> bool) -> Detected {
    let code = base_code(value);
    if available(&code) {
        return Detected {
            code,
            unsupported: None,
        };
    }
    Detected {
        code: ENGLISH.to_string(),
        unsupported: Some(value.to_string()),
    }
}

/// `auto`, `C`, `POSIX` and empty text mean "no preference".
fn usable(value: &str) -> bool {
    !matches!(base_code(value).as_str(), "" | "auto" | "c" | "posix")
}

/// The operating-system locale: `LC_ALL`, `LC_MESSAGES`, `LANG`, then on
/// Windows the user's default locale. Only the executable calls this.
pub fn os_locale() -> Option<String> {
    first_usable(["LC_ALL", "LC_MESSAGES", "LANG"].map(|name| std::env::var(name).ok()))
        .or_else(system_locale)
}

fn first_usable(values: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    values.into_iter().flatten().find(|value| usable(value))
}

#[cfg(windows)]
fn system_locale() -> Option<String> {
    use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
    const LOCALE_NAME_MAX_LENGTH: usize = 85;
    let mut buffer = [0u16; LOCALE_NAME_MAX_LENGTH];
    // SAFETY: the buffer is writable and its length is passed in UTF-16 units.
    let length =
        unsafe { GetUserDefaultLocaleName(buffer.as_mut_ptr(), LOCALE_NAME_MAX_LENGTH as i32) };
    let length = usize::try_from(length).ok()?.checked_sub(1)?;
    String::from_utf16(buffer.get(..length)?).ok()
}

#[cfg(not(windows))]
fn system_locale() -> Option<String> {
    None
}
