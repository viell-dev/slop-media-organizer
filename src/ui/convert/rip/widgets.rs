//! The choices of the **Rip Songs** window.

use gtk::{
    accessible::{Property, Relation},
    prelude::*,
};
use media_organizer::{incoming, tr, tr_in};

use super::super::{
    common::Common,
    places::{self, Places},
};

/// Everything above the table that only this window has.
pub(super) struct Widgets {
    pub(super) album: gtk::Entry,
    pub(super) artist: gtk::Entry,
    pub(super) look_up: gtk::Button,
    pub(super) places: Places,
    /// The library folders, if there are several.
    pub(super) libraries: gtk::DropDown,
    /// The templates for the names of the files.
    pub(super) names: gtk::DropDown,
    pub(super) again: gtk::CheckButton,
    /// Whether to turn down the treble that is too loud on the disc. It only shows for such a disc.
    pub(super) treble: gtk::CheckButton,
}

impl Widgets {
    /// Given the names of the library folders.
    pub(super) fn new(libraries: &[&str]) -> Self {
        let entry = || gtk::Entry::builder().hexpand(true).build();
        let has_several = libraries.len() > 1;
        let folder = incoming::NAME;
        let places = Places::new(&if has_several {
            tr!(
                // Translators: {folder} is the name of a folder, which is never translated. The list
                // of the library folders comes after this.
                "_In the folder “{folder}” of the library folder",
                folder
            )
        } else {
            tr!(
                // Translators: {folder} is the name of a folder, which is never translated.
                "_In the folder “{folder}” of your library folder",
                folder
            )
        });
        let libraries = gtk::DropDown::from_strings(libraries);
        libraries.set_visible(has_several);
        libraries.update_property(&[Property::Label(tr!("Library folder"))]);
        let again = tr!("_Read each song until two readings are the same");
        let again = gtk::CheckButton::with_mnemonic(again);
        again.set_active(true);
        again.set_tooltip_text(Some(tr!(
            "A drive can give wrong sound where a CD is scratched, without an error. Reading each song \
             once takes half as long."
        )));
        let treble = tr!("Turn the raised treble of this CD _down");
        let treble = gtk::CheckButton::with_mnemonic(treble);
        treble.set_active(true);
        treble.set_visible(false);
        treble.set_tooltip_text(Some(tr!(
            // Translators: Pre-emphasis is a property of some old CDs.
            "This CD has pre-emphasis: its treble is louder than it should sound, and a CD player turns it \
             down again. Without this, the files have the sound exactly as it is on the CD, and sound too \
             bright."
        )));
        Self {
            album: entry(),
            artist: entry(),
            look_up: gtk::Button::with_mnemonic(tr!("Look _Up Tags")),
            places,
            libraries,
            names: gtk::DropDown::builder().hexpand(true).build(),
            again,
            treble,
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
        let [album, artist, names] = [
            (tr!("A_lbum"), self.album.upcast_ref::<gtk::Widget>()),
            (tr!("A_rtist"), self.artist.upcast_ref()),
            (
                tr_in!(
                    // Translators: The label of the list with the templates for the names of the new
                    // files.
                    "names of files",
                    "_Names"
                ),
                self.names.upcast_ref(),
            ),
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
        let incoming = line(&[
            self.places.incoming.upcast_ref(),
            self.libraries.upcast_ref(),
        ]);
        grid.attach(&places::label(), 0, 3, 1, 1);
        grid.attach(&incoming, 1, 3, 1, 1);
        grid.attach(&self.places.other(), 1, 4, 1, 1);
        grid.attach(&names, 0, 5, 1, 1);
        grid.attach(&self.names, 1, 5, 1, 1);
        grid.attach(&self.again, 1, 6, 1, 1);
        grid.attach(&self.treble, 1, 7, 1, 1);
        grid
    }
}
