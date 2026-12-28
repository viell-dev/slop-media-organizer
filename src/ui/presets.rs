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

/// What the choice shows while the settings are not those of a preset.
const CUSTOM: &str = "Custom";

/// The presets for one thing, of which one is chosen. An index counts the built-in ones first.
#[derive(Clone)]
pub(super) struct Presets<T> {
    built_in: Vec<(String, T)>,
    own: Vec<(String, T)>,
    default: usize,
    chosen: usize,
}

impl<T> Presets<T> {
    /// Have these built-in presets, and choose the one at `default`.
    pub(super) fn new(built_in: Vec<(String, T)>, default: usize) -> Self {
        assert!(default < built_in.len(), "the default is a built-in preset");
        Self {
            built_in,
            own: Vec::new(),
            default,
            chosen: default,
        }
    }

    fn at(&self, index: usize) -> &(String, T) {
        match index.checked_sub(self.built_in.len()) {
            Some(own) => &self.own[own],
            None => &self.built_in[index],
        }
    }

    pub(super) fn index(&self) -> usize {
        self.chosen
    }

    /// The names of all presets, the built-in ones first.
    pub(super) fn names(&self) -> impl Iterator<Item = &str> {
        let presets = self.built_in.iter().chain(&self.own);
        presets.map(|(name, _)| name.as_str())
    }

    pub(super) fn chosen(&self) -> &T {
        &self.at(self.chosen).1
    }

    /// The name of the chosen preset if it is one of the user's own.
    pub(super) fn own_name(&self) -> Option<&str> {
        (self.chosen >= self.built_in.len()).then(|| self.at(self.chosen).0.as_str())
    }

    /// The user's own presets.
    pub(super) fn own(&self) -> &[(String, T)] {
        &self.own
    }

    pub(super) fn default_name(&self) -> &str {
        &self.built_in[self.default].0
    }

    /// What to call the working configuration, which differs from the chosen preset if `changed`.
    pub(super) fn label(&self, changed: bool) -> String {
        match self.own_name() {
            Some(name) if changed => format!("{name} (changed)"),
            None if changed => CUSTOM.to_owned(),
            _ => self.at(self.chosen).0.clone(),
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
    fn is_reserved(&self, name: &str) -> bool {
        let built_in = self.built_in.iter().map(|(known, _)| known.as_str());
        let mut reserved = built_in.chain([CUSTOM]);
        reserved.any(|known| known.eq_ignore_ascii_case(name))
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
        Presets::new(vec![("Low".to_owned(), 1), ("High".to_owned(), 9)], 1)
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
            ("Low".into(), None)
        );
        presets.choose(3);
        assert_eq!(presets.label(false), "Low", "there is no such preset");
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
        // One from an earlier build stays there to be saved under another name.
        presets.set_own(vec![("custom".to_owned(), 5)]);
        presets.choose_named("custom");
        assert_eq!(presets.own_name(), Some("custom"));
        presets.save("Mine", 5);
        assert!(!presets.is_reserved("Mine") && !presets.is_reserved("Lower"));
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
        assert_eq!(presets.label(false), "Low");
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
