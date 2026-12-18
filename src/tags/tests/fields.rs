//! The fields added after the first releases and the custom tags, in every format.

use std::fs;

use super::{Result, assert_extra, fixture, payload, read, seed};
use crate::tags::{Custom, CustomId, CustomTag, Error, Field, Fields, Location, TagKind, open};

const FORMATS: [&str; 8] = ["mp3", "flac", "ogg", "opus", "wv", "wav", "aiff", "m4a"];

/// Each added field with the key Picard's tag mapping gives it in ID3, Vorbis comments, APE
/// and MP4. An empty key leaves the field out of the format.
/// <https://picard-docs.musicbrainz.org/en/latest/appendices/tag_mapping.html>
const ADDED: [(Field, [&str; 4]); 18] = {
    use Field::*;
    [
        (
            OriginalArtist,
            ["TOPE", "ORIGINALARTIST", "Original Artist", ""],
        ),
        (
            OriginalAlbum,
            ["TOAL", "ORIGINALALBUM", "Originalalbum", ""],
        ),
        (OriginalDate, ["TDOR", "ORIGINALDATE", "Originaldate", ""]),
        (
            Conductor,
            [
                "TPE3",
                "CONDUCTOR",
                "Conductor",
                "----:com.apple.iTunes:CONDUCTOR",
            ],
        ),
        (
            Lyricist,
            [
                "TEXT",
                "LYRICIST",
                "Lyricist",
                "----:com.apple.iTunes:LYRICIST",
            ],
        ),
        (
            Remixer,
            [
                "TPE4",
                "REMIXER",
                "MixArtist",
                "----:com.apple.iTunes:REMIXER",
            ],
        ),
        (
            Label,
            ["TPUB", "LABEL", "Label", "----:com.apple.iTunes:LABEL"],
        ),
        (
            CatalogNumber,
            [
                "TXXX:CATALOGNUMBER",
                "CATALOGNUMBER",
                "CatalogNumber",
                "----:com.apple.iTunes:CATALOGNUMBER",
            ],
        ),
        (
            Barcode,
            [
                "TXXX:BARCODE",
                "BARCODE",
                "Barcode",
                "----:com.apple.iTunes:BARCODE",
            ],
        ),
        (Isrc, ["TSRC", "ISRC", "ISRC", "----:com.apple.iTunes:ISRC"]),
        (Bpm, ["TBPM", "BPM", "BPM", "tmpo"]),
        (
            Key,
            ["TKEY", "KEY", "Key", "----:com.apple.iTunes:initialkey"],
        ),
        (Mood, ["TMOO", "MOOD", "Mood", "----:com.apple.iTunes:MOOD"]),
        (Grouping, ["TIT1", "GROUPING", "Grouping", "©grp"]),
        (
            Subtitle,
            [
                "TIT3",
                "SUBTITLE",
                "Subtitle",
                "----:com.apple.iTunes:SUBTITLE",
            ],
        ),
        (
            DiscSubtitle,
            [
                "TSST",
                "DISCSUBTITLE",
                "DiscSubtitle",
                "----:com.apple.iTunes:DISCSUBTITLE",
            ],
        ),
        (Copyright, ["TCOP", "COPYRIGHT", "Copyright", "cprt"]),
        (EncodedBy, ["TENC", "ENCODEDBY", "EncodedBy", "©too"]),
    ]
};

/// The key a tag of this kind stores an added field under, if it stores the field.
fn native_key(tag: TagKind, field: Field, keys: [&'static str; 4]) -> Option<&'static str> {
    let key = match tag {
        TagKind::Id3v22 | TagKind::Id3v23 | TagKind::Id3v24 => keys[0],
        TagKind::Vorbis => keys[1],
        TagKind::Ape => keys[2],
        TagKind::Mp4 => keys[3],
        TagKind::Riff => match field {
            Field::Copyright => "ICOP",
            Field::EncodedBy => "IENC",
            _ => "",
        },
        TagKind::Aiff => match field {
            Field::Copyright => "(c) ",
            _ => "",
        },
    };
    (!key.is_empty()).then_some(key)
}

fn value(field: Field) -> &'static str {
    match field {
        Field::OriginalDate => "1999",
        Field::Bpm => "128",
        Field::Isrc => "USRC17607839",
        _ => "Dvořák & Co",
    }
}

#[test]
fn added_fields_round_trip_under_their_native_keys() -> Result<()> {
    assert_eq!(Field::ALL.len(), 17 + ADDED.len());
    let mut stored = Vec::new();
    for ext in FORMATS {
        let (_dir, path) = fixture(ext)?;
        seed(&path)?;
        let before = read(&path)?;
        let audio = payload(ext, &fs::read(&path)?).to_vec();
        let mut edits = Fields::new();
        for (field, keys) in ADDED {
            assert!(!field.shown_by_default(), "{field:?} starts hidden");
            let key = native_key(before.tag, field, keys);
            assert_eq!(before.supports(field), key.is_some(), "{ext} {field:?}");
            if key.is_some() {
                edits.insert(field, vec![value(field).to_owned()]);
            } else {
                let refused = super::write(&path, &Fields::from([(field, vec!["x".into()])]));
                assert!(
                    matches!(refused, Err(Error::UnsupportedField(f)) if f == field),
                    "{ext} {field:?}"
                );
            }
        }
        stored.push((ext, edits.len()));
        super::write(&path, &edits)?;
        let after = read(&path)?;
        for (field, keys) in ADDED {
            let Some(key) = native_key(before.tag, field, keys) else {
                assert!(!after.fields.contains_key(&field));
                continue;
            };
            assert_eq!(after.fields[&field], [value(field)], "{ext} {field:?}");
            assert_eq!(
                after.items.get(key),
                [value(field)],
                "{ext} {field:?} {key}"
            );
        }
        assert_eq!(after.fields[&Field::Artist], ["Original"]);
        if ext != "aiff" {
            // The seeded extra of AIFF is its copyright chunk, which the edit replaced.
            assert_extra(&open(&path, false)?.tag);
        }
        assert_eq!(payload(ext, &fs::read(&path)?), audio, "{ext} audio");

        // Clearing removes the items.
        let clear: Fields = edits.keys().map(|&field| (field, Vec::new())).collect();
        super::write(&path, &clear)?;
        let cleared = read(&path)?;
        for (field, keys) in ADDED {
            assert!(!cleared.fields.contains_key(&field), "{ext} {field:?}");
            if let Some(key) = native_key(before.tag, field, keys) {
                assert!(!cleared.items.contains(key), "{ext} {key}");
            }
        }
    }
    assert_eq!(
        stored,
        [
            ("mp3", 18),
            ("flac", 18),
            ("ogg", 18),
            ("opus", 18),
            ("wv", 18),
            ("wav", 2),
            ("aiff", 1),
            ("m4a", 15)
        ]
    );
    Ok(())
}

#[test]
fn added_fields_check_their_values() -> Result<()> {
    let invalid = |ext: &str, field: Field, text: &str| -> Result<bool> {
        let (_dir, path) = fixture(ext)?;
        let before = fs::read(&path)?;
        let result = super::write(&path, &Fields::from([(field, vec![text.to_owned()])]));
        let invalid = matches!(result, Err(Error::InvalidValue { field: f, .. }) if f == field);
        assert_eq!(invalid, result.is_err(), "{result:?}");
        assert_eq!(
            invalid,
            fs::read(&path)? == before,
            "a refused edit writes nothing"
        );
        Ok(invalid)
    };
    // MP4 stores the tempo as a whole number. The other formats store text.
    for text in ["120.5", "fast", "0", "40000", "-3"] {
        assert!(invalid("m4a", Field::Bpm, text)?, "{text}");
        assert!(!invalid("flac", Field::Bpm, text)?, "{text}");
    }
    assert!(!invalid("m4a", Field::Bpm, "174")?);
    // ID3 gives the original release date the timestamp form of the date.
    for text in ["1999", "1999-05", "1999-05-17"] {
        assert!(!invalid("mp3", Field::OriginalDate, text)?, "{text}");
    }
    assert!(invalid("mp3", Field::OriginalDate, "May 1999")?);
    assert!(!invalid("flac", Field::OriginalDate, "May 1999")?);
    Ok(())
}

fn rating() -> Custom {
    [CustomTag {
        id: CustomId(4),
        name: "My Rating".into(),
        locations: [
            Some("TXXX:My Rating".into()),
            Some("MY RATING".into()),
            Some("My Rating".into()),
            Some("----:com.apple.iTunes:My Rating".into()),
            Some("IRTG".into()),
        ],
    }]
    .into_iter()
    .collect()
}

const RATING: Field = Field::Custom(CustomId(4));

#[test]
fn custom_tags_round_trip_in_every_format() -> Result<()> {
    let custom = rating();
    let definition = custom.get(CustomId(4)).unwrap();
    for ext in FORMATS {
        let (_dir, path) = fixture(ext)?;
        seed(&path)?;
        let before = crate::tags::read(&path, &custom)?;
        let audio = payload(ext, &fs::read(&path)?).to_vec();
        let edit = |values: &[&str]| {
            let values = values.iter().map(|&value| value.to_owned()).collect();
            crate::tags::write(&path, &Fields::from([(RATING, values)]), &custom)
        };
        let key = match before.tag {
            TagKind::Id3v22 | TagKind::Id3v23 | TagKind::Id3v24 => Location::Id3,
            TagKind::Vorbis => Location::Vorbis,
            TagKind::Ape => Location::Ape,
            TagKind::Mp4 => Location::Mp4,
            TagKind::Riff => Location::Riff,
            TagKind::Aiff => {
                // AIFF text chunks are a fixed set, so a custom tag has no place in them.
                assert!(!before.supports(RATING));
                let refused = edit(&["Five"]).unwrap_err();
                assert!(matches!(refused, Error::UnsupportedField(RATING)));
                assert!(refused.describe(&custom).contains("My Rating"));
                continue;
            }
        };
        let key = definition.location(key).unwrap();
        assert!(before.supports(RATING), "{ext}");
        assert!(!before.fields.contains_key(&RATING));

        edit(&["Five"])?;
        let after = crate::tags::read(&path, &custom)?;
        assert_eq!(after.fields[&RATING], ["Five"], "{ext}");
        assert_eq!(after.items.get(key), ["Five"], "{ext} {key}");
        assert_eq!(after.fields[&Field::Artist], ["Original"]);
        assert_extra(&open(&path, false)?.tag);
        assert_eq!(payload(ext, &fs::read(&path)?), audio, "{ext} audio");
        // Without the definition the value is still an item, under no field.
        let plain = read(&path)?;
        assert_eq!(plain.items.get(key), ["Five"]);
        assert!(plain.fields.keys().all(|field| Field::ALL.contains(field)));

        edit(&["Four"])?;
        assert_eq!(crate::tags::read(&path, &custom)?.fields[&RATING], ["Four"]);
        edit(&[])?;
        let cleared = crate::tags::read(&path, &custom)?;
        assert!(!cleared.fields.contains_key(&RATING) && !cleared.items.contains(key));
        assert_extra(&open(&path, false)?.tag);
    }
    Ok(())
}

#[test]
fn a_custom_tag_reads_what_other_programs_wrote() -> Result<()> {
    let custom = rating();
    // Vorbis field names and APE keys differ from the definition only in case.
    let (_dir, flac) = fixture("flac")?;
    let mut tag = open(&flac, true)?.tag;
    let super::Native::Vorbis(comments) = &mut tag else {
        unreachable!()
    };
    comments.push("my rating".into(), "One".into());
    comments.push("My Rating".into(), "Two".into());
    tag.save(&flac)?;
    let data = crate::tags::read(&flac, &custom)?;
    assert_eq!(data.fields[&RATING], ["One", "Two"]);
    // An edit replaces every spelling.
    crate::tags::write(
        &flac,
        &Fields::from([(RATING, vec!["Three".into()])]),
        &custom,
    )?;
    let data = crate::tags::read(&flac, &custom)?;
    assert_eq!(data.fields[&RATING], ["Three"]);
    assert_eq!(data.items.get("MY RATING"), ["Three"]);

    let (_dir, wv) = fixture("wv")?;
    let mut tag = open(&wv, true)?.tag;
    let super::Native::Ape(items) = &mut tag else {
        unreachable!()
    };
    items.insert(lofty::ape::ApeItem::new(
        "MY RATING".into(),
        lofty::tag::ItemValue::Text("Six".into()),
    )?);
    tag.save(&wv)?;
    assert_eq!(crate::tags::read(&wv, &custom)?.fields[&RATING], ["Six"]);

    // A definition without a key for the format leaves its files alone.
    let mut partial = custom.get(CustomId(4)).unwrap().clone();
    partial.locations[Location::Vorbis as usize] = None;
    let partial: Custom = [partial].into_iter().collect();
    let data = crate::tags::read(&flac, &partial)?;
    assert!(!data.supports(RATING) && !data.fields.contains_key(&RATING));
    let before = fs::read(&flac)?;
    let refused = crate::tags::write(&flac, &Fields::from([(RATING, vec!["x".into()])]), &partial);
    assert!(matches!(refused, Err(Error::UnsupportedField(RATING))));
    assert_eq!(fs::read(&flac)?, before);
    Ok(())
}

#[test]
fn a_definition_change_derives_the_fields_again_without_a_read() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    crate::tags::write(
        &path,
        &Fields::from([(RATING, vec!["Five".into()])]),
        &rating(),
    )?;
    let mut data = read(&path)?;
    assert!(!data.fields.contains_key(&RATING));
    fs::remove_file(&path)?;
    data.set_custom(&rating());
    assert_eq!(data.fields[&RATING], ["Five"]);
    assert!(data.supports(RATING));
    data.set_custom(&Custom::default());
    assert!(!data.fields.contains_key(&RATING) && !data.supports(RATING));
    Ok(())
}

#[test]
fn mp3_custom_tags_keep_frames_the_editor_does_not_know() -> Result<()> {
    use super::{frame, seed_frames};

    let custom = rating();
    for version in [3, 4] {
        let (_dir, path) = fixture("mp3")?;
        // A frame Lofty would not write back as it is, and a user text frame of another tag.
        let unknown = frame(*b"XABC", 0, b"\x01\x02\x03");
        let other = frame(*b"TXXX", 0, b"\0Other\0stays");
        seed_frames(&path, version, &[unknown.clone(), other.clone()])?;
        let audio = payload("mp3", &fs::read(&path)?).to_vec();
        for value in ["Five", "Dvořák"] {
            crate::tags::write(
                &path,
                &Fields::from([(RATING, vec![value.into()])]),
                &custom,
            )?;
            let bytes = fs::read(&path)?;
            for kept in [&unknown, &other] {
                assert!(
                    bytes.windows(kept.len()).any(|window| window == &kept[..]),
                    "v2.{version} keeps its other frames"
                );
            }
            assert!(bytes.ends_with(&audio));
            let data = crate::tags::read(&path, &custom)?;
            assert_eq!(data.fields[&RATING], [value]);
            assert_eq!(data.items.get("TXXX:Other"), ["stays"]);
        }
        crate::tags::write(&path, &Fields::from([(RATING, vec![])]), &custom)?;
        let data = crate::tags::read(&path, &custom)?;
        assert!(!data.items.contains("TXXX:My Rating"));
        assert_eq!(data.items.get("TXXX:Other"), ["stays"]);
    }
    Ok(())
}
