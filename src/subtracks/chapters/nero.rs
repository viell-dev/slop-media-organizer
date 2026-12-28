//! Nero chapters, the body of the chpl atom in moov.udta. Times count in 100 ns.
//! A separate `QuickTime` chapter track, if any, belongs to the container.

use std::collections::BTreeMap;

use super::{Fields, Position, Songs, title, titled};

struct Chapter<'a> {
    time: &'a [u8; 8],
    title: &'a str,
}

impl Chapter<'_> {
    fn start(&self) -> Position {
        Position {
            units: u64::from_be_bytes(*self.time),
            per_second: 10_000_000,
        }
    }
}

fn chapters(atom: &[u8]) -> Option<(&[u8], Vec<Chapter<'_>>)> {
    // Version 1 has four extra bytes before the one-byte count.
    let header = match atom.first()? {
        0 => 5,
        1 => 9,
        _ => return None,
    };
    let (prefix, mut rest) = atom.split_at_checked(header)?;
    let count = usize::from(*prefix.last()?);
    if count < 2 || count > rest.len() / 9 {
        return None;
    }
    let mut chapters = Vec::with_capacity(count);
    let mut previous = None;
    for _ in 0..count {
        let (time, data) = rest.split_first_chunk()?;
        let (&len, data) = data.split_first()?;
        let (text, next) = data.split_at_checked(usize::from(len))?;
        let title = str::from_utf8(text).ok()?;
        let chapter = Chapter { time, title };
        let start = chapter.start();
        if previous.is_some_and(|earlier| earlier >= start) {
            return None;
        }
        previous = Some(start);
        chapters.push(chapter);
        rest = next;
    }
    rest.is_empty().then_some((prefix, chapters))
}

/// Read the body without the size and name of the atom.
#[must_use]
pub fn read(atom: &[u8]) -> Option<Songs> {
    let (_, chapters) = chapters(atom)?;
    let songs = chapters
        .iter()
        .map(|c| titled(c.start(), c.title))
        .collect();
    Some(Songs {
        shared: Fields::new(),
        songs,
    })
}

/// Replace titles in a readable chapter list. A title has at most 255 bytes of UTF-8.
#[must_use]
pub fn edit(atom: &[u8], edits: &BTreeMap<u32, Fields>) -> Option<Vec<u8>> {
    let (prefix, chapters) = chapters(atom)?;
    let mut result = prefix.to_vec();
    for (number, chapter) in (1..).zip(chapters) {
        let new = title(edits, number);
        let text = new.as_deref().unwrap_or(chapter.title);
        let len = text.floor_char_boundary(usize::from(u8::MAX));
        result.extend(chapter.time);
        result.push(u8::try_from(len).ok()?);
        result.extend_from_slice(&text.as_bytes()[..len]);
    }
    Some(result)
}

/// Version 1, with chapter starts in units of 100 ns.
pub(crate) fn create(songs: &[super::Song]) -> Option<Vec<u8>> {
    let mut data = vec![1, 0, 0, 0, 0, 0, 0, 0];
    data.push(u8::try_from(songs.len()).ok()?);
    for song in songs {
        let ticks = (song.start.time().as_nanos() + 50) / 100;
        data.extend(u64::try_from(ticks).ok()?.to_be_bytes());
        let title = super::name(song);
        let len = title.floor_char_boundary(usize::from(u8::MAX));
        data.push(u8::try_from(len).ok()?);
        data.extend(&title.as_bytes()[..len]);
    }
    Some(data)
}

#[cfg(test)]
mod tests {
    use super::{super::edits, *};
    use crate::tags::Field;

    fn list(version: u8, second: u64) -> Vec<u8> {
        let mut bytes = vec![version, 0, 0, 0];
        if version == 1 {
            bytes.extend([1, 2, 3, 4]);
        }
        bytes.push(2);
        bytes.extend(1_u64.to_be_bytes());
        bytes.extend(b"\x03One");
        bytes.extend(second.to_be_bytes());
        bytes.extend(b"\x03Two");
        bytes
    }

    #[test]
    fn changes_only_a_title_in_both_versions_and_keeps_fractions_of_milliseconds() {
        for version in [0, 1] {
            let before = list(version, 1_234_567);
            let songs = read(&before).unwrap().songs;
            assert_eq!(songs[0].start.time().as_nanos(), 100);
            assert_eq!(songs[1].start.time().as_nanos(), 123_456_700);
            assert_eq!(songs[1].values[&Field::Title], ["Two"]);
            assert_eq!(
                edit(&before, &edits(1, Field::Artist, "Kim")).unwrap(),
                before
            );
            let after = edit(&before, &edits(2, Field::Title, "")).unwrap();
            assert_eq!(after, [&before[..before.len() - 4], b"\0"].concat());
            assert!(read(&after).unwrap().songs[1].values.is_empty());
            let text = "ø".repeat(126) + "曲!";
            let after = edit(&before, &edits(1, Field::Title, &text)).unwrap();
            assert_eq!(
                read(&after).unwrap().songs[0].values[&Field::Title],
                [&text[..255]]
            );
            assert!(after.ends_with(&before[before.len() - 12..]));
            let after = edit(&before, &edits(2, Field::Title, &"ø".repeat(128))).unwrap();
            assert_eq!(
                read(&after).unwrap().songs[1].values[&Field::Title],
                ["ø".repeat(127)]
            );
        }
    }

    #[test]
    fn reads_the_two_chapters_written_by_ffmpeg() {
        let file = include_bytes!("../../tags/tests/chapters.m4b");
        let at = file.windows(4).position(|w| w == b"chpl").unwrap();
        let size = u32::from_be_bytes(file[at - 4..at].try_into().unwrap()) as usize;
        let atom = &file[at + 4..at - 4 + size];
        let songs = read(atom).unwrap().songs;
        assert_eq!(songs[0].values[&Field::Title], ["One"]);
        assert_eq!(songs[1].values[&Field::Title], ["Two"]);
        assert_eq!(songs[1].start, Position::millis(1000));
        assert_eq!(edit(atom, &BTreeMap::new()).unwrap(), atom);
    }

    #[test]
    fn checks_the_count_lengths_times_and_utf8() {
        let good = list(1, 2);
        for len in 0..good.len() {
            assert!(read(&good[..len]).is_none());
            assert!(edit(&good[..len], &BTreeMap::new()).is_none());
        }
        for (index, bad) in [(0, 2), (8, 255), (8, 1), (17, 255), (18, 0xff)] {
            let mut bytes = good.clone();
            bytes[index] = bad;
            assert!(read(&bytes).is_none());
        }
        let mut single = good[..21].to_vec();
        single[8] = 1;
        assert!(read(&single).is_none());
        assert!(read(&list(1, 1)).is_none());
        assert!(read(&list(0, 0)).is_none());
    }
}
