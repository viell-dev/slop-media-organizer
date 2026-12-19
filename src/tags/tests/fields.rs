//! The fields added after the first releases and the custom tags, in every format.

use std::fs;

use std::path::Path;

use lofty::{
    ape::ApeItem,
    mp4::{Atom, AtomData, AtomIdent, DataType},
    tag::ItemValue,
};

use super::{Native, Result, append_chunk, assert_extra, fixture, payload, read, seed};
use crate::tags::{
    self, Custom, CustomId, CustomTag, Error, Field, Fields, Location, Metadata, Opened, TagKind,
    Writing, native::owned, open, save::Change,
};

const FORMATS: [&str; 8] = ["mp3", "flac", "ogg", "opus", "wv", "wav", "aiff", "m4a"];

/// Each added field with the key Picard's tag mapping gives it in ID3, Vorbis comments, APE
/// and MP4. An empty key leaves the field out of the format. The table lacks the release date,
/// whose keys are in Picard's source.
/// <https://picard-docs.musicbrainz.org/en/latest/appendices/tag_mapping.html>
const ADDED: [(Field, [&str; 4]); 20] = {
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
            ReleaseDate,
            [
                "TDRL",
                "RELEASEDATE",
                "Releasedate",
                "----:com.apple.iTunes:RELEASEDATE",
            ],
        ),
        (
            RecordingDate,
            [
                "TXXX:RECORDINGDATE",
                "RECORDINGDATE",
                "Recordingdate",
                "----:com.apple.iTunes:RECORDINGDATE",
            ],
        ),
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
        TagKind::Id3v1 => "",
    };
    (!key.is_empty()).then_some(key)
}

fn value(field: Field) -> &'static str {
    match field {
        Field::OriginalDate => "1999",
        Field::ReleaseDate => "2004-05-27",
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
            ("mp3", 20),
            ("flac", 20),
            ("ogg", 20),
            ("opus", 20),
            ("wv", 20),
            ("wav", 2),
            ("aiff", 1),
            ("m4a", 17)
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
    assert!(!invalid("mp3", Field::ReleaseDate, "1999-05")?);
    assert!(invalid("mp3", Field::ReleaseDate, "May 1999")?);
    Ok(())
}

fn rating() -> Custom {
    let mut tag = CustomTag::named(CustomId(4), "My Rating");
    tag.keys[Location::Riff as usize] = vec!["IRTG".into()];
    [tag].into_iter().collect()
}

const RATING: Field = Field::Custom(CustomId(4));

#[test]
fn custom_tags_round_trip_in_every_format() -> Result<()> {
    let custom = rating();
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
            TagKind::Id3v1 => unreachable!("never the selected tag"),
        };
        let key = custom.keys(RATING, key).next().unwrap();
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
fn errors_call_a_field_as_its_column_does() {
    let custom = rating();
    let standard = Error::UnsupportedField(Field::CatalogNumber);
    assert_eq!(
        standard.to_string(),
        "The selected tag cannot store Catalog number"
    );
    assert_eq!(standard.describe(&custom), standard.to_string());
    let refused = Error::UnsupportedField(RATING);
    assert_eq!(
        refused.describe(&custom),
        "The selected tag cannot store My Rating"
    );
    // A removed tag's edit still has a message.
    assert_eq!(
        refused.describe(&Custom::default()),
        "The selected tag cannot store Custom tag"
    );
}

#[test]
fn a_custom_tag_reads_what_other_programs_wrote() -> Result<()> {
    let custom = rating();
    // Vorbis field names and APE keys differ from the definition only in case.
    let (_dir, flac) = fixture("flac")?;
    let Opened {
        mut tag, format, ..
    } = open(&flac, true)?;
    let super::Native::Vorbis(comments) = &mut tag else {
        unreachable!()
    };
    comments.push("my rating".into(), "One".into());
    comments.push("My Rating".into(), "Two".into());
    tag.save(&flac, format)?;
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
    let Opened {
        mut tag, format, ..
    } = open(&wv, true)?;
    let super::Native::Ape(items) = &mut tag else {
        unreachable!()
    };
    items.insert(lofty::ape::ApeItem::new(
        "MY RATING".into(),
        lofty::tag::ItemValue::Text("Six".into()),
    )?);
    tag.save(&wv, format)?;
    assert_eq!(crate::tags::read(&wv, &custom)?.fields[&RATING], ["Six"]);

    // A definition without a key for the format leaves its files alone.
    let mut partial = custom.get(CustomId(4)).unwrap().clone();
    partial.keys[Location::Vorbis as usize].clear();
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

/// Save one field as the editor does, from the values it read.
fn save(path: &Path, field: Field, values: &[&str]) -> std::result::Result<Metadata, Error> {
    let data = crate::tags::read(path, &rating())?;
    let values = values.iter().map(|&value| value.to_owned()).collect();
    Change::new(
        &data,
        Fields::from([(field, values)]),
        crate::tags::Writing::default(),
    )
    .save(path)
}

/// An edit and a clear of the field are both refused and leave every byte of the file.
fn assert_refused(path: &Path, field: Field) -> Result<()> {
    let before = fs::read(path)?;
    for values in [&["new"][..], &[]] {
        let refused = save(path, field, values);
        assert!(
            matches!(refused, Err(Error::InvalidValue { field: f, .. }) if f == field),
            "{refused:?}"
        );
        assert_eq!(fs::read(path)?, before, "a refused edit writes nothing");
    }
    Ok(())
}

#[test]
fn text_does_not_replace_ape_data() -> Result<()> {
    let (_dir, path) = fixture("wv")?;
    let Opened {
        mut tag, format, ..
    } = open(&path, true)?;
    let Native::Ape(items) = &mut tag else {
        unreachable!()
    };
    items.insert(ApeItem::new(
        "My Rating".into(),
        ItemValue::Binary(b"SECRET".to_vec()),
    )?);
    tag.save(&path, format)?;
    assert!(
        !crate::tags::read(&path, &rating())?
            .fields
            .contains_key(&RATING),
        "the field shows no text"
    );
    assert_refused(&path, RATING)?;
    // Other fields of the file stay editable, and the item stays as stored.
    save(&path, Field::Title, &["Changed"])?;
    let Native::Ape(items) = open(&path, true)?.tag else {
        unreachable!()
    };
    let item = items.get("My Rating").unwrap();
    assert_eq!(item.value(), &ItemValue::Binary(b"SECRET".to_vec()));
    Ok(())
}

fn atom(key: &str) -> AtomIdent<'static> {
    AtomIdent::Freeform {
        mean: "com.apple.iTunes".into(),
        name: key.to_owned().into(),
    }
}

fn secret() -> AtomData {
    AtomData::Unknown {
        code: DataType::Reserved,
        data: b"SECRET".to_vec(),
    }
}

#[test]
fn text_does_not_replace_mp4_data() -> Result<()> {
    // A custom tag's atom with only binary data, a standard field's, and one that also holds
    // text, which the field shows. Numbers show as text but keep their type.
    for (field, key, data, shown) in [
        (RATING, "My Rating", vec![secret()], &[][..]),
        (Field::Mood, "MOOD", vec![secret()], &[]),
        (
            RATING,
            "My Rating",
            vec![AtomData::UTF8("shown".into()), secret()],
            &["shown"],
        ),
        (
            RATING,
            "My Rating",
            vec![AtomData::SignedInteger(42)],
            &["42"],
        ),
        (
            RATING,
            "My Rating",
            vec![
                AtomData::UTF8("shown".into()),
                AtomData::UnsignedInteger(42),
            ],
            &["shown", "42"],
        ),
    ] {
        let (_dir, path) = fixture("m4a")?;
        let Opened {
            mut tag, format, ..
        } = open(&path, true)?;
        let Native::Mp4(atoms) = &mut tag else {
            unreachable!()
        };
        let stored = Atom::from_collection(atom(key), data).unwrap();
        atoms.insert(stored.clone());
        tag.save(&path, format)?;
        let before = crate::tags::read(&path, &rating())?;
        assert_eq!(
            before.fields.get(&field).map_or(&[][..], Vec::as_slice),
            shown,
            "{field:?}"
        );
        assert_refused(&path, field)?;
        save(&path, Field::Title, &["Changed"])?;
        let Native::Mp4(atoms) = open(&path, true)?.tag else {
            unreachable!()
        };
        assert_eq!(atoms.get(&atom(key)), Some(&stored), "{field:?}");
    }
    Ok(())
}

#[test]
fn mp4_tempo_stays_editable() -> Result<()> {
    // The tempo is a number, so a stored tempo is replaced rather than refused.
    let (_dir, path) = fixture("m4a")?;
    save(&path, Field::Bpm, &["128"])?;
    assert_eq!(
        save(&path, Field::Bpm, &["140"])?.fields[&Field::Bpm],
        ["140"]
    );
    assert!(
        !save(&path, Field::Bpm, &[])?
            .fields
            .contains_key(&Field::Bpm)
    );
    Ok(())
}

/// Give a WAV file a RIFF INFO list of these items, as another program stored them.
fn seed_info(path: &Path, items: &[(&[u8; 4], &str)]) -> Result<()> {
    let mut list = b"INFO".to_vec();
    for (id, value) in items {
        list.extend(*id);
        list.extend(u32::try_from(value.len() + 1)?.to_le_bytes());
        list.extend(value.as_bytes());
        list.push(0);
        list.resize(list.len().next_multiple_of(2), 0);
    }
    append_chunk(path, *b"LIST", &list)
}

#[test]
fn riff_info_keys_are_read_and_replaced_in_any_case() -> Result<()> {
    let (_dir, path) = fixture("wav")?;
    seed_info(&path, &[(b"irtg", "original"), (b"inam", "Lower")])?;
    let before = crate::tags::read(&path, &rating())?;
    assert_eq!(before.fields[&RATING], ["original"]);
    assert_eq!(before.fields[&Field::Title], ["Lower"]);

    let after = save(&path, RATING, &["new"])?;
    assert_eq!(after.fields[&RATING], ["new"]);
    assert_eq!(after.items.get("IRTG"), ["new"]);
    assert!(!after.items.contains("irtg"), "one item replaced the other");
    assert_eq!(after.fields[&Field::Title], ["Lower"]);
    let cleared = save(&path, Field::Title, &[])?;
    assert!(!cleared.items.contains("inam") && !cleared.items.contains("INAM"));
    assert_eq!(cleared.fields[&RATING], ["new"]);
    Ok(())
}

#[test]
fn riff_info_keys_in_several_spellings_refuse_an_edit() -> Result<()> {
    let (_dir, path) = fixture("wav")?;
    seed_info(
        &path,
        &[(b"irtg", "one"), (b"IRTG", "two"), (b"INAM", "Title")],
    )?;
    let before = crate::tags::read(&path, &rating())?;
    assert_eq!(before.items.get("irtg"), ["one"]);
    assert_eq!(before.items.get("IRTG"), ["two"]);
    assert_eq!(
        before.fields[&RATING].len(),
        1,
        "the field shows one of them"
    );
    assert_refused(&path, RATING)?;
    // Another field's edit keeps both.
    let after = save(&path, Field::Title, &["Kept"])?;
    assert_eq!(after.items.get("INAM"), ["Kept"]);
    assert_eq!(after.items.get("irtg"), ["one"]);
    assert_eq!(after.items.get("IRTG"), ["two"]);

    // The same spelling twice shows both values, so an edit replaces both.
    let (_dir, path) = fixture("wav")?;
    seed_info(&path, &[(b"IRTG", "one"), (b"IRTG", "two"), (b"IRTG", "x")])?;
    let before = crate::tags::read(&path, &rating())?;
    assert_eq!(before.fields[&RATING], ["one", "two", "x"]);
    assert_eq!(save(&path, RATING, &["new"])?.items.get("IRTG"), ["new"]);
    assert!(!save(&path, RATING, &[])?.items.contains("IRTG"));
    Ok(())
}

/// Give a FLAC file these comments, as another program stored them.
fn seed_comments(path: &Path, comments: &[(&str, &str)]) -> Result<()> {
    let Opened {
        mut tag, format, ..
    } = open(path, true)?;
    let Native::Vorbis(stored) = &mut tag else {
        unreachable!()
    };
    for (key, value) in comments {
        stored.push((*key).into(), (*value).into());
    }
    tag.save(path, format)?;
    Ok(())
}

#[test]
fn fields_read_the_keys_other_programs_use() -> Result<()> {
    for (field, stored, shown) in [
        (
            Field::TitleSort,
            &[("TITLESORTORDER", "Other")][..],
            "Other",
        ),
        (Field::AlbumSort, &[("AlbumSortOrder", "Other")], "Other"),
        (Field::ReleaseDate, &[("RELEASEYEAR", "2004")], "2004"),
        (
            Field::Label,
            &[("ORGANIZATION", "Second"), ("PUBLISHER", "First")],
            "First",
        ),
        (Field::Label, &[("ORGANIZATION", "Second")], "Second"),
        // The field's own key comes first, unless it is blank.
        (
            Field::Label,
            &[("PUBLISHER", "Other"), ("LABEL", "Own")],
            "Own",
        ),
        (
            Field::Label,
            &[("PUBLISHER", "Other"), ("LABEL", "")],
            "Other",
        ),
    ] {
        let (_dir, path) = fixture("flac")?;
        seed_comments(&path, stored)?;
        assert_eq!(read(&path)?.fields[&field], [shown], "{field:?} {stored:?}");
    }
    Ok(())
}

#[test]
fn an_edit_leaves_no_contradicting_key() -> Result<()> {
    let label = |publisher, organization, values: &[&str]| -> Result<[Vec<String>; 3]> {
        let (_dir, path) = fixture("flac")?;
        seed_comments(
            &path,
            &[("PUBLISHER", publisher), ("ORGANIZATION", organization)],
        )?;
        let saved = save(&path, Field::Label, values)?;
        Ok(["LABEL", "PUBLISHER", "ORGANIZATION"].map(|key| owned(&saved.items.get(key))))
    };
    let new = || vec!["New".to_owned()];
    assert_eq!(label("Old", "Old", &["New"])?, [new(), new(), new()]);
    // A key with another value is about something else.
    assert_eq!(
        label("Old", "Other", &["New"])?,
        [new(), new(), vec!["Other".to_owned()]]
    );
    // After clearing a field nothing may show up in it.
    assert!(label("Old", "Other", &[])?.iter().all(Vec::is_empty));

    // Only an edit of the field touches them, and other programs' keys are not added.
    let (_dir, path) = fixture("flac")?;
    seed_comments(&path, &[("PUBLISHER", "Old")])?;
    let saved = save(&path, Field::Title, &["New"])?;
    assert_eq!(saved.items.get("PUBLISHER"), ["Old"]);
    assert!(!saved.items.contains("LABEL"));
    let (_dir, path) = fixture("flac")?;
    let saved = save(&path, Field::Label, &["New"])?;
    assert_eq!(saved.items.get("LABEL"), ["New"]);
    assert!(!saved.items.contains("PUBLISHER") && !saved.items.contains("ORGANIZATION"));
    Ok(())
}

/// A tag defined before its key was also read for a standard field stays a tag of its own.
#[test]
fn a_custom_tag_keeps_its_key_from_a_standard_field() -> Result<()> {
    let custom = |keys: [Option<&str>; 5]| {
        Custom::from_iter([CustomTag {
            id: CustomId(1),
            name: "Own".into(),
            keys: keys.map(|key| key.map(str::to_owned).into_iter().collect()),
        }])
    };
    let mp4 = "----:com.apple.iTunes:ReleaseDate";
    let release = [Some("TXXX:ReleaseDate"), None, None, Some(mp4), None];
    let publisher = [None, Some("PUBLISHER"), None, None, None];
    for (kind, keys, field) in [
        ("flac", publisher, Field::Label),
        ("mp3", release, Field::ReleaseDate),
        ("m4a", release, Field::ReleaseDate),
    ] {
        let custom = custom(keys);
        let own = Field::Custom(CustomId(1));
        let (_dir, path) = fixture(kind)?;
        let edit = |field, values: &[&str]| -> Result<[Option<Vec<String>>; 2]> {
            let values = values.iter().map(|&value| value.to_owned()).collect();
            crate::tags::write(&path, &Fields::from([(field, values)]), &custom)?;
            let fields = crate::tags::read(&path, &custom)?.fields;
            Ok([own, field].map(|field| fields.get(&field).cloned()))
        };
        let value = |text: &str| Some(vec![text.to_owned()]);
        edit(own, &["1999"])?;
        assert_eq!(edit(Field::Title, &["New"])?, [value("1999"), value("New")]);
        assert_eq!(edit(field, &["2004"])?, [value("1999"), value("2004")]);
        assert_eq!(edit(field, &[])?, [value("1999"), None], "{kind}");
        edit(field, &["2004"])?;
        edit(own, &[])?;
        assert_eq!(edit(field, &["2005"])?, [None, value("2005")], "{kind}");
    }
    Ok(())
}

#[test]
fn id3_release_dates_in_user_text_follow_an_edit() -> Result<()> {
    use super::{frame, seed_frames};

    for version in [3, 4] {
        let (_dir, path) = fixture("mp3")?;
        let other = frame(*b"TXXX", 0, b"\0Other\0stays");
        let date = frame(*b"TXXX", 0, b"\0RELEASEDATE\x002004");
        let year = frame(*b"TXXX", 0, b"\0RELEASEYEAR\x001999");
        seed_frames(&path, version, &[date, year, other.clone()])?;
        let audio = payload("mp3", &fs::read(&path)?).to_vec();
        assert_eq!(read(&path)?.fields[&Field::ReleaseDate], ["2004"]);

        let saved = save(&path, Field::ReleaseDate, &["2005-06"])?;
        assert_eq!(saved.items.get("TDRL"), ["2005-06"], "v2.{version}");
        assert_eq!(saved.items.get("TXXX:RELEASEDATE"), ["2005-06"]);
        assert_eq!(saved.items.get("TXXX:RELEASEYEAR"), ["1999"]);
        let bytes = fs::read(&path)?;
        assert!(bytes.windows(other.len()).any(|part| part == &other[..]));
        assert!(bytes.ends_with(&audio));

        let cleared = save(&path, Field::ReleaseDate, &[])?;
        for key in ["TDRL", "TXXX:RELEASEDATE", "TXXX:RELEASEYEAR"] {
            assert!(!cleared.items.contains(key), "v2.{version} {key}");
        }
        assert_eq!(cleared.items.get("TXXX:Other"), ["stays"]);
    }

    let (_dir, path) = fixture("wv")?;
    let Opened {
        mut tag, format, ..
    } = open(&path, true)?;
    let Native::Ape(items) = &mut tag else {
        unreachable!()
    };
    let year = ItemValue::Text("2004".into());
    items.insert(ApeItem::new("ReleaseYear".into(), year)?);
    tag.save(&path, format)?;
    assert_eq!(read(&path)?.fields[&Field::ReleaseDate], ["2004"]);
    let saved = save(&path, Field::ReleaseDate, &["2005"])?;
    assert_eq!(saved.items.get("Releasedate"), ["2005"]);
    assert_eq!(saved.items.get("ReleaseYear"), ["2005"]);
    Ok(())
}

#[test]
fn m4a_sort_orders_without_a_type_are_text() -> Result<()> {
    let untyped = |data: &[u8]| AtomData::Unknown {
        code: DataType::Reserved,
        data: data.to_vec(),
    };
    for (field, id) in [
        (Field::TitleSort, *b"sonm"),
        (Field::ArtistSort, *b"soar"),
        (Field::AlbumSort, *b"soal"),
        (Field::AlbumArtistSort, *b"soaa"),
        (Field::ComposerSort, *b"soco"),
    ] {
        let seeded = |data| -> Result<_> {
            let (dir, path) = fixture("m4a")?;
            let Opened {
                mut tag, format, ..
            } = open(&path, true)?;
            let Native::Mp4(atoms) = &mut tag else {
                unreachable!()
            };
            atoms.insert(Atom::new(AtomIdent::Fourcc(id), data));
            tag.save(&path, format)?;
            Ok((dir, path))
        };
        let (_dir, path) = seeded(untyped("Kanno Yōko".as_bytes()))?;
        assert_eq!(read(&path)?.fields[&field], ["Kanno Yōko"], "{field:?}");
        assert_eq!(save(&path, field, &["New"])?.fields[&field], ["New"]);
        assert!(!save(&path, field, &[])?.fields.contains_key(&field));
        // What is not text stays out of reach.
        let (_dir, path) = seeded(untyped(b"\xff\xfe"))?;
        assert!(!read(&path)?.fields.contains_key(&field));
        assert_refused(&path, field)?;
    }
    Ok(())
}

/// These definitions and the keys of one field in one format.
fn chosen(field: Field, location: Location, keys: &[&str]) -> Custom {
    let mut custom = Custom::default();
    let keys = keys.iter().map(|&key| key.to_owned()).collect();
    custom.choose(field, location, Some(keys));
    custom.checked(&Custom::default()).unwrap()
}

fn texts(values: &[&str]) -> Vec<String> {
    values.iter().map(|&value| value.to_owned()).collect()
}

/// Save an edit the way the editor does and return what the file then holds.
fn save_with(
    path: &Path,
    field: Field,
    values: &[&str],
    custom: &Custom,
) -> std::result::Result<Metadata, Error> {
    let data = crate::tags::read(path, custom)?;
    Change::new(
        &data,
        Fields::from([(field, texts(values))]),
        crate::tags::Writing::default(),
    )
    .save(path)
}

#[test]
fn chosen_keys_are_read_in_order_and_all_written_in_every_format() -> Result<()> {
    for (ext, field, location, keys) in [
        (
            "mp3",
            Field::CatalogNumber,
            Location::Id3,
            ["TXXX:CATALOGNUMBER", "TXXX:LabelNo", "TMED"],
        ),
        (
            "flac",
            Field::CatalogNumber,
            Location::Vorbis,
            ["CATALOGNUMBER", "LABELNO", "CATALOG NUMBER"],
        ),
        (
            "wv",
            Field::CatalogNumber,
            Location::Ape,
            ["CatalogNumber", "LabelNo", "Catalog Number"],
        ),
        (
            "m4a",
            Field::CatalogNumber,
            Location::Mp4,
            [
                "----:com.apple.iTunes:CATALOGNUMBER",
                "----:com.apple.iTunes:LABELNO",
                "----:org.example:Number",
            ],
        ),
        (
            "wav",
            Field::Title,
            Location::Riff,
            ["INAM", "ITTL", "ISBJ"],
        ),
    ] {
        let custom = chosen(field, location, &keys);
        let second = chosen(field, location, &keys[1..2]);
        let (_dir, path) = fixture(ext)?;
        let other = if ext == "wav" {
            Field::Artist
        } else {
            Field::Title
        };
        save_with(&path, other, &["Other"], &custom)?;
        let audio = payload(ext, &fs::read(&path)?).to_vec();

        // Only the second key has a value, so that is the one shown.
        save_with(&path, field, &["CN-041"], &second)?;
        let data = crate::tags::read(&path, &custom)?;
        assert_eq!(data.fields[&field], ["CN-041"], "{ext}");
        assert!(!data.items.contains(keys[0]), "{ext}");
        // An edit of something else leaves all of them alone.
        let data = save_with(&path, other, &["Changed"], &custom)?;
        assert!(!data.items.contains(keys[0]) && !data.items.contains(keys[2]));

        let data = save_with(&path, field, &["CN-042"], &custom)?;
        for key in keys {
            assert_eq!(data.items.get(key), ["CN-042"], "{ext} {key}");
        }
        assert_eq!(data.fields[&field], ["CN-042"]);
        assert_eq!(data.fields[&other], ["Changed"]);
        assert_eq!(payload(ext, &fs::read(&path)?), audio, "{ext} audio");

        let data = save_with(&path, field, &[], &custom)?;
        assert!(keys.iter().all(|key| !data.items.contains(key)), "{ext}");
        assert_eq!(data.fields[&other], ["Changed"]);
    }
    Ok(())
}

#[test]
fn the_whole_list_of_the_first_key_with_a_value_is_shown() -> Result<()> {
    let keys = ["CATALOGNUMBER", "LABELNO", "CATALOG NUMBER"];
    let custom = chosen(Field::CatalogNumber, Location::Vorbis, &keys);
    let (_dir, path) = fixture("flac")?;
    seed_comments(
        &path,
        &[
            ("CATALOGNUMBER", ""),
            ("LABELNO", "One"),
            ("LabelNo", "Two"),
            ("CATALOG NUMBER", "Three"),
        ],
    )?;
    let data = crate::tags::read(&path, &custom)?;
    assert_eq!(data.fields[&Field::CatalogNumber], ["One", "Two"]);
    let stored = tags::stored(data.tag, &data.items, Field::CatalogNumber, &custom);
    let stored: Vec<_> = stored
        .iter()
        .map(|stored| (stored.key.as_str(), stored.values.len()))
        .collect();
    assert_eq!(
        stored,
        [("CATALOGNUMBER", 0), ("LABELNO", 2), ("CATALOG NUMBER", 1)]
    );
    Ok(())
}

#[test]
fn only_chosen_keys_with_different_values_conflict() {
    let names = ["CATALOGNUMBER", "LABELNO", "CATALOG NUMBER"];
    let custom = chosen(Field::CatalogNumber, Location::Vorbis, &names);
    let conflicting = |items: &[(&str, &str)], custom: &Custom| {
        let items = items.iter().copied().collect();
        tags::conflict(TagKind::Vorbis, &items, Field::CatalogNumber, custom)
    };
    let one = [("LABELNO", "CN-041")];
    let same = [("LABELNO", "CN-041"), ("CATALOG NUMBER", "CN-041")];
    let blank = [("LABELNO", "CN-041"), ("CATALOG NUMBER", "")];
    let other = [("LABELNO", "CN-041"), ("CATALOG NUMBER", "CN 41")];
    for items in [&one[..], &same, &blank, &[]] {
        assert!(!conflicting(items, &custom), "{items:?}");
    }
    assert!(conflicting(&other, &custom));

    // The built-in mapping leaves a key with another value alone.
    let built_in = Custom::default();
    let items = [("LABEL", "Own"), ("PUBLISHER", "Other")];
    let items = items.into_iter().collect();
    let label = |custom: &Custom, values: &[&str]| {
        let keys = tags::written(
            TagKind::Vorbis,
            &items,
            Field::Label,
            &texts(values),
            custom,
        );
        keys.into_iter().map(str::to_owned).collect::<Vec<_>>()
    };
    assert_eq!(label(&built_in, &["New"]), ["LABEL"]);
    assert_eq!(label(&built_in, &[]), ["LABEL", "PUBLISHER"]);
    assert!(!tags::conflict(
        TagKind::Vorbis,
        &items,
        Field::Label,
        &built_in
    ));
    let all = ["LABEL", "PUBLISHER", "ORGANIZATION"];
    let custom = chosen(Field::Label, Location::Vorbis, &all);
    assert_eq!(label(&custom, &["New"]), all);
    assert!(tags::conflict(
        TagKind::Vorbis,
        &items,
        Field::Label,
        &custom
    ));
    let edit = Fields::from([
        (Field::Label, texts(&["New"])),
        (Field::Title, texts(&["A"])),
    ]);
    let replaced = tags::replaced(TagKind::Vorbis, &items, &edit, Field::Label, &custom);
    let expected = all.into_iter().zip([&["Own"][..], &["Other"], &[]]);
    let expected = expected.map(|(key, old)| tags::Replaced {
        key: key.to_owned(),
        old: texts(old),
        new: texts(&["New"]),
    });
    assert_eq!(replaced.unwrap(), expected.collect::<Vec<_>>());
}

/// A new value leaves a further built-in key with another one alone, but clearing the field also
/// removes that one, which the editor does not show.
#[test]
fn clearing_a_field_asks_about_another_value_under_a_built_in_key() -> Result<()> {
    let asked = |publisher, values: &[&str]| -> Result<Vec<(String, String)>> {
        let (_dir, path) = fixture("flac")?;
        seed_comments(&path, &[("LABEL", "Own"), ("PUBLISHER", publisher)])?;
        let data = read(&path)?;
        let edits = Fields::from([(Field::Label, texts(values))]);
        let change = Change::new(&data, edits, crate::tags::Writing::default());
        let differs = change.differs().map(|loss| {
            assert_eq!((loss.tag, loss.field), (None, Field::Label));
            assert_eq!(loss.key.new, texts(values));
            (loss.key.key.clone(), loss.key.old.concat())
        });
        Ok(differs.collect())
    };
    assert_eq!(asked("Other", &["New"])?, []);
    let both = [("LABEL", "Own"), ("PUBLISHER", "Other")];
    let both = both.map(|(key, old)| (key.to_owned(), old.to_owned()));
    assert_eq!(asked("Other", &[])?, both);
    assert_eq!(asked("Own", &[])?, []);
    Ok(())
}

/// A key decides how its value is stored, whichever field it belongs to. An edit has to fit all
/// of them.
#[test]
fn chosen_keys_keep_the_form_of_their_frame() -> Result<()> {
    use super::{frame, seed_frames};

    for version in [3, 4] {
        let (_dir, path) = fixture("mp3")?;
        seed_frames(&path, version, &[frame(*b"TXXX", 0, b"\0YEAR\x001999")])?;
        let custom = chosen(Field::Date, Location::Id3, &["TDRC", "TXXX:YEAR"]);
        let data = crate::tags::read(&path, &custom)?;
        assert_eq!(data.fields[&Field::Date], ["1999"]);
        assert!(!data.tag.multiple(Field::Date, &custom));
        let refused = save_with(&path, Field::Date, &["May 1999"], &custom);
        assert!(matches!(refused, Err(Error::InvalidValue { .. })));
        let data = save_with(&path, Field::Date, &["2004-06-05"], &custom)?;
        assert_eq!(data.items.get("TDRC"), ["2004-06-05"], "v2.{version}");
        assert_eq!(data.items.get("TXXX:YEAR"), ["2004-06-05"]);

        // Without the date frame, the text is free.
        let text = chosen(Field::Date, Location::Id3, &["TXXX:YEAR"]);
        assert!(data.tag.refusal(Field::Date, "May 1999", &text).is_none());
        let data = save_with(&path, Field::Date, &["May 1999"], &text)?;
        assert_eq!(data.fields[&Field::Date], ["May 1999"]);
        assert_eq!(data.items.get("TDRC"), ["2004-06-05"]);

        let custom = chosen(Field::Comment, Location::Id3, &["COMM", "TXXX:Note"]);
        let data = save_with(&path, Field::Comment, &["Live"], &custom)?;
        assert_eq!(data.items.get("COMM"), ["Live"]);
        assert_eq!(data.items.get("TXXX:Note"), ["Live"]);
        assert!(!data.tag.multiple(Field::Comment, &custom));
    }

    let (_dir, path) = fixture("m4a")?;
    let tempo = ["tmpo", "----:com.apple.iTunes:Tempo"];
    let custom = chosen(Field::Bpm, Location::Mp4, &tempo);
    let refused = save_with(&path, Field::Bpm, &["128.5"], &custom);
    assert!(matches!(refused, Err(Error::InvalidValue { .. })));
    let data = save_with(&path, Field::Bpm, &["128"], &custom)?;
    assert!(tempo.iter().all(|key| data.items.get(key) == ["128"]));
    let custom = chosen(Field::Bpm, Location::Mp4, &tempo[1..]);
    let data = save_with(&path, Field::Bpm, &["128.5"], &custom)?;
    assert_eq!(data.items.get("tmpo"), ["128"]);
    assert_eq!(data.fields[&Field::Bpm], ["128.5"]);
    Ok(())
}

#[test]
fn a_chosen_vorbis_number_can_hold_its_total() -> Result<()> {
    let custom = chosen(
        Field::TrackNumber,
        Location::Vorbis,
        &["TRACKNUMBER", "TRACK"],
    );
    let (_dir, path) = fixture("flac")?;
    seed_comments(&path, &[("TRACK", "3/12")])?;
    let data = crate::tags::read(&path, &custom)?;
    assert_eq!(data.fields[&Field::TrackNumber], ["3"]);
    assert_eq!(data.fields[&Field::TrackTotal], ["12"]);
    let data = save_with(&path, Field::TrackNumber, &["4"], &custom)?;
    assert_eq!(data.items.get("TRACK"), ["4"]);
    assert_eq!(data.items.get("TRACKNUMBER"), ["4"]);
    assert_eq!(data.items.get("TRACKTOTAL"), ["12"]);
    assert_eq!(data.fields[&Field::TrackTotal], ["12"]);
    Ok(())
}

/// An edit of a number or its total writes the other one too where a field has both. What it
/// would replace without showing it has to be asked about.
#[test]
fn an_edit_of_a_vorbis_number_or_total_replaces_only_what_is_shown() -> Result<()> {
    use Field::{TrackNumber, TrackTotal};

    let keys = ["TRACKNUMBER", "TRACK", "TRACKTOTAL", "MYTOTAL"];
    let stored: [&[&str]; 4] = [
        &["", "3", "3/12", "3/14", "/12"],
        &["", "3", "9", "3/12", "9/14"],
        &["", "12"],
        &["", "12", "99"],
    ];
    let seeds = stored[0].iter().flat_map(|&a| {
        let rest = stored[1].iter().flat_map(move |&b| {
            let rest = stored[2].iter();
            rest.flat_map(move |&c| stored[3].iter().map(move |&d| [a, b, c, d]))
        });
        rest.collect::<Vec<_>>()
    });
    let vorbis = Location::Vorbis;
    let number = chosen(TrackNumber, vorbis, &keys[..2]);
    let total = chosen(TrackTotal, vorbis, &keys[2..]);
    let mut both = number.clone();
    both.adopt(TrackTotal, &total);
    // Whether a text has the number or the total of a field.
    let half = |index: usize, text: &str, field| {
        let (number, total) = match index {
            0 | 1 => text.split_once('/').unwrap_or((text, "")),
            _ => ("", text),
        };
        if field == TrackNumber { number } else { total }.to_owned()
    };
    let mut asked = 0;
    let mut saved = 0;
    let built_in = Custom::default();
    let own = ["TRACKNUMBER", "TRACK", "TRACKTOTAL", "TOTALTRACKS"];
    let mappings = [
        (&number, keys),
        (&total, keys),
        (&both, keys),
        (&built_in, own),
    ];
    for (seed, (custom, keys)) in seeds.flat_map(|seed| mappings.map(|to| (seed, to))) {
        for (field, value) in [
            (TrackNumber, &["4"][..]),
            (TrackNumber, &[]),
            (TrackTotal, &["15"]),
            (TrackTotal, &[]),
        ] {
            let case = format!(
                "{seed:?} {field:?} {value:?} {:?}",
                custom.chosen(field, vorbis)
            );
            let mut tag = Native::Vorbis(lofty::ogg::tag::VorbisComments::new());
            let Native::Vorbis(comments) = &mut tag else {
                unreachable!()
            };
            for (key, text) in keys.iter().zip(seed).filter(|(_, text)| !text.is_empty()) {
                comments.push((*key).into(), text.into());
            }
            let items = tag.items();
            let shown = |field| tags::field_values(TagKind::Vorbis, &items, field, custom);
            let before = [TrackNumber, TrackTotal].map(shown);
            let edit = Fields::from([(field, texts(value))]);
            tag.apply(&edit, custom)?;
            let after = tag.items();
            // The question lists everything that becomes of the fields.
            let replaced = tags::replaced(TagKind::Vorbis, &items, &edit, field, custom)?;
            for key in keys {
                let listed = replaced.iter().find(|replaced| replaced.key == key);
                let new =
                    listed.map_or_else(|| owned(&items.get(key)), |listed| listed.new.clone());
                assert_eq!(after.get(key), new, "{case} {key}");
                assert!(listed.is_none_or(|listed| listed.old == items.get(key)));
            }
            if tags::conflict(TagKind::Vorbis, &items, field, custom) {
                asked += 1;
                continue;
            }
            saved += 1;
            for (part, shown) in [TrackNumber, TrackTotal].into_iter().zip(&before) {
                let new = tags::field_values(TagKind::Vorbis, &after, part, custom);
                let shown = owned(shown);
                let expected = if part == field {
                    texts(value)
                } else {
                    shown.clone()
                };
                assert_eq!(new, expected, "{case}");
                for (index, key) in keys.iter().enumerate() {
                    let old = half(index, seed[index], part);
                    let new = half(index, &after.get(key).concat(), part);
                    assert!(
                        old.is_empty() || old == new || shown.concat() == old,
                        "{case} lost {old} in {key}"
                    );
                }
            }
        }
    }
    assert!(asked > 100 && saved > 100, "{asked} {saved}");
    Ok(())
}

/// The built-in fields have two for a total, which are always written together.
#[test]
fn two_totals_that_differ_are_not_replaced_unasked() -> Result<()> {
    use Field::{CatalogNumber, TrackNumber, TrackTotal};

    let (_dir, path) = fixture("flac")?;
    let custom = Custom::default();
    // The app would not write two totals that differ.
    let mut other = custom.clone();
    other.choose(
        CatalogNumber,
        Location::Vorbis,
        Some(texts(&["TOTALTRACKS"])),
    );
    let write = |field, text, custom: &Custom| {
        tags::write(&path, &Fields::from([(field, texts(&[text]))]), custom)
    };
    write(TrackTotal, "12", &custom)?;
    write(CatalogNumber, "14", &other)?;
    let data = tags::read(&path, &custom)?;
    assert_eq!(data.fields[&TrackTotal], ["12"]);
    let change = |field, values: &[&str]| {
        let edits = Fields::from([(field, texts(values))]);
        Change::new(&data, edits, Writing::default())
    };
    for values in [&[][..], &["13"]] {
        let change = change(TrackTotal, values);
        let keys = change.differs().map(|loss| &loss.key.key);
        assert_eq!(keys.collect::<Vec<_>>(), ["TRACKTOTAL", "TOTALTRACKS"]);
    }
    let number = change(TrackNumber, &["3"]);
    assert_eq!(number.differs().count(), 0, "both totals stay");
    let saved = number.save(&path)?;
    assert_eq!(saved.items.get("TOTALTRACKS"), ["14"]);
    Ok(())
}

#[test]
fn the_other_half_of_a_vorbis_number_keeps_its_fields() -> Result<()> {
    let vorbis = Location::Vorbis;
    let number = chosen(Field::TrackNumber, vorbis, &["TRACKNUMBER", "TRACK"]);
    let total = chosen(Field::TrackTotal, vorbis, &["TRACKTOTAL", "MYTOTAL"]);
    for (custom, seed, field, value, expected) in [
        (
            &number,
            &[("TRACKNUMBER", "3/12"), ("TRACK", "9")][..],
            Field::TrackTotal,
            "15",
            &[("TRACKNUMBER", "3"), ("TRACK", "9"), ("TRACKTOTAL", "15")][..],
        ),
        (
            &total,
            &[
                ("TRACKNUMBER", "3/12"),
                ("TRACKTOTAL", "12"),
                ("MYTOTAL", "99"),
            ],
            Field::TrackNumber,
            "4",
            &[
                ("TRACKNUMBER", "4"),
                ("TRACKTOTAL", "12"),
                ("MYTOTAL", "99"),
            ],
        ),
    ] {
        let (_dir, path) = fixture("flac")?;
        seed_comments(&path, seed)?;
        let change = {
            let data = crate::tags::read(&path, custom)?;
            assert!(!tags::conflict(data.tag, &data.items, field, custom));
            Change::new(
                &data,
                Fields::from([(field, texts(&[value]))]),
                crate::tags::Writing::default(),
            )
        };
        let data = change.save(&path)?;
        for (key, value) in expected {
            assert_eq!(data.items.get(key), [*value], "{key}");
        }

        // The save also covers what the fields of the other half held.
        seed_comments(&path, seed)?;
        let data = crate::tags::read(&path, custom)?;
        let change = Change::new(
            &data,
            Fields::from([(field, texts(&[value]))]),
            crate::tags::Writing::default(),
        );
        seed_comments(&path, &[(seed[seed.len() - 1].0, "7")])?;
        assert!(matches!(change.save(&path), Err(Error::TagsChanged)));
    }
    Ok(())
}

/// Only the genre frame can have a number for a genre, whatever field it belongs to.
#[test]
fn a_number_is_a_genre_only_in_the_genre_frame() -> Result<()> {
    use super::{frame, seed_frames};

    let custom = chosen(Field::Genre, Location::Id3, &["TCON", "TXXX:Style"]);
    let (_dir, path) = fixture("mp3")?;
    let style = frame(*b"TXXX", 0, b"\0Style\x0017");
    seed_frames(&path, 4, &[frame(*b"TCON", 0, b"\x0017"), style])?;
    let data = crate::tags::read(&path, &custom)?;
    assert_eq!(data.fields[&Field::Genre], ["Rock"]);
    assert!(tags::conflict(data.tag, &data.items, Field::Genre, &custom));
    let stored = tags::stored(data.tag, &data.items, Field::Genre, &custom);
    assert_eq!(stored[1].values, ["17"]);
    // The editor shows the genre, so an edit asks about the other frame.
    let edits = Fields::from([(Field::Genre, texts(&["Jazz"]))]);
    let change = Change::new(&data, edits, crate::tags::Writing::default());
    let differs = change.differs().map(|loss| {
        assert_eq!((loss.tag, loss.field), (None, Field::Genre));
        (loss.key.key.as_str(), loss.key.old.concat())
    });
    let expected = [("TCON", "Rock"), ("TXXX:Style", "17")];
    assert_eq!(
        differs.collect::<Vec<_>>(),
        expected.map(|(key, old)| (key, old.to_owned()))
    );
    let reason = |field, custom: &Custom| data.tag.refusal(field, "17", custom);
    assert!(reason(Field::Genre, &custom).is_some());

    let style = chosen(Field::Genre, Location::Id3, &["TXXX:Style"]);
    assert_eq!(
        crate::tags::read(&path, &style)?.fields[&Field::Genre],
        ["17"]
    );
    assert!(reason(Field::Genre, &style).is_none());
    Ok(())
}
