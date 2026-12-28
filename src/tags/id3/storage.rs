//! Replace the space occupied by leading tags or by ID3 chunks.

use super::{Edits, Error, Languages, MAX_JUNK, Result, Tag, Version, is_audio};
use crate::subtracks::chapters::Write;
use crate::tags::{
    aac,
    dsd::{self, Dsdiff, Dsf},
    pictures,
    position::{Positioned, replace},
    rf64, tta,
};
use lofty::file::FileType;
use std::{fs::File, io::Read, path::Path};

/// What a save gives a tag.
pub(in crate::tags) struct Content<'a> {
    pub(in crate::tags) edits: &'a Edits,
    pub(in crate::tags) version: Version,
    pub(in crate::tags) chapters: Option<&'a Write>,
    pub(in crate::tags) pictures: Option<&'a pictures::List>,
}

/// Write one tag in the requested version, adding it if needed. No frames means no tag.
/// The caller saves to a copy because a failed write may leave the file incomplete.
pub(in crate::tags) fn save(path: &Path, format: FileType, content: &Content<'_>) -> Result<()> {
    rewrite(path, format, Some(content))
}

/// Remove all leading tags or ID3 chunks, leaving other metadata and audio in place.
pub(in crate::tags) fn remove(path: &Path, format: FileType) -> Result<()> {
    rewrite(path, format, None)
}

type Change<'a> = Option<&'a Content<'a>>;

fn rewrite(path: &Path, format: FileType, change: Change<'_>) -> Result<()> {
    let mut file = File::options().read(true).write(true).open(path)?;
    if matches!(format, FileType::Wav | FileType::Aiff) {
        return chunks(&mut file, format, change);
    }
    if format == dsd::DSF {
        return dsf(&mut file, change);
    }
    if format == dsd::DSDIFF {
        return dsdiff(&mut file, change);
    }
    if format == rf64::RF64 {
        return long_wav(&mut file, change);
    }
    let start = match format {
        FileType::Mpeg => mpeg_start(&file)?,
        // Only the tags at the start belong to the file.
        aac::AAC | tta::TTA => 0,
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
    let Some(content) = change else {
        for tag in &tags {
            tag.frames.iter().try_for_each(|frame| tag.check(frame))?;
        }
        return Ok(Vec::new());
    };
    let mut languages = Languages::new();
    for tag in &mut tags {
        tag.remove(content.edits, &mut languages)?;
    }
    let mut tag = Tag::merge(tags, content.version)?;
    tag.insert(content.edits, &languages)?;
    if let Some(chapters) = content.chapters {
        tag.write_chapters(chapters)?;
    }
    if let Some(list) = content.pictures {
        tag.write_pictures(list)?;
    }
    tag.encode().ok_or(Error::Id3Layout)
}

/// The tag comes last in the file, whose header says where it is and how long all of it is.
fn dsf(file: &mut File, change: Change<'_>) -> Result<()> {
    let size = file.metadata()?.len();
    let start = Dsf::read(file)?.tag(size)?;
    let mut tags = Vec::new();
    let mut end = start;
    while let Some(tag) = Tag::read(file, end)? {
        end += tag.len as u64;
        tags.push(tag);
    }
    if end == start && start < size {
        return Err(Error::Id3Layout);
    }
    let bytes = encode(tags, change)?;
    replace(file, start..end, &bytes)?;
    let size = file.metadata()?.len();
    let start = if bytes.is_empty() { 0 } else { start };
    let sizes = [size, start].map(u64::to_le_bytes);
    file.write_all_at(sizes.as_flattened(), Dsf::SIZES)?;
    Ok(())
}

fn dsdiff(file: &mut File, change: Change<'_>) -> Result<()> {
    let outline = Dsdiff::read(file)?.check()?;
    let mut tags = Vec::new();
    for chunk in outline.id3()? {
        let place = chunk.content();
        let read = read_chunk(file, place.start, place.end - place.start, &mut tags);
        // A damaged tag can still go.
        if change.is_some() {
            read?;
        }
    }
    let tag = encode(tags, change)?;
    outline.put_id3(file, &tag)
}

fn long_wav(file: &mut File, change: Change<'_>) -> Result<()> {
    let wave = rf64::Wave::read(file)?;
    let mut tags = Vec::new();
    let mut name = *b"id3 ";
    if let Some(chunk) = &wave.id3 {
        name = chunk.id;
        let read = read_chunk(file, chunk.start, chunk.len, &mut tags);
        if change.is_some() {
            read?;
        }
    }
    let bytes = id3_chunk(name, encode(tags, change)?, true)?;
    wave.put(file, wave.id3.as_ref(), &bytes)
}

fn size(len: u64, wav: bool) -> Result<[u8; 4]> {
    let len = u32::try_from(len).map_err(|_| Error::Id3Layout)?;
    Ok(if wav {
        len.to_le_bytes()
    } else {
        len.to_be_bytes()
    })
}

fn id3_chunk(name: [u8; 4], bytes: Vec<u8>, wav: bool) -> Result<Vec<u8>> {
    let mut chunk = Vec::new();
    if !bytes.is_empty() {
        chunk.extend(name);
        chunk.extend(size(bytes.len() as u64, wav)?);
        chunk.extend(bytes);
        chunk.resize(chunk.len().next_multiple_of(2), 0);
    }
    Ok(chunk)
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
    let chunk = id3_chunk(name, encode(tags, change)?, wav)?;
    let removed: u64 = ranges.iter().map(|range| range.end - range.start).sum();
    let parent = size(end - 8 - removed + chunk.len() as u64, wav)?;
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
