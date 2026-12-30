//! Named configurations to choose from: those that come with the app, and those that the user
//! saves.
//!
//! What is in use is a working configuration that starts as a copy of the chosen preset. A change
//! to it does not change the preset, so the [row](row::Row) with the choice also shows whether the
//! two differ.

mod file;
mod row;

pub(super) use self::{
    file::{groups, replace},
    row::{Presettable, Row},
};

use media_organizer::{tr, tr_in};

/// What the choice shows while the settings are not those of a preset.
fn custom() -> &'static str {
    // Translators: The settings are the user's own, not those of a preset.
    tr_in!("preset", "Custom")
}

/// The same in English, which no preset can have in any language.
const CUSTOM: &str = "Custom";

/// A preset that comes with the app.
#[derive(Clone)]
pub(super) struct BuiltIn<T> {
    /// In English, so that it is the same in every language.
    name: &'static str,
    /// What the user reads.
    shown: &'static str,
    value: T,
}

impl<T> BuiltIn<T> {
    pub(super) const fn new(name: &'static str, shown: &'static str, value: T) -> Self {
        Self { name, shown, value }
    }
}

/// The presets for one thing, of which one is chosen. An index counts the built-in ones first.
#[derive(Clone)]
pub(super) struct Presets<T> {
    built_in: Vec<BuiltIn<T>>,
    own: Vec<(String, T)>,
    default: usize,
    chosen: usize,
}

impl<T> Presets<T> {
    /// Have these built-in presets, and choose the one at `default`.
    pub(super) fn new(built_in: Vec<BuiltIn<T>>, default: usize) -> Self {
        assert!(default < built_in.len(), "the default is a built-in preset");
        Self {
            built_in,
            own: Vec::new(),
            default,
            chosen: default,
        }
    }

    /// The name that the user reads, and what the preset has. A built-in one goes by its English name
    /// if the user has one with the other, from the time with another language.
    fn at(&self, index: usize) -> (&str, &T) {
        let Some(own) = index.checked_sub(self.built_in.len()) else {
            let BuiltIn { name, shown, value } = &self.built_in[index];
            let lowercase = shown.to_lowercase();
            let is_used = |(own, _): &(String, T)| own.to_lowercase() == lowercase;
            let is_used = self.own.iter().any(is_used);
            return (if is_used { *name } else { *shown }, value);
        };
        (&self.own[own].0, &self.own[own].1)
    }

    pub(super) fn index(&self) -> usize {
        self.chosen
    }

    /// The names of all presets as the user reads them, the built-in ones first.
    pub(super) fn names(&self) -> impl Iterator<Item = &str> {
        (0..self.built_in.len() + self.own.len()).map(|index| self.at(index).0)
    }

    /// The names of the built-in ones in English.
    pub(super) fn built_in_names(&self) -> impl Iterator<Item = &str> {
        self.built_in.iter().map(|preset| preset.name)
    }

    pub(super) fn chosen(&self) -> &T {
        self.at(self.chosen).1
    }

    /// The name of the chosen preset if it is one of the user's own.
    pub(super) fn own_name(&self) -> Option<&str> {
        (self.chosen >= self.built_in.len()).then(|| self.at(self.chosen).0)
    }

    /// The user's own presets.
    pub(super) fn own(&self) -> &[(String, T)] {
        &self.own
    }

    pub(super) fn default_name(&self) -> &str {
        self.at(self.default).0
    }

    /// What to call the working configuration, which differs from the chosen preset if `changed`.
    pub(super) fn label(&self, changed: bool) -> String {
        match self.own_name() {
            // Translators: {name} is a preset of the user, from which the settings differ by now.
            Some(name) if changed => tr!("{name} (changed)", name),
            None if changed => custom().to_owned(),
            _ => self.at(self.chosen).0.to_owned(),
        }
    }

    /// Choose a preset, if there is one at `index`.
    pub(super) fn choose(&mut self, index: usize) {
        if index < self.built_in.len() + self.own.len() {
            self.chosen = index;
        }
    }

    /// Choose one of the user's own presets, if there is one with that name.
    pub(super) fn choose_named(&mut self, name: &str) {
        if let Some(own) = self.position(name) {
            self.chosen = self.built_in.len() + own;
        }
    }

    /// Choose the default.
    pub(super) fn reset(&mut self) {
        self.chosen = self.default;
    }

    /// Have other presets of the user's own. The chosen one stays chosen if they still have it.
    pub(super) fn set_own(&mut self, own: Vec<(String, T)>) {
        let chosen = self.own_name().map(ToOwned::to_owned);
        let built_in = chosen.is_none().then_some(self.chosen);
        self.own.clear();
        for (name, value) in own {
            self.save(&name, value);
        }
        self.chosen = built_in.unwrap_or(self.default);
        if let Some(name) = chosen {
            self.choose_named(&name);
        }
    }

    fn position(&self, name: &str) -> Option<usize> {
        self.own.iter().position(|(own, _)| own == name)
    }

    /// Whether a name would be taken for that of a built-in preset, or for changes without one.
    ///
    /// The names in English are reserved in every language. A preset that the user already has can
    /// keep a name that only the language in use has for something else.
    fn is_reserved(&self, name: &str) -> bool {
        let lowercase = name.to_lowercase();
        let is = |known: &str| known.to_lowercase() == lowercase;
        let shown = || self.built_in.iter().map(|preset| preset.shown);
        self.built_in_names().chain([CUSTOM]).any(is)
            || (self.position(name).is_none() && shown().chain([custom()]).any(is))
    }

    /// Keep a preset of the user's own in place of one with the same name, and choose it.
    pub(super) fn save(&mut self, name: &str, value: T) {
        match self.position(name) {
            Some(own) => self.own[own].1 = value,
            None => self.own.push((name.to_owned(), value)),
        }
        self.choose_named(name);
    }

    /// Have another name and value for the chosen preset, if it is one of the user's own.
    pub(super) fn replace(&mut self, name: &str, value: T) {
        if let Some(own) = self.chosen.checked_sub(self.built_in.len()) {
            self.own[own] = (name.to_owned(), value);
        }
    }

    /// Forget the chosen preset if it is one of the user's own, and choose the default.
    pub(super) fn delete(&mut self) {
        if let Some(own) = self.chosen.checked_sub(self.built_in.len()) {
            self.own.remove(own);
            self.reset();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn presets() -> Presets<i32> {
        let built_in = [("Low", "Låg", 1), ("High", "High", 9)];
        let built_in = built_in.map(|(name, shown, value)| BuiltIn::new(name, shown, value));
        Presets::new(built_in.into(), 1)
    }

    #[test]
    fn a_change_shows_in_the_name_of_what_is_chosen() {
        let mut presets = presets();
        assert_eq!(
            (presets.label(false), *presets.chosen()),
            ("High".into(), 9)
        );
        assert_eq!(presets.label(true), "Custom");
        presets.save("Mine", 5);
        assert_eq!(
            (presets.label(false), *presets.chosen()),
            ("Mine".into(), 5)
        );
        assert_eq!(presets.label(true), "Mine (changed)");
        presets.choose(0);
        assert_eq!(
            (presets.label(false), presets.own_name()),
            ("Låg".into(), None)
        );
        presets.choose(3);
        assert_eq!(presets.label(false), "Låg", "there is no such preset");
    }

    #[test]
    fn saving_replaces_the_same_name_and_deleting_goes_back_to_the_default() {
        let mut presets = presets();
        presets.save("Mine", 5);
        presets.save("Other", 6);
        presets.save("Mine", 7);
        assert_eq!(
            presets.own(),
            [("Mine".to_owned(), 7), ("Other".to_owned(), 6)]
        );
        assert_eq!(presets.own_name(), Some("Mine"));
        presets.delete();
        assert_eq!(presets.own().len(), 1);
        assert_eq!(presets.label(false), "High");
        presets.delete();
        assert_eq!(presets.own().len(), 1, "a built-in preset stays");
        presets.choose_named("Other");
        presets.reset();
        assert_eq!(*presets.chosen(), 9);
    }

    #[test]
    fn names_that_mean_something_else_are_reserved() {
        let mut presets = presets();
        for name in ["Low", "low", "HIGH", "Custom", "custom"] {
            assert!(presets.is_reserved(name), "{name}");
        }
        assert!(presets.is_reserved("låg"), "it is taken in this language");
        // One from an earlier build stays there to be saved under another name.
        presets.set_own(vec![("custom".to_owned(), 5)]);
        presets.choose_named("custom");
        assert_eq!(presets.own_name(), Some("custom"));
        presets.save("Mine", 5);
        assert!(!presets.is_reserved("Mine") && !presets.is_reserved("Lower"));
        // One that was made in another language can be saved again.
        presets.set_own(vec![("Låg".to_owned(), 5)]);
        assert!(!presets.is_reserved("Låg") && presets.is_reserved("Low"));
        assert_eq!(presets.names().collect::<Vec<_>>(), ["Low", "High", "Låg"]);
    }

    #[test]
    fn a_choice_outlasts_other_presets_of_the_users_own() {
        let own = |names: &[(&str, i32)]| {
            let own = names
                .iter()
                .map(|(name, value)| ((*name).to_owned(), *value));
            own.collect::<Vec<_>>()
        };
        let mut presets = presets();
        presets.choose(0);
        presets.set_own(own(&[("Mine", 5), ("Other", 6)]));
        assert_eq!(presets.label(false), "Låg");
        presets.choose_named("Other");
        presets.set_own(own(&[("New", 1), ("Mine", 5), ("Other", 7)]));
        assert_eq!((presets.own_name(), *presets.chosen()), (Some("Other"), 7));
        presets.set_own(own(&[("Mine", 5)]));
        assert_eq!(
            (presets.label(false), *presets.chosen()),
            ("High".into(), 9)
        );
    }
}
