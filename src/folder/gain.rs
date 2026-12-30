//! **Calculate `ReplayGain`**: which files count as one, and which tags get the values.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet, VecDeque},
    mem,
};

use super::{Album, Column, Records, SEPARATOR};
use crate::{
    grid::{CellId, Grid, RecordId},
    loudness::{Loudness, Values, reference},
    tags::Field,
    tr, tr_mark, translation,
};

/// What the values are calculated for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Calculation {
    /// Each file as a track, and the albums that the files are of.
    TracksAndAlbums,
    /// Each file as a track.
    Tracks,
    /// The albums that the files are of.
    Albums,
    /// All files as if they were one track, such as an opening that leads into a song.
    OneTrack,
    /// All files as if they were one album.
    OneAlbum,
}

/// Which gain a value is for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    Track,
    Album,
}

/// What was measured of files so far. It stays small for many of them.
#[derive(Debug)]
pub struct Measured {
    calculation: Calculation,
    files: Vec<RecordId>,
    /// The group that each file is in.
    places: HashMap<RecordId, usize>,
    /// Songs whose whole recording is in the same group. Only the file counts towards the common
    /// values, including the sound before and between its songs.
    covered: HashSet<RecordId>,
    groups: Vec<Group>,
    /// Groups of which all files were measured, but which have no values yet.
    complete: VecDeque<Group>,
    /// How many files are in the groups that have them.
    applied: usize,
    /// The files that have all their values now.
    filled: HashSet<RecordId>,
    /// Those of them of which the library alone keeps some values.
    library: HashSet<RecordId>,
    /// The files that only have some of their values.
    partly: HashSet<RecordId>,
    skipped: HashMap<RecordId, Cow<'static, str>>,
    without_album: usize,
    albums: usize,
}

/// Files that get their values together.
#[derive(Debug, Default)]
struct Group {
    /// How many files are still to be measured.
    left: usize,
    /// What the files have in common, if they have anything.
    shares: Option<Kind>,
    /// Whether the files lack the values of their album, as another file of it could not be read.
    lacks_album: bool,
    /// The sound of the files, for what they have in common.
    sound: Vec<Loudness>,
    /// The files with their values as tracks, if they get any, or why they were not measured.
    files: Vec<(RecordId, Result<Option<Values>, String>)>,
}

/// What became of the files that were measured.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Calculated {
    /// How many of them have all their values now.
    pub files: usize,
    /// How many of those have no place for some values, which only the library keeps.
    pub library: usize,
    /// How many only have some of their values, such as those of the track but not of the album.
    pub partly: usize,
    /// How many lack a value. The records say why.
    pub skipped: usize,
    /// How many belong to no album, though their albums were asked for.
    pub without_album: usize,
}

impl Calculation {
    /// Those that go by the tags of the files, in the order in which they are offered.
    pub const BY_TAGS: [Self; 3] = [Self::TracksAndAlbums, Self::Tracks, Self::Albums];
    /// Those that take all files as one, in the order in which they are offered.
    pub const AS_ONE: [Self; 2] = [Self::OneTrack, Self::OneAlbum];

    /// Whether the files are measured by the album that they are of.
    #[must_use]
    pub const fn by_album(self) -> bool {
        matches!(self, Self::TracksAndAlbums | Self::Albums)
    }

    /// Whether each file has values of its own.
    const fn each(self) -> bool {
        matches!(self, Self::TracksAndAlbums | Self::Tracks)
    }

    /// The tags that it has values for.
    pub fn filled(self) -> impl Iterator<Item = Field> {
        let kinds = match self {
            Self::TracksAndAlbums => &[Kind::Track, Kind::Album][..],
            Self::Tracks | Self::OneTrack => &[Kind::Track],
            Self::Albums | Self::OneAlbum => &[Kind::Album],
        };
        kinds.iter().flat_map(|kind| kind.filled())
    }
}

impl Kind {
    /// The tags for the gain and the peak, which are the first ones, and those that only change
    /// where a file has them. Those of the other kind stay as they are.
    const fn tags(self) -> [Field; 4] {
        use Field::{
            ReplayGainAlbumGain, ReplayGainAlbumPeak, ReplayGainAlbumRange,
            ReplayGainReferenceLoudness, ReplayGainTrackGain, ReplayGainTrackPeak,
            ReplayGainTrackRange,
        };
        let [gain, peak, range] = match self {
            Self::Track => [
                ReplayGainTrackGain,
                ReplayGainTrackPeak,
                ReplayGainTrackRange,
            ],
            Self::Album => [
                ReplayGainAlbumGain,
                ReplayGainAlbumPeak,
                ReplayGainAlbumRange,
            ],
        };
        [gain, peak, range, ReplayGainReferenceLoudness]
    }

    /// The tags that every file gets.
    const fn filled(self) -> [Field; 2] {
        let [gain, peak, ..] = self.tags();
        [gain, peak]
    }

    /// Whether the cells for the gain and the peak of a file can be edited. It needs both, as a gain
    /// without its peak can distort.
    fn fits(self, grid: &Grid, record: RecordId) -> bool {
        self.filled()
            .into_iter()
            .all(|tag| cell(grid, record, tag).is_some_and(|cell| grid.editable(cell)))
    }

    /// The new texts of a file's cells, unless they cannot be edited.
    fn cells(
        self,
        grid: &Grid,
        record: RecordId,
        values: &Values,
    ) -> Option<impl Iterator<Item = (CellId, String)>> {
        let cell = |tag| cell(grid, record, tag);
        let [gain, peak, range, level] = self.tags().map(cell);
        let there = |cell: Option<CellId>| cell.filter(|&cell| !grid.value(cell).is_empty());
        let level = there(level);
        let reference = level.map(|cell| reference(&grid.value(cell)));
        let texts = [
            Some(values.gain.clone()),
            Some(values.peak.clone()),
            Some(values.range.clone()),
            reference,
        ];
        let cells = [gain, peak, there(range), level].into_iter().zip(texts);
        let fits = self.fits(grid, record);
        fits.then(|| cells.filter_map(|(cell, text)| Some((cell?, text?))))
    }
}

fn cell(grid: &Grid, record: RecordId, tag: Field) -> Option<CellId> {
    let columns = grid.source::<Records>()?.columns();
    let field = columns.field(Column::Tag(tag))?;
    Some(CellId { record, field })
}

/// Whether the library alone has to keep one of these values of a file, as that has no place for it.
fn only_in_library(
    records: &Records,
    record: RecordId,
    tags: impl IntoIterator<Item = Field>,
) -> bool {
    let mut tags = tags.into_iter();
    records.kept(record).is_some() && tags.any(|tag| !records.has_place(record, tag))
}

/// The album that a file is of by what its cells have now.
fn album(grid: &Grid, records: &Records, record: RecordId) -> Option<Album> {
    let text = |tag| {
        let text = cell(grid, record, tag).map(|cell| grid.value(cell));
        let text = text.unwrap_or_default();
        // Names can be split in one file and not in the next one.
        records.values(record, tag, &text).join(SEPARATOR)
    };
    Album::of(text, &records.path(record))
}

impl Group {
    fn add(&mut self, record: RecordId, own: Result<Option<Values>, String>) {
        self.files.push((record, own));
        self.left -= 1;
    }

    /// The values that the files have in common, if they were all measured.
    fn common(&self) -> Option<(Kind, Option<Values>)> {
        let measured = self.files.iter().all(|(_, own)| own.is_ok());
        let kind = self.shares.filter(|_| measured)?;
        Some((kind, Values::of(&self.sound)))
    }

    /// Why a file has no values, if it could not be measured.
    fn not_measured(&self, calculation: Calculation, reason: &str) -> String {
        if self.shares.is_none() {
            tr!("Not measured: {reason}", reason)
        } else if calculation.by_album() {
            tr!(
                // Translators: “its” refers to the file whose loudness could not be measured.
                "Not measured, so its album has no new values: {reason}",
                reason
            )
        } else {
            tr!(
                // Translators: “it” is one of several files measured as one track or album.
                "Not measured, so the files that count as one with it have no values: {reason}",
                reason
            )
        }
    }
}

impl Measured {
    /// Start with valid records of the files of `grid`, which decides what they have in common.
    #[must_use]
    pub fn new(calculation: Calculation, grid: &Grid, records: &[RecordId]) -> Self {
        let mut measured = Self {
            calculation,
            files: Vec::new(),
            places: HashMap::new(),
            covered: HashSet::new(),
            groups: Vec::new(),
            complete: VecDeque::new(),
            applied: 0,
            filled: HashSet::new(),
            library: HashSet::new(),
            partly: HashSet::new(),
            skipped: HashMap::new(),
            without_album: 0,
            albums: 0,
        };
        if let Some(source) = grid.source::<Records>() {
            measured.group(grid, source, records);
        }
        measured
    }

    /// Find out which files have values in common.
    fn group(&mut self, grid: &Grid, source: &Records, records: &[RecordId]) {
        // Albums of which a file could not be read. Their values would be wrong without it.
        let mut lost = HashSet::new();
        for &record in records {
            if self.calculation.by_album()
                && let Some(album) = source.lost_album(record)
            {
                let reason = tr!(
                    // Translators: “its” refers to the file whose tags could not be read.
                    "Not read, so its album has no new values"
                );
                self.skipped.insert(record, reason.into());
                lost.insert(album);
            }
            if source.is_song(record) && source.song_part(record).is_none() {
                if source.known(record).is_ok() {
                    let reason = tr!("The list of subtracks no longer has this song");
                    self.skipped.insert(record, reason.into());
                }
                // There is no part to measure. Never substitute the whole file for a missing
                // song or give the rest of a selection its values as one without it.
                if matches!(
                    self.calculation,
                    Calculation::OneTrack | Calculation::OneAlbum
                ) {
                    return;
                }
            }
        }
        let mut albums = HashMap::new();
        for &record in records {
            if self.skipped.contains_key(&record) {
                continue;
            }
            let next = self.groups.len();
            let mut lacks_album = false;
            let (group, shares) = match self.calculation {
                Calculation::OneTrack => (0, Some(Kind::Track)),
                Calculation::OneAlbum => (0, Some(Kind::Album)),
                // The file has an issue of its own.
                _ if source.known(record).is_err() => continue,
                Calculation::Tracks => (next, None),
                Calculation::TracksAndAlbums | Calculation::Albums => {
                    let album = album(grid, source, record);
                    self.without_album += usize::from(album.is_none());
                    lacks_album = album.as_ref().is_some_and(|album| lost.contains(album));
                    match album.filter(|_| !lacks_album) {
                        Some(album) => (*albums.entry(album).or_insert(next), Some(Kind::Album)),
                        None if self.calculation == Calculation::Albums => continue,
                        None => (next, None),
                    }
                }
            };
            if group == next {
                self.albums += usize::from(shares == Some(Kind::Album));
                self.groups.push(Group {
                    shares,
                    lacks_album,
                    ..Group::default()
                });
            }
            self.groups[group].left += 1;
            self.places.insert(record, group);
            self.files.push(record);
        }
        self.leave_out(grid);
        if !source.has_songs() {
            return;
        }
        let files = source.files();
        for &record in &self.files {
            let file = files[source.place(record)];
            if source.is_song(record)
                && !source.is_song(file)
                && self.places.get(&file) == self.places.get(&record)
            {
                self.covered.insert(record);
            }
        }
    }

    /// Leave out files that have no place for the values, such as those of a CD, unless one that is
    /// measured with them has.
    fn leave_out(&mut self, grid: &Grid) {
        let each = self.calculation.each().then_some(Kind::Track);
        let mut fits = vec![false; self.groups.len()];
        for &record in &self.files {
            let place = self.places[&record];
            let mut kinds = each.into_iter().chain(self.groups[place].shares);
            fits[place] = fits[place] || kinds.any(|kind| kind.fits(grid, record));
        }
        for (group, _) in self.groups.iter().zip(&fits).filter(|(_, fits)| !**fits) {
            self.albums -= usize::from(group.shares == Some(Kind::Album));
        }
        self.files.retain(|record| {
            let fits = fits[self.places[record]];
            if !fits {
                self.places.remove(record);
                self.skipped
                    .insert(*record, translation::find(NO_PLACE).into());
            }
            fits
        });
    }

    /// The files to measure.
    #[must_use]
    pub fn files(&self) -> &[RecordId] {
        &self.files
    }

    /// Add what was measured of one of the [`files`](Self::files), or why that could not be done.
    /// Each file is added once.
    pub fn add(&mut self, record: RecordId, result: Result<Loudness, String>) {
        let Some(&place) = self.places.get(&record) else {
            return;
        };
        let group = &mut self.groups[place];
        let own = result.map(|sound| {
            let own = self.calculation.each().then(|| Values::of([&sound]));
            if group.shares.is_some() && !self.covered.contains(&record) {
                group.sound.push(sound);
            }
            own.flatten()
        });
        group.add(record, own);
        if group.left == 0 {
            self.complete.push_back(mem::take(group));
        }
    }

    /// How many albums get values if all goes well.
    #[must_use]
    pub fn albums(&self) -> usize {
        self.albums
    }

    /// Of how many files the library alone is going to keep some values, as they have no place for
    /// them.
    #[must_use]
    pub fn only_in_library(&self, grid: &Grid) -> usize {
        let Some(records) = grid.source::<Records>() else {
            return 0;
        };
        let own = self.calculation.each().then_some(Kind::Track);
        let files = self.files.iter().filter(|file| {
            // A file without an album gets no values for one.
            let shares = self.groups[self.places[file]].shares;
            let tags = own.into_iter().chain(shares).flat_map(Kind::filled);
            only_in_library(records, **file, tags)
        });
        files.count()
    }

    /// Whether some files were measured whose values are not applied yet.
    #[must_use]
    pub fn is_waiting(&self) -> bool {
        !self.complete.is_empty()
    }

    /// Of how many files the values were applied, or are known to be missing.
    #[must_use]
    pub fn applied(&self) -> usize {
        self.applied
    }

    /// Take back that a file has its values, as they could not be saved.
    pub fn not_saved(&mut self, record: RecordId) {
        for files in [&mut self.filled, &mut self.library, &mut self.partly] {
            files.remove(&record);
        }
    }

    /// What became of the files up to now.
    #[must_use]
    pub fn result(&self) -> Calculated {
        Calculated {
            files: self.filled.len(),
            library: self.library.len(),
            partly: self.partly.len(),
            skipped: self.skipped.len(),
            without_album: self.without_album,
        }
    }

    /// Set the tags of the files for which everything was measured that their values depend on, as
    /// one step that can be undone.
    pub fn apply(&mut self, grid: &mut Grid) {
        let groups = mem::take(&mut self.complete);
        self.apply_groups(grid, groups);
        self.report(grid);
    }

    /// Like [`apply`](Self::apply), for one album or one file alone. The records only know why files
    /// have no values after a [`report`](Self::report).
    pub fn apply_next(&mut self, grid: &mut Grid) {
        let Some(group) = self.complete.pop_front() else {
            return;
        };
        // All the tracks within one file arrive together. Save them together too, so that a
        // recording or its sheet does not have to be rewritten once for each song.
        let mut groups = vec![group];
        if groups[0].shares.is_none()
            && let Some(source) = grid.source::<Records>()
        {
            let file = source.place(groups[0].files[0].0);
            while let Some(next) = self.complete.front()
                && next.shares.is_none()
                && source.place(next.files[0].0) == file
            {
                groups.extend(self.complete.pop_front());
            }
        }
        self.apply_groups(grid, groups);
    }

    fn apply_groups(&mut self, grid: &mut Grid, groups: impl IntoIterator<Item = Group>) {
        let mut cells = Vec::new();
        for group in groups {
            self.applied += group.files.len();
            let common = group.common();
            let whole = !group.lacks_album && (group.shares.is_none() || common.is_some());
            for (record, own) in &group.files {
                let own = match own {
                    Ok(own) => own.as_ref(),
                    Err(reason) => {
                        let note = group.not_measured(self.calculation, reason);
                        self.skipped.insert(*record, note.into());
                        continue;
                    }
                };
                // The file has an issue of its own.
                let records = grid.source::<Records>();
                if records.is_none_or(|records| records.known(*record).is_err()) {
                    continue;
                }
                let own = self.calculation.each().then_some((Kind::Track, own));
                let common = common.as_ref();
                let common = common.map(|(kind, values)| (*kind, values.as_ref()));
                let values = own.into_iter().chain(common);
                let before = cells.len();
                let result = fill(grid, *record, values, &mut cells);
                if whole && let Ok(library) = result {
                    self.filled.insert(*record);
                    self.library.extend(library.then_some(*record));
                } else if cells.len() > before {
                    self.partly.insert(*record);
                }
                if let Err(note) = result {
                    self.skipped.insert(*record, translation::find(note).into());
                }
            }
        }
        grid.resplit(cells);
    }

    /// Have the records say again why files have no values, which a save makes them forget.
    pub fn report(&self, grid: &mut Grid) {
        let skipped = self.skipped.clone();
        grid.update_source(|records: &mut Records| records.report_skipped(skipped));
    }
}

/// Add the new texts for a file to `cells`. Return whether the library alone keeps some of them, or
/// why some are missing.
fn fill<'a>(
    grid: &Grid,
    record: RecordId,
    values: impl Iterator<Item = (Kind, Option<&'a Values>)>,
    cells: &mut Vec<(CellId, String)>,
) -> Result<bool, &'static str> {
    let records = grid.source::<Records>().ok_or(NO_PLACE)?;
    let (mut library, mut missing) = (false, None);
    for (kind, values) in values {
        let Some(values) = values else {
            missing = Some(SILENT);
            continue;
        };
        let Some(new) = kind.cells(grid, record, values) else {
            missing = Some(NO_PLACE);
            continue;
        };
        cells.extend(new);
        library |= only_in_library(records, record, kind.filled());
    }
    missing.map_or(Ok(library), Err)
}

const NO_PLACE: &str = tr_mark!("The file has no place for these tags");

/// Why a file has no gain.
const SILENT: &str = tr_mark!(
    // Translators: “It” is the audio being measured for ReplayGain.
    "It is silent or shorter than 0.4 seconds, so there is no loudness to calculate a gain from"
);

#[cfg(test)]
mod tests;
