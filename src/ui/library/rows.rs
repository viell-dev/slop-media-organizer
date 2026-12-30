//! What the rows of the file list are, which can be files and songs within them: how the summary
//! counts them, and what the context menu offers for those that are selected.

use std::{collections::HashSet, rc::Rc};

use gtk::{gio, prelude::*};
use media_organizer::{
    grid::{Grid, RecordId, Source as _},
    library::{Files, Playlist, Presence, Song},
    tr, tr_count,
};

use super::{super::editor::count, Library, actions, converting::songs_of_cd};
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

    fn count(self, [file, files]: [&str; 2], [song, songs]: [&str; 2]) -> String {
        match self {
            Self { songs: 0, .. } => count(self.files, file, files),
            Self { files: 0, .. } => count(self.songs, song, songs),
            _ => format!(
                "{}, {}",
                count(self.files, file, files),
                count(self.songs, song, songs)
            ),
        }
    }

    pub(super) fn text(self) -> String {
        let files = tr_count!("{files} file", "{files} files", files = self.files);
        if self.songs == 0 {
            return files;
        }
        let subtracks = tr_count!("{songs} subtrack", "{songs} subtracks", songs = self.songs);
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

    fn title(self) -> String {
        self.count(["File", "Files"], ["Subtrack", "Subtracks"])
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
            (_, None) => tr!(
                // Translators: {selected} is a number. {rows} can be “2 files, 3 subtracks”.
                "{selected} selected of {rows}",
                selected,
                rows = rows.text()
            ),
            (_, Some(_)) => tr!(
                // Translators: {rows} counts the files and subtracks that matched the search.
                "{selected} selected of {rows} found",
                selected,
                rows = rows.text()
            ),
        }
    } else {
        match (selected, searched) {
            (0, None) => rows.text(),
            (0, Some(all)) => tr_count!(
                "{files} of {all} file found",
                "{files} of {all} files found",
                all,
                files = rows.files
            ),
            (_, None) => tr_count!(
                "{selected} of {files} file selected",
                "{selected} of {files} files selected",
                files = rows.files,
                selected
            ),
            (_, Some(_)) => tr_count!(
                "{selected} of {files} found file selected",
                "{selected} of {files} found files selected",
                files = rows.files,
                selected
            ),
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
            opens |= !entry.songs().is_empty();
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
    let files = count(recordings.len(), "File", "Files");
    let rename = format!("Rename {files}");
    // Nothing can be changed on a CD, but on Linux its songs can be copied under new names.
    if on_cd {
        let songs = count(converts.files, "Song", "Songs");
        menu.append(Some(&format!("Rip {songs}")), Some("win.rip-songs"));
        if cfg!(not(windows)) {
            menu.append(Some(&rename), Some("win.rename-files"));
        }
    } else {
        let rows = selected.title();
        menu.append(Some(&format!("Edit Tags of {rows}")), Some("win.edit-tags"));
        menu.append(Some("Edit Tags (wizard)"), Some("win.edit-in-wizard"));
        if recordings.len() == 1 {
            menu.append(Some("Edit Subtracks"), Some("win.edit-subtracks"));
        }
        if opens {
            menu.append(Some("Remove Subtracks"), Some("win.remove-subtracks"));
        }
        menu.append(Some(&rename), Some("win.rename-files"));
        let rows = converts.title();
        menu.append(Some(&format!("Convert {rows}")), Some("win.convert-files"));
        replaygain::append_menu(&menu, "win.calculate-replaygain", &actions::CALCULATIONS);
    }
    let rows = playable.title();
    menu.append(
        Some(&format!("Add {rows} to Playlist")),
        Some("win.add-to-playlist"),
    );
    if opens {
        menu.append(
            Some("Add Subtracks to Playlist"),
            Some("win.add-subtracks-to-playlist"),
        );
    }
    menu.append(Some(&format!("Play {rows} Next")), Some("win.play-next"));
    if !on_cd {
        menu.append_item(&file_manager::song_item(song.as_ref()));
    }
    menu.append(Some("Select All"), Some("grid.select-all"));
    if unavailable > 0 {
        let files = count(unavailable, "File", "Files");
        menu.append(
            Some(&format!("Remove {files} from Library")),
            Some("win.forget-files"),
        );
    }
    if !on_cd && (selected.files > 0 || selected.songs == 0) {
        let files = count(selected.files, "File", "Files");
        menu.append(Some(&format!("Delete {files}")), Some("win.delete-files"));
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
                let songs = song.entry.songs().into_iter();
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
            let rows = (0..grid.rows()).filter_map(|row| grid.record_at(row));
            let rows = uncovered(rows.collect(), files).into_iter();
            rows.map(|record| files.song(record)).collect()
        })
    }

    /// Play all files of the list, starting with the first. They come after the current one of the
    /// playlist, which goes on with its other files after them.
    pub(super) fn play_listed(&self) {
        if self.add_to_playlist(self.listed_songs(), true) {
            self.player.next();
        }
    }
}
