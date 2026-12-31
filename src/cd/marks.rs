//! What a drive says about the sound that it could not correct.
//!
//! A CD has more on it than its sound, from which a drive corrects most errors. Where that is not
//! enough, it makes up sound that fits, and most drives can tell which bytes that are. The commands
//! for drives call this C2 error pointers.

use std::{io, sync::OnceLock};

use super::{FRAMES, Frame};

/// How many bytes a sector has for its marks: a bit for each byte of its sound.
pub(super) const MARKS: usize = SOUND / 8;

/// How many bytes of sound a sector has.
pub(super) const SOUND: usize = size_of::<[Frame; FRAMES as usize]>();

/// What drives can do is in features with numbers. This one is for reading a CD.
pub(super) const READING: u16 = 0x1e;

/// The bit in that feature that is set for a drive with marks.
const HAS_MARKS: u8 = 2;

/// Whether a drive has marks, given its answer to the question for the feature [`READING`]. That
/// starts with 8 bytes about the whole answer, and 4 about the feature.
pub(super) fn has_marks(answer: &[u8]) -> bool {
    answer.get(8..10) == Some(&READING.to_be_bytes())
        && answer.get(12).is_some_and(|bits| bits & HAS_MARKS != 0)
}

/// Whether a drive gives marks, once that is known.
///
/// Some say that they have them, and then refuse. Their error for that can be the same as at a scratch,
/// so only a place that they can read without marks tells.
#[derive(Debug, Default)]
pub(super) struct Given(OnceLock<bool>);

impl Given {
    /// Call `read` with whether to read with marks, and once more without them if the drive refuses.
    /// `says` is whether it says that it has them.
    pub(super) fn read(
        &self,
        says: impl FnOnce() -> bool,
        mut read: impl FnMut(bool) -> io::Result<()>,
    ) -> io::Result<()> {
        let known = self.0.get().copied();
        if known.unwrap_or_else(says) {
            let outcome = read(true);
            if known.is_some() || outcome.is_ok() {
                self.0.get_or_init(|| true);
                return outcome;
            }
        }
        read(false)?;
        self.0.get_or_init(|| false);
        Ok(())
    }
}

/// Take sectors apart that have their sound and then their marks. These can have two more bytes, one with
/// all their bits and one without any. The standard has them before the marks, but some drives give them
/// after these. If it is not clear which is which, what is marked in either way counts.
pub(super) fn split(sectors: &[u8], sound: &mut [Frame], marks: &mut [bool]) {
    const LENGTH: usize = FRAMES as usize;
    let size = sectors.len() * LENGTH / sound.len();
    let into = sound.chunks_mut(LENGTH).zip(marks.chunks_mut(LENGTH));
    for (sector, (sound, marks)) in sectors.chunks(size).zip(into) {
        let (bytes, rest) = sector.split_at(SOUND);
        sound.as_flattened_mut().copy_from_slice(bytes);
        let more = rest.len() - MARKS;
        let is_sum =
            |two: &[u8], marks: &[u8]| two == [marks.iter().fold(0, |all, one| all | one), 0];
        let is_before = more > 0 && is_sum(&rest[..more], &rest[more..]);
        let is_after = more > 0 && is_sum(&rest[MARKS..], &rest[..MARKS]);
        let before = &rest[if is_after { 0 } else { more }..][..MARKS];
        let after = &rest[if is_before { more } else { 0 }..][..MARKS];
        // The highest bit is for the first byte, so half a byte is for a frame.
        for ((one, other), marks) in before.iter().zip(after).zip(marks.as_chunks_mut().0) {
            let bits = one | other;
            *marks = [bits >> 4 != 0, bits & 0xf != 0];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drive_says_if_it_has_marks() {
        // A real one, one without, and one that does not read CDs at all.
        let mut answer = *b"\0\0\0\x0c\0\0\0\x08\0\x1e\x09\x04\x03\0\0\0";
        assert!(has_marks(&answer));
        answer[12] = 1;
        assert!(!has_marks(&answer));
        assert!(!has_marks(&answer[..8]));
        assert!(!has_marks(&[]));
        answer[12] = 3;
        answer[9] = 0x1f;
        assert!(!has_marks(&answer));
    }

    #[test]
    fn a_drive_is_read_without_marks_if_it_refuses_them() {
        // Read a place, and return the ways that were tried for it.
        let read = |given: &Given, says, with: bool, without: bool| {
            let mut tried = Vec::new();
            let outcome = given.read(
                || says,
                |marks| {
                    tried.push(marks);
                    let is_read = if marks { with } else { without };
                    is_read.then_some(()).ok_or(io::ErrorKind::Other.into())
                },
            );
            (tried, outcome.is_ok())
        };
        let honest = Given::default();
        // A scratch at the start does not tell yet.
        assert_eq!(
            read(&honest, true, false, false),
            (vec![true, false], false)
        );
        assert_eq!(read(&honest, true, true, true), (vec![true], true));
        assert_eq!(read(&honest, true, false, true), (vec![true], false));

        let refusing = Given::default();
        assert_eq!(
            read(&refusing, true, false, true),
            (vec![true, false], true)
        );
        assert_eq!(read(&refusing, true, true, true), (vec![false], true));

        assert_eq!(
            read(&Given::default(), false, true, true),
            (vec![false], true)
        );
    }

    /// Linux gives the marks alone, and Windows two more bytes, before the marks or after them.
    #[test]
    fn marks_are_for_frames() {
        // The last byte of the first frame, the first one of the second, and all of the last.
        let mut first = [0; MARKS];
        (first[0], first[MARKS - 1]) = (0b0001_1000, 0b0000_1111);
        let mut second = [0; MARKS];
        second[1] = 0b0100_0000;
        let marked = |before: bool, after: bool, sum: [u8; 2]| {
            let mut sectors = Vec::new();
            for (frame, bits, sum) in [(0, first, sum[0]), (1, second, sum[1])] {
                let mut sound = [0; SOUND];
                sound[frame * 4..][..4].copy_from_slice(&[1, 2, 3, 4]);
                sectors.extend(sound);
                sectors.extend([sum, 0].iter().filter(|_| before));
                sectors.extend(bits);
                sectors.extend([sum, 0].iter().filter(|_| after));
            }
            let mut sound = vec![Frame::default(); 2 * FRAMES as usize];
            let mut marks = vec![true; sound.len()];
            split(&sectors, &mut sound, &mut marks);
            assert_eq!((sound[0], sound[589]), ([1, 2, 3, 4], [1, 2, 3, 4]));
            let marked = (0..marks.len()).filter(|frame| marks[*frame]);
            marked.collect::<Vec<_>>()
        };
        let sum = [0b0001_1111, 0b0100_0000];
        for (before, after) in [(false, false), (true, false), (false, true)] {
            assert_eq!(marked(before, after, sum), [0, 1, 587, 590]);
        }
        // With another first byte, both ways count.
        let marked = marked(true, false, [1, 1]);
        assert!([0, 1, 587, 590].iter().all(|frame| marked.contains(frame)));
    }
}
