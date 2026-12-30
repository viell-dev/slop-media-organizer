//! The panels around the file list: their headings, how large they are, and which are open.
//!
//! The file list takes the space that they leave. Where there is too little, it is the first to get
//! smaller. The sizes that the user chose and the open panels are kept for the next start, as is
//! the window that has them.

use std::{
    path::{Path, PathBuf},
    rc::Rc,
};

use gtk::{accessible::Property, glib, prelude::*};
use media_organizer::tr;

mod frame;
mod pair;

pub(super) use self::frame::Frame;
use self::pair::Pair;
use super::super::{icons::Icon, key_file, show_hand};
use super::save_later::SaveLater;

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
    let label = tr!("Close {name}", name);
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
    /// The button that opens it, unless something else decides when it is open.
    toggle: Option<gtk::ToggleButton>,
    /// Has the panel at one end and the rest of the window at the other.
    pub(super) pair: Pair,
}

impl Side {
    /// Have the panel that `toggle` opens in `split`, with the size and the state that the file has
    /// for `key`. Without one, it is open and has the size `first`, which gets the room across.
    /// `part` is what the split has it in, which can be the panel itself.
    pub(super) fn new(
        key: &'static str,
        toggle: Option<&gtk::ToggleButton>,
        part: &impl IsA<gtk::Widget>,
        split: gtk::Paned,
        first: impl Fn(i32) -> i32 + 'static,
        file: &Path,
    ) -> Self {
        let stored = key_file::read(file);
        let chosen = stored.integer(GROUP, &size_key(key)).ok();
        if let Some(toggle) = toggle {
            toggle.set_active(stored.boolean(GROUP, key).unwrap_or(true));
        }
        Self {
            key,
            toggle: toggle.cloned(),
            pair: Pair::new(split, part, chosen.filter(|size| *size > 0), first),
        }
    }

    fn store(&self, file: &glib::KeyFile) {
        if let Some(toggle) = &self.toggle {
            file.set_boolean(GROUP, self.key, toggle.is_active());
        }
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

/// Every panel with the window around them, and the file that keeps them.
pub(super) struct Panels {
    pub(super) file: PathBuf,
    pub(super) frame: Frame,
    pub(super) sides: Vec<Side>,
    pub(super) save: Rc<SaveLater>,
}

impl Panels {
    /// Keep changes to the window and its panels together.
    pub(super) fn connect(&self, window: &gtk::ApplicationWindow) {
        let save = Rc::clone(&self.save);
        let resized = move |_: &gtk::ApplicationWindow| save.later();
        window.connect_default_width_notify(resized.clone());
        window.connect_default_height_notify(resized.clone());
        window.connect_maximized_notify(resized);
        for side in &self.sides {
            if let Some(toggle) = &side.toggle {
                let save = Rc::clone(&self.save);
                toggle.connect_toggled(move |_| save.later());
            }
            let save = Rc::clone(&self.save);
            side.pair.connect_moved(move || save.later());
        }
    }

    /// Show the panel that the file has as `key`.
    pub(super) fn open(&self, key: &str) {
        let side = self.sides.iter().find(|side| side.key == key);
        if let Some(toggle) = side.and_then(|side| side.toggle.as_ref()) {
            toggle.set_active(true);
        }
    }

    /// With the whole screen, `maximized` is whether the window was maximized before that.
    pub(super) fn store(&self, maximized: Option<bool>) {
        let stored = key_file::change(&self.file, |file| {
            self.frame.store(file, maximized);
            for edge in &self.sides {
                edge.store(file);
            }
        });
        if let Err(error) = stored {
            eprintln!("Could not save the panels: {error}");
        }
    }
}
