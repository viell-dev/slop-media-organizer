//! One modal window for both tag editors. Only the worker gets the request. The grid and
//! the result widgets stay on the main thread.

mod compare;
mod cover;
mod search;

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use gtk::{glib, prelude::*, subclass::prelude::*};
use media_organizer::{
    folder::lookup::{Choices, Selection},
    musicbrainz::{Answer, Client, Edition, Request},
    tags::{Field, release},
};

use super::{Cells, Icon, changed_things, count, dialog};
use crate::ui::key_file;

const GROUP: &str = "MusicBrainz";
const KEY: &str = "Take";

#[cfg(test)]
thread_local! {
    pub(in crate::ui) static PORT: Cell<u16> = const { Cell::new(0) };
}

/// What the window is for.
pub(in crate::ui) enum Rows {
    Files,
    /// The songs of a CD, which are no files yet, by their numbers on it.
    Songs(Vec<u8>),
}

/// What the window calls the rows that it is for.
struct Wording {
    one: &'static str,
    several: &'static str,
    /// The same as a title.
    title: [&'static str; 2],
    in_order: &'static str,
    /// Where the tags are that would change.
    before: &'static str,
    /// What changes in each of them.
    things: [&'static str; 2],
}

const FILES: Wording = Wording {
    one: "file",
    several: "files",
    title: ["File", "Files"],
    in_order: "Match in File Order",
    before: "In the file",
    things: ["cell", "cells"],
};

const SONGS: Wording = Wording {
    one: "song",
    several: "songs",
    title: ["Song", "Songs"],
    in_order: "Match in Track Order",
    before: "Now",
    things: ["tag", "tags"],
};

struct Window {
    rows: Rows,
    words: &'static Wording,
    dialog: glib::WeakRef<gtk::Window>,
    cells: Cells,
    generation: u64,
    selection: Selection,
    client: Client,
    cover: RefCell<Option<Rc<cover::Cover>>>,
    pending: RefCell<Option<Arc<AtomicBool>>>,
    search: search::Search,
    compare: RefCell<Option<Rc<compare::Compare>>>,
    content: gtk::Box,
    choices: RefCell<Choices>,
}

pub(in crate::ui) fn open(cells: &Cells, parent: &gtk::Window, rows: Rows) {
    let selection = Selection::new(&cells.grid());
    if selection.files.is_empty() {
        cells.report("Select the files of an album first.");
        return;
    }
    let words = match rows {
        Rows::Files => &FILES,
        Rows::Songs(_) => &SONGS,
    };
    let [one, several] = words.title;
    let title = count(selection.files.len(), one, several);
    let title = format!("Look Up Tags for {title}");
    let (window, content) = dialog::titled(parent, Icon::Search, &title, 1090);
    dialog::set_height(&window, 742);
    let search = search::Search::new(&selection);
    content.append(&search.page);
    let mut choices = Choices {
        overwrite: cells.name_options().overwrite,
        ..Choices::default()
    };
    if let Some(path) = cells.imp().settings.get()
        && let Some(keys) = key_file::texts(&key_file::read(path), GROUP, KEY)
    {
        choices.take = keys.iter().filter_map(|s| Field::from_key(s)).collect();
    }
    let this = Rc::new(Window {
        rows,
        words,
        dialog: window.downgrade(),
        cells: cells.clone(),
        generation: cells.generation(),
        selection,
        #[cfg(not(test))]
        client: Client::default(),
        #[cfg(test)]
        client: Client::loopback(PORT.get()),
        cover: RefCell::default(),
        pending: RefCell::default(),
        search,
        compare: RefCell::default(),
        content,
        choices: RefCell::new(choices),
    });
    this.connect();
    let handler = cells.connect_changed(glib::clone!(
        #[weak]
        this,
        move || {
            if let Some(compare) = this.compare.borrow().as_ref() {
                compare.refresh();
            }
        }
    ));
    let handler = Cell::new(Some(handler));
    window.connect_destroy(glib::clone!(
        #[weak]
        cells,
        move |_| {
            if let Some(id) = handler.take() {
                cells.disconnect(id);
            }
        }
    ));
    this.search.album.grab_focus();
    window.connect_close_request(move |_| {
        this.stop();
        glib::Propagation::Proceed
    });
    window.present();
}

impl Window {
    fn remember(&self) {
        if let Some(path) = self.cells.imp().settings.get() {
            let keys: Vec<_> = self
                .choices
                .borrow()
                .take
                .iter()
                .map(|tag| tag.key())
                .collect();
            if let Err(reason) = key_file::change(path, |file| {
                key_file::set_texts(file, GROUP, KEY, keys.iter().map(AsRef::as_ref));
            }) {
                self.cells
                    .report(format!("Could not remember the tags. {reason}"));
            }
        }
    }

    fn close(&self) {
        if let Some(window) = self.dialog.upgrade() {
            window.close();
        }
    }

    fn stop(&self) {
        if let Some(stop) = self.pending.take() {
            stop.store(true, Ordering::Relaxed);
        }
    }

    fn back(&self) {
        if let Some(compare) = self.compare.take() {
            self.content.remove(&compare.page);
        }
        self.search.page.set_visible(true);
        self.search.results.grab_focus();
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.stop();
    }
}

fn horizontal() -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, 8)
}
fn vertical() -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, 8)
}

fn label(text: &str) -> gtk::Label {
    gtk::Label::builder().label(text).xalign(0.0).build()
}

fn column(text: &str, width: i32) -> gtk::Label {
    let cell = label(text);
    cell.set_ellipsize(gtk::pango::EllipsizeMode::End);
    cell.set_width_chars(1);
    cell.set_max_width_chars(1);
    cell.set_size_request(width * 8, -1);
    cell.set_hexpand(true);
    cell.set_tooltip_text(Some(text));
    cell
}

/// A text that has the same width in all rows, whatever else is in them.
fn narrow(text: &str, characters: i32) -> gtk::Label {
    let cell = label(text);
    cell.set_ellipsize(gtk::pango::EllipsizeMode::End);
    cell.set_width_chars(characters);
    cell.set_max_width_chars(characters);
    cell
}

fn scroll(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .child(child)
        .vexpand(true)
        .has_frame(true)
        .min_content_height(100)
        .build()
}

fn value(edition: &Edition, tag: Field) -> String {
    let Some(values) = edition.tags.get(&tag) else {
        return String::new();
    };
    if tag == Field::ReleaseType {
        return values
            .iter()
            .map(|value| release::display_value(value))
            .collect::<Vec<_>>()
            .join("; ");
    }
    let mut text = values.join("; ");
    if tag == Field::ReleaseCountry {
        match text.as_str() {
            "XE" => "Europe".clone_into(&mut text),
            "XW" => "Worldwide".clone_into(&mut text),
            _ => (),
        }
    }
    text
}

fn row() -> gtk::Box {
    let row = horizontal();
    row.set_margin_start(6);
    row.set_margin_end(6);
    row.set_margin_top(3);
    row.set_margin_bottom(3);
    row
}
