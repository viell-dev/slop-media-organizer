//! Windows Media. The ASF header has objects for the file, its streams and the tags. Some are in
//! another list in the Header Extension. The Data Object and indexes follow the header.
//!
//! Microsoft, Advanced Systems Format specification 01.20.05, sections 3, 4 and 10.
//! <https://learn.microsoft.com/en-us/windows/win32/medfound/asf-file-structure>

use std::{fs::File, io::Read, path::Path};

use lofty::picture::Picture;

use super::{Container, Error, Format, Items, Result};

mod attributes;
#[cfg(test)]
mod tests;
mod write;

pub(super) use attributes::FIXED;
pub(super) use write::save;

type Guid = [u8; 16];

/// A Windows GUID has its first three numbers in little-endian order.
const fn guid(id: u128) -> Guid {
    let mut bytes = id.to_be_bytes();
    bytes.swap(0, 3);
    bytes.swap(1, 2);
    bytes.swap(4, 5);
    bytes.swap(6, 7);
    bytes
}

const HEADER: Guid = guid(0x75b22630_668e_11cf_a6d9_00aa0062ce6c);
const FILE: Guid = guid(0x8cabdca1_a947_11cf_8ee4_00c00c205365);
const STREAM: Guid = guid(0xb7dc0791_a9b7_11cf_8ee6_00c00c205365);
const AUDIO: Guid = guid(0xf8699e40_5b4d_11cf_a8fd_00805f5c442b);
const VIDEO: Guid = guid(0xbc19efc0_5b4d_11cf_a8fd_00805f5c442b);
const EXTENSION: Guid = guid(0x5fbf03b5_a92e_11cf_8ee3_00c00c205365);
const CONTENT: Guid = guid(0x75b22633_668e_11cf_a6d9_00aa0062ce6c);
const EXTENDED: Guid = guid(0xd2d0a440_e307_11d2_97f0_00a0c95ea850);
const METADATA: Guid = guid(0xc5f8cbea_5baf_4877_8467_aa8c44fa4cca);
const LIBRARY: Guid = guid(0x44231c94_9498_49d1_a141_1d134e457054);
const ENCRYPTION: Guid = guid(0x2211b3fb_bd23_11d2_b4b7_00a0c955fc6e);
const EXTENDED_ENCRYPTION: Guid = guid(0x298ae614_2622_4c17_b935_dae07ee9289c);
const ADVANCED_ENCRYPTION: Guid = guid(0x43058533_6981_49e6_9b74_ad12cb86d58c);

/// Only the header, including any artwork, is read into memory.
const LIMIT: u64 = 64 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Tag {
    pub(super) items: Items,
    pub(super) pictures: Vec<Picture>,
}

fn damaged() -> Error {
    Error::Unreadable("Damaged Windows Media header".into())
}

fn take<'a>(input: &mut &'a [u8], length: usize) -> Result<&'a [u8]> {
    let (value, rest) = input.split_at_checked(length).ok_or_else(damaged)?;
    *input = rest;
    Ok(value)
}

fn array<const N: usize>(input: &mut &[u8]) -> Result<[u8; N]> {
    Ok(take(input, N)?.try_into().unwrap())
}

fn word(input: &mut &[u8]) -> Result<usize> {
    Ok(usize::from(u16::from_le_bytes(array(input)?)))
}

struct Object {
    kind: Guid,
    body: Vec<u8>,
}

fn objects(mut bytes: &[u8]) -> Result<Vec<Object>> {
    let mut list = Vec::new();
    while !bytes.is_empty() {
        let kind = array(&mut bytes)?;
        let size = u64::from_le_bytes(array(&mut bytes)?);
        let size = usize::try_from(size).map_err(|_| damaged())?;
        let body = take(&mut bytes, size.checked_sub(24).ok_or_else(damaged)?)?;
        if matches!(kind, ENCRYPTION | EXTENDED_ENCRYPTION | ADVANCED_ENCRYPTION)
            || (kind == STREAM && body.get(49).ok_or_else(damaged)? & 0x80 != 0)
        {
            return Err(Error::UnsupportedFormat("Copy-protected Windows Media"));
        }
        list.push(Object {
            kind,
            body: body.to_vec(),
        });
    }
    Ok(list)
}

struct Header {
    size: u64,
    main: Vec<Object>,
    extra: Vec<Object>,
}

impl Header {
    fn read(mut file: &File) -> Result<Self> {
        let mut start = [0; 30];
        file.read_exact(&mut start)?;
        let mut input = start.as_slice();
        if array(&mut input)? != HEADER {
            return Err(damaged());
        }
        let size = u64::from_le_bytes(array(&mut input)?);
        let count = u32::from_le_bytes(array(&mut input)?) as usize;
        if !(30..=LIMIT).contains(&size) || size > file.metadata()?.len() || input != [1, 2] {
            return Err(damaged());
        }
        let mut bytes = vec![0; usize::try_from(size - 30).unwrap()];
        file.read_exact(&mut bytes)?;
        let mut main = objects(&bytes)?;
        if main.len() != count {
            return Err(damaged());
        }
        let mut extensions = main.iter_mut().filter(|o| o.kind == EXTENSION);
        let mut extra = Vec::new();
        if let Some(extension) = extensions.next() {
            let mut input = extension.body.as_slice();
            take(&mut input, 18)?;
            let length = u32::from_le_bytes(array(&mut input)?) as usize;
            if length != input.len() || extensions.next().is_some() {
                return Err(damaged());
            }
            extra = objects(input)?;
            extension.body.truncate(22);
        }
        Ok(Self { size, main, extra })
    }

    fn all(&self) -> impl Iterator<Item = &Object> {
        self.main.iter().chain(&self.extra)
    }

    /// The WAVEFORMATEX at the start of the type-specific data. The player also knows PCM,
    /// float, MP2 and MP3, which can occur in an ASF recording.
    fn lossless(&self) -> Result<Option<bool>> {
        let Some(stream) = self.streams(AUDIO).next() else {
            return Ok(None);
        };
        let mut audio = stream.get(54..).ok_or_else(damaged)?;
        match word(&mut audio)? {
            0x0001 | 0x0003 | 0x0163 => Ok(Some(true)),
            0x000a | 0x0050 | 0x0055 | 0x0160..=0x0162 => Ok(Some(false)),
            _ => Err(Error::UnsupportedFormat("This Windows Media audio codec")),
        }
    }

    fn streams(&self, media: Guid) -> impl Iterator<Item = &[u8]> {
        self.all()
            .filter(move |o| o.kind == STREAM && o.body.starts_with(&media))
            .map(|o| o.body.as_slice())
    }
}

pub(super) fn read(path: &Path, art: bool) -> Result<(Format, Option<Tag>)> {
    let header = Header::read(&File::open(path)?)?;
    let audio = header.lossless()?.is_some();
    let format = if header.streams(VIDEO).next().is_some() {
        Format::Video(Container::Asf)
    } else if audio {
        Format::Wma
    } else {
        return Err(Error::UnsupportedFormat("This kind of Windows Media"));
    };
    let tag = attributes::read(&header, art)?;
    Ok((format, (!tag.items.is_empty()).then_some(tag)))
}

pub(super) fn has_lossless_sound(path: &Path) -> Result<Option<bool>> {
    Header::read(&File::open(path)?)?.lossless()
}
