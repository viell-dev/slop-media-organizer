//! Replace single `ID3v2` frames in MPEG, WAV and AIFF files.
//!
//! Lofty encodes a tag from the frames it could parse, which loses or changes the rest.
//! This writer keeps every frame outside the edit as its original bytes.

use super::{
    Error, Result, TagKind,
    native::{CREDIT, id3_link, role},
};
use lofty::file::FileType;
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, BufRead, Read, Seek, SeekFrom},
    os::unix::fs::FileExt,
    path::Path,
};

/// New text by frame identifier, by `TXXX:` and the description of a user text frame, or by
/// [`CREDIT`] and the role of the people in the list of credits. Empty text removes it.
pub(super) type Edits = BTreeMap<String, String>;

// Tag flags. Unsynchronization covers the whole body in v2.3 and each frame in v2.4.
const UNSYNCHRONIZED: u8 = 0x80;
const EXTENDED: u8 = 0x40;
const EXPERIMENTAL: u8 = 0x20;
const FOOTER: u8 = 0x10;

const HEADER: usize = 10;
// Room for later edits when a tag has outgrown its space and the audio moves anyway.
const PADDING: usize = 1024;
// Where Lofty looks for a tag that junk precedes.
const MAX_JUNK: u64 = 1024;

/// The list of people with their roles, as the two versions name it. Either name turns up in both.
const CREDITS: [&[u8; 4]; 2] = [b"TIPL", b"IPLS"];

struct Frame {
    id: [u8; 4],
    flags: [u8; 2],
    body: Vec<u8>,
}

struct Tag {
    v4: bool,
    flags: u8,
    frames: Vec<Frame>,
    /// Bytes in the file, including the header, padding and any footer.
    len: usize,
}

fn synchsafe(bytes: [u8; 4]) -> Option<usize> {
    bytes.iter().try_fold(0, |size, &byte| {
        (byte < 0x80).then_some(size << 7 | usize::from(byte))
    })
}

fn to_synchsafe(size: usize) -> Option<[u8; 4]> {
    let byte = |shift: u32| u8::try_from(size >> shift & 0x7f).ok();
    (size < 1 << 28).then_some([byte(21)?, byte(14)?, byte(7)?, byte(0)?])
}

/// Length of the body and, when present, the footer after a tag header.
fn lengths(header: [u8; HEADER]) -> Option<(usize, usize)> {
    let [b'I', b'D', b'3', version, _, flags, size @ ..] = header else {
        return None;
    };
    let footer = if version == 4 && flags & FOOTER != 0 {
        HEADER
    } else {
        0
    };
    Some((synchsafe(size)?, footer))
}

fn header(reader: &mut impl Read) -> io::Result<Option<[u8; HEADER]>> {
    let mut bytes = [0; HEADER];
    match reader.read_exact(&mut bytes) {
        Ok(()) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(None),
        Err(error) => Err(error),
    }
}

/// Whether an MPEG frame starts with these bytes: eleven sync bits, then a layer that is
/// not zero as in AAC.
fn is_audio(bytes: [u8; 2]) -> bool {
    bytes[0] == 0xff && bytes[1] & 0xe0 == 0xe0 && bytes[1] & 0x06 != 0
}

/// Whether MPEG audio follows the leading tags and any amount of zero padding.
/// Lofty's probe handles one tag and 1 KiB of padding.
pub(super) fn precedes_audio(reader: &mut (impl BufRead + Seek)) -> io::Result<bool> {
    let mut start = 0;
    loop {
        reader.seek(SeekFrom::Start(start))?;
        let Some((body, footer)) = header(reader)?.and_then(lengths) else {
            break;
        };
        start += (HEADER + body + footer) as u64;
    }
    if start == 0 {
        return Ok(false);
    }
    reader.seek(SeekFrom::Start(start))?;
    let bytes: Vec<_> = reader
        .bytes()
        .skip_while(|byte| matches!(byte, Ok(0)))
        .take(2)
        .collect::<io::Result<_>>()?;
    Ok(bytes.try_into().is_ok_and(is_audio))
}

fn synchronize(bytes: &[u8]) -> Vec<u8> {
    let mut previous = 0;
    bytes
        .iter()
        .copied()
        .filter(|&byte| {
            let stuffed = previous == 0xff && byte == 0;
            previous = byte;
            !stuffed
        })
        .collect()
}

/// What precedes the text of a new frame.
enum Lead<'a> {
    /// Nothing, as in an ordinary text frame.
    None,
    /// The language of a comment, which gets an empty description.
    Language([u8; 3]),
    /// The description of a user text frame.
    Description(&'a str),
}

/// Decode the first string of a frame body in the given ID3 text encoding.
fn leading_text(encoding: u8, bytes: &[u8]) -> Option<String> {
    let wide = |bytes: &[u8], big: bool| {
        let units = bytes.as_chunks::<2>().0.iter().map(|&pair| {
            if big {
                u16::from_be_bytes(pair)
            } else {
                u16::from_le_bytes(pair)
            }
        });
        String::from_utf16(&units.take_while(|&unit| unit != 0).collect::<Vec<_>>()).ok()
    };
    let narrow = || bytes.split(|&byte| byte == 0).next().unwrap_or_default();
    match (encoding, bytes) {
        (0, _) => Some(narrow().iter().map(|&byte| char::from(byte)).collect()),
        (3, _) => String::from_utf8(narrow().to_vec()).ok(),
        (1, [0xff, 0xfe, rest @ ..]) => wide(rest, false),
        (1, [0xfe, 0xff, rest @ ..]) | (2, rest) => wide(rest, true),
        // A terminator alone, without a byte order mark.
        (1, rest) => wide(rest, false).filter(String::is_empty),
        _ => None,
    }
}

/// Every string of a frame body in the given ID3 text encoding.
fn texts(encoding: u8, mut bytes: &[u8]) -> Option<Vec<String>> {
    let wide = matches!(encoding, 1 | 2);
    let mut order = [0xff, 0xfe];
    let mut texts = Vec::new();
    while !bytes.is_empty() {
        let end = if wide {
            let mut units = bytes.as_chunks::<2>().0.iter();
            units.position(|unit| *unit == [0, 0]).map(|unit| 2 * unit)
        } else {
            bytes.iter().position(|&byte| byte == 0)
        };
        let (text, rest) = bytes.split_at(end.unwrap_or(bytes.len()));
        match text {
            // Some programs write the byte order mark only once.
            [a, b, ..] if encoding == 1 && ![[0xff, 0xfe], [0xfe, 0xff]].contains(&[*a, *b]) => {
                texts.push(leading_text(encoding, &[&order, text].concat())?);
            }
            _ => {
                if let (1, Some(&mark)) = (encoding, text.first_chunk()) {
                    order = mark;
                }
                texts.push(leading_text(encoding, text)?);
            }
        }
        bytes = rest.get(if wide { 2 } else { 1 }..).unwrap_or_default();
    }
    Some(texts)
}

fn utf16(text: &str) -> Vec<u8> {
    let units = std::iter::once(0xfeff).chain(text.encode_utf16());
    units.flat_map(u16::to_le_bytes).collect()
}

/// People with their roles.
type Credits = Vec<(String, String)>;

impl Frame {
    fn new(id: &str, body: Vec<u8>, tag: &Tag) -> Option<Self> {
        Some(Self {
            id: id.as_bytes().try_into().ok()?,
            // None of the new text has 0xff bytes in v2.4, so unsynchronizing it changes nothing.
            flags: [0, u8::from(tag.v4 && tag.flags & UNSYNCHRONIZED != 0) << 1],
            body,
        })
    }

    /// A list of people with their roles. The two versions name it differently.
    fn credits(credits: &Credits, tag: &Tag) -> Option<Self> {
        let texts = credits.iter().flat_map(|(role, name)| [role, name]);
        let ascii = texts.clone().all(|text| text.is_ascii());
        let texts = texts.map(|text| format!("{text}\0"));
        let (id, encoding, texts): (_, _, Vec<u8>) = match (tag.v4, ascii) {
            (true, _) => ("TIPL", 3, texts.flat_map(String::into_bytes).collect()),
            (false, true) => ("IPLS", 0, texts.flat_map(String::into_bytes).collect()),
            (false, false) => ("IPLS", 1, texts.flat_map(|text| utf16(&text)).collect()),
        };
        Self::new(id, [vec![encoding], texts].concat(), tag)
    }

    /// Text uses the simplest encoding the version's readers support.
    fn text(id: &str, lead: &Lead<'_>, text: &str, tag: &Tag) -> Option<Self> {
        if id3_link(id) {
            return Self::new(id, text.into(), tag);
        }
        let description = match lead {
            Lead::Description(description) => description,
            Lead::None | Lead::Language(_) => "",
        };
        let ascii = text.is_ascii() && description.is_ascii();
        let terminated = format!("{description}\0");
        let (encoding, description, text) = match (tag.v4, ascii) {
            (true, _) => (3, terminated.into_bytes(), text.into()),
            (false, true) => (0, terminated.into_bytes(), text.into()),
            (false, false) => (1, utf16(&terminated), utf16(text)),
        };
        let mut body = vec![encoding];
        if let Lead::Language(language) = lead {
            body.extend(language);
        }
        if !matches!(lead, Lead::None) {
            body.extend(description);
        }
        body.extend(text);
        Self::new(id, body, tag)
    }

    /// The frame's content after its optional group and length fields, with any
    /// unsynchronization undone. Compressed and encrypted frames cannot be read.
    fn content(&self, tag: &Tag) -> Result<Vec<u8>> {
        let [_, flags] = self.flags;
        let set = |v3, v4| flags & if tag.v4 { v4 } else { v3 } != 0;
        let (compressed, encrypted) = (set(0x80, 0x08), set(0x40, 0x04));
        if compressed || encrypted {
            return Err(Error::Id3Layout);
        }
        let (grouped, sized) = (set(0x20, 0x40), set(0, 0x01));
        let body = if tag.v4 && (tag.flags & UNSYNCHRONIZED != 0 || flags & 0x02 != 0) {
            synchronize(&self.body)
        } else {
            self.body.clone()
        };
        let skip = usize::from(grouped) + 4 * usize::from(sized);
        Ok(body.get(skip..).unwrap_or_default().to_vec())
    }

    /// The language of a comment without a description, the one the editor shows.
    fn plain_comment(&self, tag: &Tag) -> Result<Option<[u8; 3]>> {
        if self.id != *b"COMM" {
            return Ok(None);
        }
        let content = self.content(tag)?;
        let Some((&[encoding, a, b, c], description)) = content.split_first_chunk() else {
            return Ok(None);
        };
        let plain = leading_text(encoding, description).is_some_and(|text| text.is_empty());
        Ok(plain.then_some([a, b, c]))
    }

    /// The people that the frame lists with their roles, if it is such a list.
    fn credited(&self, tag: &Tag) -> Result<Option<Credits>> {
        if !CREDITS.contains(&&self.id) {
            return Ok(None);
        }
        let content = self.content(tag)?;
        let texts = match content.split_first() {
            Some((&encoding, texts)) => self::texts(encoding, texts).ok_or(Error::Id3Layout)?,
            None => Vec::new(),
        };
        let credits = texts.chunks(2).map(|credit| {
            let name = credit.get(1).cloned();
            (credit[0].clone(), name.unwrap_or_default())
        });
        Ok(Some(credits.collect()))
    }

    /// Whether programs should not change the frame.
    fn is_read_only(&self, tag: &Tag) -> bool {
        self.flags[0] & if tag.v4 { 0x10 } else { 0x20 } != 0
    }

    /// The description of a user text frame.
    fn description(&self, tag: &Tag) -> Result<Option<String>> {
        if self.id != *b"TXXX" {
            return Ok(None);
        }
        let content = self.content(tag)?;
        Ok(content
            .split_first()
            .and_then(|(&encoding, description)| leading_text(encoding, description)))
    }
}

impl Tag {
    /// A tag that is not in the file yet.
    fn new(v4: bool) -> Self {
        Self {
            v4,
            flags: 0,
            frames: Vec::new(),
            len: 0,
        }
    }

    /// Read the tag at an offset. The edit writes over all of it, so every byte must be
    /// accounted for. A wrong size would otherwise take audio with it.
    fn read(file: &mut File, start: u64) -> Result<Option<Self>> {
        file.seek(SeekFrom::Start(start))?;
        let Some(header) = header(file)?.filter(|header| header.starts_with(b"ID3")) else {
            return Ok(None);
        };
        let [_, _, _, version @ (3 | 4), _, flags, ..] = header else {
            return Err(Error::Id3Layout);
        };
        let (size, footer) = lengths(header).ok_or(Error::Id3Layout)?;
        let mut body = Vec::new();
        file.take((size + footer) as u64).read_to_end(&mut body)?;
        if body.len() != size + footer {
            return Err(Error::Id3Layout);
        }
        let ending = body.split_off(size);
        if footer != 0 && (!ending.starts_with(b"3DI") || ending[3..] != header[3..]) {
            return Err(Error::Id3Layout);
        }
        let v4 = version == 4;
        if !v4 && flags & UNSYNCHRONIZED != 0 {
            body = synchronize(&body);
        }
        Ok(Some(Self {
            v4,
            // The extended header can hold a checksum that an edit invalidates, and a footer
            // rules out padding. Both are optional and go.
            flags: flags & (EXPERIMENTAL | if v4 { UNSYNCHRONIZED } else { 0 }),
            frames: Self::frames(&body, v4, flags).ok_or(Error::Id3Layout)?,
            len: HEADER + size + footer,
        }))
    }

    fn frames(body: &[u8], v4: bool, flags: u8) -> Option<Vec<Frame>> {
        let size = |bytes| {
            if v4 {
                synchsafe(bytes)
            } else {
                usize::try_from(u32::from_be_bytes(bytes)).ok()
            }
        };
        let mut rest = body;
        if flags & EXTENDED != 0 {
            // The size includes its own four bytes only in v2.4.
            let len = size(*body.first_chunk()?)?;
            rest = body.get(if v4 { len } else { len.checked_add(4)? }..)?;
        }
        let mut frames = Vec::new();
        while rest.first().is_some_and(|&byte| byte != 0) {
            let (&id, data) = rest.split_first_chunk()?;
            let (&length, data) = data.split_first_chunk()?;
            let (&flags, data) = data.split_first_chunk()?;
            let (body, next) = data.split_at_checked(size(length)?)?;
            frames.push(Frame {
                id,
                flags,
                body: body.to_vec(),
            });
            rest = next;
        }
        rest.iter().all(|&byte| byte == 0).then_some(frames)
    }

    /// Drop every frame the edits replace and return the language of a dropped comment.
    fn remove(&mut self, edits: &Edits) -> Result<Option<[u8; 3]>> {
        let user_text = edits.keys().any(|key| key.starts_with("TXXX:"));
        let mut language = None;
        let mut kept = Vec::new();
        for frame in std::mem::take(&mut self.frames) {
            let description = if user_text {
                frame.description(self)?
            } else {
                None
            };
            let replaced = edits.keys().any(|key| match key.as_str() {
                "COMM" => false,
                // One date can span three v2.3 frames, which also turn up in v2.4 tags.
                "TDRC" => [b"TDRC", b"TYER", b"TDAT", b"TIME"].contains(&&frame.id),
                "TDOR" => [b"TDOR", b"TORY"].contains(&&frame.id),
                id => match id.strip_prefix("TXXX:") {
                    Some(wanted) => description.as_deref() == Some(wanted),
                    None => id.as_bytes() == frame.id,
                },
            });
            let comment = if edits.contains_key("COMM") {
                frame.plain_comment(self)?
            } else {
                None
            };
            if !replaced && comment.is_none() {
                kept.push(frame);
            } else if frame.is_read_only(self) {
                return Err(Error::Id3ReadOnly);
            }
            language = language.or(comment);
        }
        self.frames = kept;
        self.uncredit(edits)?;
        Ok(language)
    }

    /// Take the people with an edited role out of the lists of credits.
    fn uncredit(&mut self, edits: &Edits) -> Result<()> {
        let roles = edits.keys().filter_map(|key| key.strip_prefix(CREDIT));
        let roles: Vec<_> = roles.collect();
        if roles.is_empty() {
            return Ok(());
        }
        let mut frames = Vec::new();
        for frame in std::mem::take(&mut self.frames) {
            let credits = frame.credited(self)?.unwrap_or_default();
            let mut kept = credits.clone();
            kept.retain(|(text, _)| !roles.contains(&role(text)));
            if kept.len() == credits.len() {
                frames.push(frame);
                continue;
            }
            if frame.is_read_only(self) {
                return Err(Error::Id3ReadOnly);
            }
            if !kept.is_empty() {
                frames.push(Frame::credits(&kept, self).ok_or(Error::Id3Layout)?);
            }
        }
        self.frames = frames;
        Ok(())
    }

    /// Add people to the list of credits.
    fn credit(&mut self, new: Credits) -> Result<()> {
        if new.is_empty() {
            return Ok(());
        }
        let listed = |frame: &Frame| CREDITS.contains(&&frame.id);
        let Some(position) = self.frames.iter().position(listed) else {
            let frame = Frame::credits(&new, self).ok_or(Error::Id3Layout)?;
            self.frames.insert(0, frame);
            return Ok(());
        };
        let frame = &self.frames[position];
        if frame.is_read_only(self) {
            return Err(Error::Id3ReadOnly);
        }
        let mut credits = frame.credited(self)?.unwrap_or_default();
        credits.extend(new);
        let frame = Frame::credits(&credits, self).ok_or(Error::Id3Layout)?;
        self.frames[position] = frame;
        Ok(())
    }

    fn insert(&mut self, edits: &Edits, language: [u8; 3]) -> Result<()> {
        let edits = edits.iter().filter(|(_, text)| !text.is_empty());
        let (credits, texts): (Vec<_>, Vec<_>) = edits.partition(|(id, _)| id.starts_with(CREDIT));
        let credits = credits.into_iter().flat_map(|(id, text)| {
            let names = text.split('\0');
            names.map(|name| (id[CREDIT.len()..].to_owned(), name.to_owned()))
        });
        self.credit(credits.collect())?;
        self.insert_texts(&texts, language).ok_or(Error::Id3Layout)
    }

    fn insert_texts(&mut self, texts: &[(&String, &String)], language: [u8; 3]) -> Option<()> {
        let mut frames = Vec::new();
        for (id, text) in texts {
            let mut push = |id: &str, text: &str| {
                let (id, lead) = match id.strip_prefix("TXXX:") {
                    Some(description) => ("TXXX", Lead::Description(description)),
                    None if id == "COMM" => (id, Lead::Language(language)),
                    None => (id, Lead::None),
                };
                frames.push(Frame::text(id, &lead, text, self)?);
                Some(())
            };
            match (
                id.as_str(),
                self.v4,
                &text.split('-').collect::<Vec<_>>()[..],
            ) {
                ("TDRC", false, [year, month, day]) => {
                    push("TYER", year)?;
                    push("TDAT", &format!("{day}{month}"))?;
                }
                ("TDRC", false, _) => push("TYER", text)?,
                // ID3v2.3 has the year alone.
                ("TDOR", false, _) => push("TORY", text)?,
                (id, ..) => push(id, text)?,
            }
        }
        // Text comes before pictures so that readers find it early.
        self.frames.splice(0..0, frames);
        Some(())
    }

    /// Fill the space the tag already had, or grow with padding for later edits.
    fn encode(&self) -> Option<Vec<u8>> {
        let mut bytes = vec![0; HEADER];
        for Frame { id, flags, body } in &self.frames {
            bytes.extend(id);
            bytes.extend(if self.v4 {
                to_synchsafe(body.len())?
            } else {
                u32::try_from(body.len()).ok()?.to_be_bytes()
            });
            bytes.extend(flags);
            bytes.extend(body);
        }
        let len = if bytes.len() <= self.len {
            self.len
        } else {
            bytes.len() + PADDING
        };
        bytes.resize(len, 0);
        let [a, b, c, d] = to_synchsafe(len - HEADER)?;
        let version = if self.v4 { 4 } else { 3 };
        bytes[..HEADER].copy_from_slice(&[b'I', b'D', b'3', version, 0, self.flags, a, b, c, d]);
        Some(bytes)
    }
}

/// Move everything from an offset back by a distance.
fn shift(file: &File, start: u64, distance: u64) -> io::Result<()> {
    let mut chunk = vec![0; 1 << 20];
    let mut end = file.metadata()?.len();
    while end > start {
        let len = chunk
            .len()
            .min(usize::try_from(end - start).unwrap_or(usize::MAX));
        end -= len as u64;
        file.read_exact_at(&mut chunk[..len], end)?;
        file.write_all_at(&chunk[..len], end + distance)?;
    }
    Ok(())
}

/// Replace frames in the file's `ID3v2.3` or `ID3v2.4` tags. An MPEG file that does not start with
/// a tag gets a new one of this kind.
///
/// Some files have several tags in a row and readers differ in which one they use. The
/// edit leaves all of them and puts its frames in the first.
pub(super) fn save(path: &Path, format: FileType, edits: &Edits, kind: TagKind) -> Result<()> {
    let mut file = File::options().read(true).write(true).open(path)?;
    if matches!(format, FileType::Wav | FileType::Aiff) {
        return save_chunk(&mut file, format, edits);
    }
    let mut junk = Vec::new();
    (&mut file).take(MAX_JUNK + 4).read_to_end(&mut junk)?;
    let is_header = |bytes: &[u8]| matches!(bytes, [b'I', b'D', b'3', 2..=4]);
    let found = junk.windows(4).position(is_header);
    let start = found.unwrap_or(0);
    // Lofty, too, would take this for the file's tag and split the audio around it.
    if found.is_some() && junk.first_chunk().copied().is_some_and(is_audio) {
        return Err(Error::Id3Layout);
    }
    let mut end = start;
    let mut tags = Vec::new();
    let mut language = None;
    while let Some(mut tag) = Tag::read(&mut file, end as u64)? {
        language = tag.remove(edits)?.or(language);
        end += tag.len;
        tags.push(tag);
    }
    if tags.is_empty() {
        tags.push(Tag::new(kind == TagKind::Id3v24));
    }
    let bytes = encode(&mut tags, edits, language)?;
    let growth = bytes.len() - (end - start);
    if growth != 0 {
        shift(&file, end as u64, growth as u64)?;
    }
    file.write_all_at(&bytes, start as u64)?;
    Ok(())
}

fn encode(tags: &mut [Tag], edits: &Edits, language: Option<[u8; 3]>) -> Result<Vec<u8>> {
    let first = tags.first_mut().ok_or(Error::Id3Layout)?;
    let language = language
        .filter(|code| code.iter().all(u8::is_ascii_alphabetic))
        .unwrap_or(*b"XXX");
    first.insert(edits, language)?;
    let mut bytes = Vec::new();
    for tag in tags {
        bytes.extend(tag.encode().ok_or(Error::Id3Layout)?);
    }
    Ok(bytes)
}

/// Locate one bounded ID3 chunk. RIFF and FORM lengths exclude the eight-byte
/// header, and the alignment byte belongs to the parent, not the child.
fn save_chunk(file: &mut File, format: FileType, edits: &Edits) -> Result<()> {
    let (decode, encode_size) = match format {
        FileType::Wav => (
            u32::from_le_bytes as fn([u8; 4]) -> u32,
            u32::to_le_bytes as fn(u32) -> [u8; 4],
        ),
        _ => (u32::from_be_bytes as _, u32::to_be_bytes as _),
    };
    let mut size = [0; 4];
    file.read_exact_at(&mut size, 4)?;
    let parent = decode(size);
    let end = u64::from(parent) + 8;
    if end > file.metadata()?.len() {
        return Err(Error::Id3Layout);
    }
    let mut pos = 12;
    let mut chunk = None;
    while pos + 8 <= end {
        let mut id = [0; 4];
        file.read_exact_at(&mut id, pos)?;
        file.read_exact_at(&mut size, pos + 4)?;
        let len = u64::from(decode(size));
        pos += 8;
        if matches!(&id, b"ID3 " | b"id3 ") && chunk.replace((pos, len)).is_some() {
            return Err(Error::Id3Layout);
        }
        pos += len.next_multiple_of(2);
    }
    let (start, len) = chunk.ok_or(Error::Id3Layout)?;
    let next = start + len.next_multiple_of(2);
    if next > end {
        return Err(Error::Id3Layout);
    }
    let mut tag = Tag::read(file, start)?.ok_or(Error::Id3Layout)?;
    // Some writers include extra zero padding outside the ID3 tag.
    let padding = len.checked_sub(tag.len as u64).ok_or(Error::Id3Layout)?;
    if io::BufReader::new(file.take(padding))
        .bytes()
        .any(|b| !matches!(b, Ok(0)))
    {
        return Err(Error::Id3Layout);
    }
    let language = tag.remove(edits)?;
    let mut bytes = encode(&mut [tag], edits, language)?;
    if bytes.len() as u64 <= len {
        // Leave any remaining chunk padding in place.
        file.write_all_at(&bytes, start)?;
        return Ok(());
    }
    let size = u32::try_from(bytes.len()).map_err(|_| Error::Id3Layout)?;
    bytes.resize((size as usize).next_multiple_of(2), 0);
    let growth = bytes.len() as u64 - len.next_multiple_of(2);
    if growth > 0 {
        let total = u32::try_from(u64::from(parent) + growth).map_err(|_| Error::Id3Layout)?;
        shift(file, next, growth)?;
        file.write_all_at(&encode_size(total), 4)?;
    }
    file.write_all_at(&encode_size(size), start - 4)?;
    file.write_all_at(&bytes, start)?;
    Ok(())
}
