//! What the readers do not follow without end, and how a save keeps it.

use super::{
    Artist, Location, Result, Title, append_chunk, change,
    chapters::{long, long_tag},
    contains, edit, fixture, frame, fs, same_version, seed_tag,
};
use crate::tags::{self, Metadata};
use gtk::{gio, glib, prelude::*};
use std::{io::Read, iter::repeat_n};

/// The flag of a compressed frame in ID3v2.3.
const COMPRESSED: u8 = 0x80;

/// The formats whose tags the app changes frame by frame, each with another place for them.
const FORMATS: [&str; 4] = ["mp3", "wav", "aiff", "dff"];

/// Read a file with these frames, and save another title. The frames have to be the same then.
fn read_and_save(ext: &str, frames: &[Vec<u8>]) -> Result<Metadata> {
    let (_dir, path) = fixture(ext)?;
    let tag = long_tag(3, frames);
    if ext == "mp3" {
        seed_tag(&path, &tag)?;
    } else {
        append_chunk(&path, *b"ID3 ", &tag)?;
    }
    let data = tags::read(&path, &same_version())?;
    let saved = change(&data, &edit(Title, "New"))?.save(&path)?;
    assert_eq!(saved.fields[&Title], ["New"], "{ext}");
    assert!(contains(&fs::read(&path)?, &frames.concat()), "{ext}");
    Ok(data)
}

/// The content of a compressed frame, with its real size in front.
fn packed(content: &[u8]) -> Result<Vec<u8>> {
    let format = gio::ZlibCompressor::new(gio::ZlibCompressorFormat::Zlib, 9);
    let data = gio::MemoryInputStream::from_bytes(&glib::Bytes::from(content));
    let mut packed = u32::try_from(content.len())?.to_be_bytes().to_vec();
    let mut reader = gio::ConverterInputStream::new(&data, &format).into_read();
    reader.read_to_end(&mut packed)?;
    Ok(packed)
}

#[test]
fn chapters_in_chapters_are_skipped_and_stay() -> Result<()> {
    const LEVELS: usize = 10_000;
    let chapter = [b"a\0".as_slice(), &[0; 16]].concat();
    for (id, start) in [(b"CHAP", &chapter[..]), (b"CTOC", b"a\0\x03\0")] {
        let length = 10 + start.len();
        let sizes = (0..LEVELS).rev().map(|inner| start.len() + inner * length);
        let levels = sizes.flat_map(|size| {
            let size = u32::try_from(size).unwrap().to_be_bytes();
            [id, &size[..], &[0, 0], start].concat()
        });
        let frames = [levels.collect(), frame(*b"TPE1", 0, b"\0Ada Fern")];
        for ext in FORMATS {
            let data = read_and_save(ext, &frames)?;
            assert_eq!(data.fields[&Artist], ["Ada Fern"], "{ext}");
        }
    }
    Ok(())
}

#[test]
fn compressed_frames_that_are_too_large_are_skipped_and_stay() -> Result<()> {
    let text: Vec<_> = b"\0Large\0"
        .iter()
        .copied()
        .chain(repeat_n(b'a', 1 << 20))
        .collect();
    let frames = [
        long(3, *b"TXXX", COMPRESSED, &packed(&text)?),
        long(3, *b"TPE1", COMPRESSED, &packed(b"\0Ada Fern")?),
    ];
    for ext in FORMATS {
        let data = read_and_save(ext, &frames)?;
        assert_eq!(data.fields[&Artist], ["Ada Fern"], "{ext}");
        let (_, items) = data.tags.get(Location::Id3).unwrap();
        assert_eq!(items.iter().count(), 1, "{ext}");
    }
    Ok(())
}

#[test]
fn a_large_compressed_picture_is_read() -> Result<()> {
    const HEADER: &[u8] = b"\0image/jpeg\0\x03\0";
    let mut random = fastrand::Rng::with_seed(1);
    let mut picture = vec![0; 30 << 20];
    random.fill(&mut picture);
    let frame = packed(&[HEADER, &picture].concat())?;
    let (_dir, path) = fixture("mp3")?;
    seed_tag(
        &path,
        &long_tag(3, &[long(3, *b"APIC", COMPRESSED, &frame)]),
    )?;
    let (_, bytes) = tags::first_picture(&path)?.unwrap();
    assert!(bytes == picture);
    Ok(())
}
