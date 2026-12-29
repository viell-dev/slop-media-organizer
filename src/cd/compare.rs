//! Putting several readings of the same part of a CD together.

use super::{FRAMES, Frame};

/// How many sectors a reading has on each side of the part that it is of, so that one that is shifted
/// still has all of it. Drives start at most a few sectors beside the right place.
pub(super) const MARGIN: u32 = 8;

/// By how many frames a reading can be shifted against what was read before.
const REACH: i64 = MARGIN as i64 * FRAMES as i64;

/// How many sectors are tried to find out how a reading is shifted. The first one can be wrong.
const TRIES: usize = 20;

/// The sound of a sector.
type Sector = [Frame; FRAMES as usize];

/// One reading of a part. Its sectors are counted from the start of the part, so those of the margin
/// before it are negative.
pub(super) struct Take {
    sound: Vec<Frame>,
    /// Whether the drive could read each sector, or `None` if it was not asked, as outside the disc.
    read: Vec<Option<bool>>,
}

impl Take {
    /// One that is silent so far, for a part with so many sectors.
    pub(super) fn new(sectors: u32) -> Self {
        let sectors = sectors + 2 * MARGIN;
        Self {
            sound: vec![Frame::default(); (sectors * FRAMES) as usize],
            read: vec![None; sectors as usize],
        }
    }

    /// Where a sector is, if it is one of the reading.
    fn index(&self, sector: i64) -> Option<usize> {
        let index = usize::try_from(sector + i64::from(MARGIN)).ok()?;
        (index < self.read.len()).then_some(index)
    }

    /// Set the sound of a sector, if it is one of the reading, or note that it could not be read.
    pub(super) fn put(&mut self, sector: i64, sound: Option<&[Frame]>) {
        let Some(index) = self.index(sector) else {
            return;
        };
        self.read[index] = Some(sound.is_some());
        if let Some(sound) = sound {
            self.sound[index * FRAMES as usize..][..FRAMES as usize].copy_from_slice(sound);
        }
    }

    /// Whether the drive could not read this sector.
    pub(super) fn is_lost(&self, sector: i64) -> bool {
        self.index(sector)
            .is_some_and(|index| self.read[index] == Some(false))
    }

    /// The sound that belongs to a sector if the reading is shifted by so many frames. A shifted one
    /// lacks a bit of the start or the end of the disc, which only counts as silent next to silence.
    fn at(&self, sector: i64, shift: i64) -> Option<&Sector> {
        const LENGTH: usize = FRAMES as usize;
        let start = (sector + i64::from(MARGIN)) * i64::from(FRAMES) + shift;
        let start = usize::try_from(start).ok()?;
        let sound = self.sound.get(start..)?.first_chunk()?;
        let sectors = &self.read[start / LENGTH..(start + LENGTH).div_ceil(LENGTH)];
        let is_silent = || sound.as_flattened().iter().all(|byte| *byte == 0);
        let is_there = sectors.iter().all(|read| match read {
            Some(is_read) => *is_read,
            None => is_silent(),
        });
        is_there.then_some(sound)
    }

    /// How the reading is shifted, given what is known to be at some sectors.
    fn line_up<'a>(&self, known: impl IntoIterator<Item = (i64, &'a Sector)>) -> Option<i64> {
        let mut known = known.into_iter().filter(|(_, sound)| !is_even(sound));
        let mut known = known.by_ref().take(TRIES);
        known.find_map(|(sector, sound)| self.find(sector, sound, 0))
    }

    /// How the reading has to be shifted to have this sound at this sector. Of several ways, that is
    /// the one closest to `shift`.
    fn find(&self, sector: i64, sound: &Sector, shift: i64) -> Option<i64> {
        let mut shifts = (0..=REACH).flat_map(|by| [shift + by, shift - by]);
        shifts.find(|shift| self.at(sector, *shift) == Some(sound))
    }
}

/// Several readings of a part as one.
#[derive(Debug, Default)]
pub(super) struct Merged {
    pub(super) sound: Vec<Frame>,
    /// The sectors that do not have enough readings that agree.
    pub(super) doubtful: Vec<u32>,
    /// The sectors that no reading has. They are silent.
    pub(super) lost: Vec<u32>,
}

/// Whether sound is the same all the time, as silence is. That can be anywhere.
fn is_even(sound: &Sector) -> bool {
    sound.iter().all(|frame| *frame == sound[0])
}

/// Return the sound of a part with so many sectors that follows the sound `before`, for which `enough`
/// readings have to agree.
///
/// A reading can be shifted against another one, and also change that in the middle, where the drive
/// has lost its place. So each sector is looked for in the readings that do not have it where it
/// should be. Where all of them went on in another place, only one tells what follows, so that is
/// doubtful even if they have the same sound from there on.
pub(super) fn merge(before: &[Frame], takes: &[Take], sectors: u32, enough: usize) -> Merged {
    let mut shifts = start(before, takes, sectors);
    let mut merged = Merged::default();
    merged.sound.reserve_exact((sectors * FRAMES) as usize);
    // Where no readings agree, the one that did last goes on.
    let mut leader = 0;
    for sector in 0..sectors {
        let place = i64::from(sector);
        let found = takes.iter().zip(&shifts);
        let found: Vec<_> = found.map(|(take, shift)| take.at(place, *shift)).collect();
        let agree = |one: &Option<_>| {
            one.is_some() && found.iter().filter(|other| *other == one).count() >= enough
        };
        let agreed = found.iter().position(agree);
        if let Some(agreed) = agreed {
            leader = agreed;
        } else if found[leader].is_none() {
            leader = found.iter().position(Option::is_some).unwrap_or(leader);
        }
        let Some(sound) = found[leader] else {
            merged.lost.push(sector);
            merged.sound.extend([Frame::default(); FRAMES as usize]);
            continue;
        };
        if agreed.is_none() {
            merged.doubtful.push(sector);
        }
        merged.sound.extend(sound);
        if is_even(sound) {
            continue;
        }
        let others = found.iter().map(|other| *other != Some(sound));
        for ((take, shift), is_other) in takes.iter().zip(&mut shifts).zip(others) {
            if is_other {
                *shift = take.find(place, sound, *shift).unwrap_or(*shift);
            }
        }
    }
    merged
}

/// How each reading is shifted at the start of the part: against the sound before it, and otherwise
/// against the first reading.
fn start(before: &[Frame], takes: &[Take], sectors: u32) -> Vec<i64> {
    let before = before.as_chunks().0.iter().rev();
    let before = (1..).zip(before).map(|(back, sound)| (-back, sound));
    let first = takes[0].line_up(before.clone()).unwrap_or(0);
    let known =
        (0..i64::from(sectors)).filter_map(|sector| Some((sector, takes[0].at(sector, first)?)));
    let line_up = |take: &Take| {
        take.line_up(before.clone())
            .or_else(|| take.line_up(known.clone()))
    };
    let others = takes[1..].iter().map(|take| line_up(take).unwrap_or(0));
    [first].into_iter().chain(others).collect()
}
