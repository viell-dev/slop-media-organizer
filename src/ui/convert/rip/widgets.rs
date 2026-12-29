//! The choices of the **Rip Songs** window.

use gtk::{accessible::Relation, prelude::*};

use super::super::common::Common;

/// Everything above the table that only this window has.
pub(super) struct Widgets {
    pub(super) album: gtk::Entry,
    pub(super) artist: gtk::Entry,
    pub(super) look_up: gtk::Button,
    pub(super) folder: gtk::Entry,
    pub(super) choose: gtk::Button,
    /// The templates for the names of the files.
    pub(super) names: gtk::DropDown,
    pub(super) again: gtk::CheckButton,
}

impl Widgets {
    pub(super) fn new() -> Self {
        let entry = || gtk::Entry::builder().hexpand(true).build();
        let folder = entry();
        folder.set_editable(false);
        folder.set_can_focus(false);
        let again = "_Read each song until two readings are the same";
        let again = gtk::CheckButton::with_mnemonic(again);
        again.set_active(true);
        again.set_tooltip_text(Some(
            "A drive can give wrong sound where a CD is scratched, without an error. Reading each song \
             once takes half as long.",
        ));
        Self {
            album: entry(),
            artist: entry(),
            look_up: gtk::Button::with_mnemonic("Look _Up Tags"),
            folder,
            choose: gtk::Button::with_mnemonic("Ch_oose"),
            names: gtk::DropDown::builder().hexpand(true).build(),
            again,
        }
    }

    /// The choices, around those that the other window has too.
    pub(super) fn grid(&self, common: &Common) -> gtk::Grid {
        let grid = gtk::Grid::builder()
            .row_spacing(6)
            .column_spacing(12)
            .build();
        let line = |widgets: &[&gtk::Widget]| {
            let line = gtk::Box::builder().spacing(8).hexpand(true).build();
            for widget in widgets {
                line.append(*widget);
            }
            line
        };
        let [album, artist, folder, names] = [
            ("A_lbum", self.album.upcast_ref::<gtk::Widget>()),
            ("A_rtist", self.artist.upcast_ref()),
            ("Folder", self.folder.upcast_ref()),
            ("_Names", self.names.upcast_ref()),
        ]
        .map(|(text, widget)| {
            let label = gtk::Label::with_mnemonic(text);
            label.set_xalign(0.0);
            label.set_mnemonic_widget(Some(widget));
            widget.update_relation(&[Relation::LabelledBy(&[label.upcast_ref()])]);
            label
        });
        let texts = line(&[
            self.album.upcast_ref(),
            artist.upcast_ref(),
            self.artist.upcast_ref(),
            self.look_up.upcast_ref(),
        ]);
        grid.attach(&album, 0, 0, 1, 1);
        grid.attach(&texts, 1, 0, 1, 1);
        common.attach_formats(&grid, 1);
        grid.attach(&common.advanced.view, 0, 2, 2, 1);
        // Below them, so that no choice moves away while it is made.
        grid.attach(&common.warnings, 0, 3, 2, 1);
        let place = line(&[self.folder.upcast_ref(), self.choose.upcast_ref()]);
        grid.attach(&folder, 0, 4, 1, 1);
        grid.attach(&place, 1, 4, 1, 1);
        grid.attach(&names, 0, 5, 1, 1);
        grid.attach(&self.names, 1, 5, 1, 1);
        grid.attach(&self.again, 1, 6, 1, 1);
        grid
    }
}
