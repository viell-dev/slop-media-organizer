//! Long WAV recordings. Only the sizes marked with all ones come from the first chunk, `ds64`.
//! Seek over the audio and broadcast metadata. Moving them for an edit uses a fixed buffer.

use super::{
    Error, Native, Result,
    position::{Positioned, replace},
};
use crate::tr_mark;
use lofty::{
    config::ParseOptions,
    file::FileType,
    id3::v2::Id3v2Tag,
    iff::wav::{RiffInfoList, WavProperties},
    properties::FileProperties,
};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    ops::Range,
};

pub(super) const RF64: FileType = FileType::Custom("RF64");

fn damaged() -> Error {
    Error::Unreadable("Damaged RF64 or BW64 recording".into())
}

/// A metadata chunk, without the header and the byte that rounds an odd size up.
pub(super) struct Chunk {
    pub id: [u8; 4],
    pub start: u64,
    pub len: u64,
}

impl Chunk {
    fn whole(&self) -> Range<u64> {
        self.start - 8..self.start + self.len.next_multiple_of(2)
    }
}

/// The two places that a save can replace. Each writer reads them anew, as the first edit can
/// move the other tag.
pub(super) struct Wave {
    pub id3: Option<Chunk>,
    pub info: Option<Chunk>,
    properties: FileProperties,
    parent: u64,
    short_size: bool,
}

impl Wave {
    pub fn read(file: &File) -> Result<Self> {
        let size = file.metadata()?.len();
        let mut header = [0; 48];
        file.read_exact_at(&mut header, 0)?;
        let word = |at| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
        let long = |at| u64::from_le_bytes(header[at..at + 8].try_into().unwrap());
        if !matches!(&header[..4], b"RF64" | b"BW64")
            || &header[8..16] != b"WAVEds64"
            || word(16) < 28
        {
            return Err(damaged());
        }
        let short_size = word(4) != u32::MAX;
        let parent = if short_size {
            u64::from(word(4))
        } else {
            long(20)
        };
        if word(44) != 0 {
            return Err(Error::UnsupportedFormat(tr_mark!(
                "An RF64 or BW64 size table for extra chunks is not supported"
            )));
        }
        let mut pos = 20 + u64::from(word(16)).next_multiple_of(2);
        let (mut fmt, mut audio, mut id3, mut info) = (None, None, None, None);
        while pos < size {
            let mut head = [0; 8];
            file.read_exact_at(&mut head, pos)?;
            let id = head[..4].try_into().unwrap();
            let length = u32::from_le_bytes(head[4..].try_into().unwrap());
            let len = match (&id, length) {
                (b"data", u32::MAX) => long(28),
                (_, u32::MAX) => return Err(damaged()),
                _ => u64::from(length),
            };
            let start = pos + 8;
            if len > size - start {
                return Err(damaged());
            }
            let chunk = Chunk { id, start, len };
            pos = chunk.whole().end;
            match &id {
                b"fmt " if fmt.is_none() && len >= 16 => {
                    let mut bytes = vec![0; usize::try_from(len.min(40)).unwrap()];
                    file.read_exact_at(&mut bytes, start)?;
                    fmt = Some(bytes);
                }
                b"data" if audio.is_none() && fmt.is_some() => audio = Some(len),
                b"ds64" | b"fmt " | b"data" => return Err(damaged()),
                b"id3 " | b"ID3 " => {
                    if id3.replace(chunk).is_some() {
                        return Err(Error::UnsupportedFormat(tr_mark!(
                            "An RF64 or BW64 file with several ID3 chunks is not supported"
                        )));
                    }
                }
                b"LIST" => {
                    let mut kind = [0; 4];
                    if len < 4 {
                        return Err(damaged());
                    }
                    file.read_exact_at(&mut kind, start)?;
                    if &kind == b"INFO" && info.replace(chunk).is_some() {
                        return Err(Error::UnsupportedFormat(tr_mark!(
                            "An RF64 or BW64 file with several INFO lists is not supported"
                        )));
                    }
                }
                _ => {}
            }
        }
        if pos != size {
            return Err(damaged());
        }
        let properties =
            WavProperties::from_pcm(&fmt.ok_or_else(damaged)?, audio.ok_or_else(damaged)?, size)?;
        Ok(Self {
            id3,
            info,
            properties: properties.into(),
            parent,
            short_size,
        })
    }

    pub fn put(&self, file: &File, old: Option<&Chunk>, bytes: &[u8]) -> Result<()> {
        let size = file.metadata()?.len();
        // As with ordinary WAV, complete chunks can be read even if the recorder never
        // filled in the file size. Only a save needs that size to match.
        if self.parent.checked_add(8) != Some(size) {
            return Err(damaged());
        }
        let range = old.map_or(size..size, Chunk::whole);
        let parent = size - 8 - (range.end - range.start) + bytes.len() as u64;
        replace(file, range, bytes)?;
        if self.short_size {
            let length = u32::try_from(parent).unwrap_or(u32::MAX);
            file.write_all_at(&length.to_le_bytes(), 4)?;
        }
        file.write_all_at(&parent.to_le_bytes(), 20)?;
        Ok(())
    }
}

pub(super) fn read(
    mut file: &File,
    options: ParseOptions,
) -> Result<(FileProperties, Vec<Native>)> {
    let wave = Wave::read(file)?;
    let mut tags = Vec::new();
    if let Some(chunk) = wave.id3 {
        file.seek(SeekFrom::Start(chunk.start))?;
        let tag = Id3v2Tag::read_from(&mut file.take(chunk.len), options)?;
        tags.push(Native::Id3(tag));
    }
    if let Some(chunk) = wave.info {
        file.seek(SeekFrom::Start(chunk.start + 4))?;
        let list = RiffInfoList::read_from(&mut file, chunk.len - 4, options)?;
        tags.push(Native::Riff(list));
    }
    Ok((wave.properties, tags))
}
