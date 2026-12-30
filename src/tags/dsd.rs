//! DSD files, which have the sound of Super Audio CDs: DSF (`.dsf`) and DSDIFF (`.dff`).
//!
//! Both have an `ID3v2` tag, which [`id3`](super::id3) edits. This finds it and what surrounds it.
//! DSDIFF also has a place of its own for the title and the artist, which are all that some players
//! read.

use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    ops::Range,
    path::Path,
    time::Duration,
};

use lofty::{config::ParseOptions, file::FileType, id3::v2::Id3v2Tag, properties::FileProperties};

use super::{
    Error, Format, Items, Result,
    position::{Positioned, replace},
    text::{latin1_or_utf8, utf8_or_latin1},
};
use crate::tr_mark;

pub(super) const DSF: FileType = FileType::Custom("DSF");
pub(super) const DSDIFF: FileType = FileType::Custom("DSDIFF");

/// The fields of DSDIFF itself, in the order that they get in a file.
pub(super) const ARTIST: &str = "DIAR";
pub(super) const TITLE: &str = "DITI";

/// The chunk with these fields.
const INFO: &[u8; 4] = b"DIIN";
const PROPERTIES: &[u8; 4] = b"PROP";

/// The length of the ID and the size in front of a chunk.
const HEADER: u64 = HEADER_SIZE as u64;
const HEADER_SIZE: usize = 12;

const DAMAGED: Error = Error::DsdLayout(tr_mark!(
    // Translators: In “The DSD file cannot take the tags: {reason}”. “It” is the file.
    "it is damaged or incomplete"
));

/// The format of a file that starts like this, if it has DSD.
pub(super) fn format(start: &[u8]) -> Option<Format> {
    if start.starts_with(b"DSD \x1c\0\0\0\0\0\0\0") {
        Some(Format::Dsf)
    } else if start.starts_with(b"FRM8") && start.get(12..16) == Some(b"DSD ") {
        Some(Format::Dsdiff)
    } else {
        None
    }
}

/// Read the tag that starts at this place, if there is one. That of an incomplete file is cut off,
/// which says nothing about the sound in front of it.
pub(super) fn id3(mut file: &File, start: u64, options: ParseOptions) -> Result<Option<Id3v2Tag>> {
    let size = file.metadata()?.len();
    let whole = super::id3::end(file, start)?.is_some_and(|end| end <= size);
    if !whole {
        return Ok(None);
    }
    file.seek(SeekFrom::Start(start))?;
    Ok(Some(Id3v2Tag::read_from(&mut file, options)?))
}

/// What there is to say of a sound, which has so many bytes for each channel.
fn properties(length: Duration, bytes: u64, rate: u32, channels: u16) -> FileProperties {
    let bits = u128::from(bytes) * 8 * u128::from(channels);
    let bitrate = bits.checked_div(length.as_millis()).unwrap_or_default();
    FileProperties::new(
        length,
        None,
        u32::try_from(bitrate).ok().filter(|rate| *rate > 0),
        Some(rate),
        Some(1),
        u8::try_from(channels).ok(),
        None,
    )
}

/// Which of these formats a file has, if any.
fn format_of(file: &File) -> Option<Format> {
    let mut start = [0; 16];
    file.read_exact_at(&mut start, 0).ok()?;
    format(&start)
}

/// Whether the file at `path` has DSD.
pub(crate) fn is_dsd(path: &Path) -> bool {
    File::open(path).is_ok_and(|file| format_of(&file).is_some())
}

/// What a file states about its sound. `None` is for one without DSD.
pub(super) fn sound(file: &File) -> Option<FileProperties> {
    if format_of(file)? == Format::Dsf {
        Some(Dsf::read(file).ok()?.properties())
    } else {
        Dsdiff::read(file).ok()?.sound(file).ok()
    }
}

/// How long a sound with so many parts lasts, of which there are so many in a second.
fn length(parts: u64, rate: u64) -> Duration {
    let milliseconds = u128::from(parts) * 1000 / u128::from(rate.max(1));
    Duration::from_millis(u64::try_from(milliseconds).unwrap_or_default())
}

/// The start of a DSF file. The sound follows, and then the tag.
pub(super) struct Dsf([u8; 92]);

impl Dsf {
    /// Where the size of the whole file is, and then the place of the tag.
    pub(super) const SIZES: u64 = 12;

    pub(super) fn read(file: &File) -> Result<Self> {
        let mut start = [0; 92];
        file.read_exact_at(&mut start, 0)?;
        if &start[28..32] != b"fmt " || &start[80..84] != b"data" {
            return Err(Error::Unreadable("the DSF file has no sound".into()));
        }
        Ok(Self(start))
    }

    fn short(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.0[at..at + 4].try_into().unwrap())
    }

    fn long(&self, at: usize) -> u64 {
        u64::from_le_bytes(self.0[at..at + 8].try_into().unwrap())
    }

    pub(super) fn properties(&self) -> FileProperties {
        let (channels, rate, samples) = (self.short(52), self.short(56), self.long(64));
        let channels = u16::try_from(channels).unwrap_or_default();
        properties(length(samples, rate.into()), samples / 8, rate, channels)
    }

    /// Where the tag starts, or has its place, in a file of this size.
    pub(super) fn tag(&self, size: u64) -> Result<u64> {
        // The header of the sound is a part of its size.
        let sound = self.long(84);
        let start = Some(self.long(20)).filter(|start| *start != 0);
        let start = start.unwrap_or(size);
        let cut_off = start == size && self.long(12) > size;
        if sound > HEADER && (sound.saturating_add(80)..=size).contains(&start) && !cut_off {
            Ok(start)
        } else {
            Err(DAMAGED)
        }
    }
}

/// A part of a DSDIFF file.
#[derive(Clone)]
pub(super) struct Chunk {
    id: [u8; 4],
    /// Where its ID is.
    start: u64,
    /// How long its content is by what it states, without the byte that makes the length even. The
    /// file can end before that.
    size: u64,
    /// Where it ends in the file, with that byte.
    end: u64,
}

impl Chunk {
    pub(super) fn content(&self) -> Range<u64> {
        let start = self.start + HEADER;
        start..self.end.min(start.saturating_add(self.size))
    }

    fn is_sound(&self) -> bool {
        matches!(&self.id, b"DSD " | b"DST ")
    }

    /// The bytes of a chunk with this content.
    fn bytes(id: [u8; 4], content: &[u8]) -> Vec<u8> {
        let size = (content.len() as u64).to_be_bytes();
        let mut bytes = [&id[..], &size, content].concat();
        bytes.resize(bytes.len().next_multiple_of(2), 0);
        bytes
    }
}

/// The chunks of a DSDIFF file.
pub(super) struct Dsdiff {
    root: Vec<Chunk>,
    /// Those that describe the sound, with their parent.
    properties: Option<(Chunk, Vec<Chunk>)>,
    /// Those with the fields of DSDIFF itself, with their parent.
    info: Option<(Chunk, Vec<Chunk>)>,
    size: u64,
    /// Whether the file has all that it states, in chunks without a mistake.
    complete: bool,
}

impl Dsdiff {
    pub(super) fn read(file: &File) -> Result<Self> {
        let size = file.metadata()?.len();
        let mut stated = [0; 8];
        file.read_exact_at(&mut stated, 4)?;
        let stated = u64::from_be_bytes(stated).saturating_add(HEADER);
        let (root, complete) = chunks(file, 16..size)?;
        let sound = root.iter().find(|chunk| chunk.is_sound());
        // Some programs count the last byte that makes the size even, and leave it out.
        let mut all_complete = complete
            && stated <= size.next_multiple_of(2)
            && sound.is_some_and(|sound| sound.size > 0);
        let mut inside = |id: &[u8; 4], skip: u64| {
            let parent = root.iter().find(|chunk| chunk.id == *id);
            let inside = parent.map(|parent| {
                let content = parent.content();
                let (inside, complete) = chunks(file, content.start + skip..content.end)?;
                all_complete &= complete;
                Ok::<_, io::Error>((parent.clone(), inside))
            });
            inside.transpose()
        };
        // The kind of sound comes first in it.
        let properties = inside(PROPERTIES, 4)?;
        let info = inside(INFO, 0)?;
        Ok(Self {
            properties,
            info,
            root,
            size,
            complete: all_complete,
        })
    }

    /// Say so if a save could damage the file.
    pub(super) fn check(self) -> Result<Self> {
        if self.complete {
            Ok(self)
        } else {
            Err(DAMAGED)
        }
    }

    pub(super) fn sound(&self, file: &File) -> Result<FileProperties> {
        let missing = || Error::Unreadable("the DSDIFF file has no sound".into());
        let about = self.properties.iter().flat_map(|(_, inside)| inside);
        let about = |id: &[u8; 4]| {
            let mut about = about.clone();
            about.find(|chunk| chunk.id == *id).ok_or_else(missing)
        };
        let rate = u32::from_be_bytes(self.content(file, about(b"FS  ")?)?);
        let channels = u16::from_be_bytes(self.content(file, about(b"CHNL")?)?);
        let mut root = self.root.iter();
        let sound = root.find(|chunk| chunk.is_sound());
        let sound = sound.ok_or_else(missing)?;
        let bytes = sound.size / u64::from(channels.max(1));
        let length = if &sound.id == b"DSD " {
            length(bytes.saturating_mul(8), rate.into())
        } else {
            // The compressed sound starts with the number of its frames, and how many a second has.
            let (inside, _) = chunks(file, sound.content().start..sound.content().start + 18)?;
            let frames = inside.first().filter(|chunk| &chunk.id == b"FRTE");
            let about: [u8; 6] = self.content(file, frames.ok_or_else(missing)?)?;
            let (frames, rate) = about.split_first_chunk().unwrap();
            let rate = u16::from_be_bytes(rate.try_into().unwrap());
            length(u32::from_be_bytes(*frames).into(), rate.into())
        };
        Ok(properties(length, bytes, rate, channels))
    }

    /// Its tags, with those that count more first. One is behind the sound, or with what describes
    /// it, where some programs have it.
    pub(super) fn id3(&self) -> Result<Vec<&Chunk>> {
        let tags = |chunk: &&Chunk| matches!(&chunk.id, b"ID3 " | b"id3 ");
        let root = self.root.iter().filter(tags);
        if root.clone().count() > 1 {
            return Err(Error::DsdLayout(tr_mark!(
                // Translators: In “The DSD file cannot take the tags: {reason}”. “It” is the file.
                "it has tags of several songs"
            )));
        }
        let inside = self.properties.iter().flat_map(|(_, inside)| inside);
        Ok(root.chain(inside.filter(tags)).collect())
    }

    /// Give the file this tag in the place of its own ones, or take them out if it is empty.
    pub(super) fn put_id3(self, file: &File, tag: &[u8]) -> Result<()> {
        let place = |outline: &Self, old: Option<&Chunk>, tag: &[u8]| {
            let id = old.map_or(*b"ID3 ", |old| old.id);
            let inside = |(parent, _): &&(Chunk, _)| {
                old.is_some_and(|old| parent.content().contains(&old.start))
            };
            let parent = outline.properties.as_ref().filter(inside);
            outline.put(file, parent, old, id, tag)
        };
        let tags = self.id3()?;
        for _ in tags.iter().skip(1) {
            let outline = Self::read(file)?;
            place(&outline, outline.id3()?.pop(), &[])?;
        }
        let outline = Self::read(file)?;
        place(&outline, outline.id3()?.pop(), tag)
    }

    /// Write a chunk in the place of `old`, or behind the others in `parent` or in the file. It takes
    /// `old` out if there is no content.
    fn put(
        &self,
        file: &File,
        parent: Option<&(Chunk, Vec<Chunk>)>,
        old: Option<&Chunk>,
        id: [u8; 4],
        content: &[u8],
    ) -> Result<()> {
        let mut bytes = Vec::new();
        let others = parent.map_or(&self.root, |(_, inside)| inside);
        let end = parent.map_or(self.size, |(parent, _)| parent.end);
        let last = others.last();
        // What is behind the last one is a byte that makes the length of the parent even.
        let place = if let Some(old) = old {
            let is_last = last.is_some_and(|last| last.start == old.start);
            old.start..if is_last { end } else { old.end }
        } else {
            let start = parent.map_or(end, |(parent, _)| parent.content().start);
            if last.is_some_and(|last| (last.end - last.start) % 2 == 1) {
                // The byte that it lacks.
                bytes.push(0);
            }
            last.map_or(start, |last| last.end)..end
        };
        if !content.is_empty() {
            bytes.extend(Chunk::bytes(id, content));
        }
        // The index of compressed sound says where in the file each part of it is.
        let mut later = self.root.iter().filter(|chunk| chunk.start >= place.start);
        if bytes.len() as u64 != place.end - place.start
            && later.any(|chunk| &chunk.id == b"DST ")
            && self.root.iter().any(|chunk| &chunk.id == b"DSTI")
        {
            return Err(Error::DsdLayout(tr_mark!(
                // Translators: In “The DSD file cannot take the tags: {reason}”. “It” is the file.
                "the tags are in front of its compressed sound, which cannot be moved"
            )));
        }
        replace(file, place.clone(), &bytes)?;
        let size = |start: u64, end: u64| {
            let size = end - (place.end - place.start) + bytes.len() as u64 - start - HEADER;
            file.write_all_at(&size.to_be_bytes(), start + 4)
        };
        if let Some((parent, _)) = parent {
            size(parent.start, parent.end)?;
        }
        size(0, self.size)?;
        Ok(())
    }

    /// The chunk with a field of DSDIFF itself.
    fn field(&self, key: &str) -> Option<&Chunk> {
        let mut inside = self.info.iter().flat_map(|(_, inside)| inside);
        inside.find(|chunk| chunk.id == key.as_bytes())
    }

    /// The first bytes of a chunk.
    fn content<const N: usize>(&self, file: &File, chunk: &Chunk) -> Result<[u8; N]> {
        let mut bytes = [0; N];
        if chunk.content().start + N as u64 > self.size {
            return Err(DAMAGED);
        }
        file.read_exact_at(&mut bytes, chunk.content().start)?;
        Ok(bytes)
    }
}

/// The chunks in this part of a file, and whether they fill it and are in their right places. The size
/// of the last one can be wrong.
fn chunks(file: &File, area: Range<u64>) -> io::Result<(Vec<Chunk>, bool)> {
    let mut chunks = Vec::new();
    let mut padded = true;
    let mut start = area.start;
    while start + HEADER <= area.end {
        let mut header = [0; HEADER_SIZE];
        file.read_exact_at(&mut header, start)?;
        let (id, size) = header.split_first_chunk().unwrap();
        if !id.iter().all(|byte| matches!(byte, b' '..=b'~')) {
            return Ok((chunks, false));
        }
        let size = u64::from_be_bytes(size.try_into().unwrap());
        let end = (start + HEADER).saturating_add(size);
        let mut chunk = Chunk {
            id: *id,
            start,
            size,
            end: end.min(area.end),
        };
        if end < area.end && size % 2 == 1 {
            // Without this byte, the later ones are at odd places, where a player can miss them.
            let mut next = [0xff];
            file.read_exact_at(&mut next, end)?;
            if next == [0] {
                chunk.end += 1;
            } else {
                padded = false;
            }
        }
        start = chunk.end;
        chunks.push(chunk);
        if end > area.end {
            return Ok((chunks, false));
        }
    }
    Ok((chunks, padded && start == area.end))
}

/// The title and the artist in the fields of DSDIFF itself.
#[derive(Default)]
pub(super) struct Text(BTreeMap<&'static str, String>);

impl Text {
    pub(super) const FIELDS: [&str; 2] = [ARTIST, TITLE];

    pub(super) fn read(file: &File, outline: &Dsdiff) -> Result<Option<Self>> {
        let mut texts = BTreeMap::new();
        for key in Self::FIELDS {
            if let Some(chunk) = outline.field(key) {
                // The number of its bytes comes first.
                let content = chunk.content();
                let mut text = Vec::new();
                let mut file = file;
                file.seek(SeekFrom::Start(content.start))?;
                let mut content = file.take(content.end - content.start);
                let mut count = Vec::new();
                content.by_ref().take(4).read_to_end(&mut count)?;
                let count = count.try_into().map_or(0, u32::from_be_bytes);
                content.take(count.into()).read_to_end(&mut text)?;
                let text = utf8_or_latin1(&text);
                let text = text.trim_end_matches('\0').to_owned();
                if !text.is_empty() {
                    texts.insert(key, text);
                }
            }
        }
        Ok((!texts.is_empty()).then_some(Self(texts)))
    }

    pub(super) fn items(&self) -> Items {
        self.0.iter().map(|(key, text)| (*key, text)).collect()
    }

    pub(super) fn replace(&mut self, key: &str, text: Option<String>) {
        let field = Self::FIELDS.into_iter().find(|field| *field == key);
        let Some(field) = field else { return };
        match text {
            Some(text) => self.0.insert(field, text),
            None => self.0.remove(field),
        };
    }

    pub(super) fn save(&self, path: &Path) -> Result<()> {
        let file = File::options().read(true).write(true).open(path)?;
        for key in Self::FIELDS {
            let outline = Dsdiff::read(&file)?.check()?;
            let before = Self::read(&file, &outline)?.unwrap_or_default();
            let text = self.0.get(key);
            if before.0.get(key) == text {
                continue;
            }
            let content = text.map(|text| {
                let text = latin1_or_utf8(text);
                let count = u32::try_from(text.len()).map_err(|_| DAMAGED)?;
                Ok::<_, Error>([&count.to_be_bytes(), &text[..]].concat())
            });
            let content = content.transpose()?.unwrap_or_default();
            let id = key.as_bytes().try_into().unwrap();
            let old = outline.field(key);
            if outline.info.is_some() {
                outline.put(&file, outline.info.as_ref(), old, id, &content)?;
            } else {
                outline.put(&file, None, None, *INFO, &Chunk::bytes(id, &content))?;
            }
        }
        // Without any field, the chunk that they are in goes too.
        let outline = Dsdiff::read(&file)?;
        if let Some((info, inside)) = &outline.info
            && inside.is_empty()
        {
            outline.put(&file, None, Some(info), *INFO, &[])?;
        }
        Ok(())
    }
}
