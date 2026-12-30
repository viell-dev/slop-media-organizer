//! Put tags into a Matroska file. Its sound and picture stay where they are, as many other parts of
//! the file have their positions. New tags go where the old ones or a filler were, or else to the
//! end, and the list of contents at the start of the file leads to them.

use std::{
    fs::File,
    io::{self, BufReader, Read, Seek, SeekFrom, Write},
    path::Path,
};

use super::{
    super::{Error, Result},
    Matroska,
    ebml::{self, Element, build, content, element, id, parts},
    entry, index,
};
use crate::tr_mark;

/// Every part of a file on the first level.
struct Layout {
    segment: Element,
    webm: bool,
    /// Where the file ends, and the segment with it.
    end: u64,
    elements: Vec<Element>,
    /// Those that players know of before they come to the sound and the picture.
    known: Vec<Element>,
}

/// Bytes that nothing uses any more.
struct Room {
    start: u64,
    /// `None` for the end of the file, which can move.
    end: Option<u64>,
    filled: Vec<u8>,
}

impl Room {
    fn has(&self, place: u64) -> bool {
        self.start <= place && self.end.is_none_or(|end| place < end)
    }

    /// Take an element in, if it fits, and say where it starts. It cannot leave a single byte,
    /// which no filler is short enough for, but the element can take that itself.
    fn take(&mut self, element: &[u8]) -> Option<u64> {
        let start = self.start + self.filled.len() as u64;
        let left = match self.end {
            Some(end) => Some((end - start).checked_sub(element.len() as u64)?),
            None => None,
        };
        if left == Some(1) {
            self.filled.extend(ebml::stretched(element)?);
        } else {
            self.filled.extend(element);
        }
        Some(start)
    }

    /// Put an element in the place of one that was taken in and is as long.
    fn replace(&mut self, start: u64, element: &[u8]) {
        // It was made one byte longer if that was all there was left.
        let long = ebml::stretched(element);
        let long = long.filter(|long| self.end == Some(start + long.len() as u64));
        let element = long.as_deref().unwrap_or(element);
        let place = usize::try_from(start - self.start).unwrap_or_default();
        self.filled[place..place + element.len()].copy_from_slice(element);
    }

    fn write(self, file: &mut File) -> io::Result<()> {
        let filled = self.start + self.filled.len() as u64;
        file.seek(SeekFrom::Start(self.start))?;
        file.write_all(&self.filled)?;
        let Some(end) = self.end else {
            return file.set_len(filled);
        };
        // Nothing is left if there is no room for a filler.
        let void = ebml::void(end - filled).unwrap_or_default();
        file.write_all(&void)?;
        let zeros = end - filled - void.len() as u64;
        io::copy(&mut io::repeat(0).take(zeros), file)?;
        Ok(())
    }
}

const DAMAGED: &str = tr_mark!(
    // Translators: In “The Matroska file cannot take the tags: {reason}”.
    // “It” is the file and “them” are the tags.
    "it is damaged, or not complete"
);

fn refused(reason: &'static str) -> Error {
    Error::MatroskaLayout(reason)
}

/// Walk through the whole file. Unlike for reading, all of it has to be there and make sense.
fn layout(reader: &mut (impl Read + Seek)) -> Result<Layout> {
    let damaged = || refused(DAMAGED);
    let index = index(reader)?;
    let size = reader.seek(SeekFrom::End(0))?;
    let end = index.segment.end.unwrap_or(size);
    if end > size {
        return Err(damaged());
    }
    if end < size {
        return Err(refused(tr_mark!(
            // Translators: In “The Matroska file cannot take the tags: {reason}”.
            // “It” is the file and “them” are the tags.
            "something else follows at its end"
        )));
    }
    let mut elements = Vec::new();
    let mut next = index.segment.content;
    while next < end {
        let mut found = element(reader, next)?;
        if found.end.is_none() && found.id == id::CLUSTER {
            // It ends with the first element that cannot be in it.
            let mut inside = found.content;
            while inside < end {
                let part = element(reader, inside)?;
                if is_first_level(part.id) {
                    break;
                }
                inside = part.end.ok_or_else(damaged)?;
            }
            found.end = Some(inside);
        }
        // That everything ends where the next one starts, and the last one with the file, is the
        // check.
        next = found.end.filter(|own| *own <= end).ok_or_else(damaged)?;
        elements.push(found);
    }
    Ok(Layout {
        segment: index.segment,
        webm: index.webm,
        end,
        elements,
        known: index.elements,
    })
}

fn is_first_level(id: u32) -> bool {
    matches!(
        id,
        id::SEEK_HEAD
            | id::INFO
            | id::TRACKS
            | id::CLUSTER
            | id::CUES
            | id::CHAPTERS
            | id::ATTACHMENTS
            | id::TAGS
    )
}

/// The parts of an element without the ones with these IDs, and whether it had a checksum.
fn without(whole: &[u8], ids: &[u32]) -> io::Result<(Vec<u8>, bool)> {
    let parts = parts(whole)?;
    let sum = parts.iter().any(|part| part.id == id::CRC);
    let kept = parts
        .iter()
        .filter(|part| !ids.contains(&part.id) && part.id != id::CRC);
    let kept: Vec<_> = kept.map(|part| part.whole).collect();
    Ok((kept.concat(), sum))
}

/// An element of the first level, with a checksum if the one before it had one.
pub(super) fn element_with(id: u32, content: &[u8], sum: bool) -> Vec<u8> {
    let sum = if sum {
        ebml::checksum(content)
    } else {
        Vec::new()
    };
    build(id, &[&sum, content].concat())
}

/// The first list of contents of a file, without what is replaced.
struct List {
    entries: Vec<u8>,
    sum: bool,
    /// Each new position takes this many bytes, so that the list is as long before they are known.
    width: usize,
}

impl List {
    fn new(
        reader: &mut (impl Read + Seek),
        layout: &Layout,
        list: Option<&Element>,
        replaced: &[Element],
    ) -> Result<Self> {
        let (entries, sum) = if let Some(list) = list {
            let before = content(reader, list, super::MOST)?;
            other_entries(layout, &before, replaced)?
        } else {
            // A list has to lead to everything on the first level but the sound and the picture.
            let left_out = [id::CLUSTER, id::VOID, id::CRC];
            let others = layout.elements.iter();
            let others = others.filter(|e| !left_out.contains(&e.id) && !replaced.contains(e));
            let entries = others.map(|e| seek(e.id, e.start - layout.segment.content, 0));
            (entries.collect::<Vec<_>>().concat(), false)
        };
        Ok(Self {
            entries,
            sum,
            width: 0,
        })
    }

    /// The whole list, which leads to these places too.
    fn bytes(&self, places: &[(u32, u64)]) -> Vec<u8> {
        let mut list = self.entries.clone();
        for &(id, position) in places {
            list.extend(seek(id, position, self.width));
        }
        element_with(id::SEEK_HEAD, &list, self.sum)
    }
}

/// Another list of contents, without what is replaced. It is replaced as well if nothing is left.
fn shortened(
    reader: &mut (impl Read + Seek),
    layout: &Layout,
    list: &Element,
    replaced: &mut Vec<Element>,
) -> Result<Option<Room>> {
    let before = content(reader, list, super::MOST)?;
    let (entries, sum) = other_entries(layout, &before, replaced)?;
    if entries.is_empty() {
        replaced.push(*list);
        return Ok(None);
    }
    if entries.len() + usize::from(sum) * 6 == before.len() {
        return Ok(None);
    }
    let mut room = Room {
        start: list.start,
        end: list.end,
        filled: Vec::new(),
    };
    room.take(&element_with(id::SEEK_HEAD, &entries, sum))
        .ok_or_else(|| {
            refused(tr_mark!(
                // Translators: In “The Matroska file cannot take the tags: {reason}”.
                // “It” is the file and “them” are the tags.
                "its list of contents cannot be changed"
            ))
        })?;
    Ok(Some(room))
}

/// An entry of a list of contents.
fn seek(id: u32, position: u64, width: usize) -> Vec<u8> {
    let entry = [
        build(id::SEEK_ID, &ebml::number_bytes(id.into(), 4)),
        build(id::SEEK_POSITION, &ebml::number_bytes(position, width)),
    ];
    build(id::SEEK, &entry.concat())
}

/// The entries of a list of contents that lead to something else than what is replaced, and whether
/// it had a checksum.
fn other_entries(
    layout: &Layout,
    list: &[u8],
    replaced: &[Element],
) -> io::Result<(Vec<u8>, bool)> {
    let gone = |(_, position): (u32, u64)| {
        let place = layout.segment.content.checked_add(position);
        replaced.iter().any(|old| Some(old.start) == place)
    };
    let mut kept = Vec::new();
    let mut sum = false;
    for part in parts(list)? {
        match part.id {
            id::CRC => sum = true,
            id::SEEK if entry(&part)?.is_some_and(gone) => {}
            _ => kept.extend(part.whole),
        }
    }
    Ok((kept, sum))
}

/// Elements of the first level that are made anew, with their IDs.
type NewParts = Vec<(u32, Vec<u8>)>;

impl Matroska {
    /// Store the tags in a file in place of those that it has. Nothing is written if the file is
    /// built in a way that this cannot keep. It can end in the middle of a write, so it needs a
    /// copy.
    #[cfg(test)]
    pub(crate) fn save(&self, path: &Path) -> Result<()> {
        self.store(path, None)
    }

    pub(in crate::tags) fn save_with(
        &mut self,
        path: &Path,
        pictures: Option<&crate::tags::pictures::List>,
    ) -> Result<()> {
        if let Some(list) = pictures {
            self.remove_targets(list)?;
        }
        self.store(path, pictures)
    }

    fn store(&self, path: &Path, pictures: Option<&crate::tags::pictures::List>) -> Result<()> {
        let mut file = File::options().read(true).write(true).open(path)?;
        let mut reader = BufReader::new(&file);
        let layout = layout(&mut reader)?;
        let attachments = if let Some(list) = pictures {
            if layout.webm && !list.difference().1.is_empty() {
                return Err(refused(super::attachments::WEBM));
            }
            let hidden = layout.elements.iter().any(|e| {
                matches!(e.id, id::ATTACHMENTS | id::TAGS | id::TRACKS) && !layout.known.contains(e)
            });
            let mut files = layout.known.iter().filter(|e| e.id == id::ATTACHMENTS);
            let first = files.next();
            if hidden || files.next().is_some() {
                return Err(refused(tr_mark!(
                    // Translators: In “The Matroska file cannot take the tags: {reason}”.
                    // “It” is the file and “them” are the tags.
                    "its list of contents does not identify all the attachments and their links"
                )));
            }
            let before = first
                .map(|e| content(&mut reader, e, super::MOST_ATTACHED))
                .transpose()?;
            Some(self.rewritten(before.as_deref().unwrap_or_default(), list)?)
        } else {
            None
        };
        let attached = attachments.as_deref();
        let mut rooms = self.arrange(&mut reader, &layout, attached, false)?;
        if rooms.is_none() {
            // Downloads often have no filler at all. This part can be anywhere, and frees its
            // place.
            rooms = self.arrange(&mut reader, &layout, attached, true)?;
        }
        let rooms = rooms.ok_or_else(|| {
            refused(tr_mark!(
                // Translators: In “The Matroska file cannot take the tags: {reason}”.
                // “It” is the file and “them” are the tags.
                "there is no room for them"
            ))
        })?;
        let resized = rooms.iter().find(|room| room.end.is_none());
        let end = resized.map_or(layout.end, |room| room.start + room.filled.len() as u64);
        let width = layout.segment.size_width();
        let size = ebml::size(end - layout.segment.content, width);
        let size = match layout.segment.end {
            Some(_) => size.ok_or_else(|| {
                refused(tr_mark!(
                    // Translators: In “The Matroska file cannot take the tags: {reason}”.
                    // “It” is the file and “them” are the tags.
                    "its size cannot be changed"
                ))
            })?,
            None => Vec::new(),
        };
        for room in rooms {
            room.write(&mut file)?;
        }
        file.seek(SeekFrom::Start(layout.segment.content - width as u64))?;
        file.write_all(&size)?;
        file.flush()?;
        check(&file, &layout, attached, &self.tags)
    }

    /// Work out what goes where, or return `None` if there is not enough room. The part with the
    /// title of the file is made anew if that changes, or if it `moves`.
    fn arrange(
        &self,
        reader: &mut (impl Read + Seek),
        layout: &Layout,
        attachments: Option<&[u8]>,
        moves: bool,
    ) -> Result<Option<Vec<Room>>> {
        let (new, mut replaced) = self.new_parts(reader, &layout.known, moves)?;
        let mut new: Vec<_> = new
            .iter()
            .map(|(id, bytes)| (*id, bytes.as_slice()))
            .collect();
        if let Some(bytes) = attachments {
            replaced.extend(layout.known.iter().filter(|e| e.id == id::ATTACHMENTS));
            if !bytes.is_empty() {
                new.push((id::ATTACHMENTS, bytes));
            }
        }
        let lists: Vec<_> = layout
            .known
            .iter()
            .filter(|element| element.id == id::SEEK_HEAD)
            .collect();
        let mut rooms = Vec::new();
        for list in lists.iter().skip(1) {
            rooms.extend(shortened(reader, layout, list, &mut replaced)?);
        }
        let first = lists.first().copied();
        let mut list = List::new(reader, layout, first, &replaced)?;
        // Positions can grow by what is new.
        let most = layout.end + new.iter().map(|(_, bytes)| bytes.len() as u64).sum::<u64>();
        list.width = ebml::number_bytes(most, 1).len();
        replaced.extend(first);
        let mut free = rooms_of(layout, &replaced);

        let mut elements = layout.elements.iter();
        let sound = elements.find(|element| element.id == id::CLUSTER);
        let sound = sound.map_or(layout.end, |cluster| cluster.start);
        // The list stays where it is, and a new one has to be the first element.
        let at = first.map_or(layout.segment.content, |list| list.start);
        let nowhere: Vec<_> = new.iter().map(|(id, _)| (*id, 0)).collect();
        let bytes = list.bytes(&nowhere);
        let listed = free.iter().position(|room| room.has(at));
        let listed = listed.and_then(|index| Some((index, free[index].take(&bytes)?)));
        let mut places = Vec::new();
        for (id, bytes) in &new {
            let old = replaced.iter().find(|element| element.id == *id);
            // Its own place first, then any other one in front, and the end if it fits nowhere
            // else.
            let own = old.and_then(|old| free.iter().position(|room| room.has(old.start)));
            let mut order = own.into_iter().chain(0..free.len());
            let place = order.find_map(|index| free[index].take(bytes));
            places.extend(place.map(|place| (*id, place)));
        }
        if let Some((room, start)) = listed {
            let inside = places
                .iter()
                .map(|(id, place)| (*id, place - layout.segment.content));
            let bytes = list.bytes(&inside.collect::<Vec<_>>());
            free[room].replace(start, &bytes);
        } else if first.is_some() || places.iter().any(|(_, place)| *place >= sound) {
            // Without a list, everything has to be where players look for it anyway.
            return Ok(None);
        }
        rooms.extend(free);
        Ok(Some(rooms))
    }

    /// The parts that are made anew, and the elements that they replace.
    fn new_parts(
        &self,
        reader: &mut (impl Read + Seek),
        known: &[Element],
        moves: bool,
    ) -> Result<(NewParts, Vec<Element>)> {
        let info = known.iter().find(|element| element.id == id::INFO);
        let info = info.ok_or_else(|| refused(DAMAGED))?;
        let mut new = Vec::new();
        let mut replaced = Vec::new();
        if let Some(bytes) = self.info(reader, info, moves)? {
            new.push((id::INFO, bytes));
            replaced.push(*info);
        }
        let mut sum = false;
        for tags in known.iter().filter(|element| element.id == id::TAGS) {
            sum |= without(&content(reader, tags, super::MOST)?, &[])?.1;
            replaced.push(*tags);
        }
        if !self.tags.is_empty() {
            let tags: Vec<_> = self.tags.iter().map(super::Tag::bytes).collect();
            new.push((id::TAGS, element_with(id::TAGS, &tags.concat(), sum)));
        }
        Ok((new, replaced))
    }

    /// The part with the title of the file, if that is another one now, or if it `moves`.
    fn info(
        &self,
        reader: &mut (impl Read + Seek),
        info: &Element,
        moves: bool,
    ) -> Result<Option<Vec<u8>>> {
        let before = content(reader, info, super::MOST)?;
        let title = parts(&before)?
            .into_iter()
            .find(|part| part.id == id::TITLE);
        let title = title
            .map(|title| title.text())
            .filter(|title| !title.is_empty());
        if title == self.title && !moves {
            return Ok(None);
        }
        let (mut after, sum) = without(&before, &[id::TITLE])?;
        if let Some(title) = &self.title {
            after.extend(build(id::TITLE, title.as_bytes()));
        }
        Ok(Some(element_with(id::INFO, &after, sum)))
    }
}

/// The places in a file that are free once these parts are gone, and its end.
fn rooms_of(layout: &Layout, gone: &[Element]) -> Vec<Room> {
    let mut rooms: Vec<Room> = Vec::new();
    for element in &layout.elements {
        // A checksum of the whole file would be wrong after any change.
        let free = matches!(element.id, id::VOID | id::CRC) || gone.contains(element);
        if !free {
            continue;
        }
        match rooms
            .last_mut()
            .filter(|room| room.end == Some(element.start))
        {
            Some(room) => room.end = element.end,
            None => rooms.push(Room {
                start: element.start,
                end: element.end,
                filled: Vec::new(),
            }),
        }
    }
    match rooms.last_mut().filter(|room| room.end == Some(layout.end)) {
        Some(room) => room.end = None,
        None => rooms.push(Room {
            start: layout.end,
            end: None,
            filled: Vec::new(),
        }),
    }
    rooms
}

/// Whether a file still makes sense, and has everything where it was but what is made anew.
fn check(
    file: &File,
    before: &Layout,
    attachments: Option<&[u8]>,
    tags: &[super::Tag],
) -> Result<()> {
    let mut reader = BufReader::new(file);
    let after = layout(&mut reader)?;
    if let Some(bytes) = attachments {
        let mut files = after.elements.iter().filter(|e| e.id == id::ATTACHMENTS);
        let found = files.next();
        if files.next().is_some() || found.is_some() == bytes.is_empty() {
            return Err(Error::Verification);
        }
        if let Some(found) = found {
            // Room::take can lengthen the size by one byte. Compare the complete payload.
            let expected = parts(bytes)?[0].content;
            if !after.known.contains(found)
                || found.end != Some(found.content + expected.len() as u64)
            {
                return Err(Error::Verification);
            }
            reader.seek(SeekFrom::Start(found.content))?;
            let mut block = [0; 8192];
            for chunk in expected.chunks(block.len()) {
                reader.read_exact(&mut block[..chunk.len()])?;
                if chunk != &block[..chunk.len()] {
                    return Err(Error::Verification);
                }
            }
        }
        let mut expected = tags.iter();
        for element in after.elements.iter().filter(|e| e.id == id::TAGS) {
            if !after.known.contains(element) {
                return Err(Error::Verification);
            }
            let bytes = content(&mut reader, element, super::MOST)?;
            for tag in parts(&bytes)?.iter().filter(|p| p.id == id::TAG) {
                if expected.next().is_none_or(|t| t.bytes() != tag.whole) {
                    return Err(Error::Verification);
                }
            }
        }
        if expected.next().is_some() {
            return Err(Error::Verification);
        }
    }
    let others = |layout: &Layout| {
        let own = [id::VOID, id::CRC, id::SEEK_HEAD, id::INFO, id::TAGS];
        let others = layout.elements.iter().filter(|part| {
            !(own.contains(&part.id) || attachments.is_some() && part.id == id::ATTACHMENTS)
        });
        others.copied().collect::<Vec<_>>()
    };
    if others(before) != others(&after) {
        return Err(Error::Verification);
    }
    for list in after
        .elements
        .iter()
        .filter(|part| part.id == id::SEEK_HEAD)
    {
        for (id, position) in super::entries(&content(&mut reader, list, super::MOST)?)? {
            let start = after.segment.content + position;
            let mut others = after.elements.iter();
            let leads = others.any(|element| element.start == start && element.id == id);
            if !leads
                && (matches!(id, id::INFO | id::TAGS)
                    || attachments.is_some() && id == id::ATTACHMENTS)
            {
                return Err(Error::Verification);
            }
        }
    }
    Ok(())
}
