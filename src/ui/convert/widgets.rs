//! The choices of the **Convert Files** window.

use gtk::{accessible::Relation, prelude::*};
use media_organizer::convert::FOLDER;

use super::common::{Common, line};

/// Everything above the table that only this window has.
pub(super) struct Widgets {
    pub(super) all: gtk::CheckButton,
    /// What the chosen format is good for.
    pub(super) about: gtk::Label,
    pub(super) beside: gtk::CheckButton,
    pub(super) converted: gtk::CheckButton,
    pub(super) elsewhere: gtk::CheckButton,
    pub(super) choose: gtk::Button,
    /// The folder that was chosen.
    pub(super) folder: gtk::Label,
}

impl Widgets {
    pub(super) fn new() -> Self {
        let option = |label: &str| gtk::CheckButton::with_mnemonic(label);
        Self {
            all: option("Show _all formats"),
            about: line(),
            beside: option("_Next to the existing files"),
            converted: option(&format!(
                "In the folder “{FOLDER}” of their _library folder"
            )),
            elsewhere: option("In a_nother folder"),
            choose: gtk::Button::with_mnemonic("Ch_oose"),
            folder: line(),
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
        let elsewhere = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        for widget in [
            self.elsewhere.upcast_ref::<gtk::Widget>(),
            self.choose.upcast_ref(),
            self.folder.upcast_ref(),
        ] {
            elsewhere.append(widget);
        }
        self.beside.set_active(true);
        self.converted.set_group(Some(&self.beside));
        self.elsewhere.set_group(Some(&self.beside));
        let save = gtk::Label::builder().label("Save").xalign(0.0).build();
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
        // Below them, so that no choice moves away while it is made.
        grid.attach(&common.warnings, 0, 3, 2, 1);
        grid.attach(&save, 0, 4, 1, 1);
        grid.attach(&self.beside, 1, 4, 1, 1);
        grid.attach(&self.converted, 1, 5, 1, 1);
        grid.attach(&elsewhere, 1, 6, 1, 1);
        grid
    }
}
