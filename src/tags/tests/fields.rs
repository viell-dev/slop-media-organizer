//! Custom tags and the keys of fields, in every format.

use std::{fs, path::Path};

use lofty::{
    ape::ApeItem,
    config::WriteOptions,
    mp4::{Atom, AtomData, AtomIdent, DataType},
    tag::{ItemValue, TagExt},
};

use super::{
    Native, Result, append_chunk, assert_extra, change, fixture, items, native, payload, read,
    seed, vorbis,
};
use crate::tags::{
    self, Custom, CustomId, CustomTag, Error, Field, Fields, Location, Metadata, NativeKey, Use,
    plan, values::owned,
};

pub(super) const FORMATS: [&str; 19] = [
    "mp3", "aac", "flac", "oga", "ogg", "opus", "spx", "wv", "mpc", "tak", "wav", "aiff", "dsf",
    "dff", "m4a", "mka", "webm", "tta", "wma",
];

#[test]
fn comment_edits_keep_other_languages_and_descriptions() -> Result<()> {
    use super::{contains, edit, frame, same_version, seed_frames};
    use crate::tags::{Kept, Preview, SaveChange};

    for version in [3, 4] {
        let (_dir, path) = fixture("mp3")?;
        let later = frame(*b"COMM", 0, b"\0deuReview\0Zwei");
        let frames = [
            frame(*b"COMM", 0, b"\0eng\0First"),
            frame(*b"COMM", 0, b"\0fra\0First"),
            frame(*b"COMM", 0, b"\0sweReview\0One"),
            later.clone(),
            frame(*b"COMM", 0, b"\0engOther\0Keep"),
        ];
        seed_frames(&path, version, &frames)?;
        let mut custom = same_version();
        let mut tag = CustomTag::named(CustomId(1), "Review");
        let review = Field::Custom(tag.id);
        let key = NativeKey::new(Location::Id3, "COMM:Review");
        tag.keys = vec![key.clone()];
        custom.insert(tag);
        let data = tags::read(&path, &custom)?;
        assert_eq!(data.fields[&review], ["One"]);
        let data = change(&data, &edit(Field::Title, "Test"))?.save(&path)?;
        let edits = Fields::from([
            (Field::Comment, vec!["Second".into()]),
            (review, vec!["Changed".into()]),
        ]);
        let planned = plan(&data, &edits, None)?;
        let info = Preview::new(&data, &edits, None, Some(&planned));
        assert!(info.other.iter().any(|entry| matches!(entry,
            SaveChange::Field { key, after, .. }
                if key == "COMM:Review" && after == &["Changed", "Zwei"]
        )));
        let data = tags::save::Change::new(&data, planned).save(&path)?;
        let bytes = fs::read(&path)?;
        assert!(contains(&bytes, b"\0eng\0Second"));
        assert!(contains(&bytes, b"\0sweReview\0Changed"));
        assert!(contains(&bytes, &later));
        let comments = items(&data, Location::Id3);
        assert_eq!(comments.get("COMM"), ["Second", "First"]);
        assert_eq!(comments.get("COMM:Review"), ["Changed", "Zwei"]);
        assert_eq!(comments.get("COMM:Other"), ["Keep"]);

        let mut kept = Kept::default();
        let clear = Fields::from([(review, Vec::new())]);
        assert!(plan(&data, &clear, None).is_err());
        let planned = plan(&data, &clear, Some(&kept))?;
        kept.apply(planned.library.clone());
        let data = tags::save::Change::new(&data, planned).save(&path)?;
        assert_eq!(items(&data, Location::Id3).get("COMM:Review"), ["Zwei"]);
        assert!(!plan(&data, &Fields::new(), Some(&kept))?.writes());

        seed_frames(&path, version, &frames)?;
        custom.choose(review, Some(vec![key.with(Use::Remove)]));
        let data = tags::read(&path, &custom)?;
        let data = change(&data, &Fields::new())?.save(&path)?;
        let comments = items(&data, Location::Id3);
        assert!(!comments.contains("COMM:Review"));
        assert_eq!(comments.get("COMM:Other"), ["Keep"]);
        assert_eq!(comments.get("COMM"), ["First", "First"]);
    }
    Ok(())
}

#[test]
fn a_custom_series_keeps_its_fields_even_when_unmapped_fields_go() -> Result<()> {
    let id = CustomId(1);
    let mut custom = super::settings(|rules| rules.remove_unmapped = true);
    custom.insert(CustomTag::named(id, "Series"));
    for ext in ["mp3", "flac", "wv", "m4a", "mka", "wma"] {
        let (_dir, path) = fixture(ext)?;
        let data = tags::read(&path, &custom)?;
        let series = Field::Custom(id);
        let edits = super::edit(series, "Blue hills");
        let after = change(&data, &edits)?.save(&path)?;
        let after = change(&after, &super::edit(Field::Title, "Test"))?.save(&path)?;
        assert_eq!(after.fields[&series], ["Blue hills"], "{ext}");
        assert!(!after.fields.contains_key(&Field::ReleaseSeries), "{ext}");
        let defaults = read(&path)?;
        assert_eq!(
            defaults.fields[&Field::ReleaseSeries],
            ["Blue hills"],
            "{ext}"
        );
    }
    Ok(())
}

fn rating() -> Custom {
    let mut tag = CustomTag::named(CustomId(4), "My Rating");
    tag.keys.push(NativeKey::new(Location::Riff, "IRTG"));
    let mut custom = super::same_version();
    custom.insert(tag);
    custom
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
        let at = match ext {
            "mp3" | "aac" | "tta" | "aiff" | "dsf" | "dff" => Location::Id3,
            "wma" => Location::Asf,
            "wav" => Location::Riff,
            "wv" | "mpc" | "tak" => Location::Ape,
            "m4a" => Location::Mp4,
            "mka" | "webm" => Location::MatroskaAudio,
            _ => Location::Vorbis,
        };
        let key = &custom
            .keys(RATING)
            .find(|key| key.location == at)
            .unwrap()
            .name;
        assert!(before.in_file().has_place(RATING), "{ext}");
        assert!(!before.fields.contains_key(&RATING));

        edit(&["Five"])?;
        let after = crate::tags::read(&path, &custom)?;
        assert_eq!(after.fields[&RATING], ["Five"], "{ext}");
        assert_eq!(items(&after, at).get(key), ["Five"], "{ext} {key}");
        assert_eq!(after.fields[&Field::Artist], ["Original"]);
        assert_extra(&path)?;
        assert_eq!(payload(ext, &fs::read(&path)?), audio, "{ext} audio");
        // Without the definition the value is still an item, under no field.
        let plain = read(&path)?;
        assert_eq!(items(&plain, at).get(key), ["Five"]);
        assert!(plain.fields.keys().all(|field| Field::ALL.contains(field)));

        edit(&["Four"])?;
        assert_eq!(crate::tags::read(&path, &custom)?.fields[&RATING], ["Four"]);
        edit(&[])?;
        let cleared = crate::tags::read(&path, &custom)?;
        assert!(!cleared.fields.contains_key(&RATING) && !items(&cleared, at).contains(key));
        assert_extra(&path)?;
    }
    Ok(())
}

#[test]
fn errors_call_a_field_as_its_column_does() {
    let custom = rating();
    let standard = Error::invalid(Field::CatalogNumber, "No field");
    assert_eq!(standard.to_string(), "Catalog number: No field");
    assert_eq!(standard.describe(&custom), standard.to_string());
    let refused = Error::invalid(RATING, "No field");
    assert_eq!(refused.describe(&custom), "My Rating: No field");
    // A removed tag's edit still has a message.
    assert_eq!(refused.describe(&Custom::default()), "Custom tag: No field");
}

#[test]
fn a_custom_tag_reads_what_other_programs_wrote() -> Result<()> {
    let custom = rating();
    // Vorbis field names and APE keys differ from the definition only in case.
    let (_dir, flac) = fixture("flac")?;
    let Native::Vorbis(mut comments) = native(&flac, true, Location::Vorbis)? else {
        unreachable!()
    };
    comments.push("my rating".into(), "One".into());
    comments.push("My Rating".into(), "Two".into());
    comments.save_to_path(&flac, WriteOptions::new())?;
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
    assert_eq!(vorbis(&data).get("MY RATING"), ["Three"]);

    let (_dir, wv) = fixture("wv")?;
    let mut ape = lofty::ape::ApeTag::default();
    ape.insert(ApeItem::new(
        "MY RATING".into(),
        lofty::tag::ItemValue::Text("Six".into()),
    )?);
    ape.save_to_path(&wv, WriteOptions::new())?;
    assert_eq!(crate::tags::read(&wv, &custom)?.fields[&RATING], ["Six"]);

    // A definition without a key for the format leaves its files alone.
    let mut partial = custom.get(CustomId(4)).unwrap().clone();
    partial.keys.retain(|key| key.location != Location::Vorbis);
    let partial: Custom = [partial].into_iter().collect();
    let data = crate::tags::read(&flac, &partial)?;
    assert!(!data.in_file().has_place(RATING) && !data.fields.contains_key(&RATING));
    let before = fs::read(&flac)?;
    let refused = crate::tags::write(&flac, &Fields::from([(RATING, vec!["x".into()])]), &partial);
    assert!(matches!(
        refused,
        Err(Error::InvalidValue { field: RATING, .. })
    ));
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
    assert!(data.in_file().has_place(RATING));
    data.set_custom(&Custom::default());
    assert!(!data.fields.contains_key(&RATING) && !data.in_file().has_place(RATING));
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
            assert_eq!(items(&data, Location::Id3).get("TXXX:Other"), ["stays"]);
        }
        crate::tags::write(&path, &Fields::from([(RATING, vec![])]), &custom)?;
        let data = crate::tags::read(&path, &custom)?;
        assert!(!items(&data, Location::Id3).contains("TXXX:My Rating"));
        assert_eq!(items(&data, Location::Id3).get("TXXX:Other"), ["stays"]);
    }
    Ok(())
}

/// Save one field as the editor does, from the values it read.
pub(super) fn save(
    path: &Path,
    field: Field,
    values: &[&str],
) -> std::result::Result<Metadata, Error> {
    save_with(path, field, values, &rating())
}

/// A text edit cannot replace or clear data. Clearing absent text changes nothing.
fn assert_refused(path: &Path, field: Field) -> Result<()> {
    let before = fs::read(path)?;
    let data = tags::read(path, &rating())?;
    for values in [&["new"][..], &[]] {
        let clear_empty = values.is_empty() && !data.fields.contains_key(&field);
        if clear_empty {
            // With no visible text, clearing it is a no-op.
            assert!(plan(&data, &Fields::from([(field, Vec::new())]), None)?.is_empty());
            continue;
        }
        let refused = save(path, field, values);
        assert!(
            matches!(refused, Err(Error::InvalidValue { field: f, .. }) if f == field),
            "{field:?} {values:?} {:?}",
            refused.err()
        );
        assert_eq!(fs::read(path)?, before, "a refused edit writes nothing");
    }
    Ok(())
}

#[test]
fn text_does_not_replace_ape_data() -> Result<()> {
    let (_dir, path) = fixture("wv")?;
    let mut ape = lofty::ape::ApeTag::default();
    ape.insert(ApeItem::new(
        "My Rating".into(),
        ItemValue::Binary(b"SECRET".to_vec()),
    )?);
    ape.save_to_path(&path, WriteOptions::new())?;
    assert!(
        !crate::tags::read(&path, &rating())?
            .fields
            .contains_key(&RATING),
        "the field shows no text"
    );
    assert_refused(&path, RATING)?;
    // Other fields of the file stay editable, and the item stays as stored.
    save(&path, Field::Title, &["Changed"])?;
    let Native::Ape(items) = native(&path, true, Location::Ape)? else {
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
    ] {
        check_atom(field, key, data, shown)?;
    }
    Ok(())
}

/// Other programs can expect a number where an atom has one.
#[test]
fn mp4_freeform_numbers_keep_their_type() -> Result<()> {
    let text = |text: &str| AtomData::UTF8(text.into());
    let mixed = vec![text("shown"), AtomData::UnsignedInteger(42)];
    for (data, shown, value, expected) in [
        (
            vec![AtomData::SignedInteger(42)],
            &["42"][..],
            "-43",
            AtomData::SignedInteger(-43),
        ),
        (
            vec![AtomData::UnsignedInteger(42)],
            &["42"],
            "43",
            AtomData::UnsignedInteger(43),
        ),
        (
            vec![AtomData::UnsignedInteger(42)],
            &["42"],
            "043",
            text("043"),
        ),
        (
            vec![AtomData::UnsignedInteger(42)],
            &["42"],
            "good",
            text("good"),
        ),
        (mixed, &["shown", "42"], "43", text("43")),
    ] {
        let (_dir, path) = fixture("m4a")?;
        let mut atoms = lofty::mp4::Ilst::default();
        atoms.insert(Atom::from_collection(atom("My Rating"), data).unwrap());
        atoms.save_to_path(&path, WriteOptions::new())?;
        assert_eq!(tags::read(&path, &rating())?.fields[&RATING], shown);
        assert_eq!(save(&path, RATING, &[value])?.fields[&RATING], [value]);
        let Native::Mp4(atoms) = native(&path, true, Location::Mp4)? else {
            unreachable!()
        };
        let stored = atoms.get(&atom("My Rating")).unwrap();
        assert_eq!(stored.data().collect::<Vec<_>>(), [&expected]);
    }
    Ok(())
}

fn check_atom(field: Field, key: &str, data: Vec<AtomData>, shown: &[&str]) -> Result<()> {
    let (_dir, path) = fixture("m4a")?;
    let mut atoms = lofty::mp4::Ilst::default();
    let stored = Atom::from_collection(atom(key), data).unwrap();
    atoms.insert(stored.clone());
    atoms.save_to_path(&path, WriteOptions::new())?;
    let before = crate::tags::read(&path, &rating())?;
    assert_eq!(
        before.fields.get(&field).map_or(&[][..], Vec::as_slice),
        shown,
        "{field:?}"
    );
    assert_refused(&path, field)?;
    save(&path, Field::Title, &["Changed"])?;
    let Native::Mp4(atoms) = native(&path, true, Location::Mp4)? else {
        unreachable!()
    };
    assert_eq!(atoms.get(&atom(key)), Some(&stored), "{field:?}");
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
pub(super) fn seed_info(path: &Path, items: &[(&[u8; 4], &str)]) -> Result<()> {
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
    assert_eq!(items(&after, Location::Riff).get("IRTG"), ["new"]);
    assert!(
        !items(&after, Location::Riff).contains("irtg"),
        "one item replaced the other"
    );
    assert_eq!(after.fields[&Field::Title], ["Lower"]);
    let cleared = save(&path, Field::Title, &[])?;
    assert!(
        !items(&cleared, Location::Riff).contains("inam")
            && !items(&cleared, Location::Riff).contains("INAM")
    );
    assert_eq!(cleared.fields[&RATING], ["new"]);
    Ok(())
}

#[test]
fn riff_info_keys_in_several_spellings_show_together() -> Result<()> {
    let (_dir, path) = fixture("wav")?;
    seed_info(
        &path,
        &[(b"irtg", "one"), (b"IRTG", "two"), (b"INAM", "Title")],
    )?;
    let before = crate::tags::read(&path, &rating())?;
    assert_eq!(items(&before, Location::Riff).get("irtg"), ["one"]);
    assert_eq!(items(&before, Location::Riff).get("IRTG"), ["two"]);
    assert_eq!(
        before.fields[&RATING],
        ["two", "one"],
        "an edit replaces both"
    );
    let same = save(&path, RATING, &["two", "one"])?;
    assert_eq!(items(&same, Location::Riff), items(&before, Location::Riff));
    // Another field's edit keeps both.
    let after = save(&path, Field::Title, &["Kept"])?;
    assert_eq!(items(&after, Location::Riff).get("INAM"), ["Kept"]);
    assert_eq!(items(&after, Location::Riff).get("irtg"), ["one"]);
    assert_eq!(items(&after, Location::Riff).get("IRTG"), ["two"]);
    let after = save(&path, RATING, &["new"])?;
    assert_eq!(items(&after, Location::Riff).get("IRTG"), ["new"]);
    assert!(!items(&after, Location::Riff).contains("irtg"));

    // The same text in both is one value.
    let (_dir, path) = fixture("wav")?;
    seed_info(&path, &[(b"irtg", "one"), (b"IRTG", "one")])?;
    assert_eq!(tags::read(&path, &rating())?.fields[&RATING], ["one"]);
    Ok(())
}

#[test]
fn repeated_riff_info_keys_are_replaced_together() -> Result<()> {
    // Repeated items with one spelling show all their values, so an edit replaces them all.
    let (_dir, path) = fixture("wav")?;
    seed_info(&path, &[(b"IRTG", "one"), (b"IRTG", "two"), (b"IRTG", "x")])?;
    let before = crate::tags::read(&path, &rating())?;
    assert_eq!(before.fields[&RATING], ["one", "two", "x"]);
    assert_eq!(
        items(&save(&path, RATING, &["new"])?, Location::Riff).get("IRTG"),
        ["new"]
    );
    let after = save(&path, RATING, &[])?;
    assert!(
        after
            .tags
            .get(Location::Riff)
            .is_none_or(|(_, items)| !items.contains("IRTG"))
    );
    Ok(())
}

/// Give a FLAC file these comments, as another program stored them.
pub(super) fn seed_comments(path: &Path, comments: &[(&str, &str)]) -> Result<()> {
    let Native::Vorbis(mut stored) = native(path, true, Location::Vorbis)? else {
        unreachable!()
    };
    for (key, value) in comments {
        stored.push((*key).into(), (*value).into());
    }
    stored.save_to_path(path, WriteOptions::new())?;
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
        (
            Field::AlbumVersion,
            &[("MUSICBRAINZ_ALBUMCOMMENT", "deluxe edition")],
            "deluxe edition",
        ),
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
    let number = |label, catalog, values: &[&str]| -> Result<[Vec<String>; 3]> {
        let (_dir, path) = fixture("flac")?;
        seed_comments(&path, &[("LABELNO", label), ("CATALOG NUMBER", catalog)])?;
        let saved = save(&path, Field::CatalogNumber, values)?;
        Ok(["CATALOGNUMBER", "LABELNO", "CATALOG NUMBER"].map(|key| {
            saved
                .tags
                .get(Location::Vorbis)
                .map_or_else(Vec::new, |(_, items)| owned(&items.get(key)))
        }))
    };
    let new = || vec!["New".to_owned()];
    assert_eq!(number("Old", "Old", &["New"])?, [new(), new(), new()]);
    // Even another value follows an update.
    assert_eq!(number("Old", "Other", &["New"])?, [new(), new(), new()]);
    // After clearing a field nothing may show up in it.
    assert!(number("Old", "Other", &[])?.iter().all(Vec::is_empty));

    // A save fills in the main key even without an edit, but only updates aliases.
    let (_dir, path) = fixture("flac")?;
    seed_comments(&path, &[("LABELNO", "Old")])?;
    let saved = save(&path, Field::Title, &["New"])?;
    assert_eq!(vorbis(&saved).get("LABELNO"), ["Old"]);
    assert_eq!(vorbis(&saved).get("CATALOGNUMBER"), ["Old"]);
    let (_dir, path) = fixture("flac")?;
    let saved = save(&path, Field::CatalogNumber, &["New"])?;
    assert_eq!(vorbis(&saved).get("CATALOGNUMBER"), ["New"]);
    assert!(!vorbis(&saved).contains("LABELNO") && !vorbis(&saved).contains("CATALOG NUMBER"));

    // A publisher is not always the label.
    let (_dir, path) = fixture("flac")?;
    seed_comments(&path, &[("PUBLISHER", "Parent Company")])?;
    let saved = save(&path, Field::Label, &["Imprint"])?;
    assert_eq!(vorbis(&saved).get("PUBLISHER"), ["Parent Company"]);
    assert_eq!(saved.fields[&Field::Label], ["Imprint"]);
    // Nor is what tells releases apart always a version.
    let (_dir, path) = fixture("flac")?;
    seed_comments(&path, &[("MUSICBRAINZ_ALBUMCOMMENT", "US promo")])?;
    let saved = save(&path, Field::AlbumVersion, &["Deluxe Edition"])?;
    let comment = vorbis(&saved).get("MUSICBRAINZ_ALBUMCOMMENT");
    assert_eq!(comment, ["US promo"]);
    assert_eq!(saved.fields[&Field::AlbumVersion], ["Deluxe Edition"]);
    Ok(())
}

/// A tag defined before its key was also read for a standard field stays a tag of its own.
#[test]
fn a_custom_tag_keeps_its_key_from_a_standard_field() -> Result<()> {
    for (kind, location, key, field) in [
        ("flac", Location::Vorbis, "PUBLISHER", Field::Label),
        ("mp3", Location::Id3, "TXXX:ReleaseDate", Field::ReleaseDate),
        (
            "m4a",
            Location::Mp4,
            "----:com.apple.iTunes:ReleaseDate",
            Field::ReleaseDate,
        ),
    ] {
        let custom = Custom::from_iter([CustomTag {
            id: CustomId(1),
            name: "Own".into(),
            keys: vec![NativeKey::new(location, key)],
        }]);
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
        assert_eq!(
            items(&saved, Location::Id3).get("TDRC"),
            [if version == 3 { "2005" } else { "2005-06" }],
            "v2.{version}"
        );
        assert_eq!(
            items(&saved, Location::Id3).get("TXXX:RELEASEDATE"),
            ["2005-06"]
        );
        assert_eq!(
            items(&saved, Location::Id3).get("TXXX:RELEASEYEAR"),
            ["2005-06"]
        );
        let bytes = fs::read(&path)?;
        assert!(bytes.windows(other.len()).any(|part| part == &other[..]));
        assert!(bytes.ends_with(&audio));

        let cleared = save(&path, Field::ReleaseDate, &[])?;
        for key in ["TDRC", "TXXX:RELEASEDATE", "TXXX:RELEASEYEAR"] {
            assert!(
                !items(&cleared, Location::Id3).contains(key),
                "v2.{version} {key}"
            );
        }
        assert_eq!(items(&cleared, Location::Id3).get("TXXX:Other"), ["stays"]);
    }

    let (_dir, path) = fixture("wv")?;
    let mut ape = lofty::ape::ApeTag::default();
    let year = ItemValue::Text("2004".into());
    ape.insert(ApeItem::new("ReleaseYear".into(), year)?);
    ape.save_to_path(&path, WriteOptions::new())?;
    assert_eq!(read(&path)?.fields[&Field::ReleaseDate], ["2004"]);
    let saved = save(&path, Field::ReleaseDate, &["2005"])?;
    assert_eq!(items(&saved, Location::Ape).get("Year"), ["2005"]);
    assert_eq!(items(&saved, Location::Ape).get("ReleaseYear"), ["2005"]);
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
            let mut atoms = lofty::mp4::Ilst::default();
            atoms.insert(Atom::new(AtomIdent::Fourcc(id), data));
            atoms.save_to_path(&path, WriteOptions::new())?;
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
    let keys = keys
        .iter()
        .map(|&key| NativeKey::new(location, key))
        .collect();
    custom.choose(field, Some(keys));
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
    let edits = Fields::from([(field, texts(values))]);
    let planned = plan(&data, &edits, None)?;
    if !planned.writes() {
        return Ok(data);
    }
    tags::save::Change::new(&data, planned).save(path)
}

#[test]
fn chosen_keys_are_read_in_order_and_all_written_in_every_format() -> Result<()> {
    for (ext, field, location, keys) in [
        (
            "mp3",
            Field::CatalogNumber,
            Location::Id3,
            ["TXXX:CATALOGNUMBER", "TXXX:CatNo", "TRSO"],
        ),
        (
            "flac",
            Field::CatalogNumber,
            Location::Vorbis,
            ["CATALOGNUMBER", "CATNO", "CATALOG NO"],
        ),
        (
            "wv",
            Field::CatalogNumber,
            Location::Ape,
            ["CatalogNumber", "CatNo", "Catalog Number"],
        ),
        (
            "m4a",
            Field::CatalogNumber,
            Location::Mp4,
            [
                "----:com.apple.iTunes:CATALOGNUMBER",
                "----:com.apple.iTunes:CATNO",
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
        assert!(!items(&data, location).contains(keys[0]), "{ext}");
        // A save fills in every writable key even when editing another field.
        let data = save_with(&path, other, &["Changed"], &custom)?;
        for key in keys {
            assert_eq!(items(&data, location).get(key), ["CN-041"]);
        }

        let data = save_with(&path, field, &["CN-042"], &custom)?;
        for key in keys {
            assert_eq!(items(&data, location).get(key), ["CN-042"], "{ext} {key}");
        }
        assert_eq!(data.fields[&field], ["CN-042"]);
        assert_eq!(data.fields[&other], ["Changed"]);
        assert_eq!(payload(ext, &fs::read(&path)?), audio, "{ext} audio");

        let data = save_with(&path, field, &[], &custom)?;
        assert!(
            keys.iter().all(|key| !items(&data, location).contains(key)),
            "{ext}"
        );
        assert_eq!(data.fields[&other], ["Changed"]);
    }
    Ok(())
}

#[test]
fn the_whole_list_of_the_first_key_with_a_value_is_shown() -> Result<()> {
    let keys = ["CATALOGNUMBER", "CATNO", "CATALOG NO"];
    let custom = chosen(Field::CatalogNumber, Location::Vorbis, &keys);
    let (_dir, path) = fixture("flac")?;
    seed_comments(
        &path,
        &[
            ("CATALOGNUMBER", ""),
            ("CATNO", "One"),
            ("CatNo", "Two"),
            ("CATALOG NO", "Three"),
        ],
    )?;
    let data = crate::tags::read(&path, &custom)?;
    assert_eq!(data.fields[&Field::CatalogNumber], ["One", "Two"]);
    let stored = data.in_file().by_key(Field::CatalogNumber);
    let stored: Vec<_> = stored
        .iter()
        .filter(|stored| stored.key.usage != Use::Ignore && stored.key.location == Location::Vorbis)
        .map(|stored| (stored.key.name.as_str(), stored.values.len()))
        .collect();
    assert_eq!(
        stored,
        [("CATALOGNUMBER", 0), ("CATNO", 2), ("CATALOG NO", 1)]
    );
    Ok(())
}

#[test]
fn replacing_a_different_value_is_reported_for_built_in_and_chosen_keys() -> Result<()> {
    for (field, custom, first, second) in [
        (
            Field::CatalogNumber,
            chosen(
                Field::CatalogNumber,
                Location::Vorbis,
                &["CATALOGNUMBER", "CATNO", "CATALOG NO"],
            ),
            "CATNO",
            "CATALOG NO",
        ),
        (Field::Barcode, Custom::default(), "BARCODE", "UPC"),
    ] {
        for (one, two, expected) in [
            ("", "", false),
            ("One", "", false),
            ("One", "One", false),
            ("One", "Two", true),
        ] {
            let (_dir, path) = fixture("flac")?;
            seed_comments(&path, &[(first, one), (second, two)])?;
            let data = tags::read(&path, &custom)?;
            assert_eq!(
                tags::replaces(data.in_file(), field),
                expected,
                "{field:?} {one} {two}"
            );
        }
    }
    Ok(())
}

#[test]
fn clearing_a_field_removes_another_value_under_a_built_in_key() -> Result<()> {
    for (values, own, other) in [(&["New"][..], "New", "New"), (&[], "", "")] {
        let (_dir, path) = fixture("flac")?;
        seed_comments(&path, &[("BARCODE", "Own"), ("UPC", "Other")])?;
        let edits = Fields::from([(Field::Barcode, texts(values))]);
        let saved = change(&read(&path)?, &edits)?.save(&path)?;
        let stored = ["BARCODE", "UPC"].map(|key| {
            saved
                .tags
                .get(Location::Vorbis)
                .map_or_else(String::new, |(_, items)| items.get(key).concat())
        });
        assert_eq!(stored, [own, other]);
    }
    Ok(())
}

/// Each key keeps its own storage constraints. The first readable value is the one shown.
#[test]
fn chosen_keys_keep_the_form_of_their_frame() -> Result<()> {
    use super::{frame, seed_frames};

    for version in [3, 4] {
        let (_dir, path) = fixture("mp3")?;
        seed_frames(&path, version, &[frame(*b"TXXX", 0, b"\0YEAR\x001999")])?;
        let custom = chosen(Field::ReleaseDate, Location::Id3, &["TDRC", "TXXX:YEAR"]);
        let data = crate::tags::read(&path, &custom)?;
        assert_eq!(data.fields[&Field::ReleaseDate], ["1999"]);
        assert!(data.in_file().multiple(Field::ReleaseDate));
        let refused = save_with(&path, Field::ReleaseDate, &["May 1999"], &custom);
        assert!(matches!(refused, Err(Error::InvalidValue { .. })));
        let data = save_with(&path, Field::ReleaseDate, &["2004-06-05"], &custom)?;
        assert_eq!(
            items(&data, Location::Id3).get("TDRC"),
            ["2004-06-05"],
            "v2.{version}"
        );
        assert_eq!(items(&data, Location::Id3).get("TXXX:YEAR"), ["2004-06-05"]);

        // Without the date frame, every date fits.
        let text = chosen(Field::ReleaseDate, Location::Id3, &["TXXX:YEAR"]);
        let data = save_with(&path, Field::ReleaseDate, &["1999-05-17T20:15"], &text)?;
        assert_eq!(data.fields[&Field::ReleaseDate], ["1999-05-17T20:15"]);
        assert_eq!(items(&data, Location::Id3).get("TDRC"), ["2004-06-05"]);

        let custom = chosen(Field::Comment, Location::Id3, &["COMM", "TXXX:Note"]);
        let data = save_with(&path, Field::Comment, &["Live"], &custom)?;
        assert_eq!(items(&data, Location::Id3).get("COMM"), ["Live"]);
        assert_eq!(items(&data, Location::Id3).get("TXXX:Note"), ["Live"]);
        assert!(data.in_file().multiple(Field::Comment));
    }

    let (_dir, path) = fixture("m4a")?;
    let tempo = ["tmpo", "----:com.apple.iTunes:Tempo"];
    let custom = chosen(Field::Bpm, Location::Mp4, &tempo);
    let refused = save_with(&path, Field::Bpm, &["128.5"], &custom);
    assert!(matches!(refused, Err(Error::InvalidValue { .. })));
    let data = save_with(&path, Field::Bpm, &["128"], &custom)?;
    assert!(
        tempo
            .iter()
            .all(|key| items(&data, Location::Mp4).get(key) == ["128"])
    );
    let custom = chosen(Field::Bpm, Location::Mp4, &tempo[1..]);
    let data = save_with(&path, Field::Bpm, &["128.5"], &custom)?;
    assert_eq!(items(&data, Location::Mp4).get("tmpo"), ["128"]);
    assert_eq!(data.fields[&Field::Bpm], ["128.5"]);
    Ok(())
}

#[test]
fn a_chosen_vorbis_number_can_hold_its_total() -> Result<()> {
    let mut custom = chosen(
        Field::TrackNumber,
        Location::Vorbis,
        &["TRACKNUMBER", "TRACK"],
    );
    let (_dir, path) = fixture("flac")?;
    custom.add_key(
        Field::TrackTotal,
        &NativeKey::new(Location::Vorbis, "TRACK").with(tags::Use::Update),
    )?;
    seed_comments(&path, &[("TRACK", "3/12")])?;
    let data = crate::tags::read(&path, &custom)?;
    assert_eq!(data.fields[&Field::TrackNumber], ["3"]);
    assert_eq!(data.fields[&Field::TrackTotal], ["12"]);
    let data = save_with(&path, Field::TrackNumber, &["4"], &custom)?;
    assert_eq!(vorbis(&data).get("TRACK"), ["4/12"]);
    assert_eq!(vorbis(&data).get("TRACKNUMBER"), ["4"]);
    assert_eq!(vorbis(&data).get("TRACKTOTAL"), ["12"]);
    assert_eq!(data.fields[&Field::TrackTotal], ["12"]);
    Ok(())
}

/// A shared key follows the uses of both halves, including when their values disagree.
#[test]
fn shared_numbers_and_totals_follow_their_own_keys() -> Result<()> {
    use Field::{TrackNumber, TrackTotal};
    let mut custom = chosen(TrackNumber, Location::Vorbis, &["TRACKNUMBER", "TRACK"]);
    custom.choose(
        TrackTotal,
        Some(
            ["TRACKTOTAL", "TOTALTRACKS", "TRACKNUMBER", "TRACK"]
                .map(|key| NativeKey::new(Location::Vorbis, key).with(tags::Use::Update))
                .to_vec(),
        ),
    );
    for (field, values, expected) in [
        (TrackNumber, &["4"][..], ["4/12", "4/12", "12", "12"]),
        (TrackNumber, &[], ["", "", "12", "12"]),
        (TrackTotal, &["15"], ["3/15", "3/15", "15", "15"]),
        (TrackTotal, &[], ["3", "3", "", ""]),
    ] {
        let (_dir, path) = fixture("flac")?;
        let seed = [
            ("TRACKNUMBER", "3/14"),
            ("TRACK", "9/99"),
            ("TRACKTOTAL", "12"),
            ("TOTALTRACKS", "17"),
        ];
        seed_comments(&path, &seed)?;
        let saved = save_with(&path, field, values, &custom)?;
        let actual = seed.map(|(key, _)| vorbis(&saved).get(key).concat());
        assert_eq!(actual, expected, "{field:?} {values:?}");
    }
    Ok(())
}

/// The built-in fields have two for a total, which are always written together.
#[test]
fn two_totals_that_differ_are_replaced_together() -> Result<()> {
    use Field::{CatalogNumber, TrackNumber, TrackTotal};

    let (_dir, path) = fixture("flac")?;
    let custom = Custom::default();
    // The app would not write two totals that differ.
    let mut other = custom.clone();
    let total = vec![NativeKey::new(Location::Vorbis, "TOTALTRACKS")];
    other.choose(CatalogNumber, Some(total));
    let write = |field, text, custom: &Custom| {
        tags::write(&path, &Fields::from([(field, texts(&[text]))]), custom)
    };
    write(TrackTotal, "12", &custom)?;
    write(CatalogNumber, "14", &other)?;
    let data = tags::read(&path, &custom)?;
    assert_eq!(data.fields[&TrackTotal], ["12"]);
    let before = fs::read(&path)?;
    for (field, value, totals) in [
        (TrackNumber, "3", ["12", "12"]),
        (TrackTotal, "13", ["13", "13"]),
    ] {
        fs::write(&path, &before)?;
        let data = tags::read(&path, &custom)?;
        let edits = Fields::from([(field, texts(&[value]))]);
        let saved = change(&data, &edits)?.save(&path)?;
        let stored = ["TRACKTOTAL", "TOTALTRACKS"].map(|key| vorbis(&saved).get(key).concat());
        assert_eq!(stored, totals, "{field:?}");
    }
    Ok(())
}

#[test]
fn the_other_half_of_a_vorbis_number_keeps_its_fields() -> Result<()> {
    let at = Location::Vorbis;
    let number = chosen(Field::TrackNumber, at, &["TRACKNUMBER", "TRACK"]);
    let total = chosen(Field::TrackTotal, at, &["TRACKTOTAL", "MYTOTAL"]);
    for (custom, seed, field, value, expected) in [
        (
            &number,
            &[("TRACKNUMBER", "3/12"), ("TRACK", "9")][..],
            Field::TrackTotal,
            "15",
            &[
                ("TRACKNUMBER", "3/15"),
                ("TRACK", "3"),
                ("TRACKTOTAL", "15"),
            ][..],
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
                ("TRACKNUMBER", "4/12"),
                ("TRACKTOTAL", "12"),
                ("MYTOTAL", "12"),
            ],
        ),
    ] {
        let (_dir, path) = fixture("flac")?;
        seed_comments(&path, seed)?;
        let change = {
            let data = crate::tags::read(&path, custom)?;
            super::change(&data, &Fields::from([(field, texts(&[value]))]))?
        };
        let data = change.save(&path)?;
        for (key, value) in expected {
            assert_eq!(vorbis(&data).get(key), [*value], "{key}");
        }

        // The save also covers what the fields of the other half held.
        seed_comments(&path, seed)?;
        let data = crate::tags::read(&path, custom)?;
        let change = super::change(&data, &Fields::from([(field, texts(&[value]))]))?;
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
    let stored = data.in_file().by_key(Field::Genre).into_iter();
    let style: Vec<_> = stored
        .filter(|stored| stored.key.name == "TXXX:Style")
        .collect();
    assert_eq!(style[0].values, ["17"]);
    let reason = |field, custom: &Custom| {
        tags::refusal(
            &tags::read(&path, custom).unwrap(),
            field,
            &super::edit(field, "17"),
            false,
        )
    };
    assert!(reason(Field::Genre, &custom).is_some());

    let style = chosen(Field::Genre, Location::Id3, &["TXXX:Style"]);
    assert_eq!(
        crate::tags::read(&path, &style)?.fields[&Field::Genre],
        ["17"]
    );
    assert!(reason(Field::Genre, &style).is_none());
    Ok(())
}
