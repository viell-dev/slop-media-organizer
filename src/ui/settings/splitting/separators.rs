//! The characters that separate the values of a tag.

use std::rc::Rc;

use gtk::{glib, prelude::*};
use media_organizer::{folder::values::Separators, tr};

use super::{
    super::{dialog::Draft, flag},
    VALUES,
};

pub(super) fn load(file: &glib::KeyFile) -> Separators {
    let mut separators = Separators::default();
    if let Ok(text) = file.string(VALUES, "separators") {
        separators.characters = text.into();
    }
    separators.lines = flag(file, (VALUES, "lines")).unwrap_or(separators.lines);
    separators.nul = flag(file, (VALUES, "nul")).unwrap_or(separators.nul);
    separators
}

pub(super) fn store(separators: &Separators, file: &glib::KeyFile) {
    file.set_string(VALUES, "separators", &separators.characters);
    file.set_boolean(VALUES, "lines", separators.lines);
    file.set_boolean(VALUES, "nul", separators.nul);
}

/// The fields for these.
pub(super) struct Fields {
    characters: gtk::Entry,
    lines: gtk::CheckButton,
    nul: gtk::CheckButton,
}

impl Fields {
    /// Add the fields to the page.
    pub(super) fn new(draft: &Rc<Draft>, content: &gtk::Box) -> Self {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let label = gtk::Label::with_mnemonic(tr!("Separate at each _character"));
        let characters = gtk::Entry::builder().hexpand(true).build();
        label.set_mnemonic_widget(Some(&characters));
        row.append(&label);
        row.append(&characters);
        content.append(&row);
        characters.connect_changed(glib::clone!(
            #[strong]
            draft,
            move |entry| {
                draft.change(|s| s.splitting.separators.characters = entry.text().into());
            }
        ));
        let option = |label, change: fn(&mut Separators, bool)| {
            let check = gtk::CheckButton::with_mnemonic(label);
            content.append(&check);
            check.connect_toggled(glib::clone!(
                #[strong]
                draft,
                move |check| {
                    draft.change(|s| change(&mut s.splitting.separators, check.is_active()));
                }
            ));
            check
        };
        Self {
            characters,
            lines: option(tr!("Split at _line breaks"), |s, on| s.lines = on),
            nul: option(tr!("Split at _NUL characters (shown as ␀)"), |s, on| {
                s.nul = on;
            }),
        }
    }

    pub(super) fn fill(&self, draft: &Draft) {
        let separators = draft.read(|settings| settings.splitting.separators.clone());
        self.characters.set_text(&separators.characters);
        self.lines.set_active(separators.lines);
        self.nul.set_active(separators.nul);
    }
}
