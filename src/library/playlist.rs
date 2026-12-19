//! A playlist as grid records: its songs, and how far it has come.
//!
//! It is played in the order in which its [`Grid`] shows the songs, so a sorted playlist plays
//! sorted. What depends on that order therefore takes the grid.

use std::{
    borrow::Cow,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
};

use super::{Content, Entry, view::file_text};
use crate::{
    folder::{Column, Columns, printable},
    grid::{CellId, FieldId, Grid, Mark, Position, RecordId, Source},
    tags::Custom,
};

/// The mark of the song that the playlist is at.
const CURRENT: Mark = Mark {
    symbol: "▶",
    meaning: "current song",
};

/// The mark of a song that could not be played.
const FAILED: Mark = Mark {
    symbol: "⚠",
    meaning: "could not be played",
};

/// A file in a playlist.
#[derive(Clone, Debug)]
pub struct Song {
    /// The folder that the entry's path starts from.
    pub folder: Rc<Path>,
    /// The file's last known state.
    pub entry: Rc<Entry>,
}

impl Song {
    /// The full path of the file.
    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.folder.join(&self.entry.path)
    }
}

/// How far a playlist has come.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Place {
    /// Before its first song.
    #[default]
    Start,
    /// At this song, the last one that was started.
    At(RecordId),
    /// Where the last song that was started has since been removed: before this song, or after
    /// all of them.
    Before(Option<RecordId>),
}

/// Songs as read-only grid records with the columns of the file list. A song can be in it
/// several times.
pub struct Playlist {
    columns: Columns,
    songs: Vec<Song>,
    /// Where each file is in the playlist.
    records: HashMap<PathBuf, Vec<RecordId>>,
    /// Why songs could not be played when they last were to be.
    failures: HashMap<RecordId, String>,
    place: Place,
    /// How often the songs or their order have changed.
    revision: u64,
}

impl Playlist {
    /// An empty playlist, with a column for each custom tag in `custom` after the fixed ones.
    #[must_use]
    pub fn new(custom: Custom) -> Self {
        Self {
            columns: Columns::new(custom),
            songs: Vec::new(),
            records: HashMap::new(),
            failures: HashMap::new(),
            place: Place::Start,
            revision: 0,
        }
    }

    /// The custom tags that have columns.
    #[must_use]
    pub fn custom(&self) -> &Custom {
        self.columns.custom()
    }

    /// Show the columns for another set of custom tags, as
    /// [`Files::set_custom`](super::Files::set_custom) does.
    pub fn set_custom(&mut self, custom: &Custom) -> Vec<Option<FieldId>> {
        let columns = Columns::new(custom.clone());
        let mapping = self.columns.mapping(&columns);
        self.columns = columns;
        mapping
    }

    /// Add songs at the end, to be used with [`Grid::extend_source`].
    ///
    /// # Panics
    ///
    /// Panics if there are more songs than fit in a `u32`.
    pub fn add(&mut self, songs: impl IntoIterator<Item = Song>) {
        for song in songs {
            let record = RecordId(self.records());
            if self.place == Place::Before(None) {
                self.place = Place::Before(Some(record));
            }
            self.records.entry(song.path()).or_default().push(record);
            self.songs.push(song);
        }
        self.revision += 1;
    }

    /// A number that is another one after songs were added, moved or removed. Sorting the grid
    /// leaves it.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Return a valid record's song.
    #[must_use]
    pub fn song(&self, record: RecordId) -> &Song {
        &self.songs[record.0 as usize]
    }

    /// The length of all songs together in milliseconds, as far as it is known.
    #[must_use]
    pub fn duration_ms(&self) -> u64 {
        let lengths = self.songs.iter().map(|song| match &song.entry.content {
            Content::Readable(info) => info.duration_ms,
            Content::Unread | Content::Unreadable { .. } => 0,
        });
        lengths.fold(0, u64::saturating_add)
    }

    /// Whether the file at a path is in the playlist.
    #[must_use]
    pub fn contains(&self, path: &Path) -> bool {
        self.records.contains_key(path)
    }

    /// Take the new state of a file wherever the playlist has it.
    pub fn update(&mut self, song: &Song) {
        for record in self.records.get(&song.path()).into_iter().flatten() {
            self.songs[record.0 as usize] = song.clone();
        }
    }

    /// Return the song that the playlist is at, if that is still in it.
    #[must_use]
    pub fn current(&self) -> Option<RecordId> {
        match self.place {
            Place::At(record) => Some(record),
            Place::Start | Place::Before(_) => None,
        }
    }

    /// Be at a valid record's song, as it is started.
    pub fn start(&mut self, record: RecordId) {
        self.failures.remove(&record);
        self.place = Place::At(record);
    }

    /// Go on from where the playlist was when it was stored: the row that [`place`](Self::place)
    /// gave, in a playlist with the songs in the order they had then.
    pub fn resume(&mut self, row: u32, current: bool) {
        let record = (row < self.records()).then_some(RecordId(row));
        self.place = match record {
            Some(record) if current => Place::At(record),
            None if self.songs.is_empty() => Place::Start,
            record => Place::Before(record),
        };
    }

    /// Return the row of the current song and `true`, or if there is none, the row of the next
    /// one and `false`.
    #[must_use]
    pub fn place(grid: &Grid) -> Option<(u32, bool)> {
        Some(match grid.source::<Self>()?.place {
            Place::Start => (0, false),
            Place::At(record) => (grid.row_of(record), true),
            Place::Before(Some(record)) => (grid.row_of(record), false),
            Place::Before(None) => (grid.rows(), false),
        })
    }

    /// Mark the current song as one that could not be played, for this reason.
    pub fn fail(&mut self, reason: String) {
        if let Some(record) = self.current() {
            self.failures.insert(record, reason);
        }
    }

    /// Return the song to play after the current one, in the order of the grid that shows the
    /// playlist.
    #[must_use]
    pub fn next(grid: &Grid) -> Option<RecordId> {
        match grid.source::<Self>()?.place {
            Place::Start => grid.record_at(0),
            Place::At(record) => grid.record_at(grid.row_of(record) + 1),
            Place::Before(record) => record,
        }
    }

    /// Return the song to play before the current one, as [`next`](Self::next) does.
    #[must_use]
    pub fn previous(grid: &Grid) -> Option<RecordId> {
        let row = match grid.source::<Self>()?.place {
            Place::Start => 0,
            Place::At(record) | Place::Before(Some(record)) => grid.row_of(record),
            Place::Before(None) => grid.rows(),
        };
        grid.record_at(row.checked_sub(1)?)
    }

    /// Make the grid of the playlist without any songs.
    #[must_use]
    pub fn cleared(grid: &Grid) -> Option<Grid> {
        Self::arranged(grid, &[])
    }

    /// Make the grid of the playlist without the selected songs. The song after them is
    /// selected, or else the last one. Returns `None` if none is selected.
    #[must_use]
    pub fn without_selected(grid: &Grid) -> Option<Grid> {
        let rows = shown(grid);
        let last = rows.iter().rposition(|&(_, selected)| selected)?;
        let kept = |rows: &[(RecordId, bool)]| -> Vec<_> {
            let kept = rows.iter().filter(|(_, selected)| !selected);
            kept.map(|&(record, _)| record).collect()
        };
        let mut rest = Self::arranged(grid, &kept(&rows))?;
        let mut after = (0..rest.rows()).skip(kept(&rows[..last]).len());
        let row = after.next().or_else(|| rest.rows().checked_sub(1));
        let record = row.and_then(|row| rest.record_at(row));
        rest.select_records(record, record);
        Some(rest)
    }

    /// Make the grid of the playlist with each selected song one row further up, or down. Those
    /// that are already at that end stay. Returns `None` if no song moves.
    #[must_use]
    pub fn with_selected_moved(grid: &Grid, up: bool) -> Option<Grid> {
        let mut rows = shown(grid);
        let mut moved = false;
        if up {
            for row in 1..rows.len() {
                if rows[row].1 && !rows[row - 1].1 {
                    rows.swap(row - 1, row);
                    moved = true;
                }
            }
        } else {
            for row in (1..rows.len()).rev() {
                if rows[row - 1].1 && !rows[row].1 {
                    rows.swap(row - 1, row);
                    moved = true;
                }
            }
        }
        if !moved {
            return None;
        }
        let order: Vec<_> = rows.iter().map(|&(record, _)| record).collect();
        let mut moved = Self::arranged(grid, &order)?;
        let records = || (0..).map(RecordId);
        let mut cursor = records().zip(&order);
        let cursor = cursor.find(|&(_, &was)| Some(was) == grid.cursor_record());
        let selected = records().zip(&rows).filter(|(_, (_, selected))| *selected);
        moved.select_records(
            selected.map(|(record, _)| record),
            cursor.map(|(record, _)| record),
        );
        Some(moved)
    }

    /// Make a grid of the playlist with only these of its songs, in this order. What the
    /// playlist knows of them stays.
    fn arranged(grid: &Grid, order: &[RecordId]) -> Option<Grid> {
        let old = grid.source::<Self>()?;
        let mut now = vec![None; old.songs.len()];
        for (record, was) in (0..).zip(order) {
            now[was.0 as usize] = Some(RecordId(record));
        }
        let now = |record: RecordId| now[record.0 as usize];
        let first_from = |row| {
            let rows = row..grid.rows();
            rows.filter_map(|row| grid.record_at(row)).find_map(now)
        };
        let place = match old.place {
            _ if order.is_empty() => Place::Start,
            Place::Start => Place::Start,
            Place::At(record) => now(record).map_or_else(
                || Place::Before(first_from(grid.row_of(record) + 1)),
                Place::At,
            ),
            Place::Before(record) => {
                Place::Before(record.and_then(|record| first_from(grid.row_of(record))))
            }
        };
        let mut playlist = Self::new(old.custom().clone());
        playlist.add(order.iter().map(|&record| old.song(record).clone()));
        playlist.place = place;
        playlist.revision = old.revision + 1;
        let failures = old.failures.iter();
        playlist.failures = failures
            .filter_map(|(&record, reason)| Some((now(record)?, reason.clone())))
            .collect();
        Some(Grid::with_row_selection(Box::new(playlist)))
    }
}

/// The songs in the order they are shown, each with whether it is selected.
fn shown(grid: &Grid) -> Vec<(RecordId, bool)> {
    let rows = (0..grid.rows()).filter_map(|row| Some((row, grid.record_at(row)?)));
    rows.map(|(row, record)| (record, grid.is_selected(Position { row, column: 0 })))
        .collect()
}

impl Source for Playlist {
    fn records(&self) -> u32 {
        u32::try_from(self.songs.len()).expect("song count fits u32")
    }

    fn fields(&self) -> usize {
        self.columns.count()
    }

    fn title(&self, field: FieldId) -> Cow<'_, str> {
        self.columns.title(field)
    }

    fn field_key(&self, field: FieldId) -> Option<Cow<'_, str>> {
        Some(self.columns.get(field).key())
    }

    fn shown_by_default(&self, field: FieldId) -> bool {
        self.columns.shown_by_default(field)
    }

    fn text(&self, record: RecordId, field: FieldId) -> Cow<'_, str> {
        let Song { folder, entry } = self.song(record);
        file_text(&self.columns, folder, entry, field)
    }

    fn detail(&self, record: RecordId, field: FieldId) -> Option<Cow<'_, str>> {
        if self.columns.get(field) != Column::FileName {
            return None;
        }
        if let Some(reason) = self.failures.get(&record) {
            return Some(format!("Could not be played: {reason}").into());
        }
        self.song(record)
            .entry
            .note()
            .map(|note| printable(note.into()))
    }

    fn mark(&self, record: RecordId) -> Option<Mark> {
        if self.failures.contains_key(&record) {
            Some(FAILED)
        } else {
            (self.current() == Some(record)).then_some(CURRENT)
        }
    }

    fn editable(&self, _cell: CellId) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        grid::Select,
        library::{FileId, Info, Presence, RootId},
        tags::{Items, TagKind},
    };

    /// A song with this file name, read as having this length in seconds, or not read yet.
    fn song(name: &str, seconds: Option<u64>) -> Song {
        let content = seconds.map_or(Content::Unread, |seconds| {
            Content::Readable(Box::new(Info {
                format: "FLAC".into(),
                duration_ms: seconds * 1000,
                bitrate_kbps: None,
                sample_rate: None,
                channels: None,
                size: 0,
                tag: TagKind::Vorbis,
                items: Items::default(),
            }))
        });
        Song {
            folder: Path::new("/music").into(),
            entry: Rc::new(Entry {
                id: FileId(1),
                root: RootId(1),
                path: Path::new("Album").join(name),
                stamp: None,
                content,
                presence: Presence::Found,
            }),
        }
    }

    fn playlist(names: &[&str]) -> Grid {
        let mut playlist = Playlist::new(Custom::default());
        playlist.add(names.iter().map(|name| song(name, None)));
        Grid::with_row_selection(Box::new(playlist))
    }

    fn name(grid: &Grid, record: RecordId) -> String {
        let playlist = grid.source::<Playlist>().unwrap();
        playlist.text(record, FieldId(0)).into_owned()
    }

    fn names(grid: &Grid) -> String {
        let records = shown(grid).into_iter();
        records.map(|(record, _)| name(grid, record)).collect()
    }

    fn selected(grid: &Grid) -> String {
        let records = grid.selected_records().into_iter();
        records.map(|record| name(grid, record)).collect()
    }

    /// The names of the songs before and after the current one, with a dash for none.
    fn around(grid: &Grid) -> String {
        [Playlist::previous(grid), Playlist::next(grid)]
            .map(|record| record.map_or_else(|| "-".to_owned(), |record| name(grid, record)))
            .concat()
    }

    fn start(grid: &mut Grid, name: &str) {
        let row = u32::try_from(names(grid).find(name).unwrap()).unwrap();
        let record = grid.record_at(row).unwrap();
        grid.update_source(|playlist: &mut Playlist| playlist.start(record));
    }

    /// Select the songs with these names, the first of them focused.
    fn select(grid: &mut Grid, wanted: &str) {
        let position = |name: char| Position {
            row: u32::try_from(names(grid).find(name).unwrap()).unwrap(),
            column: 0,
        };
        let positions: Vec<_> = wanted.chars().map(position).collect();
        grid.select_none();
        for position in positions.into_iter().rev() {
            grid.select(position, Select::Add);
        }
    }

    #[test]
    fn songs_follow_each_other_in_the_order_shown() {
        let mut grid = playlist(&["b", "c", "a"]);
        assert_eq!(around(&grid), "-b", "nothing was started");
        start(&mut grid, "b");
        assert_eq!(around(&grid), "-c");
        grid.sort_by_column(0, false);
        assert_eq!(names(&grid), "abc");
        assert_eq!(around(&grid), "ac");
        start(&mut grid, "c");
        assert_eq!(around(&grid), "b-");
        // One that is added goes to the end, and plays after the last one.
        grid.extend_source(|playlist: &mut Playlist| playlist.add([song("A", None)]));
        assert_eq!(around(&grid), "bA");
        assert_eq!(around(&playlist(&[])), "--");
    }

    #[test]
    fn a_removed_song_leaves_the_playlist_where_it_was() {
        let mut grid = playlist(&["a", "b", "c", "d"]);
        start(&mut grid, "b");
        assert!(
            Playlist::without_selected(&grid).is_none(),
            "none is selected"
        );
        select(&mut grid, "bc");
        let mut grid = Playlist::without_selected(&grid).unwrap();
        assert_eq!((names(&grid), selected(&grid)), ("ad".into(), "d".into()));
        assert_eq!(grid.source::<Playlist>().unwrap().current(), None);
        assert_eq!(around(&grid), "ad");
        // Removing the next one as well, the playlist is at its end, where songs can be added.
        grid = Playlist::without_selected(&grid).unwrap();
        assert_eq!((names(&grid), selected(&grid)), ("a".into(), "a".into()));
        assert_eq!(around(&grid), "a-");
        grid.extend_source(|playlist: &mut Playlist| {
            playlist.add([song("x", None), song("y", None)]);
        });
        assert_eq!(around(&grid), "ax");
        // Others can go without a change to what is next.
        select(&mut grid, "ay");
        grid = Playlist::without_selected(&grid).unwrap();
        assert_eq!(around(&grid), "-x");
        grid = Playlist::without_selected(&grid).unwrap();
        assert_eq!((names(&grid), grid.selected_count()), (String::new(), 0));
        assert_eq!(around(&grid), "--");
    }

    #[test]
    fn an_emptied_playlist_starts_again_with_the_first_song_shown() {
        let mut grid = playlist(&["x", "y"]);
        start(&mut grid, "x");
        let mut emptied = vec![Playlist::cleared(&grid).unwrap()];
        select(&mut grid, "xy");
        emptied.push(Playlist::without_selected(&grid).unwrap());
        let (row, current) = Playlist::place(&emptied[0]).unwrap();
        let mut stored = playlist(&[]);
        stored.update_source(|playlist: &mut Playlist| playlist.resume(row, current));
        emptied.push(stored);
        for mut grid in emptied {
            let songs = ["c", "a", "b"].map(|name| song(name, None));
            grid.extend_source(|playlist: &mut Playlist| playlist.add(songs));
            grid.sort_by_column(0, false);
            assert_eq!((names(&grid), around(&grid)), ("abc".into(), "-a".into()));
        }
    }

    #[test]
    fn selected_songs_move_by_a_row_and_stay_selected() {
        let mut grid = playlist(&["a", "b", "c", "d"]);
        start(&mut grid, "b");
        select(&mut grid, "bd");
        let mut grid = Playlist::with_selected_moved(&grid, true).unwrap();
        assert_eq!(
            (names(&grid), selected(&grid)),
            ("badc".into(), "bd".into())
        );
        assert_eq!(name(&grid, grid.cursor_record().unwrap()), "b");
        assert_eq!(around(&grid), "-a");
        // One at the end stays there while others still move.
        grid = Playlist::with_selected_moved(&grid, true).unwrap();
        assert_eq!(names(&grid), "bdac");
        assert!(Playlist::with_selected_moved(&grid, true).is_none());
        for expected in ["abdc", "acbd"] {
            grid = Playlist::with_selected_moved(&grid, false).unwrap();
            assert_eq!(names(&grid), expected);
        }
        assert!(Playlist::with_selected_moved(&grid, false).is_none());
        assert_eq!(around(&grid), "cd");

        // What is next moves too.
        select(&mut grid, "b");
        grid = Playlist::without_selected(&grid).unwrap();
        assert_eq!((names(&grid), selected(&grid)), ("acd".into(), "d".into()));
        grid = Playlist::with_selected_moved(&grid, true).unwrap();
        assert_eq!((names(&grid), around(&grid)), ("adc".into(), "ad".into()));
    }

    #[test]
    fn a_stored_place_is_taken_up_again() {
        let mut grid = playlist(&["c", "b", "a"]);
        assert_eq!(Playlist::place(&grid), Some((0, false)));
        start(&mut grid, "c");
        grid.sort_by_column(0, false);
        assert_eq!(Playlist::place(&grid), Some((2, true)));
        select(&mut grid, "c");
        let removed = Playlist::without_selected(&grid).unwrap();
        assert_eq!(Playlist::place(&removed), Some((2, false)));
        assert_eq!(around(&Playlist::cleared(&grid).unwrap()), "--");
        for (row, current, expected) in [
            (0, false, "-a"),
            (1, true, "ac"),
            (1, false, "ab"),
            (3, false, "c-"),
            // The stored songs can be fewer than they were.
            (9, true, "c-"),
        ] {
            let mut grid = playlist(&["a", "b", "c"]);
            grid.update_source(|playlist: &mut Playlist| playlist.resume(row, current));
            assert_eq!(around(&grid), expected);
        }
    }

    #[test]
    fn marks_show_the_current_song_and_those_that_failed() {
        let mut grid = playlist(&["a", "b", "a"]);
        assert_eq!(grid.mark(0), None);
        start(&mut grid, "b");
        assert_eq!(grid.mark(1), Some(CURRENT));
        grid.update_source(|playlist: &mut Playlist| playlist.fail("not found".into()));
        let reason = |grid: &Grid| {
            let record = grid.record_at(1).unwrap();
            let playlist = grid.source::<Playlist>().unwrap();
            playlist.detail(record, FieldId(0)).map(Cow::into_owned)
        };
        assert_eq!(grid.mark(1), Some(FAILED));
        assert_eq!(
            reason(&grid).as_deref(),
            Some("Could not be played: not found")
        );
        // The marks go with their songs, and the next try takes the reason away.
        select(&mut grid, "a");
        let mut grid = Playlist::without_selected(&grid).unwrap();
        assert_eq!((names(&grid), grid.mark(0)), ("ba".into(), Some(FAILED)));
        start(&mut grid, "a");
        assert_eq!(
            [0, 1].map(|row| grid.mark(row)),
            [Some(FAILED), Some(CURRENT)]
        );
        start(&mut grid, "b");
        assert_eq!([0, 1].map(|row| grid.mark(row)), [Some(CURRENT), None]);
        assert_eq!(reason(&grid), None);
    }

    #[test]
    fn a_file_is_updated_wherever_the_playlist_has_it() {
        let mut grid = playlist(&["a", "b", "a"]);
        let columns = Columns::new(Custom::default());
        let [duration, folder] =
            [Column::Duration, Column::Folder].map(|column| columns.field(column).unwrap());
        let update = |grid: &mut Grid, song: &Song| {
            grid.update_source(|playlist: &mut Playlist| {
                playlist.update(song);
                playlist.contains(&song.path())
            })
        };
        assert_eq!(update(&mut grid, &song("a", Some(61))), Some(true));
        assert_eq!(update(&mut grid, &song("other", Some(5))), Some(false));
        let playlist = grid.source::<Playlist>().unwrap();
        let shown = [0, 1, 2].map(|record| playlist.text(RecordId(record), duration));
        assert_eq!(shown, ["1:01", "", "1:01"]);
        assert_eq!(playlist.duration_ms(), 122_000);
        assert_eq!(
            playlist.song(RecordId(1)).path(),
            Path::new("/music/Album/b")
        );
        assert_eq!(playlist.text(RecordId(1), folder), "music/Album");
    }
}
