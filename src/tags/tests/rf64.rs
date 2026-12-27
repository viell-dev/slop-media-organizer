use super::{
    Format, Location, Result, Title, Use, change, contains, edit, fixture, fs, items, read,
    settings, write,
};
use crate::{tags, testing::long_wav};
use std::time::Duration;

#[test]
fn rf64_and_bw64_keep_the_audio_when_both_tags_change() -> Result<()> {
    let (_dir, path) = fixture("wav")?;
    for kind in [b"RF64", b"BW64"] {
        let original = long_wav(*kind);
        fs::write(&path, &original)?;
        let mut data = read(&path)?;
        assert_eq!(data.format.label().as_bytes(), kind);
        assert_eq!(data.properties.duration(), Duration::from_millis(70));
        assert_eq!(data.properties.audio_bitrate(), Some(706));
        for title in ["First", &"X".repeat(8192), "Last"] {
            data = change(&data, &edit(Title, title))?.save(&path)?;
            assert_eq!(items(&data, Location::Id3).get("TIT2"), [title]);
            assert_eq!(items(&data, Location::Riff).get("INAM"), [title]);
            let file = fs::read(&path)?;
            assert_eq!(&file[..20], &original[..20]);
            assert_eq!(&file[20..28], &(file.len() as u64 - 8).to_le_bytes());
            assert_eq!(&file[28..original.len()], &original[28..]);
        }
    }
    Ok(())
}

/// Keep the test file sparse. Both tags can be added and changed after the sound without
/// reading or writing any of it. The sample count itself also needs more than 32 bits.
#[cfg(unix)]
#[test]
fn tags_beyond_eight_gibibytes() -> Result<()> {
    use std::{io::Write, os::unix::fs::MetadataExt};

    let (_dir, path) = fixture("wav")?;
    let mut header = long_wav(*b"RF64");
    header.truncate(80);
    let samples = 44_100_u64 * 100_000;
    let end = 80 + 2 * samples;
    header[20..28].copy_from_slice(&(end - 8).to_le_bytes());
    header[28..36].copy_from_slice(&(2 * samples).to_le_bytes());
    header[36..44].copy_from_slice(&samples.to_le_bytes());
    let mut file = fs::File::create(&path)?;
    file.write_all(&header)?;
    file.set_len(end)?;
    drop(file);
    for title in ["Added", "Edited"] {
        write(&path, &edit(Title, title))?;
        let data = read(&path)?;
        assert_eq!(data.properties.duration(), Duration::from_secs(100_000));
        assert_eq!(items(&data, Location::Id3).get("TIT2"), [title]);
        assert_eq!(items(&data, Location::Riff).get("INAM"), [title]);
        let stat = fs::metadata(&path)?;
        assert!(stat.len() > end);
        assert!(stat.blocks() * 512 < end);
    }
    Ok(())
}

fn resize(bytes: &mut [u8]) {
    let size = bytes.len() as u64 - 8;
    bytes[20..28].copy_from_slice(&size.to_le_bytes());
}

#[test]
fn short_sizes_take_precedence_in_bw64() -> Result<()> {
    let (_dir, path) = fixture("wav")?;
    let mut wav = long_wav(*b"BW64");
    let size = u32::try_from(wav.len())?;
    wav[4..8].copy_from_slice(&(size - 8).to_le_bytes());
    wav[76..80].copy_from_slice(&(size - 80).to_le_bytes());
    wav[20..36].fill(0);
    fs::write(&path, wav)?;
    write(&path, &edit(Title, "Test"))?;
    let bytes = fs::read(&path)?;
    assert_eq!(
        &bytes[4..8],
        &(u32::try_from(bytes.len())? - 8).to_le_bytes()
    );
    assert_eq!(&bytes[76..80], &(size - 80).to_le_bytes());
    assert_eq!(read(&path)?.fields[&Title], ["Test"]);
    Ok(())
}

#[test]
fn a_save_keeps_broadcast_chunks_padding_and_fields_before_the_sound() -> Result<()> {
    let (_dir, path) = fixture("wav")?;
    let mut original = long_wav(*b"BW64");
    let extra = b"axml\x05\0\0\0<ab/>\0chna\x04\0\0\0\0\0\0\0LIST\x04\0\0\0adtl";
    let list = b"LIST\x1c\0\0\0INFOIART\x04\0\0\0Old\0INAM\x04\0\0\0One\0";
    original.splice(72..72, extra.iter().chain(list).copied());
    resize(&mut original);
    fs::write(&path, &original)?;
    let before = read(&path)?;
    assert_eq!(before.fields[&Title], ["One"]);
    let after = change(&before, &edit(Title, "A longer title"))?.save(&path)?;
    assert_eq!(items(&after, Location::Riff).get("IART"), ["Old"]);
    let bytes = fs::read(&path)?;
    assert!(contains(&bytes, extra));
    assert!(contains(&bytes, &original[72 + extra.len() + list.len()..]));
    let only = settings(|rules| rules.choose(Format::Rf64, Location::Id3, Use::Remove));
    let before = tags::read(&path, &only)?;
    let after = change(&before, &edit(Title, "Two"))?.save(&path)?;
    assert!(after.tags.get(Location::Id3).is_none());
    assert_eq!(items(&after, Location::Riff).get("INAM"), ["Two"]);
    let only = settings(|rules| rules.choose(Format::Rf64, Location::Riff, Use::Remove));
    let before = tags::read(&path, &only)?;
    let after = change(&before, &edit(Title, "Three"))?.save(&path)?;
    assert!(after.tags.get(Location::Riff).is_none());
    assert_eq!(items(&after, Location::Id3).get("TIT2"), ["Three"]);
    let bytes = fs::read(&path)?;
    assert!(contains(&bytes, extra));
    assert!(contains(&bytes, &original[72 + extra.len() + list.len()..]));
    Ok(())
}

#[test]
fn an_unfinished_recording_is_read_like_an_ordinary_wav() -> Result<()> {
    let (_dir, path) = fixture("wav")?;
    let wav = fs::read(&path)?;
    for (mut bytes, parent, audio) in [
        (wav, 4..8, 40..44),
        (long_wav(*b"RF64"), 20..28, 28..36),
        (long_wav(*b"BW64"), 20..28, 28..36),
    ] {
        fs::write(&path, &bytes[..bytes.len() - 2])?;
        assert!(read(&path).is_err());

        // The recorder filled in the audio size but never updated the size of the file.
        bytes[parent].fill(0);
        fs::write(&path, &bytes)?;
        let data = read(&path)?;
        assert_eq!(data.properties.duration(), Duration::from_millis(70));
        assert!(change(&data, &edit(Title, "New"))?.save(&path).is_err());
        assert_eq!(fs::read(&path)?, bytes);

        bytes[audio].fill(0);
        fs::write(&path, &bytes)?;
        assert!(read(&path).is_err());
    }
    Ok(())
}

#[test]
fn an_inconsistent_or_unsupported_layout_is_refused_before_writing() -> Result<()> {
    let (_dir, path) = fixture("wav")?;
    // Missing ds64, short ds64, wrong file or audio size, a size table, partial samples.
    for offset in [12, 16, 20, 28, 44, 68] {
        let mut bytes = long_wav(*b"RF64");
        bytes[offset] ^= 0x10;
        fs::write(&path, &bytes)?;
        assert!(write(&path, &edit(Title, "New")).is_err(), "{offset}");
        assert_eq!(fs::read(&path)?, bytes);
    }
    for rest in [
        b"data\0\0\0\0".as_slice(),
        b"LIST\x04\0\0\0INFOLIST\x04\0\0\0INFO",
        b"JUNK\x01\0\0\0A",
    ] {
        let mut bytes = long_wav(*b"BW64");
        bytes.extend(rest);
        resize(&mut bytes);
        fs::write(&path, &bytes)?;
        assert!(read(&path).is_err());
    }
    Ok(())
}
