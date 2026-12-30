//! The words of the app, chosen once at startup. The English text is also the key in the
//! translation file. See `CONTRIBUTING.md` for what to mark and how.

mod catalog;
mod macros;
#[cfg(test)]
mod tests;
#[cfg(any(windows, test))]
mod windows;

use std::{
    env,
    ffi::{OsStr, OsString},
    fmt::{self, Write},
    path::Path,
    process::Command,
    sync::{LazyLock, OnceLock},
};

use catalog::Catalog;

static TEXTS: OnceLock<Catalog> = OnceLock::new();
static INHERITED: LazyLock<Option<OsString>> = LazyLock::new(|| env::var_os("LANGUAGE"));

/// A language offered by this build.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Language {
    /// The stable name in settings and the locale for GTK.
    pub key: &'static str,
    /// Its own name, also when the app is in another language.
    pub name: &'static str,
    messages: &'static str,
}

impl Language {
    /// The original texts, also for every text without a translation.
    pub const ENGLISH: Self = Self {
        key: "en_US",
        name: "English (United States)",
        messages: "",
    };

    /// The original, then the languages from po/languages that this build includes.
    pub const ALL: &'static [Self] = include!(concat!(env!("OUT_DIR"), "/languages.rs"));

    /// A setting from a different build may name a language that this one does not have.
    #[must_use]
    pub fn named(key: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|language| language.key == key)
    }

    /// The user's display languages, in order, unless the environment overrides them.
    #[must_use]
    pub fn system() -> Self {
        #[cfg(windows)]
        if let Some(names) = windows::languages() {
            return choose(&names, Self::ALL);
        }
        choose(&gtk::glib::language_names(), Self::ALL)
    }

    /// Use this language for the rest of the process. Call before setting `LANGUAGE` for GTK.
    pub fn start(self) {
        LazyLock::force(&INHERITED);
        TEXTS.get_or_init(|| Catalog::read(self.messages, false));
    }
}

/// What a program opened by the app should get, including when `LANGUAGE` was unset.
#[must_use]
pub fn inherited_language() -> Option<&'static OsStr> {
    INHERITED.as_deref()
}

/// Keep the choice for GTK out of child processes, including this app after an update.
pub(crate) fn command(path: &Path) -> Command {
    let mut child = Command::new(path);
    if let Some(language) = inherited_language() {
        child.env("LANGUAGE", language);
    } else {
        child.env_remove("LANGUAGE");
    }
    child
}

fn choose(names: &[impl AsRef<str>], languages: &[Language]) -> Language {
    for name in names {
        let locale = name.as_ref().split(['.', '@']).next().unwrap_or_default();
        if matches!(locale, "en" | "C" | "POSIX") {
            break;
        }
        if let Some(language) = languages.iter().find(|language| language.key == locale) {
            return *language;
        }
    }
    Language::ENGLISH
}

/// For window tests. Mark and lengthen every text in the template. The test binary supplies
/// the template so that it does not have to ship with the program.
#[doc(hidden)]
pub fn start_test_language(template: &str) {
    assert!(TEXTS.set(Catalog::read(template, true)).is_ok());
}

/// Translate a text marked with [`tr_mark!`](crate::tr_mark) where it is displayed.
/// This can also be the same English key read back from the library index.
#[must_use]
pub fn find(text: &str) -> &str {
    lookup("", text, None, false)
}

/// Translate a constant in the same context as its [`tr_mark_in!`](crate::tr_mark_in) call.
#[must_use]
pub fn find_in(context: &str, text: &'static str) -> &'static str {
    lookup(context, text, None, false)
}

// A fixed text is used as it stands. Only a format with arguments expands doubled braces.
#[doc(hidden)]
#[must_use]
pub const fn fixed(text: &'static str) -> &'static str {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        assert!(!matches!(bytes[i], b'{' | b'}'), "pass braces as a value");
        i += 1;
    }
    text
}

#[doc(hidden)]
pub fn lookup<'a>(context: &str, text: &'a str, plural: Option<&'a str>, many: bool) -> &'a str {
    TEXTS
        .get()
        .and_then(|texts| texts.get(context, text, plural, many))
        .unwrap_or_else(|| if many { plural.unwrap_or(text) } else { text })
}

/// Walk the format just once. Braces in a file name or tag value are always plain data.
fn parts(mut text: &str, mut emit: impl FnMut(&str, Option<&str>)) -> Option<()> {
    while let Some(at) = text.find(['{', '}']) {
        emit(&text[..at], None);
        text = &text[at..];
        if text.starts_with("{{") || text.starts_with("}}") {
            emit(&text[..1], None);
            text = &text[2..];
        } else {
            let (name, rest) = text.strip_prefix('{')?.split_once('}')?;
            if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                return None;
            }
            emit("", Some(name));
            text = rest;
        }
    }
    emit(text, None);
    Some(())
}

#[doc(hidden)]
pub fn fill(text: &str, values: &[(&str, &dyn fmt::Display)]) -> String {
    let mut result = String::with_capacity(text.len());
    parts(text, |piece, name| {
        result.push_str(piece);
        if let Some(name) = name {
            let (_, value) = values
                .iter()
                .find(|(key, _)| *key == name)
                .expect("checked placeholder");
            write!(result, "{value}").expect("writing to a string");
        }
    })
    .expect("checked format");
    result
}
