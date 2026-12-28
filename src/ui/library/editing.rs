//! What the library window does with the files that are selected in its list: it opens the tag editor
//! on them, or calculates their `ReplayGain`.

use std::{collections::HashSet, path::PathBuf, rc::Rc};

use gtk::{glib::object::ObjectExt as _, prelude::*};
use media_organizer::{
    folder::{Album, Calculation, SEPARATOR},
    grid::RecordId,
    library::{Edited, Entry, FileId, Files, Song},
    tags::Custom,
};

use super::{Library, worker::Job};
use crate::ui::{
    editor::{self, Versions},
    replaygain::dialog,
};

/// The files that a window was opened on.
pub(super) struct Selection {
    pub(super) files: Vec<(Rc<Entry>, PathBuf)>,
    /// The live list that they are from, if they are not from a library.
    pub(super) live: Option<u64>,
}

impl Selection {
    fn for_editor(&self, custom: &Custom) -> Vec<editor::File> {
        let files = self.files.iter().map(|(entry, path)| {
            let text = |tag| entry.values(tag, custom).join(SEPARATOR);
            editor::File {
                path: path.clone(),
                indexed: self.live.is_none().then(|| (entry.id, entry.kept.clone())),
                album: Album::of(text, path),
            }
        });
        files.collect()
    }

    fn ids(&self) -> impl Iterator<Item = FileId> {
        self.files.iter().map(|(entry, _)| entry.id)
    }
}

impl Library {
    /// The files to open a window on, if one can be opened now. A song within a file stands for that.
    pub(super) fn selection(&self) -> Option<Selection> {
        let files: Vec<_> = self.canvas.read_grid(|grid| {
            let files = grid.source::<Files>()?;
            let mut known = HashSet::new();
            let mut selected = grid.selected_records();
            selected.retain(|record| known.insert(files.entry(*record).id.file()));
            let selected = selected.into_iter().map(|record| {
                let song = files.song(record);
                (song.entry.file(), files.path(record))
            });
            Some(selected.collect())
        })?;
        self.opening_on(files)
    }

    /// The same without the files of which only songs are selected.
    pub(super) fn selected_files(&self) -> Option<Selection> {
        let files = self.canvas.read_grid(|grid| {
            let files = grid.source::<Files>()?;
            let selected = grid.selected_records().into_iter();
            let selected = selected.map(|record| files.song(record));
            let selected = selected.filter(Song::is_file);
            let selected = selected.map(|song| (Rc::clone(&song.entry), song.path()));
            Some(selected.collect())
        })?;
        self.opening_on(files)
    }

    fn opening_on(&self, files: Vec<(Rc<Entry>, PathBuf)>) -> Option<Selection> {
        if files.is_empty() || self.editor().is_some() {
            return None;
        }
        // A folder still waiting to be shown would change the list under the window.
        let mut state = self.state.borrow_mut();
        state.requested = None;
        let live = state.live.as_ref().map(|live| live.serial);
        Some(Selection { files, live })
    }

    /// Open the tag editor on the selected files.
    pub(super) fn edit_selection(self: &Rc<Self>) {
        let Some((window, selection)) = self.window.upgrade().zip(self.selection()) else {
            return;
        };
        let files = selection.for_editor(&self.custom_tags.current());
        let open: HashSet<_> = match selection.live {
            Some(_) => HashSet::new(),
            None => selection.ids().collect(),
        };
        let settings = self.this.clone();
        let source = self.this.clone();
        let editor = editor::open_dialog(
            window.upcast_ref(),
            files,
            &self.paths,
            &self.custom_tags,
            &self.settings.borrow(),
            move |canvas| {
                canvas.connect_never_split(move |name| match settings.upgrade() {
                    Some(library) => library.never_split(name),
                    None => Ok(()),
                });
                canvas.connect_library_words(move |words| {
                    let Some(library) = source.upgrade() else {
                        return;
                    };
                    let custom = library.custom_tags.current();
                    for entry in &library.state.borrow().entries {
                        // Open files already count, with their current edits.
                        if !open.contains(&entry.id) {
                            let values = entry.values(words.field, &custom);
                            words.count(&values.join(SEPARATOR));
                        }
                    }
                });
            },
            self.when_closed(selection),
        );
        self.opened(&editor);
    }

    /// Ask whether to calculate this for the selected files, and save it in them.
    pub(super) fn calculate(self: &Rc<Self>, calculation: Calculation) {
        let Some((window, selection)) = self.window.upgrade().zip(self.selected_files()) else {
            return;
        };
        let files = selection.for_editor(&self.custom_tags.current());
        let ids: Vec<_> = selection.ids().collect();
        let library = self.this.clone();
        let show = move |files: Vec<RecordId>| {
            if let Some(library) = library.upgrade() {
                let files = files.into_iter().map(|file| ids[file.0 as usize]);
                library.show_files(&files.collect::<Vec<_>>());
            }
        };
        let closed = self.when_closed(selection);
        let parent = window.upcast_ref();
        let dialog = dialog::open(parent, calculation, files, &self.custom_tags, show, closed);
        self.opened(&dialog);
    }

    /// Leave the files to a window that has opened on them.
    pub(super) fn opened(&self, window: &gtk::Window) {
        self.state.borrow_mut().editor = Some(window.downgrade());
        self.update_actions();
    }

    /// Get what to do once such a window has closed.
    fn when_closed(&self, selection: Selection) -> impl FnOnce(Versions) + 'static {
        let library = self.this.clone();
        move |versions| {
            if let Some(library) = library.upgrade() {
                let Selection { files, live } = selection;
                let files = files.into_iter().zip(versions);
                let files = files.map(|((entry, path), versions)| Edited {
                    file: entry.id,
                    path,
                    versions,
                });
                library.editor_closed(files.collect(), live);
            }
        }
    }

    /// Take the values now on disk for the files the editor had open. Saved values reach the
    /// index; discarded edits were never written. `live` is the live list the files were opened
    /// from, if they were not indexed files.
    fn editor_closed(self: &Rc<Self>, files: Vec<Edited>, live: Option<u64>) {
        if let Some(serial) = live {
            self.reread_live(serial, files);
        } else if !files.is_empty() {
            self.send(Job::Reread(files));
        }
        self.window_closed();
    }

    /// Go on once a window that had files has closed.
    pub(super) fn window_closed(self: &Rc<Self>) {
        self.state.borrow_mut().editor = None;
        self.update_actions();
        self.canvas.grab_focus();
        // A folder asked for while the editor was open, such as from the command line.
        self.show_deferred();
    }
}
