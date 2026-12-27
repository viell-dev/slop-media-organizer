use super::{Result, Title, change, edit, fixture, fs, read, settings};
use crate::tags::{self, Fields, Location, Use};
use lofty::{config::WriteOptions, ogg::tag::VorbisComments, tag::TagExt};
use std::time::Duration;

// Each goes with the shorter tone of the same format in tests/fixtures.
// ffmpeg -f lavfi -i sine=r=16000:d=1 -metadata title=Second -fflags +bitexact -flags:a +bitexact
//     -serial_offset 1 -c:a libvorbis second.ogg
// or: -serial_offset 1 -c:a libopus -application lowdelay -b:a 12k second.opus
// or: -serial_offset 1 -c:a libspeex second.spx (use sine=r=8000:d=1)
const VORBIS: &[u8] = include_bytes!("second.ogg");
const OPUS: &[u8] = include_bytes!("second.opus");
const SPEEX: &[u8] = include_bytes!("second.spx");

#[test]
fn chained_ogg_length_and_bitrate() -> Result<()> {
    // Sample rates differ in Vorbis and Speex, pre-skips in Opus. The audio packets contain
    // 1237, 2618 and 2950 bytes respectively. File sizes include all headers as well.
    for (ext, long, short_ms, long_ms, audio, overall) in [
        ("ogg", VORBIS, 70, 1000, 9, 61),
        ("opus", OPUS, 70, 1000, 20, 23),
        ("spx", SPEEX, 291, 995, 18, 21),
    ] {
        let (_dir, path) = fixture(ext)?;
        let short = fs::read(&path)?;
        assert_eq!(
            read(&path)?.properties.duration(),
            Duration::from_millis(short_ms)
        );
        fs::write(&path, long)?;
        assert_eq!(
            read(&path)?.properties.duration(),
            Duration::from_millis(long_ms)
        );
        for chain in [[&short[..], long], [long, &short[..]]] {
            fs::write(&path, chain.concat())?;
            let properties = read(&path)?.properties;
            assert_eq!(
                properties.duration(),
                Duration::from_millis(short_ms + long_ms),
                "{ext}"
            );
            assert_eq!(properties.audio_bitrate(), Some(audio));
            assert_eq!(properties.overall_bitrate(), Some(overall));
        }
    }
    Ok(())
}

#[test]
fn chained_ogg_with_an_unknown_length() -> Result<()> {
    // A different codec, or a recording cut off before the last page.
    let end = OPUS.windows(4).rposition(|w| w == b"OggS").unwrap();
    for (ext, next) in [("opus", VORBIS), ("opus", &OPUS[..end]), ("spx", OPUS)] {
        let (_dir, path) = fixture(ext)?;
        let short = fs::read(&path)?;
        fs::write(&path, [short.as_slice(), next].concat())?;
        let before = read(&path)?;
        assert!(before.properties.duration().is_zero());
        assert_eq!(before.properties.audio_bitrate(), None);
        assert_eq!(before.properties.overall_bitrate(), None);
        change(&before, &edit(Title, "Radio"))?.save(&path)?;
        assert!(fs::read(&path)?.ends_with(next));
    }
    Ok(())
}

#[test]
fn chained_ogg_cannot_take_a_missing_setup_packet_from_the_next_stream() -> Result<()> {
    let (_dir, path) = fixture("ogg")?;
    // A save puts the Vorbis setup packet on a page of its own.
    change(&read(&path)?, &edit(Title, "One"))?.save(&path)?;
    let first = fs::read(&path)?;
    let setup = first.windows(7).position(|w| w == b"\x05vorbis").unwrap();
    let cut = first[..setup]
        .windows(4)
        .rposition(|w| w == b"OggS")
        .unwrap();
    let broken = [&first[..cut], VORBIS].concat();
    fs::write(&path, &broken)?;
    assert!(read(&path).is_err());
    assert!(
        VorbisComments::new()
            .save_to_path(&path, WriteOptions::new())
            .is_err()
    );
    assert_eq!(fs::read(&path)?, broken);
    Ok(())
}

#[test]
fn chained_ogg_edits_only_the_first_stream() -> Result<()> {
    for (ext, long) in [("ogg", VORBIS), ("opus", OPUS), ("spx", SPEEX)] {
        let (_dir, path) = fixture(ext)?;
        let short = fs::read(&path)?;
        for (first, second) in [(&short[..], long), (long, &short[..])] {
            fs::write(&path, [first, second].concat())?;
            let before = read(&path)?;
            assert_eq!(before.fields.contains_key(&Title), first == long);
            // Grow the comment across pages, so the sequence numbers in the first stream change.
            let title = "New title".repeat(2000);
            let saved = change(&before, &edit(Title, &title))?.save(&path)?;
            assert!(fs::read(&path)?.ends_with(second), "{ext}");
            assert_eq!(saved.fields[&Title], [title]);
            assert_eq!(saved.properties.duration(), before.properties.duration());
            assert_eq!(
                saved.properties.audio_bitrate(),
                before.properties.audio_bitrate()
            );

            let remove =
                settings(|rules| rules.choose(saved.format, Location::Vorbis, Use::Remove));
            let data = tags::read(&path, &remove)?;
            change(&data, &Fields::new())?.save(&path)?;
            assert!(!read(&path)?.fields.contains_key(&Title));
            assert!(fs::read(&path)?.ends_with(second), "{ext}");
        }
    }
    Ok(())
}
