use super::{
    Error, Format, Location, Result, Title, Use, change, edit, fixture, fs, items, read, settings,
};
use crate::tags;
use std::time::Duration;

#[test]
fn tta_length_and_bitrate_do_not_include_the_tags() -> Result<()> {
    let (_dir, path) = fixture("tta")?;
    let sound = fs::read(&path)?;
    let before = read(&path)?;
    let properties = &before.properties;
    assert_eq!(properties.duration(), Duration::from_millis(70));
    assert_eq!(properties.channels(), Some(1));
    assert_eq!(properties.bit_depth(), Some(16));
    assert_eq!(properties.sample_rate(), Some(44100));
    assert_eq!(properties.audio_bitrate(), Some(152));
    let title = "A".repeat(8192);
    let after = change(&before, &edit(Title, &title))?.save(&path)?;
    assert_eq!(after.fields[&Title], [title]);
    assert_eq!(after.properties, before.properties);
    assert!(fs::read(path)?.ends_with(&sound));
    Ok(())
}

#[test]
fn tta_can_use_an_ape_tag_alone_or_update_it_alongside_id3() -> Result<()> {
    let (_dir, path) = fixture("tta")?;
    let sound = fs::read(&path)?;
    let ape = settings(|rules| {
        rules.choose(Format::Tta, Location::Ape, Use::Write);
        rules.choose(Format::Tta, Location::Id3, Use::Remove);
        rules.choose(Format::Tta, Location::Id3v1, Use::Remove);
    });
    let save_ape = |title: &str| {
        let before = tags::read(&path, &ape)?;
        change(&before, &edit(Title, title))?.save(&path)
    };
    let first = save_ape("First")?;
    assert_eq!(first.tags.iter().len(), 1);
    assert_eq!(items(&first, Location::Ape).get("Title"), ["First"]);
    let both = change(&read(&path)?, &edit(Title, "Both"))?.save(&path)?;
    assert_eq!(items(&both, Location::Id3).get("TIT2"), ["Both"]);
    assert_eq!(items(&both, Location::Ape).get("Title"), ["Both"]);
    let last = save_ape("Last")?;
    assert_eq!(last.tags.iter().len(), 1);
    assert_eq!(items(&last, Location::Ape).get("Title"), ["Last"]);
    assert!(fs::read(path)?.starts_with(&sound));
    Ok(())
}

#[test]
fn a_save_keeps_a_short_tta_recording_or_extra_bytes_after_it() -> Result<()> {
    let (_dir, path) = fixture("tta")?;
    let mut sound = fs::read(&path)?;
    sound.push(0x55);
    for bytes in [&sound[..sound.len() - 2], &sound[..]] {
        fs::write(&path, bytes)?;
        let before = read(&path)?;
        assert_eq!(before.properties.duration(), Duration::from_millis(70));
        let after = change(&before, &edit(Title, "Test"))?.save(&path)?;
        assert_eq!(after.fields[&Title], ["Test"]);
        assert!(fs::read(&path)?.ends_with(bytes));
    }
    Ok(())
}

#[test]
fn a_damaged_tta_header_or_a_password_is_refused() -> Result<()> {
    let (_dir, path) = fixture("tta")?;
    let sound = fs::read(&path)?;
    // Sample count and header checksum.
    for offset in [14, 18] {
        let mut damaged = sound.clone();
        damaged[offset] ^= 1;
        fs::write(&path, damaged)?;
        assert!(read(&path).is_err(), "{offset}");
    }
    fs::write(&path, &sound[..21])?;
    assert!(read(&path).is_err());
    let mut protected = sound;
    protected[4] = 2;
    let sum = crate::tags::crc32(&protected[..18]);
    protected[18..22].copy_from_slice(&sum.to_le_bytes());
    fs::write(&path, protected)?;
    assert!(matches!(read(&path), Err(Error::UnsupportedFormat(_))));
    Ok(())
}
