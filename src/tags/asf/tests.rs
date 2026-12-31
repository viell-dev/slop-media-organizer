//! Real Windows tags and encoders, and deliberately unusual headers on the `FFmpeg` tone.

use std::{fs, path::PathBuf};

use super::*;
use crate::tags::{
    self, Custom,
    Field::{self, *},
    Fields, Location, Metadata,
    save::Change,
};

fn sample(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/windows-media");
    fs::read(path.join(name)).unwrap()
}

fn song(bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.wma");
    fs::write(&path, bytes).unwrap();
    (dir, path)
}

fn change(path: &Path, edits: &[(Field, &[&str])]) -> Metadata {
    let before = tags::read(path, &Custom::default()).unwrap();
    let edits: Fields = edits
        .iter()
        .map(|(field, values)| (*field, values.iter().map(|v| (*v).to_owned()).collect()))
        .collect();
    let plan = tags::plan(&before, &edits, None).unwrap();
    Change::new(&before, plan).save(path).unwrap()
}

fn body(bytes: &[u8]) -> &[u8] {
    assert_eq!(bytes[70..78], (bytes.len() as u64).to_le_bytes());
    let start = u64::from_le_bytes(bytes[16..24].try_into().unwrap());
    &bytes[usize::try_from(start).unwrap()..]
}

fn attribute_type(path: &Path, name: &str) -> u16 {
    let header = Header::read(&File::open(path).unwrap()).unwrap();
    let object = header.main.iter().find(|o| o.kind == EXTENDED).unwrap();
    let attributes = attributes::attributes(object).unwrap();
    attributes.iter().find(|a| a.key == name).unwrap().kind
}

#[test]
fn windows_separates_the_first_artist_and_genre_from_the_rest() {
    let original = sample("tagged.wma");
    let (dir, path) = song(&original);
    let before = tags::read(&path, &Custom::default()).unwrap();
    assert_eq!(before.fields[&Title], ["Example Song"]);
    assert_eq!(before.fields[&Artist], ["Ada Fern", "Bo Reed"]);
    assert_eq!(before.fields[&Genre].len(), 2);
    assert_eq!(before.fields[&TrackNumber], ["3"]);
    assert_eq!(before.fields[&Comment], ["A comment"]);
    assert_eq!(before.fields[&Rating], ["4"]);
    let after = change(
        &path,
        &[
            (Artist, &["Río", "Mia", "Bo Reed"]),
            (Genre, &["Jazz"]),
            (TrackNumber, &["8"]),
            (TrackTotal, &["11"]),
            (Rating, &["3.5"]),
        ],
    );
    assert_eq!(after.fields[&Artist], ["Río", "Mia", "Bo Reed"]);
    assert_eq!(after.fields[&Genre], ["Jazz"]);
    assert_eq!(after.fields[&Rating], ["3.5"]);
    let items = after.tags.get(Location::Asf).unwrap().1;
    assert_eq!(items.get("WM/SharedUserRating"), ["75"]);
    assert_eq!(items.get("WM/TrackNumber"), ["8"]);
    assert_eq!(items.get("TRACKTOTAL"), ["11"]);
    assert_eq!(attribute_type(&path, "WM/TrackNumber"), 3);
    assert_eq!(attribute_type(&path, "WM/SharedUserRating"), 3);
    let small = fs::read(&path).unwrap();
    assert_eq!(small.len(), original.len());
    assert_eq!(body(&small), body(&original));

    let long = "Å🎵".repeat(12_000);
    let after = change(&path, &[(Comment, &[&long]), (Rating, &[])]);
    assert_eq!(after.fields[&Comment], [long]);
    assert!(!after.fields.contains_key(&Rating));
    assert!(
        !after
            .tags
            .get(Location::Asf)
            .unwrap()
            .1
            .contains("WM/SharedUserRating")
    );
    let large = fs::read(&path).unwrap();
    assert!(large.len() > original.len() + 65535);
    assert_eq!(body(&large), body(&original));
    for name in ["sound.wmv", "sound.asf"] {
        let copy = dir.path().join(name);
        fs::copy(&path, &copy).unwrap();
        assert_eq!(
            tags::read(&copy, &Custom::default()).unwrap().format,
            Format::Wma
        );
    }
}

#[test]
fn windows_ratings_follow_the_property_system_and_leave_the_fixed_rating_alone() {
    use crate::tags::rating::Scale;
    for (stars, stored, first, last) in [
        ("1", "1", "1", "12"),
        ("2", "25", "13", "37"),
        ("3", "50", "38", "62"),
        ("4", "75", "63", "87"),
        ("5", "99", "88", "99"),
    ] {
        for value in [first, stored, last] {
            assert_eq!(Scale::Windows.read(value).as_deref(), Some(stars));
        }
        assert_eq!(Scale::Windows.write(stars, None).as_deref(), Some(stored));
    }
    assert!(Scale::Windows.read("0").is_none());
    let (_dir, path) = song(TONE);
    save(
        &path,
        Some(&vec![("Rating".into(), vec!["General".into()])]),
        None,
    )
    .unwrap();
    let before = tags::read(&path, &Custom::default()).unwrap();
    assert!(!before.fields.contains_key(&Rating));
    let after = change(&path, &[(Rating, &["5"])]);
    let items = after.tags.get(Location::Asf).unwrap().1;
    assert_eq!(items.get("WM/SharedUserRating"), ["99"]);
    assert_eq!(items.get("Rating"), ["General"]);
}

#[test]
fn the_order_of_the_fields_decides_whether_stars_from_windows_count() {
    use crate::tags::NativeKey;
    let (_dir, path) = song(TONE);
    change(&path, &[(Rating, &["3.5"])]);
    // Windows only changes its own field.
    let edits = vec![("WM/SharedUserRating".into(), vec!["1".into()])];
    save(&path, Some(&edits), None).unwrap();
    let mut custom = Custom::default();
    let rating = |custom: &Custom| tags::read(&path, custom).unwrap().fields[&Rating].clone();
    assert_eq!(rating(&custom), ["3.5"]);
    let mut keys: Vec<NativeKey> = custom.keys(Rating).cloned().collect();
    let at = keys
        .iter()
        .position(|key| key.name == "WM/SharedUserRating");
    let windows = keys.remove(at.unwrap());
    let own = keys.iter().position(|key| key.location == Location::Asf);
    keys.insert(own.unwrap(), windows);
    custom.choose(Rating, Some(keys));
    assert_eq!(rating(&custom), ["1"]);
}

#[test]
fn the_codec_decides_whether_windows_media_is_lossless() {
    for (name, rate, lossless) in [
        ("tagged.wma", 8000, false),
        ("lossless-short.wma", 44100, true),
        ("pro-short.wma", 32000, false),
        ("voice-short.wma", 8000, false),
    ] {
        let original = sample(name);
        let (_dir, path) = song(&original);
        let data = change(&path, &[(Title, &["New"])]);
        assert_eq!(data.properties.sample_rate(), Some(rate), "{name}");
        assert_eq!(has_lossless_sound(&path).unwrap(), Some(lossless));
        assert_eq!(body(&fs::read(path).unwrap()), body(&original));
    }
}

const TONE: &[u8] = include_bytes!("../../../tests/fixtures/tone.wma");
/// Start of the Stream Properties body in the tone.
const SOUND: usize = 180 + 24;

fn string(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// Insert an object at the end of the header or into the tone's empty extension.
fn insert(bytes: &mut Vec<u8>, id: Guid, data: &[u8], nested: bool) {
    let length = 24 + data.len() as u64;
    let mut grow = |at: usize, n: u64| {
        let old = u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
        bytes[at..at + 8].copy_from_slice(&(old + n).to_le_bytes());
        usize::try_from(old).unwrap()
    };
    let end = grow(16, length);
    grow(70, length);
    let at = if nested {
        let end = 134 + grow(150, length);
        bytes[176..180].copy_from_slice(
            &u32::try_from(end as u64 - 180 + length)
                .unwrap()
                .to_le_bytes(),
        );
        end
    } else {
        bytes[24] += 1;
        end
    };
    bytes.splice(
        at..at,
        [id.as_slice(), &length.to_le_bytes(), data].concat(),
    );
}

fn record(key: &str, scope: [u8; 4], kind: u16, value: &[u8]) -> Vec<u8> {
    let name = string(key);
    [
        scope.as_slice(),
        &u16::try_from(name.len()).unwrap().to_le_bytes(),
        &kind.to_le_bytes(),
        &u32::try_from(value.len()).unwrap().to_le_bytes(),
        &name,
        value,
    ]
    .concat()
}

#[test]
fn a_save_keeps_artwork_other_languages_stream_tags_and_unknown_objects() {
    let mut bytes = TONE.to_vec();
    let mut picture = vec![3];
    picture.extend(70_000u32.to_le_bytes());
    picture.extend(string("image/jpeg"));
    picture.extend(string("Front"));
    picture.extend(vec![7; 70_000]);
    let art = record("WM/Picture", [0; 4], 1, &picture);
    let stream = record("Title", [0, 0, 1, 0], 0, &string("Sound"));
    let language = record("Title", [1, 0, 0, 0], 0, &string("Beskrivning"));
    let one = record("Title", [0; 4], 0, &string("One"));
    let two = record("Title", [0; 4], 0, &string("Two"));
    insert(
        &mut bytes,
        LIBRARY,
        &[&[4, 0][..], &art, &stream, &language, &two].concat(),
        true,
    );
    insert(&mut bytes, METADATA, &[&[1, 0][..], &one].concat(), true);
    insert(&mut bytes, [51; 16], b"Unknown object", false);
    let (_dir, path) = song(&bytes);
    let before = read(&path, true).unwrap().1.unwrap();
    assert_eq!(before.items.get("Title"), ["One", "Two"]);
    assert_eq!(before.pictures[0].description(), Some("Front"));
    assert_eq!(tags::summary(&path).unwrap().tags.picture_text(), "Front");
    assert_eq!(before.pictures[0].data().len(), 70_000);
    let saved = change(&path, &[(Title, &["New"])]);
    assert_eq!(saved.fields[&Title], ["New"]);
    assert_eq!(tags::picture(&path).unwrap().unwrap().len(), 70_000);
    let changed = fs::read(&path).unwrap();
    assert!(changed.windows(art.len()).any(|part| part == art));
    save(&path, None, None).unwrap();
    assert!(read(&path, true).unwrap().1.is_none());
    let removed = fs::read(path).unwrap();
    for kept in [&stream[..], &language, b"Unknown object"] {
        assert!(removed.windows(kept.len()).any(|part| part == kept));
    }
    assert_eq!(body(&removed), body(&bytes));
}

#[test]
fn the_old_track_counts_from_zero_and_keeps_its_type() {
    for (kind, value) in [(0, string("2")), (3, 2u32.to_le_bytes().to_vec())] {
        let mut bytes = TONE.to_vec();
        let old = record("WM/Track", [0; 4], kind, &value);
        insert(&mut bytes, LIBRARY, &[&[1, 0][..], &old].concat(), true);
        let (_dir, path) = song(&bytes);
        let data = tags::read(&path, &Custom::default()).unwrap();
        assert_eq!(data.fields[&TrackNumber], ["3"]);
        let after = change(&path, &[(TrackNumber, &["9"])]);
        let items = after.tags.get(Location::Asf).unwrap().1;
        assert_eq!(items.get("WM/TrackNumber"), ["9"]);
        assert_eq!(items.get("WM/Track"), ["8"]);
        assert_eq!(attribute_type(&path, "WM/Track"), kind);
        let cleared = change(&path, &[(TrackNumber, &[])]);
        assert!(!cleared.fields.contains_key(&TrackNumber));
    }
}

#[test]
fn protection_is_reported_before_playback_or_changes() {
    for id in [ENCRYPTION, EXTENDED_ENCRYPTION, ADVANCED_ENCRYPTION, STREAM] {
        let mut bytes = TONE.to_vec();
        if id == STREAM {
            bytes[SOUND + 49] |= 0x80;
        } else {
            insert(&mut bytes, id, &[], id == ADVANCED_ENCRYPTION);
        }
        let (_dir, path) = song(&bytes);
        let error = tags::read(&path, &Custom::default()).unwrap_err();
        assert!(error.reason().contains("Copy-protected"), "{error}");
        assert!(save(&path, None, None).is_err());
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}

#[test]
fn the_streams_decide_the_format_even_when_the_audio_codec_is_unknown() {
    let mut bytes = TONE.to_vec();
    bytes[SOUND + 54..SOUND + 56].fill(0xff);
    let (_dir, path) = song(&bytes);
    assert_eq!(read(&path, false).unwrap().0, Format::Wma);
    assert_eq!(has_lossless_sound(&path).unwrap(), None);

    let mut video = [0; 54];
    video[..16].copy_from_slice(&VIDEO);
    insert(&mut bytes, STREAM, &video, false);
    fs::write(&path, &bytes).unwrap();
    assert_eq!(read(&path, false).unwrap().0, Format::Video(Container::Asf));

    // Leave the decision to the player when no stream type is recognized.
    let mut bytes = TONE.to_vec();
    bytes[SOUND..SOUND + 16].fill(0);
    fs::write(&path, bytes).unwrap();
    assert_eq!(read(&path, false).unwrap().0, Format::Video(Container::Asf));
}

#[test]
fn a_save_repairs_a_stale_file_size_but_refuses_a_truncated_data_object() {
    let mut bytes = TONE.to_vec();
    // Some taggers grow the header without updating File Properties.
    let album = record("WM/AlbumTitle", [0; 4], 0, &string("Daylight"));
    insert(&mut bytes, LIBRARY, &[&[1, 0][..], &album].concat(), true);
    bytes[70..78].copy_from_slice(&TONE[70..78]);
    let (_dir, path) = song(&bytes);
    let after = change(&path, &[(Title, &["Sunrise"])]);
    assert_eq!(after.fields[&Album], ["Daylight"]);
    assert_eq!(body(&fs::read(&path).unwrap()), body(TONE));

    bytes.pop();
    fs::write(&path, &bytes).unwrap();
    assert!(save(&path, None, None).is_err());
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn a_marker_stays_at_the_same_packet_when_the_header_grows() {
    let mut bytes = TONE.to_vec();
    let marker = guid(0xf487cd01_a951_11cf_8ee6_00c00c205365);
    let mut data = guid(0x4cfedb20_75f6_11cf_9c0f_00a0c90349cb).to_vec();
    data.extend(1u32.to_le_bytes()); // one marker
    data.extend([0; 4]); // reserved, no name
    data.extend(50u64.to_le_bytes()); // first packet in the Data Object
    data.extend(31_000_000u64.to_le_bytes()); // start of the tone after 3.1 seconds of preroll
    data.extend(12u16.to_le_bytes());
    data.extend([0; 12]); // send time, flags, no description
    insert(&mut bytes, marker, &data, false);
    let (_dir, path) = song(&bytes);
    save(
        &path,
        Some(&vec![("Title".into(), vec!["New".into()])]),
        None,
    )
    .unwrap();
    let changed = fs::read(&path).unwrap();
    assert!(changed.len() > bytes.len());
    assert_eq!(body(&changed), body(&bytes));
    let header = Header::read(&File::open(path).unwrap()).unwrap();
    assert_eq!(header.all().find(|o| o.kind == marker).unwrap().body, data);
}

#[test]
fn a_boolean_is_four_bytes_in_extended_content_and_two_in_the_library() {
    let mut bytes = TONE.to_vec();
    let old = record("Flag", [0; 4], 2, &[0, 0]);
    insert(&mut bytes, METADATA, &[&[1, 0][..], &old].concat(), true);
    let (_dir, path) = song(&bytes);
    let edits = vec![("Flag".into(), vec!["1".into(), "0".into()])];
    save(&path, Some(&edits), None).unwrap();
    let tag = read(&path, false).unwrap().1.unwrap();
    assert_eq!(tag.items.get("Flag"), ["1", "0"]);
    let header = Header::read(&File::open(path).unwrap()).unwrap();
    let extended = header.all().find(|o| o.kind == EXTENDED).unwrap();
    assert!(extended.body.ends_with(&[2, 0, 4, 0, 1, 0, 0, 0]));
    let library = header.all().find(|o| o.kind == LIBRARY).unwrap();
    assert_eq!(library.body, [&[1, 0][..], &old].concat());
}

#[test]
fn a_broken_length_never_reaches_a_save() {
    for (at, replacement) in [
        (16, &u64::MAX.to_le_bytes()[..]),
        (46, &[0; 8]),
        (176, &[1; 4]),
    ] {
        let mut bytes = TONE.to_vec();
        bytes[at..at + replacement.len()].copy_from_slice(replacement);
        let (_dir, path) = song(&bytes);
        assert!(tags::read(&path, &Custom::default()).is_err());
        let edits = Fields::from([(Title, vec!["Changed".into()])]);
        assert!(tags::write(&path, &edits, &Custom::default()).is_err());
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}

#[test]
fn a_refused_header_edit_leaves_the_original_alone() {
    let signature = guid(0x2211b3fc_bd23_11d2_b4b7_00a0c955fc6e);
    for id in [signature, FILE, EXTENDED] {
        let mut bytes = TONE.to_vec();
        insert(&mut bytes, id, &[1, 0], false);
        let (_dir, path) = song(&bytes);
        let edits = vec![("Title".to_owned(), vec!["New".to_owned()])];
        assert!(save(&path, Some(&edits), None).is_err());
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}
