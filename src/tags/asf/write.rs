//! Replace the header in the working copy. A change to a field replaces all its file-level
//! occurrences, even those written twice. Unrelated records keep their type and original bytes.

use std::{collections::BTreeMap, fs::File, io::Read, path::Path};

use super::{
    super::{pictures, plan::Edits, position},
    CONTENT, EXTENDED, EXTENSION, Error, FILE, Guid, HEADER, Header, LIBRARY, LIMIT, METADATA,
    Object, Result,
    attributes::{FIXED, PICTURE, attributes, picture_value, slots},
    damaged, guid,
};
use crate::tr_mark;

const DATA: Guid = guid(0x75b22636_668e_11cf_a6d9_00aa0062ce6c);
const SIGNATURE: Guid = guid(0x2211b3fc_bd23_11d2_b4b7_00a0c955fc6e);
const PADDING: Guid = guid(0x1806d474_cadf_4509_a4ba_9aabcb96aae8);

/// How much space a save leaves for padding at most. The header of a file that loses its pictures gets
/// smaller instead.
const MOST_PADDING: u64 = 1 << 16;

pub(super) fn large() -> Error {
    Error::UnsupportedFormat(tr_mark!(
        "This much Windows Media metadata is not supported"
    ))
}

pub(super) fn string(value: &str) -> Vec<u8> {
    value
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn short(n: usize) -> Result<[u8; 2]> {
    Ok(u16::try_from(n).map_err(|_| large())?.to_le_bytes())
}

/// A list begins with a word giving the number of records.
#[derive(Default)]
struct List {
    count: usize,
    records: Vec<u8>,
}

impl List {
    fn add(&mut self, kind: Guid, key: &str, data_type: u16, data: &[u8]) -> Result<()> {
        let name = string(key);
        // A BOOL is a DWORD in Extended Content Description and a WORD in both metadata objects.
        let data = if data_type == 2 && kind != EXTENDED {
            &data[..2]
        } else {
            data
        };
        let out = &mut self.records;
        if kind == EXTENDED {
            out.extend(short(name.len())?);
            out.extend(name);
            out.extend(data_type.to_le_bytes());
            out.extend(short(data.len())?);
        } else {
            out.extend([0; 4]); // no language or stream number
            out.extend(short(name.len())?);
            out.extend(data_type.to_le_bytes());
            out.extend(
                u32::try_from(data.len())
                    .map_err(|_| large())?
                    .to_le_bytes(),
            );
            out.extend(name);
        }
        out.extend(data);
        self.count += 1;
        Ok(())
    }

    fn put(self, objects: &mut Vec<Object>, kind: Guid) -> Result<()> {
        if self.count > 0 {
            let mut body = short(self.count)?.to_vec();
            body.extend(self.records);
            objects.push(Object { kind, body });
        }
        Ok(())
    }
}

/// Keep a numeric attribute numeric when that gives the exact text back. A track with leading
/// zeroes or a total needs a string, as does a number that used to be text.
fn encode(key: &str, value: &str, previous: Option<u16>) -> (u16, Vec<u8>) {
    let kind = previous.unwrap_or(match key {
        "WM/TrackNumber" | "WM/Track" | "WM/SharedUserRating" => 3,
        _ => 0,
    });
    if let Ok(number) = value.parse::<u64>()
        && number.to_string() == value
    {
        let bytes = number.to_le_bytes();
        match kind {
            2 if number <= 1 => return (2, bytes[..4].to_vec()),
            3 if u32::try_from(number).is_ok() => return (3, bytes[..4].to_vec()),
            4 => return (4, bytes.to_vec()),
            5 if u16::try_from(number).is_ok() => return (5, bytes[..2].to_vec()),
            _ => {}
        }
    }
    (0, string(value))
}

#[derive(Default)]
struct Tags {
    fixed: [Vec<u8>; 5],
    extended: List,
    metadata: List,
    library: List,
}

impl Tags {
    fn edited(
        header: &Header,
        edits: Option<&Edits>,
        pictures: Option<&pictures::List>,
    ) -> Result<Self> {
        let mut tags = Self::default();
        let mut types = BTreeMap::new();
        // Those that the edit knows, with the values that hold them.
        let mut stored = Vec::new();
        // Removing the entire tag still leaves attributes of particular streams and languages.
        let keep = |key: &str| {
            edits.is_some_and(|edits| !edits.iter().any(|(name, _)| name.eq_ignore_ascii_case(key)))
        };
        for object in header.all() {
            let list = match object.kind {
                CONTENT => {
                    for (i, slot) in slots(&object.body)?.into_iter().enumerate() {
                        if keep(FIXED[i]) {
                            tags.fixed[i] = slot.to_vec();
                        }
                    }
                    continue;
                }
                EXTENDED => &mut tags.extended,
                METADATA => &mut tags.metadata,
                LIBRARY => &mut tags.library,
                _ => continue,
            };
            for attribute in attributes(object)? {
                if let Some(list) = pictures
                    && let Some(picture) = attribute.picture()
                    && list.before.contains(&picture)
                {
                    stored.push((picture, attribute));
                } else if !attribute.file || keep(&attribute.key) {
                    list.records.extend(attribute.raw);
                    list.count += 1;
                } else {
                    types
                        .entry(attribute.key.to_ascii_uppercase())
                        .or_insert(attribute.kind);
                }
            }
        }
        for (key, values) in edits.into_iter().flatten() {
            for (i, value) in values.iter().enumerate() {
                let old = types.get(&key.to_ascii_uppercase()).copied();
                let (kind, data) = encode(key, value, old);
                if i > 0 || u16::try_from(data.len()).is_err() {
                    // Only the Metadata Library has room for long and repeated values.
                    tags.library.add(LIBRARY, key, kind, &data)?;
                } else if let Some(slot) =
                    FIXED.iter().position(|name| name.eq_ignore_ascii_case(key))
                {
                    tags.fixed[slot] = string(value);
                } else {
                    tags.extended.add(EXTENDED, key, kind, &data)?;
                }
            }
        }
        for (i, picture) in pictures.iter().flat_map(|list| &list.after).enumerate() {
            let same = stored.iter().find(|(own, _)| own == picture);
            let value = if let Some((_, attribute)) = same {
                attribute.data.to_vec()
            } else {
                let data = stored.iter();
                let data = data.map(|(own, attribute)| (own, attribute.picture_data(own.size())));
                picture_value(picture, picture.data(data)?)?
            };
            // The reader has those of the Metadata Library last, so that this keeps their order.
            if i == 0 && u16::try_from(value.len()).is_ok() {
                tags.extended.add(EXTENDED, PICTURE, 1, &value)?;
            } else {
                tags.library.add(LIBRARY, PICTURE, 1, &value)?;
            }
        }
        Ok(tags)
    }

    fn put(self, header: &mut Header) -> Result<()> {
        let keep =
            |o: &Object| !matches!(o.kind, CONTENT | EXTENDED | METADATA | LIBRARY | PADDING);
        header.main.retain(keep);
        header.extra.retain(keep);
        if self.fixed.iter().any(|slot| !slot.is_empty()) {
            let mut body = Vec::new();
            for slot in &self.fixed {
                body.extend(short(slot.len())?);
            }
            body.extend(self.fixed.into_iter().flatten());
            header.main.push(Object {
                kind: CONTENT,
                body,
            });
        }
        self.extended.put(&mut header.main, EXTENDED)?;
        self.metadata.put(&mut header.extra, METADATA)?;
        self.library.put(&mut header.extra, LIBRARY)?;
        let extension = header.main.iter_mut().find(|o| o.kind == EXTENSION);
        if let Some(extension) = extension {
            let size = length(&header.extra);
            extension.body[18..22]
                .copy_from_slice(&u32::try_from(size).map_err(|_| large())?.to_le_bytes());
            append(&mut extension.body, &header.extra);
            header.extra.clear();
        } else if !header.extra.is_empty() {
            return Err(Error::UnsupportedFormat(tr_mark!(
                "Windows Media without a header extension is not supported"
            )));
        }
        Ok(())
    }
}

fn length(objects: &[Object]) -> u64 {
    objects.iter().map(|o| 24 + o.body.len() as u64).sum()
}

fn append(bytes: &mut Vec<u8>, objects: &[Object]) {
    for object in objects {
        bytes.extend(object.kind);
        bytes.extend((24 + object.body.len() as u64).to_le_bytes());
        bytes.extend(&object.body);
    }
}

impl Header {
    fn check(&self, mut file: &File, size: u64) -> Result<()> {
        if self.all().any(|o| o.kind == SIGNATURE) {
            return Err(Error::UnsupportedFormat(tr_mark!(
                "Signed Windows Media is not supported"
            )));
        }
        for kind in [FILE, CONTENT, EXTENDED, METADATA, LIBRARY] {
            if self.all().filter(|o| o.kind == kind).count() > 1 {
                return Err(damaged());
            }
        }
        let properties = &self
            .main
            .iter()
            .find(|o| o.kind == FILE)
            .ok_or_else(damaged)?
            .body;
        if self.size > size || properties.len() < 80 || properties[64] & 1 != 0 {
            return Err(Error::UnsupportedFormat(tr_mark!(
                "Incomplete or broadcast Windows Media is not supported"
            )));
        }
        // Some taggers resize the header without updating File Size. Check the Data Object
        // at the current position instead. Its length includes the packet count and file ID.
        // Indexes can follow it.
        let mut start = [0; 24];
        file.read_exact(&mut start)?;
        let length = u64::from_le_bytes(start[16..].try_into().unwrap());
        if start[..16] != DATA || !(50..=size - self.size).contains(&length) {
            return Err(damaged());
        }
        Ok(())
    }

    fn bytes(mut self, file_size: u64) -> Result<Vec<u8>> {
        let mut size = 30 + length(&self.main);
        if size > LIMIT {
            return Err(large());
        }
        // Use the space left for padding. If the packets move, marker offsets stay valid
        // because they are relative to the Data Object (ASF specification, section 3.7).
        if (24..=MOST_PADDING).contains(&self.size.saturating_sub(size)) {
            let body = vec![0; usize::try_from(self.size - size - 24).unwrap()];
            self.main.push(Object {
                kind: PADDING,
                body,
            });
            size = self.size;
        }
        let properties = self
            .main
            .iter_mut()
            .find(|o| o.kind == FILE)
            .ok_or_else(damaged)?;
        let after = file_size - self.size + size;
        properties.body[16..24].copy_from_slice(&after.to_le_bytes());
        let mut bytes = HEADER.to_vec();
        bytes.extend(size.to_le_bytes());
        bytes.extend(
            u32::try_from(self.main.len())
                .map_err(|_| large())?
                .to_le_bytes(),
        );
        bytes.extend([1, 2]);
        append(&mut bytes, &self.main);
        Ok(bytes)
    }
}

pub(in crate::tags) fn save(
    path: &Path,
    edits: Option<&Edits>,
    pictures: Option<&pictures::List>,
) -> Result<()> {
    let file = File::options().read(true).write(true).open(path)?;
    let mut header = Header::read(&file)?;
    let size = file.metadata()?.len();
    header.check(&file, size)?;
    let old = header.size;
    Tags::edited(&header, edits, pictures)?.put(&mut header)?;
    let bytes = header.bytes(size)?;
    position::replace(&file, 0..old, &bytes)?;
    Ok(())
}
