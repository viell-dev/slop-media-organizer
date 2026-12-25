//! **Calculate `ReplayGain`**: which files count as one, and which tags get the values.

use std::{
    borrow::Cow,
    collections::{HashMap, VecDeque},
    mem,
};

use super::{Album, Column, Records, SEPARATOR};
use crate::{
    grid::{CellId, Grid, RecordId},
    loudness::{Loudness, Values, reference},
    tags::Field,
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
    groups: Vec<Group>,
    /// Groups of which all files were measured, but which have no values yet.
    complete: VecDeque<Group>,
    /// How many files are in the groups that have them.
    applied: usize,
    skipped: HashMap<RecordId, Cow<'static, str>>,
    result: Calculated,
}

/// Files that get their values together.
#[derive(Debug, Default)]
struct Group {
    /// How many files are still to be measured.
    left: usize,
    /// What the files have in common, if they have anything.
    shares: Option<Kind>,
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
    /// How many of those keep them in the library alone, as they have no place for them.
    pub library: usize,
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

    /// The tags that a file gets a value for.
    pub fn filled(self) -> impl Iterator<Item = Field> {
        let kinds = match self {
            Self::TracksAndAlbums => &[Kind::Track, Kind::Album][..],
            Self::Tracks | Self::OneTrack => &[Kind::Track],
            Self::Albums | Self::OneAlbum => &[Kind::Album],
        };
        kinds.iter().flat_map(|kind| {
            let [gain, peak, ..] = kind.tags();
            [gain, peak]
        })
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
        let filled = [gain, peak].into_iter().all(|cell| {
            // Both or none, as a gain without its peak can distort.
            cell.is_some_and(|cell| grid.editable(cell))
        });
        let texts = [
            Some(values.gain.clone()),
            Some(values.peak.clone()),
            Some(values.range.clone()),
            reference,
        ];
        let cells = [gain, peak, there(range), level].into_iter().zip(texts);
        filled.then(|| cells.filter_map(|(cell, text)| Some((cell?, text?))))
    }
}

fn cell(grid: &Grid, record: RecordId, tag: Field) -> Option<CellId> {
    let columns = grid.source::<Records>()?.columns();
    let field = columns.field(Column::Tag(tag))?;
    Some(CellId { record, field })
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
        let others = if self.shares.is_none() {
            ""
        } else if calculation.by_album() {
            ", so its album has no new values"
        } else {
            ", so the files that count as one with it have no values"
        };
        format!("Not measured{others}: {reason}")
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
            groups: Vec::new(),
            complete: VecDeque::new(),
            applied: 0,
            skipped: HashMap::new(),
            result: Calculated::default(),
        };
        let mut albums = HashMap::new();
        let source = grid.source::<Records>();
        for &record in records {
            let Some(source) = source else { break };
            let next = measured.groups.len();
            let (group, shares) = match calculation {
                Calculation::OneTrack => (0, Some(Kind::Track)),
                Calculation::OneAlbum => (0, Some(Kind::Album)),
                // The file has an issue of its own.
                _ if source.known(record).is_err() => continue,
                Calculation::Tracks => (next, None),
                Calculation::TracksAndAlbums | Calculation::Albums => {
                    if let Some(album) = album(grid, source, record) {
                        let group = albums.entry(album).or_insert(next);
                        (*group, Some(Kind::Album))
                    } else {
                        measured.result.without_album += 1;
                        if calculation == Calculation::Albums {
                            continue;
                        }
                        (next, None)
                    }
                }
            };
            if group == next {
                measured.groups.push(Group {
                    shares,
                    ..Group::default()
                });
            }
            measured.groups[group].left += 1;
            measured.places.insert(record, group);
            measured.files.push(record);
        }
        measured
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
            if group.shares.is_some() {
                group.sound.push(sound);
            }
            own.flatten()
        });
        group.add(record, own);
        if group.left == 0 {
            self.complete.push_back(mem::take(group));
        }
    }

    /// Whether a file was measured, or should have been, without getting all its values.
    #[must_use]
    pub fn lacks(&self, record: RecordId) -> bool {
        self.skipped.contains_key(&record)
    }

    /// Whether there is something to [`apply`](Self::apply).
    #[must_use]
    pub fn is_waiting(&self) -> bool {
        !self.complete.is_empty()
    }

    /// Of how many files the values were applied, or are known to be missing.
    #[must_use]
    pub fn applied(&self) -> usize {
        self.applied
    }

    /// Set the tags of the files for which everything was measured that their values depend on, as
    /// one step that can be undone. This ends with the album with which it gets to `enough` files.
    /// Return what became of all files up to now.
    pub fn apply(&mut self, grid: &mut Grid, enough: usize) -> Calculated {
        if self.complete.is_empty() {
            return self.result;
        }
        let mut cells = Vec::new();
        let enough = self.applied.saturating_add(enough);
        while self.applied < enough
            && let Some(group) = self.complete.pop_front()
        {
            self.applied += group.files.len();
            let common = group.common();
            for (record, own) in &group.files {
                let own = match own {
                    Ok(own) => own.as_ref(),
                    Err(reason) => {
                        let note = group.not_measured(self.calculation, reason);
                        self.skipped.insert(*record, note.into());
                        continue;
                    }
                };
                let own = self.calculation.each().then_some((Kind::Track, own));
                let common = common.as_ref();
                let common = common.map(|(kind, values)| (*kind, values.as_ref()));
                let whole = group.shares.is_none() || common.is_some();
                let values = own.into_iter().chain(common);
                let filled = self.fill(grid, *record, values, &mut cells);
                if let Some(library) = filled.filter(|_| whole) {
                    self.result.files += 1;
                    self.result.library += usize::from(library);
                }
            }
        }
        self.result.skipped = self.skipped.len();
        grid.resplit(cells);
        self.report(grid);
        self.result
    }

    /// Have the records say again why files have no values, which a save makes them forget.
    pub fn report(&self, grid: &mut Grid) {
        let skipped = self.skipped.clone();
        grid.update_source(|records: &mut Records| records.report_skipped(skipped));
    }

    /// Add the new texts for a file to `cells`, or note why it lacks some. Return whether only the
    /// library has a place for them, unless some are missing.
    fn fill<'a>(
        &mut self,
        grid: &Grid,
        record: RecordId,
        values: impl Iterator<Item = (Kind, Option<&'a Values>)>,
        cells: &mut Vec<(CellId, String)>,
    ) -> Option<bool> {
        let records = grid.source::<Records>()?;
        // The file has an issue of its own.
        records.known(record).ok()?;
        let (mut some, mut library, mut note) = (false, false, None);
        for (kind, values) in values {
            let Some(values) = values else {
                note = Some(SILENT);
                continue;
            };
            let Some(new) = kind.cells(grid, record, values) else {
                note = Some("The file has no place for these tags");
                continue;
            };
            cells.extend(new);
            some = true;
            library |= !records.has_place(record, kind.tags()[0]);
        }
        if let Some(note) = note {
            self.skipped.insert(record, note.into());
            return None;
        }
        some.then_some(library)
    }
}

/// Why a file has no gain.
const SILENT: &str = "It is silent or shorter than 0.4 seconds, so there is no loudness to \
                      calculate a gain from";

#[cfg(test)]
mod tests;
