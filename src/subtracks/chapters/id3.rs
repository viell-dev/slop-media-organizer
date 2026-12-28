//! ID3 chapter and table of contents frames. The caller supplies the bodies of CHAP and CTOC,
//! without their frame headers, and tells us whether the tag is ID3v2.4 or ID3v2.3.

mod text;

use std::{borrow::Cow, collections::BTreeMap};

use super::{Field, Fields, Position, Song, Songs};

pub(super) fn has_place(field: Field) -> bool {
    field == Field::TrackTotal || text::IDS.iter().any(|&(_, tag)| tag == field)
}

/// A chapter can end before the next song starts.
#[derive(Debug, Eq, PartialEq)]
pub struct Chapters {
    /// The songs in playback order.
    pub songs: Songs,
    /// The end of each song in that same order, as given by CHAP.
    pub ends: Vec<Position>,
    pub(crate) replaceable: bool,
}

struct Chapter<'a> {
    index: usize,
    plain: bool,
    start: Position,
    end: Position,
    text: text::Frames<'a>,
}

/// Element IDs are terminated Latin-1. Compare their bytes, including case.
fn element(data: &[u8]) -> Option<(&[u8], &[u8])> {
    let len = data.iter().position(|&b| b == 0)?;
    (len != 0).then_some((&data[..len], &data[len + 1..]))
}

fn chapter(body: &[u8], index: usize, v4: bool) -> Option<(&[u8], Chapter<'_>)> {
    let (id, rest) = element(body)?;
    let (&start, rest) = rest.split_first_chunk()?;
    let (&end, rest) = rest.split_first_chunk()?;
    let start = Position::millis(u32::from_be_bytes(start).into());
    let end = Position::millis(u32::from_be_bytes(end).into());
    if end <= start {
        return None;
    }
    // The two byte offsets after the times also belong to the unchanged part.
    let children = rest.get(8..)?;
    let text = text::Frames::read(body, children, v4)?;
    Some((
        id,
        Chapter {
            index,
            plain: text.plain(body.len() - children.len()),
            start,
            end,
            text,
        },
    ))
}

/// Use a single flat table. A chapter outside it can be a timed picture.
/// Without an explicit order, use the start times regardless of frame order.
fn ordered<'a, 'b>(
    frames: impl Iterator<Item = &'a [u8]>,
    mut tables: impl Iterator<Item = &'b [u8]>,
    v4: bool,
) -> Option<(Vec<Chapter<'a>>, bool)> {
    let mut chapters = BTreeMap::new();
    for (index, body) in frames.enumerate() {
        let (id, chapter) = chapter(body, index, v4)?;
        if chapters.insert(id, chapter).is_some() {
            return None;
        }
    }

    let (mut songs, in_order, plain) = if let Some(table) = tables.next() {
        let (id, rest) = element(table)?;
        let (&[flags, count], mut rest) = rest.split_first_chunk()?;
        // Top level, with or without the ordered bit. Leave nested tables alone.
        if tables.next().is_some() || chapters.contains_key(id) || !matches!(flags, 2 | 3) {
            return None;
        }
        let mut songs = Vec::new();
        for _ in 0..count {
            let (child, next) = element(rest)?;
            songs.push(chapters.remove(child)?);
            rest = next;
        }
        text::Frames::read(table, rest, v4)?;
        (
            songs,
            flags == 3,
            chapters.is_empty() && rest.iter().all(|&b| b == 0),
        )
    } else {
        (chapters.into_values().collect(), false, true)
    };
    if !in_order {
        songs.sort_unstable_by_key(|c| c.start);
    }
    let replaceable = plain && songs.iter().all(|song| song.plain);
    (songs.len() >= 2 && songs.windows(2).all(|pair| pair[0].start < pair[1].start))
        .then_some((songs, replaceable))
}

/// Read the songs and their explicit ends. Pass an empty iterator for a missing table.
pub fn read<'a, 'b>(
    frames: impl Iterator<Item = &'a [u8]>,
    tables: impl Iterator<Item = &'b [u8]>,
    v4: bool,
) -> Option<Chapters> {
    let (chapters, replaceable) = ordered(frames, tables, v4)?;
    let (songs, ends) = chapters
        .into_iter()
        .map(|c| {
            (
                Song {
                    start: c.start,
                    values: c.text.values,
                },
                c.end,
            )
        })
        .unzip();
    Some(Chapters {
        songs: Songs {
            shared: Fields::new(),
            songs,
        },
        ends,
        replaceable,
    })
}

/// Edit by song number, returning CHAP bodies in their original frame order. Keep CTOC as it was.
pub fn edit<'a, 'b>(
    frames: impl Iterator<Item = &'a [u8]>,
    tables: impl Iterator<Item = &'b [u8]>,
    v4: bool,
    edits: &BTreeMap<u32, Fields>,
) -> Option<Vec<Vec<u8>>> {
    let bodies: Vec<_> = frames.collect();
    let (songs, _) = ordered(bodies.iter().copied(), tables, v4)?;
    // A body can include a large picture. Copy each one only once.
    let mut result: Vec<_> = bodies.into_iter().map(Cow::Borrowed).collect();
    for (number, chapter) in (1..).zip(songs) {
        if let Some(fields) = edits.get(&number) {
            result[chapter.index] = Cow::Owned(chapter.text.edit(fields, v4)?);
        }
    }
    Some(result.into_iter().map(Cow::into_owned).collect())
}

/// One flat ordered table and its chapter frames, without frame headers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Created {
    pub frames: Vec<Vec<u8>>,
    pub table: Vec<u8>,
}

impl Created {
    pub(crate) fn read(&self, v4: bool) -> Option<Chapters> {
        read(
            self.frames.iter().map(Vec::as_slice),
            std::iter::once(self.table.as_slice()),
            v4,
        )
    }
}

/// Use the next start as the end when the user sets the borders of a new list.
pub(crate) fn create(songs: &[Song], length: std::time::Duration, v4: bool) -> Option<Created> {
    let count = u8::try_from(songs.len()).ok()?;
    let mut table = b"toc\0\x03".to_vec();
    table.push(count);
    let mut frames = Vec::new();
    let mut end = super::millis(songs.first()?.start.time());
    for (index, song) in songs.iter().enumerate() {
        let start = end;
        let next = songs
            .get(index + 1)
            .map_or(length, |next| next.start.time());
        end = super::millis(next);
        if start >= end {
            return None;
        }
        let mut body = format!("ch{}\0", index + 1).into_bytes();
        table.extend(&body);
        body.extend(u32::try_from(start).ok()?.to_be_bytes());
        body.extend(u32::try_from(end).ok()?.to_be_bytes());
        body.extend([255; 8]);
        frames.push(text::Frames::read(&body, &[], v4)?.edit(&song.values, v4)?);
    }
    Some(Created { frames, table })
}

#[cfg(test)]
mod tests;
