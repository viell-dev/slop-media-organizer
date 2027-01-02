//! What the library window does with the files that are selected in its list: it opens the tag editor
//! on them, or calculates their `ReplayGain`.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
};

use gtk::{glib::object::ObjectExt as _, prelude::*};
use media_organizer::{
    folder::{Album, Calculation, Opened, SEPARATOR},
    grid::{Grid, RecordId},
    library::{Edited, Entry, FileId, Files, Song},
    tags::Custom,
};

use super::{Library, editor_playback::Playback, rows, worker::Job};
use crate::ui::{
    editor::{self, Versions},
    frame::Frame,
    replaygain::dialog,
    wizard,
};

/// The files that a window was opened on.
pub(super) struct Selection {
    pub(super) files: Vec<(Rc<Entry>, PathBuf)>,
    /// What is selected of each of them.
    opened: Vec<Opened>,
    /// The live list that they are from, if they are not from a library.
    pub(super) live: Option<u64>,
}

impl Selection {
    fn for_editor(&self, custom: &Custom) -> Vec<editor::File> {
        let files = self.files.iter().zip(&self.opened);
        let files = files.map(|((entry, path), opened)| {
            let text = |tag| entry.values(tag, custom).join(SEPARATOR);
            editor::File {
                path: path.clone(),
                indexed: self.live.is_none().then(|| (entry.id, entry.kept.clone())),
                album: Album::of(text, path),
                opened: opened.clone(),
            }
        });
        files.collect()
    }

    fn ids(&self) -> impl Iterator<Item = FileId> {
        self.files.iter().map(|(entry, _)| entry.id)
    }

    /// The songs in record order, before any sort or closing of branches in the editor.
    fn songs(&self, files: &Files) -> Vec<Song> {
        let mut songs = Vec::with_capacity(self.files.len());
        let selected = |id| files.song(files.record(id).expect("a selected row"));
        for (id, opened) in self.ids().zip(&self.opened) {
            if opened.file {
                let file = selected(id);
                let folder = Rc::clone(&file.folder);
                // Those outside the search results have no record.
                let within = file.entry.songs(files.custom()).into_iter();
                let numbered = |song: Entry| Some((song.within.as_ref()?.song.number, song));
                let mut within: HashMap<_, _> = within.filter_map(numbered).collect();
                songs.push(file);
                let opened = opened.songs.iter();
                let opened = opened.filter_map(|song| within.remove(&song.number));
                songs.extend(opened.map(|entry| Song {
                    folder: Rc::clone(&folder),
                    entry: Rc::new(entry),
                }));
            } else {
                songs.extend(
                    opened
                        .songs
                        .iter()
                        .map(|song| selected(id.song(song.number))),
                );
            }
        }
        songs
    }
}

/// A file with all songs within it.
fn whole(file: &Entry, custom: &Custom) -> Opened {
    let songs = file.songs(custom).into_iter();
    let songs = songs.filter_map(|song| Some(song.within?.song));
    Opened {
        file: true,
        songs: songs.collect(),
        expanded: false,
    }
}

impl Library {
    /// The files to open a window on, if one can be opened now: those that are selected, or all in the
    /// list if none is. A song within a file stands for that. A file comes with all songs within it.
    pub(super) fn selection(&self) -> Option<Selection> {
        self.rows(rows::selected_or_all, true)
    }

    /// For an edit, include the songs of the chosen files. For measurements only the rows that were
    /// selected count, even if a recording was open.
    fn rows(
        &self,
        chosen: impl FnOnce(&Grid) -> Vec<RecordId>,
        include_songs: bool,
    ) -> Option<Selection> {
        let files: Vec<_> = self.canvas.read_grid(|grid| {
            let files = grid.source::<Files>()?;
            let mut known = HashMap::new();
            let mut selected = Vec::<((Rc<Entry>, PathBuf), Opened)>::new();
            for record in chosen(grid) {
                let song = files.song(record);
                let place = *known.entry(song.entry.id.file()).or_insert(selected.len());
                if place == selected.len() {
                    let file = (song.entry.file(), files.path(record));
                    selected.push((file, Opened::default()));
                }
                let (_, opened) = &mut selected[place];
                match &song.entry.within {
                    None if include_songs => {
                        *opened = whole(&song.entry, files.custom());
                        opened.expanded = grid.is_expanded(record).unwrap_or_default();
                    }
                    None => opened.file = true,
                    Some(_) if include_songs && opened.file => {}
                    Some(within) => opened.songs.push(within.song.clone()),
                }
            }
            Some(selected)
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
            let selected = selected.map(|song| {
                let file = Opened {
                    file: true,
                    ..Opened::default()
                };
                ((Rc::clone(&song.entry), song.path()), file)
            });
            Some(selected.collect())
        })?;
        self.opening_on(files)
    }

    /// The files and songs that **Convert Files** makes new files of.
    pub(super) fn selected_for_converting(&self) -> Option<Selection> {
        let files = self.canvas.read_grid(|grid| {
            let files = grid.source::<Files>()?;
            let selected = rows::converted(grid, files).into_iter();
            let selected = selected.map(|record| {
                let song = files.song(record);
                ((Rc::clone(&song.entry), song.path()), Opened::default())
            });
            Some(selected.collect())
        })?;
        self.opening_on(files)
    }

    pub(super) fn opening_on(
        &self,
        files: Vec<((Rc<Entry>, PathBuf), Opened)>,
    ) -> Option<Selection> {
        if files.is_empty() || self.editor().is_some() {
            return None;
        }
        // A folder still waiting to be shown would change the list under the window.
        let mut state = self.state.borrow_mut();
        state.requested = None;
        let live = state.live.as_ref().map(|live| live.serial);
        let (files, mut opened): (_, Vec<_>) = files.into_iter().unzip();
        for file in &mut opened {
            file.songs.sort_by_key(|song| song.number);
        }
        Some(Selection {
            files,
            opened,
            live,
        })
    }

    /// Open the tag editor on the selected files, or all in the list, with all songs within them.
    pub(super) fn edit_selection(self: &Rc<Self>) {
        self.edit(self.selection(), false);
    }

    /// Open the wizard on the selected files and songs, or all in the list. Each is by itself there.
    pub(super) fn edit_in_wizard(self: &Rc<Self>) {
        self.edit(self.rows(rows::selected_or_all, false), true);
    }

    fn edit(self: &Rc<Self>, selection: Option<Selection>, in_wizard: bool) {
        let Some((window, selection)) = self.window.upgrade().zip(selection) else {
            return;
        };
        let files = selection.for_editor(&self.custom_tags.current());
        let songs = self.canvas.read_grid(|grid| {
            selection.songs(grid.source::<Files>().expect("a selection of files"))
        });
        let open: HashSet<_> = match selection.live {
            Some(_) => HashSet::new(),
            None => selection.ids().collect(),
        };
        let settings = self.this.clone();
        let source = self.this.clone();
        let connect = |frame: &Frame| {
            let cells = &frame.cells;
            let playback = Playback::new(&self.player, cells, songs);
            frame.path_row.prepend(&playback.widget);
            self.state.borrow_mut().playback = Rc::downgrade(&playback);
            cells.connect_never_split(move |name| match settings.upgrade() {
                Some(library) => library.never_split(name),
                None => Ok(()),
            });
            cells.connect_library_words(move |words| {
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
        };
        let (window, closed) = (window.upcast_ref(), self.when_closed(selection));
        let (paths, custom, settings) = (&self.paths, &self.custom_tags, self.settings.borrow());
        let editor = if in_wizard {
            wizard::open_dialog(window, files, paths, custom, &settings, connect, closed)
        } else {
            editor::open_dialog(
                window,
                (files, self.file_view()),
                paths,
                custom,
                &settings,
                connect,
                closed,
            )
        };
        drop(settings);
        self.opened(&editor);
    }

    /// Ask whether to calculate this for the selected files, and save it in them.
    pub(super) fn calculate(self: &Rc<Self>, calculation: Calculation) {
        let Some((window, selection)) = self
            .window
            .upgrade()
            .zip(self.rows(Grid::selected_records, false))
        else {
            return;
        };
        let files = selection.for_editor(&self.custom_tags.current());
        // Issues name rows, which can be individual songs of the same file.
        let rows = selection.ids().zip(&selection.opened);
        let ids: Vec<_> = rows
            .flat_map(|(id, opened)| {
                let file = opened.file.then_some(id);
                file.into_iter()
                    .chain(opened.songs.iter().map(move |song| id.song(song.number)))
            })
            .collect();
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
    pub(super) fn when_closed(&self, selection: Selection) -> impl FnOnce(Versions) + 'static {
        let library = self.this.clone();
        move |versions| {
            if let Some(library) = library.upgrade() {
                let Selection { files, live, .. } = selection;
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
