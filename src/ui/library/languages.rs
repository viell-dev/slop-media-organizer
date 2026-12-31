//! The languages that the app offers until a library has a folder. Later they are in the settings.

use std::rc::Weak;

use gtk::{glib, prelude::*};
use media_organizer::{tr, translation::Language};

use super::Library;
use crate::ui::soon;

/// The list of the languages, with the one that the app is in. It starts again in any other one
/// that the user chooses.
pub(super) fn list(library: Weak<Library>) -> gtk::Box {
    let languages = Language::sorted();
    let labels: Vec<_> = languages.iter().map(|language| language.label()).collect();
    let labels: Vec<_> = labels.iter().map(AsRef::as_ref).collect();
    let list = gtk::DropDown::from_strings(&labels);
    let running = languages
        .iter()
        .position(|language| *language == Language::running())
        .and_then(|place| u32::try_from(place).ok())
        .expect("the app has the language that it is in");
    list.set_selected(running);
    list.connect_selected_notify(move |list| {
        let chosen = languages.get(list.selected() as usize).copied();
        let Some(chosen) = chosen.filter(|language| *language != Language::running()) else {
            return;
        };
        // The list is still open.
        soon(glib::clone!(
            #[weak]
            list,
            #[strong]
            library,
            move || {
                if let Some(library) = library.upgrade()
                    && !library.speak(chosen)
                {
                    list.set_selected(running);
                }
            }
        ));
    });
    let label = gtk::Label::builder()
        .label(tr!("_Language"))
        .use_underline(true)
        .mnemonic_widget(&list)
        .build();
    let row = gtk::Box::builder()
        .spacing(8)
        .margin_top(12)
        .halign(gtk::Align::Center)
        .build();
    row.append(&label);
    row.append(&list);
    row
}

impl Library {
    /// Keep this language and start the app again in it. Return whether it does.
    pub(super) fn speak(&self, language: Language) -> bool {
        // Another window can have opened since the user has chosen it.
        if !self.languages.is_sensitive() {
            return false;
        }
        self.restart_after(None, || {
            let old = self.settings.borrow().clone();
            let mut new = old.clone();
            new.appearance.language = Some(language);
            let kept = self.apply_settings(&old, &new);
            kept.inspect_err(|error| self.refuse(tr!("Could not save the settings"), error))
                .is_ok()
        })
    }
}
