//! Replace the space occupied by leading tags or by ID3 chunks.

use super::{Edits, Error, Languages, MAX_JUNK, Result, Tag, Version, is_audio};
use crate::tags::position::Positioned;
use lofty::file::FileType;
use std::{
    fs::File,
    io::{self, Read},
    ops::Range,
    path::Path,
};

/// Write one tag in the requested version, adding it if needed. No frames means no tag.
/// The caller saves to a copy because a failed write may leave the file incomplete.
pub(in crate::tags) fn save(
    path: &Path,
    format: FileType,
    edits: &Edits,
    version: Version,
) -> Result<()> {
    rewrite(path, format, Some((edits, version)))
}

/// Remove all leading tags or ID3 chunks, leaving other metadata and audio in place.
pub(in crate::tags) fn remove(path: &Path, format: FileType) -> Result<()> {
    rewrite(path, format, None)
}

type Change<'a> = Option<(&'a Edits, Version)>;

fn rewrite(path: &Path, format: FileType, change: Change<'_>) -> Result<()> {
    let mut file = File::options().read(true).write(true).open(path)?;
    if matches!(format, FileType::Wav | FileType::Aiff) {
        return chunks(&mut file, format, change);
    }
    let start = match format {
        FileType::Mpeg => mpeg_start(&file)?,
        FileType::Ape | FileType::Flac | FileType::WavPack if change.is_none() => 0,
        _ => return Err(Error::Id3Layout),
    };
    let mut tags = Vec::new();
    let mut end = start;
    while let Some(tag) = Tag::read(&mut file, end)? {
        end += tag.len as u64;
        tags.push(tag);
    }
    let bytes = encode(tags, change)?;
    replace(&file, start..end, &bytes)?;
    Ok(())
}

fn mpeg_start(mut file: &File) -> Result<u64> {
    let mut junk = Vec::new();
    (&mut file).take(MAX_JUNK + 4).read_to_end(&mut junk)?;
    let is_header = |bytes: &[u8]| matches!(bytes, [b'I', b'D', b'3', 2..=4]);
    let found = junk.windows(4).position(is_header);
    // Lofty, too, would take this for the file's tag and split the audio around it.
    if found.is_some() && junk.first_chunk().copied().is_some_and(is_audio) {
        return Err(Error::Id3Layout);
    }
    Ok(found.unwrap_or(0) as u64)
}

fn encode(mut tags: Vec<Tag>, change: Change<'_>) -> Result<Vec<u8>> {
    let Some((edits, version)) = change else {
        for tag in &tags {
            tag.frames.iter().try_for_each(|frame| tag.check(frame))?;
        }
        return Ok(Vec::new());
    };
    let mut languages = Languages::new();
    for tag in &mut tags {
        tag.remove(edits, &mut languages, version == Version::V4)?;
    }
    let mut tag = Tag::merge(tags, version)?;
    tag.insert(edits, &languages)?;
    tag.encode().ok_or(Error::Id3Layout)
}

/// Move from the far end when growing and the near end when shrinking, so the unread
/// part of the file stays intact even if the two ranges overlap.
fn replace(file: &File, old: Range<u64>, bytes: &[u8]) -> io::Result<()> {
    let end = old.start + bytes.len() as u64;
    if end != old.end {
        let mut chunk = vec![0; 1 << 20];
        let tail = file.metadata()?.len() - old.end;
        let mut left = tail;
        while left > 0 {
            let len = chunk.len().min(usize::try_from(left).unwrap_or(usize::MAX));
            let offset = if end > old.end {
                left - len as u64
            } else {
                tail - left
            };
            file.read_exact_at(&mut chunk[..len], old.end + offset)?;
            file.write_all_at(&chunk[..len], end + offset)?;
            left -= len as u64;
        }
        file.set_len(end + tail)?;
    }
    file.write_all_at(bytes, old.start)
}

/// RIFF and FORM lengths exclude the eight-byte header, and the alignment byte
/// belongs to the parent. Check all boundaries before moving any audio.
fn chunks(file: &mut File, format: FileType, change: Change<'_>) -> Result<()> {
    let wav = format == FileType::Wav;
    let decode = if wav {
        u32::from_le_bytes
    } else {
        u32::from_be_bytes
    };
    let size = |len: u64| {
        let len = u32::try_from(len).map_err(|_| Error::Id3Layout)?;
        Ok::<_, Error>(if wav {
            len.to_le_bytes()
        } else {
            len.to_be_bytes()
        })
    };
    let mut header = [0; 12];
    file.read_exact_at(&mut header, 0)?;
    let valid = if wav {
        &header[..4] == b"RIFF" && &header[8..] == b"WAVE"
    } else {
        &header[..4] == b"FORM" && matches!(&header[8..], b"AIFF" | b"AIFC")
    };
    if !valid {
        return Err(Error::Id3Layout);
    }
    let end = u64::from(decode(header[4..8].try_into().unwrap())) + 8;
    if end > file.metadata()?.len() {
        return Err(Error::Id3Layout);
    }
    let mut pos = 12;
    let mut ranges = Vec::new();
    let mut tags = Vec::new();
    let mut name = if wav { *b"id3 " } else { *b"ID3 " };
    while pos + 8 <= end {
        let mut id = [0; 4];
        let mut length = [0; 4];
        file.read_exact_at(&mut id, pos)?;
        file.read_exact_at(&mut length, pos + 4)?;
        let len = u64::from(decode(length));
        let next = pos + 8 + len.next_multiple_of(2);
        if matches!(&id, b"ID3 " | b"id3 ") {
            if ranges.is_empty() {
                name = id;
            }
            ranges.push(pos..next);
            let read = read_chunk(file, pos + 8, len, &mut tags);
            // A damaged tag can still go.
            if change.is_some() {
                read?;
            }
        }
        pos = next;
    }
    if pos != end {
        return Err(Error::Id3Layout);
    }
    let bytes = encode(tags, change)?;
    let mut chunk = Vec::new();
    if !bytes.is_empty() {
        chunk.extend(name);
        chunk.extend(size(bytes.len() as u64)?);
        chunk.extend(bytes);
        chunk.resize(chunk.len().next_multiple_of(2), 0);
    }
    let removed: u64 = ranges.iter().map(|range| range.end - range.start).sum();
    let parent = size(end - 8 - removed + chunk.len() as u64)?;
    let mut ranges = ranges.into_iter();
    let first = ranges.next().unwrap_or(end..end);
    for range in ranges.rev() {
        replace(file, range, &[])?;
    }
    replace(file, first, &chunk)?;
    if removed != chunk.len() as u64 {
        file.write_all_at(&parent, 4)?;
    }
    Ok(())
}

fn read_chunk(file: &mut File, mut pos: u64, len: u64, tags: &mut Vec<Tag>) -> Result<()> {
    let end = pos + len;
    let first = tags.len();
    while pos < end {
        let Some(tag) = Tag::read(file, pos)? else {
            break;
        };
        pos += tag.len as u64;
        tags.push(tag);
    }
    if pos > end || tags.len() == first {
        return Err(Error::Id3Layout);
    }
    // Some writers include extra zero padding outside the ID3 tag.
    tags[first].len += usize::try_from(end - pos).map_err(|_| Error::Id3Layout)?;
    let mut padding = [0; 4096];
    while pos < end {
        let count = usize::try_from((end - pos).min(4096)).unwrap();
        file.read_exact_at(&mut padding[..count], pos)?;
        if padding[..count].iter().any(|&byte| byte != 0) {
            return Err(Error::Id3Layout);
        }
        pos += count as u64;
    }
    Ok(())
}
