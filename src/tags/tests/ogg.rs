use super::{Result, Title, change, edit, fixture, fs, read, settings, write};
use crate::tags::{self, Fields, Location, Use};
use lofty::{config::WriteOptions, ogg::tag::VorbisComments, tag::TagExt};
use std::{path::Path, process::Command, time::Duration};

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
// These are the same ones, but the pages of the comments and the first page of sound are a single one.
const JOINED: [&[u8]; 3] = [
    include_bytes!("joined.ogg"),
    include_bytes!("joined.opus"),
    include_bytes!("joined.spx"),
];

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

/// The sound as it is stored, and as it is played, by FFmpeg. The first one says nothing about the start
/// of the file, without which nothing plays.
fn sound(path: &Path) -> Vec<u8> {
    let mut ffmpeg = Command::new("ffmpeg");
    ffmpeg.args(["-v", "quiet", "-i"]).arg(path);
    ffmpeg.args(["-c", "copy", "-f", "md5", "-", "-f", "md5", "-"]);
    ffmpeg.output().unwrap().stdout
}

fn pages(mut bytes: &[u8]) -> Vec<&[u8]> {
    let mut pages = Vec::new();
    while !bytes.is_empty() {
        let (header, segments) = bytes.split_at(27);
        let sizes = &segments[..usize::from(header[26])];
        let size: usize = sizes.iter().map(|size| usize::from(*size)).sum();
        let (page, rest) = bytes.split_at(header.len() + sizes.len() + size);
        pages.push(page);
        bytes = rest;
    }
    pages
}

/// How the checksum of a page differs from the right one, which is zero for a page that is fine.
fn error(page: &[u8]) -> u32 {
    let (before, rest) = page.split_at(22);
    let (stated, after) = rest.split_at(4);
    let bytes = before.iter().chain(&[0; 4]).chain(after);
    let right = bytes.fold(0, |sum, byte| {
        (0..8).fold(sum ^ (u32::from(*byte) << 24), |sum, _| {
            (sum << 1) ^ if sum >> 31 == 1 { 0x04c1_1db7 } else { 0 }
        })
    });
    right ^ u32::from_le_bytes(stated.try_into().unwrap())
}

/// Players skip a page with a wrong checksum. After a save that made it right, they would play the noise
/// in it.
#[test]
fn a_damaged_page_stays_as_it_is() -> Result<()> {
    for (file, first) in [(VORBIS, 2), (OPUS, 2), (SPEEX, 2), (FLAC, 4)] {
        let mut damaged = file.to_vec();
        let start = pages(file)[..first].concat().len();
        damaged[start + 200] ^= 1;
        let (_dir, path) = fixture("ogg")?;
        fs::write(&path, &damaged)?;
        let before = sound(&path);
        // The comments need more pages for this, so all that follow get other numbers.
        change(&read(&path)?, &edit(Title, &"Long ".repeat(4000)))?.save(&path)?;
        let saved = fs::read(&path)?;
        let (old, new) = (&pages(&damaged)[first..], pages(&saved));
        let new = &new[new.len() - old.len()..];
        assert_ne!(error(old[0]), 0);
        for (old, new) in old.iter().zip(new) {
            assert_ne!(old[18..22], new[18..22]);
            assert!(old[..18] == new[..18] && old[26..] == new[26..]);
            assert_eq!(error(old), error(new));
        }
        assert_eq!(sound(&path), before);
    }
    Ok(())
}

/// The first sound can be on the page on which the comments end. A save makes a new page for it, whose
/// checksum would hide that the sound is damaged. A page can also break off before it ends. Players skip
/// that one and find the next, which a save must not take for a part of it.
#[test]
fn a_damaged_page_that_a_save_would_make_worse_is_refused() -> Result<()> {
    let damage = |file: &&[u8]| {
        let mut damaged = file.to_vec();
        damaged[pages(file)[..2].concat().len() - 20] ^= 1;
        damaged
    };
    let mut files: Vec<_> = JOINED.iter().map(damage).collect();
    // The whole page follows, as after a download that went on too early.
    let (first, rest) = VORBIS.split_at(pages(VORBIS)[0].len());
    files.push([first, &rest[..118], rest].concat());
    // The next page begins in the last bytes of the one that breaks off.
    let end = pages(VORBIS)[1].len();
    files.extend((1..=3).map(|missing| [first, &rest[..end - missing], rest].concat()));
    // The end of the comments is missing.
    let (start, sound) = OPUS.split_at(pages(OPUS)[..2].concat().len());
    files.push([&start[..start.len() - 5], sound].concat());
    for damaged in files {
        let (_dir, path) = fixture("ogg")?;
        fs::write(&path, &damaged)?;
        let error = change(&read(&path)?, &edit(Title, "S"))?.save(&path);
        let error = error.unwrap_err();
        assert!(error.reason().contains("is damaged"), "{error}");
        assert!(write(&path, &edit(Title, "S")).is_err());
        assert_eq!(fs::read(&path)?, damaged);
    }
    Ok(())
}

/// New comments replace the damage.
#[test]
fn a_save_repairs_damaged_comments() -> Result<()> {
    let (_dir, path) = fixture("opus")?;
    fs::write(&path, OPUS)?;
    let whole = sound(&path);
    let mut damaged = OPUS.to_vec();
    // This is the last letter of the comments.
    damaged[pages(OPUS)[..2].concat().len() - 1] ^= 1;
    fs::write(&path, damaged)?;
    change(&read(&path)?, &edit(Title, "S"))?.save(&path)?;
    assert!(pages(&fs::read(&path)?).iter().all(|page| error(page) == 0));
    assert_eq!(sound(&path), whole);
    Ok(())
}

/// The first sound can be on the page on which the comments end. A save makes a new page for it.
#[test]
fn sound_on_a_page_with_comments_stays() -> Result<()> {
    let long = "Long ".repeat(4000);
    for file in JOINED {
        for titles in [["S", &long], [&long, "S"]] {
            let (_dir, path) = fixture("ogg")?;
            fs::write(&path, file)?;
            let before = sound(&path);
            assert_ne!(before, b"");
            // The second save finds the page that the first one made.
            for title in titles {
                change(&read(&path)?, &edit(Title, title))?.save(&path)?;
                assert_eq!(sound(&path), before);
                let saved = fs::read(&path)?;
                let errors = pages(&saved).into_iter().map(error);
                assert_eq!(errors.max(), Some(0));
            }
        }
    }
    Ok(())
}
