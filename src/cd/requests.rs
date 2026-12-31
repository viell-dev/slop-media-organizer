//! Asking for sectors in numbers that the drive answers.
//!
//! An external drive has an adapter for USB, and some adapters fail for certain lengths. One in a case of
//! Verbatim gives no answer whose last packet is more than half full, wherever the sectors are. On USB 3,
//! a packet has up to 1024 bytes. Everything that is read has a length that others answer as well.

use std::{cell::Cell, io};

use super::{FRAMES, Frame};

/// How many bytes a packet has at most.
const PACKET: usize = 1024;

/// Whether every adapter gives answers with so many bytes.
fn suits(bytes: usize) -> bool {
    bytes % PACKET <= PACKET / 2
}

/// The requests to a drive.
#[derive(Debug, Default)]
pub(super) struct Requests {
    /// Whether it has given an answer that does not [suit](suits). If it does not give another one, that is
    /// for a scratch.
    gives_all: Cell<bool>,
}

impl Requests {
    /// Fill `sound` and `marks` with the sectors from `start` on, for each of which the drive answers with
    /// `size` bytes. `read` asks it for some of them.
    pub(super) fn read(
        &self,
        size: usize,
        mut start: u32,
        mut sound: &mut [Frame],
        mut marks: &mut [bool],
        mut read: impl FnMut(u32, &mut [Frame], &mut [bool]) -> io::Result<()>,
    ) -> io::Result<()> {
        while !sound.is_empty() {
            let left = 1..=sound.len() / FRAMES as usize;
            let count = left.rev().find(|count| suits(count * size));
            let frames = count.unwrap_or(1) * FRAMES as usize;
            let (now, later) = sound.split_at_mut(frames);
            let (now_marks, later_marks) = marks.split_at_mut(frames);
            if count.is_some() {
                read(start, now, now_marks)?;
            } else {
                self.read_one(start, now, now_marks, &mut read)?;
            }
            (sound, marks) = (later, later_marks);
            start += u32::try_from(count.unwrap_or(1)).map_err(io::Error::other)?;
        }
        Ok(())
    }

    /// Read a single sector, whose answer does not suit. If the drive does not give it, this asks for the one
    /// after or before it as well.
    fn read_one(
        &self,
        sector: u32,
        sound: &mut [Frame],
        marks: &mut [bool],
        read: &mut impl FnMut(u32, &mut [Frame], &mut [bool]) -> io::Result<()>,
    ) -> io::Result<()> {
        let alone = read(sector, sound, marks);
        if alone.is_ok() {
            self.gives_all.set(true);
        }
        if self.gives_all.get() {
            return alone;
        }
        let mut two = vec![Frame::default(); 2 * sound.len()];
        let mut two_marks = vec![false; two.len()];
        for (first, at) in [(Some(sector), 0), (sector.checked_sub(1), sound.len())] {
            if first.is_some_and(|first| read(first, &mut two, &mut two_marks).is_ok()) {
                sound.copy_from_slice(&two[at..][..sound.len()]);
                marks.copy_from_slice(&two_marks[at..][..marks.len()]);
                return Ok(());
            }
        }
        alone
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use super::*;

    /// How many sectors at once the drive from Verbatim gave on Windows, of 1 to 24. Those of the first size
    /// have only their sound, and the others also their marks.
    const GIVEN: [(usize, &[usize]); 2] = [
        (2352, &[1, 4, 5, 7, 8, 11, 14, 15, 17, 18, 21, 24]),
        (2648, &[2, 4, 7, 9, 11, 12, 14, 16, 19, 21, 23, 24]),
    ];
    const ALL: &[usize] = &[1, 2, 24];
    const DISC: Range<u32> = 0..100;

    /// Read sectors through an adapter that only `gives` so many at once, from a disc where the sectors
    /// `broken` cannot be read. Return whether that went well, and which sectors were asked for: the first
    /// one and how many.
    fn read(
        requests: &Requests,
        (size, gives): (usize, &[usize]),
        wanted: Range<u32>,
        broken: &Range<u32>,
    ) -> (bool, Vec<(u32, usize)>) {
        let frames = wanted.len() * FRAMES as usize;
        let (mut sound, mut marks) = (vec![Frame::default(); frames], vec![false; frames]);
        let mut asked = Vec::new();
        // The sound of a frame is its place, and each sector has a mark on another frame.
        let expected = |place: u32| (place.to_le_bytes(), place % FRAMES == place / FRAMES);
        let ask = |start, sound: &mut [Frame], marks: &mut [bool]| {
            let sectors = start..start + u32::try_from(sound.len()).unwrap() / FRAMES;
            asked.push((start, sectors.len()));
            let is_there = |sector| DISC.contains(&sector) && !broken.contains(&sector);
            if !gives.contains(&sectors.len()) || !sectors.clone().all(is_there) {
                return Err(io::Error::other("no answer"));
            }
            for (place, read) in (start * FRAMES..).zip(sound.iter_mut().zip(marks)) {
                (*read.0, *read.1) = expected(place);
            }
            Ok(())
        };
        let outcome = requests.read(size, wanted.start, &mut sound, &mut marks, ask);
        if outcome.is_ok() {
            for (place, read) in (wanted.start * FRAMES..).zip(sound.into_iter().zip(marks)) {
                assert_eq!(read, expected(place));
            }
        }
        (outcome.is_ok(), asked)
    }

    #[test]
    fn every_number_of_sectors_can_be_read_through_an_adapter_that_does_not_give_all() {
        for adapter in GIVEN {
            for count in 1..=24 {
                for start in [DISC.start, 50, DISC.end - count] {
                    let wanted = start..start + count;
                    let (is_read, _) = read(&Requests::default(), adapter, wanted, &(0..0));
                    assert!(
                        is_read,
                        "{count} sectors of {} bytes from {start}",
                        adapter.0
                    );
                }
            }
        }
    }

    #[test]
    fn what_is_usually_read_at_once_is_one_request() {
        for size in [2352, 2646, 2648] {
            let (_, asked) = read(&Requests::default(), (size, ALL), 20..44, &(0..0));
            assert_eq!(asked, [(20, 24)]);
        }
    }

    #[test]
    fn a_scratch_is_only_asked_for_once_if_the_drive_gives_all() {
        let requests = Requests::default();
        let ask = |sector| read(&requests, (2648, ALL), sector..sector + 1, &(51..52));
        assert_eq!(ask(50), (true, vec![(50, 1)]));
        assert_eq!(ask(51), (false, vec![(51, 1)]));
    }

    #[test]
    fn the_sectors_beside_a_scratch_are_read_through_such_an_adapter() {
        let requests = Requests::default();
        let ask = |sector| read(&requests, GIVEN[1], sector..sector + 1, &(51..52)).0;
        assert_eq!([50, 51, 52].map(ask), [true, false, true]);
    }
}
