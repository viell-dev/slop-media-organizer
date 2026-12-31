use super::{
    Custom, Error,
    Field::{
        Album, AlbumArtist, AlbumArtistSort, AlbumSort, Artist, ArtistSort, Comment, Composer,
        ComposerSort, DiscNumber, DiscTotal, Genre, ReleaseDate, Title, TitleSort, TrackNumber,
        TrackTotal,
    },
    Fields, Format, Id3Version, Location, Metadata, Native, Rules, TagKind, Use, open, plan,
    save::Change,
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

mod aac;
mod added;
mod chapters;
mod data;
mod dates;
mod dsd;
mod fields;
mod id3;
mod kept;
mod limits;
mod lyrics;
mod mp4;
mod musepack;
mod musicians;
mod ogg;
mod others;
mod pictures;
mod ratings;
mod rf64;
mod split;
mod tak;
mod tta;
mod video;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn read(path: &Path) -> std::result::Result<Metadata, Error> {
    super::read(path, &Custom::default())
}

fn write(path: &Path, changes: &Fields) -> std::result::Result<(), Error> {
    super::write(path, changes, &Custom::default())
}

fn settings(configure: impl FnOnce(&mut Rules)) -> Custom {
    let mut custom = Custom::default();
    let mut rules = Rules::default();
    configure(&mut rules);
    custom.set_rules(rules);
    custom
}

fn same_version() -> Custom {
    settings(|rules| rules.id3 = Id3Version::Same)
}

fn change(data: &Metadata, edits: &Fields) -> std::result::Result<Change, Error> {
    Ok(Change::new(data, plan(data, edits, None)?))
}

fn native(path: &Path, art: bool, at: Location) -> Result<Native> {
    let opened = open(path, art)?;
    Ok(opened
        .natives
        .into_iter()
        .find(|tag| tag.kind().location() == at)
        .unwrap())
}

fn vorbis(data: &Metadata) -> &super::Items {
    items(data, Location::Vorbis)
}

fn items(data: &Metadata, at: Location) -> &super::Items {
    data.tags.get(at).unwrap().1
}

pub(super) fn fixture(ext: &str) -> Result<(tempfile::TempDir, PathBuf)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    fs::create_dir_all(root.join("target"))?;
    let dir = tempfile::tempdir_in(root.join("target"))?;
    let name = format!("tone.{ext}");
    let path = dir.path().join(&name);
    let source = if ext == "ape" {
        root.join("crates/lofty/tests/files/assets/minimal/full_test.ape")
    } else {
        root.join("tests/fixtures").join(name)
    };
    fs::copy(source, &path)?;
    Ok((dir, path))
}

fn freeform() -> AtomIdent<'static> {
    AtomIdent::Freeform {
        mean: "org.example".into(),
        name: "EXTRA".into(),
    }
}

pub(super) fn seed(path: &Path) -> Result<()> {
    let options = WriteOptions::new();
    match path.extension().unwrap().to_str().unwrap() {
        "mp3" | "mp2" => {
            let mut tag = Id3v2Tag::new();
            tag.insert_user_text("EXTRA".into(), "keep".into());
            tag.save_to_path(path, options)?;
        }
        "wma" => {
            let edits = vec![("Extra".into(), vec!["keep".into()])];
            super::asf::save(path, Some(&edits), None)?;
        }
        "wv" | "mpc" | "tak" => {
            let mut tag = lofty::ape::ApeTag::new();
            tag.insert(ApeItem::new(
                "Extra".into(),
                ItemValue::Text("keep".into()),
            )?);
            let mut file = fs::File::options().read(true).write(true).open(path)?;
            tag.save_to_format(&mut file, lofty::file::FileType::WavPack, options)?;
        }
        "aac" | "tta" => {
            let tag = tag(4, 0, &frame(*b"TXXX", 0, b"\x03EXTRA\0keep"));
            fs::write(path, [tag, fs::read(path)?].concat())?;
        }
        "flac" | "oga" | "ogg" | "opus" | "spx" => {
            fields::seed_comments(path, &[("EXTRA", "keep"), ("Title", "old")])?;
        }
        "m4a" => {
            let mut tag = lofty::mp4::Ilst::default();
            tag.insert(Atom::new(freeform(), AtomData::UTF8("keep".into())));
            tag.save_to_path(path, options)?;
        }
        "mka" | "webm" => {
            let mut tag = super::Matroska::new(TagKind::MatroskaAudio);
            tag.replace("30:EXTRA", &["keep".into()])?;
            tag.save(path)?;
        }
        "wav" => fields::seed_info(path, &[(b"IXYZ", "keep")])?,
        "aiff" => append_chunk(path, *b"(c) ", b"keep")?,
        "dsf" | "dff" => dsd::give(path, &tag(4, 0, &frame(*b"TXXX", 0, b"\x03EXTRA\0keep")))?,
        _ => unreachable!(),
    }
    Ok(write(path, &edit(Artist, "Original"))?)
}

pub(super) fn assert_extra(path: &Path) -> Result<()> {
    let (at, key) = match path.extension().unwrap().to_str().unwrap() {
        "mp3" | "mp2" | "aac" | "tta" | "dsf" | "dff" => (Location::Id3, "TXXX:EXTRA"),
        "wma" => (Location::Asf, "Extra"),
        "wv" | "mpc" | "tak" => (Location::Ape, "Extra"),
        "flac" | "oga" | "ogg" | "opus" | "spx" => (Location::Vorbis, "EXTRA"),
        "m4a" => (Location::Mp4, "----:org.example:EXTRA"),
        "mka" | "webm" => (Location::MatroskaAudio, "30:EXTRA"),
        "wav" => (Location::Riff, "IXYZ"),
        "aiff" => (Location::Aiff, "(c) "),
        _ => unreachable!(),
    };
    assert_eq!(native(path, true, at)?.items().get(key), ["keep"]);
    Ok(())
}

// These tiny, single-stream fixtures have contiguous audio. Ogg has a
// separate final audio page. Compare its body, excluding the page header,
// lacing table and checksum which can change when headers are repaginated.
pub(super) fn payload<'a>(ext: &str, data: &'a [u8]) -> &'a [u8] {
    let find = |key: &[u8]| data.windows(key.len()).position(|w| w == key).unwrap();
    let word = |offset| <[u8; 4]>::try_from(&data[offset..offset + 4]).unwrap();
    let long =
        |offset, number: fn([u8; 8]) -> u64| number(data[offset..offset + 8].try_into().unwrap());
    match ext {
        // A sample can have no tag before its first save or after removing its last frame.
        "mp3" | "mp2" | "aac" | "tta" if !data.starts_with(b"ID3") => data,
        "mp3" | "mp2" | "aac" | "tta" => {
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
        "oga" | "ogg" | "opus" | "spx" => {
            let pos = data.windows(4).rposition(|w| w == b"OggS").unwrap();
            &data[pos + 27 + data[pos + 26] as usize..]
        }
        "m4a" => {
            let pos = find(b"mdat") - 4;
            &data[pos + 8..pos + u32::from_be_bytes(word(pos)) as usize]
        }
        "mka" | "webm" => {
            let pos = find(b"\x1f\x43\xb6\x75");
            let end = data.windows(4).rposition(|w| w == b"\x1c\x53\xbb\x6b");
            &data[pos..end.unwrap()]
        }
        "wav" => {
            let pos = find(b"data") + 4;
            &data[pos + 4..pos + 4 + u32::from_le_bytes(word(pos)) as usize]
        }
        "aiff" => {
            let pos = find(b"SSND") + 4;
            &data[pos + 12..pos + 4 + u32::from_be_bytes(word(pos)) as usize]
        }
        "dsf" => &data[92..80 + usize::try_from(long(84, u64::from_le_bytes)).unwrap()],
        "dff" => {
            let pos = data.windows(4).rposition(|w| w == b"DSD ").unwrap() + 4;
            &data[pos + 8..pos + 8 + usize::try_from(long(pos, u64::from_be_bytes)).unwrap()]
        }
        "wma" => &data[usize::try_from(long(16, u64::from_le_bytes)).unwrap()..],
        "wv" => {
            let mut pos = 0;
            while data[pos..].starts_with(b"wvpk") {
                pos += 8 + u32::from_le_bytes(word(pos + 4)) as usize;
            }
            &data[..pos]
        }
        "mpc" | "tak" => {
            let tag = data.windows(8).position(|w| w == b"APETAGEX");
            &data[..tag.unwrap_or(data.len())]
        }
        _ => unreachable!(),
    }
}

fn round_trip(ext: &str) -> Result<()> {
    let (_dir, path) = fixture(ext)?;
    let before = fs::read(&path)?;
    let initial = read(&path)?;
    assert_eq!(initial.version.size, before.len() as u64);
    assert!(initial.properties.duration().as_millis() > 0);
    // Musepack always has two.
    let channels = if ext == "mpc" { 2 } else { 1 };
    assert_eq!(initial.properties.channels(), Some(channels));
    assert!(initial.properties.sample_rate().is_some());
    // The player only tells how much space each second of a Matroska file takes.
    let properties = &initial.properties;
    let bitrate = properties.audio_bitrate().or(properties.overall_bitrate());
    assert!(bitrate.is_some());
    seed(&path)?;
    let mut edits = Fields::from([(Title, vec!["New".into()]), (Comment, vec!["Note".into()])]);
    if ext != "aiff" {
        for (field, value) in [
            (Album, "Collection"),
            (Composer, "Writer"),
            (Genre, "Tone"),
            (ReleaseDate, "2025-03"),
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
    // Some encoders name themselves.
    let encoder = initial.fields.get_key_value(&super::Field::Encoder);
    edits.extend(encoder.map(|(field, values)| (*field, values.clone())));
    if ext == "aiff" {
        // The seeded extra of this format is its copyright chunk, which is a field.
        edits.insert(super::Field::Copyright, vec!["keep".into()]);
    }
    let after = read(&path)?;
    assert_eq!(after.format, initial.format);
    assert_eq!(after.fields, edits);
    assert!(edits.keys().all(|&field| after.in_file().has_place(field)));
    if edits.contains_key(&DiscTotal) {
        let changes = Fields::from([(TrackNumber, vec!["4".into()]), (DiscTotal, vec![])]);
        write(&path, &changes)?;
        edits.insert(TrackNumber, vec!["4".into()]);
        edits.remove(&DiscTotal);
        assert_eq!(read(&path)?.fields, edits);
    }
    assert_extra(&path)?;
    let bytes = fs::read(path)?;
    assert_ne!(payload(ext, &before), b"");
    assert_eq!(payload(ext, &before), payload(ext, &bytes));
    Ok(())
}

#[test]
fn round_trip_in_every_format() -> Result<()> {
    for ext in fields::FORMATS.into_iter().chain(["mp2"]) {
        round_trip(ext)?;
    }
    Ok(())
}

#[test]
fn existing_v23() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let mut tag = Id3v2Tag::new();
    tag.set_title("First".into());
    tag.save_to_path(&path, WriteOptions::new().use_id3v23(true))?;
    let edits = Fields::from([
        (Title, vec!["Second".into()]),
        (ReleaseDate, vec!["2024-06-05".into()]),
    ]);
    let custom = same_version();
    let initial = super::read(&path, &custom)?;
    change(&initial, &edits)?.save(&path).unwrap();
    assert_eq!(&fs::read(&path)?[..4], b"ID3\x03");
    assert_eq!(read(&path)?.fields, edits);
    let error = super::write(&path, &edit(ReleaseDate, "2024-06"), &custom).unwrap_err();
    assert!(matches!(
        error,
        Error::InvalidValue {
            field: ReleaseDate,
            ..
        }
    ));
    super::write(
        &path,
        &Fields::from([(Artist, vec!["A".into(), "B".into()])]),
        &custom,
    )?;
    assert_eq!(read(&path)?.fields[&Artist], ["A; B"]);
    Ok(())
}

#[test]
fn unsupported_changes_never_reach_disk() -> Result<()> {
    let custom = settings(|rules| {
        for format in [Format::Wav, Format::Aiff] {
            rules.choose(format, Location::Id3, Use::Ignore);
        }
    });
    for ext in ["wav", "aiff", "m4a"] {
        let (_dir, path) = fixture(ext)?;
        let before = fs::read(&path)?;
        assert!(
            super::write(
                &path,
                &Fields::from([
                    (Title, vec!["New".into()]),
                    (DiscTotal, vec!["65536".into()])
                ]),
                &custom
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
    let (_dir, path) = fixture("mp3")?;
    bare_mp3(&path)?;
    let edits = Fields::from([
        (Artist, vec!["A/B".into(), "C".into()]),
        (TrackNumber, vec!["03".into()]),
        (TrackTotal, vec!["12".into()]),
        (DiscNumber, vec!["1".into()]),
        (DiscTotal, vec!["2".into()]),
    ]);
    write(&path, &edits)?;
    assert_eq!(read(&path)?.fields, edits);
    write(&path, &edit(DiscNumber, "2"))?;
    let Native::Id3(id3) = native(&path, true, Location::Id3)? else {
        unreachable!()
    };
    for (key, value) in [("TRCK", "03/12"), ("TPOS", "2/2"), ("TPE1", "A/B\0C")] {
        assert_eq!(id3.get_text(&FrameId::new(key)?), Some(value));
    }
    Ok(())
}

#[test]
fn vorbis_total_aliases() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    fields::seed_comments(&path, &[("TotalTracks", "8")])?;
    assert_eq!(read(&path)?.fields[&TrackTotal], ["8"]);
    write(&path, &edit(TrackTotal, "9"))?;
    let Native::Vorbis(comments) = native(&path, true, Location::Vorbis)? else {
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
    fields::seed_info(
        &path,
        &[(b"IXYZ", "keep"), (b"INAM", "Other"), (b"IART", "Original")],
    )?;
    let mut tag = Id3v2Tag::new();
    tag.set_title("First".into());
    tag.save_to_path(&path, WriteOptions::new())?;
    assert_eq!(
        read(&path)?.fields,
        Fields::from([
            (Title, vec!["First".into()]),
            (Artist, vec!["Original".into()])
        ])
    );
    let edits = Fields::from([(Title, vec!["Second".into()])]);
    write(&path, &edits)?;
    assert_eq!(read(&path)?.fields[&Title], ["Second"]);
    let mut file = WavFile::read_from(
        &mut fs::File::open(path)?,
        lofty::config::ParseOptions::new(),
    )?;
    let riff = file.remove_riff_info().unwrap();
    assert_eq!(riff.get("IXYZ"), Some("keep"));
    assert_eq!(riff.get("INAM"), Some("Second"));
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
    assert_eq!(file.ape().unwrap().title().as_deref(), Some("Second"));
    assert_eq!(file.id3v1().unwrap().title().as_deref(), Some("Second"));
    Ok(())
}

fn bare_mp3(path: &Path) -> Result<()> {
    fs::write(path, payload("mp3", &fs::read(path)?))?;
    Ok(())
}

#[test]
fn legacy_only_seeds_first_edit() -> Result<()> {
    use lofty::id3::v1::Id3v1Tag;
    let (_dir, path) = fixture("mp3")?;
    bare_mp3(&path)?;
    let legacy = Id3v1Tag {
        title: Some("Title".into()),
        artist: Some("Artist".into()),
        album: Some("Album".into()),
        year: Some(2004),
        comment: Some("Note".into()),
        track_number: Some(3),
        genre: Some(17),
    };
    legacy.save_to_path(&path, WriteOptions::new())?;
    let before = fs::read(&path)?;
    let mut expected = Fields::from([
        (Title, vec!["Title".into()]),
        (Artist, vec!["Artist".into()]),
        (Album, vec!["Album".into()]),
        (ReleaseDate, vec!["2004".into()]),
        (Comment, vec!["Note".into()]),
        (TrackNumber, vec!["3".into()]),
        (Genre, vec!["Rock".into()]),
    ]);
    assert_eq!(read(&path)?.fields, expected);
    let edit = Fields::from([(Title, vec!["New".into()])]);
    write(&path, &edit)?;
    expected.extend(edit);
    assert_eq!(read(&path)?.fields, expected);
    let after = fs::read(&path)?;
    assert_eq!(
        read(&path)?.tags.get(Location::Id3).unwrap().0,
        TagKind::Id3v24
    );
    assert!(after.starts_with(b"ID3\x04"));
    let audio = &before[..before.len() - 128];
    let saved = payload("mp3", &after);
    assert_eq!(&saved[..saved.len() - 128], audio);
    assert!(saved.ends_with(&before[before.len() - 95..]));
    assert_eq!(items(&read(&path)?, Location::Id3v1).get("Title"), ["New"]);
    Ok(())
}

#[test]
fn ape_only_gets_id3_too() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    bare_mp3(&path)?;
    let audio = fs::read(&path)?;
    let mut ape = lofty::ape::ApeTag::new();
    ape.set_title("First".into());
    ape.save_to_path(&path, WriteOptions::new())?;
    assert_eq!(read(&path)?.fields[&Title], ["First"]);
    ape.insert(ApeItem::new(
        "Extra".into(),
        ItemValue::Text("keep".into()),
    )?);
    ape.save_to_path(&path, WriteOptions::new())?;
    write(&path, &edit(Title, "New"))?;
    let data = read(&path)?;
    assert_eq!(items(&data, Location::Ape).get("Title"), ["New"]);
    assert_eq!(items(&data, Location::Ape).get("Extra"), ["keep"]);
    assert_eq!(items(&data, Location::Id3).get("TIT2"), ["New"]);
    assert!(payload("mp3", &fs::read(path)?).starts_with(&audio));
    Ok(())
}

// The test frames are shorter than 128 bytes, so their big-endian and
// synchsafe sizes coincide. Build them independently of Lofty's encoder.
fn frame(id: [u8; 4], flags: u16, body: &[u8]) -> Vec<u8> {
    let size = u8::try_from(body.len()).unwrap();
    assert!(size < 128);
    let [a, b] = flags.to_be_bytes();
    [id.as_slice(), &[0, 0, 0, size, a, b], body].concat()
}

fn tag(version: u8, flags: u8, body: &[u8]) -> Vec<u8> {
    let size = body.len();
    let [high, low] = [size >> 7, size & 127].map(|size| u8::try_from(size).unwrap());
    [b"ID3", &[version, 0, flags, 0, 0, high, low][..], body].concat()
}

fn seed_tag(path: &Path, tag: &[u8]) -> Result<()> {
    let data = fs::read(path)?;
    fs::write(path, [tag, payload("mp3", &data)].concat())?;
    Ok(())
}

fn append_chunk(path: &Path, id: [u8; 4], chunk: &[u8]) -> Result<()> {
    let mut data = fs::read(path)?;
    if data.starts_with(b"FRM8") {
        data.extend(dsd::chunk(id, chunk));
        let len = data.len() as u64 - 12;
        data[4..12].copy_from_slice(&len.to_be_bytes());
        return Ok(fs::write(path, data)?);
    }
    let wav = data.starts_with(b"RIFF");
    let size = |n: u32| {
        if wav {
            n.to_le_bytes()
        } else {
            n.to_be_bytes()
        }
    };
    data.extend(id);
    data.extend(size(u32::try_from(chunk.len())?));
    data.extend(chunk);
    data.resize(data.len().next_multiple_of(2), 0);
    let len = size(u32::try_from(data.len() - 8)?);
    data[4..8].copy_from_slice(&len);
    fs::write(path, data)?;
    Ok(())
}

#[test]
fn legacy_riff_info() -> Result<()> {
    let (_dir, path) = fixture("wav")?;
    let artist = b"IART\x0d\0\0\0\xa5\xbc\xaa\xbe\xaa\xba\xbat\xa5X\xaa\xcc\0\0";
    append_chunk(
        &path,
        *b"LIST",
        &[b"INFO".as_slice(), artist, b"INAM\x04\0\0\0Old\0"].concat(),
    )?;
    let before = read(&path)?;
    assert_eq!(before.fields[&Artist], ["未知的演出者"]);
    let change = change(&before, &edit(Title, "Été"))?;
    let after = change.save(&path)?;
    assert_eq!(after.fields[&Title], ["Été"]);
    assert!(contains(&fs::read(path)?, artist));
    Ok(())
}

#[test]
fn legacy_riff_info_guesses_one_encoding_per_list() -> Result<()> {
    // Big5 items from a real album. Alone, the two short ones look like Cyrillic and
    // Central European text; together with the rest of the list they decode as Big5.
    let items: [(&[u8; 4], &[u8]); 4] = [
        (b"IART", b"\xa5\xbc\xaa\xbe\xaa\xba\xbat\xa5X\xaa\xcc\0"),
        (b"IGNR", b"\xb9q\xbcv\xad\xec\xc1n\xb1a\0"),
        (b"INAM", b"\xba\xa3???????\0"),
        (b"ICMT", b"A\xa1\xa6\0"),
    ];
    let mut list = b"INFO".to_vec();
    for (id, value) in items {
        list.extend(id);
        list.extend(u32::try_from(value.len())?.to_le_bytes());
        list.extend(value);
        list.resize(list.len().next_multiple_of(2), 0);
    }
    let (_dir, path) = fixture("wav")?;
    append_chunk(&path, *b"LIST", &list)?;
    let metadata = read(&path)?;
    assert_eq!(metadata.fields[&Artist], ["未知的演出者"]);
    assert_eq!(metadata.fields[&Genre], ["電影原聲帶"]);
    assert_eq!(metadata.fields[&Title], ["漆???????"]);
    assert_eq!(metadata.fields[&Comment], ["A’"]);
    Ok(())
}

/// A blank year does not stop a read, and an edit leaves the read-only tag alone.
#[test]
fn a_blank_id3v1_year_does_not_keep_wavpack_and_ape_from_being_read() -> Result<()> {
    for year in [b"\0\0\0\0", b"    ", b"96\0\0"] {
        let mut legacy = b"TAG".to_vec();
        legacy.resize(93, 0);
        legacy.extend(year);
        legacy.resize(128, 0);
        for ext in ["wv", "ape"] {
            let (_dir, path) = fixture(ext)?;
            let bytes = fs::read(&path)?;
            let (audio, end) = bytes.split_at(bytes.len() - 128);
            let bare = if end.starts_with(b"TAG") {
                audio
            } else {
                &bytes
            };
            fs::write(&path, [bare, &legacy].concat())?;
            write(&path, &edit(Title, "New"))?;
            assert_eq!(read(&path)?.fields[&Title], ["New"], "{}", path.display());
            assert!(fs::read(&path)?.ends_with(&legacy));
        }
    }
    Ok(())
}

#[test]
fn damaged_secondary_ape() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 4, &[frame(*b"TIT2", 0, b"\x03Old")])?;
    let mut bytes = fs::read(&path)?;
    let mut ape = Vec::from(b"\xff\xff\xff\xff\0\0\0\0Title\0x");
    let size = u32::try_from(ape.len() + 32)?;
    ape.extend(b"APETAGEX");
    for word in [2000, size, 1, 0, 0, 0] {
        ape.extend(word.to_le_bytes());
    }
    bytes.extend(&ape);
    fs::write(&path, bytes)?;
    let before = read(&path)?;
    assert_eq!(before.fields[&Title], ["Old"]);
    let change = change(&before, &edit(Title, "Changed"))?;
    assert_eq!(change.save(&path)?.fields[&Title], ["Changed"]);
    assert!(fs::read(&path)?.ends_with(&ape));
    let probe = std::process::Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "stream=codec_name"])
        .arg(path)
        .output()?;
    assert!(probe.status.success() && contains(&probe.stdout, b"codec_name=mp3"));
    Ok(())
}

fn contains(data: &[u8], part: &[u8]) -> bool {
    data.windows(part.len()).any(|window| window == part)
}

fn edit(field: super::Field, value: &str) -> Fields {
    Fields::from([(field, vec![value.into()])])
}

fn seed_frames(path: &Path, version: u8, frames: &[Vec<u8>]) -> Result<()> {
    seed_tag(path, &tag(version, 0, &frames.concat()))
}

#[test]
fn native_frames_survive_edit() -> Result<()> {
    for version in [3, 4] {
        let (_dir, path) = fixture("mp3")?;
        let unsynchronized: &[u8] = b"\0\0\0\x05\x01\xff\x00\xfeA\0";
        let frames = [
            frame(*b"WOAR", 0, b"https://example.org"),
            frame(*b"POPM", 0, b"me@example.org\0\xc8\0\0\0\x05"),
            frame(*b"TKEY", 0x4000, b"\0Am"),
            frame(*b"TPE1", 0, b"\0Caf\xe9"),
            frame(*b"COMM", 0, b"\0engiTunNORM\0 0000 0001"),
            // Frames Lofty drops or damages when it writes a tag.
            frame(*b"COMM", 0, b"\0\0\0\0ID\0Language"),
            frame(*b"TSOP", 0, b"\0Cafe"),
            frame(*b"TXXX", 0, b"\0Same\0First"),
            frame(*b"TXXX", 0, b"\0Same\0Second"),
            frame(*b"TCOM", if version == 4 { 3 } else { 0 }, unsynchronized),
            frame(*b"bad ", 0, b"\xff"),
            frame(*b"TDRC", 0, b"\x002004-06-05T12:30:45Z"),
            frame(*b"APIC", 0, b"\0image/jpeg\0\x03\0\xff\xd8\xff\xd9"),
        ];
        seed_frames(&path, version, &frames)?;
        let before = fs::read(&path)?;
        let metadata = super::read(&path, &same_version())?;
        assert_eq!(metadata.fields[&ArtistSort], ["Cafe"]);
        if version == 4 {
            assert_eq!(metadata.fields[&Composer], ["A"]);
        }
        let Native::Id3(tag) = native(&path, false, Location::Id3)? else {
            unreachable!()
        };
        assert!(!(&tag).into_iter().any(|f| f.id_str() == "APIC"));
        let change = change(&metadata, &edit(Title, "Changed"))?;
        change.save(&path)?;
        let after = fs::read(&path)?;
        assert!(after.ends_with(payload("mp3", &before)));
        assert_eq!(after[3], version);
        assert!(contains(&after, &frames.concat()));
    }
    Ok(())
}

#[test]
fn v23_sort_frames() -> Result<()> {
    let frames = [
        frame(*b"TSOP", 0, b"\0Artist"),
        frame(*b"TSOA", 0, b"\0Album"),
        frame(*b"TSOT", 0, b"\0Title"),
        frame(*b"TYER", 0, b"\x002004"),
    ];
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 3, &frames)?;
    assert!(read(&path)?.in_file().has_place(ArtistSort));
    super::write(&path, &edit(ArtistSort, "Dvořák"), &same_version())?;
    let after = read(&path)?;
    assert_eq!(after.tags.get(Location::Id3).unwrap().0, TagKind::Id3v23);
    assert_eq!(after.fields[&ArtistSort], ["Dvořák"]);
    assert!(contains(&fs::read(&path)?, &frames[1..].concat()));

    for ext in ["wav", "aiff"] {
        let (_dir, path) = fixture(ext)?;
        append_chunk(&path, *b"ID3 ", &tag(3, 0, &frames.concat()))?;
        let before = fs::read(&path)?;
        let metadata = super::read(&path, &same_version())?;
        assert_eq!(metadata.tags.get(Location::Id3).unwrap().0, TagKind::Id3v23);
        assert_eq!(metadata.fields[&ReleaseDate], ["2004"]);
        assert!(metadata.in_file().has_place(ArtistSort));
        let change = change(&metadata, &edit(Title, "Changed"))?;
        assert_eq!(change.save(&path)?.fields[&Title], ["Changed"]);
        let after = fs::read(&path)?;
        assert!(contains(&after, &frames.concat()));
        assert_eq!(payload(ext, &before), payload(ext, &after));
        super::write(&path, &edit(ArtistSort, "Dvořák"), &same_version())?;
        assert_eq!(read(&path)?.fields[&ArtistSort], ["Dvořák"]);
    }
    Ok(())
}

#[test]
fn embedded_v24_preserves_frame_flags_and_following_chunk() -> Result<()> {
    for ext in ["wav", "aiff"] {
        let (_dir, path) = fixture(ext)?;
        let artist = frame(*b"TPE1", 1, b"\0\0\0\x04\x03Foo");
        append_chunk(&path, *b"id3 ", &tag(4, 0, &artist))?;
        append_chunk(&path, *b"JUNK", b"After")?;
        let before = fs::read(&path)?;
        let custom = settings(|rules| rules.choose(Format::Wav, Location::Riff, Use::Ignore));
        let change = change(&super::read(&path, &custom)?, &edit(Title, "New title"))?;
        assert_eq!(change.save(&path)?.fields[&Artist], ["Foo"]);
        let after = fs::read(&path)?;
        assert!(contains(&after, &artist));
        assert!(after.ends_with(&before[before.len() - 14..]));
    }
    Ok(())
}

#[test]
fn unsynchronized_tags() -> Result<()> {
    let picture = b"\0image/jpeg\0\x03\0\xff\0\xe0\xff\0\0";
    let plain = b"\0image/jpeg\0\x03\0\xff\xe0\xff\0";
    let utf16 = b"\x01eng\xff\0\xfe\0\0\xff\0\xfeA\0";
    let described = b"\x01eng\xff\0\xfeD\0\0\0\xff\0\xfeB\0";
    for version in [3, 4] {
        let (_dir, path) = fixture("mp3")?;
        let mut frames = [
            frame(*b"COMM", 0, utf16),
            frame(*b"COMM", 0, described),
            frame(*b"APIC", 0, picture),
        ];
        if version == 3 {
            // Sizes count the content before the whole body is unsynchronized.
            frames[0][7] -= 2;
            frames[1][7] -= 2;
            frames[2][7] -= 2;
        }
        seed_tag(&path, &tag(version, 0x80, &frames.concat()))?;
        assert_eq!(read(&path)?.fields, edit(Comment, "A"));
        write(&path, &edit(Comment, "é"))?;
        assert_eq!(read(&path)?.fields, edit(Comment, "é"));
        let after = fs::read(&path)?;
        if version == 3 {
            assert_eq!(after[5], 0);
            assert!(contains(&after, &frame(*b"APIC", 0, plain)));
            assert!(contains(&after, b"\x01eng\xff\xfeD\0\0\0\xff\xfeB\0"));
        } else {
            assert_eq!(after[5], 0x80);
            assert!(contains(&after, &frames[1..].concat()));
            let new = b"\x01eng\xff\0\xfe\0\0\xff\0\xfe\xe9\0";
            assert!(contains(&after, &frame(*b"COMM", 2, new)));
        }
        assert!(!contains(&after, &frames[0]));
    }
    Ok(())
}

#[test]
fn edit_covers_consecutive_tags() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let audio = payload("mp3", &fs::read(&path)?).to_vec();
    let keep = [frame(*b"TIT2", 0, b"\0One"), frame(*b"TKEY", 0, b"\0Am")];
    let second = [frame(*b"TIT2", 0, b"\0Two"), frame(*b"TALB", 0, b"\0Album")];
    // Lofty's probe gives up on a second tag and on long padding.
    let data = [
        tag(3, 0, &keep.concat()),
        tag(4, 0, &second.concat()),
        vec![0; 3000],
        audio.clone(),
    ];
    fs::write(&path, data.concat())?;
    let initial = read(&path)?;
    assert_eq!(initial.format, Format::Mp3);
    assert!(initial.properties.sample_rate().is_some());
    // Other programs only read the first tag, which lacks the album.
    assert_eq!(initial.fields[&Title], ["One"]);
    assert_eq!(initial.fields[&Album], ["Album"]);
    change(&initial, &edit(Title, "New"))?.save(&path)?;
    let after = fs::read(&path)?;
    assert_eq!(read(&path)?.fields[&Title], ["New"]);
    assert!(!contains(payload("mp3", &after), b"ID3"));
    assert!(contains(&after, &keep[1]) && contains(&after, &second[1]));
    assert!(!contains(&after, &keep[0]) && !contains(&after, &second[0]));
    assert!(after.ends_with(&audio));
    Ok(())
}

#[test]
fn only_audio_makes_an_unknown_file_mpeg() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    for data in [
        [tag(4, 0, &[]), vec![0; 3000], b"plain text".to_vec()].concat(),
        [tag(4, 0, &[]), vec![0; 3000]].concat(),
        // The sync word of an AAC stream.
        [tag(4, 0, &[]), vec![0; 3000], vec![0xff, 0xf1, 0x50]].concat(),
        [vec![0; 3000], vec![0xff, 0xfb, 0x90]].concat(),
    ] {
        fs::write(&path, data)?;
        assert!(matches!(read(&path), Err(Error::Unreadable(_))));
    }
    Ok(())
}

/// Programs added a tag without taking out what was there.
#[test]
fn mpeg_audio_is_found_behind_the_remains_of_other_programs() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    bare_mp3(&path)?;
    let audio = fs::read(&path)?;
    let inner = tag(3, 0, &frame(*b"TIT2", 0, b"\0Inner"));
    let wave = b"RIFF\0\0\x10\0WAVEfmt \x1e\0\0\0U\0\x02\0D\xac\0\0";
    let mut ape = Vec::from(b"\x03\0\0\0\0\0\0\0Title\0Ape");
    let size = u32::try_from(ape.len() + 32)?;
    let end = |flags: u32| {
        let words = [2000, size, 1, flags, 0, 0].map(u32::to_le_bytes);
        [&b"APETAGEX"[..], words.as_flattened()].concat()
    };
    ape = [end(0xa000_0000), ape, end(0x8000_0000)].concat();
    let mut junk = b"picture".repeat(33_000);
    // A save does not replace an APE tag in this place, so it has to be left alone.
    let custom = settings(|rules| rules.choose(Format::Mp3, Location::Ape, Use::Read));
    // These bytes look like MPEG audio, or like AAC.
    junk[500..504].copy_from_slice(&[0xff, 0xfb, 0x90, 0x64]);
    junk[9000..9002].copy_from_slice(&[0xff, 0xf1]);
    for between in [
        [&wave[..], &vec![0; 2000], &inner].concat(),
        [&inner, &b"PK\x03\x04\x0a"[..], &vec![0; 1200], &inner].concat(),
        [ape, vec![0; 1500]].concat(),
        junk,
    ] {
        let front = tag(4, 0, &frame(*b"TIT2", 0, b"\x03Outer"));
        fs::write(&path, [&front[..], &between, &audio].concat())?;
        let before = read(&path)?;
        assert_eq!(before.format, Format::Mp3);
        assert_eq!(before.fields[&Title], ["Outer"]);
        super::write(&path, &edit(Title, "New"), &custom)?;
        let after = read(&path)?;
        assert_eq!(after.fields[&Title], ["New"]);
        assert_eq!(after.properties, before.properties);
        assert!(fs::read(&path)?.ends_with(&audio));
    }
    Ok(())
}

#[test]
fn optional_tag_parts_are_dropped() -> Result<()> {
    let body = [frame(*b"TIT2", 0, b"\0Old"), frame(*b"TKEY", 0, b"\0Am")].concat();
    let footer = [b"3DI", &tag(4, 0x10, &body)[3..10]].concat();
    for data in [
        tag(
            3,
            0x60,
            &[&[0, 0, 0, 6, 0, 0, 0, 0, 0, 0], &body[..]].concat(),
        ),
        tag(4, 0x60, &[&[0, 0, 0, 6, 1, 0], &body[..]].concat()),
        [tag(4, 0x10, &body), footer].concat(),
    ] {
        let (_dir, path) = fixture("mp3")?;
        let audio = payload("mp3", &fs::read(&path)?).to_vec();
        seed_tag(&path, &data)?;
        write(&path, &edit(Title, "New"))?;
        let after = fs::read(&path)?;
        // The experimental flag stays.
        assert_eq!(after[5], data[5] & 0x20);
        assert!(contains(&after, &body[14..]));
        assert!(after.ends_with(&audio));
        assert_eq!(after.len(), data.len() + audio.len());
        let mut expected = edit(Title, "New");
        expected.insert(super::Field::Key, vec!["Am".into()]);
        assert_eq!(read(&path)?.fields, expected);
    }
    Ok(())
}

#[test]
fn damaged_tag_blocks_edit() -> Result<()> {
    let mut overrun = frame(*b"TKEY", 0, b"\0Am");
    overrun[7] = 100;
    // "\0eng\0A" as a stored zlib block after its length.
    let compressed = frame(
        *b"COMM",
        0x0009,
        b"\0\0\0\x06\x78\x01\x01\x06\0\xf9\xff\0eng\0A\x05\x2d\x01\x7c",
    );
    let title = frame(*b"TIT2", 0, b"\0Old");
    let after_title = |data: &[u8]| tag(4, 0, &[&title, data].concat());
    let mut reaches_audio = after_title(&[0; 20]);
    reaches_audio[9] += 50;
    let mut bad_size = after_title(&frame(*b"bad!", 0, b"\xff"));
    bad_size[6] = 0x80;
    for (data, field) in [
        (after_title(&overrun), Title),
        (after_title(b"junk"), Title),
        (after_title(&compressed), Comment),
        (after_title(&[&[0; 4], &title[..]].concat()), Title),
        (reaches_audio, Title),
        (bad_size, Title),
        // The footer is missing.
        (tag(4, 0x10, &title), Title),
        (
            [after_title(&[]), tag(2, 0, b"TT2\0\0\x01")].concat(),
            Title,
        ),
    ] {
        let (_dir, path) = fixture("mp3")?;
        seed_tag(&path, &data)?;
        let before = fs::read(&path)?;
        let error = write(&path, &edit(field, "New")).unwrap_err();
        assert!(matches!(error, Error::Id3Layout), "{error}");
        assert_eq!(fs::read(&path)?, before);
    }
    Ok(())
}

#[test]
fn read_only_frames_block_edit() -> Result<()> {
    for (version, flag) in [(3, 0x2000), (4, 0x1000)] {
        for (id, body, field, value) in [
            (*b"TIT2", &b"\0Old"[..], Title, "New"),
            (*b"TYER", b"\x002004", ReleaseDate, "2005"),
            (*b"COMM", b"\0eng\0Old", Comment, "New"),
        ] {
            let (_dir, path) = fixture("mp3")?;
            // Lofty shows the last of several frames.
            seed_frames(&path, version, &[frame(id, flag, body), frame(id, 0, body)])?;
            let before = fs::read(&path)?;
            assert!(write(&path, &edit(field, value)).is_err());
            assert_eq!(fs::read(&path)?, before);
            super::write(&path, &edit(Artist, "New"), &same_version())?;
            assert!(contains(&fs::read(&path)?, &frame(id, flag, body)));
        }
    }
    Ok(())
}

#[test]
fn audio_is_not_a_tag() -> Result<()> {
    let inside = tag(4, 0, &frame(*b"TIT2", 0, b"\0Old"));
    for (inside, saved) in [(&b"ID3 test"[..], true), (&inside, false)] {
        let (_dir, path) = fixture("mp3")?;
        bare_mp3(&path)?;
        let mut audio = fs::read(&path)?;
        audio[150..][..inside.len()].copy_from_slice(inside);
        fs::write(&path, &audio)?;
        assert!(read(&path)?.fields.is_empty());
        assert_eq!(write(&path, &edit(Title, "Longer")).is_ok(), saved);
        let after = fs::read(&path)?;
        assert!(after.ends_with(&audio));
        assert_eq!(after.len() > audio.len(), saved);
    }
    Ok(())
}

#[test]
fn long_audio_moves_behind_a_grown_tag() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    bare_mp3(&path)?;
    let audio: Vec<u8> = (0..2_500_000u32).map(|i| (i % 251) as u8).collect();
    let data = [
        &tag(3, 0, &frame(*b"TIT2", 0, b"\0Old"))[..],
        &fs::read(&path)?,
        &audio,
    ];
    let data = data.concat();
    fs::write(&path, &data)?;
    write(&path, &edit(Title, &"Long ".repeat(100)))?;
    assert!(fs::read(&path)?.ends_with(&data[24..]));
    Ok(())
}

#[test]
fn id3_dates() -> Result<()> {
    // The year frame from v2.3 also turns up in v2.4 tags.
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 4, &[frame(*b"TYER", 0, b"\x002004")])?;
    assert_eq!(read(&path)?.fields, edit(ReleaseDate, "2004"));
    super::write(&path, &edit(ReleaseDate, "2005-03"), &same_version())?;
    assert_eq!(read(&path)?.fields, edit(ReleaseDate, "2005-03"));
    assert!(!contains(&fs::read(&path)?, b"TYER"));

    let dates = [
        frame(*b"TYER", 0, b"\x002004"),
        frame(*b"TDAT", 0, b"\x000506"),
        frame(*b"TIME", 0, b"\x001230"),
    ];
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 3, &dates)?;
    super::write(&path, &edit(Title, "New"), &same_version())?;
    let after = fs::read(&path)?;
    assert!(contains(&after, &dates.concat()));
    assert_eq!(read(&path)?.fields[&ReleaseDate], ["2004-06-05T12:30"]);
    super::write(&path, &edit(ReleaseDate, "2005-03-04"), &same_version())?;
    assert_eq!(read(&path)?.fields[&ReleaseDate], ["2005-03-04"]);
    super::write(&path, &edit(ReleaseDate, "2006"), &same_version())?;
    let after = fs::read(&path)?;
    assert!(contains(&after, &frame(*b"TYER", 0, b"\x002006")));
    assert!(!contains(&after, b"TDAT") && !contains(&after, b"TIME"));
    assert_eq!(read(&path)?.fields[&ReleaseDate], ["2006"]);

    // A nonstandard date stays as it is until it is edited.
    let (_dir, path) = fixture("mp3")?;
    let odd = [frame(*b"TDRC", 0, b"\x002004-06")];
    seed_frames(&path, 3, &odd)?;
    super::write(&path, &edit(Title, "New"), &same_version())?;
    assert_eq!(read(&path)?.fields[&ReleaseDate], ["2004-06"]);
    assert!(contains(&fs::read(&path)?, &odd[0]));
    Ok(())
}

#[test]
fn numeric_id3_genres_have_names() -> Result<()> {
    for (stored, shown) in [
        ("(17)", "Rock"),
        ("17", "Rock"),
        ("(17)Rock", "Rock"),
        ("999", "999"),
        ("Rock", "Rock"),
    ] {
        let (_dir, path) = fixture("mp3")?;
        let body = [b"\0", stored.as_bytes()].concat();
        seed_frames(&path, 3, &[frame(*b"TCON", 0, &body)])?;
        assert_eq!(read(&path)?.fields, edit(Genre, shown));
        super::write(&path, &edit(Title, "New"), &same_version())?;
        assert!(contains(&fs::read(&path)?, &body));
        for number in ["17", "(17)"] {
            assert!(matches!(
                super::write(&path, &edit(Genre, number), &same_version()),
                Err(Error::InvalidValue { field: Genre, .. })
            ));
        }
    }
    Ok(())
}

#[test]
fn empty_vorbis_items_do_not_block_edits() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    let Native::Vorbis(mut tag) = native(&path, true, Location::Vorbis)? else {
        unreachable!()
    };
    tag.push("ARTIST".into(), String::new());
    tag.push("GROUP".into(), String::new());
    tag.push("TRACKNUMBER".into(), "/12".into());
    tag.save_to_path(&path, WriteOptions::new())?;
    let metadata = read(&path)?;
    assert_eq!(metadata.fields, edit(TrackTotal, "12"));
    change(&metadata, &edit(Title, "New"))?.save(&path)?;
    let after = read(&path)?;
    assert_eq!(after.fields[&Title], ["New"]);
    // A save leaves the empty ones as they are.
    assert_eq!(vorbis(&after).get("GROUP"), [""]);
    Ok(())
}

#[test]
fn latin1_comment_accepts_unicode() -> Result<()> {
    for version in [3, 4] {
        let (_dir, path) = fixture("mp3")?;
        seed_frames(
            &path,
            version,
            &[
                frame(*b"COMM", 0, b"\0ces\0Old"),
                frame(*b"COMM", 0, b"\0cesextra\0Keep"),
            ],
        )?;
        write(&path, &Fields::from([(Comment, vec!["Dvořák".into()])]))?;
        let Native::Id3(tag) = native(&path, true, Location::Id3)? else {
            unreachable!()
        };
        let comment = tag.comments().next().unwrap();
        assert_eq!(comment.language, *b"ces");
        assert_eq!(comment.content, "Dvořák");
        assert_eq!(
            (&tag).into_iter().filter(|f| f.id_str() == "COMM").count(),
            2
        );
    }
    Ok(())
}

#[test]
fn vorbis_preserves_number_items() -> Result<()> {
    for ext in ["flac", "oga", "ogg", "opus", "spx"] {
        let (_dir, path) = fixture(ext)?;
        let Native::Vorbis(mut tag) = native(&path, true, Location::Vorbis)? else {
            unreachable!()
        };
        let items = [
            ("TRACKNUMBER", "03"),
            ("TRACKNUMBER", "A1"),
            ("DISCNUMBER", "3/12"),
            ("extra", "keep"),
        ];
        for (key, value) in items {
            tag.push(key.into(), value.into());
        }
        tag.save_to_path(&path, WriteOptions::new())?;
        let fields = read(&path)?.fields;
        assert_eq!(fields[&TrackNumber], ["03", "A1"]);
        assert_eq!(fields[&DiscNumber], ["3"]);
        assert_eq!(fields[&DiscTotal], ["12"]);
        write(&path, &Fields::from([(Title, vec!["Changed".into()])]))?;
        let bytes = fs::read(&path)?;
        let Native::Vorbis(after) = native(&path, true, Location::Vorbis)? else {
            unreachable!()
        };
        assert_eq!(
            after.get_all("TRACKNUMBER").collect::<Vec<_>>(),
            ["03", "A1"]
        );
        assert_eq!(after.get("DISCTOTAL"), Some("12"));
        for (key, value) in items {
            let item = format!("{key}={value}");
            let raw = [
                u32::try_from(item.len())?.to_le_bytes().as_slice(),
                item.as_bytes(),
            ]
            .concat();
            assert!(
                bytes.windows(raw.len()).any(|w| w == raw),
                "{ext} lost {item}"
            );
        }
        write(&path, &Fields::from([(DiscNumber, vec!["4".into()])]))?;
        assert_eq!(read(&path)?.fields[&DiscTotal], ["12"]);
        write(&path, &Fields::from([(DiscTotal, vec![])]))?;
        assert!(!read(&path)?.fields.contains_key(&DiscTotal));
    }
    Ok(())
}

/// So a save does not have to write the audio again.
#[test]
fn flac_tags_leave_space_and_use_it() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    // Fill what the file has.
    write(&path, &edit(Title, &"x".repeat(50_000)))?;
    let before = fs::read(&path)?;
    for title in ["Short".to_owned(), "x".repeat(50_000), "y".repeat(58_000)] {
        write(&path, &edit(Title, &title))?;
        let after = fs::read(&path)?;
        assert_eq!(after.len(), before.len());
        assert!(payload("flac", &after) == payload("flac", &before));
    }
    Ok(())
}

#[test]
fn flac_picture_survives_write() -> Result<()> {
    use lofty::{
        ogg::OggPictureStorage,
        picture::{MimeType, Picture, PictureInformation},
    };
    let (_dir, path) = fixture("flac")?;
    let Native::Vorbis(mut tag) = native(&path, true, Location::Vorbis)? else {
        unreachable!()
    };
    let picture = Picture::unchecked(vec![0xff, 0xd8, 0xff, 0xd9])
        .mime_type(MimeType::Jpeg)
        .build();
    tag.insert_picture(picture, Some(PictureInformation::default()))?;
    tag.save_to_path(&path, WriteOptions::new())?;
    for tag in open(&path, false)?.natives {
        if let Native::Vorbis(light) = tag {
            assert_eq!(light.pictures(), []);
        }
    }
    let Native::Vorbis(before) = native(&path, true, Location::Vorbis)? else {
        unreachable!()
    };
    assert_eq!(before.pictures().len(), 1);
    write(&path, &Fields::from([(Title, vec!["Changed".into()])]))?;
    let Native::Vorbis(after) = native(&path, true, Location::Vorbis)? else {
        unreachable!()
    };
    assert_eq!(before.pictures(), after.pictures());
    Ok(())
}

#[test]
fn a_short_old_cover_is_read_and_saved() -> Result<()> {
    use lofty::{ogg::OggPictureStorage, picture::MimeType};
    let (_dir, path) = fixture("flac")?;
    let Native::Vorbis(mut tag) = native(&path, false, Location::Vorbis)? else {
        unreachable!()
    };
    // The start of a JPEG in base64, shorter than the 8 bytes that recognize other formats.
    tag.push(String::from("COVERART"), String::from("/9j/2Q=="));
    tag.save_to_path(&path, WriteOptions::new())?;
    let Native::Vorbis(read) = native(&path, true, Location::Vorbis)? else {
        unreachable!()
    };
    let [(picture, _)] = read.pictures() else {
        panic!("one picture: {:?}", read.pictures())
    };
    assert_eq!(picture.mime_type(), Some(&MimeType::Jpeg));
    write(&path, &Fields::from([(Title, vec!["Changed".into()])]))?;
    Ok(())
}

#[test]
fn errors_include_causes_and_fields() -> Result<()> {
    use std::error::Error as _;
    let (_dir, path) = fixture("wav")?;
    let custom = settings(|rules| rules.choose(Format::Wav, Location::Id3, Use::Ignore));
    assert!(!super::read(&path, &custom)?.in_file().has_place(DiscTotal));
    assert!(matches!(
        super::write(&path, &edit(DiscTotal, "2"), &custom),
        Err(Error::InvalidValue {
            field: DiscTotal,
            ..
        })
    ));
    fs::write(&path, b"unrecognized stream")?;
    let error = read(&path).unwrap_err();
    assert!(matches!(error, Error::Unreadable(_)));
    assert!(error.source().is_some());
    fs::write(&path, b"fLaC")?;
    let error = read(&path).unwrap_err();
    assert!(matches!(error, Error::Unreadable(_) | Error::Io(_)));
    assert!(error.source().is_some());
    assert!(error.to_string().matches(": ").count() >= 2, "{error}");
    fs::remove_file(&path)?;
    assert!(matches!(read(&path), Err(Error::Io(_))));
    Ok(())
}

/// The probe does not know other Ogg files. It used to take them for damaged MPEG audio.
#[test]
fn other_audio_in_ogg_is_named_as_not_supported() -> Result<()> {
    let (_dir, path) = fixture("ogg")?;
    let whole = fs::read(&path)?;
    let mut bytes = whole.clone();
    bytes[28..36].copy_from_slice(b"CELT    ");
    // A frame header of MPEG audio, as found by chance in compressed audio.
    bytes.extend([0xff, 0xfb, 0x90, 0x64].repeat(200));
    fs::write(&path, bytes)?;
    let error = read(&path).unwrap_err();
    assert_eq!(error.reason(), "This kind of Ogg file is not supported");
    assert_eq!(error.to_string(), error.reason());
    // Too short to tell what it holds.
    fs::write(&path, &whole[..20])?;
    let error = read(&path).unwrap_err();
    assert_eq!(error.reason(), "Not a recognized audio file");
    Ok(())
}

/// The short reason tells apart a file that could not be accessed, one that is no known audio
/// format, an unsupported format and damaged data, while the full message keeps the technical
/// cause.
#[test]
fn read_errors_have_a_short_reason_beside_the_full_message() -> Result<()> {
    use std::io;

    const DAMAGED: &str = "Damaged tags or audio data";
    let (_dir, path) = fixture("flac")?;
    let whole = fs::read(&path)?;

    fs::write(&path, b"unrecognized stream")?;
    let error = read(&path).unwrap_err();
    assert_eq!(error.reason(), "Not a recognized audio file");
    assert_eq!(
        error.to_string(),
        "Cannot read audio metadata: no format could be determined from the provided file"
    );

    // Cut inside the stream information block and inside the comments.
    for length in [20, whole.len() / 2] {
        fs::write(&path, &whole[..length])?;
        let error = read(&path).unwrap_err();
        assert_eq!(error.reason(), DAMAGED, "{error}");
        assert!(error.to_string().len() > DAMAGED.len(), "{error}");
    }

    fs::remove_file(&path)?;
    let error = read(&path).unwrap_err();
    assert_eq!(error.reason(), "Cannot access the file: not found");
    assert!(error.to_string().starts_with("Cannot access the file: "));

    let denied = Error::from(io::Error::from(io::ErrorKind::PermissionDenied));
    assert_eq!(denied.reason(), "Cannot access the file: permission denied");
    assert_eq!(
        denied.to_string(),
        "Cannot access the file: permission denied"
    );
    // Any other system error is named as the system does.
    let busy = Error::from(io::Error::from_raw_os_error(16));
    assert_eq!(
        busy.reason(),
        format!(
            "Cannot access the file: {}",
            io::Error::from_raw_os_error(16)
        )
    );
    let cut = Error::from(io::Error::from(io::ErrorKind::UnexpectedEof));
    assert_eq!(cut.reason(), DAMAGED);

    assert_eq!(
        Error::Unreadable("the tag reader crashed".into()).reason(),
        DAMAGED
    );
    // Failures of editing keep their own short message.
    assert_eq!(Error::Replaced.reason(), Error::Replaced.to_string());
    Ok(())
}

#[test]
fn legacy_ape_is_upgraded() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 4, &[frame(*b"TIT2", 0, b"\x03Old")])?;
    let mut bytes = fs::read(&path)?;
    let mut ape = Vec::from(b"\x03\0\0\0\0\0\0\0Title\0Old");
    let size = u32::try_from(ape.len() + 32)?;
    ape.extend(b"APETAGEX");
    for word in [1000, size, 1, 0, 0, 0] {
        ape.extend(word.to_le_bytes());
    }
    bytes.extend(ape);
    fs::write(&path, &bytes)?;
    upgrade(&path, Format::Mp3, Location::Ape, Title, "Old")?;
    let bytes = fs::read(path)?;
    assert_eq!(
        &bytes[bytes.len() - 24..bytes.len() - 20],
        &2000_u32.to_le_bytes()
    );
    Ok(())
}

fn upgrade(
    path: &Path,
    format: Format,
    at: Location,
    field: super::Field,
    value: &str,
) -> Result<()> {
    let bytes = fs::read(path)?;
    for usage in [Use::Read, Use::Ignore, Use::Update, Use::Write] {
        fs::write(path, &bytes)?;
        let custom = settings(|rules| rules.choose(format, at, usage));
        let data = super::read(path, &custom)?;
        let save = plan(&data, &Fields::new(), None)?;
        assert_eq!(save.writes(), usage.writes(), "{usage:?}");
        let preview = super::Preview::new(&data, &Fields::new(), None, Some(&save));
        let upgrade = match at {
            Location::Ape => super::SaveChange::Convert(TagKind::ApeV1, TagKind::Ape),
            Location::Mp4 => super::SaveChange::Mp4Genre,
            Location::Vorbis => super::SaveChange::Convert(TagKind::VorbisLegacy, TagKind::Vorbis),
            _ => unreachable!(),
        };
        assert_eq!(preview.other, usage.writes().then_some(upgrade).as_slice());
        if save.writes() {
            let after = Change::new(&data, save).save(path)?;
            assert_eq!(after.fields[&field], [value]);
            assert!(!plan(&after, &Fields::new(), None)?.writes());
        }
    }
    Ok(())
}

/// Old programs stored the text in the encoding of their system.
#[test]
fn vorbis_comments_in_another_encoding_are_upgraded() -> Result<()> {
    let windows: &[(&str, &[u8])] = &[("Blåbärsöl", b"Bl\xe5b\xe4rs\xf6l"), ("Rosé", b"Ros\xe9")];
    let shift_jis: &[(&str, &[u8])] = &[("テスト曲", b"\x83\x65\x83\x58\x83\x67\x8b\xc8")];
    for texts in [windows, shift_jis] {
        let (_dir, path) = fixture("flac")?;
        let fill = |i: usize, new: &[u8]| ["x", "y"][i].repeat(new.len());
        let texts: Vec<_> = texts.iter().zip([Title, Artist]).enumerate().collect();
        let fields = texts.iter();
        let fields = fields.map(|(i, ((_, new), field))| (*field, vec![fill(*i, new)]));
        write(&path, &fields.collect())?;
        let mut bytes = fs::read(&path)?;
        for (i, ((_, new), _)) in &texts {
            let old = fill(*i, new);
            let at = bytes.windows(old.len()).position(|w| w == old.as_bytes());
            bytes[at.unwrap()..][..old.len()].copy_from_slice(new);
        }
        for (_, ((text, _), field)) in &texts {
            fs::write(&path, &bytes)?;
            upgrade(&path, Format::Flac, Location::Vorbis, *field, text)?;
        }
        // An edit of another field does not lose them.
        fs::write(&path, &bytes)?;
        write(&path, &edit(Album, "New"))?;
        let saved = fs::read(&path)?;
        for (_, ((text, new), field)) in &texts {
            assert_eq!(read(&path)?.fields[field], [*text]);
            assert!(contains(&saved, text.as_bytes()) && !contains(&saved, new));
        }
    }
    Ok(())
}

#[test]
fn legacy_mp4_genre_is_upgraded() -> Result<()> {
    let (_dir, path) = fixture("m4a")?;
    let Native::Mp4(mut tag) = native(&path, true, Location::Mp4)? else {
        unreachable!()
    };
    tag.insert(Atom::new(
        AtomIdent::Fourcc(*b"gnre"),
        AtomData::Unknown {
            code: lofty::mp4::DataType::Other(0),
            data: vec![0, 18],
        },
    ));
    tag.save_to_path(&path, WriteOptions::new())?;
    assert_eq!(read(&path)?.fields[&Genre], ["Rock"]);
    upgrade(&path, Format::M4a, Location::Mp4, Genre, "Rock")?;
    assert!(!contains(&fs::read(path)?, b"gnre"));
    Ok(())
}

#[test]
fn reject_padded_m4a_numbers_and_empty_values() -> Result<()> {
    let (_dir, path) = fixture("m4a")?;
    let original = fs::read(&path)?;
    for field in [TrackNumber, TrackTotal, DiscNumber, DiscTotal] {
        for value in ["01", "+1"] {
            let result = write(&path, &edit(field, value));
            let Err(Error::InvalidValue { field: key, reason }) = result else {
                panic!("{field:?} {value}")
            };
            assert_eq!(field, key);
            assert_eq!(reason, "M4A stores numbers without leading zeros");
        }
    }
    assert!(matches!(
        write(
            &path,
            &Fields::from([(Artist, vec!["A".into(), String::new()])])
        ),
        Err(Error::InvalidValue {
            field: Artist,
            reason: "Text contains an empty value"
        })
    ));
    assert_eq!(fs::read(path)?, original);
    Ok(())
}

#[test]
fn repair_unwritable_artist() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 3, &[frame(*b"TPE1", 0, b"\0A\0B")])?;
    let data = super::read(&path, &same_version())?;
    assert_eq!(data.fields[&Artist], ["A", "B"]);
    let change = change(&data, &Fields::from([(Artist, vec!["C".into()])]))?;
    change.save(&path)?;
    assert_eq!(read(&path)?.fields[&Artist], ["C"]);
    Ok(())
}
