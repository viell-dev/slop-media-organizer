//! The fields added after the first releases, in every format.

use std::{collections::BTreeMap, fs};

use super::{
    Native, Result, assert_extra,
    fields::{FORMATS, save, seed_comments, seed_info},
    fields_of, fixture, frame, payload, read, seed, seed_frames,
};
use crate::tags::{
    Custom, Error,
    Field::{self, *},
    Fields, Items, Location, TagKind, Use, field_values, native, open, written,
};

/// The fields that the first releases did not have.
fn added() -> impl Iterator<Item = Field> {
    Field::ALL.into_iter().skip(17)
}

/// The key a tag of this kind stores a field under, if it stores the field.
fn own_key(tag: TagKind, field: Field) -> Option<&'static str> {
    match tag {
        TagKind::Aiff => (field == Copyright).then_some("(c) "),
        _ => native::own_key(field, tag.location()?),
    }
}

fn value(field: Field) -> &'static str {
    match field {
        OriginalDate => "1999",
        ReleaseDate => "2004-05-27",
        RecordingDate => "1998-11",
        Bpm => "128",
        MovementNumber => "2",
        MovementTotal => "4",
        Compilation => "1",
        Isrc => "USRC17607839",
        Website => "https://example.org/band",
        _ if field.is_split() => "␟Dvořák␟ & ␟Co␟",
        _ => "Dvořák & Co",
    }
}

/// The rows of a Markdown table by the name in their first column, with the other cells.
fn rows(text: &str) -> BTreeMap<&str, Vec<&str>> {
    let lines = text.lines().skip_while(|line| !line.starts_with('|'));
    let rows = lines.take_while(|line| line.starts_with('|')).skip(2);
    let rows = rows.map(|row| {
        let mut cells = row.trim_matches('|').split('|').map(str::trim);
        (cells.next().unwrap(), cells.collect())
    });
    rows.collect()
}

/// Keys as the documentation has them.
fn documented<'a>(location: Location, keys: impl Iterator<Item = &'a str>) -> String {
    let keys = keys.map(|key| match key.strip_prefix("----:com.apple.iTunes:") {
        Some(name) => format!("`{name}`"),
        None if location == Location::Mp4 => format!("`{key}` atom"),
        None => format!("`{key}`"),
    });
    keys.collect::<Vec<_>>().join(", ")
}

#[test]
fn the_documentation_has_the_keys_of_every_field() {
    let text = include_str!("../../../docs/tag-fields.md");
    let (own, other) = text.split_once("## Fields of other programs").unwrap();
    let (mut own, mut other) = (rows(own), rows(other));
    for field in Field::ALL {
        let keys = |own| {
            Location::ALL.map(|location| {
                let keys = native::built_in(field, location).map(|(key, _)| key);
                let is_own = |key: &&str| native::own_key(field, location) == Some(*key);
                documented(location, keys.filter(|key| is_own(key) == own))
            })
        };
        assert_eq!(own.remove(field.title()).unwrap(), keys(true), "{field:?}");
        let other = other.remove(field.title()).unwrap_or(vec![""; 5]);
        assert_eq!(other, keys(false), "{field:?}");
    }
    assert!(own.is_empty() && other.is_empty(), "{own:?} {other:?}");
}

#[test]
fn added_fields_round_trip_under_their_native_keys() -> Result<()> {
    let mut stored = Vec::new();
    for ext in FORMATS {
        let (_dir, path) = fixture(ext)?;
        seed(&path)?;
        let before = read(&path)?;
        let audio = payload(ext, &fs::read(&path)?).to_vec();
        let mut edits = Fields::new();
        for field in added() {
            assert!(!field.shown_by_default(), "{field:?} starts hidden");
            let key = own_key(before.tag, field);
            assert_eq!(before.supports(field), key.is_some(), "{ext} {field:?}");
            let edit = Fields::from([(field, vec![value(field).to_owned()])]);
            if key.is_some() {
                edits.extend(edit);
            } else {
                let refused = super::write(&path, &edit);
                assert!(
                    matches!(refused, Err(Error::UnsupportedField(f)) if f == field),
                    "{ext} {field:?}"
                );
            }
        }
        stored.push((ext, edits.len()));
        super::write(&path, &edits)?;
        let after = read(&path)?;
        for field in added() {
            let Some(key) = own_key(before.tag, field) else {
                assert!(!after.fields.contains_key(&field));
                continue;
            };
            assert_eq!(after.fields[&field], [value(field)], "{ext} {field:?}");
            let item = if key == "MVIN" { "2/4" } else { value(field) };
            assert_eq!(after.items.get(key), [item], "{ext} {field:?} {key}");
        }
        assert_eq!(after.fields[&Artist], ["Original"]);
        if ext != "aiff" {
            // The seeded extra of AIFF is its copyright chunk, which the edit replaced.
            assert_extra(&open(&path, false)?.tag);
        }
        assert_eq!(payload(ext, &fs::read(&path)?), audio, "{ext} audio");

        // Clearing removes the items.
        let clear: Fields = edits.keys().map(|&field| (field, Vec::new())).collect();
        super::write(&path, &clear)?;
        let cleared = read(&path)?;
        for field in added() {
            assert!(!cleared.fields.contains_key(&field), "{ext} {field:?}");
            if let Some(key) = own_key(before.tag, field) {
                assert!(!cleared.items.contains(key), "{ext} {key}");
            }
        }
    }
    let counts = [58, 58, 58, 58, 58, 9, 1, 58];
    assert!(stored.into_iter().eq(FORMATS.into_iter().zip(counts)));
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
    // MP4 stores the tempo and the numbers of movements as whole numbers. The other formats
    // store text.
    for field in [Bpm, MovementNumber, MovementTotal] {
        for text in ["120.5", "II", "0", "40000", "-3"] {
            assert!(invalid("m4a", field, text)?, "{text}");
            assert!(!invalid("flac", field, text)?, "{text}");
        }
        assert!(!invalid("m4a", field, "174")?);
    }
    // ID3 gives the original release date the timestamp form of the date.
    for text in ["1999", "1999-05", "1999-05-17"] {
        assert!(!invalid("mp3", OriginalDate, text)?, "{text}");
    }
    assert!(!invalid("mp3", ReleaseDate, "1999-05")?);
    // A date is one in every format, also where the file could hold any text.
    for (ext, field) in [
        ("mp3", OriginalDate),
        ("mp3", ReleaseDate),
        ("flac", OriginalDate),
        ("wav", Date),
    ] {
        assert!(invalid(ext, field, "May 1999")?, "{ext} {field:?}");
    }
    assert!(!invalid("flac", Date, "1999-05-17T20:15")?);
    // So is what marks a compilation, which MP4 stores as a flag.
    for ext in ["mp3", "flac", "m4a"] {
        assert!(invalid(ext, Compilation, "yes")?, "{ext}");
        assert!(!invalid(ext, Compilation, "0")?, "{ext}");
    }
    // An ID3 frame for an address has no encoding.
    assert!(invalid("mp3", Website, "https://example.org/dvořák")?);
    assert!(!invalid("flac", Website, "https://example.org/dvořák")?);
    Ok(())
}

#[test]
fn every_key_of_other_programs_is_read_and_follows_an_edit() {
    let custom = Custom::default();
    let mut others = 0;
    for kind in [
        TagKind::Id3v24,
        TagKind::Vorbis,
        TagKind::Ape,
        TagKind::Mp4,
        TagKind::Riff,
    ] {
        let location = kind.location().unwrap();
        let mut owners: Vec<(&str, Field)> = Vec::new();
        for field in Field::ALL {
            let own = native::own_key(field, location);
            for (key, usage) in custom.keys(field, location) {
                // Only a number and its total share a key.
                let owner = owners
                    .iter()
                    .find(|(taken, _)| native::same_key(location, taken, key));
                let pair = native::pair(Some(location), field);
                let shared = pair.is_some_and(|(number, _)| owner == Some(&(key, number)));
                assert!(owner.is_none() || shared, "{key}: {field:?} {owner:?}");
                owners.push((key, field));

                if Some(key) == own {
                    continue;
                }
                others += 1;
                let old = [value(field).to_owned()];
                let items: Items = [(key, old[0].as_str())].into_iter().collect();
                assert_eq!(field_values(kind, &items, field, &custom), old, "{key}");
                let new = ["9".to_owned()];
                let mut keys: Vec<_> = own.into_iter().collect();
                keys.extend((usage != Use::Read).then_some(key));
                assert_eq!(written(kind, &items, field, &new, &custom), keys);
            }
        }
    }
    assert!(others > 80);
}

/// The frame with a list of credits, in Latin-1.
fn credits(id: [u8; 4], credits: &[&str]) -> Vec<u8> {
    let body: Vec<_> = credits.iter().map(|text| format!("{text}\0")).collect();
    frame(id, 0, format!("\0{}", body.concat()).as_bytes())
}

#[test]
fn id3_credits_share_a_list_with_other_roles() -> Result<()> {
    for (version, id) in [(3, *b"IPLS"), (4, *b"TIPL")] {
        let (_dir, path) = fixture("mp3")?;
        let other = frame(*b"TXXX", 0, b"\0Other\0stays");
        let list = credits(
            id,
            &[
                "Producer", "Ada", "guitar", "Nora", "producer", "Tom", "mix", "Kim",
            ],
        );
        seed_frames(&path, version, &[list.clone(), other.clone()])?;
        let before = read(&path)?;
        assert_eq!(before.fields[&Producer], ["Ada", "Tom"], "v2.{version}");
        assert_eq!(before.fields[&Mixer], ["Kim"]);
        assert_eq!(before.items.get("TIPL:guitar"), ["Nora"]);

        // Another edit leaves the list as it was.
        save(&path, Title, &["New"])?;
        assert!(super::contains(&fs::read(&path)?, &list));
        let after = save(&path, Producer, &["Dvořák"])?;
        assert_eq!(after.fields[&Producer], ["Dvořák"]);
        assert_eq!(after.fields[&Mixer], ["Kim"]);
        assert_eq!(after.items.get("TIPL:guitar"), ["Nora"]);
        let after = save(&path, Engineer, &["Ida"])?;
        assert_eq!(after.fields[&Producer], ["Dvořák"]);
        assert_eq!(after.fields[&Engineer], ["Ida"]);
        let bytes = fs::read(&path)?;
        assert_eq!(bytes[3], version);
        assert!(super::contains(&bytes, &id) && super::contains(&bytes, &other));
        assert!(!super::contains(
            &bytes,
            if version == 3 { b"TIPL" } else { b"IPLS" }
        ));

        // The list goes with its last entry.
        for field in [Producer, Engineer, Mixer] {
            save(&path, field, &[])?;
        }
        assert!(super::contains(&fs::read(&path)?, b"guitar\0Nora\0"));
        super::write(&path, &Fields::from([(Arranger, vec!["Eve".into()])]))?;
        assert_eq!(read(&path)?.items.get("TIPL:guitar"), ["Nora"]);
    }

    // Several people with one role have an entry each where a field can have several values.
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 4, &[])?;
    save(&path, DjMixer, &["Ada", "Dvořák"])?;
    assert_eq!(read(&path)?.fields[&DjMixer], ["Ada", "Dvořák"]);
    let list = "\x03DJ-mix\0Ada\0DJ-mix\0Dvořák\0";
    assert!(super::contains(&fs::read(&path)?, list.as_bytes()));
    save(&path, DjMixer, &[])?;
    assert!(!super::contains(&fs::read(&path)?, b"TIPL"));
    Ok(())
}

#[test]
fn credits_keep_their_names_whatever_their_encoding() -> Result<()> {
    let wide = |text: &str, marked: bool| -> Vec<u8> {
        let mark = marked.then_some(0xfeff);
        let units = mark.into_iter().chain(text.encode_utf16()).chain([0]);
        units.flat_map(u16::to_be_bytes).collect()
    };
    for marked in [true, false] {
        let texts = ["guitar", "Dvořák", "mix", "Eliška"]
            .into_iter()
            .enumerate();
        let texts = texts.flat_map(|(n, text)| wide(text, marked || n == 0));
        let body: Vec<_> = std::iter::once(1).chain(texts).collect();
        let (_dir, path) = fixture("mp3")?;
        seed_frames(&path, 3, &[frame(*b"IPLS", 0, &body)])?;
        assert_eq!(read(&path)?.fields[&Mixer], ["Eliška"], "{marked}");
        let after = save(&path, Arranger, &["Ada"])?;
        assert_eq!(after.fields[&Mixer], ["Eliška"], "{marked}");
        assert_eq!(after.fields[&Arranger], ["Ada"]);
        assert_eq!(after.items.get("TIPL:guitar"), ["Dvořák"]);
    }
    Ok(())
}

#[test]
fn read_only_credits_refuse_an_edit_of_their_roles() -> Result<()> {
    for (version, flags) in [(3, 0x2000), (4, 0x1000)] {
        let (_dir, path) = fixture("mp3")?;
        let id = if version == 3 { *b"IPLS" } else { *b"TIPL" };
        seed_frames(&path, version, &[frame(id, flags, b"\0mix\0Kim\0")])?;
        let before = fs::read(&path)?;
        for field in [Mixer, Producer] {
            assert!(save(&path, field, &["Ada"]).is_err(), "{field:?}");
        }
        assert_eq!(fs::read(&path)?, before);
        save(&path, Title, &["New"])?;
    }
    Ok(())
}

#[test]
fn credits_of_an_old_id3_tag_move_to_the_new_list() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let list = b"\0mix\0Kim\0guitar\0Nora\0";
    let size = u8::try_from(list.len())?;
    let body = [&b"IPL\0\0"[..], &[size], list].concat();
    super::seed_tag(&path, &super::tag(2, 0, &body))?;
    let before = read(&path)?;
    assert_eq!(before.tag, TagKind::Id3v22);
    assert_eq!(before.fields[&Mixer], ["Kim"]);
    let after = save(&path, Producer, &["Dvořák"])?;
    assert_eq!(after.tag, TagKind::Id3v24);
    assert_eq!(after.fields[&Producer], ["Dvořák"]);
    assert_eq!(after.fields[&Mixer], ["Kim"]);
    assert_eq!(after.items.get("TIPL:guitar"), ["Nora"]);
    Ok(())
}

#[test]
fn only_id3_keeps_the_number_of_a_movement_with_the_total() -> Result<()> {
    let mut tag = Native::empty(TagKind::Id3v24);
    let custom = Custom::default();
    let edit = |field, value: &str| Fields::from([(field, vec![value.to_owned()])]);
    tag.apply(&edit(MovementNumber, "2"), &custom)?;
    tag.apply(&edit(MovementTotal, "4"), &custom)?;
    assert_eq!(tag.items().get("MVIN"), ["2/4"]);
    assert_eq!(fields_of(&tag)[&MovementNumber], ["2"]);
    tag.apply(&Fields::from([(MovementTotal, vec![])]), &custom)?;
    assert_eq!(tag.items().get("MVIN"), ["2"]);
    for location in [Location::Vorbis, Location::Ape, Location::Mp4] {
        assert!(native::combined(MovementNumber, location).is_none());
    }
    assert!(native::combined(MovementTotal, Location::Id3).is_some());

    // A slash is part of the number where the total has a field of its own.
    let (_dir, path) = fixture("flac")?;
    seed_comments(&path, &[("MOVEMENT", "2/4"), ("MOVEMENTTOTAL", "4")])?;
    let after = save(&path, MovementTotal, &["5"])?;
    assert_eq!(after.fields[&MovementNumber], ["2/4"]);
    assert_eq!(after.fields[&MovementTotal], ["5"]);
    Ok(())
}

#[test]
fn a_key_that_a_field_only_updates_is_not_added() -> Result<()> {
    let (_dir, path) = fixture("wav")?;
    seed_info(&path, &[(b"IAAR", "Band"), (b"IPRT", "3")])?;
    let before = read(&path)?;
    assert_eq!(before.fields[&AlbumArtist], ["Band"]);
    assert_eq!(before.fields[&TrackNumber], ["3"]);
    assert!(before.supports(AlbumArtist));
    let after = save(&path, AlbumArtist, &["New"])?;
    assert_eq!(after.items.get("IAAR"), ["New"]);
    let after = save(&path, TrackNumber, &["4"])?;
    assert_eq!(after.items.get("ITRK"), ["4"]);
    assert_eq!(after.items.get("IPRT"), ["4"]);
    let after = save(&path, AlbumArtist, &[])?;
    assert!(!after.items.contains("IAAR"));
    assert!(!after.supports(AlbumArtist));
    Ok(())
}
