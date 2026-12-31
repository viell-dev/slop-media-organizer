//! EBML, the building blocks of Matroska files. An element has an ID, a size and that many bytes of
//! content, which are other elements in many cases. IDs and sizes are numbers of a variable length:
//! the zero bits at their start say how many bytes follow the first one.

use std::io::{self, Read, Seek, SeekFrom};

/// The IDs of the elements that matter here, with the bits that say how long each is.
pub(super) mod id {
    pub const HEADER: u32 = 0x1a45_dfa3;
    /// The name of the kind of file.
    pub const NAME: u32 = 0x4282;
    pub const VOID: u32 = 0xec;
    pub const CRC: u32 = 0xbf;

    pub const SEGMENT: u32 = 0x1853_8067;
    pub const SEEK_HEAD: u32 = 0x114d_9b74;
    pub const INFO: u32 = 0x1549_a966;
    pub const TRACKS: u32 = 0x1654_ae6b;
    pub const CLUSTER: u32 = 0x1f43_b675;
    pub const CUES: u32 = 0x1c53_bb6b;
    pub const CHAPTERS: u32 = 0x1043_a770;
    pub const ATTACHMENTS: u32 = 0x1941_a469;
    pub const TAGS: u32 = 0x1254_c367;

    pub const SEEK: u32 = 0x4dbb;
    pub const SEEK_ID: u32 = 0x53ab;
    pub const SEEK_POSITION: u32 = 0x53ac;

    pub const TITLE: u32 = 0x7ba9;

    pub const TRACK: u32 = 0xae;
    pub const TRACK_TYPE: u32 = 0x83;
    pub const CODEC: u32 = 0x86;
    pub const AUDIO: u32 = 0xe1;
    pub const BIT_DEPTH: u32 = 0x6264;

    pub const TAG: u32 = 0x7373;
    pub const TARGETS: u32 = 0x63c0;
    pub const TARGET_LEVEL: u32 = 0x68ca;
    pub const TARGET_TYPE: u32 = 0x63ca;
    /// A track, an edition, a chapter and an attachment that a tag can be about.
    pub const TARGET_PARTS: [u32; 4] = [0x63c5, 0x63c9, 0x63c4, TAG_ATTACHMENT_UID];
    pub const SIMPLE_TAG: u32 = 0x67c8;
    pub const TAG_NAME: u32 = 0x45a3;
    pub const TAG_LANGUAGE: u32 = 0x447a;
    pub const TAG_LANGUAGE_BCP47: u32 = 0x447b;
    pub const TAG_DEFAULT: u32 = 0x4484;
    pub const TAG_STRING: u32 = 0x4487;
    pub const TAG_BINARY: u32 = 0x4485;

    pub const ATTACHED_FILE: u32 = 0x61a7;
    pub const FILE_DESCRIPTION: u32 = 0x467e;
    pub const FILE_UID: u32 = 0x46ae;
    pub const ATTACHMENT_LINK: u32 = 0x7446;
    pub const TAG_ATTACHMENT_UID: u32 = 0x63c6;
    pub const FILE_NAME: u32 = 0x466e;
    pub const FILE_TYPE: u32 = 0x4660;
    pub const FILE_DATA: u32 = 0x465c;
}

/// An ID and a size take at most this many bytes.
const LONGEST: usize = 12;

/// The most parts that are taken from an element at once. No real file has nearly as many.
const MOST_PARTS: usize = 1 << 20;

/// An element in a file, by where it and its content start and where it ends.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Element {
    pub id: u32,
    pub start: u64,
    pub content: u64,
    /// `None` if the file does not say, as in a recording that was written while it was sent.
    pub end: Option<u64>,
}

impl Element {
    /// How many bytes the size takes.
    pub fn size_width(&self) -> usize {
        let id = usize::try_from(self.id.bit_width()).unwrap_or_default();
        usize::try_from(self.content - self.start).unwrap_or_default() - id.div_ceil(8)
    }
}

fn damaged() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "an element is damaged")
}

/// The number at the start of some bytes with all its bits, and how many bytes it takes.
fn number(bytes: &[u8]) -> Option<(u64, usize)> {
    let width = usize::try_from(bytes.first()?.leading_zeros()).ok()? + 1;
    let bytes = bytes.get(..width)?;
    let number = bytes
        .iter()
        .fold(0, |sum, byte| sum << 8 | u64::from(*byte));
    // With nine bytes, there would be no bit left for the length.
    (width <= 8).then_some((number, width))
}

/// The ID and the size at the start of some bytes, and how many bytes both take. The size is `None`
/// if the file does not say.
fn start(bytes: &[u8]) -> Option<(u32, Option<u64>, usize)> {
    let (id, first) = number(bytes)?;
    let (size, second) = number(&bytes[first..])?;
    let most = (1 << (7 * second)) - 1;
    let size = size & most;
    Some((
        u32::try_from(id).ok()?,
        (size != most).then_some(size),
        first + second,
    ))
}

/// Read the start of the element that is at a position in a file.
pub(super) fn element(reader: &mut (impl Read + Seek), position: u64) -> io::Result<Element> {
    go(reader, position)?;
    let mut bytes = Vec::with_capacity(LONGEST);
    reader.take(LONGEST as u64).read_to_end(&mut bytes)?;
    let (id, size, length) = start(&bytes).ok_or_else(damaged)?;
    let content = position + length as u64;
    let end = size.map(|size| content.checked_add(size).ok_or_else(damaged));
    Ok(Element {
        id,
        start: position,
        content,
        end: end.transpose()?,
    })
}

/// Visit the children of an element without loading it. Each must fit in its parent.
pub(super) fn visit<R: Read + Seek>(
    reader: &mut R,
    parent: &Element,
    mut child: impl FnMut(&mut R, &Element) -> io::Result<()>,
) -> io::Result<()> {
    let end = parent.end.ok_or_else(damaged)?;
    let mut next = parent.content;
    while next < end {
        let part = element(reader, next)?;
        next = part.end.filter(|&own| own <= end).ok_or_else(damaged)?;
        child(reader, &part)?;
    }
    Ok(())
}

/// Go to a position. What was read ahead stays if the position is close, which saves a request to a
/// network drive for most elements.
fn go(reader: &mut (impl Read + Seek), position: u64) -> io::Result<()> {
    let now = reader.stream_position()?;
    if let Ok(delta) = i64::try_from(i128::from(position) - i128::from(now)) {
        reader.seek_relative(delta)?;
    } else {
        reader.seek(SeekFrom::Start(position))?;
    }
    Ok(())
}

/// Read the content of an element, unless it is larger than anything of its kind.
pub(super) fn content(
    reader: &mut (impl Read + Seek),
    element: &Element,
    most: u64,
) -> io::Result<Vec<u8>> {
    let size = element.end.map(|end| end - element.content);
    let size = size.filter(|size| *size <= most).ok_or_else(damaged)?;
    go(reader, element.content)?;
    let mut bytes = Vec::new();
    if reader.take(size).read_to_end(&mut bytes)? as u64 != size {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(bytes)
}

/// An element that was read as a part of another one.
#[derive(Clone, Copy)]
pub(super) struct Part<'a> {
    pub id: u32,
    pub content: &'a [u8],
    /// The same with the ID and the size.
    pub whole: &'a [u8],
}

impl Part<'_> {
    /// The number that the content is.
    pub fn number(&self) -> Option<u64> {
        let bytes = Some(self.content).filter(|bytes| bytes.len() <= 8)?;
        Some(
            bytes
                .iter()
                .fold(0, |sum, byte| sum << 8 | u64::from(*byte)),
        )
    }

    /// The text that the content is. Zeros can fill the rest.
    pub fn text(&self) -> String {
        text(self.content)
    }
}

pub(super) fn text(bytes: &[u8]) -> String {
    let text = bytes.split(|byte| *byte == 0).next();
    String::from_utf8_lossy(text.unwrap_or_default()).into_owned()
}

/// The elements in the content of another one.
pub(super) fn parts(mut rest: &[u8]) -> io::Result<Vec<Part<'_>>> {
    let mut parts = Vec::new();
    while !rest.is_empty() {
        let (id, size, first) = start(rest).ok_or_else(damaged)?;
        let size = size.and_then(|size| usize::try_from(size).ok());
        let end = size.and_then(|size| first.checked_add(size));
        let end = end.filter(|end| *end <= rest.len() && parts.len() < MOST_PARTS);
        let end = end.ok_or_else(damaged)?;
        let (whole, after) = rest.split_at(end);
        parts.push(Part {
            id,
            content: &whole[first..],
            whole,
        });
        rest = after;
    }
    Ok(parts)
}

/// A size in so many bytes, if it fits. All bits set would mean that the size is not known.
pub(super) fn size(size: u64, width: usize) -> Option<Vec<u8>> {
    let most = (1_u64 << (7 * width)) - 1;
    let bytes = (size | 1 << (7 * width)).to_be_bytes();
    (size < most).then(|| bytes[8 - width..].to_vec())
}

fn id_bytes(id: u32) -> Vec<u8> {
    let bytes = id.to_be_bytes();
    bytes.into_iter().skip_while(|byte| *byte == 0).collect()
}

/// An element with this content.
pub(super) fn build(id: u32, content: &[u8]) -> Vec<u8> {
    let length = content.len() as u64;
    let mut bytes = id_bytes(id);
    bytes.extend(
        (1..=8)
            .find_map(|width| size(length, width))
            .unwrap_or_default(),
    );
    bytes.extend(content);
    bytes
}

/// The same element with one byte more, as its size can take more bytes than it needs.
pub(super) fn stretched(element: &[u8]) -> Option<Vec<u8>> {
    let (id, length, first) = start(element)?;
    let mut bytes = id_bytes(id);
    let width = first - bytes.len() + 1;
    bytes.extend((width <= 8).then(|| size(length?, width)).flatten()?);
    bytes.extend(&element[first..]);
    Some(bytes)
}

/// The start of an element that only fills so many bytes, of which there must be at least two. The
/// rest are zeros.
pub(super) fn void(length: u64) -> Option<Vec<u8>> {
    let mut sizes = (1..=8).filter_map(|width| {
        let content = length.checked_sub(1 + width as u64)?;
        size(content, width)
    });
    let size = sizes.next()?;
    Some([id_bytes(id::VOID), size].concat())
}

/// A number in as few bytes as it needs, or in more.
pub(super) fn number_bytes(number: u64, width: usize) -> Vec<u8> {
    let needed = usize::try_from(number.bit_width()).unwrap_or_default();
    let width = needed.div_ceil(8).max(width).max(1);
    number.to_be_bytes()[8 - width..].to_vec()
}

/// The element with the checksum of the elements that follow it.
pub(super) fn checksum(rest: &[u8]) -> Vec<u8> {
    build(id::CRC, &crate::tags::crc32(rest).to_le_bytes())
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn sizes_take_as_few_bytes_as_they_need() {
        for (length, width) in [(0, 1), (126, 1), (127, 2), (16_382, 2), (16_383, 3)] {
            let bytes = build(id::TITLE, &vec![b'x'; length]);
            assert_eq!(bytes.len(), 2 + width + length);
            let element = element(&mut Cursor::new(&bytes), 0).unwrap();
            assert_eq!((element.id, element.size_width()), (id::TITLE, width));
            assert_eq!(element.end, Some(bytes.len() as u64));
            let longer = stretched(&bytes).unwrap();
            assert_eq!(longer.len(), bytes.len() + 1);
            assert_eq!(parts(&longer).unwrap()[0].content.len(), length);
        }
    }

    #[test]
    fn a_filler_can_have_any_length_from_two_bytes_on() {
        assert!(void(0).is_none() && void(1).is_none());
        for length in (2..300).chain([16_384, 16_385, 16_386, 2_097_153]) {
            let mut bytes = void(length).unwrap();
            bytes.resize(usize::try_from(length).unwrap(), 0);
            let parts = parts(&bytes).unwrap();
            assert_eq!(parts.len(), 1);
            assert_eq!(parts[0].id, id::VOID);
        }
    }

    #[test]
    fn a_size_can_be_unknown() {
        for unknown in [
            &b"\x1f\x43\xb6\x75\xff"[..],
            b"\x1f\x43\xb6\x75\x01\xff\xff\xff\xff\xff\xff\xff",
        ] {
            let element = element(&mut Cursor::new(unknown), 0).unwrap();
            assert_eq!((element.id, element.end), (id::CLUSTER, None));
            assert!(parts(unknown).is_err(), "only a few elements can have none");
        }
    }

    #[test]
    fn damage_is_an_error() {
        for bytes in [
            &b"\0"[..],
            b"\x7b",
            b"\x7b\xa9",
            b"\x7b\xa9\x85abc",
            b"\xec\0\0",
        ] {
            assert!(parts(bytes).is_err(), "{bytes:?}");
        }
        assert!(element(&mut Cursor::new(b"\x7b"), 0).is_err());
        let huge = b"\x7b\xa9\x01\xff\xff\xff\xff\xff\xff\xf0";
        let huge = element(&mut Cursor::new(huge), 0).unwrap();
        assert!(content(&mut Cursor::new(b""), &huge, 1 << 20).is_err());
    }

    #[test]
    fn the_checksum_is_the_usual_one() {
        assert_eq!(checksum(b"123456789"), b"\xbf\x84\x26\x39\xf4\xcb");
    }

    #[test]
    fn numbers_can_take_more_bytes() {
        assert_eq!(number_bytes(0, 0), [0]);
        assert_eq!(number_bytes(256, 0), [1, 0]);
        assert_eq!(number_bytes(256, 4), [0, 0, 1, 0]);
    }
}
