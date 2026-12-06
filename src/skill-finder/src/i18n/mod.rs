//! Localization: every text a person reads comes from a Fluent catalogue by
//! identifier. The library never reads the environment; the binary calls
//! [`init`] once with the chosen language.

mod args;
mod catalog;
pub mod detect;
mod ids;

pub use args::Arg;
pub use catalog::Localizer;
pub use ids::msg;

use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};

static CURRENT: RwLock<Option<Arc<Localizer>>> = RwLock::new(None);

/// Selects the language. Messages in `<exe dir>/locales/*.<lang>.ftl`, when
/// that folder exists, replace or extend the embedded ones.
pub fn init(lang: &str) {
    init_with(Localizer::new(lang, override_dir().as_deref()));
}

/// Installs a ready-made localizer (used by tests).
pub fn init_with(localizer: Localizer) {
    *CURRENT.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(localizer));
}

/// Whether messages exist for `code` (an embedded catalogue or an override file).
pub fn is_available(code: &str) -> bool {
    catalog::has_language(code, override_dir().as_deref())
}

/// Renders message `id` in the current language (English until [`init`] runs).
pub fn render(id: &str, args: &[(&str, Arg)]) -> String {
    current().render(id, args)
}

fn override_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.join("locales");
    dir.is_dir().then_some(dir)
}

fn current() -> Arc<Localizer> {
    let existing = CURRENT
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    existing.unwrap_or_else(default_localizer)
}

fn default_localizer() -> Arc<Localizer> {
    let mut slot = CURRENT.write().unwrap_or_else(PoisonError::into_inner);
    slot.get_or_insert_with(|| Arc::new(Localizer::new("en", None)))
        .clone()
}

/// `t!(id, name = value, ...)` renders a message with named arguments.
#[macro_export]
macro_rules! t {
    ($id:expr $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::i18n::render($id, &[$((stringify!($name), $crate::i18n::Arg::from($value))),*])
    };
}

pub use crate::t;
