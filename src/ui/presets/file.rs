//! The files that keep the user's own presets.

use gtk::glib;

use super::Presets;

/// What the group of a preset starts with, before a number.
const PRESET: &str = "Preset ";
/// The key of its name.
const NAME: &str = "name";

fn number(group: &str) -> Option<usize> {
    group.strip_prefix(PRESET)?.parse().ok()
}

/// The groups of the presets in a file, in their order.
pub(in crate::ui) fn groups(file: &glib::KeyFile) -> impl Iterator<Item = String> {
    let groups = file.groups();
    let numbers = groups.iter().filter_map(|group| number(group));
    let mut numbers: Vec<usize> = numbers.collect();
    numbers.sort_unstable();
    numbers
        .into_iter()
        .map(|number| format!("{PRESET}{number}"))
}

/// Have a file keep a preset in the place of those called `former`, or after the others if there are
/// none. Everything else in it stays, also what this build cannot read. `store` writes the preset to
/// its group.
pub(in crate::ui) fn replace(
    file: &glib::KeyFile,
    former: Option<&str>,
    kept: Option<(&str, impl FnOnce(&glib::KeyFile, &str))>,
) {
    let all: Vec<_> = groups(file).collect();
    let is_former = |group: &&String| {
        let name = file.string(group, NAME).ok();
        name.is_some_and(|name| former == Some(&*name))
    };
    let mut place = None;
    for group in all.iter().filter(is_former) {
        // It is there, as the file has just listed it.
        let _ = file.remove_group(group);
        place = Some(group.clone());
    }
    let Some((name, store)) = kept else { return };
    let place = place.unwrap_or_else(|| {
        let last = all.last().and_then(|group| number(group));
        format!("{PRESET}{}", last.map_or(1, |last| last.saturating_add(1)))
    });
    file.set_string(&place, NAME, name);
    store(file, &place);
}

impl<T> Presets<T> {
    /// Offer the user's own presets that a file has. `load` reads one from its group.
    pub(in crate::ui) fn load(
        &mut self,
        file: &glib::KeyFile,
        load: impl Fn(&glib::KeyFile, &str) -> Option<T>,
    ) {
        let own = groups(file).filter_map(|group| {
            let name = file.string(&group, NAME).ok()?;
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
            file.set_string(&group, NAME, name);
            store(value, file, &group);
        }
    }
}
