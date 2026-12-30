//! The line of the form for the pictures: the first one, how many more there are, and the buttons for
//! the window that edits them.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use gtk::{accessible::Property, gio, glib, prelude::*};
use media_organizer::{
    folder::pictures::{First, Summary},
    tags::pictures,
    tr, tr_count,
};

use crate::ui::{dialog, icons::Icon, picture::Preview};

/// How long the picture of the file before can stay while the next one is read. Otherwise, going
/// through an album has the same cover come and go for each song.
const STAYS: Duration = Duration::from_millis(150);

pub(super) struct Line {
    pub(super) widget: gtk::Box,
    /// Opens the window for the current file.
    pub(super) edit: gtk::Button,
    /// Opens it for all files.
    pub(super) all: gtk::Button,
    pub(super) text: gtk::Label,
    /// Says that Windows has damaged the picture.
    damage: gtk::Label,
    image: gtk::Image,
    /// What the image is to show, or `None` if there is no picture.
    wanted: RefCell<Option<First>>,
    /// What it shows.
    shown: RefCell<Option<First>>,
    is_reading: Cell<bool>,
}

impl Line {
    /// The line for a form with so many files.
    pub(super) fn new(files: usize) -> Rc<Self> {
        let button = |label: &str| {
            gtk::Button::builder()
                .label(label)
                .css_classes(["field-more"])
                .build()
        };
        let edit = button(tr!("Edit"));
        let all = button(&tr_count!(
            "Edit for All {files} File",
            "Edit for All {files} Files",
            files
        ));
        all.set_tooltip_text(Some(tr!(
            "Give all files the same cover, or change what they have"
        )));
        all.set_visible(files > 1);
        // Tab goes from value to value, and the menu has this too.
        all.set_focusable(false);
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        buttons.append(&edit);
        buttons.append(&all);
        let text = gtk::Label::builder().xalign(0.0).build();
        dialog::shorten(&text);
        let damage = gtk::Label::builder()
            .label(tr!("Damaged by Windows"))
            .tooltip_text(tr!(
                // Translators: Edit is the button beside the picture.
                "Most programs do not show this picture. Repair it with Edit."
            ))
            .css_classes(["dim-label"])
            .visible(false)
            .build();
        let name = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        name.append(&text);
        name.append(&damage);
        let about = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .valign(gtk::Align::Center)
            .spacing(6)
            .build();
        about.append(&name);
        about.append(&buttons);
        let image = gtk::Image::builder()
            .pixel_size(Preview::SIDE)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        let widget = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        widget.append(&image);
        widget.append(&about);
        let line = Self {
            widget,
            edit,
            all,
            text,
            damage,
            image,
            wanted: RefCell::default(),
            shown: RefCell::default(),
            is_reading: Cell::default(),
        };
        line.show_icon();
        Rc::new(line)
    }

    /// Show that there is no picture, or none that can be read.
    fn show_icon(&self) {
        Icon::Picture.show(&self.image);
        self.image.set_opacity(0.4);
        self.damage.set_visible(false);
    }

    pub(super) fn show(self: &Rc<Self>, summary: &Summary) {
        let text = match &*summary.text {
            "" => tr!("No pictures").into(),
            text => pictures::display_text(text),
        };
        self.text.set_text(&text);
        let refusal = summary.refusal.as_deref();
        self.edit.set_tooltip_text(Some(
            refusal.unwrap_or_else(|| tr!("Add, replace or remove pictures of this file (F4)")),
        ));
        let about = [Some(&*text), refusal].into_iter().flatten();
        let about = about.collect::<Vec<_>>().join(". ");
        self.edit.update_property(&[Property::Description(&about)]);
        if *self.wanted.borrow() == summary.first {
            return;
        }
        self.wanted.replace(summary.first.clone());
        if summary.first.is_none() {
            self.shown.take();
            self.show_icon();
            return;
        }
        let line = Rc::downgrade(self);
        glib::timeout_add_local_once(STAYS, move || {
            let line = line.upgrade();
            if let Some(line) = line.filter(|line| *line.shown.borrow() != *line.wanted.borrow()) {
                line.image.clear();
                line.damage.set_visible(false);
                // It has to be read again if the user goes back to its file.
                line.shown.take();
            }
        });
        if !self.is_reading.replace(true) {
            glib::spawn_future_local(Rc::clone(self).read());
        }
    }

    /// Read what is wanted, one picture at a time, as the user can go through the files quickly.
    async fn read(self: Rc<Self>) {
        loop {
            let wanted = self.wanted.borrow().clone();
            let Some(first) = wanted.clone().filter(|_| *self.shown.borrow() != wanted) else {
                break;
            };
            let read = gio::spawn_blocking(move || {
                let (bytes, is_damaged) = first.source.look().ok()?;
                Some((Preview::of(&bytes)?, is_damaged))
            });
            let preview = read.await.expect("reading a picture does not panic");
            if *self.wanted.borrow() != wanted {
                continue;
            }
            match preview {
                Some((preview, is_damaged)) => {
                    self.image.set_paintable(Some(preview.texture()));
                    self.image.set_opacity(1.0);
                    self.damage.set_visible(is_damaged);
                }
                None => self.show_icon(),
            }
            self.shown.replace(wanted);
        }
        self.is_reading.set(false);
    }
}
