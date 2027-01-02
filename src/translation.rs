//! The words of the app, chosen once at startup. The English text is also the key in the
//! translation file. See `CONTRIBUTING.md` for what to mark and how.

mod catalog;
mod macros;
#[cfg(test)]
mod offered;
#[cfg(test)]
mod tests;
#[cfg(any(windows, test))]
mod windows;

use std::{
    borrow::Cow,
    fmt::{self, Write},
    sync::OnceLock,
};

use catalog::Catalog;

use crate::tr;

static TEXTS: OnceLock<Catalog> = OnceLock::new();

/// The language of the system, and the one that the app has started in.
static SYSTEM: OnceLock<Language> = OnceLock::new();
static RUNNING: OnceLock<Language> = OnceLock::new();

/// A language offered by this build.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Language {
    /// The stable name in settings and the locale for GTK.
    pub key: &'static str,
    /// Its own name, also when the app is in another language.
    pub name: &'static str,
    /// Whether a person has signed the translation off.
    checked: bool,
    messages: &'static str,
}

impl Language {
    /// The original texts, also for every text without a translation.
    pub const ENGLISH: Self = Self {
        key: "en_US",
        name: "English (United States)",
        checked: true,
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

    /// All of them in the order that a list has them, which is the same in every language.
    #[must_use]
    pub fn sorted() -> Vec<Self> {
        let mut languages = Self::ALL.to_vec();
        languages.sort_by_cached_key(|language| language.name.to_lowercase());
        languages
    }

    /// What a list to choose from has for it. That says so if nobody has signed the translation
    /// off.
    #[must_use]
    pub fn label(self) -> Cow<'static, str> {
        if self.checked {
            return self.name.into();
        }
        tr!(
            // Translators: Beside the name of a language in a list, whose translation nobody has
            // read and approved yet.
            "{language} · not checked yet",
            language = self.name
        )
        .into()
    }

    /// The first of the user's display languages that the app has, unless the environment overrides
    /// them. One that nobody has signed off does not count. It stays what it was at the start.
    #[must_use]
    pub fn system() -> Self {
        *SYSTEM.get_or_init(|| {
            #[cfg(windows)]
            if let Some(names) = windows::languages() {
                return choose(&names, Self::ALL);
            }
            choose(&gtk::glib::language_names(), Self::ALL)
        })
    }

    /// The one that the app is in.
    #[must_use]
    pub fn running() -> Self {
        RUNNING.get().copied().unwrap_or(Self::ENGLISH)
    }

    /// Use this language for the rest of the process. Call before setting `LANGUAGE` for GTK.
    pub fn start(self) {
        // Later, `LANGUAGE` hides what the system has.
        let _ = Self::system();
        RUNNING.get_or_init(|| self);
        TEXTS.get_or_init(|| Catalog::read(self.messages, false));
    }
}

fn choose(names: &[impl AsRef<str>], languages: &[Language]) -> Language {
    for name in names {
        let locale = name.as_ref().split(['.', '@']).next().unwrap_or_default();
        if matches!(locale, "en" | "C" | "POSIX") {
            break;
        }
        let is_it = |language: &&Language| language.checked && language.key == locale;
        if let Some(language) = languages.iter().find(is_it) {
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

/// A marked text in every language that the app has.
#[must_use]
pub fn everywhere(text: &str) -> Vec<String> {
    let languages = Language::ALL.iter();
    let found = languages.map(|language| {
        let texts = Catalog::read(language.messages, false);
        let translated = texts.get("", text, None, false);
        translated.unwrap_or(text).to_owned()
    });
    found.collect()
}

/// Translate a constant in the same context as its [`tr_mark_in!`](crate::tr_mark_in) call.
#[must_use]
pub fn find_in(context: &str, text: &'static str) -> &'static str {
    lookup(context, text, None, false)
}

/// A name or a value in the quotation marks of the language.
#[must_use]
pub fn quoted(text: &str) -> String {
    tr!(
        // Translators: The quotation marks around a name, a value or a literal text.
        "“{text}”",
        text
    )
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
