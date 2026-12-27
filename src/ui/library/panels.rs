//! The panels around the file list: their headings, how large they are, and which are open.
//!
//! The file list takes the space that they leave. Where there is too little, it is the first to get
//! smaller. The sizes that the user chose and the open panels are kept for the next start.

use std::path::{Path, PathBuf};

use gtk::{accessible::Property, glib, prelude::*};

mod pair;

use self::pair::Pair;
use super::super::{icons::Icon, key_file, show_hand};

/// The group of the file that keeps the panels.
const GROUP: &str = "Panels";

/// The width that the panels at the sides start with.
pub(super) const WIDTH: i32 = 350;

/// The heading of a panel, with `controls` at its end.
pub(super) fn heading(title: &gtk::Label, controls: &[&gtk::Button]) -> gtk::Box {
    title.set_xalign(0.0);
    title.set_hexpand(true);
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let heading = gtk::Box::builder()
        .css_classes(["panel-heading"])
        .spacing(4)
        .build();
    heading.append(title);
    for control in controls {
        heading.append(*control);
    }
    heading
}

/// The button in the heading of a panel that closes it.
pub(super) fn close_button(name: &str, panel: &gtk::Box) -> gtk::Button {
    let label = format!("Close {name}");
    let button = gtk::Button::builder()
        .child(&Icon::Close.image())
        .tooltip_text(&label)
        .focus_on_click(false)
        .valign(gtk::Align::Center)
        .build();
    show_hand(&button);
    button.update_property(&[Property::Label(&label)]);
    let panel = panel.downgrade();
    button.connect_clicked(move |_| {
        if let Some(panel) = panel.upgrade() {
            panel.set_visible(false);
        }
    });
    button
}

/// The button that opens and closes a panel. Its icon has the color of the panel while that is
/// open, for which it has the class `<key>-toggle`.
pub(super) fn toggle(name: &str, key: &str, icon: Icon, panel: &gtk::Box) -> gtk::ToggleButton {
    let button = gtk::ToggleButton::builder()
        .child(&icon.image())
        .tooltip_text(name)
        .css_classes(["panel-toggle", &format!("{key}-toggle")])
        .focus_on_click(false)
        .has_frame(false)
        .build();
    show_hand(&button);
    button.update_property(&[Property::Label(name)]);
    panel
        .bind_property("visible", &button, "active")
        .bidirectional()
        .sync_create()
        .build();
    button
}

/// A panel at an edge of the window.
pub(super) struct Side {
    /// What the file has it as.
    key: &'static str,
    panel: gtk::Box,
    /// Has the panel at one end and the rest of the window at the other.
    pub(super) pair: Pair,
}

impl Side {
    /// Have `panel` in `split`, with the size and the state that the file has for `key`. Without
    /// one, it is open and has the size `first`, which gets the room across.
    pub(super) fn new(
        key: &'static str,
        panel: &gtk::Box,
        split: gtk::Paned,
        first: impl Fn(i32) -> i32 + 'static,
        file: &Path,
    ) -> Self {
        Self::within(key, panel, panel, split, first, file)
    }

    /// The same for a panel that is in a `part` of the window with others.
    pub(super) fn within(
        key: &'static str,
        panel: &gtk::Box,
        part: &impl IsA<gtk::Widget>,
        split: gtk::Paned,
        first: impl Fn(i32) -> i32 + 'static,
        file: &Path,
    ) -> Self {
        let stored = key_file::read(file);
        let chosen = stored.integer(GROUP, &size_key(key)).ok();
        panel.set_visible(stored.boolean(GROUP, key).unwrap_or(true));
        Self {
            key,
            panel: panel.clone(),
            pair: Pair::new(split, part, chosen.filter(|size| *size > 0), first),
        }
    }

    fn store(&self, file: &glib::KeyFile) {
        // It can be in a part of the window that is not there.
        file.set_boolean(GROUP, self.key, self.panel.get_visible());
        if let Some(size) = self.pair.chosen() {
            file.set_integer(GROUP, &size_key(self.key), size);
        }
    }
}

/// What the file has the size of a panel as.
fn size_key(key: &str) -> String {
    format!("{key}-size")
}

/// Two parts of the window side by side, or one above the other.
pub(super) fn split(
    orientation: gtk::Orientation,
    start: &impl IsA<gtk::Widget>,
    end: &impl IsA<gtk::Widget>,
) -> gtk::Paned {
    gtk::Paned::builder()
        .orientation(orientation)
        .start_child(start)
        .end_child(end)
        .build()
}

/// Every panel, and the file that keeps them.
pub(super) struct Panels {
    pub(super) file: PathBuf,
    pub(super) sides: Vec<Side>,
}

impl Panels {
    /// Show the panel that the file has as `key`.
    pub(super) fn open(&self, key: &str) {
        for edge in self.sides.iter().filter(|edge| edge.key == key) {
            edge.panel.set_visible(true);
        }
    }

    pub(super) fn store(&self) {
        let stored = key_file::change(&self.file, |file| {
            for edge in &self.sides {
                edge.store(file);
            }
        });
        if let Err(error) = stored {
            eprintln!("Could not save the panels: {error}");
        }
    }
}
