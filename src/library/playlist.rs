//! A playlist as grid records: its songs, and how far it has come.
//!
//! Its order is that of the records. Sorting its [`Grid`] only shows the songs in another one.
//! Shuffled, it is played in a random order instead.

mod shuffle;

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use shuffle::Loop;

use super::{
    Content, Entry, Names, Within,
    view::{file_remark, file_stand_in, file_text},
};
use crate::{
    disc,
    folder::{Album, Column, Columns, Computed, printable},
    grid::{CellId, FieldId, Grid, Mark, MarkKind, Part, RecordId, Source, Symbols},
    player::{Level, Levels, Playable},
    reorder::To,
    tags::{Container, Custom, Field, Format, SEPARATOR},
    tr, tr_mark, translation,
};

/// The mark of the song that the playlist is at.
const CURRENT: Mark = Mark {
    kind: MarkKind::Current,
    meaning: tr_mark!(
        // Translators: A mark beside the song being played, read by screen readers.
        "current song"
    ),
    highlighted: false,
};

/// The mark of a song that could not be played.
const FAILED: Mark = Mark {
    kind: MarkKind::Failed,
    meaning: tr_mark!(
        // Translators: A mark beside a song in the playlist, read by screen readers.
        "could not be played"
    ),
    highlighted: false,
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
    /// Whether this is all of a file, rather than one of the songs within it.
    #[must_use]
    pub fn is_file(&self) -> bool {
        self.entry.within.is_none()
    }

    /// The full path of the file.
    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.folder.join(&self.entry.path)
    }

    /// The same song in a new state of its file.
    #[must_use]
    pub fn in_file(&self, file: &Self, custom: &Custom) -> Self {
        Self {
            folder: Rc::clone(&file.folder),
            entry: self.entry.in_file(&file.entry, custom),
        }
    }

    /// The title, or what the file goes by if it has none.
    #[must_use]
    pub fn title(&self, custom: &Custom) -> String {
        let title = self.entry.values(Field::Title, custom).join(SEPARATOR);
        if title.is_empty() {
            if let Some(number) = self.entry.number() {
                return tr!("Subtrack {number}", number);
            }
            return disc::name(&self.path()).to_string_lossy().into_owned();
        }
        title
    }

    /// The file for the player, with what is known of it. It is a video if it has a picture, or if a
    /// file that was not read yet is named like one.
    #[must_use]
    pub fn playable(&self, custom: &Custom) -> Playable {
        let path = self.path();
        // A song within a file that has no gain of its own is as loud as the file makes it.
        let text = |field| {
            let own = self.entry.values(field, custom).into_iter().next();
            own.or_else(|| self.entry.values_of_file(field, custom).into_iter().next())
        };
        let level = |gain, peak| Level::from_texts(text(gain).as_deref(), text(peak).as_deref());
        let levels = Levels {
            track: level(Field::ReplayGainTrackGain, Field::ReplayGainTrackPeak),
            album: level(Field::ReplayGainAlbumGain, Field::ReplayGainAlbumPeak),
        };
        let info = self.entry.content.info();
        Playable {
            video: match info {
                Some(info) => matches!(info.format, Format::Video(_)),
                None => Container::named(&path).is_some(),
            },
            path,
            levels,
            length: info.map(|info| Duration::from_millis(info.duration_ms)),
            part: self.entry.within.as_ref().map(|within| within.song.part),
            from: Duration::ZERO,
        }
    }

    /// Whether this song is another file than one that has moved away from its path. The library can
    /// learn late of a move, and a song from **This device** can be from after it.
    #[must_use]
    pub fn is_other_than(&self, moved: &Self) -> bool {
        let contents = (&self.entry.content, &moved.entry.content);
        self.entry.stamp.is_none()
            && matches!(contents, (Content::Readable(own), Content::Readable(other)) if own != other)
    }

    /// Whether the other song is the one after this one on the same album, by their tags. If one of
    /// them has no track number, it is taken to be.
    #[must_use]
    pub fn leads_into(&self, next: &Self, custom: &Custom) -> bool {
        let [text, next_text] = [self, next].map(|song| {
            |field| {
                let values = song.entry.values(field, custom);
                values.join(SEPARATOR)
            }
        });
        let album = Album::of(text, &self.path());
        if album.is_none() || album != Album::of(next_text, &next.path()) {
            return false;
        }
        let numbers = |field| {
            let own = text(field).trim().parse::<u32>().ok()?;
            Some((own, next_text(field).trim().parse::<u32>().ok()?))
        };
        let Some((track, next_track)) = numbers(Field::TrackNumber) else {
            return true;
        };
        let goes_on = track.checked_add(1) == Some(next_track);
        match numbers(Field::DiscNumber) {
            Some((disc, next_disc)) if disc != next_disc => {
                disc.checked_add(1) == Some(next_disc) && (goes_on || next_track == 1)
            }
            _ => goes_on,
        }
    }
}

/// How far a playlist has come, to be stored with its songs.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Progress {
    /// The place of the current song, or if there is none, of the next one in the playlist's
    /// order.
    pub place: u32,
    /// Whether there is a current song.
    pub current: bool,
    /// How many songs of the [shuffled order](Playlist::shuffled_order) were played.
    pub played: usize,
    /// How many songs after those were asked for, so that added ones do not come between them.
    pub asked: usize,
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
    names: Names,
    /// The order in which the songs are played while the playlist is shuffled.
    shuffled: Option<Loop>,
    /// How often the songs or their order have changed.
    revision: u64,
}

impl Playlist {
    /// An empty playlist with these columns, or with the usual ones and those of custom tags.
    #[must_use]
    pub fn new(columns: impl Into<Columns>) -> Self {
        Self {
            columns: columns.into(),
            songs: Vec::new(),
            records: HashMap::new(),
            failures: HashMap::new(),
            place: Place::Start,
            names: Names::default(),
            shuffled: None,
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
        self.columns.set_custom(custom)
    }

    /// Show these computed columns, and return the same as [`set_custom`](Self::set_custom).
    pub fn set_computed(&mut self, computed: &Rc<[Computed]>) -> Vec<Option<FieldId>> {
        self.columns.set_computed(computed)
    }

    /// Call library folders by these names in the songs' folders.
    pub fn set_names(&mut self, names: Names) {
        self.names = names;
    }

    /// Add songs at the end, to be used with [`Grid::extend_source`]. A shuffled playlist has them
    /// at random places among those that are left.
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
            if let Some(order) = &mut self.shuffled {
                order.add(record);
            }
            self.records.entry(song.path()).or_default().push(record);
            self.songs.push(song);
        }
        self.revision += 1;
    }

    /// Changes with the stored songs, their paths, numbers, intervals and order.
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
        let lengths = self.songs.iter().filter_map(|song| song.entry.length());
        lengths.fold(0, |total, length| {
            let length = u64::try_from(length.as_millis()).unwrap_or(u64::MAX);
            total.saturating_add(length)
        })
    }

    /// Whether the file at a path is in the playlist, or a song within it.
    #[must_use]
    pub fn contains(&self, path: &Path) -> bool {
        self.records.contains_key(path)
    }

    /// Whether this song is in the playlist, and not only another one within the same file.
    #[must_use]
    pub fn contains_song(&self, song: &Song) -> bool {
        let records = self.records.get(&song.path());
        let mut songs = records
            .into_iter()
            .flatten()
            .map(|record| self.song(*record));
        songs.any(|known| known.entry.number() == song.entry.number())
    }

    /// Take the new states of the files that were at these paths wherever the playlist has them.
    /// They can be at other paths now, also at those of each other.
    pub fn update(&mut self, files: &[(PathBuf, Song)], custom: &Custom) {
        let position = |song: &Song| song.entry.within.as_deref().map(Within::position);
        let mut changed = false;
        let mut moved = Vec::new();
        for (path, song) in files {
            let Some(records) = self.records.get_mut(path) else {
                continue;
            };
            let now = song.path();
            if now == *path {
                for record in records {
                    let known = &mut self.songs[record.0 as usize];
                    let new = known.in_file(song, custom);
                    changed |= position(known) != position(&new);
                    *known = new;
                }
                continue;
            }
            let songs = &mut self.songs;
            let gone = |record: &mut RecordId| !songs[record.0 as usize].is_other_than(song);
            let gone: Vec<_> = records.extract_if(.., gone).collect();
            if records.is_empty() {
                self.records.remove(path);
            }
            for record in &gone {
                let known = &mut songs[record.0 as usize];
                *known = known.in_file(song, custom);
            }
            if !gone.is_empty() {
                // It may not have been found in its old place.
                self.failures.retain(|record, _| !gone.contains(record));
                moved.push((now, gone));
            }
        }
        self.revision += u64::from(changed || !moved.is_empty());
        for (path, records) in moved {
            self.records.entry(path).or_default().extend(records);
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

    /// Whether the playlist has a place to go on from, rather than start with its first song.
    #[must_use]
    pub fn is_started(&self) -> bool {
        self.place != Place::Start
    }

    /// Go to a valid record's song, which is the current one then, and go on from there.
    pub fn start(&mut self, record: RecordId) {
        let others = record.0 + 1..self.records();
        if let Some(order) = &mut self.shuffled {
            if order.played() == 0 || order.is_over() {
                *order = Loop::begin(Some(record), others);
            } else {
                order.play(record);
            }
            self.revision += 1;
        }
        self.be_at(record);
    }

    /// Have the current song played again, which changes nothing about the others.
    pub fn restart(&mut self) -> Option<RecordId> {
        let record = self.current()?;
        self.be_at(record);
        Some(record)
    }

    fn be_at(&mut self, record: RecordId) {
        self.failures.remove(&record);
        self.place = Place::At(record);
    }

    /// Forget the place, so that the playlist starts over.
    pub fn stop(&mut self) {
        self.place = Place::Start;
        self.set_shuffled(self.is_shuffled());
    }

    /// Whether there is a song to play after the current one. A playlist that `repeats` has one
    /// after its last song too.
    #[must_use]
    pub fn has_next(&self, repeats: bool) -> bool {
        match &self.shuffled {
            _ if repeats => !self.songs.is_empty(),
            Some(order) => !order.is_over(),
            None => self.after().is_some(),
        }
    }

    /// The song that [`advance`](Self::advance) goes to. Looking at it changes nothing, and it
    /// stays the same one until the songs or their order change, or the place in them.
    #[must_use]
    pub fn next(&self, repeats: bool) -> Option<RecordId> {
        let total = repeats.then_some(self.records());
        if let Some(order) = &self.shuffled {
            return order.next(total);
        }
        let first = total.filter(|&total| total > 0).map(|_| RecordId(0));
        self.after().or(first)
    }

    /// Go to the next song, which is the current one then, and return it.
    pub fn advance(&mut self, repeats: bool) -> Option<RecordId> {
        let record = self.next(repeats)?;
        if let Some(order) = &mut self.shuffled
            && order.advance()
        {
            self.revision += 1;
        }
        self.be_at(record);
        Some(record)
    }

    /// Whether there is a song to play before the current one. A playlist that `repeats` has one
    /// before its first song too, but a shuffled one starts with another song each time.
    #[must_use]
    pub fn has_previous(&self, repeats: bool) -> bool {
        match &self.shuffled {
            Some(order) => order.played() > usize::from(self.current().is_some()),
            None => self.before(repeats).is_some(),
        }
    }

    /// Go to the song before the current one, as [`advance`](Self::advance) does.
    pub fn go_back(&mut self, repeats: bool) -> Option<RecordId> {
        let current = self.current().is_some();
        let record = match &mut self.shuffled {
            Some(order) => order.go_back(current),
            None => self.before(repeats),
        }?;
        self.be_at(record);
        Some(record)
    }

    /// The song after the current one in the order of the playlist.
    fn after(&self) -> Option<RecordId> {
        let next = match self.place {
            Place::Start => RecordId(0),
            Place::At(record) => RecordId(record.0 + 1),
            Place::Before(record) => record?,
        };
        (next.0 < self.records()).then_some(next)
    }

    /// The song before the current one in the order of the playlist.
    fn before(&self, repeats: bool) -> Option<RecordId> {
        let next = match self.place {
            Place::Start => return None,
            Place::At(record) | Place::Before(Some(record)) => record.0,
            Place::Before(None) => self.records(),
        };
        let last = || self.records().checked_sub(1).filter(|_| repeats);
        next.checked_sub(1).or_else(last).map(RecordId)
    }

    /// Whether the songs are played in a random order.
    #[must_use]
    pub fn is_shuffled(&self) -> bool {
        self.shuffled.is_some()
    }

    /// Play the songs in a random order or in that of the playlist, from where it is.
    ///
    /// A random order begins with the current song and has those after it, or all of them if the
    /// playlist was not started. With the end of that order a playlist that repeats goes on with
    /// the songs it did not have, and then with another order of all songs.
    pub fn set_shuffled(&mut self, shuffled: bool) {
        self.shuffled = shuffled.then(|| {
            let others = self.after().map_or(self.records(), |record| record.0);
            Loop::begin(self.current(), others..self.records())
        });
        self.revision += 1;
    }

    /// The order in which a shuffled playlist is played, as far as it is known, to be stored.
    #[must_use]
    pub fn shuffled_order(&self) -> Option<&[RecordId]> {
        self.shuffled.as_ref().map(Loop::songs)
    }

    /// How far the playlist has come.
    #[must_use]
    pub fn progress(&self) -> Progress {
        let (place, current) = match self.place {
            Place::Start => (0, false),
            Place::At(record) => (record.0, true),
            Place::Before(Some(record)) => (record.0, false),
            Place::Before(None) => (self.records(), false),
        };
        Progress {
            place,
            current,
            played: self.shuffled.as_ref().map_or(0, Loop::played),
            asked: self.shuffled.as_ref().map_or(0, Loop::asked),
        }
    }

    /// Go on from where the playlist was when it was stored with the songs it has now. If it was
    /// shuffled, `order` is the order it had then. Another one takes its place if that cannot be.
    pub fn resume(&mut self, progress: Progress, order: Option<Vec<RecordId>>) {
        let record = RecordId(progress.place);
        let record = (record.0 < self.records()).then_some(record);
        self.place = match record {
            Some(record) if progress.current => Place::At(record),
            Some(RecordId(0)) => Place::Start,
            None if self.songs.is_empty() => Place::Start,
            record => Place::Before(record),
        };
        self.set_shuffled(order.is_some());
        let order = order.filter(|order| !order.is_empty());
        let order = order.and_then(|order| {
            let Progress { played, asked, .. } = progress;
            Loop::resume(order, played, asked, self.records())
        });
        if let Some(order) = order
            && (self.current().is_none() || order.last_played() == self.current())
        {
            self.shuffled = Some(order);
        }
    }

    /// Mark the current song as one that could not be played, for this reason.
    pub fn fail(&mut self, reason: String) {
        if let Some(record) = self.current() {
            self.failures.insert(record, reason);
        }
    }

    /// Make the grid of the playlist with more songs after the current one, which a shuffled
    /// playlist goes on with too. If the file `behind` is not the current one but comes after that,
    /// they go behind it, so that songs can be added bit by bit. Returns `None` if there are none.
    #[must_use]
    pub fn with_next(grid: &Grid, songs: Vec<Song>, behind: Option<&Path>) -> Option<Grid> {
        let old = grid.source::<Self>()?;
        let count = u32::try_from(songs.len()).ok().filter(|&count| count > 0)?;
        let next = old.after().map_or(old.records(), |record| record.0);
        // The current song can be in the playlist once more, further down.
        let current = old.current().map(|record| old.song(record).path());
        let behind = behind.filter(|&file| current.as_deref() != Some(file));
        let behind = behind.and_then(|file| old.records.get(file));
        let behind = behind.into_iter().flatten().copied();
        let behind = behind.filter(|record| record.0 >= next).min();
        let next = behind.map_or(next, |record| record.0 + 1);
        let now = |record: RecordId| {
            let moves = if record.0 < next { 0 } else { count };
            Some(RecordId(record.0 + moves))
        };
        let mut all = old.songs.clone();
        all.splice(next as usize..next as usize, songs);
        let mut playlist = old.rebuilt(all, now);
        if matches!(old.place, Place::Before(_)) && behind.is_none() {
            playlist.place = Place::Before(Some(RecordId(next)));
        }
        if let Some(order) = &mut playlist.shuffled {
            order.add_next(next..next + count, behind);
        }
        let selected = grid.selected_records();
        Some(playlist.shown(now, &selected, grid.cursor_record()))
    }

    /// Make the grid of the playlist without any songs.
    #[must_use]
    pub fn cleared(grid: &Grid) -> Option<Grid> {
        Self::arranged(grid, &[], &[], None)
    }

    /// Make the grid of the playlist without the selected songs. The song shown after them is
    /// selected, or else the last one. Returns `None` if none is selected.
    #[must_use]
    pub fn without_selected(grid: &Grid) -> Option<Grid> {
        let removed: HashSet<_> = grid.selected_records().into_iter().collect();
        let stays = |record: &RecordId| !removed.contains(record);
        let shown: Vec<_> = (0..grid.rows())
            .filter_map(|row| grid.record_at(row))
            .collect();
        let last = shown.iter().rposition(|record| !stays(record))?;
        let next = shown[last..].iter().find(|record| stays(record));
        let next = next.or_else(|| shown.iter().rfind(|record| stays(record)));
        let order: Vec<_> = (0..grid.rows()).map(RecordId).filter(stays).collect();
        let next = next.copied();
        Self::arranged(grid, &order, next.as_slice(), next)
    }

    /// Make the grid of the playlist without the songs whose files `gone` says are. Returns `None` if
    /// all of them are still there.
    #[must_use]
    pub fn without_files(grid: &Grid, gone: impl Fn(&Path) -> bool) -> Option<Grid> {
        let old = grid.source::<Self>()?;
        let stays = |record: &RecordId| !gone(&old.song(*record).path());
        let order: Vec<_> = (0..old.records()).map(RecordId).filter(stays).collect();
        let selected = grid.selected_records();
        let next = Self::arranged(grid, &order, &selected, grid.cursor_record());
        next.filter(|_| order.len() < old.songs.len())
    }

    /// Make the grid of the playlist with its selected songs moved. The order that is shown becomes
    /// that of the playlist, also if the grid is sorted. Returns `None` if no song moves.
    #[must_use]
    pub fn with_selected_moved(grid: &Grid, to: To) -> Option<Grid> {
        let shown: Vec<_> = (0..grid.rows())
            .filter_map(|row| grid.record_at(row))
            .collect();
        let selected = grid.selected_records();
        let mut moves = vec![false; shown.len()];
        for &record in &selected {
            moves[grid.row_of(record) as usize] = true;
        }
        let order = to.order(&moves)?.into_iter().map(|row| shown[row]);
        let order: Vec<_> = order.collect();
        Self::arranged(grid, &order, &selected, grid.cursor_record())
    }

    /// Make the grid of the playlist with its songs in a random order. Returns `None` if there
    /// are not several.
    #[must_use]
    pub fn randomized(grid: &Grid) -> Option<Grid> {
        let mut order: Vec<_> = (0..grid.rows()).map(RecordId).collect();
        fastrand::shuffle(&mut order);
        let selected = grid.selected_records();
        let next = Self::arranged(grid, &order, &selected, grid.cursor_record());
        next.filter(|_| order.len() > 1)
    }

    /// Make a grid of the playlist with only these of its songs, in this order, some of them
    /// selected and one focused.
    fn arranged(
        grid: &Grid,
        order: &[RecordId],
        selected: &[RecordId],
        cursor: Option<RecordId>,
    ) -> Option<Grid> {
        let old = grid.source::<Self>()?;
        let mut now = vec![None; old.songs.len()];
        for (record, was) in (0..).zip(order) {
            now[was.0 as usize] = Some(RecordId(record));
        }
        let now = |record: RecordId| now[record.0 as usize];
        let songs = order.iter().map(|&record| old.song(record).clone());
        let playlist = old.rebuilt(songs.collect(), now);
        Some(playlist.shown(now, selected, cursor))
    }

    /// The playlist with other songs. What it knows of those it had stays, with the records that
    /// `now` gives them.
    fn rebuilt(&self, songs: Vec<Song>, now: impl Fn(RecordId) -> Option<RecordId>) -> Self {
        let first_from = |record: u32| (record..self.records()).map(RecordId).find_map(&now);
        let place = match self.place {
            _ if songs.is_empty() => Place::Start,
            Place::Start => Place::Start,
            Place::At(record) => {
                now(record).map_or_else(|| Place::Before(first_from(record.0 + 1)), Place::At)
            }
            Place::Before(record) => Place::Before(record.and_then(|record| first_from(record.0))),
        };
        let mut playlist = Self::new(self.columns.clone());
        playlist.add(songs);
        playlist.place = place;
        playlist.shuffled = self.shuffled.as_ref().map(|order| order.moved(&now));
        playlist.revision = self.revision + 1;
        let failures = self.failures.iter();
        playlist.failures = failures
            .filter_map(|(&record, reason)| Some((now(record)?, reason.clone())))
            .collect();
        playlist
    }

    /// The grid of the playlist, with songs selected and focused that had other records before.
    fn shown(
        self,
        now: impl Fn(RecordId) -> Option<RecordId>,
        selected: &[RecordId],
        cursor: Option<RecordId>,
    ) -> Grid {
        let mut grid = Grid::with_row_selection(Box::new(self));
        let selected = selected.iter().filter_map(|&record| now(record));
        grid.select_records(selected, cursor.and_then(&now));
        grid
    }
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

    fn formula(&self, field: FieldId) -> Option<Cow<'_, str>> {
        self.columns.formula(field)
    }

    fn field_key(&self, field: FieldId) -> Option<Cow<'_, str>> {
        Some(self.columns.get(field).key())
    }

    fn available(&self, field: FieldId) -> bool {
        self.columns.available(field)
    }

    fn symbols(&self, field: FieldId) -> Option<Symbols> {
        self.columns.symbols(field)
    }

    fn decimal(&self, field: FieldId) -> bool {
        self.columns.decimal(field)
    }

    fn width_sample(&self, field: FieldId) -> Option<&'static str> {
        self.columns.width_sample(field)
    }

    fn shown_by_default(&self, field: FieldId) -> bool {
        self.columns.shown_by_default(field)
    }

    fn part(&self, field: FieldId) -> Option<Part> {
        self.columns.part(field)
    }

    fn text(&self, record: RecordId, field: FieldId) -> Cow<'_, str> {
        let Song { folder, entry } = self.song(record);
        file_text(&self.columns, &self.names, folder, entry, field)
    }

    fn stand_in(&self, record: RecordId, field: FieldId) -> Option<Cow<'_, str>> {
        let Song { folder, entry } = self.song(record);
        file_stand_in(&self.columns, folder, entry, field)
    }

    fn detail(&self, record: RecordId, field: FieldId) -> Option<Cow<'_, str>> {
        if self.columns.get(field) != Column::FileName {
            return None;
        }
        if let Some(reason) = self.failures.get(&record) {
            return Some(tr!("Could not be played: {reason}", reason).into());
        }
        self.song(record).entry.note().map(printable)
    }

    fn remark<'a>(
        &'a self,
        cell: CellId,
        _edits: &dyn Fn(FieldId) -> Option<&'a str>,
    ) -> Option<Cow<'a, str>> {
        file_remark(&self.columns, &self.song(cell.record).entry, cell.field)
    }

    fn mark(&self, record: RecordId) -> Option<Mark> {
        let mark = if self.failures.contains_key(&record) {
            FAILED
        } else if self.current() == Some(record) {
            CURRENT
        } else {
            return None;
        };
        Some(Mark {
            meaning: translation::find(mark.meaning),
            ..mark
        })
    }

    fn place(&self, record: RecordId) -> Option<u32> {
        Some(record.0)
    }

    fn editable(&self, _cell: CellId) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use std::{ops::Range, sync::Arc};

    use super::*;
    use crate::{
        grid::{Position, Select},
        library::{FileId, Info, Presence, RootId},
        tags::{Format, Kept, KeptValue, Tags},
        testing::slashes,
    };

    /// A song with this file name, read as having this length in seconds, or not read yet.
    fn song(name: &str, seconds: Option<u64>) -> Song {
        let content = seconds.map_or(Content::Unread, |seconds| {
            Content::Readable(Arc::new(Info {
                format: Format::Flac,
                duration_ms: seconds * 1000,
                bitrate_kbps: None,
                sample_rate: None,
                channels: None,
                resolution: None,
                size: 0,
                tags: Tags::default(),
                sheet: None,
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
                kept: Kept::default(),
                presence: Presence::Found,
                within: None,
            }),
        }
    }

    /// A song of a folder with these tags.
    fn tagged(folder: &str, tags: &[(Field, &str)]) -> Song {
        let mut song = song("song", Some(1));
        let values = tags.iter().map(|&(field, value)| {
            let values = Some(value).filter(|value| !value.is_empty());
            let kept = KeptValue {
                values: values.map(str::to_owned).into_iter().collect(),
                in_file: Vec::new(),
            };
            (field, kept)
        });
        let entry = Rc::get_mut(&mut song.entry).unwrap();
        entry.kept = values.collect::<Kept>();
        song.folder = Path::new(folder).into();
        song
    }

    #[test]
    fn a_song_leads_into_the_one_after_it_on_its_album() {
        use Field::{Album, AlbumArtist, DiscNumber, TrackNumber};

        let custom = Custom::default();
        let song = |tags: &[(Field, &str)]| tagged("/music", tags);
        let track = |disc, track| {
            song(&[
                (Album, "Paper Lanterns"),
                (AlbumArtist, "Ada Fern"),
                (DiscNumber, disc),
                (TrackNumber, track),
            ])
        };
        let leads = |song: &Song, next: &Song| song.leads_into(next, &custom);
        assert!(leads(&track("1", "3"), &track("1", "04")));
        assert!(leads(&track("", "3"), &track("1", "4")));
        assert!(!leads(&track("1", "3"), &track("1", "5")));
        assert!(!leads(&track("1", "4"), &track("1", "3")));
        assert!(!leads(&track("1", "3"), &track("1", "3")));
        // The next disc starts from 1 or goes on.
        assert!(leads(&track("1", "9"), &track("2", "1")));
        assert!(leads(&track("1", "9"), &track("2", "10")));
        assert!(!leads(&track("1", "9"), &track("2", "2")));
        assert!(!leads(&track("1", "9"), &track("3", "1")));
        assert!(!leads(&track("2", "1"), &track("1", "2")));
        // Without numbers, the album has to do.
        assert!(leads(&track("1", ""), &track("1", "7")));
        assert!(leads(&track("1", "A1"), &track("1", "A2")));
        let other = [(Album, "Paper Lanterns"), (AlbumArtist, "Nora Vale")];
        assert!(!leads(&track("", ""), &song(&other)));
        let album = [(Album, "Greatest Hits")];
        assert!(leads(&song(&album), &song(&album)));
        assert!(!leads(&song(&album), &tagged("/other", &album)));
        assert!(!leads(&song(&[]), &song(&[])));
    }

    /// The player gets the values that only the library has as well, and does not have to look
    /// whether a file is a video.
    #[test]
    fn the_player_is_told_what_the_library_knows() {
        use Field::{
            ReplayGainAlbumGain, ReplayGainAlbumPeak, ReplayGainTrackGain, ReplayGainTrackPeak,
        };

        let custom = Custom::default();
        let gains = [
            (ReplayGainTrackGain, "-6.50 dB"),
            (ReplayGainTrackPeak, "0.988"),
            (ReplayGainAlbumGain, "+1.25 dB"),
        ];
        let found = tagged("/music", &gains).playable(&custom);
        let levels = Levels {
            track: Level::from_texts(Some("-6.5"), Some("0.988")),
            album: Level::from_texts(Some("1.25"), None),
        };
        assert!(levels.track.is_some() && levels.album.is_some());
        let expected = Playable {
            path: "/music/Album/song".into(),
            video: false,
            levels,
            length: Some(Duration::from_secs(1)),
            part: None,
            from: Duration::ZERO,
        };
        assert_eq!(found, expected);
        let odd = [(ReplayGainTrackGain, "loud"), (ReplayGainAlbumPeak, "0.5")];
        let found = tagged("/music", &odd).playable(&custom);
        assert_eq!(found.levels, Levels::default());

        // What a file is goes before its name, which is all that is known at first.
        let video = |song: Song| song.playable(&custom).video;
        assert!(video(song("clip.mkv", None)));
        assert!(!video(song("clip.m4a", None)));
        assert!(!video(song("clip.mp4", Some(1))));
        let mut clip = song("clip.m4a", Some(1));
        let entry = Rc::get_mut(&mut clip.entry).unwrap();
        let Some(info) = entry.content.info_mut() else {
            unreachable!("it was read");
        };
        info.format = Format::Video(Container::Mp4);
        assert!(video(clip));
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

    /// The names in the order of the playlist.
    fn names(grid: &Grid) -> String {
        let records = (0..grid.rows()).map(RecordId);
        records.map(|record| name(grid, record)).collect()
    }

    fn shown(grid: &Grid) -> String {
        let records = (0..grid.rows()).filter_map(|row| grid.record_at(row));
        records.map(|record| name(grid, record)).collect()
    }

    fn selected(grid: &Grid) -> String {
        let records = grid.selected_records().into_iter();
        records.map(|record| name(grid, record)).collect()
    }

    /// The names of the songs before and after the current one, with a dash for none.
    fn around(grid: &Grid) -> String {
        let playlist = grid.source::<Playlist>().unwrap();
        assert_eq!(
            playlist.has_previous(false),
            playlist.before(false).is_some()
        );
        assert_eq!(playlist.has_next(false), playlist.after().is_some());
        [playlist.before(false), playlist.after()]
            .map(|record| record.map_or_else(|| "-".to_owned(), |record| name(grid, record)))
            .concat()
    }

    fn change<R>(grid: &mut Grid, change: impl FnOnce(&mut Playlist) -> R) -> R {
        grid.update_source(change).unwrap()
    }

    fn record(grid: &Grid, name: &str) -> RecordId {
        RecordId(u32::try_from(names(grid).find(name).unwrap()).unwrap())
    }

    fn start(grid: &mut Grid, name: &str) {
        let record = record(grid, name);
        change(grid, |playlist| playlist.start(record));
    }

    /// Select the songs with these names, the first of them focused.
    fn select(grid: &mut Grid, wanted: &str) {
        let position = |name: char| Position {
            row: u32::try_from(shown(grid).find(name).unwrap()).unwrap(),
            column: 0,
        };
        let positions: Vec<_> = wanted.chars().map(position).collect();
        grid.select_none();
        for position in positions.into_iter().rev() {
            grid.select(position, Select::Add);
        }
    }

    #[test]
    fn songs_follow_each_other_however_they_are_sorted() {
        let mut grid = playlist(&["b", "c", "a"]);
        assert_eq!(around(&grid), "-b", "nothing was started");
        start(&mut grid, "b");
        assert_eq!(around(&grid), "-c");
        grid.sort_by_column(0, false);
        assert_eq!((shown(&grid), names(&grid)), ("abc".into(), "bca".into()));
        assert_eq!([0, 1, 2].map(|row| grid.place(row)), [2, 0, 1]);
        assert_eq!(around(&grid), "-c");
        start(&mut grid, "a");
        assert_eq!(around(&grid), "c-");
        // One that is added goes to the end, and plays after the last one.
        grid.extend_source(|playlist: &mut Playlist| playlist.add([song("A", None)]));
        assert_eq!(around(&grid), "cA");
        assert_eq!(around(&playlist(&[])), "--");
    }

    #[test]
    fn a_playlist_that_repeats_goes_on_at_its_other_end() {
        let mut grid = playlist(&["a", "b"]);
        let has = |grid: &Grid| {
            let playlist = grid.source::<Playlist>().unwrap();
            (playlist.has_previous(true), playlist.has_next(true))
        };
        assert_eq!(has(&grid), (false, true), "nothing was started");
        let mut seen = String::new();
        for forward in [true, true, true, false, false] {
            let record = change(&mut grid, |playlist| {
                if forward {
                    playlist.advance(true)
                } else {
                    playlist.go_back(true)
                }
            });
            seen += &name(&grid, record.unwrap());
            assert_eq!(has(&grid), (true, true));
        }
        assert_eq!(seen, "ababa");
        assert_eq!(has(&playlist(&[])), (false, false));
        change(&mut grid, Playlist::stop);
        assert_eq!(around(&grid), "-a");
        assert!(!grid.source::<Playlist>().unwrap().is_started());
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
        // Sorted, the one shown after them is selected, and the rows keep their order.
        let mut grid = playlist(&["c", "a", "d", "b"]);
        grid.sort_by_column(0, false);
        select(&mut grid, "b");
        let grid = Playlist::without_selected(&grid).unwrap();
        assert_eq!((names(&grid), selected(&grid)), ("cad".into(), "c".into()));
    }

    #[test]
    fn an_emptied_playlist_starts_again_with_the_first_song() {
        let mut grid = playlist(&["x", "y"]);
        start(&mut grid, "x");
        let mut emptied = vec![Playlist::cleared(&grid).unwrap()];
        select(&mut grid, "xy");
        emptied.push(Playlist::without_selected(&grid).unwrap());
        let progress = emptied[0].source::<Playlist>().unwrap().progress();
        let mut stored = playlist(&[]);
        change(&mut stored, |playlist| playlist.resume(progress, None));
        emptied.push(stored);
        for mut grid in emptied {
            let songs = ["c", "a"].map(|name| song(name, None));
            grid.extend_source(|playlist: &mut Playlist| playlist.add(songs));
            assert_eq!((names(&grid), around(&grid)), ("ca".into(), "-c".into()));
        }
    }

    #[test]
    fn songs_to_play_next_come_after_the_current_one() {
        let songs = || ["x", "y"].map(|name| song(name, None)).into();
        let next = |grid: &Grid| Playlist::with_next(grid, songs(), None).unwrap();
        assert!(Playlist::with_next(&playlist(&["a"]), Vec::new(), None).is_none());
        let mut grid = playlist(&["a", "b", "c"]);
        let unstarted = next(&grid);
        assert_eq!(
            (names(&unstarted), around(&unstarted)),
            ("xyabc".into(), "-x".into())
        );
        start(&mut grid, "b");
        select(&mut grid, "ca");
        let mut playing = next(&grid);
        assert_eq!(
            (names(&playing), around(&playing)),
            ("abxyc".into(), "ax".into())
        );
        assert_eq!(selected(&playing), "ac");
        assert_eq!(name(&playing, playing.cursor_record().unwrap()), "c");
        // With the current song gone, they go where it was.
        select(&mut playing, "b");
        let gone = next(&Playlist::without_selected(&playing).unwrap());
        assert_eq!(
            (names(&gone), around(&gone)),
            ("axyxyc".into(), "ax".into())
        );
        start(&mut grid, "c");
        select(&mut grid, "c");
        let end = next(&Playlist::without_selected(&grid).unwrap());
        assert_eq!((names(&end), around(&end)), ("abxy".into(), "bx".into()));
    }

    #[test]
    fn songs_to_play_next_can_come_bit_by_bit() {
        let path = |name: &str| song(name, None).path();
        let add = |grid: &Grid, name: &str, behind: &str| {
            Playlist::with_next(grid, vec![song(name, None)], Some(&path(behind))).unwrap()
        };
        for shuffled in [false, true] {
            // The playlist has one of them already, which is not the one that they go behind.
            let mut grid = playlist(&["x", "a", "y"]);
            start(&mut grid, "a");
            grid.extend_source(|playlist: &mut Playlist| playlist.set_shuffled(shuffled));
            grid = Playlist::with_next(&grid, vec![song("x", None)], None).unwrap();
            grid = add(&grid, "y", "x");
            grid = add(&grid, "z", "y");
            assert_eq!(names(&grid), "xaxyzy");
            // Those that were played meanwhile, or are gone, do not take any back.
            grid.extend_source(|playlist: &mut Playlist| {
                assert_eq!(play(playlist, false, 2), [2, 3]);
            });
            grid = add(&grid, "p", "x");
            grid = add(&grid, "q", "nowhere");
            assert_eq!(names(&grid), "xaxyqpzy");
            let mut next = Vec::new();
            grid.extend_source(|playlist: &mut Playlist| next = play(playlist, false, 9));
            assert_eq!(next, [4, 5, 6, 7]);

            // The one that they go behind plays already, and is there once more.
            let mut grid = playlist(&["a", "b", "x"]);
            start(&mut grid, "a");
            grid.extend_source(|playlist: &mut Playlist| playlist.set_shuffled(shuffled));
            grid = Playlist::with_next(&grid, vec![song("x", None)], None).unwrap();
            let plays = |grid: &mut Grid, record| {
                grid.extend_source(|playlist: &mut Playlist| {
                    assert_eq!(play(playlist, false, 1), [record]);
                });
            };
            plays(&mut grid, 1);
            grid = add(&grid, "y", "x");
            assert_eq!(names(&grid), "axybx");
            plays(&mut grid, 2);
        }
    }

    #[test]
    fn selected_songs_move_by_a_row_and_stay_selected() {
        let mut grid = playlist(&["a", "b", "c", "d"]);
        start(&mut grid, "b");
        select(&mut grid, "bd");
        let mut grid = Playlist::with_selected_moved(&grid, To::Earlier).unwrap();
        assert_eq!(
            (names(&grid), selected(&grid)),
            ("badc".into(), "bd".into())
        );
        assert_eq!(name(&grid, grid.cursor_record().unwrap()), "b");
        assert_eq!(around(&grid), "-a");
        // One at the end stays there while others still move.
        grid = Playlist::with_selected_moved(&grid, To::Earlier).unwrap();
        assert_eq!(names(&grid), "bdac");
        assert!(Playlist::with_selected_moved(&grid, To::Earlier).is_none());
        for expected in ["abdc", "acbd"] {
            grid = Playlist::with_selected_moved(&grid, To::Later).unwrap();
            assert_eq!(names(&grid), expected);
        }
        assert!(Playlist::with_selected_moved(&grid, To::Later).is_none());
        assert_eq!(around(&grid), "cd");

        // What is next moves too.
        select(&mut grid, "b");
        grid = Playlist::without_selected(&grid).unwrap();
        assert_eq!((names(&grid), selected(&grid)), ("acd".into(), "d".into()));
        grid = Playlist::with_selected_moved(&grid, To::Earlier).unwrap();
        assert_eq!((names(&grid), around(&grid)), ("adc".into(), "ad".into()));

        // All selected ones go to one place. From a sorted list, it is the order that is shown.
        select(&mut grid, "ac");
        grid = Playlist::with_selected_moved(&grid, To::Gap(2)).unwrap();
        assert_eq!((names(&grid), selected(&grid)), ("dac".into(), "ac".into()));
        assert!(Playlist::with_selected_moved(&grid, To::Gap(3)).is_none());
        grid.sort_by_column(0, false);
        select(&mut grid, "d");
        grid = Playlist::with_selected_moved(&grid, To::Earlier).unwrap();
        assert_eq!(names(&grid), "adc");
    }

    #[test]
    fn a_random_order_keeps_the_current_song() {
        assert!(Playlist::randomized(&playlist(&["a"])).is_none());
        let all: Vec<_> = ('a'..='z').map(|name| name.to_string()).collect();
        let mut grid = playlist(&all.iter().map(String::as_str).collect::<Vec<_>>());
        start(&mut grid, "k");
        select(&mut grid, "km");
        let random = Playlist::randomized(&grid).unwrap();
        assert_ne!(names(&random), names(&grid));
        let mut sorted: Vec<_> = names(&random).chars().collect();
        sorted.sort_unstable();
        assert_eq!(sorted, names(&grid).chars().collect::<Vec<_>>());
        let current = random.source::<Playlist>().unwrap().current().unwrap();
        assert_eq!(name(&random, current), "k");
        assert_eq!(random.selected_count(), 2);
    }

    #[test]
    fn a_stored_place_is_taken_up_again() {
        let progress = |grid: &Grid| {
            let progress = grid.source::<Playlist>().unwrap().progress();
            (progress.place, progress.current)
        };
        let mut grid = playlist(&["c", "b", "a"]);
        assert_eq!(progress(&grid), (0, false));
        start(&mut grid, "a");
        grid.sort_by_column(0, false);
        assert_eq!(progress(&grid), (2, true));
        select(&mut grid, "a");
        let removed = Playlist::without_selected(&grid).unwrap();
        assert_eq!(progress(&removed), (2, false));
        assert_eq!(around(&Playlist::cleared(&grid).unwrap()), "--");
        for (place, current, expected) in [
            (0, false, "-a"),
            (1, true, "ac"),
            (1, false, "ab"),
            (3, false, "c-"),
            // The stored songs can be fewer than they were.
            (9, true, "c-"),
        ] {
            let mut grid = playlist(&["a", "b", "c"]);
            let progress = Progress {
                place,
                current,
                ..Progress::default()
            };
            change(&mut grid, |playlist| playlist.resume(progress, None));
            assert_eq!(around(&grid), expected);
        }
    }

    #[test]
    fn marks_show_the_current_song_and_those_that_failed() {
        let mut grid = playlist(&["a", "b", "a"]);
        assert_eq!(grid.mark(0), None);
        start(&mut grid, "b");
        assert_eq!(grid.mark(1), Some(CURRENT));
        change(&mut grid, |playlist| playlist.fail("not found".into()));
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
                playlist.update(&[(song.path(), song.clone())], &Custom::default());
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
        let folder = playlist.text(RecordId(1), folder);
        assert_eq!(slashes(&*folder), "music/Album");
    }

    #[test]
    fn a_disc_goes_by_its_folder_wherever_it_was_added_from() {
        let mut playlist = Playlist::new(Custom::default());
        let mut discs = Vec::new();
        for (folder, path) in [
            ("/m/Concert/VIDEO_TS", "VIDEO_TS.IFO"),
            ("/m/Movie/BDMV", "index.bdmv"),
            ("/m", "Movie/BDMV/index.bdmv"),
        ] {
            let mut song = song("disc", Some(1));
            song.folder = Path::new(folder).into();
            Rc::get_mut(&mut song.entry).unwrap().path = path.into();
            discs.push(song);
        }
        playlist.add(discs);
        let title = playlist.columns.field(Column::Tag(Field::Title)).unwrap();
        let names = [0, 1, 2].map(|record| playlist.stand_in(RecordId(record), title).unwrap());
        assert_eq!(names, ["Concert", "Movie", "Movie"]);
    }

    #[test]
    fn a_moved_file_stays_in_the_playlist() {
        let mut playlist = Playlist::new(Custom::default());
        playlist.add(["a", "b", "a", "c"].map(|name| song(name, None)));
        playlist.start(RecordId(0));
        playlist.fail("not found".to_owned());
        playlist.start(RecordId(1));
        let revision = playlist.revision();
        let names = |playlist: &Playlist| {
            let records = (0..4).map(RecordId);
            let names = records.map(|record| playlist.text(record, FieldId(0)).into_owned());
            names.collect::<String>()
        };
        let move_all = |playlist: &mut Playlist, moves: &[(&str, &str)]| {
            let moves = moves.iter();
            let moves = moves.map(|(from, to)| (song(from, None).path(), song(to, None)));
            playlist.update(&moves.collect::<Vec<_>>(), &Custom::default());
        };
        move_all(&mut playlist, &[("a", "d")]);
        assert_eq!(names(&playlist), "dbdc");
        assert_eq!(playlist.mark(RecordId(0)), None, "it may be playable now");
        assert_eq!(playlist.current(), Some(RecordId(1)));
        assert_ne!(playlist.revision(), revision, "it has to be stored");
        // Later news about the new path reaches the song, and that about the old one does not.
        move_all(&mut playlist, &[("a", "e")]);
        assert_eq!(names(&playlist), "dbdc");
        // Files can trade places.
        for _ in 0..2 {
            move_all(&mut playlist, &[("d", "b"), ("b", "c"), ("c", "d")]);
        }
        assert_eq!(names(&playlist), "cdcb");
        // One may have moved to the place of another song that was gone.
        move_all(&mut playlist, &[("c", "b")]);
        move_all(&mut playlist, &[("b", "f")]);
        assert_eq!(names(&playlist), "fdff");
    }

    /// Files can have traded names before one of them was added from **This device**, and the library
    /// finds that out later.
    #[test]
    fn a_song_that_was_added_after_a_move_stays_where_it_is() {
        let mut playlist = Playlist::new(Custom::default());
        let added = |name, seconds| song(name, Some(seconds));
        playlist.add([added("a", 2), added("a", 1), song("a", None)]);
        let moves = [("a", "b", 1), ("b", "a", 2)];
        let moves = moves.map(|(from, to, seconds)| (song(from, None).path(), added(to, seconds)));
        playlist.update(&moves, &Custom::default());
        let records = (0..3).map(RecordId);
        let names = records.map(|record| playlist.text(record, FieldId(0)).into_owned());
        assert_eq!(names.collect::<String>(), "abb");
        assert!(playlist.contains(&song("a", None).path()));
    }

    /// A playlist with this many songs, shuffled.
    fn shuffled(songs: u32) -> Playlist {
        let mut playlist = Playlist::new(Custom::default());
        playlist.add((0..songs).map(|index| song(&index.to_string(), None)));
        playlist.set_shuffled(true);
        playlist
    }

    /// Play on until the playlist ends, or until this many songs were played.
    fn play(playlist: &mut Playlist, repeats: bool, most: u32) -> Vec<u32> {
        let songs = (0..most).map_while(|_| {
            let more = playlist.has_next(repeats);
            let coming = playlist.next(repeats);
            let next = playlist.advance(repeats);
            assert_eq!(next.is_some(), more);
            assert_eq!(next, coming, "looking at it told it");
            assert!(next.is_none() || playlist.current() == next);
            next.map(|record| record.0)
        });
        songs.collect()
    }

    fn sorted(mut songs: Vec<u32>) -> Vec<u32> {
        songs.sort_unstable();
        songs
    }

    fn range(songs: Range<u32>) -> Vec<u32> {
        songs.collect()
    }

    #[test]
    fn a_shuffled_playlist_plays_each_song_once() {
        assert_eq!(play(&mut shuffled(0), true, 9), [0; 0]);
        assert_eq!(play(&mut shuffled(1), true, 3), [0; 3]);
        let mut playlist = shuffled(50);
        assert!(!playlist.has_previous(true));
        let songs = play(&mut playlist, false, 99);
        assert_ne!(songs, range(0..50));
        assert_eq!(sorted(songs), range(0..50));

        // From a song on, it plays those after that one, and the others only if it repeats.
        playlist.stop();
        playlist.start(RecordId(30));
        let songs = play(&mut playlist, false, 99);
        assert_eq!(sorted(songs.clone()), range(31..50));
        // After all of them, that is so for the last one as well, unless it is only repeated.
        let last = songs[18];
        assert_eq!(playlist.restart(), Some(RecordId(last)));
        assert!(!playlist.has_next(false));
        playlist.start(RecordId(last));
        assert_eq!(sorted(play(&mut playlist, false, 99)), range(last + 1..50));
        playlist.start(RecordId(40));
        assert_eq!(sorted(play(&mut playlist, true, 9)), range(41..50));
        let others = play(&mut playlist, true, 40);
        assert_ne!(others, range(0..40));
        assert_eq!(sorted(others), range(0..40));
        assert_eq!(sorted(play(&mut playlist, true, 50)), range(0..50));

        // In order again, it goes on from where it is.
        playlist.start(RecordId(7));
        playlist.set_shuffled(false);
        assert_eq!(play(&mut playlist, false, 99), range(8..50));
    }

    #[test]
    fn the_last_songs_of_a_loop_are_not_among_the_first_of_the_next() {
        for (songs, apart) in [(2, 1), (3, 1), (5, 1), (6, 2), (8, 2), (9, 3), (40, 3)] {
            let mut playlist = shuffled(songs);
            let mut last = play(&mut playlist, true, songs);
            let mut firsts = HashSet::new();
            // So many that a song which can be the first is as good as never missed.
            for _ in 0..1500 {
                let next = play(&mut playlist, true, songs);
                assert_eq!(sorted(next.clone()), range(0..songs));
                let ends = &last[last.len() - apart..];
                assert!(
                    next[..apart].iter().all(|song| !ends.contains(song)),
                    "{last:?} {next:?}"
                );
                firsts.insert(next[0]);
                last = next;
            }
            // With two songs, they can only take turns.
            let expected = if songs == 2 { 1 } else { songs as usize };
            assert_eq!(firsts.len(), expected, "any song can be the first");
        }
    }

    #[test]
    fn a_shuffled_playlist_goes_back_the_way_it_came() {
        let mut playlist = shuffled(20);
        let songs = play(&mut playlist, false, 6);
        for &song in songs[..5].iter().rev() {
            assert!(playlist.has_previous(false));
            assert_eq!(playlist.go_back(false), Some(RecordId(song)));
        }
        assert!(!playlist.has_previous(true));
        assert_eq!(playlist.go_back(true), None);
        // Songs that are added meanwhile do not come between them.
        playlist.add((0..50).map(|_| song("new", None)));
        assert_eq!(play(&mut playlist, false, 5), songs[1..]);

        // One that is chosen comes next, and the rest after it.
        let chosen = (0..20).find(|song| !songs.contains(song)).unwrap();
        playlist.start(RecordId(chosen));
        playlist.start(RecordId(songs[2]));
        assert_eq!(playlist.go_back(false), Some(RecordId(chosen)));
        assert_eq!(playlist.go_back(false), Some(RecordId(songs[5])));
        assert_eq!(play(&mut playlist, false, 2), [chosen, songs[2]]);
        let mut all = play(&mut playlist, false, 99);
        all.extend(songs);
        all.push(chosen);
        assert_eq!(sorted(all), range(0..70));
    }

    #[test]
    fn a_shuffled_playlist_can_be_changed() {
        let mut playlist = shuffled(10);
        let played = play(&mut playlist, false, 4);
        let mut grid = Grid::with_row_selection(Box::new(playlist));
        // The next songs keep their order, and come before one that is added.
        for names in [["p", "q"], ["r", "s"]] {
            let songs = names.map(|name| song(name, None)).into();
            grid = Playlist::with_next(&grid, songs, None).unwrap();
        }
        grid.extend_source(|playlist: &mut Playlist| playlist.add([song("t", None)]));
        // Removed ones are not played, and the current one leaves its place.
        let current = name(&grid, grid.source::<Playlist>().unwrap().current().unwrap());
        assert_eq!(current, played[3].to_string());
        let left = (0..10).find(|song| !played.contains(song)).unwrap();
        let record = |wanted: &str| {
            let mut records = (0..grid.rows()).map(RecordId);
            records
                .find(|&record| name(&grid, record) == wanted)
                .unwrap()
        };
        let removed = [current, left.to_string(), "q".to_owned()].map(|name| record(&name));
        grid.select_records(removed, None);
        grid = Playlist::without_selected(&grid).unwrap();
        grid = Playlist::randomized(&grid).unwrap();
        let mut seen = Vec::new();
        while let Some(record) = change(&mut grid, |playlist| playlist.advance(false)) {
            seen.push(name(&grid, record));
        }
        assert_eq!(seen[..3], ["r", "s", "p"]);
        seen.sort_unstable();
        let mut rest: Vec<_> = ["p", "r", "s", "t"].map(str::to_owned).into();
        let others = (0..10).filter(|song| !played.contains(song) && *song != left);
        rest.extend(others.map(|song| song.to_string()));
        rest.sort_unstable();
        assert_eq!(seen, rest);
        let back = change(&mut grid, |playlist| {
            while playlist.go_back(false).is_some() {}
            playlist.current().unwrap()
        });
        assert_eq!(name(&grid, back), played[0].to_string());
    }

    #[test]
    fn a_stored_loop_is_taken_up_again() {
        let mut playlist = shuffled(10);
        play(&mut playlist, false, 4);
        let (progress, order) = (playlist.progress(), playlist.shuffled_order().unwrap());
        assert_eq!((progress.played, order.len()), (4, 10));
        let order = order.to_vec();
        let resumed = |progress, order: &[RecordId]| {
            let mut playlist = shuffled(10);
            playlist.resume(progress, Some(order.to_vec()));
            playlist
        };
        let mut same = resumed(progress, &order);
        assert_eq!(same.shuffled_order().unwrap(), order);
        assert_eq!(play(&mut same, true, 20)[..6], play(&mut playlist, true, 6));
        // Songs that were asked for still come before added ones.
        let mut asked = resumed(progress, &order);
        asked.go_back(false);
        asked.go_back(false);
        let mut same = resumed(asked.progress(), &order);
        same.add((0..50).map(|_| song("new", None)));
        let next = order[2..4].iter().map(|song| song.0).collect::<Vec<_>>();
        assert_eq!(play(&mut same, false, 2), next);

        // With an order that cannot be that of the playlist, it is shuffled again from there.
        let mut twice = order.clone();
        twice[9] = twice[8];
        let mut unknown = order.clone();
        unknown[9] = RecordId(10);
        let mut other = order.clone();
        other.swap(3, 4);
        let more = Progress {
            asked: 7,
            ..progress
        };
        for (progress, order) in [
            (progress, &[][..]),
            (progress, &order[..3]),
            (progress, &twice),
            (progress, &unknown),
            (progress, &other),
            (more, &order),
        ] {
            let mut playlist = resumed(progress, order);
            assert!(playlist.is_shuffled());
            assert_eq!(playlist.current(), Some(RecordId(progress.place)));
            let rest = play(&mut playlist, false, 20);
            assert_eq!(sorted(rest), range(progress.place + 1..10));
        }
    }
}
