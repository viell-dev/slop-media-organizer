//! **Calculate `ReplayGain`**: which files count as one, and which tags get the values.

use std::{borrow::Cow, collections::HashMap};

use super::{Column, Records};
use crate::{
    grid::{CellId, Grid, RecordId},
    loudness::{Loudness, Values, reference},
    tags::Field,
};

/// What the values are calculated for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Calculation {
    /// Each file on its own.
    EachTrack,
    /// All files as if they were one track, such as an opening that leads into a song.
    OneTrack,
    /// All files as if they were one album.
    OneAlbum,
}

/// What was measured of files so far. It stays small for many of them.
#[derive(Debug)]
pub struct Measured {
    calculation: Calculation,
    /// Each file with its values, if it has some of its own, or why it was not measured.
    files: Vec<(RecordId, Result<Option<Values>, String>)>,
    /// The files that count as one.
    one: Vec<Loudness>,
}

/// What became of the files that were measured.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Calculated {
    /// How many of them have their values now.
    pub files: usize,
    /// How many of those keep them in the library alone, as they have no place for them.
    pub library: usize,
    /// How many have none. The records say why.
    pub skipped: usize,
}

impl Calculation {
    /// Every calculation, in the order in which they are offered.
    pub const ALL: [Self; 3] = [Self::EachTrack, Self::OneTrack, Self::OneAlbum];

    /// The tags for the gain and the peak, which are the first ones, and those that only change
    /// where a file has them. Those of the other kind stay as they are.
    const fn tags(self) -> [Field; 4] {
        use Field::{
            ReplayGainAlbumGain, ReplayGainAlbumPeak, ReplayGainAlbumRange,
            ReplayGainReferenceLoudness, ReplayGainTrackGain, ReplayGainTrackPeak,
            ReplayGainTrackRange,
        };
        let [gain, peak, range] = match self {
            Self::EachTrack | Self::OneTrack => [
                ReplayGainTrackGain,
                ReplayGainTrackPeak,
                ReplayGainTrackRange,
            ],
            Self::OneAlbum => [
                ReplayGainAlbumGain,
                ReplayGainAlbumPeak,
                ReplayGainAlbumRange,
            ],
        };
        [gain, peak, range, ReplayGainReferenceLoudness]
    }

    /// The tags that every file gets a value for.
    #[must_use]
    pub const fn filled(self) -> [Field; 2] {
        let [gain, peak, ..] = self.tags();
        [gain, peak]
    }

    /// The new texts of a file's cells, unless they cannot be edited.
    fn cells(
        self,
        grid: &Grid,
        record: RecordId,
        values: Values,
    ) -> Option<impl Iterator<Item = (CellId, String)>> {
        let columns = grid.source::<Records>()?.columns();
        let cell = |tag| {
            let field = columns.field(Column::Tag(tag))?;
            Some(CellId { record, field })
        };
        let [gain, peak, range, level] = self.tags().map(cell);
        let there = |cell: Option<CellId>| cell.filter(|&cell| !grid.value(cell).is_empty());
        let level = there(level);
        let reference = level.map(|cell| reference(&grid.value(cell)));
        let filled = [gain, peak].into_iter().all(|cell| {
            // Both or none, as a gain without its peak can distort.
            cell.is_some_and(|cell| grid.editable(cell))
        });
        let texts = [
            Some(values.gain),
            Some(values.peak),
            Some(values.range),
            reference,
        ];
        let cells = [gain, peak, there(range), level].into_iter().zip(texts);
        filled.then(|| cells.filter_map(|(cell, text)| Some((cell?, text?))))
    }
}

impl Measured {
    /// Start without files.
    #[must_use]
    pub const fn new(calculation: Calculation) -> Self {
        Self {
            calculation,
            files: Vec::new(),
            one: Vec::new(),
        }
    }

    /// Add what was measured of the file of a record, or why that could not be done.
    pub fn add(&mut self, record: RecordId, result: Result<Loudness, String>) {
        let values = result.map(|loudness| {
            if self.calculation == Calculation::EachTrack {
                return Values::of([&loudness]);
            }
            self.one.push(loudness);
            None
        });
        self.files.push((record, values));
    }

    /// Set the tags of valid records from what was measured of their files, as one step that can be
    /// undone. A grid without file records stays as it is.
    ///
    /// If several files count as one, all have to be measured for any to get a value.
    pub fn apply(self, grid: &mut Grid) -> Calculated {
        let Self {
            calculation,
            files,
            one,
        } = self;
        let mut result = Calculated::default();
        let Some(records) = grid.source::<Records>() else {
            return result;
        };
        let each = calculation == Calculation::EachTrack;
        let complete = each || files.iter().all(|(_, values)| values.is_ok());
        let one = Values::of(&one);
        let mut skipped = HashMap::<_, Cow<'static, str>>::new();
        let mut cells = Vec::new();
        for (record, values) in files {
            let note = match values.map(|own| if each { own } else { one.clone() }) {
                Err(reason) if each => format!("Not measured: {reason}").into(),
                Err(reason) => format!(
                    "Not measured, so the files that count as one with it have no values: {reason}"
                )
                .into(),
                Ok(_) if !complete => continue,
                Ok(None) => SILENT.into(),
                // The file has an issue of its own.
                Ok(Some(_)) if records.known(record).is_err() => continue,
                Ok(Some(values)) => {
                    if let Some(new) = calculation.cells(grid, record, values) {
                        cells.extend(new);
                        result.files += 1;
                        let place = records.has_place(record, calculation.tags()[0]);
                        result.library += usize::from(!place);
                        continue;
                    }
                    "The file has no place for these tags".into()
                }
            };
            skipped.insert(record, note);
        }
        result.skipped = skipped.len();
        grid.resplit(cells);
        grid.update_source(|records: &mut Records| records.report_skipped(skipped));
        result
    }
}

/// Why a file has no gain.
const SILENT: &str = "It is silent or shorter than 0.4 seconds, so there is no loudness to \
                      calculate a gain from";

#[cfg(test)]
mod tests;
