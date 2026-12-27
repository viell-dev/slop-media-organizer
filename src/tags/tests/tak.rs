use super::{Error, Location, Result, Title, change, edit, fixture, fs, items, read, write};
use std::time::Duration;

#[test]
fn tak_keeps_everything_before_the_ape_tag() -> Result<()> {
    let (_dir, path) = fixture("tak")?;
    let sound = fs::read(&path)?;
    let before = read(&path)?;
    let properties = &before.properties;
    assert_eq!(properties.duration(), Duration::from_millis(70));
    assert_eq!(properties.sample_rate(), Some(44100));
    assert_eq!(properties.bit_depth(), Some(16));
    assert_eq!(properties.channels(), Some(1));
    assert_eq!(properties.audio_bitrate(), Some(85));
    let after = change(&before, &edit(Title, "Test"))?.save(&path)?;
    assert_eq!(items(&after, Location::Ape).get("Title"), ["Test"]);
    assert_eq!(after.properties, before.properties);
    assert!(fs::read(path)?.starts_with(&sound));
    Ok(())
}

#[test]
fn tak_finds_the_stream_info_after_another_block() -> Result<()> {
    let (_dir, path) = fixture("tak")?;
    let sound = fs::read(&path)?;
    // Move the block with the last frame's position and size before the stream information.
    let reordered = [&sound[..4], &sound[21..36], &sound[4..21], &sound[36..]].concat();
    fs::write(&path, &reordered)?;
    assert_eq!(
        read(&path)?.properties.duration(),
        Duration::from_millis(70)
    );
    write(&path, &edit(Title, "Test"))?;
    assert!(fs::read(path)?.starts_with(&reordered));
    Ok(())
}

#[test]
fn tak_reads_the_sample_format_with_a_channel_layout() -> Result<()> {
    // Stream information from a 12-second, six-channel tone made with tak-rs 0.1.0.
    let header = [
        0x74, 0x42, 0x61, 0x4b, 1, 19, 0, 0, 4, 0x10, 0x80, 0x32, 2, 0, 0, 0x41, 0x0a, 0xac, 0x77,
        0x20, 0x0c, 0x44, 0x61, 0, 0x7b, 0x46, 0x8b,
    ];
    let read = crate::tags::tak::properties(&header[..], 114_122)?;
    assert_eq!(read.duration(), Duration::from_secs(12));
    assert_eq!(read.sample_rate(), Some(48000));
    assert_eq!(read.bit_depth(), Some(24));
    assert_eq!(read.channels(), Some(6));
    Ok(())
}

#[test]
fn a_damaged_tak_header_or_an_old_codec_is_refused() -> Result<()> {
    let (_dir, path) = fixture("tak")?;
    let sound = fs::read(&path)?;
    for (offset, value) in [(4, 0), (5, 12), (5, 255), (10, 0), (20, 0)] {
        let mut bytes = sound.clone();
        bytes[offset] = value;
        fs::write(&path, &bytes)?;
        assert!(read(&path).is_err(), "{offset}");
    }
    // Header from the same recording encoded with tak encode --legacy.
    let mut old = sound;
    old[8] = 0;
    old[18..21].copy_from_slice(&[0xb8, 0xf4, 0xdd]);
    fs::write(&path, old)?;
    assert!(matches!(read(&path), Err(Error::UnsupportedFormat(_))));
    Ok(())
}
