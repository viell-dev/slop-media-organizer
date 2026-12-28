//! Raw AAC: how long it is, and where its tags are.

use std::{fs, path::Path};

use lofty::{
    ape::{ApeItem, ApeTag},
    tag::ItemValue,
};

use super::{
    Location, Result, Title, Use, edit, fixture, frame, items, read, settings, tag, write,
};
use crate::tags::{self, Custom, Fields, Format, stated_length};

/// The frames of a file without tags.
fn frames(data: &[u8]) -> Vec<&[u8]> {
    let mut rest = data;
    let mut frames = Vec::new();
    while !rest.is_empty() {
        let size = u16::from_be_bytes([rest[3] & 3, rest[4]]) << 3 | u16::from(rest[5] >> 5);
        let (frame, next) = rest.split_at(size.into());
        frames.push(frame);
        rest = next;
    }
    frames
}

/// What a station sends between the frames, so that players know the time.
fn time() -> Vec<u8> {
    tag(4, 0, &frame(*b"PRIV", 0, b"time\0\0\0\0\x09"))
}

fn milliseconds(path: &Path) -> Result<u128> {
    let length = read(path)?.properties.duration();
    assert_eq!(stated_length(path, "aac"), Some(length));
    Ok(length.as_millis())
}

#[test]
fn silence_behind_a_tag_is_not_taken_for_mpeg_audio() -> Result<()> {
    let (_dir, path) = fixture("aac")?;
    // The end of this header repeats like the header of MPEG frames.
    let silence = b"\xff\xf1\x50\x80\x01\xbf\xfc\x21\x10\x04\x60\x8c\x1c".repeat(200);
    let front = tag(4, 0, &frame(*b"TIT2", 0, b"\x03Old"));
    fs::write(&path, [&front, &silence[..]].concat())?;
    let before = read(&path)?;
    assert_eq!(before.format, Format::Aac);
    assert_eq!(before.fields[&Title], ["Old"]);
    write(&path, &edit(Title, "New"))?;
    assert_eq!(read(&path)?.fields[&Title], ["New"]);
    assert!(fs::read(&path)?.ends_with(&silence));
    Ok(())
}

#[test]
fn every_frame_counts_for_the_length() -> Result<()> {
    let (_dir, path) = fixture("aac")?;
    let sound = fs::read(&path)?;
    let frames = frames(&sound);
    assert_eq!(frames.len(), 14);
    let last = frames[13];
    let time = time();
    let whole = 14 * 1024 * 1000 / 44100;
    assert_eq!(milliseconds(&path)?, whole);
    // As a station sends it, and as a recording can start and end.
    let middle = [&time, &sound[..], &time, &sound].concat();
    let cut = [&last[20..], &sound, &sound, &last[..last.len() / 2]].concat();
    // Damage costs only the frame that it is in.
    let mut damaged = [&sound[..], &sound].concat();
    let start = sound.len() - last.len();
    damaged[start..start + 9].fill(0);
    let quiet = [&sound[..], &sound, &[0; 5000]].concat();
    // The part of a frame at the start has bytes that look like MPEG, or starts with them.
    let mpeg = [&b"\x21\xff\xfb\x90\x64\x05"[..], &sound, &sound].concat();
    let start = [&b"\xff\xfc\x90\x64\x05"[..], &sound, &sound].concat();
    for (data, count) in [
        (middle, 28),
        (cut, 28),
        (damaged, 27),
        (quiet, 28),
        (mpeg, 28),
        (start, 28),
    ] {
        fs::write(&path, data)?;
        assert_eq!(read(&path)?.format, Format::Aac);
        assert_eq!(milliseconds(&path)?, count * 1024 * 1000 / 44100);
    }
    // A frame can have several blocks of sound.
    let mut double = sound.clone();
    let mut start = 0;
    for frame in &frames {
        double[start + 6] |= 1;
        start += frame.len();
    }
    fs::write(&path, double)?;
    assert_eq!(milliseconds(&path)?, 2 * 14 * 1024 * 1000 / 44100);
    // More than what is read at once, with a tag that goes over the end of that.
    let count = (1 << 20) / sound.len();
    let picture = [&b"ID3\x04\0\0\x01\x00\0\0"[..], &vec![0; 1 << 21]].concat();
    let long = [&sound.repeat(count)[..], &picture, &sound].concat();
    fs::write(&path, long)?;
    let count = u128::try_from(count + 1)? * 14;
    assert_eq!(milliseconds(&path)?, count * 1024 * 1000 / 44100);
    Ok(())
}

/// Its frames only have one channel and half of the sample rate, from which the decoder makes more.
#[test]
fn the_sound_of_a_radio_station_is_what_comes_out() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let radio = read(&root.join("tests/playback/radio.aac"))?;
    assert_eq!(radio.format, Format::Aac);
    assert_eq!(radio.properties.sample_rate(), Some(44100));
    assert_eq!(radio.properties.channels(), Some(2));
    assert_eq!(radio.properties.duration().as_millis(), 2182);
    assert_eq!(radio.properties.audio_bitrate(), Some(24));
    Ok(())
}

/// A tag between the frames belongs to what the station sent, and says nothing about the song.
#[test]
fn a_save_leaves_the_tags_between_the_frames() -> Result<()> {
    let (_dir, path) = fixture("aac")?;
    let sound = fs::read(&path)?;
    let frames = frames(&sound);
    let titled = tag(4, 0, &frame(*b"TIT2", 0, b"\x03Station"));
    let sound = [&frames[..4].concat()[..], &titled, &sound].concat();
    assert!(sound.len() - titled.len() > 1024);
    fs::write(&path, &sound)?;
    assert!(!read(&path)?.fields.contains_key(&Title));
    write(&path, &edit(Title, "New"))?;
    assert_eq!(read(&path)?.fields[&Title], ["New"]);
    let saved = fs::read(&path)?;
    assert!(saved.starts_with(b"ID3") && saved.ends_with(&sound));
    let custom = settings(|rules| rules.choose(Format::Aac, Location::Id3, Use::Remove));
    tags::write(&path, &Fields::new(), &custom)?;
    assert!(fs::read(&path)? == sound);
    assert!(!read(&path)?.fields.contains_key(&Title));
    Ok(())
}

/// The order that these tags have at the end of a file.
#[test]
fn an_ape_tag_before_others_is_found_and_updated() -> Result<()> {
    let (_dir, path) = fixture("aac")?;
    let sound = fs::read(&path)?;
    let mut ape = ApeTag::new();
    for (key, value) in [("Title", "Old"), ("Extra", "keep")] {
        ape.insert(ApeItem::new(key.into(), ItemValue::Text(value.into()))?);
    }
    let mut bytes = Vec::new();
    lofty::tag::TagExt::dump_to(&ape, &mut bytes, super::WriteOptions::new())?;
    let lyrics = b"LYRICSBEGINLYR00004Line000023LYRICS200";
    let legacy = super::others::legacy("Old", "Someone", "", 0);
    fs::write(&path, [&sound[..], &bytes, lyrics, &legacy].concat())?;
    let before = read(&path)?;
    assert_eq!(before.fields[&Title], ["Old"]);
    assert_eq!(before.properties.duration().as_millis(), 325);
    write(&path, &edit(Title, "New"))?;
    let after = read(&path)?;
    assert_eq!(items(&after, Location::Ape).get("Extra"), ["keep"]);
    for at in [Location::Id3, Location::Ape, Location::Id3v1] {
        let key = if at == Location::Id3 { "TIT2" } else { "Title" };
        assert_eq!(items(&after, at).get(key), ["New"], "{at:?}");
    }
    let custom = Custom::default();
    assert!(!super::plan(&tags::read(&path, &custom)?, &Fields::new(), None)?.writes());
    Ok(())
}
