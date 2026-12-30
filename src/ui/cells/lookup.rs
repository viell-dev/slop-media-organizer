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
    tr, tr_count, tr_in,
};

use super::{Cells, Icon, changed, dialog};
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

impl Rows {
    fn title(&self, number: usize) -> String {
        match self {
            Self::Files => tr_count!(
                "Look Up Tags for {files} File",
                "Look Up Tags for {files} Files",
                files = number
            ),
            Self::Songs(_) => tr_count!(
                "Look Up Tags for {songs} Song",
                "Look Up Tags for {songs} Songs",
                songs = number
            ),
        }
    }

    /// The heading of the column that has them.
    fn heading(&self) -> &'static str {
        match self {
            Self::Files => tr_in!("heading", "File"),
            Self::Songs(_) => tr_in!("heading", "Song"),
        }
    }

    fn in_order(&self) -> &'static str {
        match self {
            Self::Files => tr!("Match in File Order"),
            Self::Songs(_) => tr!("Match in Track Order"),
        }
    }

    /// What to do if none of them has a track.
    fn unmatched(&self) -> String {
        let command = self.in_order();
        match self {
            Self::Files => tr!(
                // Translators: {command} is “Match in File Order”.
                "No file was matched. Choose the tracks above, or “{command}”.",
                command
            ),
            Self::Songs(_) => tr!(
                // Translators: {command} is “Match in Track Order”.
                "No song was matched. Choose the tracks above, or “{command}”.",
                command
            ),
        }
    }

    fn take(&self) -> &'static str {
        match self {
            // Translators: Below it is a list of tags to choose from.
            Self::Files => tr!("Take for all matched files"),
            // Translators: Below it is a list of tags to choose from.
            Self::Songs(_) => tr!("Take for all matched songs"),
        }
    }

    /// Where the tags are that would change.
    fn before(&self) -> &'static str {
        match self {
            Self::Files => tr!("In the file"),
            // Translators: The heading above the tags as they are now.
            Self::Songs(_) => tr_in!("heading", "Now"),
        }
    }

    fn count(&self, number: usize) -> String {
        match self {
            Self::Files => tr_count!("{files} file", "{files} files", files = number),
            Self::Songs(_) => tr_count!("{songs} song", "{songs} songs", songs = number),
        }
    }

    /// What changes in so many of them.
    fn changes(&self, changes: usize, rows: usize) -> String {
        let rows = self.count(rows);
        match self {
            Self::Files => tr_count!(
                // Translators: {files} is a text such as “3 files”.
                "{cells} cell in {files} would change.",
                "{cells} cells in {files} would change.",
                cells = changes,
                files = rows
            ),
            Self::Songs(_) => tr_count!(
                // Translators: {songs} is a text such as “3 songs”.
                "{tags} tag in {songs} would change.",
                "{tags} tags in {songs} would change.",
                tags = changes,
                songs = rows
            ),
        }
    }

    fn changed(&self, changes: usize) -> String {
        match (self, changes) {
            (Self::Files, _) => changed(changes),
            (Self::Songs(_), 0) => tr!("No tags changed").to_owned(),
            (Self::Songs(_), _) => {
                tr_count!("{tags} tag changed", "{tags} tags changed", tags = changes)
            }
        }
    }
}

struct Window {
    rows: Rows,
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
        cells.report(tr!("Select the files of an album first."));
        return;
    }
    let title = rows.title(selection.files.len());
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
                    .report(tr!("Could not remember the tags. {reason}", reason));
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
            "XE" => tr!("Europe").clone_into(&mut text),
            "XW" => tr!("Worldwide").clone_into(&mut text),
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
