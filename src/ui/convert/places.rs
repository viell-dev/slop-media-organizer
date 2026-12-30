//! The places for new files that both windows have: the folder for them in a library folder, and
//! any other one.

use std::path::Path;

use gtk::prelude::*;
use media_organizer::{tr, tr_in};

use super::common::line;
use crate::ui::library::printable;

pub(super) struct Places {
    pub(super) incoming: gtk::CheckButton,
    pub(super) elsewhere: gtk::CheckButton,
    pub(super) choose: gtk::Button,
    /// The other folder.
    folder: gtk::Label,
}

impl Places {
    /// `incoming` is the label of the choice for the folder for new files.
    pub(super) fn new(incoming: &str) -> Self {
        let this = Self {
            incoming: gtk::CheckButton::with_mnemonic(incoming),
            elsewhere: gtk::CheckButton::with_mnemonic(tr!("In anoth_er folder")),
            choose: gtk::Button::with_mnemonic(tr!("Ch_oose")),
            folder: line(),
        };
        this.elsewhere.set_group(Some(&this.incoming));
        this
    }

    /// The row for the other folder.
    pub(super) fn other(&self) -> gtk::Box {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.append(&self.elsewhere);
        row.append(&self.choose);
        row.append(&self.folder);
        row
    }

    pub(super) fn show_folder(&self, folder: &Path) {
        self.folder.set_text(&printable(&folder.to_string_lossy()));
    }

    /// Say why there is no folder for new files, or offer it.
    pub(super) fn offer_incoming(&self, trouble: Option<&str>) {
        self.incoming.set_sensitive(trouble.is_none());
        self.incoming.set_tooltip_text(trouble);
    }
}

/// The label in front of the places.
pub(super) fn label() -> gtk::Label {
    let text = tr_in!(
        // Translators: The label in front of the places for new files, such as “Next to the existing
        // files” and “In another folder”.
        "place for new files",
        "Save"
    );
    gtk::Label::builder().label(text).xalign(0.0).build()
}

/// Choose this option, and tell `changed` in any case, also if it was the chosen one before.
pub(super) fn take(option: &gtk::CheckButton, changed: impl FnOnce()) {
    if option.is_active() {
        changed();
    } else {
        option.set_active(true);
    }
}

/// Call back when one of these options is chosen.
pub(super) fn connect_chosen(options: &[&gtk::CheckButton], chosen: impl Fn() + Clone + 'static) {
    for option in options {
        let chosen = chosen.clone();
        option.connect_toggled(move |option| {
            if option.is_active() {
                chosen();
            }
        });
    }
}
