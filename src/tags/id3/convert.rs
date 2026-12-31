//! Translate frame headers and the contents whose layout depends on the version.

use super::{
    Error, Frame, Result, Tag, UNSYNCHRONIZED, Version, leading_text, synchronize, synchsafe,
    to_synchsafe,
};
use crate::tags::iso_date;
use lofty::{
    id3::v2::{decompress, hour_and_minute, month_and_day, upgrade_v2, upgrade_v2_picture},
    tag::items::Timestamp,
};
use std::fmt::Write;

mod text;

/// Expand v2.2 into v2.3 frames first so the same date and credit conversions apply.
pub(super) fn v2_frames(mut rest: &[u8]) -> Option<Vec<Frame>> {
    let mut frames = Vec::new();
    while rest.first().is_some_and(|&byte| byte != 0) {
        let (&short, data) = rest.split_first_chunk()?;
        let (&[high, middle, low], data) = data.split_first_chunk()?;
        let (body, next) =
            data.split_at_checked(u32::from_be_bytes([0, high, middle, low]) as usize)?;
        let id = expand(short);
        let body = match (&id, body) {
            (b"APIC", [enc, a, b, c, rest @ ..]) => {
                let mime = upgrade_v2_picture([*a, *b, *c]);
                [&[*enc], mime.as_bytes(), &[0], rest].concat()
            }
            (b"LINK", [a, b, c, rest @ ..]) => [expand([*a, *b, *c]).as_slice(), rest].concat(),
            _ => body.to_vec(),
        };
        frames.push(Frame {
            id,
            flags: [0; 2],
            body,
        });
        rest = next;
    }
    rest.iter().all(|&byte| byte == 0).then_some(frames)
}

pub(super) fn expand(id: [u8; 3]) -> [u8; 4] {
    match &id {
        b"TYE" => *b"TYER",
        b"TOR" => *b"TORY",
        b"TDA" => *b"TDAT",
        b"TIM" => *b"TIME",
        b"TRD" => *b"TRDA",
        b"TSI" => *b"TSIZ",
        b"IPL" => *b"IPLS",
        b"EQU" => *b"EQUA",
        b"RVA" => *b"RVAD",
        b"LNK" => *b"LINK",
        b"TKW" => *b"TKWD",
        // X is reserved for experimental frames. Keep the entire old ID and payload.
        &[a, b, c] => std::str::from_utf8(&id)
            .ok()
            .and_then(upgrade_v2)
            .and_then(|name| name.as_bytes().try_into().ok())
            .unwrap_or([b'X', a, b, c]),
    }
}

struct Extras {
    group: Option<u8>,
    encryption: Option<u8>,
    compressed: Option<usize>,
}

impl Extras {
    fn read(data: &mut &[u8], flags: u8, v4: bool) -> Option<Self> {
        fn byte(data: &mut &[u8]) -> Option<u8> {
            let (&value, rest) = data.split_first()?;
            *data = rest;
            Some(value)
        }
        fn size(data: &mut &[u8]) -> Option<[u8; 4]> {
            let (&value, rest) = data.split_first_chunk()?;
            *data = rest;
            Some(value)
        }
        // Additions follow their flag bits from high to low. The v2.4 length indicator
        // is independent of compression and also uses a synchsafe integer.
        let (group, encryption, compressed);
        if v4 {
            group = if flags & 0x40 != 0 {
                Some(byte(data)?)
            } else {
                None
            };
            encryption = if flags & 4 != 0 {
                Some(byte(data)?)
            } else {
                None
            };
            compressed = if flags & 9 != 0 {
                let len = synchsafe(size(data)?)?;
                (flags & 8 != 0).then_some(len)
            } else {
                None
            };
        } else {
            compressed = if flags & 0x80 != 0 {
                Some(u32::from_be_bytes(size(data)?) as usize)
            } else {
                None
            };
            encryption = if flags & 0x40 != 0 {
                Some(byte(data)?)
            } else {
                None
            };
            group = if flags & 0x20 != 0 {
                Some(byte(data)?)
            } else {
                None
            };
        }
        Some(Self {
            group,
            encryption,
            compressed,
        })
    }

    fn attach(&self, frame: &mut Frame, v4: bool) -> Option<()> {
        let mut prefix = Vec::new();
        if v4 {
            prefix.extend(self.group);
            prefix.extend(self.encryption);
            if let Some(size) = self.compressed {
                prefix.extend(to_synchsafe(size)?);
            }
        } else {
            if let Some(size) = self.compressed {
                prefix.extend(u32::try_from(size).ok()?.to_be_bytes());
            }
            prefix.extend(self.encryption);
            prefix.extend(self.group);
        }
        for (present, v3_flag, v4_flag) in [
            (self.group.is_some(), 0x20, 0x40),
            (self.encryption.is_some(), 0x40, 4),
            (self.compressed.is_some(), 0x80, 9),
        ] {
            if present {
                frame.flags[1] |= if v4 { v4_flag } else { v3_flag };
            }
        }
        frame.body.splice(..0, prefix);
        Some(())
    }
}

impl Frame {
    fn unpack(&self, tag: &Tag) -> Result<(Extras, Vec<u8>)> {
        let flags = self.flags[1];
        let plain;
        let mut data = if tag.v4 && (tag.flags & UNSYNCHRONIZED != 0 || flags & 2 != 0) {
            plain = synchronize(&self.body);
            plain.as_slice()
        } else {
            self.body.as_slice()
        };
        let extras = Extras::read(&mut data, flags, tag.v4).ok_or(Error::Id3Layout)?;
        Ok((extras, data.to_vec()))
    }

    pub(super) fn content(&self, tag: &Tag) -> Result<Vec<u8>> {
        let (extras, data) = self.unpack(tag)?;
        if extras.encryption.is_some() || extras.compressed.is_some() {
            return Err(Error::Id3Layout);
        }
        Ok(data)
    }

    /// The same, also for a compressed frame, unless that is one that the reader skips for its size.
    pub(super) fn decompressed(&self, tag: &Tag) -> Option<Vec<u8>> {
        let (extras, data) = self.unpack(tag).ok()?;
        if extras.encryption.is_some() {
            return None;
        }
        if extras.compressed.is_none() {
            return Some(data);
        }
        let size = data.len().try_into().ok()?;
        decompress(data.as_slice(), size).ok()?
    }

    fn convert(mut self, source: &Tag, v4: bool, depth: usize) -> Result<Vec<Self>> {
        let (extras, body) = self.unpack(source)?;
        self.body = body;
        let status = self.flags[0];
        self.flags = [
            if source.v4 == v4 {
                status
            } else if v4 {
                (status & 0xe0) >> 1
            } else {
                (status & 0x70) << 1
            },
            0,
        ];
        let mut frames = if extras.encryption.is_some() || extras.compressed.is_some() {
            vec![self]
        } else if matches!(&self.id, b"CHAP" | b"CTOC") {
            self.chapter(source.v4, v4, depth)?;
            vec![self]
        } else if !v4
            && matches!(&self.id, b"TDRC" | b"TDOR")
            && let Some(value) = self.value()
        {
            date_parts(self, &value)
        } else {
            self.id = match (&self.id, v4) {
                (b"TYER", true) => *b"TDRC",
                (b"TORY", true) => *b"TDOR",
                (b"IPLS", true) => *b"TIPL",
                (b"TMCL" | b"TIPL", false) => *b"IPLS",
                _ => self.id,
            };
            text::convert(&mut self, v4);
            vec![self]
        };
        for frame in &mut frames {
            extras.attach(frame, v4).ok_or(Error::Id3Layout)?;
        }
        Ok(frames)
    }

    fn chapter(&mut self, source: bool, v4: bool, depth: usize) -> Result<()> {
        if depth >= 16 {
            return Err(Error::Id3Layout);
        }
        let end = |data: &[u8]| {
            data.iter()
                .position(|&b| b == 0)
                .map(|pos| pos + 1)
                .ok_or(Error::Id3Layout)
        };
        let mut pos = end(&self.body)?;
        if self.id == *b"CHAP" {
            pos += 16;
        } else {
            let children = *self.body.get(pos + 1).ok_or(Error::Id3Layout)?;
            pos += 2;
            for _ in 0..children {
                pos += end(&self.body[pos..])?;
            }
        }
        let data = self.body.get(pos..).ok_or(Error::Id3Layout)?;
        let mut nested = Tag::new(source);
        nested.frames = Tag::frames(data, source, 0).ok_or(Error::Id3Layout)?;
        nested.convert(v4, depth + 1)?;
        self.body.truncate(pos);
        nested.append_frames(&mut self.body).ok_or(Error::Id3Layout)
    }

    fn value(&self) -> Option<String> {
        let (&encoding, data) = self.body.split_first()?;
        leading_text(encoding, data)
    }
}

/// Keep every complete part through the minute. An invalid year stays as text.
pub(super) fn date_parts(mut frame: Frame, value: &str) -> Vec<Frame> {
    let original = frame.id == *b"TDOR";
    frame.id = if original { *b"TORY" } else { *b"TYER" };
    let value = iso_date(value.trim()).replace(' ', "T");
    let Some(date) = value
        .parse::<Timestamp>()
        .ok()
        .or_else(|| value.get(..4)?.parse().ok())
    else {
        text::convert(&mut frame, false);
        return vec![frame];
    };
    let part = |id, text: String| Frame {
        id,
        flags: frame.flags,
        body: [vec![0], text.into_bytes()].concat(),
    };
    let mut frames = vec![part(frame.id, format!("{:04}", date.year))];
    if !original && let (Some(day), Some(month)) = (date.day, date.month) {
        frames.push(part(*b"TDAT", format!("{day:02}{month:02}")));
        if let (Some(hour), Some(minute)) = (date.hour, date.minute) {
            frames.push(part(*b"TIME", format!("{hour:02}{minute:02}")));
        }
    }
    frames
}

impl Tag {
    fn convert(&mut self, v4: bool, depth: usize) -> Result<()> {
        // An `ID3v2.4` tag can still have parts of a date from before. In `ID3v2.3`, they would change
        // the date.
        let has_date = |frame: &Frame| matches!(&frame.id, b"TDRC" | b"TYER");
        if self.v4 && !v4 && self.frames.iter().any(has_date) {
            self.frames
                .retain(|frame| !matches!(&frame.id, b"TDAT" | b"TIME"));
        }
        let mut frames = Vec::new();
        for frame in std::mem::take(&mut self.frames) {
            frames.extend(frame.convert(self, v4, depth)?);
        }
        self.v4 = v4;
        self.flags &= !UNSYNCHRONIZED;
        self.frames = frames;
        if v4 {
            self.join_date();
        } else {
            self.join_credits()?;
        }
        Ok(())
    }

    fn join_date(&mut self) {
        let read = |id: &[u8; 4]| {
            let frame = self.frames.iter().find(|f| f.id == *id)?;
            let data = frame.content(self).ok()?;
            let (&encoding, bytes) = data.split_first()?;
            Some((encoding, leading_text(encoding, bytes)?))
        };
        let Some((encoding, year)) = read(b"TDRC") else {
            return;
        };
        let date = read(b"TDAT").and_then(|(_, date)| month_and_day(&date));
        let Some((month, day)) = date else { return };
        let year = year.trim_start().get(..4);
        let Some(year) = year.filter(|year| year.parse::<Timestamp>().is_ok()) else {
            return;
        };
        let mut value = format!("{year}-{month:02}-{day:02}");
        let time = read(b"TIME").and_then(|(_, time)| hour_and_minute(&time));
        if let Some((hour, minute)) = time {
            let _ = write!(value, "T{hour:02}:{minute:02}");
        }
        let mut flags = 0;
        for id in [Some(b"TDAT"), time.map(|_| b"TIME")].into_iter().flatten() {
            if let Some(pos) = self.frames.iter().position(|f| f.id == *id) {
                flags |= self.frames.remove(pos).flags[0];
            }
        }
        if let Some(frame) = self.frames.iter_mut().find(|f| f.id == *b"TDRC") {
            frame.flags[0] |= flags;
            frame.body.truncate(usize::from(frame.flags[1] & 0x40 != 0));
            frame.body.extend(text::encoded(encoding, &value));
        }
    }

    fn join_credits(&mut self) -> Result<()> {
        if self.frames.iter().filter(|f| f.id == *b"IPLS").count() < 2 {
            return Ok(());
        }
        let mut credits = Vec::new();
        let mut flags = 0;
        let mut kept = Vec::new();
        for frame in std::mem::take(&mut self.frames) {
            if let Some(list) = frame.credited(self).ok().flatten() {
                flags |= frame.flags[0];
                credits.extend(list);
            } else {
                kept.push(frame);
            }
        }
        if !credits.is_empty() {
            let mut frame = Frame::credits(&credits, self).ok_or(Error::Id3Layout)?;
            frame.flags[0] = flags;
            kept.push(frame);
        }
        self.frames = kept;
        Ok(())
    }

    pub(super) fn merge(mut tags: Vec<Tag>, version: Version) -> Result<Self> {
        let v4 = version == Version::V4;
        if tags.is_empty() {
            return Ok(Self::new(v4));
        }
        let several = tags.len() > 1;
        // Compare frames under their modern IDs before a downgrade can combine people
        // or split a date across several frames.
        for tag in &mut tags {
            let target = several || v4;
            if tag.v4 != target {
                tag.convert(target, 0)?;
            } else if several && tag.flags & UNSYNCHRONIZED != 0 {
                // A flag in one header must not unsynchronize frames from a different tag.
                tag.flags &= !UNSYNCHRONIZED;
                for frame in &mut tag.frames {
                    frame.flags[1] |= 2;
                }
            }
        }
        let mut tags = tags.into_iter();
        let mut first = tags.next().unwrap();
        for later in tags {
            first.len += later.len;
            first.flags |= later.flags;
            let prior = first.frames.len();
            for frame in later.frames {
                if !first.frames[..prior]
                    .iter()
                    .any(|old| old.conflicts(&frame, &first))
                {
                    first.frames.push(frame);
                }
            }
        }
        if first.v4 != v4 {
            first.convert(v4, 0)?;
        }
        Ok(first)
    }
}

impl Frame {
    /// Match Lofty's `FrameList::position`. Most text and URL frames compare by ID, described
    /// frames also by language or description, and opaque data by the complete frame.
    fn conflicts(&self, other: &Self, tag: &Tag) -> bool {
        // A file can have a picture twice.
        if self.id != other.id || self.id == *b"APIC" {
            return false;
        }
        if self.flags == other.flags && self.body == other.body {
            return true;
        }
        // Lofty skips zero-length frames and reads encrypted ones as binary. Neither
        // should hide the only readable text in a later tag.
        if self.body.is_empty()
            || other.body.is_empty()
            || (self.flags[1] | other.flags[1]) & 4 != 0
        {
            return false;
        }
        match &self.id {
            b"WCOM" | b"WOAR" => self
                .content(tag)
                .is_ok_and(|url| other.content(tag).is_ok_and(|later| later == url)),
            b"COMM" | b"USLT" | b"TXXX" | b"WXXX" => self
                .described(tag)
                .ok()
                .flatten()
                .is_some_and(|key| other.described(tag).ok().flatten() == Some(key)),
            b"UFID" | b"POPM" | b"RVA2" | b"CHAP" | b"CTOC" => {
                let owner = |frame: &Self| {
                    let bytes = frame.content(tag).ok()?;
                    let end = bytes.iter().position(|&b| b == 0)?;
                    Some(bytes[..end].to_vec())
                };
                owner(self).is_some_and(|id| owner(other) == Some(id))
            }
            b"TDEN" | b"TDOR" | b"TDRC" | b"TDRL" | b"TDTG" | b"TIPL" | b"TMCL" => false,
            b"MCDI"
            | b"ETCO"
            | b"MLLT"
            | b"SYTC"
            | b"RVRB"
            | b"PCNT"
            | b"RBUF"
            | b"POSS"
            | b"OWNE"
            | b"SEEK"
            | b"ASPI"
            | [b'T' | b'W', ..]
            | b"GRP1"
            | b"MVNM"
            | b"MVIN" => true,
            _ => false,
        }
    }
}
