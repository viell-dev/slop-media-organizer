use super::{
    Field::{
        Album, AlbumArtist, AlbumArtistSort, AlbumSort, Artist, ArtistSort, Comment, Composer,
        ComposerSort, Date, DiscNumber, DiscTotal, Genre, Title, TitleSort, TrackNumber,
        TrackTotal,
    },
    Fields, Native, Result, open, read, write,
};
use lofty::{
    ape::ApeItem,
    config::WriteOptions,
    id3::v2::Id3v2Tag,
    mp4::{Atom, AtomData, AtomIdent},
    tag::{Accessor, ItemValue, TagExt},
};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn fixture(ext: &str) -> Result<(tempfile::TempDir, PathBuf)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    fs::create_dir_all(root.join("target"))?;
    let dir = tempfile::tempdir_in(root.join("target"))?;
    let name = format!("tone.{ext}");
    let path = dir.path().join(&name);
    fs::copy(root.join("tests/fixtures").join(name), &path)?;
    Ok((dir, path))
}

fn freeform() -> AtomIdent<'static> {
    AtomIdent::Freeform {
        mean: "org.example".into(),
        name: "EXTRA".into(),
    }
}

fn seed(path: &Path) -> Result<()> {
    let mut tag = open(path)?.3;
    match &mut tag {
        Native::Id3(t) => {
            t.insert_user_text("EXTRA".into(), "keep".into());
        }
        Native::Ape(t) => t.insert(ApeItem::new(
            "Extra".into(),
            ItemValue::Text("keep".into()),
        )?),
        Native::Vorbis(t) => {
            t.push("EXTRA".into(), "keep".into());
            t.push("Title".into(), "old".into());
        }
        Native::Mp4(t) => t.insert(Atom::new(freeform(), AtomData::UTF8("keep".into()))),
        Native::Riff(t) => t.insert("IXYZ".into(), "keep".into()),
        Native::Aiff(t) => t.copyright = Some("keep".into()),
    }
    tag.apply(&Fields::from([(Artist, vec!["Original".into()])]))?;
    tag.save(path)
}

fn assert_extra(tag: &Native) {
    let value = match tag {
        Native::Id3(t) => t.get_user_text("EXTRA"),
        Native::Ape(t) => t.get("Extra").and_then(|i| i.text_values()?.next()),
        Native::Vorbis(t) => t.get("EXTRA"),
        Native::Mp4(t) => t
            .get(&freeform())
            .and_then(|atom| match atom.data().next()? {
                AtomData::UTF8(s) => Some(s.as_str()),
                _ => None,
            }),
        Native::Riff(t) => t.get("IXYZ"),
        Native::Aiff(t) => t.copyright(),
    };
    assert_eq!(value, Some("keep"));
}

// These tiny, single-stream fixtures have contiguous audio. Ogg has a
// separate final audio page. Compare its body, excluding the page header,
// lacing table and checksum which can change when headers are repaginated.
fn payload<'a>(ext: &str, data: &'a [u8]) -> &'a [u8] {
    let find = |key: &[u8]| data.windows(key.len()).position(|w| w == key).unwrap();
    let word = |offset| <[u8; 4]>::try_from(&data[offset..offset + 4]).unwrap();
    match ext {
        "mp3" => {
            let size = word(6)
                .iter()
                .fold(0usize, |size, &b| size * 128 + b as usize);
            &data[10 + size..]
        }
        "flac" => {
            let mut pos = 4;
            loop {
                let header = u32::from_be_bytes(word(pos));
                pos += 4 + (header & 0xff_ffff) as usize;
                if header >> 31 != 0 {
                    break &data[pos..];
                }
            }
        }
        "ogg" | "opus" => {
            let pos = data.windows(4).rposition(|w| w == b"OggS").unwrap();
            &data[pos + 27 + data[pos + 26] as usize..]
        }
        "m4a" => {
            let pos = find(b"mdat") - 4;
            &data[pos + 8..pos + u32::from_be_bytes(word(pos)) as usize]
        }
        "wav" => {
            let pos = find(b"data") + 4;
            &data[pos + 4..pos + 4 + u32::from_le_bytes(word(pos)) as usize]
        }
        "aiff" => {
            let pos = find(b"SSND") + 4;
            &data[pos + 12..pos + 4 + u32::from_be_bytes(word(pos)) as usize]
        }
        "wv" => {
            let mut pos = 0;
            while data[pos..].starts_with(b"wvpk") {
                pos += 8 + u32::from_le_bytes(word(pos + 4)) as usize;
            }
            &data[..pos]
        }
        _ => unreachable!(),
    }
}

fn round_trip(ext: &str) -> Result<()> {
    let (_dir, path) = fixture(ext)?;
    let before = fs::read(&path)?;
    let initial = read(&path)?;
    assert_eq!(initial.size, before.len() as u64);
    assert!(initial.properties.duration().as_millis() > 0);
    assert_eq!(initial.properties.channels(), Some(1));
    assert!(initial.properties.sample_rate().is_some());
    assert!(initial.properties.audio_bitrate().is_some());
    seed(&path)?;
    let mut edits = Fields::from([(Title, vec!["New".into()]), (Comment, vec!["Note".into()])]);
    if ext != "aiff" {
        for (field, value) in [
            (Album, "Collection"),
            (Composer, "Writer"),
            (Genre, "Tone"),
            (Date, "2025-03"),
            (TrackNumber, "3"),
        ] {
            edits.insert(field, vec![value.into()]);
        }
    }
    if !matches!(ext, "wav" | "aiff") {
        for (field, value) in [
            (TrackTotal, "12"),
            (DiscNumber, "1"),
            (DiscTotal, "2"),
            (TitleSort, "A"),
            (ArtistSort, "B"),
            (AlbumSort, "C"),
            (AlbumArtistSort, "D"),
            (ComposerSort, "E"),
        ] {
            edits.insert(field, vec![value.into()]);
        }
        edits.insert(AlbumArtist, vec!["First".into(), "Second".into()]);
    }
    write(&path, &edits)?;
    edits.insert(Artist, vec!["Original".into()]);
    let after = read(&path)?;
    assert_eq!(after.format, initial.format);
    assert_eq!(after.fields, edits);
    if edits.contains_key(&DiscTotal) {
        let changes = Fields::from([(TrackNumber, vec!["4".into()]), (DiscTotal, vec![])]);
        write(&path, &changes)?;
        edits.insert(TrackNumber, vec!["4".into()]);
        edits.remove(&DiscTotal);
        assert_eq!(read(&path)?.fields, edits);
    }
    assert_extra(&open(&path)?.3);
    let bytes = fs::read(path)?;
    assert_ne!(payload(ext, &before), []);
    assert_eq!(payload(ext, &before), payload(ext, &bytes));
    Ok(())
}

#[test]
fn mp3() -> Result<()> {
    round_trip("mp3")
}
#[test]
fn flac() -> Result<()> {
    round_trip("flac")
}
#[test]
fn vorbis() -> Result<()> {
    round_trip("ogg")
}
#[test]
fn opus() -> Result<()> {
    round_trip("opus")
}
#[test]
fn mp4() -> Result<()> {
    round_trip("m4a")
}
#[test]
fn wave() -> Result<()> {
    round_trip("wav")
}
#[test]
fn aiff() -> Result<()> {
    round_trip("aiff")
}
#[test]
fn wavpack() -> Result<()> {
    round_trip("wv")
}

#[test]
fn existing_v23() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let mut tag = Id3v2Tag::new();
    tag.set_title("First".into());
    tag.save_to_path(&path, WriteOptions::new().use_id3v23(true))?;
    let edits = Fields::from([
        (Title, vec!["Second".into()]),
        (Date, vec!["2024-06-05".into()]),
    ]);
    write(&path, &edits)?;
    assert_eq!(&fs::read(&path)?[..4], b"ID3\x03");
    assert_eq!(read(&path)?.fields, edits);
    for (field, values) in [
        (TitleSort, vec!["A".into()]),
        (Date, vec!["2024-06".into()]),
        (Artist, vec!["A".into(), "B".into()]),
    ] {
        assert!(write(&path, &Fields::from([(field, values)])).is_err());
    }
    Ok(())
}

#[test]
fn unsupported_changes_never_reach_disk() -> Result<()> {
    for ext in ["wav", "aiff", "m4a"] {
        let (_dir, path) = fixture(ext)?;
        let before = fs::read(&path)?;
        assert!(
            write(
                &path,
                &Fields::from([
                    (Title, vec!["New".into()]),
                    (DiscTotal, vec!["65536".into()])
                ])
            )
            .is_err()
        );
        assert_eq!(before, fs::read(path)?);
    }
    Ok(())
}

#[test]
fn id3_keys_and_partial_pairs() -> Result<()> {
    use lofty::id3::v2::FrameId;
    let mut tag = Native::Id3(Id3v2Tag::new());
    let edits = Fields::from([
        (Artist, vec!["A/B".into(), "C".into()]),
        (TrackNumber, vec!["03".into()]),
        (TrackTotal, vec!["12".into()]),
        (DiscNumber, vec!["1".into()]),
        (DiscTotal, vec!["2".into()]),
    ]);
    tag.apply(&edits)?;
    assert_eq!(tag.fields(), edits);
    tag.apply(&Fields::from([(DiscNumber, vec!["2".into()])]))?;
    let Native::Id3(id3) = tag else {
        unreachable!()
    };
    for (key, value) in [("TRCK", "03/12"), ("TPOS", "2/2"), ("TPE1", "A/B\0C")] {
        assert_eq!(id3.get_text(&FrameId::new(key)?), Some(value));
    }
    Ok(())
}

#[test]
fn vorbis_total_aliases() -> Result<()> {
    let mut comments = lofty::ogg::tag::VorbisComments::new();
    comments.push("TotalTracks".into(), "8".into());
    let mut tag = Native::Vorbis(comments);
    assert_eq!(tag.fields()[&TrackTotal], ["8"]);
    tag.apply(&Fields::from([(TrackTotal, vec!["9".into()])]))?;
    let Native::Vorbis(comments) = tag else {
        unreachable!()
    };
    for key in ["TOTALTRACKS", "TRACKTOTAL"] {
        assert_eq!(comments.get_all(key).collect::<Vec<_>>(), ["9"]);
    }
    Ok(())
}

#[test]
fn id3_takes_precedence_over_riff() -> Result<()> {
    use lofty::{file::AudioFile, iff::wav::WavFile};
    let (_dir, path) = fixture("wav")?;
    seed(&path)?;
    let mut tag = Id3v2Tag::new();
    tag.set_title("First".into());
    tag.save_to_path(&path, WriteOptions::new())?;
    assert_eq!(
        read(&path)?.fields,
        Fields::from([(Title, vec!["First".into()])])
    );
    let edits = Fields::from([(Title, vec!["Second".into()])]);
    write(&path, &edits)?;
    assert_eq!(read(&path)?.fields, edits);
    let mut file = WavFile::read_from(
        &mut fs::File::open(path)?,
        lofty::config::ParseOptions::new(),
    )?;
    assert_extra(&Native::Riff(file.remove_riff_info().unwrap()));
    Ok(())
}

#[test]
fn id3_takes_precedence_over_ape_and_id3v1() -> Result<()> {
    use lofty::{ape::ApeTag, file::AudioFile, id3::v1::Id3v1Tag, mpeg::MpegFile};
    let (_dir, path) = fixture("mp3")?;
    let mut legacy = Id3v1Tag::default();
    legacy.set_title("Legacy".into());
    legacy.save_to_path(&path, WriteOptions::new())?;
    let mut ape = ApeTag::new();
    ape.set_title("Alternate".into());
    ape.save_to_path(&path, WriteOptions::new())?;
    let mut primary = Id3v2Tag::new();
    primary.set_title("First".into());
    primary.save_to_path(&path, WriteOptions::new())?;
    assert_eq!(read(&path)?.fields[&Title], ["First"]);
    write(&path, &Fields::from([(Title, vec!["Second".into()])]))?;
    let file = MpegFile::read_from(
        &mut fs::File::open(path)?,
        lofty::config::ParseOptions::new(),
    )?;
    assert_eq!(file.id3v2().unwrap().title().as_deref(), Some("Second"));
    assert_eq!(file.ape().unwrap().title().as_deref(), Some("Alternate"));
    assert_eq!(file.id3v1().unwrap().title().as_deref(), Some("Legacy"));
    Ok(())
}
