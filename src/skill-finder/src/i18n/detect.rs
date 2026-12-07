//! Choosing the output language from the configuration and the operating system.

use super::catalog::base_code;

/// The default language when nothing else is usable.
const ENGLISH: &str = "en";

/// The language to use and, when an explicit choice was not available, the
/// original text of that choice (for one warning).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detected {
    pub code: String,
    pub unsupported: Option<String>,
}

/// Picks the language: a usable `config` value wins, then `os`, then English. An
/// unavailable configured language falls back to English and is reported; an
/// unavailable operating system locale falls back silently.
pub fn detect(config: Option<&str>, os: Option<&str>) -> Detected {
    detect_with(config, os, super::is_available)
}

/// Like [`detect`], with the availability check supplied by the caller.
pub fn detect_with(
    config: Option<&str>,
    os: Option<&str>,
    available: impl Fn(&str) -> bool,
) -> Detected {
    if let Some(explicit) = config.filter(|value| usable(value)) {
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

/// Applies an explicit configured choice: use it when available, else English plus a report.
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

/// The operating-system locale, or `None` when the system gives no answer.
///
/// Why only Windows answers: the language comes from the configuration or the system query.
/// An environment variable (such as `LANG`) would be a hidden way to change the output
/// that the configuration file does not show. On other systems the language is therefore
/// English unless `output.language` in the configuration says otherwise. Only the
/// executable calls this.
#[cfg(windows)]
pub fn os_locale() -> Option<String> {
    use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
    const LOCALE_NAME_MAX_LENGTH: usize = 85;
    let mut buffer = [0u16; LOCALE_NAME_MAX_LENGTH];
    // SAFETY: the buffer is writable and its length is passed in UTF-16 units.
    let length =
        unsafe { GetUserDefaultLocaleName(buffer.as_mut_ptr(), LOCALE_NAME_MAX_LENGTH as i32) };
    let length = usize::try_from(length).ok()?.checked_sub(1)?;
    String::from_utf16(buffer.get(..length)?).ok()
}

/// See the Windows version above: other systems have no system query, so the answer is `None`.
#[cfg(not(windows))]
pub fn os_locale() -> Option<String> {
    None
}
