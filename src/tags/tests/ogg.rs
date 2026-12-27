use super::{Result, Title, change, edit, fixture, fs, read, settings};
use crate::tags::{self, Fields, Location, Use};
use lofty::{config::WriteOptions, ogg::tag::VorbisComments, tag::TagExt};
use std::time::Duration;

// Each goes with the shorter tone of the same format in tests/fixtures.
// ffmpeg -f lavfi -i sine=r=16000:d=1 -metadata title=Second -fflags +bitexact -flags:a +bitexact
//     -serial_offset 1 -c:a libvorbis second.ogg
// or: -serial_offset 1 -c:a libopus -application lowdelay -b:a 12k second.opus
// or: -serial_offset 1 -c:a libspeex second.spx (use sine=r=8000:d=1)
// ffmpeg -f lavfi -i sine=r=16000:d=1 -c:a pcm_s16le second.wav
// ffmpeg -f lavfi -i color=navy:s=8x8 -frames:v 1 -threads 1 cover.png
// flac --ogg --serial-number=1 --picture=cover.png --padding=16 --tag=TITLE=Second second.wav
const FLAC: &[u8] = include_bytes!("second.oga");
const VORBIS: &[u8] = include_bytes!("second.ogg");
const OPUS: &[u8] = include_bytes!("second.opus");
const SPEEX: &[u8] = include_bytes!("second.spx");

#[test]
fn ogg_flac_with_an_unknown_header_count_keeps_the_picture_block() -> Result<()> {
    let (_dir, path) = fixture("oga")?;
    let short = fs::read(&path)?;
    let mut first = FLAC.to_vec();
    first[35..37].fill(0);
    fs::write(&path, [first, short.clone()].concat())?;
    let data = read(&path)?;
    assert_eq!(data.properties.sample_rate(), Some(16000));
    assert_eq!(data.properties.bit_depth(), Some(16));
    assert_eq!(data.properties.duration(), Duration::from_millis(1070));
    let picture = tags::picture(&path)?.unwrap();
    assert!(picture.starts_with(b"\x89PNG"));
    let saved = change(&data, &edit(Title, "Broadcast"))?.save(&path)?;
    assert_eq!(tags::picture(&path)?, Some(picture));
    assert_eq!(saved.fields[&Title], ["Broadcast"]);
    assert_eq!(saved.properties.duration(), data.properties.duration());
    // The picture and padding lie between the comments and audio. They have their own packets.
    let pages: Vec<_> = FLAC
        .windows(4)
        .enumerate()
        .filter_map(|(i, b)| (b == b"OggS").then_some(i))
        .collect();
    assert!(fs::read(&path)?.ends_with(&[&FLAC[pages[2]..], &short].concat()));
    let remove = settings(|rules| rules.choose(data.format, Location::Vorbis, Use::Remove));
    change(&tags::read(&path, &remove)?, &Fields::new())?.save(&path)?;
    assert_eq!(tags::picture(&path)?, None);
    assert!(fs::read(&path)?.ends_with(&[&FLAC[pages[3]..], &short].concat()));
    Ok(())
}

#[test]
fn ogg_flac_refuses_bad_headers_before_writing() -> Result<()> {
    let (_dir, path) = fixture("oga")?;
    let short = fs::read(&path)?;
    // Mapping version, count of header packets, last-block flag and comment length.
    for offset in [33, 36, 107, 110] {
        let mut bytes = short.clone();
        bytes[offset] ^= if offset == 107 { 0x80 } else { 2 };
        fs::write(&path, &bytes)?;
        assert!(read(&path).is_err(), "{offset}");
        assert!(
            VorbisComments::new()
                .save_to_path(&path, WriteOptions::new())
                .is_err()
        );
        assert_eq!(fs::read(&path)?, bytes);
    }
    // A missing comment cannot come from the next stream.
    fs::write(&path, [&short[..79], FLAC].concat())?;
    assert!(read(&path).is_err());
    Ok(())
}

#[test]
fn chained_ogg_length_and_bitrate() -> Result<()> {
    // Sample rates differ in FLAC, Vorbis and Speex, pre-skips in Opus. The audio packets
    // contain 7331, 1237, 2618 and 2950 bytes respectively. File sizes include headers too.
    for (ext, long, short_ms, long_ms, audio, overall) in [
        ("oga", FLAC, 70, 1000, 55, 59),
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
    for (ext, next) in [
        ("oga", VORBIS),
        ("opus", VORBIS),
        ("opus", &OPUS[..end]),
        ("spx", OPUS),
    ] {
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
    for (ext, long) in [
        ("oga", FLAC),
        ("ogg", VORBIS),
        ("opus", OPUS),
        ("spx", SPEEX),
    ] {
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
