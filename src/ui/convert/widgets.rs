//! The choices of the **Convert Files** window.

use gtk::{accessible::Relation, prelude::*};
use media_organizer::{incoming, tr};

use super::{
    common::{Common, line},
    places::{self, Places},
};

/// Everything above the table that only this window has.
pub(super) struct Widgets {
    pub(super) all: gtk::CheckButton,
    /// What the chosen format is good for.
    pub(super) about: gtk::Label,
    pub(super) beside: gtk::CheckButton,
    pub(super) places: Places,
}

impl Widgets {
    pub(super) fn new() -> Self {
        let option = |label: &str| gtk::CheckButton::with_mnemonic(label);
        Self {
            all: option(tr!("Show _all formats")),
            about: line(),
            beside: option(tr!("_Next to the existing files")),
            places: Places::new(&tr!(
                // Translators: {folder} is the name of a folder, which is never translated.
                "_In the folder “{folder}” of their library folder",
                folder = incoming::NAME
            )),
        }
    }

    /// The choices, around those that the other window has too.
    pub(super) fn grid(&self, common: &Common) -> gtk::Grid {
        let grid = gtk::Grid::builder()
            .row_spacing(6)
            .column_spacing(12)
            .build();
        let formats = common.attach_formats(&grid, 0);
        let list = &common.formats.list;
        list.update_relation(&[Relation::DescribedBy(&[self.about.upcast_ref()])]);
        self.all.set_margin_start(8);
        formats.append(&self.all);
        self.beside.set_group(Some(&self.places.incoming));
        self.beside.set_active(true);
        grid.attach(&self.about, 1, 1, 1, 1);
        // The advanced view says what the usual settings are.
        common
            .advanced
            .view
            .bind_property("visible", &self.about, "visible")
            .invert_boolean()
            .sync_create()
            .build();
        grid.attach(&common.advanced.view, 0, 2, 2, 1);
        grid.attach(&places::label(), 0, 3, 1, 1);
        grid.attach(&self.beside, 1, 3, 1, 1);
        grid.attach(&self.places.incoming, 1, 4, 1, 1);
        grid.attach(&self.places.other(), 1, 5, 1, 1);
        grid
    }
}
