//! Musepack files: how long they are, and what is in front of them.

use std::{fs, path::Path};

use super::{Location, Result, Title, Use, edit, fixture, frame, read, settings, tag, write};
use crate::tags::{self, Format, hidden_start, stated_length};

const OLD: &str = "crates/lofty/tests/taglib/data/click.mpc";

#[test]
fn the_length_has_the_last_part_of_a_packet() -> Result<()> {
    let (_dir, path) = fixture("mpc")?;
    let new = read(&path)?;
    assert_eq!(new.format, Format::Musepack);
    // By whole packets, it would have no length at all.
    assert_eq!(new.properties.duration().as_millis(), 300);
    let sound = fs::read(&path)?;
    // A program that writes to another one does not know it at the start.
    let mut unknown = sound.clone();
    // Seven bits of the number of samples in each byte.
    assert_eq!(unknown[12..14], [0x80 | 0x67, 0x2e]);
    unknown[12..14].copy_from_slice(&[0x80, 0]);
    fs::write(&path, &unknown)?;
    let length = read(&path)?.properties.duration();
    assert_eq!(length.as_millis(), 64 * 1152 * 1000 / 44100);
    assert_eq!(stated_length(&path, "mpc8"), Some(length));
    // Only the end is missing, not what says how long it was.
    fs::write(&path, &sound[..1000])?;
    assert_eq!(read(&path)?.properties.duration().as_millis(), 300);
    for size in [4, 9, 13] {
        fs::write(&path, &sound[..size])?;
        assert!(read(&path).is_err(), "{size}");
    }

    let old = Path::new(env!("CARGO_MANIFEST_DIR")).join(OLD);
    let read = read(&old)?;
    assert_eq!(read.format, Format::Musepack);
    // Two frames and the used part of a third.
    let samples = 2 * 1152 + 413;
    assert_eq!(
        read.properties.duration().as_millis(),
        samples * 1000 / 44100
    );
    assert_eq!(read.properties.sample_rate(), Some(44100));
    Ok(())
}

/// Some programs put such a tag in front of every file, where `FFmpeg` does not expect it.
#[test]
fn a_tag_in_front_is_read_kept_and_removed() -> Result<()> {
    let (_dir, path) = fixture("mpc")?;
    let sound = fs::read(&path)?;
    let front = tag(3, 0, &frame(*b"TIT2", 0, b"\0In front"));
    fs::write(&path, [&front[..], &sound].concat())?;
    let before = read(&path)?;
    assert_eq!(before.format, Format::Musepack);
    assert_eq!(before.properties.duration().as_millis(), 300);
    assert!(before.tags.get(Location::Id3).is_some());
    assert_eq!(hidden_start(&path), Some(front.len() as u64));
    write(&path, &edit(Title, "New"))?;
    let saved = fs::read(&path)?;
    assert!(saved.starts_with(&[&front[..], &sound].concat()));
    assert_eq!(read(&path)?.fields[&Title], ["New"]);
    let custom = settings(|rules| rules.choose_foreign(Use::Remove));
    tags::write(&path, &edit(Title, "New"), &custom)?;
    assert!(fs::read(&path)?.starts_with(&sound));
    assert_eq!(hidden_start(&path), None);
    Ok(())
}

/// Some programs add a Lyrics3 tag without taking out the one that is there.
#[test]
fn a_tag_in_front_of_several_others_is_updated() -> Result<()> {
    let (_dir, path) = fixture("mpc")?;
    write(&path, &edit(Title, "Old"))?;
    let lyrics = b"LYRICSBEGINLYR00004Line000023LYRICS200";
    let behind = [&lyrics.repeat(2)[..], b"TAGOld", &[0; 122]].concat();
    fs::write(&path, [&fs::read(&path)?[..], &behind].concat())?;
    assert_eq!(read(&path)?.fields[&Title], ["Old"]);
    write(&path, &edit(Title, "New"))?;
    let saved = fs::read(&path)?;
    let tags = saved.windows(8).filter(|bytes| *bytes == b"APETAGEX");
    assert_eq!(tags.count(), 2, "the start and the end of one");
    assert_eq!(read(&path)?.fields[&Title], ["New"]);
    assert!(saved.ends_with(&behind));
    let custom = settings(|rules| {
        rules.choose(Format::Musepack, Location::Id3v1, Use::Remove);
        rules.choose_foreign(Use::Remove);
    });
    tags::write(&path, &edit(Title, "New"), &custom)?;
    assert_eq!(saved[..saved.len() - behind.len()], fs::read(&path)?);
    Ok(())
}

/// A file can be replaced after the player has opened it.
#[test]
fn another_kind_of_file_has_no_length_as_musepack() -> Result<()> {
    let (_dir, path) = fixture("aac")?;
    assert_eq!(stated_length(&path, "mpc"), None);
    Ok(())
}

#[test]
fn files_from_before_version_7_are_named_as_not_supported() -> Result<()> {
    let (_dir, path) = fixture("mpc")?;
    // The first number has the bitrate, some settings and the version.
    for version in 4u32..=6 {
        let start = (180 << 23 | version << 11 | 0x1f << 6 | 1).to_le_bytes();
        fs::write(&path, [&start[..], &[7; 3000]].concat())?;
        let error = read(&path).unwrap_err().to_string();
        assert_eq!(error, "Musepack from before version 7 is not supported");
    }
    Ok(())
}
