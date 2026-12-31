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

/// What a reading has of a sector.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum State {
    /// The drive was not asked for it, as it is outside the disc.
    #[default]
    Outside,
    /// It was left out, as others have what is there.
    Skipped,
    /// The drive could not read it.
    Lost,
    Read,
    /// It has its sound, with marks from the drive where that is not right.
    Marked,
}

/// One reading of a part. Its sectors are counted from the start of the part, so those of the margin
/// before it are negative.
///
/// Both vectors start with zeros, for which systems only use memory once something is written there.
pub(super) struct Take {
    sound: Vec<Frame>,
    marks: Vec<bool>,
    states: Vec<State>,
}

/// What a reading has for a sector.
#[derive(Clone, Copy)]
struct Piece<'a> {
    sound: &'a Sector,
    /// Whether the drive has marked each frame as wrong, unless it has marked none.
    marks: Option<&'a [bool; FRAMES as usize]>,
}

impl Piece<'_> {
    fn is_good(&self, frame: usize) -> bool {
        self.marks.is_none_or(|marks| !marks[frame])
    }

    /// How many frames both have without a mark, unless one of these is different.
    fn common(&self, other: &Self) -> Option<usize> {
        let mut good =
            (0..self.sound.len()).filter(|frame| self.is_good(*frame) && other.is_good(*frame));
        good.try_fold(0, |common, frame| {
            (self.sound[frame] == other.sound[frame]).then_some(common + 1)
        })
    }

    /// Whether both can be the same sound. What they have in common has to be half of it at least, as a
    /// few frames would say little.
    fn fits(&self, other: &Self) -> bool {
        self.common(other)
            .is_some_and(|common| common >= self.sound.len() / 2)
    }
}

impl<'a> From<&'a Sector> for Piece<'a> {
    fn from(sound: &'a Sector) -> Self {
        Self { sound, marks: None }
    }
}

impl Take {
    /// One that is silent so far, for a part with so many sectors.
    pub(super) fn new(sectors: u32) -> Self {
        let sectors = sectors + 2 * MARGIN;
        Self {
            sound: vec![Frame::default(); (sectors * FRAMES) as usize],
            marks: vec![false; (sectors * FRAMES) as usize],
            states: vec![State::default(); sectors as usize],
        }
    }

    /// Where a sector is, if it is one of the reading.
    fn index(&self, sector: i64) -> Option<usize> {
        let index = usize::try_from(sector + i64::from(MARGIN)).ok()?;
        (index < self.states.len()).then_some(index)
    }

    /// Set the sound of a sector and which frames of it are marked, if it is one of the reading, or
    /// note that it could not be read.
    pub(super) fn put(&mut self, sector: i64, read: Option<(&[Frame], &[bool])>) {
        const LENGTH: usize = FRAMES as usize;
        let Some(index) = self.index(sector) else {
            return;
        };
        let Some((sound, marks)) = read else {
            self.states[index] = State::Lost;
            return;
        };
        self.sound[index * LENGTH..][..LENGTH].copy_from_slice(sound);
        self.states[index] = if marks.contains(&true) {
            self.marks[index * LENGTH..][..LENGTH].copy_from_slice(marks);
            State::Marked
        } else {
            State::Read
        };
    }

    /// Note that a sector was read, but that its sound is not needed.
    pub(super) fn skip(&mut self, sector: i64) {
        if let Some(index) = self.index(sector) {
            self.states[index] = State::Skipped;
        }
    }

    /// Whether the reading has this for a sector.
    fn is(&self, sector: i64, state: State) -> bool {
        self.index(sector)
            .is_some_and(|index| self.states[index] == state)
    }

    /// Whether the drive could not read this sector.
    pub(super) fn is_lost(&self, sector: i64) -> bool {
        self.is(sector, State::Lost)
    }

    /// Whether the drive has marked anything.
    pub(super) fn has_marks(&self) -> bool {
        self.states.contains(&State::Marked)
    }

    /// Whether the disc starts or ends with silence, given a sector outside it.
    fn is_silent_beside(&self, outside: usize) -> bool {
        let is_inside = |state: &State| *state != State::Outside;
        let after = self.states[outside..].iter().position(is_inside);
        let before = || self.states[..outside].iter().rposition(is_inside);
        let next = after.map(|after| outside + after).or_else(before);
        next.is_some_and(|next| {
            let sound = self.sound.as_chunks().0[next];
            matches!(self.states[next], State::Read | State::Marked) && is_silent(&sound)
        })
    }

    /// The sound that belongs to a sector if the reading is shifted by so many frames. A shifted one
    /// lacks a bit of the start or the end of the disc, which only counts as silent next to silence.
    fn at(&self, sector: i64, shift: i64) -> Option<Piece<'_>> {
        const LENGTH: usize = FRAMES as usize;
        let start = (sector + i64::from(MARGIN)) * i64::from(FRAMES) + shift;
        let start = usize::try_from(start).ok()?;
        let sound = self.sound.get(start..)?.first_chunk()?;
        let mut indexes = start / LENGTH..(start + LENGTH).div_ceil(LENGTH);
        let states = &self.states[indexes.clone()];
        let is_there = indexes.all(|index| match self.states[index] {
            State::Read | State::Marked => true,
            State::Outside => is_silent(sound) && self.is_silent_beside(index),
            State::Skipped | State::Lost => false,
        });
        if !is_there {
            return None;
        }
        let marks = states
            .contains(&State::Marked)
            .then(|| &self.marks[start..]);
        let marks = marks.and_then(<[bool]>::first_chunk);
        let marks = marks.filter(|marks| marks.contains(&true));
        Some(Piece { sound, marks })
    }

    /// How the reading is shifted, given what is known to be at some sectors.
    fn line_up<'a>(&self, known: impl IntoIterator<Item = (i64, &'a Sector)>) -> Option<i64> {
        let mut known = known.into_iter().filter(|(_, sound)| !is_even(sound));
        let mut known = known.by_ref().take(TRIES);
        known.find_map(|(sector, sound)| self.find(sector, &Piece::from(sound), 0))
    }

    /// How the reading has to be shifted to have this sound at this sector. Of several ways, that is
    /// the one closest to `shift`.
    fn find(&self, sector: i64, sound: &Piece<'_>, shift: i64) -> Option<i64> {
        let mut shifts = (0..=REACH).flat_map(|by| [shift + by, shift - by]);
        shifts.find(|shift| {
            self.at(sector, *shift)
                .is_some_and(|piece| piece.fits(sound))
        })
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
    /// Whether the part does not go on from the sound before it, so one of them is not in its place.
    pub(super) is_apart: bool,
}

fn is_silent(sound: &Sector) -> bool {
    sound.as_flattened().iter().all(|byte| *byte == 0)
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
///
/// What the drive has marked as wrong does not count. A sector where it has marked something is put
/// together from the rest, for which `enough` readings have to agree on each frame. That is not done
/// without marks, as a drive makes up the same wrong sound too often. If one is enough, it must not differ
/// from the one before in anything that both have without a mark, or it could be of another place.
pub(super) fn merge(before: &[Frame], takes: &[Take], sectors: u32, enough: usize) -> Merged {
    let mut shifts = start(before, takes, sectors);
    let mut merged = Merged::default();
    merged.sound.reserve_exact((sectors * FRAMES) as usize);
    // Where no readings agree, the one that did last goes on.
    let mut leader = 0;
    for sector in 0..sectors {
        let place = i64::from(sector);
        // If two have to agree, the one that leads is outvoted where it goes on in another place.
        let lead = takes[leader].at(place, shifts[leader]);
        let lead = lead.filter(|_| enough == 1);
        if let Some(lead) = lead.filter(|lead| !is_even(lead.sound)) {
            for (take, shift) in takes.iter().zip(&mut shifts) {
                let piece = take.at(place, *shift);
                if piece.is_some_and(|piece| piece.common(&lead).is_none()) {
                    *shift = take.find(place, &lead, *shift).unwrap_or(*shift);
                }
            }
        }
        let found = takes.iter().zip(&shifts);
        let found = found.map(|(take, shift)| take.at(place, *shift));
        let is_same = |piece: &Piece<'_>| lead.is_none_or(|lead| piece.common(&lead).is_some());
        let found = found.map(|piece| piece.filter(is_same));
        let found: Vec<_> = found.collect();
        let whole = || found.iter().flatten().filter(|one| one.marks.is_none());
        let agree = |one: &Option<Piece<'_>>| {
            one.is_some_and(|one| {
                let same = whole().filter(|other| other.sound == one.sound);
                one.marks.is_none() && same.count() >= enough
            })
        };
        let agreed = found.iter().position(agree);
        if let Some(agreed) = agreed {
            leader = agreed;
        } else if found[leader].is_none() {
            leader = found.iter().position(Option::is_some).unwrap_or(leader);
        }
        let Some(piece) = found[leader] else {
            merged.lost.push(sector);
            merged.sound.extend([Frame::default(); FRAMES as usize]);
            continue;
        };
        let mut sound = *piece.sound;
        let has_marks = found.iter().flatten().any(|piece| piece.marks.is_some());
        if agreed.is_none() && !(has_marks && join(&found, &mut sound, enough)) {
            merged.doubtful.push(sector);
        }
        merged.sound.extend(sound);
        if is_even(&sound) {
            continue;
        }
        let others = found
            .iter()
            .map(|other| other.is_none_or(|other| !other.fits(&Piece::from(&sound))));
        for ((take, shift), is_other) in takes.iter().zip(&mut shifts).zip(others) {
            if is_other && !take.is(place, State::Skipped) {
                let sound = Piece::from(&sound);
                *shift = take.find(place, &sound, *shift).unwrap_or(*shift);
            }
        }
    }
    merged.is_apart = !follows(before, takes, &merged);
    merged
}

/// Take each frame of a sector from the readings that have it without a mark, as most of them have it.
/// Return whether `enough` agree on each. A frame that all have with a mark stays as it is.
fn join(found: &[Option<Piece<'_>>], sound: &mut Sector, enough: usize) -> bool {
    let mut is_settled = true;
    for (index, frame) in sound.iter_mut().enumerate() {
        let good = found.iter().flatten().filter(|piece| piece.is_good(index));
        let good = good.map(|piece| piece.sound[index]);
        let votes = |one: &Frame| good.clone().filter(|other| other == one).count();
        let best = good.clone().max_by_key(votes);
        is_settled &= best.is_some_and(|best| votes(&best) >= enough);
        *frame = best.unwrap_or(*frame);
    }
    is_settled
}

/// How each reading is shifted at the start of the part: against the sound before it, and otherwise
/// against the first reading.
fn start(before: &[Frame], takes: &[Take], sectors: u32) -> Vec<i64> {
    let before = backwards(before);
    let first = takes[0].line_up(before.clone()).unwrap_or(0);
    let known = (0..i64::from(sectors))
        .filter_map(|sector| Some((sector, takes[0].at(sector, first)?.sound)));
    let line_up = |take: &Take| {
        take.line_up(before.clone())
            .or_else(|| take.line_up(known.clone()))
    };
    let others = takes[1..].iter().map(|take| line_up(take).unwrap_or(0));
    [first].into_iter().chain(others).collect()
}

/// Whether one of these readings goes from the sound before the part on to the first sound that was taken
/// for it, as far as that is certain. At a deep scratch, a drive can go on in another turn of the disc
/// without a word, which is further away than a reading is lined up. Silence does not tell.
fn follows(before: &[Frame], takes: &[Take], merged: &Merged) -> bool {
    let before = backwards(before);
    let sound = (0..).zip(merged.sound.as_chunks().0);
    let mut certain = sound.filter(|(sector, _)| !merged.doubtful.contains(sector));
    let first = certain.find(|(_, sound)| !is_even(sound));
    let first = first.map(|(sector, sound)| (i64::from(sector), sound));
    before.clone().all(|(_, sound)| is_even(sound))
        || takes.iter().any(|take| {
            take.line_up(before.clone()).is_some()
                && first.is_none_or(|first| take.line_up([first]).is_some())
        })
}

/// The sectors of the sound before a part, starting with the last one.
fn backwards(before: &[Frame]) -> impl Iterator<Item = (i64, &Sector)> + Clone {
    (1..)
        .zip(before.as_chunks().0.iter().rev())
        .map(|(back, sound)| (-back, sound))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LENGTH: usize = FRAMES as usize;

    /// Sound that is different everywhere.
    fn frame(index: i64) -> Frame {
        (index * 7 + 1_000_000).to_le_bytes()[..4]
            .try_into()
            .unwrap()
    }

    /// A reading of a disc with 6 sectors that is shifted by as many frames as `shift` says for each.
    /// The part is all of the disc. `None` stands for a sector that cannot be read.
    fn take(shift: impl Fn(i64) -> Option<i64>, marks: &[usize]) -> Take {
        let mut take = Take::new(6);
        for sector in 0..6 {
            let first = sector * i64::from(FRAMES);
            let sound = shift(sector).map(|shift| {
                let sound = (0..i64::from(FRAMES)).map(|index| frame(first + index - shift));
                sound.collect::<Vec<_>>()
            });
            let first = usize::try_from(first).unwrap();
            let marks: Vec<_> = (0..LENGTH)
                .map(|index| marks.contains(&(first + index)))
                .collect();
            take.put(sector, sound.as_deref().map(|sound| (sound, &*marks)));
        }
        take
    }

    fn right() -> Vec<Frame> {
        (0..6 * i64::from(FRAMES)).map(frame).collect()
    }

    /// Return the sectors of these readings that are doubtful, and those that differ from the disc.
    fn wrong(takes: &[Take], enough: usize) -> (Vec<u32>, Vec<usize>) {
        let merged = merge(&[], takes, 6, enough);
        let right = right();
        let sectors = merged.sound.chunks(LENGTH).zip(right.chunks(LENGTH));
        let wrong = sectors.enumerate().filter(|(_, (one, other))| one != other);
        (merged.doubtful, wrong.map(|(sector, _)| sector).collect())
    }

    #[test]
    fn a_reading_that_goes_on_beside_the_place_is_moved_back() {
        // The drive cannot read a sector, and starts 6 frames late after it when it tries again.
        let lost = |sector, shift| (sector != 2).then_some(shift);
        let first = || take(|sector| lost(sector, 0), &[3 * LENGTH + 5]);
        let late = take(|sector| lost(sector, if sector > 2 { 6 } else { 0 }), &[]);
        assert_eq!(wrong(&[first(), late], 1), (vec![], vec![2]));

        // If it cannot be moved, it does not count.
        let other = |sector| lost(sector, if sector > 2 { 9000 } else { 0 });
        let (doubtful, wrong) = wrong(&[first(), take(other, &[])], 1);
        assert_eq!((doubtful, wrong), (vec![3], vec![2]));
    }

    /// Most of the readings can be of another turn of the disc than the sound before, or only the first.
    #[test]
    fn the_sound_that_is_taken_has_to_follow() {
        let sector = |sector: i64| {
            let first = sector * i64::from(FRAMES);
            let sound = (first..first + i64::from(FRAMES)).map(frame);
            sound.collect::<Vec<_>>()
        };
        let before = [sector(-2), sector(-1)].concat();
        // They can also find back to the right place.
        let take = |turn: i64, until: i64| {
            let mut take = Take::new(6);
            let margin = i64::from(MARGIN);
            for place in -margin..6 + margin {
                let turn = if place < until { turn } else { 0 };
                let sound = sector(place + 18 * turn);
                take.put(place, Some((&sound, &[false; LENGTH])));
            }
            take
        };
        for (turns, until, is_apart) in [
            (&[0, 0][..], 20, false),
            (&[1, 1], 20, true),
            (&[1, 0, 1], 20, true),
            (&[1, 0, 1], 3, true),
            (&[1, -1, 0, 0], 20, false),
        ] {
            let takes: Vec<_> = turns.iter().map(|turn| take(*turn, until)).collect();
            let merged = merge(&before, &takes, 6, 2);
            assert_eq!(merged.is_apart, is_apart, "{turns:?} until {until}");
        }
    }

    #[test]
    fn what_is_beyond_the_disc_is_not_silence() {
        let first = || take(|_| Some(0), &[5 * LENGTH + 5]);
        // A sector early, so the last one of the disc is missing.
        let early = || take(|_| Some(i64::from(FRAMES)), &[]);
        assert_eq!(wrong(&[first(), early()], 1).0, [5]);
        assert_eq!(wrong(&[first(), early(), early()], 2).0, [5]);
    }
}
