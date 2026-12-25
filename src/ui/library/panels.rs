//! The panels around the file list: their headings, how large they are, and which are open.
//!
//! The file list takes the space that they leave. The sizes and the open panels are kept for the
//! next start.

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
};

use gtk::{accessible::Property, glib, prelude::*};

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
    /// Has the panel at one end and the file list at the other.
    pub(super) paned: gtk::Paned,
    /// How wide it is at a side, or how high at the bottom, while it is not in view.
    size: Cell<i32>,
}

impl Side {
    /// Have `panel` at the start of a new pair with `rest`.
    pub(super) fn start(
        key: &'static str,
        panel: &gtk::Box,
        rest: &impl IsA<gtk::Widget>,
        file: &Path,
    ) -> Rc<Self> {
        let edge = Self::new(key, panel, gtk::Orientation::Horizontal, WIDTH, file);
        edge.paned.set_start_child(Some(panel));
        edge.paned.set_end_child(Some(rest));
        edge.paned.set_resize_start_child(false);
        edge.paned.set_position(edge.size.get());
        edge
    }

    /// Have `panel` at the end of a new pair with `rest`. It starts with `size` if the file has
    /// none.
    pub(super) fn end(
        key: &'static str,
        rest: &impl IsA<gtk::Widget>,
        panel: &gtk::Box,
        orientation: gtk::Orientation,
        size: i32,
        file: &Path,
    ) -> Rc<Self> {
        let edge = Self::new(key, panel, orientation, size, file);
        edge.paned.set_start_child(Some(rest));
        edge.paned.set_end_child(Some(panel));
        edge.paned.set_resize_end_child(false);
        edge.settle();
        edge
    }

    fn new(
        key: &'static str,
        panel: &gtk::Box,
        orientation: gtk::Orientation,
        size: i32,
        file: &Path,
    ) -> Rc<Self> {
        let stored = key_file::read(file);
        let kept = stored.integer(GROUP, &format!("{key}-size")).ok();
        let open = stored.boolean(GROUP, key).unwrap_or(true);
        panel.set_visible(open);
        let pair = gtk::Paned::builder()
            .orientation(orientation)
            .shrink_start_child(false)
            .shrink_end_child(false)
            .hexpand(true)
            .vexpand(true)
            .build();
        let edge = Rc::new(Self {
            key,
            panel: panel.clone(),
            paned: pair,
            size: Cell::new(kept.filter(|size| *size > 0).unwrap_or(size)),
        });
        let weak = Rc::downgrade(&edge);
        panel.connect_visible_notify(move |panel| {
            if let Some(edge) = weak.upgrade().filter(|_| !panel.is_visible()) {
                edge.size.set(edge.measured());
            }
        });
        edge
    }

    /// Give a panel at the end its size as soon as the place of the edge can be told, which it is
    /// counted from the other end for.
    fn settle(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let set = Cell::new(false);
        self.panel.connect_map(move |panel| {
            let Some(edge) = weak.upgrade().filter(|_| !set.replace(true)) else {
                return;
            };
            let size = edge.size.get();
            if edge.paned.orientation() == gtk::Orientation::Horizontal {
                panel.set_width_request(size);
            } else {
                panel.set_height_request(size);
            }
            // It has the size from the first frame on, and may be made smaller after that.
            let frames = Cell::new(0);
            edge.paned.add_tick_callback(glib::clone!(
                #[weak]
                panel,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move |paned, _| {
                    if frames.replace(frames.get() + 1) == 0 {
                        return glib::ControlFlow::Continue;
                    }
                    paned.set_position(paned.position());
                    panel.set_size_request(-1, -1);
                    glib::ControlFlow::Break
                }
            ));
        });
    }

    fn measured(&self) -> i32 {
        let at_start = self.paned.start_child().as_ref() == Some(self.panel.upcast_ref());
        let (whole, handle) = if self.paned.orientation() == gtk::Orientation::Horizontal {
            (self.paned.width(), 1)
        } else {
            (self.paned.height(), 1)
        };
        if whole == 0 {
            // It was never in view.
            self.size.get()
        } else if at_start {
            self.paned.position()
        } else {
            whole - self.paned.position() - handle
        }
    }

    fn store(&self, file: &glib::KeyFile) {
        let open = self.panel.is_visible();
        let size = if open {
            self.measured()
        } else {
            self.size.get()
        };
        file.set_boolean(GROUP, self.key, open);
        file.set_integer(GROUP, &format!("{}-size", self.key), size);
    }
}

/// Every panel, and the file that keeps them.
pub(super) struct Panels {
    pub(super) file: PathBuf,
    pub(super) sides: Vec<Rc<Side>>,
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
