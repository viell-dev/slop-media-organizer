//! Merge, convert and edit `ID3v2` tags in MPEG, WAV and AIFF files.
//!
//! Lofty encodes a tag from the frames it could parse, which loses or changes the rest.
//! Keep the original frames where the version allows, including ones Lofty cannot read.

pub(super) mod chapters;
mod convert;
mod storage;

pub(super) use storage::{remove, save};

use super::{
    Error, Result, TagKind,
    text::{CREDIT, MUSICIAN, id3_link, role},
};
use lofty::{
    config::ParseOptions,
    id3::v2::{Id3v2Tag, invalid_encoding},
    mpeg::are_frames,
};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, BufRead, Read, Seek, SeekFrom},
};

/// Version to write. A v2.2 tag must be upgraded.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Version {
    V3,
    V4,
}

/// New text by frame ID, description or credit role, as in the native items.
/// `None` removes the item in all languages. An empty text clears the first language
/// of a `USLT`. A bare ID removes all its frames except that
/// `COMM` and `USLT` name only those without a description.
pub(super) type Edits = BTreeMap<String, Option<String>>;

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
/// The list of musicians with their instruments, which only `ID3v2.4` has.
const MUSICIANS: &[u8; 4] = b"TMCL";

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

/// The length of a frame from its header. The bytes have only seven bits each in `ID3v2.4`.
pub(crate) fn frame_len(bytes: [u8; 4], v4: bool) -> Option<usize> {
    if v4 {
        synchsafe(bytes)
    } else {
        usize::try_from(u32::from_be_bytes(bytes)).ok()
    }
}

pub(crate) fn to_frame_len(len: usize, v4: bool) -> Option<[u8; 4]> {
    if v4 {
        to_synchsafe(len)
    } else {
        Some(u32::try_from(len).ok()?.to_be_bytes())
    }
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

/// How long the tag at the start of these bytes is by what it states, if there is one.
pub(super) fn length(bytes: &[u8]) -> Option<usize> {
    let (body, footer) = lengths(*bytes.first_chunk()?)?;
    Some(HEADER + body + footer)
}

/// Where the tags at the start of a file end, which is zero without one.
pub(super) fn front(file: &mut (impl Read + Seek)) -> io::Result<u64> {
    let mut end = 0;
    loop {
        file.seek(SeekFrom::Start(end))?;
        let Some((body, footer)) = header(file)?.and_then(lengths) else {
            return Ok(end);
        };
        end += (HEADER + body + footer) as u64;
    }
}

/// Read the tags at the start of a file as one, in which the first counts, and find where they end.
pub(super) fn read_front(
    file: &mut (impl Read + Seek),
    options: ParseOptions,
) -> Result<(Option<Id3v2Tag>, u64)> {
    let end = front(file)?;
    let mut tag: Option<Id3v2Tag> = None;
    let mut start = 0;
    while start < end {
        file.seek(SeekFrom::Start(start))?;
        let size = header(file)?.and_then(lengths);
        let size = size.map_or(end, |(body, footer)| (HEADER + body + footer) as u64);
        file.seek(SeekFrom::Start(start))?;
        let next = Id3v2Tag::read_from(&mut file.by_ref().take(size), options)?;
        match &mut tag {
            Some(tag) => tag.fill_in(next),
            None => tag = Some(next),
        }
        start += size;
    }
    Ok((tag, end))
}

/// Where the tag at this place ends by what it states, if there is one.
pub(super) fn end(mut file: &File, start: u64) -> io::Result<Option<u64>> {
    file.seek(SeekFrom::Start(start))?;
    let lengths = header(&mut file)?.and_then(lengths);
    Ok(lengths.map(|(body, footer)| start + (HEADER + body + footer) as u64))
}

/// Whether an MPEG frame starts with these bytes: eleven sync bits, then a layer that is
/// not zero as in AAC.
pub(super) fn is_audio(bytes: [u8; 2]) -> bool {
    bytes[0] == 0xff && bytes[1] & 0xe0 == 0xe0 && bytes[1] & 0x06 != 0
}

/// The ID that a save gives a frame of `ID3v2.2`, such as `RVAD` for `RVA`. One that no later
/// version has gets an `X` before it.
pub(super) fn upgraded_id(id: &str) -> Option<String> {
    let id = id.as_bytes().try_into().ok()?;
    String::from_utf8(convert::expand(id).to_vec()).ok()
}

/// How far to look for MPEG audio behind the leading tags and the zeros after them. Programs have left
/// the header of a WAV or ZIP file there, or a part of an old tag with its picture.
const SEARCHED: usize = 1 << 20;

/// Whether MPEG audio follows the leading tags, although something else can be in front of it.
/// Lofty's probe handles one tag and 1 KiB of that.
pub(super) fn precedes_audio(reader: &mut (impl BufRead + Seek)) -> io::Result<bool> {
    let start = front(reader)?;
    if start == 0 {
        return Ok(false);
    }
    reader.seek(SeekFrom::Start(start))?;
    let bytes = reader.bytes().skip_while(|byte| matches!(byte, Ok(0)));
    let bytes = bytes.take(SEARCHED).collect::<io::Result<Vec<_>>>()?;
    Ok((0..bytes.len()).any(|start| are_frames(&bytes[start..])))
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

type Languages = BTreeMap<String, [u8; 3]>;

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
    fn new(id: &str, mut body: Vec<u8>, tag: &Tag) -> Option<Self> {
        let unsync = tag.v4 && tag.flags & UNSYNCHRONIZED != 0;
        // A Latin-1 URL can contain 0xff even in an otherwise UTF-8 tag.
        if unsync && body.contains(&0xff) {
            let mut escaped = Vec::new();
            for (pos, &byte) in body.iter().enumerate() {
                escaped.push(byte);
                if byte == 0xff && matches!(body.get(pos + 1), None | Some(0 | 0xe0..=0xff)) {
                    escaped.push(0);
                }
            }
            body = escaped;
        }
        Some(Self {
            id: id.as_bytes().try_into().ok()?,
            flags: [0, u8::from(unsync) << 1],
            body,
        })
    }

    /// A list of people with their roles. The two versions name it differently.
    fn credits(credits: &Credits, tag: &Tag) -> Option<Self> {
        Self::list(if tag.v4 { "TIPL" } else { "IPLS" }, credits, tag)
    }

    /// A frame with pairs of texts, such as people with their roles.
    fn list(id: &str, pairs: &Credits, tag: &Tag) -> Option<Self> {
        let texts = pairs.iter().flat_map(|(role, name)| [role, name]);
        let ascii = texts.clone().all(|text| text.is_ascii());
        let texts = texts.map(|text| format!("{text}\0"));
        let (encoding, texts): (_, Vec<u8>) = match (tag.v4, ascii) {
            (true, _) => (3, texts.flat_map(String::into_bytes).collect()),
            (false, true) => (0, texts.flat_map(String::into_bytes).collect()),
            (false, false) => (1, texts.flat_map(|text| utf16(&text)).collect()),
        };
        Self::new(id, [vec![encoding], texts].concat(), tag)
    }

    /// A URL is always Latin-1, even when its description is Unicode.
    fn text(key: &str, text: &str, languages: &Languages, tag: &Tag) -> Option<Self> {
        let (id, description) = key.split_once(':').unwrap_or((key, ""));
        let latin1 = || {
            text.chars()
                .map(|c| u8::try_from(c).ok())
                .collect::<Option<Vec<_>>>()
        };
        if id3_link(id) && id != "WXXX" {
            return Self::new(id, latin1()?, tag);
        }
        let language = matches!(id, "COMM" | "USLT");
        // Windows does not show comments and lyrics in UTF-8, and empties them when it changes any
        // other tag of the file.
        let utf8 = tag.v4 && !language;
        let wide = !(utf8 || text.is_ascii() && description.is_ascii());
        let encode = |value: &str| {
            if wide {
                utf16(value)
            } else {
                value.as_bytes().to_vec()
            }
        };
        let mut body = vec![if utf8 { 3 } else { u8::from(wide) }];
        if language {
            let code = languages
                .get(key)
                .filter(|code| code.iter().all(u8::is_ascii_alphabetic));
            body.extend(code.unwrap_or(b"XXX"));
        }
        if language || matches!(id, "TXXX" | "WXXX") {
            body.extend(encode(&format!("{description}\0")));
        }
        if id == "WXXX" {
            body.extend(latin1()?);
        } else if !tag.v4 && text.contains('\0') {
            body.extend(encode(&text.replace('\0', "; ")));
        } else {
            body.extend(encode(text));
        }
        Self::new(id, body, tag)
    }

    /// The key and language used by the reader for a frame with a description.
    fn described(&self, tag: &Tag) -> Result<Option<(String, Option<[u8; 3]>)>> {
        let body = self.content(tag)?;
        let Some((&encoding, rest)) = body.split_first() else {
            return Ok(None);
        };
        let (language, rest) = if matches!(&self.id, b"COMM" | b"USLT") {
            let Some((&code, rest)) = rest.split_first_chunk() else {
                return Ok(None);
            };
            (Some(code), rest)
        } else {
            (None, rest)
        };
        let id = String::from_utf8_lossy(&self.id);
        Ok(leading_text(encoding, rest).map(|description| {
            let key = if language.is_some() && description.is_empty() {
                id.into_owned()
            } else {
                format!("{id}:{description}")
            };
            (key, language)
        }))
    }

    /// The people that the frame lists with their roles, if it is such a list.
    fn credited(&self, tag: &Tag) -> Result<Option<Credits>> {
        if !CREDITS.contains(&&self.id) {
            return Ok(None);
        }
        self.listed(tag).map(Some)
    }

    /// The pairs of texts in a list of people, such as their roles or instruments and their names.
    fn listed(&self, tag: &Tag) -> Result<Credits> {
        let content = self.content(tag)?;
        let texts = match content.split_first() {
            Some((&encoding, texts)) => self::texts(encoding, texts).ok_or(Error::Id3Layout)?,
            None => Vec::new(),
        };
        let credits = texts.chunks(2).map(|credit| {
            let name = credit.get(1).cloned();
            (credit[0].clone(), name.unwrap_or_default())
        });
        Ok(credits.collect())
    }

    /// Store a text that does not say how it is encoded as Latin-1, which is how it was read.
    /// Other programs may not read it otherwise.
    fn repair_encoding(&mut self, v4: bool) {
        // Compressed, encrypted and grouped frames start with something else.
        let plain = self.flags[1] & if v4 { !2 } else { !0 } == 0;
        let Ok(id) = str::from_utf8(&self.id) else {
            return;
        };
        if plain && let Some(replaced) = invalid_encoding(id, &self.body) {
            self.body.splice(..replaced, [0]);
        }
    }

    /// Whether programs should not change the frame.
    fn is_read_only(&self, tag: &Tag) -> bool {
        self.flags[0] & if tag.v4 { 0x10 } else { 0x20 } != 0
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
        let [_, _, _, version @ (2..=4), _, flags, ..] = header else {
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
        // v2.2 reserved this bit for whole-tag compression but never defined a codec.
        if version == 2 && flags & EXTENDED != 0 {
            return Err(Error::Id3Layout);
        }
        let v4 = version == 4;
        if !v4 && flags & UNSYNCHRONIZED != 0 {
            body = synchronize(&body);
        }
        let mut frames = if version == 2 {
            convert::v2_frames(&body)
        } else {
            Self::frames(&body, v4, flags)
        }
        .ok_or(Error::Id3Layout)?;
        for frame in &mut frames {
            frame.repair_encoding(v4);
        }
        Ok(Some(Self {
            v4,
            // The extended header can hold a checksum that an edit invalidates, and a footer
            // rules out padding. Both are optional and go.
            flags: flags & (EXPERIMENTAL | if v4 { UNSYNCHRONIZED } else { 0 }),
            frames,
            len: HEADER + size + footer,
        }))
    }

    fn frames(body: &[u8], v4: bool, flags: u8) -> Option<Vec<Frame>> {
        let mut rest = body;
        if flags & EXTENDED != 0 {
            // The size includes its own four bytes only in v2.4.
            let len = frame_len(*body.first_chunk()?, v4)?;
            rest = body.get(if v4 { len } else { len.checked_add(4)? }..)?;
        }
        // Some old writers used ordinary big-endian frame sizes throughout a v2.4 tag.
        // Retry only when the standard interpretation fails to account for every byte.
        if v4 && let Some(frames) = Self::parse_frames(rest, true) {
            return Some(frames);
        }
        Self::parse_frames(rest, false)
    }

    fn parse_frames(mut rest: &[u8], safe: bool) -> Option<Vec<Frame>> {
        let mut frames = Vec::new();
        while rest.first().is_some_and(|&byte| byte != 0) {
            let (&id, data) = rest.split_first_chunk()?;
            let (&length, data) = data.split_first_chunk()?;
            let (&flags, data) = data.split_first_chunk()?;
            let (body, next) = data.split_at_checked(frame_len(length, safe)?)?;
            frames.push(Frame {
                id,
                flags,
                body: body.to_vec(),
            });
            rest = next;
        }
        rest.iter().all(|&byte| byte == 0).then_some(frames)
    }

    /// Remember the first language of each comment or lyric. Keep translations of edited
    /// lyrics. `v4` is whether the tag becomes one of `ID3v2.4`.
    fn remove(&mut self, edits: &Edits, languages: &mut Languages, v4: bool) -> Result<()> {
        let merged = self.merges_musicians(v4);
        let mut kept = Vec::new();
        for frame in std::mem::take(&mut self.frames) {
            let credits = CREDITS.contains(&&frame.id) || merged && frame.id == *MUSICIANS;
            let mut replaced = edits.keys().any(|key| match key.as_str() {
                "COMM" | "USLT" => false,
                "TDRC" => [b"TDRC", b"TYER", b"TDAT", b"TIME"].contains(&&frame.id),
                "TDOR" => [b"TDOR", b"TORY"].contains(&&frame.id),
                "TIPL" => credits,
                id => id.as_bytes() == frame.id,
            });
            if !replaced
                && let Ok(id) = str::from_utf8(&frame.id)
                && super::binary::FAMILIES.contains(&id)
                && edits.keys().any(|key| key.starts_with(id))
            {
                let body = frame.content(self)?;
                let owner: String = body
                    .iter()
                    .take_while(|&&b| b != 0)
                    .copied()
                    .map(char::from)
                    .collect();
                replaced = edits.contains_key(&format!("{id}:{owner}"));
            }
            if !replaced
                && matches!(&frame.id, b"TXXX" | b"WXXX" | b"COMM" | b"USLT")
                && edits
                    .keys()
                    .any(|key| key.as_bytes().starts_with(&frame.id))
                && let Some((key, language)) = frame.described(self)?
                && let Some(edit) = edits.get(&key)
            {
                // The reader takes the first language of this description. A later tag can
                // repeat that language. Replace those copies too, keeping the other languages.
                replaced = true;
                if let Some(code) = language {
                    let first = languages.entry(key).or_insert(code);
                    if frame.id == *b"USLT" && edit.is_some() {
                        replaced = *first == code;
                    }
                }
            }
            if replaced {
                self.check(&frame)?;
            } else {
                kept.push(frame);
            }
        }
        self.frames = kept;
        self.uncredit(edits, v4)
    }

    /// Whether the list of musicians goes into the credits, as an `ID3v2.4` tag becomes one of
    /// `ID3v2.3`. A tag of that version that has one keeps it as it is.
    fn merges_musicians(&self, v4: bool) -> bool {
        self.v4 && !v4
    }

    /// Refuse to change or remove a frame that is marked as read-only.
    fn check(&self, frame: &Frame) -> Result<()> {
        if !frame.is_read_only(self) {
            return Ok(());
        }
        Err(Error::ReadOnly(if self.v4 {
            TagKind::Id3v24
        } else {
            TagKind::Id3v23
        }))
    }

    /// Take the people with an edited role or instrument out of the lists. Musicians are credits
    /// if [their list goes there](Self::merges_musicians).
    fn uncredit(&mut self, edits: &Edits, v4: bool) -> Result<()> {
        let named = |prefix| -> Vec<_> {
            let keys = edits.keys();
            keys.filter_map(|key| key.strip_prefix(prefix)).collect()
        };
        let (roles, instruments) = (named(CREDIT), named(MUSICIAN));
        if roles.is_empty() && instruments.is_empty() {
            return Ok(());
        }
        let mut frames = Vec::new();
        for frame in std::mem::take(&mut self.frames) {
            let musicians = !self.merges_musicians(v4) && frame.id == *MUSICIANS;
            let credits = if CREDITS.contains(&&frame.id) || frame.id == *MUSICIANS {
                frame.listed(self)?
            } else {
                Vec::new()
            };
            let mut kept = credits.clone();
            if musicians {
                kept.retain(|(text, _)| !instruments.contains(&text.as_str()));
            } else {
                kept.retain(|(text, _)| !roles.contains(&role(text)));
            }
            if kept.len() == credits.len() {
                frames.push(frame);
                continue;
            }
            self.check(&frame)?;
            let list = if musicians {
                Frame::list("TMCL", &kept, self)
            } else {
                Frame::credits(&kept, self)
            };
            if !kept.is_empty() {
                frames.push(list.ok_or(Error::Id3Layout)?);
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
        self.check(frame)?;
        let mut credits = frame.credited(self)?.unwrap_or_default();
        credits.extend(new);
        let frame = Frame::credits(&credits, self).ok_or(Error::Id3Layout)?;
        self.frames[position] = frame;
        Ok(())
    }

    fn insert(&mut self, edits: &Edits, languages: &Languages) -> Result<()> {
        let edits = edits
            .iter()
            .filter_map(|(id, text)| text.as_ref().map(|text| (id, text)))
            .filter(|(_, text)| !text.is_empty());
        let (credits, texts): (Vec<_>, Vec<_>) = edits.partition(|(id, _)| id.starts_with(CREDIT));
        let credits = credits.into_iter().flat_map(|(id, text)| {
            let names = text.split('\0');
            names.map(|name| (id[CREDIT.len()..].to_owned(), name.to_owned()))
        });
        self.credit(credits.collect())?;
        let mut frames = Vec::new();
        for (key, text) in texts {
            let frame = Frame::text(key, text, languages, self).ok_or(Error::Id3Layout)?;
            if !self.v4 && matches!(&frame.id, b"TDRC" | b"TDOR") {
                frames.extend(convert::date_parts(frame, text));
            } else {
                frames.push(frame);
            }
        }
        // Text comes before pictures so that readers find it early.
        self.frames.splice(0..0, frames);
        Ok(())
    }

    fn append_frames(&self, bytes: &mut Vec<u8>) -> Option<()> {
        for Frame { id, flags, body } in &self.frames {
            bytes.extend(id);
            bytes.extend(to_frame_len(body.len(), self.v4)?);
            bytes.extend(flags);
            bytes.extend(body);
        }
        Some(())
    }

    /// Fill the space the tags already had, or grow with padding for later edits.
    fn encode(&self) -> Option<Vec<u8>> {
        if self.frames.is_empty() {
            return Some(Vec::new());
        }
        let mut bytes = vec![0; HEADER];
        self.append_frames(&mut bytes)?;
        let len = if bytes.len() <= self.len {
            self.len
        } else {
            bytes.len() + PADDING
        };
        let [a, b, c, d] = to_synchsafe(len - HEADER)?;
        bytes.resize(len, 0);
        let version = if self.v4 { 4 } else { 3 };
        bytes[..HEADER].copy_from_slice(&[b'I', b'D', b'3', version, 0, self.flags, a, b, c, d]);
        Some(bytes)
    }
}
