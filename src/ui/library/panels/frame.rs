//! The window that has the panels: how large it is, and whether it is maximized.

use std::{cell::Cell, path::Path, rc::Rc};

use gtk::{glib, prelude::*};

use super::super::super::{dialog, key_file};

/// The group of the file that keeps the window.
const GROUP: &str = "Window";

/// The keys of the file for the sides of the window, and how long they are without it.
const SIDES: [(&str, gtk::Orientation, i32); 2] = [
    ("width", gtk::Orientation::Horizontal, 1440),
    ("height", gtk::Orientation::Vertical, 900),
];

/// The window that has the panels.
pub(in crate::ui::library) struct Frame {
    window: glib::WeakRef<gtk::ApplicationWindow>,
    /// Whether it is maximized or, while it is minimized, will be so again.
    maximized: Rc<Cell<bool>>,
}

impl Frame {
    /// Have the window open as the file has it.
    pub(in crate::ui::library) fn new(window: &gtk::ApplicationWindow, file: &Path) -> Self {
        let stored = key_file::read(file);
        let [width, height] = SIDES.map(|(key, side, first)| {
            let kept = stored.integer(GROUP, key).ok().filter(|length| *length > 0);
            kept.map_or_else(
                || dialog::for_text(first, side),
                |length| length.min(dialog::most(side)),
            )
        });
        window.set_default_size(width, height);
        let maximized = Rc::new(Cell::new(false));
        window.connect_maximized_notify({
            let maximized = Rc::clone(&maximized);
            move |window| {
                if !dialog::is_minimized(window) {
                    maximized.set(window.is_maximized());
                }
            }
        });
        if stored.boolean(GROUP, "maximized").unwrap_or(false) {
            window.maximize();
        }
        Self {
            window: window.downgrade(),
            maximized,
        }
    }

    /// Have the file keep the window. With the whole screen, `before` is whether it was maximized
    /// before that.
    pub(super) fn store(&self, file: &glib::KeyFile, before: Option<bool>) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        // While the window is maximized, tiled or has the whole screen, this is the size that it
        // has without that.
        let size: [i32; 2] = window.default_size().into();
        for ((key, ..), length) in SIDES.iter().zip(size) {
            file.set_integer(GROUP, key, length);
        }
        file.set_boolean(GROUP, "maximized", before.unwrap_or(self.maximized.get()));
    }
}
