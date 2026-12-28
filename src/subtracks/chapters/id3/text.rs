//! Text inside a chapter. Keep the positions of the few frames we can change and copy the
//! stretches between them verbatim, including pictures and frames with private formats.

use std::{collections::BTreeMap, ops::Range};

use lofty::{
    TextEncoding,
    config::{ParsingMode, WriteOptions},
    id3::v2::{FrameFlags, FrameId, Id3v2Version, TextInformationFrame},
};

use crate::{
    subtracks::put,
    tags::{Field, Fields, SEPARATOR},
};

pub(super) const IDS: [(&str, Field); 7] = [
    ("TIT2", Field::Title),
    ("TPE1", Field::Artist),
    ("TALB", Field::Album),
    ("TCON", Field::Genre),
    ("TRCK", Field::TrackNumber),
    ("TSRC", Field::Isrc),
    ("TCOM", Field::Composer),
];

struct Slot {
    field: Field,
    range: Range<usize>,
    status: u8,
}

pub(super) struct Frames<'a> {
    pub values: Fields,
    body: &'a [u8],
    slots: Vec<Slot>,
    padding: usize,
}

// ID3v2.4 uses only seven bits of each byte in a frame size.
fn length(size: [u8; 4], v4: bool) -> Option<usize> {
    if v4 {
        size.into_iter()
            .try_fold(0, |n, b| (b < 0x80).then_some(n << 7 | usize::from(b)))
    } else {
        usize::try_from(u32::from_be_bytes(size)).ok()
    }
}

fn size(len: usize, v4: bool) -> Option<[u8; 4]> {
    if v4 {
        let byte = |shift: u32| u8::try_from(len >> shift & 0x7f).ok();
        (len < 1 << 28).then_some([byte(21)?, byte(14)?, byte(7)?, byte(0)?])
    } else {
        Some(u32::try_from(len).ok()?.to_be_bytes())
    }
}

fn decode(
    values: &mut Fields,
    field: Field,
    id: FrameId<'_>,
    mut data: &[u8],
    v4: bool,
) -> Option<()> {
    if matches!(data.first(), Some(1 | 2)) && data.len().is_multiple_of(2) {
        return None; // A partial UTF-16 code unit after the encoding byte.
    }
    let frame = TextInformationFrame::parse(
        &mut data,
        ParsingMode::Strict,
        id,
        FrameFlags::default(),
        if v4 {
            Id3v2Version::V4
        } else {
            Id3v2Version::V3
        },
    )
    .ok()??;
    let text = frame.value.trim_end_matches('\0');
    if field == Field::TrackNumber {
        if text.contains('\0') {
            return None;
        }
        let (number, total) = text.split_once('/').unwrap_or((text, ""));
        put(values, field, number);
        put(values, Field::TrackTotal, total);
    } else {
        for value in text.split('\0').map(str::trim).filter(|s| !s.is_empty()) {
            values.entry(field).or_default().push(value.to_owned());
        }
    }
    Some(())
}

impl<'a> Frames<'a> {
    /// The subframes are a suffix of the body after the chapter or table header.
    pub fn read(body: &'a [u8], mut rest: &[u8], v4: bool) -> Option<Self> {
        let mut values = Fields::new();
        let mut slots = Vec::<Slot>::new();
        while rest.first().is_some_and(|&b| b != 0) {
            let (id, data) = rest.split_first_chunk::<4>()?;
            let (&len, data) = data.split_first_chunk()?;
            let (&[status, format], data) = data.split_first_chunk()?;
            let (data, next) = data.split_at_checked(length(len, v4)?)?;
            let name = str::from_utf8(id).ok()?;
            let id = FrameId::new(name).ok()?;
            if matches!(name, "CHAP" | "CTOC") {
                return None;
            }
            if let Some(&(_, field)) = IDS.iter().find(|&&(known, _)| known == name) {
                // A transformed frame (for instance compressed text) is not plain text.
                if format != 0 || slots.iter().any(|slot| slot.field == field) {
                    return None;
                }
                decode(&mut values, field, id, data, v4)?;
                slots.push(Slot {
                    field,
                    range: body.len() - rest.len()..body.len() - next.len(),
                    status,
                });
            }
            rest = next;
        }
        rest.iter().all(|&b| b == 0).then_some(Self {
            values,
            body,
            slots,
            padding: body.len() - rest.len(),
        })
    }

    /// Whether a new set of text frames can represent the entire contents.
    pub fn plain(&self, header: usize) -> bool {
        self.slots.iter().all(|slot| slot.status == 0)
            && header
                + self
                    .slots
                    .iter()
                    .map(|slot| slot.range.len())
                    .sum::<usize>()
                == self.padding
    }

    pub fn edit(&self, edits: &Fields, v4: bool) -> Option<Vec<u8>> {
        let mut changes = BTreeMap::new();
        for (id, field) in IDS {
            if let Some(text) = self.change(edits, field, v4) {
                changes.insert(field, (id, text));
            }
        }
        let mut result = Vec::new();
        let mut from = 0;
        for slot in &self.slots {
            if let Some((id, text)) = changes.remove(&slot.field) {
                let read_only = if v4 { 0x10 } else { 0x20 };
                if slot.status & read_only != 0 {
                    continue;
                }
                result.extend_from_slice(&self.body[from..slot.range.start]);
                append(&mut result, id, &text, slot.status, v4)?;
                from = slot.range.end;
            }
        }
        result.extend_from_slice(&self.body[from..self.padding]);
        for (id, text) in changes.into_values() {
            append(&mut result, id, &text, 0, v4)?;
        }
        result.extend_from_slice(&self.body[self.padding..]);
        Some(result)
    }

    fn change(&self, edits: &Fields, field: Field, v4: bool) -> Option<String> {
        let changed = |key| {
            edits.get(&key).filter(|values| {
                self.values.get(&key) != Some(*values) && !values.iter().any(|s| s.contains('\0'))
            })
        };
        if field != Field::TrackNumber {
            return Some(changed(field)?.join(if v4 { "\0" } else { SEPARATOR }));
        }
        // TRCK holds the number and total together. Clearing the number clears both.
        let number = changed(field);
        let total = changed(Field::TrackTotal);
        if number.is_none() && total.is_none() {
            return None;
        }
        let part = |key, new: Option<&Vec<String>>| {
            let values = new.or_else(|| self.values.get(&key));
            let value = values.and_then(|v| v.first()).cloned().unwrap_or_default();
            (!value.contains('/')).then_some(value)
        };
        let number = part(field, number)?;
        let total = part(Field::TrackTotal, total)?;
        Some(if number.is_empty() || total.is_empty() {
            number
        } else {
            format!("{number}/{total}")
        })
    }
}

fn append(out: &mut Vec<u8>, id: &str, text: &str, status: u8, v4: bool) -> Option<()> {
    if !text.is_empty() {
        let encoding = if v4 {
            TextEncoding::UTF8
        } else {
            TextEncoding::UTF16
        };
        let frame = TextInformationFrame::new(FrameId::new(id).ok()?, encoding, text);
        let body = frame.as_bytes(WriteOptions::default()).ok()?;
        out.extend_from_slice(id.as_bytes());
        out.extend(size(body.len(), v4)?);
        out.extend([status, 0]);
        out.extend(body);
    }
    Some(())
}
