//! The five slots in Content Description, and the named attributes in the other three objects.

use lofty::picture::{MimeType, Picture, PictureType};

use super::{
    super::{
        ItemContent::{Description, Value},
        binary,
        pictures::Picture as Listed,
    },
    CONTENT, EXTENDED, Header, LIBRARY, METADATA, Object, Result, Tag, array, damaged, take, word,
    write::{large, string},
};

pub(super) const PICTURE: &str = "WM/Picture";

pub(in crate::tags) const FIXED: [&str; 5] =
    ["Title", "Author", "Copyright", "Description", "Rating"];

/// The lengths precede all five strings. An empty slot can have length zero or just a terminator.
pub(super) fn slots(mut body: &[u8]) -> Result<[&[u8]; 5]> {
    let mut lengths = take(&mut body, 10)?;
    let mut slots = [&[][..]; 5];
    for slot in &mut slots {
        *slot = take(&mut body, word(&mut lengths)?)?;
    }
    if !body.is_empty() {
        return Err(damaged());
    }
    Ok(slots)
}

fn text(bytes: &[u8]) -> Result<String> {
    let (pairs, rest) = bytes.as_chunks::<2>();
    if !rest.is_empty() {
        return Err(damaged());
    }
    let units = pairs.iter().copied().map(u16::from_le_bytes);
    let mut value = char::decode_utf16(units)
        .collect::<std::result::Result<String, _>>()
        .map_err(|_| damaged())?;
    while value.ends_with('\0') {
        value.pop();
    }
    Ok(value)
}

pub(super) struct Attribute<'a> {
    pub key: String,
    pub file: bool,
    pub raw: &'a [u8],
    pub kind: u16,
    pub data: &'a [u8],
}

pub(super) fn attributes(object: &Object) -> Result<Vec<Attribute<'_>>> {
    let mut input = object.body.as_slice();
    let mut attributes = Vec::new();
    for _ in 0..word(&mut input)? {
        let start = input;
        let (file, name, kind, length) = if object.kind == EXTENDED {
            let length = word(&mut input)?;
            let name = take(&mut input, length)?;
            (
                true,
                name,
                u16::from_le_bytes(array(&mut input)?),
                word(&mut input)?,
            )
        } else {
            // Metadata and Metadata Library add a language (reserved in Metadata) and stream
            // number. A value for a particular language or stream stays with that stream.
            let file = take(&mut input, 4)? == [0; 4];
            let length = word(&mut input)?;
            let kind = u16::from_le_bytes(array(&mut input)?);
            let size = u32::from_le_bytes(array(&mut input)?) as usize;
            (file, take(&mut input, length)?, kind, size)
        };
        let data = take(&mut input, length)?;
        attributes.push(Attribute {
            key: text(name)?,
            file,
            kind,
            data,
            raw: &start[..start.len() - input.len()],
        });
    }
    if !input.is_empty() {
        return Err(damaged());
    }
    Ok(attributes)
}

impl Attribute<'_> {
    /// The picture that it holds for the whole file, if it is one that the app can read.
    pub(super) fn picture(&self) -> Option<Listed> {
        let named = self.file && self.kind == 1 && self.key.eq_ignore_ascii_case(PICTURE);
        let picture = named.then(|| picture(self.data, true).ok()).flatten()?;
        Some(Listed::of(&picture))
    }

    /// The bytes behind what describes the picture.
    pub(super) fn picture_data(&self, size: usize) -> &[u8] {
        &self.data[self.data.len() - size..]
    }

    fn value(&self) -> Option<String> {
        let data = self.data;
        match (self.kind, data.len()) {
            (0, _) => text(data).ok(),
            (2, 2 | 4) => Some(u8::from(data.iter().any(|&b| b != 0)).to_string()),
            (3, 4) => Some(u32::from_le_bytes(data.try_into().unwrap()).to_string()),
            (4, 8) => Some(u64::from_le_bytes(data.try_into().unwrap()).to_string()),
            (5, 2) => Some(u16::from_le_bytes(data.try_into().unwrap()).to_string()),
            _ => None,
        }
    }
}

/// The value of an attribute for a picture.
pub(super) fn picture_value(picture: &Listed, data: &[u8]) -> Result<Vec<u8>> {
    let size = u32::try_from(data.len()).map_err(|_| large())?;
    let mut value = vec![picture.kind.code()];
    value.extend(size.to_le_bytes());
    value.extend(string(picture.mime()));
    value.extend(string(&picture.description));
    value.extend(data);
    Ok(value)
}

fn picture(mut data: &[u8], art: bool) -> Result<Picture> {
    let kind = PictureType::from_u8(take(&mut data, 1)?[0]);
    let size = u32::from_le_bytes(array(&mut data)?) as usize;
    let mut string = || {
        let end = data
            .as_chunks::<2>()
            .0
            .iter()
            .position(|pair| *pair == [0, 0])
            .ok_or_else(damaged)?;
        text(take(&mut data, 2 * (end + 1))?)
    };
    let mime = string()?;
    let description = string()?;
    if data.len() != size {
        return Err(damaged());
    }
    Ok(
        Picture::unchecked(if art { data.to_vec() } else { Vec::new() })
            .pic_type(kind)
            .mime_type(MimeType::from_str(&mime))
            .description(description)
            .build(),
    )
}

pub(super) fn read(header: &Header, art: bool) -> Result<Tag> {
    let mut items = Vec::new();
    let mut pictures = Vec::new();
    for object in header.all().filter(|o| o.kind == CONTENT) {
        for (key, bytes) in FIXED.into_iter().zip(slots(&object.body)?) {
            let value = text(bytes)?;
            if !value.is_empty() {
                items.push((key.to_owned(), value, Value));
            }
        }
    }
    let fixed = items.len();
    let named = [EXTENDED, METADATA, LIBRARY].into_iter();
    for object in named.flat_map(|kind| header.all().filter(move |o| o.kind == kind)) {
        for attribute in attributes(object)?.into_iter().filter(|a| a.file) {
            let key = &attribute.key;
            let (value, content) = if let Some(value) = attribute.value() {
                // FFmpeg also writes a named copy of a fixed field.
                if object.kind == EXTENDED
                    && items[..fixed]
                        .iter()
                        .any(|(name, v, _)| name.eq_ignore_ascii_case(key) && *v == value)
                {
                    continue;
                }
                (value, Value)
            } else if attribute.kind == 1 && key.eq_ignore_ascii_case(PICTURE) {
                if let Ok(pic) = picture(attribute.data, art) {
                    let name = binary::name(&pic);
                    if art {
                        pictures.push(pic);
                    }
                    (name, Description)
                } else {
                    ("Image".into(), Description)
                }
            } else {
                (binary::data(attribute.data.len()), Description)
            };
            items.push((attribute.key, value, content));
        }
    }
    Ok(Tag {
        items: items.into_iter().collect(),
        pictures,
    })
}
