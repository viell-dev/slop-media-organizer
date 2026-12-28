//! The files that keep the user's own presets.

use gtk::glib;

use super::Presets;

/// What the group of a preset starts with, before a number.
const PRESET: &str = "Preset ";

/// The groups of the presets in a file, in their order.
pub(in crate::ui) fn groups(file: &glib::KeyFile) -> impl Iterator<Item = String> {
    let groups = file.groups();
    let numbers = groups
        .iter()
        .filter_map(|group| group.strip_prefix(PRESET)?.parse().ok());
    let mut numbers: Vec<usize> = numbers.collect();
    numbers.sort_unstable();
    numbers
        .into_iter()
        .map(|number| format!("{PRESET}{number}"))
}

impl<T> Presets<T> {
    /// Offer the user's own presets that a file has. `load` reads one from its group.
    pub(in crate::ui) fn load(
        &mut self,
        file: &glib::KeyFile,
        load: impl Fn(&glib::KeyFile, &str) -> Option<T>,
    ) {
        let own = groups(file).filter_map(|group| {
            let name = file.string(&group, "name").ok()?;
            Some((name.into(), load(file, &group)?))
        });
        self.set_own(own.collect());
    }

    /// Have a file keep the user's own presets instead of those that it has. `store` writes one to
    /// its group.
    pub(in crate::ui) fn store(
        &self,
        file: &glib::KeyFile,
        store: impl Fn(&T, &glib::KeyFile, &str),
    ) {
        for group in groups(file) {
            // It is there, as the file has just listed it.
            let _ = file.remove_group(&group);
        }
        for (number, (name, value)) in (1..).zip(self.own()) {
            let group = format!("{PRESET}{number}");
            file.set_string(&group, "name", name);
            store(value, file, &group);
        }
    }
}
