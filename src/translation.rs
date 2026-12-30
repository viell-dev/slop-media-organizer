//! The words of the app, chosen once at startup. The English text is also the key in the
//! translation file. See `CONTRIBUTING.md` for what to mark and how.

mod catalog;
mod macros;
#[cfg(test)]
mod tests;

use std::{
    fmt::{self, Write},
    sync::OnceLock,
};

use catalog::Catalog;

static TEXTS: OnceLock<Catalog> = OnceLock::new();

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

    /// `GLib` gives the preferences in order, including less specific forms such as sv for `sv_SE`.
    #[must_use]
    pub fn system() -> Self {
        choose(&gtk::glib::language_names(), Self::ALL)
    }

    /// Use this language for the rest of the process.
    pub fn start(self) {
        TEXTS.get_or_init(|| Catalog::read(self.messages, false));
    }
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
#[must_use]
pub fn find(text: &'static str) -> &'static str {
    lookup("", text, None, false)
}

#[doc(hidden)]
pub fn lookup(
    context: &str,
    text: &'static str,
    plural: Option<&'static str>,
    many: bool,
) -> &'static str {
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
