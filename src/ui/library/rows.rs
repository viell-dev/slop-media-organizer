//! What the rows of the file list are, which can be files and songs within them: how the summary
//! counts them, and what the context menu offers for those that are selected.

use std::{collections::HashSet, rc::Rc};

use gtk::{gio, prelude::*};
use media_organizer::{
    grid::{Grid, RecordId, Source as _},
    library::{Files, Playlist, Presence, Song},
    tr, tr_count,
};

use super::{At, Library, actions, converting::songs_of_cd};
use crate::ui::{file_manager, replaygain};

/// How many rows are files and how many are songs within one.
#[derive(Clone, Copy, Default)]
pub(super) struct Rows {
    files: u32,
    songs: u32,
}

impl Rows {
    /// Those of a playlist.
    pub(super) fn of_playlist(playlist: &Playlist) -> Self {
        let songs = (0..playlist.records()).map(|song| playlist.song(RecordId(song)));
        let mut rows = Self::default();
        songs.for_each(|song| rows.add(song.is_file()));
        rows
    }

    fn add(&mut self, is_file: bool) {
        if is_file {
            self.files += 1;
        } else {
            self.songs += 1;
        }
    }

    /// Those of a list, also where they are out of sight below their file.
    fn of(grid: &Grid) -> Self {
        let Some(files) = grid.source::<Files>() else {
            return Self::default();
        };
        let songs = files.songs();
        let shown = if grid.has_branches() {
            grid.top_level_rows()
        } else {
            grid.rows() - songs
        };
        Self {
            files: shown,
            songs,
        }
    }

    pub(super) fn text(self) -> String {
        let files = tr_count!("{files} file", "{files} files", files = self.files);
        if self.songs == 0 {
            return files;
        }
        let subtracks = tr_count!("{songs} subtrack", "{songs} subtracks", songs = self.songs);
        self.join(&files, subtracks)
    }

    /// The same for the name of a command.
    fn title(self) -> String {
        let files = tr_count!(
            // Translators: A part of menu items such as “Convert 2 Files”.
            "{files} File",
            "{files} Files",
            files = self.files
        );
        if self.songs == 0 {
            return files;
        }
        let subtracks = tr_count!(
            // Translators: A part of menu items such as “Convert 2 Subtracks”.
            "{songs} Subtrack",
            "{songs} Subtracks",
            songs = self.songs
        );
        self.join(&files, subtracks)
    }

    fn join(self, files: &str, subtracks: String) -> String {
        if self.files == 0 {
            subtracks
        } else {
            tr!(
                // Translators: Both values include the count and noun, as in “2 files, 3 subtracks”.
                "{files}, {subtracks}",
                files,
                subtracks
            )
        }
    }
}

/// How many rows a list with this name has and how many of them are selected. If it was searched,
/// that found them among `searched` files.
pub(super) fn summary(grid: &Grid, name: &str, searched: Option<usize>) -> String {
    let rows = Rows::of(grid);
    let selected = grid.selected_count();
    let what = if rows.songs > 0 {
        match (selected, searched) {
            (0, None) => rows.text(),
            (0, Some(all)) => tr!(
                // Translators: {rows} includes the words for files or subtracks. {all} is a number.
                "{rows} of {all} found",
                rows = rows.text(),
                all
            ),
            (_, None) => tr_count!(
                // Translators: {selected} is a number. {rows} can be “2 files, 3 subtracks”.
                "{selected} selected of {rows}",
                "{selected} selected of {rows}",
                selected,
                rows = rows.text()
            ),
            (_, Some(_)) => tr_count!(
                // Translators: {rows} counts the files and subtracks that matched the search.
                "{selected} selected of {rows} found",
                "{selected} selected of {rows} found",
                selected,
                rows = rows.text()
            ),
        }
    } else {
        let of = |rows: String| {
            tr_count!(
                // Translators: {selected} is a number. {rows} is “5 files” or “5 found files”.
                "{selected} of {rows} selected",
                "{selected} of {rows} selected",
                selected,
                rows
            )
        };
        match (selected, searched) {
            (0, None) => rows.text(),
            (0, Some(all)) => tr_count!(
                "{files} of {all} file found",
                "{files} of {all} files found",
                all,
                files = rows.files
            ),
            (_, None) => of(rows.text()),
            (_, Some(_)) => of(tr_count!(
                // Translators: A part of “2 of 5 found files selected”.
                "{files} found file",
                "{files} found files",
                files = rows.files
            )),
        }
    };
    tr!(
        // Translators: {name} is the list or folder. {what} gives its counts and selection.
        "{name} · {what}",
        name,
        what
    )
}

/// These rows without those songs whose file is among them. What is done with that covers them.
fn uncovered(mut rows: Vec<RecordId>, files: &Files) -> Vec<RecordId> {
    let whole: HashSet<_> = rows.iter().copied().collect();
    rows.retain(|&record| {
        let entry = files.entry(record);
        let file = entry.number().and(files.record(entry.id.file()));
        file.is_none_or(|file| !whole.contains(&file))
    });
    rows
}

/// The selected rows, or all that the list shows if none is selected. In both cases in their order.
pub(super) fn selected_or_all(grid: &Grid) -> Vec<RecordId> {
    let selected = grid.selected_records();
    if selected.is_empty() {
        listed(grid)
    } else {
        selected
    }
}

fn listed(grid: &Grid) -> Vec<RecordId> {
    let rows = (0..grid.rows()).filter_map(|row| grid.record_at(row));
    rows.collect()
}

/// The selected rows without those files of which songs are selected too. Those become files of their
/// own, so that the whole file is not meant.
pub(super) fn converted(grid: &Grid, files: &Files) -> Vec<RecordId> {
    let mut selected = grid.selected_records();
    let songs = selected.iter().map(|&record| files.entry(record));
    let songs = songs.filter(|entry| entry.within.is_some());
    let divided: HashSet<_> = songs.map(|entry| entry.id.file()).collect();
    selected.retain(|&record| {
        let entry = files.entry(record);
        entry.within.is_some() || !divided.contains(&entry.id)
    });
    selected
}

/// The context menu of the list, which was opened on a row or beside them.
pub(super) fn menu(grid: &Grid, record: Option<RecordId>) -> gio::MenuModel {
    let list = grid.source::<Files>();
    let song = list.zip(record).map(|(files, record)| files.song(record));
    let [mut selected, mut playable, mut converts] = [Rows::default(); 3];
    let mut recordings = HashSet::new();
    let mut unavailable = 0;
    let mut opens = false;
    let mut on_cd = false;
    if let Some(files) = list {
        for record in grid.selected_records() {
            let entry = files.entry(record);
            let is_file = entry.within.is_none();
            selected.add(is_file);
            unavailable += u32::from(is_file && entry.presence != Presence::Found);
            opens |= !entry.songs(files.custom()).is_empty();
            recordings.insert(entry.id.file());
        }
        for record in uncovered(grid.selected_records(), files) {
            playable.add(files.entry(record).within.is_none());
        }
        let mut paths = Vec::new();
        for record in converted(grid, files) {
            converts.add(files.entry(record).within.is_none());
            paths.push(files.path(record));
        }
        on_cd = songs_of_cd(paths.iter().map(|path| &**path)).is_some();
    }
    let menu = gio::Menu::new();
    // Names and places on the drive are those of files.
    let rename = tr_count!(
        "Rename {files} File",
        "Rename {files} Files",
        files = recordings.len()
    );
    // Nothing can be changed on a CD, but on Linux its songs can be copied under new names.
    if on_cd {
        let rip = tr_count!(
            // Translators: To rip is to make files of the songs on a music CD.
            "Rip {songs} Song",
            "Rip {songs} Songs",
            songs = converts.files
        );
        menu.append(Some(&rip), Some("win.rip-songs"));
        if cfg!(not(windows)) {
            menu.append(Some(&rename), Some("win.rename-files"));
        }
    } else {
        let edit = tr!(
            // Translators: {rows} is what is selected, as in “2 Files, 3 Subtracks”.
            "Edit Tags of {rows}",
            rows = selected.title()
        );
        menu.append(Some(&edit), Some("win.edit-tags"));
        let wizard = tr!("Edit Tags (wizard)");
        menu.append(Some(wizard), Some("win.edit-in-wizard"));
        if recordings.len() == 1 {
            menu.append(Some(tr!("Edit Subtracks")), Some("win.edit-subtracks"));
        }
        if opens {
            menu.append(Some(tr!("Remove Subtracks")), Some("win.remove-subtracks"));
        }
        menu.append(Some(&rename), Some("win.rename-files"));
        let convert = tr!(
            // Translators: {rows} is what is selected, as in “2 Files, 3 Subtracks”.
            "Convert {rows}",
            rows = converts.title()
        );
        menu.append(Some(&convert), Some("win.convert-files"));
        replaygain::append_menu(&menu, "win.calculate-replaygain", &actions::CALCULATIONS);
    }
    let rows = playable.title();
    // Translators: {rows} is what is selected, as in “2 Files, 3 Subtracks”.
    let add = tr!("Add {rows} to Playlist", rows);
    menu.append(Some(&add), Some("win.add-to-playlist"));
    if opens {
        menu.append(
            Some(tr!("Add Subtracks to Playlist")),
            Some("win.add-subtracks-to-playlist"),
        );
    }
    // Translators: {rows} is what is selected, as in “2 Files, 3 Subtracks”.
    let next = tr!("Play {rows} Next", rows);
    menu.append(Some(&next), Some("win.play-next"));
    if !on_cd {
        menu.append_item(&file_manager::song_item(song.as_ref()));
    }
    menu.append(Some(tr!("Select All")), Some("grid.select-all"));
    if unavailable > 0 {
        let forget = tr_count!(
            "Remove {files} File from Library",
            "Remove {files} Files from Library",
            files = unavailable
        );
        menu.append(Some(&forget), Some("win.forget-files"));
    }
    if !on_cd && (selected.files > 0 || selected.songs == 0) {
        let delete = tr_count!(
            "Delete {files} File",
            "Delete {files} Files",
            files = selected.files
        );
        menu.append(Some(&delete), Some("win.delete-files"));
    }
    menu.upcast()
}

impl Library {
    /// Whether a file of the list is selected, rather than only songs within some.
    pub(super) fn selects_files(&self) -> bool {
        self.canvas.read_grid(|grid| {
            let files = grid.source::<Files>();
            files.is_some_and(|files| grid.selects(|record| files.entry(record).within.is_none()))
        })
    }

    /// The selected rows of the list as songs for the playlist, or the songs `within` those files.
    pub(super) fn selected_songs(&self, within: bool) -> Vec<Song> {
        self.canvas.read_grid(|grid| {
            let Some(files) = grid.source::<Files>() else {
                return Vec::new();
            };
            let selected = uncovered(grid.selected_records(), files).into_iter();
            let selected = selected.map(|record| files.song(record));
            if !within {
                return selected.collect();
            }
            let selected = selected.flat_map(|song| {
                let folder = song.folder;
                let songs = song.entry.songs(files.custom()).into_iter();
                songs.map(move |entry| Song {
                    folder: Rc::clone(&folder),
                    entry: Rc::new(entry),
                })
            });
            selected.collect()
        })
    }

    /// All files of the list as songs for the playlist, in their order there.
    pub(super) fn listed_songs(&self) -> Vec<Song> {
        self.canvas.read_grid(|grid| {
            let Some(files) = grid.source::<Files>() else {
                return Vec::new();
            };
            let rows = uncovered(listed(grid), files).into_iter();
            rows.map(|record| files.song(record)).collect()
        })
    }

    /// Play all files of the list, starting with the first. They come after the current one of the
    /// playlist, which goes on with its other files after them.
    pub(super) fn play_listed(&self) {
        if self.add_to_playlist(self.listed_songs(), At::Next) {
            self.player.next();
        }
    }
}
