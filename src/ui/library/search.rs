//! The search field above the file list, which narrows the list in view.
//!
//! The search holds while the user chooses other items, so the field always shows why files are
//! left out. Commands that show particular files or folders end it.

use std::{cell::RefCell, rc::Rc};

use gtk::{gdk, glib, prelude::*};
use media_organizer::{
    grid::{Grid, Position, Select},
    library::{Entry, FileId, Files, Query, Targets},
    tags::{Custom, Field},
    tr, tr_count, tr_in, tr_mark, translation,
};

use super::{Library, Navigation};
use crate::ui::{icons::Icon, show_hand};

/// The name of the key controller that leads from the field to the files found.
pub(super) const KEYS: &str = "search-keys";

/// The name of the key controller that ends the search from the list.
pub(super) const LEAVE: &str = "search-leave";

/// How many of the things that are searched the tooltip of the field names.
const MOST_NAMES: usize = 10;

pub(super) fn field() -> gtk::SearchEntry {
    const SEARCH: &str = tr_mark!("Search these files");
    let label = translation::find(SEARCH);
    let field = gtk::SearchEntry::builder()
        .placeholder_text(label)
        .max_width_chars(24)
        .width_request(100)
        .hexpand(true)
        .build();
    // The toolbar has a larger one before the field.
    if let Some(icon) = field.first_child().and_downcast::<gtk::Image>() {
        icon.set_visible(false);
    }
    field.update_property(&[gtk::accessible::Property::Label(label)]);
    field
}

/// The icon before the field, which leads to it with a click.
pub(super) fn magnifier(field: &gtk::SearchEntry) -> gtk::Image {
    let icon = Icon::Search.image();
    show_hand(&icon);
    let click = gtk::GestureClick::new();
    click.connect_pressed(glib::clone!(
        #[weak]
        field,
        move |_, _, _, _| {
            field.grab_focus();
        }
    ));
    icon.add_controller(click);
    icon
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
        self.update_search_tip();
        let weak = Rc::downgrade(self);
        let known = RefCell::new(self.custom_tags.current());
        self.custom_tags.connect(move |custom| {
            let Some(library) = weak.upgrade() else {
                return false;
            };
            library.update_search_tip();
            // Files can have values for a tag before it is defined, and after it is gone.
            let old = known.replace(custom.clone());
            let targets = library.targets(custom);
            let rekeyed: Vec<_> = old.rekeyed(custom).collect();
            let searched = |field| targets.fields.contains(field);
            library.follow_kept();
            // These decide where any tag has its values from.
            let rules = old.rules() != custom.rules();
            // Rows of the navigation tree have the values of standard tags only.
            let standard = |field: &Field| !matches!(field, Field::Custom(_));
            let relisted = !old.lists_alike(custom);
            if relisted {
                library.find_songs(custom);
            }
            if Navigation::levels_changed(&old, custom) {
                library.relearn_order();
                if library.navigation.set_tags(custom) {
                    library.show_scope();
                    return true;
                }
            }
            if relisted {
                library.follow_definitions();
                library.show_again();
                return true;
            }
            let browsed = rules || rekeyed.iter().any(standard);
            if browsed && library.follow_definitions() {
                return true;
            }
            if rules || library.targets(&old) != targets || rekeyed.iter().any(searched) {
                library.follow_targets();
            }
            true
        });
    }

    /// Have Escape end the search from the `list` of files too, once the list has no other use for
    /// the key. The files that are selected stay so, and with more than one of them, nobody knows
    /// whether the key was meant for the selection.
    pub(super) fn leave_search_from(&self, list: &impl IsA<gtk::Widget>) {
        let keys = gtk::EventControllerKey::new();
        keys.set_name(Some(LEAVE));
        let library = self.this.clone();
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let plain = (modifiers & gtk::accelerator_get_default_mod_mask()).is_empty();
            if key == gdk::Key::Escape
                && plain
                && let Some(library) = library.upgrade()
                && !library.search.text().is_empty()
                && library.canvas.read_grid(Grid::selected_count) <= 1
            {
                library.end_search();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        list.add_controller(keys);
    }

    /// Search again for what is in the field, if anything, as searches look elsewhere now.
    pub(super) fn follow_targets(&self) {
        if !self.state.borrow().query.is_empty() {
            self.search_again();
        }
    }

    /// Have the field's tooltip say what searches look at.
    pub(super) fn update_search_tip(&self) {
        let names = {
            let settings = self.settings.borrow();
            settings.search.names(&self.custom_tags.current())
        };
        let more = names.len().saturating_sub(MOST_NAMES);
        let searched = match (names.is_empty(), more) {
            (true, _) => tr_in!("tags searched", "nothing").to_owned(),
            (_, 0) => names.join(", "),
            _ => tr_count!(
                // Translators: {names} lists the first tags searched. {more} counts the others.
                "{names} and {more} more",
                "{names} and {more} more",
                more,
                names = names[..MOST_NAMES].join(", ")
            ),
        };
        self.search.set_tooltip_text(Some(&tr!(
            // Translators: {searched} lists the tags in which the library looks for the words.
            "List only files that have every word (Ctrl+F). Escape ends the search.\n\nSearched: \
             {searched}. Settings can change that.",
            searched
        )));
    }

    /// What searches look at, given the custom tags there are.
    pub(super) fn targets(&self, custom: &Custom) -> Targets {
        self.settings.borrow().search.targets(custom)
    }

    /// Narrow the list in view to the files that the text in the field finds. Selected files
    /// among them stay selected.
    pub(super) fn apply_search(&self) {
        let query = Query::new(&self.search.text());
        let ended = query.is_empty();
        {
            let mut state = self.state.borrow_mut();
            if state.query == query {
                return;
            }
            state.query = query;
        }
        self.search_again();
        if ended && self.canvas.read_grid(Grid::selected_count) > 0 {
            self.canvas.reveal_cursor();
        }
    }

    /// List the files of the chosen item that the search finds now.
    pub(super) fn search_again(&self) {
        if self.scope().is_some() {
            self.show_scope();
        } else {
            self.show_found(self.selected());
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

    /// Look at the files in the list.
    pub(super) fn with_files<R>(&self, read: impl FnOnce(&Files) -> R) -> R {
        self.canvas
            .read_grid(|grid| read(grid.source().expect("the list shows files")))
    }

    /// Whether the list in view has a file.
    pub(super) fn lists(&self, file: FileId) -> bool {
        self.with_files(|files| files.record(file).is_some())
    }

    /// Show the new states of files where they are listed, and list those in `added`.
    pub(super) fn update_files(
        &self,
        changed: impl IntoIterator<Item = Rc<Entry>>,
        added: Vec<Rc<Entry>>,
    ) {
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
