//! The songs within one long recording, such as a concert or an album in a single file.
//!
//! CUE sheets, chapters and the field of Helium Music Manager all say where songs start and what
//! they are called, each in its own way. [`Songs`] is what they have in common.

mod beside;
pub(crate) mod chapters;
mod check;
mod draft;
mod found;
mod helium;
mod listed;
mod new_list;
mod plan;
mod sheet;
mod taken;

use std::{cmp::Ordering, time::Duration};

use crate::tags::{Field, Fields};

pub(crate) use beside::NewSheet;
pub use beside::{Beside, SheetStamp};
pub use chapters::{Change as ChapterChange, Kind as ChapterKind};
pub use check::{Mismatch, check, differ};
pub use draft::{Draft, MOST, place_text, read_place};
pub use found::{Found, Key, Source, find, in_tags};
pub(crate) use found::{Stored, all_keys, is_chapter, is_source, keys};
pub use helium::read as read_helium;
pub(crate) use listed::of_songs;
pub use listed::{Identity, KeptSong, Listed, list, same_songs};
pub(crate) use new_list::{Arranged, SheetChange, arrange, destination};
pub use new_list::{InTags, Known, NewList, Places};
pub(crate) use plan::kept_in_new;
pub use plan::{KeptSongs, Late, Rewritten, SongEdits, is_none, kept_after};
pub(crate) use sheet::{LARGEST, file_name, is_sheet, leave_out, name_file};
pub use sheet::{Sheet, Unusable};
pub(crate) use taken::{Around, Gone, Taken, lines, take};

/// A place in a recording, in the units that it was stored in. CUE sheets count in 1/75 of a second,
/// which is no whole number of milliseconds.
#[derive(Clone, Copy, Debug)]
pub struct Position {
    units: u64,
    per_second: u32,
}

impl Position {
    pub(crate) const fn ticks(units: u64, per_second: u32) -> Self {
        Self { units, per_second }
    }

    /// The start of a recording.
    pub const START: Self = Self::millis(0);

    /// A place in 1/75 of a second, as CUE sheets have them.
    #[must_use]
    pub const fn frames(frames: u64) -> Self {
        Self {
            units: frames,
            per_second: 75,
        }
    }

    /// A place in milliseconds.
    #[must_use]
    pub const fn millis(millis: u64) -> Self {
        Self {
            units: millis,
            per_second: 1000,
        }
    }

    /// The nearest 1/75 of a second, as sheets have them.
    #[must_use]
    pub fn frame(self) -> u64 {
        let frames = u128::from(self.units) * 75 + u128::from(self.per_second) / 2;
        u64::try_from(frames / u128::from(self.per_second)).unwrap_or(u64::MAX)
    }

    /// The time from the start of the recording, to the next nanosecond.
    #[must_use]
    pub fn time(self) -> Duration {
        let per_second = u64::from(self.per_second);
        let (seconds, rest) = (self.units / per_second, self.units % per_second);
        let nanos = rest * 1_000_000_000 + per_second / 2;
        Duration::from_secs(seconds) + Duration::from_nanos(nanos / per_second)
    }
}

impl Ord for Position {
    fn cmp(&self, other: &Self) -> Ordering {
        let of = |a: &Self, b: &Self| u128::from(a.units) * u128::from(b.per_second);
        of(self, other).cmp(&of(other, self))
    }
}

impl PartialOrd for Position {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The same place is the same in all units.
impl PartialEq for Position {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Position {}

/// A song in a new list of those in a recording.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Placed {
    /// Which of the songs in the list so far this is, by its number, unless it is a new one.
    pub was: Option<u32>,
    /// Where it starts.
    pub start: Position,
}

impl Placed {
    /// Its place in the list so far.
    fn place_before(&self) -> Option<usize> {
        usize::try_from(self.was?).ok()?.checked_sub(1)
    }
}

/// One of the songs in a recording. It goes on until the next one starts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Song {
    /// Where it starts.
    pub start: Position,
    /// What is stored for this song. Everything else is as for the whole recording.
    pub values: Fields,
}

/// The songs of a recording, in the order in which they are heard.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Songs {
    /// What is stored for all of them together, such as the album.
    pub shared: Fields,
    /// The songs. There are at least two, and each starts later than the one before.
    pub songs: Vec<Song>,
}

/// Store a value, unless there is none.
fn put(values: &mut Fields, field: Field, value: &str) {
    let value = value.trim();
    if !value.is_empty() {
        values.insert(field, vec![value.to_owned()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_the_same_in_all_units() {
        let second = Position::frames(75);
        assert_eq!(second, Position::millis(1000));
        assert_eq!(second.time(), Duration::from_secs(1));
        let frame = Position::frames(1);
        assert!(Position::millis(13) < frame && frame < Position::millis(14));
        assert_eq!(frame.time(), Duration::from_nanos(13_333_333));
        // Rounding does not add up over a long recording.
        let late = Position::frames(75 * 86_400 + 74);
        assert_eq!(late.time(), Duration::new(86_400, 986_666_667));
        assert_eq!(Position::START.time(), Duration::ZERO);
    }
}
