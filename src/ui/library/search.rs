//! The search field above the file list, which narrows the list in view.
//!
//! The search holds while the user chooses other items, so the field always shows why files are
//! left out. Commands that show particular files or folders end it.

use std::rc::Rc;

use gtk::{gdk, glib, prelude::*};
use slop_media_organizer::{
    grid::{Grid, Position, Select},
    library::{Entry, Files, Query},
};

use super::Library;

/// The name of the key controller that leads from the field to the files found.
pub(super) const KEYS: &str = "search-keys";

pub(super) fn field() -> gtk::SearchEntry {
    let field = gtk::SearchEntry::builder()
        .placeholder_text("Search these files")
        .tooltip_text(
            "List only files with every word in their name, folder or tags (Ctrl+F). Escape ends \
             the search.",
        )
        .width_request(260)
        .margin_end(8)
        .margin_top(4)
        .margin_bottom(4)
        .build();
    field.update_property(&[gtk::accessible::Property::Label("Search these files")]);
    field
}

impl Library {
    pub(super) fn connect_search(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.search.connect_search_changed(move |_| {
            if let Some(library) = weak.upgrade() {
                library.apply_search();
            }
        });
        let weak = Rc::downgrade(self);
        self.search.connect_activate(move |_| {
            if let Some(library) = weak.upgrade() {
                library.enter_results();
            }
        });
        let weak = Rc::downgrade(self);
        self.search.connect_stop_search(move |_| {
            if let Some(library) = weak.upgrade() {
                library.end_search();
                library.canvas.grab_focus();
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_name(Some(KEYS));
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Down
                && let Some(library) = weak.upgrade()
            {
                library.enter_results();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        self.search.add_controller(keys);
    }

    /// Narrow the list in view to the files that the text in the field finds. Selected files
    /// among them stay selected.
    fn apply_search(&self) {
        let query = Query::new(&self.search.text());
        let ended = query.is_empty();
        {
            let mut state = self.state.borrow_mut();
            if state.query == query {
                return;
            }
            state.query = query;
        }
        if self.navigation.scope().is_some() {
            self.show_scope();
        } else {
            self.show_found(self.kept());
        }
        if ended && self.canvas.read_grid(Grid::selected_count) > 0 {
            self.canvas.reveal_cursor();
        }
    }

    /// List every file again. Does nothing without a search.
    pub(super) fn end_search(&self) {
        self.search.set_text("");
        self.apply_search();
    }

    /// Go on to the files found. The first one is selected unless some already are, so that the
    /// arrow keys and Edit Tags continue from there.
    fn enter_results(&self) {
        // The list follows the text with a short delay, which is over now.
        self.apply_search();
        if self.canvas.read_grid(Grid::rows) == 0 {
            return;
        }
        if self.canvas.read_grid(Grid::selected_count) == 0 {
            self.canvas
                .with_grid(|grid| grid.select(Position::default(), Select::Replace));
            self.canvas.reveal_cursor();
        }
        self.canvas.grab_focus();
    }

    /// The files among `changed` that the list does not have. Their new names or tags may be
    /// what the search asks for.
    pub(super) fn unlisted(&self, changed: &[Rc<Entry>]) -> Vec<Rc<Entry>> {
        self.canvas.read_grid(|grid| {
            let Some(files) = grid.source::<Files>() else {
                return Vec::new();
            };
            let unlisted = changed
                .iter()
                .filter(|entry| files.record(entry.id).is_none());
            unlisted.cloned().collect()
        })
    }

    /// Show the new states of files where they are listed, and list those in `added`.
    pub(super) fn update_files(&self, changed: Vec<Rc<Entry>>, added: Vec<Rc<Entry>>) {
        self.canvas.with_grid(|grid| {
            grid.extend_source(|files: &mut Files| {
                for entry in changed {
                    files.replace(entry);
                }
                for entry in added {
                    files.push(entry);
                }
            });
        });
    }
}
