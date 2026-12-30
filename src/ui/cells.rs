//! The cells of a grid with what changes them: the commands and the dialogs that a table and the
//! form of the tag wizard have in common.

mod choose;
pub(super) mod credits;
pub(super) mod entry_limit;
mod from_name;
pub(super) mod lookup;
mod lyrics;
mod number;
pub(super) mod pictures;
pub(super) mod recovery;
mod rows;
mod split;
pub(super) mod tempo;
pub(super) mod values;

pub(super) use self::{
    choose::Choices,
    lyrics::{Asked, Text as LyricsText, open as edit_lyrics, together},
    number::open as auto_number,
    split::{joiners, open as split_cell, song, split_selected},
};
pub(super) use from_name::open as tags_from_name;

use std::{
    cell::{Ref, RefCell, RefMut},
    rc::Rc,
};

use gtk::{accessible::Property, glib, prelude::*, subclass::prelude::*};
use media_organizer::{
    folder::{names::Options, release::Words, splitting},
    grid::{Grid, Source},
    tr, tr_count,
};

use super::{dialog, editor::count, icons::Icon, soon};

/// Counts words of the library.
type LibraryWords = Box<dyn Fn(&mut Words)>;

/// Has a name stay whole from now on, or says why it cannot.
type KeepWhole = Box<dyn Fn(&str) -> Result<(), String>>;

/// What a dialog does to the grid, with the message for the status line or what is wrong.
pub(super) type Apply = Box<dyn Fn(&mut Grid) -> Result<String, String>>;

mod imp {
    use std::{
        cell::{Cell, OnceCell, RefCell},
        sync::LazyLock,
    };

    use gtk::{
        glib::{self, subclass::Signal},
        subclass::prelude::*,
    };
    use media_organizer::{
        folder::{names::Options, splitting::Rules},
        grid::Grid,
    };

    use super::{KeepWhole, LibraryWords, tempo};

    #[derive(Default)]
    pub struct Cells {
        pub(super) grid: OnceCell<RefCell<Grid>>,
        /// Counts the grids that there have been, and the changes to which columns one has.
        pub(super) generation: Cell<u64>,
        /// Counts the changes to the grid.
        pub(super) revision: Cell<u64>,
        /// Where commands say what they did.
        pub(super) status: glib::WeakRef<gtk::Label>,
        /// How **Tags from File Name** starts.
        pub(super) name_options: RefCell<Options>,
        pub(super) settings: OnceCell<std::path::PathBuf>,
        /// How names are split.
        pub(super) split_rules: RefCell<Rules>,
        pub(super) value_rules: RefCell<media_organizer::folder::values::Rules>,
        /// Keeps a name that the user no longer wants to be split, which is up to the owner.
        pub(super) keep_whole: OnceCell<KeepWhole>,
        pub(super) library_words: OnceCell<LibraryWords>,
        pub(super) listen: OnceCell<tempo::Listen>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Cells {
        const NAME: &'static str = "MediaOrganizerCells";
        type Type = super::Cells;
    }

    impl ObjectImpl for Cells {
        fn signals() -> &'static [Signal] {
            static SIGNALS: LazyLock<Vec<Signal>> =
                LazyLock::new(|| vec![Signal::builder("changed").build()]);
            &SIGNALS
        }
    }
}

glib::wrapper! {
    pub struct Cells(ObjectSubclass<imp::Cells>);
}

impl Default for Cells {
    /// These have no grid yet, which [`replace`](Self::replace) gives them.
    fn default() -> Self {
        glib::Object::new()
    }
}

impl Cells {
    /// Have this grid from now on. What dialogs that are still open were going to do to the one
    /// before, they do not do to this one.
    pub(super) fn replace(&self, grid: Grid) {
        self.outdate();
        self.report("");
        match self.imp().grid.get() {
            Some(current) => *current.borrow_mut() = grid,
            None => {
                self.imp().grid.set(RefCell::new(grid)).ok();
            }
        }
        self.notify_changed();
    }

    /// Whether there is a grid.
    pub(super) fn has_grid(&self) -> bool {
        self.imp().grid.get().is_some()
    }

    fn shared(&self) -> &RefCell<Grid> {
        self.imp().grid.get().expect("the grid is set first")
    }

    pub(super) fn grid(&self) -> Ref<'_, Grid> {
        self.shared().borrow()
    }

    /// The grid to change, about which the listeners hear at once. They have to wait with reading it.
    pub(super) fn grid_mut(&self) -> RefMut<'_, Grid> {
        let grid = self.shared().borrow_mut();
        self.notify_changed();
        grid
    }

    /// Update the source of the grid in place, if it is a `T`.
    pub(super) fn update_source<T: Source, R>(
        &self,
        update: impl FnOnce(&mut T) -> R,
    ) -> Option<R> {
        self.grid_mut().update_source(update)
    }

    /// Change the marks beside the rows, which counts neither as an edit nor as a move of the cursor.
    pub(super) fn update_marks<T: Source>(&self, update: impl FnOnce(&mut T)) {
        self.shared().borrow_mut().update_marks(update);
        self.emit_changed();
    }

    fn notify_changed(&self) {
        let revision = &self.imp().revision;
        revision.set(revision.get().wrapping_add(1));
        self.emit_changed();
    }

    fn emit_changed(&self) {
        self.emit_by_name::<()>("changed", &[]);
    }

    /// Tells one state of the grid from another.
    pub(super) fn revision(&self) -> u64 {
        self.imp().revision.get()
    }

    /// Tells the grid from others that were here, and from this one with other columns.
    pub(super) fn generation(&self) -> u64 {
        self.imp().generation.get()
    }

    /// Have what is under way for the grid no longer apply to it, as its cells can be elsewhere now.
    pub(super) fn outdate(&self) {
        let generation = &self.imp().generation;
        generation.set(generation.get().wrapping_add(1));
    }

    /// Call `changed` at once when something changes the grid. That is still borrowed then.
    pub(super) fn connect_changing(&self, changed: impl Fn() + 'static) -> glib::SignalHandlerId {
        self.connect_local("changed", false, move |_| {
            changed();
            None
        })
    }

    /// Call `changed` after the grid or its selection changes, once the change is complete.
    /// Several changes in a row lead to one call.
    pub(super) fn connect_changed(&self, changed: impl Fn() + 'static) -> glib::SignalHandlerId {
        let changed = Rc::new(changed);
        let scheduled = Rc::new(std::cell::Cell::new(false));
        self.connect_changing(move || {
            if !scheduled.replace(true) {
                let (changed, scheduled) = (changed.clone(), scheduled.clone());
                soon(move || {
                    scheduled.set(false);
                    changed();
                });
            }
        })
    }

    /// Have commands say what they did in this label.
    pub(super) fn set_status(&self, label: &gtk::Label) {
        self.imp().status.set(Some(label));
    }

    /// The label in which commands say what they did.
    #[cfg(test)]
    pub(super) fn status(&self) -> gtk::Label {
        self.imp().status.upgrade().unwrap()
    }

    pub(super) fn report(&self, message: impl AsRef<str>) {
        if let Some(status) = self.imp().status.upgrade() {
            status.set_text(message.as_ref());
        }
    }

    pub(super) fn undo(&self) {
        self.report_bulk(|grid| {
            Ok(match grid.undo() {
                // Saving settles edits, so after a save there may be nothing left here.
                0 => tr!("No unsaved change to undo.").into(),
                count => changed(count),
            })
        });
    }

    pub(super) fn redo(&self) {
        self.run_bulk(Grid::redo);
    }

    /// Run a command that changes cells, and report how many.
    pub(super) fn run_bulk(&self, apply: impl FnOnce(&mut Grid) -> usize) {
        self.report_bulk(|grid| Ok(changed(apply(grid))));
    }

    pub(super) fn report_bulk(&self, apply: impl FnOnce(&mut Grid) -> Result<String, String>) {
        let message = self.apply_bulk(apply).unwrap_or_else(|error| error);
        self.report(message);
    }

    /// Run a command, and add to its message why it left out cells.
    fn apply_bulk(
        &self,
        apply: impl FnOnce(&mut Grid) -> Result<String, String>,
    ) -> Result<String, String> {
        let (result, refusal) = self.grid_mut().refusals(apply);
        let with_refusal = |message| match refusal {
            Some(reason) => format!("{message}. {reason}"),
            None => message,
        };
        result.map(with_refusal)
    }

    /// Build a dialog for a command. Returned with it is its **Apply** button.
    pub(super) fn build_dialog(
        &self,
        parent: &gtk::Window,
        icon: Icon,
        title: &str,
        fields: impl FnOnce(&gtk::Box) -> Apply,
    ) -> (gtk::Window, gtk::Button) {
        let (dialog, content) = dialog::titled(parent, icon, title, 420);
        content.set_spacing(6);
        let apply = fields(&content);
        let error = gtk::Label::builder()
            .wrap(true)
            .xalign(0.0)
            .visible(false)
            .build();
        content.append(&error);
        let commit = gtk::Button::with_label(tr!("Apply"));
        dialog::buttons(&dialog, &content, &commit);
        let generation = self.generation();
        commit.connect_clicked(glib::clone!(
            #[weak(rename_to = cells)]
            self,
            #[weak]
            dialog,
            move |_| {
                if generation == cells.generation() {
                    match cells.apply_bulk(&apply) {
                        Ok(message) => cells.report(message),
                        Err(message) => {
                            error.set_text(&message);
                            error.set_visible(true);
                            return;
                        }
                    }
                }
                dialog.close();
            }
        ));
        (dialog, commit)
    }

    /// Set how **Tags from File Name** starts.
    pub(super) fn set_name_options(&self, options: Options) {
        self.imp().name_options.replace(options);
    }

    pub(super) fn set_settings_path(&self, path: std::path::PathBuf) {
        let _ = self.imp().settings.set(path);
    }

    fn name_options(&self) -> Options {
        self.imp().name_options.borrow().clone()
    }

    /// Count words from the library when the user asks for choices in a release column.
    pub(super) fn connect_library_words(&self, count: impl Fn(&mut Words) + 'static) {
        let words = &self.imp().library_words;
        words
            .set(Box::new(count))
            .unwrap_or_else(|_| unreachable!());
    }

    fn count_library_words(&self, words: &mut Words) {
        if let Some(count) = self.imp().library_words.get() {
            count(words);
        }
    }

    /// Set how cells with several artists are split.
    pub(super) fn set_split_rules(&self, rules: splitting::Rules) {
        self.imp().split_rules.replace(rules);
    }

    /// Set how the other text tags are divided into values.
    pub(super) fn set_value_rules(&self, rules: media_organizer::folder::values::Rules) {
        self.imp().value_rules.replace(rules);
    }

    fn split_rules(&self) -> Ref<'_, splitting::Rules> {
        self.imp().split_rules.borrow()
    }

    /// Call `keep` with a name that the user no longer wants to be split. It says why that cannot
    /// be kept.
    pub(super) fn connect_never_split(&self, keep: impl Fn(&str) -> Result<(), String> + 'static) {
        let keep_whole = &self.imp().keep_whole;
        keep_whole
            .set(Box::new(keep))
            .unwrap_or_else(|_| unreachable!());
    }

    /// Have a name stay whole from now on, or say why it cannot.
    fn keep_whole(&self, name: &str) -> Result<(), String> {
        if let Some(keep) = self.imp().keep_whole.get() {
            keep(name)?;
        }
        self.imp().split_rules.borrow_mut().whole.insert(name);
        Ok(())
    }
}

/// Add a text field with its label to a dialog, in which Enter applies all of it.
pub(super) fn entry(content: &gtk::Box, label: &str) -> gtk::Entry {
    let entry = gtk::Entry::builder().activates_default(true).build();
    entry.update_property(&[Property::Label(label)]);
    content.append(&gtk::Label::builder().label(label).xalign(0.0).build());
    content.append(&entry);
    entry
}

/// The status message after a command changed this number of `cells`.
pub(super) fn changed(cells: usize) -> String {
    match cells {
        0 => tr!("No cells changed").to_owned(),
        _ => tr_count!("{cells} cell changed", "{cells} cells changed", cells),
    }
}

/// The same for things that the user does not see as cells.
fn changed_things(number: usize, [one, several]: [&str; 2]) -> String {
    match number {
        0 => format!("No {several} changed"),
        _ => format!("{} changed", count(number, one, several)),
    }
}
