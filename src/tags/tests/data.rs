//! Items without text, such as pictures, and the removal of every item that is in the list of no
//! tag.

use super::{id3::old, *};
use crate::tags::{self, CustomId, CustomTag, Field, Found, NativeKey, Plan};
use lofty::{
    ape::ApeTag,
    mp4::Ilst,
    ogg::OggPictureStorage,
    picture::{MimeType, Picture, PictureInformation, PictureType},
};

/// The files with metadata that holds pictures, with the key of the pictures there.
const PICTURES: [(&str, Location, &str); 11] = [
    ("mp3", Location::Id3, "APIC"),
    ("wav", Location::Id3, "APIC"),
    ("aiff", Location::Id3, "APIC"),
    ("dsf", Location::Id3, "APIC"),
    ("dff", Location::Id3, "APIC"),
    ("flac", Location::Vorbis, "METADATA_BLOCK_PICTURE"),
    ("oga", Location::Vorbis, "METADATA_BLOCK_PICTURE"),
    ("ogg", Location::Vorbis, "METADATA_BLOCK_PICTURE"),
    ("opus", Location::Vorbis, "METADATA_BLOCK_PICTURE"),
    ("spx", Location::Vorbis, "METADATA_BLOCK_PICTURE"),
    ("m4a", Location::Mp4, "covr"),
];

fn picture(kind: PictureType) -> Picture {
    Picture::unchecked(vec![0xff, 0xd8, 0xff, 0xd9])
        .pic_type(kind)
        .mime_type(MimeType::Jpeg)
        .build()
}

/// Give a file a title and two pictures, with Lofty's own writers.
fn add_pictures(path: &Path, at: Location) -> Result<()> {
    let options = WriteOptions::new();
    let kinds = [PictureType::CoverFront, PictureType::CoverBack];
    match at {
        Location::Id3 => {
            let mut tag = Id3v2Tag::new();
            tag.set_title("Old".into());
            for kind in kinds {
                tag.insert_picture(picture(kind));
            }
            if path
                .extension()
                .is_some_and(|ext| ext == "dsf" || ext == "dff")
            {
                let mut bytes = Vec::new();
                tag.dump_to(&mut bytes, options)?;
                dsd::give(path, &bytes)?;
            } else {
                tag.save_to_path(path, options)?;
            }
        }
        Location::Vorbis => {
            let Native::Vorbis(mut tag) = native(path, true, at)? else {
                unreachable!()
            };
            tag.set_title("Old".into());
            for kind in kinds {
                tag.insert_picture(picture(kind), Some(PictureInformation::default()))?;
            }
            tag.save_to_path(path, options)?;
        }
        Location::Mp4 => {
            let mut tag = Ilst::new();
            tag.set_title("Old".into());
            for kind in kinds {
                tag.insert_picture(picture(kind));
            }
            tag.save_to_path(path, options)?;
        }
        _ => unreachable!(),
    }
    Ok(())
}

#[test]
fn a_picture_name_is_for_display_only_and_survives_a_save() -> Result<()> {
    for (ext, at) in [
        ("mp3", Location::Id3),
        ("flac", Location::Vorbis),
        ("ogg", Location::Vorbis),
        ("wv", Location::Ape),
    ] {
        let (_dir, path) = fixture(ext)?;
        let mut bytes = vec![0xff, 0xd8, 0xff];
        bytes.resize(100_000, 1);
        let pic = Picture::unchecked(bytes.clone())
            .mime_type(MimeType::Jpeg)
            .pic_type(PictureType::CoverBack)
            .description("  Häfte.jpg  ".to_owned())
            .build();
        let options = WriteOptions::new();
        match at {
            Location::Id3 => {
                let mut tag = Id3v2Tag::new();
                tag.insert_picture(pic);
                tag.save_to_path(&path, options)?;
            }
            Location::Vorbis => {
                let Native::Vorbis(mut tag) = native(&path, true, at)? else {
                    unreachable!()
                };
                tag.insert_picture(pic, Some(PictureInformation::default()))?;
                tag.save_to_path(&path, options)?;
            }
            Location::Ape => {
                let mut tag = ApeTag::new();
                tag.insert(ApeItem::new(
                    "Cover Art (Back)".to_owned(),
                    ItemValue::Binary(pic.as_ape_bytes()),
                )?);
                tag.save_to_path(&path, options)?;
            }
            _ => unreachable!(),
        }
        let before = read(&path)?;
        assert_eq!(before.tags.picture_text(), "Häfte.jpg", "{ext}");
        assert!(!before.fields.contains_key(&Field::Pictures));
        assert_eq!(tags::first_picture(&path)?.unwrap().1, bytes);
        let saved = change(&before, &edit(Title, "New"))?.save(&path)?;
        assert_eq!(saved.tags.picture_text(), "Häfte.jpg", "{ext}");
        assert_eq!(tags::summary(&path)?.tags.picture_text(), "Häfte.jpg");
    }
    Ok(())
}

#[test]
fn the_front_cover_comes_before_other_pictures() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    assert_eq!(tags::picture(&path)?, None);
    assert_eq!(tags::first_picture(&path)?, None);
    assert!(read(&path)?.tags.picture_text().is_empty());
    let pictures = [
        (PictureType::CoverBack, b"\xff\xd8\xffback".to_vec()),
        (PictureType::CoverFront, b"\xff\xd8\xfffront".to_vec()),
    ];
    for count in 1..=2 {
        let mut tag = Id3v2Tag::new();
        for (kind, data) in &pictures[..count] {
            let picture = Picture::unchecked(data.clone())
                .pic_type(*kind)
                .mime_type(MimeType::Jpeg);
            tag.insert_picture(picture.build());
        }
        tag.save_to_path(&path, WriteOptions::new())?;
        assert_eq!(tags::picture(&path)?, Some(pictures[count - 1].1.clone()));
        assert_eq!(tags::first_picture(&path)?.unwrap().1, pictures[0].1);
    }
    Ok(())
}

/// The definitions with a custom tag that has one key, and the rules that `configure` sets.
fn with_key(key: NativeKey, configure: impl FnOnce(&mut Rules)) -> Custom {
    let mut tag = CustomTag::named(CustomId(1), "Cover");
    tag.keys = vec![key];
    let mut custom = settings(configure);
    custom.insert(tag);
    custom.checked(&Custom::default()).unwrap()
}

fn keys(path: &Path, at: Location) -> Result<Vec<String>> {
    let tags = open(path, true)?.tags();
    let items = tags.get(at).map(|(_, items)| items.iter());
    let keys = items.into_iter().flatten().map(|(key, _)| key.to_owned());
    Ok(keys.collect())
}

/// Save what the settings change in a file without an edit.
fn save(path: &Path, custom: &Custom) -> Result<Plan> {
    save_edits(path, custom, &Fields::new())
}

fn save_edits(path: &Path, custom: &Custom, edits: &Fields) -> Result<Plan> {
    let data = tags::read(path, custom)?;
    let plan = plan(&data, edits, None)?;
    Change::new(&data, plan.clone()).save(path)?;
    Ok(plan)
}

fn data(tag: TagKind, name: &str, values: &[&str]) -> Found {
    Found {
        tag,
        field: Field::ALL
            .into_iter()
            .find(|field| field.english_name() == name),
        name: name.into(),
        values: values.iter().map(|s| (*s).into()).collect(),
    }
}

/// Different pictures under the same key are listed separately.
#[test]
fn pictures_have_a_type_format_and_size() -> Result<()> {
    for (ext, at, key) in PICTURES {
        let (_dir, path) = fixture(ext)?;
        add_pictures(&path, at)?;
        let light = read(&path)?.tags;
        assert_eq!(light, tags::summary(&path)?.tags);
        let skipped = light.get(at).unwrap().1.get(key);
        if at == Location::Mp4 {
            assert_eq!(skipped, ["Image"; 2], "{ext}");
            assert_eq!(light.picture_text(), "Image (+1)");
        } else {
            assert_eq!(skipped, ["Cover (front)", "Cover (back)"], "{ext}");
            assert_eq!(light.picture_text(), "Cover (front) (+1)");
        }
        assert_eq!(tags::first_picture(&path)?.unwrap().1.len(), 4, "{ext}");
        let full = open(&path, true)?.tags();
        let (_, items) = full.get(at).unwrap();
        let pictures = items.get(key);
        assert_eq!(pictures.len(), 2, "{ext}");
        assert!(
            pictures
                .iter()
                .all(|item| item.ends_with("image/jpeg, 4 bytes")),
            "{pictures:?}"
        );
        // The order in the file does not matter where the kinds of the pictures are known.
        assert_eq!(tags::picture(&path)?.unwrap().len(), 4, "{ext}");
        if at != Location::Mp4 {
            assert!(pictures[0].contains("Front"));
            assert!(pictures[1].contains("Back"));
        }
    }
    Ok(())
}

#[test]
fn a_field_with_pictures_can_be_removed() -> Result<()> {
    for (ext, at, key) in PICTURES {
        let (_dir, path) = fixture(ext)?;
        add_pictures(&path, at)?;
        let mut custom = settings(|rules| rules.remove_unmapped = true);
        assert!(read(&path)?.in_file().has_item(Field::Pictures));
        let initial = read(&path)?;
        let pictures = items(&initial, at).get(key);
        let before = save_edits(&path, &custom, &edit(Title, "New"))?;
        assert!(before.lost.is_empty(), "{ext}");
        assert!(keys(&path, at)?.contains(&key.to_owned()), "{ext}");
        custom.choose(
            Field::Pictures,
            Some(vec![NativeKey::new(at, key).with(Use::Remove)]),
        );
        let custom = custom.checked(&Custom::default()).unwrap();
        let plan = save(&path, &custom)?;
        let kind = read(&path)?.tags.get(at).unwrap().0;
        assert_eq!(plan.lost, [data(kind, "Pictures", &pictures)], "{ext}");
        assert!(!keys(&path, at)?.contains(&key.to_owned()), "{ext}");
        assert_eq!(read(&path)?.fields[&Title], ["New"], "{ext}");
    }
    Ok(())
}

/// The pictures go with the rest of the metadata, which Issues has to say.
#[test]
fn metadata_that_is_removed_lists_its_pictures() -> Result<()> {
    for (ext, format, at) in [
        ("mp3", Format::Mp3, Location::Id3),
        ("flac", Format::Flac, Location::Vorbis),
    ] {
        let (_dir, path) = fixture(ext)?;
        add_pictures(&path, at)?;
        let initial = read(&path)?;
        let (kind, items) = initial.tags.get(at).unwrap();
        let pictures = items.get(if at == Location::Id3 {
            "APIC"
        } else {
            "METADATA_BLOCK_PICTURE"
        });
        let custom = settings(|rules| rules.choose(format, at, Use::Remove));
        let plan = save(&path, &custom)?;
        assert!(
            plan.lost.contains(&data(kind, "Pictures", &pictures)),
            "{ext}: {:?}",
            plan.lost
        );
        assert_eq!(keys(&path, at)?, Vec::<String>::new(), "{ext}");
    }
    Ok(())
}

/// An MP3 file with ID3v2.4 and APE tags, both with fields that no tag has.
fn crowded(path: &Path) -> Result<()> {
    seed_tag(
        path,
        &tag(
            4,
            0,
            &[
                frame(*b"TIT2", 0, b"\x03Title"),
                frame(*b"TXXX", 0, b"\x03REPLAYGAIN_TRACK_GAIN\0-6.00 dB"),
                frame(*b"COMM", 0, b"\x03engiTunNORM\0 0000"),
                frame(*b"PRIV", 0, b"owner\0data"),
                frame(*b"APIC", 0, b"\x03image/jpeg\0\x03\0\xff\xd8\xff"),
                frame(*b"TIPL", 0, b"\x03producer\0Someone\0director\0Other"),
                frame(*b"TMCL", 0, b"\x03guitar\0Player"),
            ]
            .concat(),
        ),
    )?;
    let mut ape = ApeTag::new();
    for (key, value) in [
        ("Title", ItemValue::Text("Title".into())),
        ("Extra", ItemValue::Text("Other".into())),
        ("REPLAYGAIN_TRACK_GAIN", ItemValue::Text("-6.00 dB".into())),
        (
            "Cover Art (Front)",
            ItemValue::Binary(vec![0xff, 0xd8, 0xff]),
        ),
    ] {
        ape.insert(ApeItem::new(key.into(), value)?);
    }
    Ok(ape.save_to_path(path, WriteOptions::new())?)
}

#[test]
fn a_save_removes_every_unmapped_field_of_the_metadata_that_it_writes() -> Result<()> {
    for version in [Id3Version::V4, Id3Version::V3] {
        let (_dir, path) = fixture("mp3")?;
        crowded(&path)?;
        let mut custom = settings(|rules| {
            rules.remove_unmapped = true;
            rules.id3 = version;
        });
        let spared = NativeKey::new(Location::Id3, "APIC").with(Use::Ignore);
        let mut pictures: Vec<_> = custom.keys(Field::Pictures).cloned().collect();
        pictures[0] = spared;
        custom.choose(Field::Pictures, Some(pictures));
        let custom = custom.checked(&Custom::default()).unwrap();
        let plan = save(&path, &custom)?;
        assert!(plan.lost.contains(&Found {
            field: None,
            tag: TagKind::Ape,
            name: "Extra".into(),
            values: vec!["Other".into()],
        }));
        // ID3v2.3 has no list for the musicians, whose names are in another field then.
        let musicians = (version == Id3Version::V4).then_some("TMCL");
        let expected = [
            "APIC",
            "COMM:iTunNORM",
            "PRIV:owner",
            "TIPL:producer",
            "TIT2",
        ];
        let expected = expected.into_iter().chain(musicians);
        let expected = expected.chain(["TXXX:PERFORMER", "TXXX:REPLAYGAIN_TRACK_GAIN"]);
        assert_eq!(
            keys(&path, Location::Id3)?,
            expected.collect::<Vec<_>>(),
            "{version:?}"
        );
        assert_eq!(
            keys(&path, Location::Ape)?,
            ["Cover Art (Front)", "REPLAYGAIN_TRACK_GAIN", "Title"],
            "{version:?}"
        );
        // Nothing is left that a second save would take.
        assert!(!plan_of(&path, &custom)?.writes(), "{version:?}");
    }
    Ok(())
}

fn plan_of(path: &Path, custom: &Custom) -> Result<Plan> {
    Ok(plan(&tags::read(path, custom)?, &Fields::new(), None)?)
}

#[test]
fn metadata_that_is_only_read_keeps_its_unmapped_fields() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    crowded(&path)?;
    let custom = settings(|rules| {
        rules.remove_unmapped = true;
        rules.choose(Format::Mp3, Location::Id3, Use::Read);
        rules.choose(Format::Mp3, Location::Ape, Use::Ignore);
    });
    assert!(!plan_of(&path, &custom)?.writes());
    let custom = settings(|rules| rules.choose(Format::Mp3, Location::Id3, Use::Read));
    assert!(!plan_of(&path, &custom)?.writes(), "the option is off");
    Ok(())
}

#[test]
fn unmapped_fields_go_in_other_formats() -> Result<()> {
    let extra = ("EXTRA", "Other");
    for (ext, at, unmapped) in [
        ("flac", Location::Vorbis, "EXTRA"),
        ("oga", Location::Vorbis, "EXTRA"),
        ("ogg", Location::Vorbis, "EXTRA"),
        ("m4a", Location::Mp4, "----:com.apple.iTunes:EXTRA"),
    ] {
        let (_dir, path) = fixture(ext)?;
        add_pictures(&path, at)?;
        if at == Location::Vorbis {
            let Native::Vorbis(mut tag) = native(&path, true, at)? else {
                unreachable!()
            };
            tag.push(extra.0.into(), extra.1.into());
            tag.save_to_path(&path, WriteOptions::new())?;
        } else {
            let Native::Mp4(mut tag) = native(&path, true, at)? else {
                unreachable!()
            };
            let ident = AtomIdent::Freeform {
                mean: "com.apple.iTunes".into(),
                name: extra.0.into(),
            };
            tag.insert(Atom::new(ident, AtomData::UTF8(extra.1.into())));
            tag.save_to_path(&path, WriteOptions::new())?;
        }
        assert!(keys(&path, at)?.contains(&unmapped.to_owned()), "{ext}");
        let custom = settings(|rules| rules.remove_unmapped = true);
        save(&path, &custom)?;
        let left = keys(&path, at)?;
        assert!(!left.contains(&unmapped.to_owned()), "{ext}: {left:?}");
        assert!(
            left.iter()
                .any(|key| key == "covr" || key.ends_with("PICTURE"))
        );
        assert_eq!(read(&path)?.fields[&Title], ["Old"], "{ext}");
        assert!(!plan_of(&path, &custom)?.writes(), "{ext}");
    }
    Ok(())
}

/// Give an M4A file two `covr` atoms, as some programs write them, in place of one with two
/// pictures.
pub(super) fn two_cover_atoms(path: &Path) -> Result<()> {
    let atom = |key: &[u8], data: &[u8]| {
        let size = u32::try_from(data.len() + 8).unwrap().to_be_bytes();
        [&size[..], key, data].concat()
    };
    let art = |byte| {
        atom(
            b"data",
            &[0, 0, 0, 13, 0, 0, 0, 0, 0xff, 0xd8, byte, 0xff, 0xd9],
        )
    };
    let covers = [atom(b"covr", &art(1)), atom(b"covr", &art(2))].concat();
    let mut file = fs::read(path)?;
    // The fixture ends in its tag, so the atoms around it grow by as much.
    for key in [b"moov", b"udta", b"meta", b"ilst"] {
        let at = file.windows(4).rposition(|bytes| bytes == key).unwrap() - 4;
        let size = u32::from_be_bytes(file[at..at + 4].try_into()?);
        let size = size + u32::try_from(covers.len())?;
        file[at..at + 4].copy_from_slice(&size.to_be_bytes());
    }
    file.extend(covers);
    Ok(fs::write(path, file)?)
}

#[test]
fn separate_cover_atoms_are_one_item() -> Result<()> {
    let (_dir, path) = fixture("m4a")?;
    two_cover_atoms(&path)?;
    let light = read(&path)?.tags;
    assert_eq!(
        light.get(Location::Mp4).unwrap().1.get("covr"),
        ["Image"; 2]
    );
    assert_eq!(
        open(&path, true)?
            .tags()
            .get(Location::Mp4)
            .unwrap()
            .1
            .get("covr"),
        ["Cover Art (Other), image/jpeg, 5 bytes"; 2]
    );
    write(&path, &edit(Title, "New"))?;
    assert_eq!(read(&path)?.fields[&Title], ["New"]);
    assert!(keys(&path, Location::Mp4)?.contains(&"covr".to_owned()));
    Ok(())
}

/// Frames of ID3v2.2 without text that a later version has under another ID, and one that it
/// lacks.
fn old_frames() -> Vec<u8> {
    [
        old(*b"RVA", b"\x03\x10\0\x01\0\x01\0\x02\0\x02"),
        old(*b"EQU", b"\x08\x80\x01\x01"),
        old(*b"LNK", b"TT2http://example.org\0"),
        old(*b"XYZ", b"abc"),
    ]
    .concat()
}

/// A save gives them the IDs of the later version, also in a second tag behind another one.
#[test]
fn frames_of_id3v22_get_the_ids_of_a_later_version() -> Result<()> {
    for version in [Id3Version::V4, Id3Version::V3] {
        for second in [false, true] {
            let (_dir, path) = fixture("mp3")?;
            let old_tag = tag(2, 0, &old_frames());
            let seeded = if second {
                [tag(4, 0, &frame(*b"TIT2", 0, b"\x03Old")), old_tag].concat()
            } else {
                old_tag
            };
            seed_tag(&path, &seeded)?;
            let custom = settings(|rules| rules.id3 = version);
            let plan = save_edits(&path, &custom, &edit(Title, "New"))?;
            let case = format!("{version:?}, second tag: {second}");
            assert_eq!(plan.lost, Vec::<Found>::new(), "{case}");
            let keys = keys(&path, Location::Id3)?;
            assert_eq!(keys, ["EQUA", "LINK", "RVAD", "TIT2", "XXYZ"], "{case}");
        }
    }
    Ok(())
}

/// Issues lists them by the IDs that the file has when they go.
#[test]
fn frames_of_id3v22_that_go_are_listed() -> Result<()> {
    for version in [Id3Version::V4, Id3Version::V3] {
        let (_dir, path) = fixture("mp3")?;
        seed_tag(&path, &tag(2, 0, &old_frames()))?;
        let custom = settings(|rules| {
            rules.id3 = version;
            rules.remove_unmapped = true;
        });
        let plan = save(&path, &custom)?;
        let lost = [
            ("EQU", "Binary data, 4 bytes"),
            ("LNK", "Binary data, 22 bytes"),
            ("XYZ", "abc"),
        ]
        .map(|(key, value)| data(TagKind::Id3v22, key, &[value]));
        assert_eq!(plan.lost, lost, "{version:?}");
        assert_eq!(keys(&path, Location::Id3)?, ["RVAD"]);
    }
    Ok(())
}

/// A picture in the list of a tag can go while the tag keeps its text in another field.
#[test]
fn pictures_that_go_are_listed_whatever_their_tag_keeps() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    crowded(&path)?;
    let mut custom = Custom::default();
    let cover = NativeKey::new(Location::Ape, "Cover Art (Front)").with(Use::Remove);
    custom.choose(Field::Pictures, Some(Vec::new()));
    custom.add_key(Title, &cover)?;
    let custom = custom.checked(&Custom::default()).unwrap();
    let plan = save(&path, &custom)?;
    assert_eq!(plan.lost, [data(TagKind::Ape, "Title", &["Cover (front)"])]);
    assert_eq!(
        keys(&path, Location::Ape)?,
        ["Extra", "REPLAYGAIN_TRACK_GAIN", "Title"]
    );
    assert_eq!(read(&path)?.fields[&Title], ["Title"]);
    Ok(())
}

/// ID3v2.3 has the musicians among the credits. Where they have the role of a credit that a tag
/// stores, Issues lists those that go, unless their own tag has them in another field.
#[test]
fn musicians_that_go_into_the_credits_are_listed() -> Result<()> {
    let credits = [
        frame(*b"TIPL", 0, b"\x03guitar\0Bob"),
        frame(*b"TMCL", 0, b"\x03guitar\0Jane"),
    ];
    let credit = NativeKey::new(Location::Id3, "TIPL:guitar");
    let custom = with_key(credit, |rules| rules.id3 = Id3Version::V3);
    let mut without = custom.clone();
    let performer = custom.keys(Field::Performer);
    let performer = performer.filter(|key| key.name != "TMCL").cloned();
    without.choose(Field::Performer, Some(performer.collect()));
    let jane = data(TagKind::Id3v24, "TMCL", &["Jane (guitar)"]);
    for (custom, lost) in [(custom, vec![]), (without, vec![jane])] {
        let (_dir, path) = fixture("mp3")?;
        seed_tag(&path, &tag(4, 0, &credits.concat()))?;
        let plan = save(&path, &custom)?;
        assert_eq!(plan.lost, lost);
        assert!(!plan_of(&path, &custom)?.writes());
    }
    Ok(())
}

/// A tag of ID3v2.3 with a list of musicians keeps it apart from the credits, as the reader sees it.
#[test]
fn musicians_of_an_id3v23_tag_stay_apart() -> Result<()> {
    let credits = [
        frame(*b"IPLS", 0, b"\0guitar\0Bob\0"),
        frame(*b"TMCL", 0, b"\0guitar\0Jane\0"),
    ];
    let (_dir, path) = fixture("mp3")?;
    seed_tag(&path, &tag(3, 0, &credits.concat()))?;
    let credit = NativeKey::new(Location::Id3, "TIPL:guitar");
    let custom = with_key(credit, |rules| rules.id3 = Id3Version::V3);
    let mut edits = Fields::new();
    edits.insert(Field::Custom(CustomId(1)), vec!["Ann".into()]);
    let plan = save_edits(&path, &custom, &edits)?;
    assert_eq!(plan.lost, Vec::<Found>::new());
    let tags = read(&path)?.tags;
    let (_, items) = tags.get(Location::Id3).unwrap();
    assert_eq!(items.get("TIPL:guitar"), ["Ann"]);
    assert_eq!(items.get("TMCL"), ["guitar\0Jane"]);
    Ok(())
}

/// Where a date goes, so does the year of an older frame, and Issues lists it.
#[test]
fn years_of_older_frames_that_go_are_listed() -> Result<()> {
    for (version, kind, rule) in [
        (4, TagKind::Id3v24, Id3Version::V4),
        (3, TagKind::Id3v23, Id3Version::V3),
    ] {
        for (id, key, field) in [
            (*b"TYER", "TDRC", ReleaseDate),
            (*b"TORY", "TDOR", Field::OriginalDate),
        ] {
            let (_dir, path) = fixture("mp3")?;
            let frames = [frame(*b"TIT2", 0, b"\0Title"), frame(id, 0, b"\x002004")];
            seed_tag(&path, &tag(version, 0, &frames.concat()))?;
            let mut custom = settings(|rules| rules.id3 = rule);
            let removed = NativeKey::new(Location::Id3, key).with(Use::Remove);
            custom.choose(field, Some(vec![removed]));
            let custom = custom.checked(&Custom::default()).unwrap();
            let plan = save(&path, &custom)?;
            let year = Found {
                field: Some(field),
                tag: kind,
                name: custom.display_name(field).to_owned(),
                values: vec!["2004".into()],
            };
            assert_eq!(plan.lost, [year], "{kind:?} {key}");
            assert_eq!(keys(&path, Location::Id3)?, ["TIT2"], "{kind:?} {key}");
        }
    }
    Ok(())
}

/// An `ID3v2` tag that a save does not write keeps a second tag with the IDs of `ID3v2.2`.
#[test]
fn a_second_tag_that_is_not_written_keeps_its_ids() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let first = tag(4, 0, &frame(*b"TIT2", 0, b"\x03Old"));
    seed_tag(&path, &[first, tag(2, 0, &old_frames())].concat())?;
    let mut ape = ApeTag::new();
    ape.insert(ApeItem::new("Title".into(), ItemValue::Text("Old".into()))?);
    ape.save_to_path(&path, WriteOptions::new())?;
    let before = keys(&path, Location::Id3)?;
    let custom = settings(|rules| rules.choose(Format::Mp3, Location::Ape, Use::Remove));
    save(&path, &custom)?;
    assert_eq!(keys(&path, Location::Ape)?, Vec::<String>::new());
    assert_eq!(keys(&path, Location::Id3)?, before);
    Ok(())
}

/// A frame of ID3v2.2 in a second tag is there once where the first tag has it under the later ID.
#[test]
fn old_frames_that_the_first_tag_has_as_well_are_there_once() -> Result<()> {
    let volume = b"\x03\x10\0\x01\0\x01\0\x02\0\x02";
    for version in [Id3Version::V4, Id3Version::V3] {
        let (_dir, path) = fixture("mp3")?;
        let first = [frame(*b"TIT2", 0, b"\x03Old"), frame(*b"RVAD", 0, volume)];
        let first = tag(4, 0, &first.concat());
        seed_tag(&path, &[first, tag(2, 0, &old(*b"RVA", volume))].concat())?;
        let custom = settings(|rules| rules.id3 = version);
        save_edits(&path, &custom, &edit(Title, "New"))?;
        assert_eq!(keys(&path, Location::Id3)?, ["RVAD", "TIT2"], "{version:?}");
    }
    Ok(())
}

/// `ReplayGain` is not lost where other metadata of the file keeps it, whichever of them goes.
#[test]
fn replay_gain_that_other_metadata_keeps_is_not_listed() -> Result<()> {
    for gone in [Location::Id3, Location::Ape] {
        let (_dir, path) = fixture("mp3")?;
        crowded(&path)?;
        let custom = settings(|rules| rules.choose(Format::Mp3, gone, Use::Remove));
        let plan = save(&path, &custom)?;
        let mut names = plan.lost.iter().map(|found| found.name.as_str());
        assert!(
            !names.any(|name| name.contains("REPLAYGAIN") || name.contains("ReplayGain")),
            "{gone:?}: {:?}",
            plan.lost
        );
    }
    Ok(())
}

/// ID3v2.3 has only the year of an original date. Issues lists the rest where its tag ignores the
/// field or no tag has it, as no edit replaces it then.
#[test]
fn dates_that_a_conversion_shortens_are_listed() -> Result<()> {
    let ignored = NativeKey::new(Location::Id3, "TDOR").with(Use::Ignore);
    let read = NativeKey::new(Location::Id3, "TDOR").with(Use::Read);
    for (keys, name) in [
        (vec![ignored], "Original date"),
        (Vec::new(), "TDOR"),
        (vec![read], "Original date"),
    ] {
        let (_dir, path) = fixture("mp3")?;
        let frames = [
            frame(*b"TIT2", 0, b"\x03Title"),
            frame(*b"TDOR", 0, b"\x032004-06-05"),
        ];
        seed_tag(&path, &tag(4, 0, &frames.concat()))?;
        let mut custom = settings(|rules| rules.id3 = Id3Version::V3);
        custom.choose(Field::OriginalDate, Some(keys));
        let plan = save(&path, &custom)?;
        let date = Found {
            field: (name == "Original date").then_some(Field::OriginalDate),
            tag: TagKind::Id3v24,
            name: name.into(),
            values: vec!["2004-06-05".into()],
        };
        assert_eq!(plan.lost, [date], "{name}");
    }
    Ok(())
}

/// An `ID3v2.4` tag has the whole date in `TDRC`. Some programs left the day and the month of `ID3v2.3`
/// beside it, which would be a part of the date again in that version.
#[test]
fn old_parts_of_a_date_do_not_change_it_in_another_version() -> Result<()> {
    for (date, held, is_new) in [
        ((*b"TDRC", "2011"), "2011", true),
        ((*b"TDRC", "2011-04-05"), "2011-04-05", true),
        ((*b"TDRC", "2011-06-13T12:30"), "2011-06-13T12:30", false),
        ((*b"TYER", "2011"), "2011", true),
    ] {
        for edits in [Fields::new(), edit(Title, "New"), edit(ReleaseDate, "1999")] {
            let (_dir, path) = fixture("mp3")?;
            let frames = [date, (*b"TDAT", "1306"), (*b"TIME", "1230")];
            let frames = frames.map(|(id, text)| frame(id, 0, &[b"\0", text.as_bytes()].concat()));
            seed_tag(&path, &tag(4, 0, &frames.concat()))?;
            let custom = settings(|rules| rules.id3 = Id3Version::V3);
            let before = tags::read(&path, &custom)?;
            assert_eq!(before.fields[&ReleaseDate], [held]);

            let plan = tags::plan(&before, &edits, None)?;
            let is_edited = edits.contains_key(&ReleaseDate);
            if !is_edited {
                let lost = plan.lost.iter().map(|found| {
                    let values = found.values.join("; ");
                    format!("{} {values}", found.name)
                });
                let expected: &[&str] = if is_new {
                    &["TDAT 1306", "TIME 1230"]
                } else {
                    &[]
                };
                assert_eq!(lost.collect::<Vec<_>>(), expected);
            }
            tags::save::Change::new(&before, plan).save(&path)?;
            let after = tags::read(&path, &custom)?;
            let expected = if is_edited { "1999" } else { held };
            assert_eq!(after.fields[&ReleaseDate], [expected]);
            assert!(!plan_of(&path, &custom)?.writes());
        }
    }
    Ok(())
}

/// Ogg files keep empty comments, so there is nothing left to remove once they are empty.
#[test]
fn ogg_files_without_comments_have_nothing_to_remove() -> Result<()> {
    for (ext, format) in [
        ("oga", Format::OggFlac),
        ("ogg", Format::OggVorbis),
        ("opus", Format::Opus),
        ("spx", Format::Speex),
    ] {
        let (_dir, path) = fixture(ext)?;
        save_edits(&path, &Custom::default(), &edit(Title, "Old"))?;
        let custom = settings(|rules| rules.choose(format, Location::Vorbis, Use::Remove));
        assert!(save(&path, &custom)?.writes(), "{ext}");
        assert_eq!(
            keys(&path, Location::Vorbis)?,
            Vec::<String>::new(),
            "{ext}"
        );
        assert!(!plan_of(&path, &custom)?.writes(), "{ext}");
    }
    Ok(())
}

/// Only Remove discards binary frames. No use can turn a description into a value, or replace a
/// missing frame with text from another field.
#[test]
fn binary_fields_are_not_text_destinations() -> Result<()> {
    for usage in Use::ALL {
        let (_dir, path) = fixture("mp3")?;
        seed_frames(
            &path,
            4,
            &[
                frame(*b"TIT2", 0, b"\x03Title"),
                frame(*b"PRIV", 0, b"owner\0data"),
                frame(*b"PCNT", 0, &[0, 0, 0, 8]),
                frame(*b"MCDI", 0, &[0, 2, 1, 1]),
                frame(*b"UFID", 0, b"another\0ID"),
                frame(*b"POPM", 0, b"listener\0\x80\0\0\0\x01"),
                frame(*b"SYLT", 0, b"\x03eng\x02\x01\0Line\0\0\0\0\x01"),
                frame(*b"RVA2", 0, b"another\0\x01\0\0\0"),
                frame(*b"TXXX", 0, b"\x03RATING\0Five"),
            ],
        )?;
        let mut custom = settings(|rules| rules.remove_unmapped = true);
        let before = read(&path)?;
        let binary = [
            (Field::PrivateFrames, "PRIV"),
            (Field::PlayCount, "PCNT"),
            (Field::CdIdentifier, "MCDI"),
            (Field::UniqueFileIds, "UFID"),
            (Field::Rating, "POPM"),
            (Field::Lyrics, "SYLT"),
            (Field::RelativeVolume, "RVA2"),
        ];
        for (field, name) in binary {
            assert!(before.in_file().has_item(field));
            let stored = before.in_file().by_key(field);
            let found = stored.iter().find(|item| item.key.name == name).unwrap();
            assert!(!found.values.is_empty(), "{name}");
            let keys = stored.into_iter().map(|item| {
                if item.key.name == name {
                    item.key.with(usage)
                } else {
                    item.key
                }
            });
            custom.choose(field, Some(keys.collect()));
        }
        if usage.reads() {
            assert!(custom.checked(&Custom::default()).is_err());
            continue;
        }
        let custom = custom.checked(&Custom::default()).unwrap();
        let plan = save_edits(&path, &custom, &edit(Title, "New"))?;
        let left = keys(&path, Location::Id3)?;
        for (_, name) in binary {
            assert_eq!(
                left.iter().any(|key| key.split(':').next() == Some(name)),
                usage != Use::Remove,
                "{name} {usage:?}"
            );
        }
        if usage == Use::Remove {
            assert_eq!(plan.lost.len(), binary.len(), "{:?}", plan.lost);
        }
        let after = read(&path)?;
        assert_eq!(items(&after, Location::Id3).get("TXXX:RATING"), ["Five"]);
    }
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 4, &[frame(*b"TXXX", 0, b"\x03RATING\0Five")])?;
    let mut custom = Custom::default();
    let mut rating: Vec<_> = custom.keys(Field::Rating).cloned().collect();
    rating
        .iter_mut()
        .find(|key| key.name == "POPM")
        .unwrap()
        .usage = Use::Write;
    custom.choose(Field::Rating, Some(rating));
    assert!(!plan_of(&path, &custom)?.writes());
    Ok(())
}

/// Check every text spelling on disk. A default save must not create even another spelling of
/// the same value. With cleanup enabled a title edit keeps them all until explicitly removed.
#[test]
fn new_fields_survive_cleanup_and_can_be_removed() -> Result<()> {
    for (ext, at) in [
        ("mp3", Location::Id3),
        ("flac", Location::Vorbis),
        ("wv", Location::Ape),
        ("m4a", Location::Mp4),
        ("mka", Location::MatroskaAudio),
    ] {
        let (_dir, path) = fixture(ext)?;
        let mut write = Custom::default();
        let mut remove = Custom::default();
        let mut values = edit(Title, "Title");
        let mut names = Vec::new();
        for field in Field::ALL {
            let keys = crate::tags::keys::built_in(field);
            if keys.iter().any(|key| key.usage.writes()) {
                continue;
            }
            let keys: Vec<_> = keys
                .iter()
                .filter(|key| key.location == at && key.accepts_text())
                .collect();
            if keys.is_empty() {
                continue;
            }
            for key in &keys {
                assert_eq!(key.usage, Use::Read);
                names.push(key.name.clone());
            }
            let with = |usage| Some(keys.iter().map(|&key| key.clone().with(usage)).collect());
            write.choose(field, with(Use::Write));
            remove.choose(field, with(Use::Remove));
            values.insert(field, vec!["7".to_owned()]);
        }
        let write = write.checked(&Custom::default()).unwrap();
        let remove = remove.checked(&Custom::default()).unwrap();
        save_edits(&path, &write, &values)?;
        let data = read(&path)?;
        for &field in values.keys() {
            assert_eq!(data.fields[&field], values[&field], "{ext} {field:?}");
        }
        assert!(!plan_of(&path, &Custom::default())?.writes(), "{ext}");
        let clean = settings(|rules| rules.remove_unmapped = true);
        let kept = save_edits(&path, &clean, &edit(Title, "New"))?;
        assert!(kept.lost.is_empty(), "{ext}: {:?}", kept.lost);
        let before = keys(&path, at)?;
        save(&path, &remove)?;
        let after = keys(&path, at)?;
        for name in names {
            assert!(
                before.contains(&name) && !after.contains(&name),
                "{ext} {name}"
            );
        }
        assert_eq!(read(&path)?.fields[&Title], ["New"]);
    }
    Ok(())
}

#[test]
fn store_identifiers_are_kept_as_numbers_or_removed() -> Result<()> {
    let (_dir, path) = fixture("m4a")?;
    let mut tag = Ilst::new();
    let mut custom = Custom::default();
    let ids = [
        (Field::ItunesContentId, *b"cnID"),
        (Field::ItunesArtistId, *b"atID"),
        (Field::ItunesAlbumId, *b"plID"),
        (Field::ItunesComposerId, *b"cmID"),
        (Field::ItunesGenreId, *b"geID"),
        (Field::ItunesStorefrontId, *b"sfID"),
        (Field::GaplessAlbum, *b"pgap"),
    ];
    for (field, id) in ids {
        let value = match &id {
            b"plID" => AtomData::Unknown {
                code: lofty::mp4::DataType::BeSignedInteger,
                data: 1_u64.to_be_bytes().to_vec(),
            },
            b"pgap" => AtomData::Bool(true),
            _ => AtomData::SignedInteger(1),
        };
        tag.insert(Atom::new(AtomIdent::Fourcc(id), value));
        let keys = custom
            .keys(field)
            .map(|key| key.clone().with(Use::Remove))
            .collect();
        custom.choose(field, Some(keys));
    }
    tag.save_to_path(&path, WriteOptions::new())?;
    let original = fs::read(&path)?;
    write(&path, &Fields::new())?;
    assert_eq!(fs::read(&path)?, original);
    let clean = settings(|rules| rules.remove_unmapped = true);
    save_edits(&path, &clean, &edit(Title, "New"))?;
    let before = read(&path)?;
    let custom = custom.checked(&Custom::default()).unwrap();
    save(&path, &custom)?;
    let after = read(&path)?;
    for (field, id) in ids {
        let name = str::from_utf8(&id)?;
        assert_eq!(items(&before, Location::Mp4).get(name), ["1"]);
        assert_eq!(before.fields[&field], ["1"]);
        assert!(!items(&after, Location::Mp4).contains(name));
    }
    Ok(())
}

#[test]
fn release_type_text_is_copied_unless_ignored() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    fields::seed_comments(&path, &[("RELEASE_TYPE", "EP")])?;
    let mut custom = settings(|rules| rules.remove_unmapped = true);
    assert_eq!(read(&path)?.fields[&Field::ReleaseType], ["EP"]);
    custom
        .choose_for_all(&[Field::ReleaseType], Use::Ignore)
        .unwrap();
    assert!(!plan_of(&path, &custom)?.writes());
    let custom = settings(|rules| rules.remove_unmapped = true);
    assert!(save(&path, &custom)?.writes());
    let data = read(&path)?;
    assert_eq!(vorbis(&data).get("RELEASE_TYPE"), ["EP"]);
    assert_eq!(vorbis(&data).get("RELEASETYPE"), ["EP"]);
    Ok(())
}

#[test]
fn lists_of_songs_stay_when_unmapped_tags_go() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    let lists = [("CUESHEET", "sheet"), ("H2_SUBTRACKS", "list")];
    let unmapped = [("SOMETHING_ELSE", "goes")];
    fields::seed_comments(&path, &[&lists[..], &unmapped[..]].concat())?;
    let mut custom = settings(|rules| rules.remove_unmapped = true);
    save(&path, &custom)?;
    let after = read(&path)?;
    assert!(!vorbis(&after).contains("SOMETHING_ELSE"));
    for (key, text) in lists {
        assert_eq!(vorbis(&after).get(key), [text]);
    }

    // A tag that was given the field before there was another one for it still takes it out.
    let sheet = NativeKey::new(Location::Vorbis, "CUESHEET").with(Use::Remove);
    custom.choose(Field::Comment, Some(vec![sheet]));
    let custom = custom.checked(&custom).unwrap();
    save(&path, &custom)?;
    assert!(!vorbis(&read(&path)?).contains("CUESHEET"));
    Ok(())
}

#[test]
fn picture_mime_type_is_never_a_library_value() -> Result<()> {
    let (_dir, path) = fixture("ogg")?;
    fields::seed_comments(&path, &[("COVERARTMIME", "image/jpeg")])?;
    let before = read(&path)?;
    assert!(!before.fields.contains_key(&Field::Pictures));
    assert!(before.tags.picture_text().is_empty());
    assert!(before.in_file().has_item(Field::Pictures));
    let mut custom = Custom::default();
    let mime = NativeKey::new(Location::Vorbis, "COVERARTMIME").with(Use::Remove);
    custom.choose(Field::Pictures, Some(vec![mime]));
    let checked = custom.checked(&Custom::default()).unwrap();
    let data = tags::read(&path, &checked)?;
    let inside = plan(&data, &Fields::new(), Some(&tags::Kept::default()))?;
    assert!(!inside.library.contains_key(&Field::Pictures));
    let saved = Change::new(&data, inside).save(&path)?;
    assert!(!vorbis(&saved).contains("COVERARTMIME"));
    Ok(())
}

#[test]
fn older_picture_frames_are_listed_by_tag() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let custom = settings(|rules| rules.choose(Format::Mp3, Location::Id3, Use::Remove));
    let mut before = tags::read(&path, &custom)?;
    // An index can have the original ID, even when the file reader has upgraded it.
    before.tags = [(
        TagKind::Id3v22,
        [("PIC", "Picture", tags::ItemContent::Description)]
            .into_iter()
            .collect(),
    )]
    .into_iter()
    .collect();
    let planned = plan(&before, &Fields::new(), Some(&tags::Kept::default()))?;
    assert_eq!(
        planned.lost,
        [data(TagKind::Id3v22, "Pictures", &["Picture"])]
    );
    Ok(())
}

#[test]
fn cleanup_distinguishes_common_spellings_from_unlisted_descriptions() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let fields = [
        ("FMPS_Playcount", Field::PlayCount),
        ("Acoustid Id", Field::AcoustId),
        ("Acoustid Fingerprint", Field::AcoustFingerprint),
        ("ReplayGain_Track_Gain", Field::ReplayGainTrackGain),
        ("LYRICS", Field::Lyrics),
        ("UNSYNCEDLYRICS", Field::Lyrics),
    ];
    let mut frames = vec![
        frame(*b"TXXX", 0, b"\x03FMPS_RATING\x000.8"),
        frame(*b"USLT", 0, b"\x03engTranslation\0More"),
        frame(*b"TXXX", 0, b"\x03REPLAYGAIN_ALGORITHM\0Other"),
    ];
    for (name, _) in fields {
        frames.push(frame(*b"TXXX", 0, format!("\x03{name}\0Value").as_bytes()));
    }
    seed_frames(&path, 4, &frames)?;
    let custom = settings(|rules| rules.remove_unmapped = true);
    let loss = save(&path, &custom)?.lost;
    let names: Vec<_> = loss.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["TXXX:REPLAYGAIN_ALGORITHM", "USLT:Translation"]);
    let after = read(&path)?;
    assert_eq!(after.fields[&Field::Rating], ["4"]);
    for (name, field) in fields {
        assert_eq!(after.fields[&field], ["Value"]);
        assert!(items(&after, Location::Id3).contains(&format!("TXXX:{name}")));
    }
    Ok(())
}

#[test]
fn a_different_fallback_does_not_replace_the_removed_value() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    fields::seed_comments(&path, &[("RATING", "80"), ("FMPS_RATING", "0.6")])?;
    let mut custom = Custom::default();
    let mut keys: Vec<_> = custom
        .keys(Field::Rating)
        .cloned()
        .map(|key| {
            if key.name == "RATING" {
                key.with(Use::Take)
            } else {
                key.with(Use::Read)
            }
        })
        .collect();
    keys.sort_by_key(|key| key.name != "RATING");
    custom.choose(Field::Rating, Some(keys));
    let before = tags::read(&path, &custom)?;
    let inside = plan(&before, &Fields::new(), Some(&tags::Kept::default()))?;
    assert_eq!(inside.lost.len(), 1);
    assert_eq!(inside.lost[0].values, ["80"]);
    let after = Change::new(&before, inside).save(&path)?;
    assert_eq!(after.fields[&Field::Rating], ["3"]);
    Ok(())
}

#[test]
fn r128_gains_are_shown_in_db_and_written_as_numbers() -> Result<()> {
    let (_dir, path) = fixture("opus")?;
    // Apply unrelated defaults (such as the encoder field) before isolating gain changes.
    save(&path, &Custom::default())?;
    fields::seed_comments(
        &path,
        &[("R128_TRACK_GAIN", "-1283"), ("R128_ALBUM_GAIN", "1")],
    )?;
    let track = Field::ReplayGainTrackGain;
    let album = Field::ReplayGainAlbumGain;
    let data = read(&path)?;
    assert_eq!(data.fields[&track], ["-0.01 dB"]);
    assert_eq!(data.fields[&album], ["5.00 dB"]);
    let custom = Custom::default();
    save_edits(&path, &custom, &edit(Title, "New"))?;
    let data = read(&path)?;
    assert_eq!(vorbis(&data).get("R128_TRACK_GAIN"), ["-1283"]);
    assert_eq!(vorbis(&data).get("REPLAYGAIN_TRACK_GAIN"), ["-0.01 dB"]);
    assert!(!plan(&data, &Fields::new(), None)?.writes());
    save_edits(&path, &custom, &edit(track, "-1.50 dB"))?;
    let data = read(&path)?;
    assert_eq!(vorbis(&data).get("R128_TRACK_GAIN"), ["-1664"]);
    assert_eq!(vorbis(&data).get("R128_ALBUM_GAIN"), ["1"]);
    assert_eq!(data.fields[&track], ["-1.50 dB"]);
    assert!(!plan(&data, &Fields::new(), None)?.writes());
    Ok(())
}

#[test]
fn helium_numbers_fill_only_the_tag_they_describe() -> Result<()> {
    use Field::{Medium, ReleaseStatus, ReleaseType};
    for (number, field, value) in [
        ("1", ReleaseType, "single"),
        ("2", ReleaseType, "album"),
        ("3", ReleaseType, "compilation"),
        ("4", ReleaseStatus, "bootleg"),
        ("5", ReleaseType, "compilation"),
        ("6", ReleaseType, "soundtrack"),
        ("7", ReleaseType, "live"),
        ("8", ReleaseType, "compilation"),
        ("9", ReleaseType, "audiobook"),
        ("10", ReleaseType, "sound effects"),
        ("11", ReleaseType, "video"),
        ("12", Medium, "DVD"),
        ("13", Medium, "Digital Media"),
        ("14", ReleaseType, "ep"),
        ("15", ReleaseType, ""),
        ("-1", ReleaseType, ""),
        ("9999999999999999999999", ReleaseType, ""),
        ("Special", ReleaseType, "Special"),
    ] {
        let (_dir, path) = fixture("flac")?;
        fields::seed_comments(&path, &[("RELEASE_TYPE", number)])?;
        let data = read(&path)?;
        for tag in [Medium, ReleaseStatus, ReleaseType] {
            let expected = if tag == field { value } else { "" };
            assert_eq!(
                data.in_file().values(tag).join(""),
                expected,
                "{number} {tag:?}"
            );
        }
        let custom = Custom::default();
        let planned = plan(&data, &Fields::new(), None)?;
        if !value.is_empty() {
            assert!(planned.writes());
            let data = Change::new(&data, planned).save(&path)?;
            let name = tags::keys::own_key(field, Location::Vorbis).unwrap();
            assert_eq!(vorbis(&data).get(name), [value]);
            assert_eq!(vorbis(&data).get("RELEASE_TYPE"), [number]);
            assert!(!plan_of(&path, &custom)?.writes());
        }
    }
    Ok(())
}

#[test]
fn helium_choices_are_shared_and_an_ordinary_type_wins() -> Result<()> {
    use Field::{Medium, ReleaseStatus, ReleaseType};
    let (_dir, path) = fixture("flac")?;
    fields::seed_comments(&path, &[("RELEASE_TYPE", "7"), ("RELEASETYPE", "ep")])?;
    assert_eq!(read(&path)?.fields[&ReleaseType], ["ep"]);
    let mut custom = Custom::default();
    for (field, usage) in [
        (Medium, Use::Ignore),
        (ReleaseStatus, Use::Remove),
        (ReleaseType, Use::Take),
    ] {
        let mut keys: Vec<_> = custom.keys(field).cloned().collect();
        keys.iter_mut()
            .find(|key| key.name == "RELEASE_TYPE" && key.location == Location::Vorbis)
            .unwrap()
            .usage = usage;
        custom.choose(field, Some(keys));
        for tag in [Medium, ReleaseStatus, ReleaseType] {
            let mut keys = custom.keys(tag);
            assert!(keys.any(|key| key.name == "RELEASE_TYPE"
                && key.location == Location::Vorbis
                && key.usage == usage));
        }
    }
    let (_dir, path) = fixture("flac")?;
    fields::seed_comments(&path, &[("RELEASE_TYPE", "13")])?;
    let planned = save(&path, &custom)?;
    assert!(planned.lost.is_empty(), "{:?}", planned.lost);
    let data = read(&path)?;
    assert!(!vorbis(&data).contains("RELEASE_TYPE"));
    assert_eq!(vorbis(&data).get("MEDIA"), ["Digital Media"]);
    Ok(())
}

#[test]
fn r128_gain_rounds_to_unsigned_zero_without_changing_the_number() -> Result<()> {
    let (_dir, path) = fixture("opus")?;
    fields::seed_comments(&path, &[("R128_TRACK_GAIN", "-1281")])?;
    let data = read(&path)?;
    assert_eq!(data.fields[&Field::ReplayGainTrackGain], ["0.00 dB"]);
    let mut custom = Custom::default();
    custom.choose(
        Field::ReplayGainTrackGain,
        Some(vec![NativeKey::new(Location::Vorbis, "R128_TRACK_GAIN")]),
    );
    save(&path, &custom)?;
    assert_eq!(vorbis(&read(&path)?).get("R128_TRACK_GAIN"), ["-1281"]);
    Ok(())
}

#[test]
fn owners_and_counters_are_read_without_rewriting_frames() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let frames = [
        frame(*b"PRIV", 0, b"PeakValue\0\xff\x7f\0\0"),
        frame(*b"PRIV", 0, b"AverageLevel\0\xe2\x17\0\0"),
        frame(*b"PRIV", 0, b"WM/Provider\0A\0M\0G\0\0\0"),
        frame(*b"PRIV", 0, b"WM/UniqueFileIdentifier\0\xff\xfeA\0B\0"),
        frame(
            *b"PRIV",
            0,
            b"WM/WMContentID\0\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c\x0d\x0e\x0f\x10",
        ),
        frame(*b"PRIV", 0, b"Example\0abcdefghij123456"),
        frame(*b"PRIV", 0, b"Unknown\0\xff\x01"),
        frame(*b"UFID", 0, b"http://musicbrainz.org\0Example ID"),
        frame(*b"PCNT", 0, b"\x01\0\0\0"),
        frame(*b"POPM", 0, b"name@example.org\0\xc8\0\0\0\x05"),
        frame(*b"POPM", 0, b"x\0\x11"),
        frame(*b"POPM", 0, b"y\0\x11\0\0\0\0"),
        frame(*b"RVA2", 0, b"album\0\x01\xff\xff\0"),
        frame(*b"RVA2", 0, b"track\0\x01\xfd\0\0"),
    ];
    seed_frames(&path, 4, &frames)?;
    let data = read(&path)?;
    let id3 = items(&data, Location::Id3);
    for (key, value) in [
        ("PRIV:PeakValue", "32767"),
        ("PRIV:AverageLevel", "6114"),
        ("PRIV:WM/Provider", "AMG"),
        ("PRIV:WM/UniqueFileIdentifier", "AB"),
        (
            "PRIV:WM/WMContentID",
            "04030201-0605-0807-090a-0b0c0d0e0f10",
        ),
        ("PRIV:Example", "abcdefghij123456"),
        ("PRIV:Unknown", "Binary data, 2 bytes"),
        ("POPM:name@example.org", "200, 5 plays"),
        ("POPM:x", "17"),
        ("POPM:y", "17, 0 plays"),
        ("RVA2:album", "0.00 dB"),
        ("RVA2:track", "-1.50 dB"),
    ] {
        assert_eq!(id3.get(key), [value], "{key}");
    }
    assert_eq!(data.fields[&Field::MbRecordingId], ["Example ID"]);
    assert_eq!(data.fields[&Field::PlayCount], ["1"]);
    assert_eq!(data.fields[&Field::RelativeVolume], ["-1.50 dB"]);
    assert!(!plan(&data, &Fields::new(), None)?.writes());
    let original = fs::read(&path)?;
    write(&path, &Fields::new())?;
    assert_eq!(fs::read(&path)?, original);
    write(&path, &edit(Title, "New"))?;
    let bytes = fs::read(path)?;
    for original in frames {
        assert!(contains(&bytes, &original));
    }
    Ok(())
}

#[test]
fn a_named_owner_precedes_the_rest_and_raw_bytes_survive_take() -> Result<()> {
    for rest in [Use::Remove, Use::Ignore] {
        for usage in [Use::Remove, Use::Ignore, Use::Read, Use::Take] {
            let (_dir, path) = fixture("mp3")?;
            seed_frames(
                &path,
                4,
                &[
                    frame(*b"PRIV", 0, b"PeakValue\0\xff\x7f\0\0"),
                    frame(*b"PRIV", 0, b"raw\0\0\xff"),
                    frame(*b"PRIV", 0, b"other\0untouched"),
                ],
            )?;
            let key = |name| NativeKey::new(Location::Id3, name);
            let mut custom = settings(|rules| rules.remove_unmapped = true);
            custom.choose(Field::PrivateFrames, Some(vec![key("PRIV").with(rest)]));
            let mut tag = CustomTag::named(CustomId(1), "Peak");
            tag.keys = vec![
                key("TXXX:Peak"),
                key("PRIV:PeakValue").with(usage),
                key("PRIV:raw").with(Use::Take),
            ];
            custom.insert(tag);
            let mut custom = custom.checked(&Custom::default()).unwrap();
            let data = tags::read(&path, &custom)?;
            assert_eq!(
                data.fields.contains_key(&Field::Custom(CustomId(1))),
                usage.reads()
            );
            if plan_of(&path, &custom)?.writes() {
                save(&path, &custom)?;
            }
            let data = tags::read(&path, &custom)?;
            let id3 = items(&data, Location::Id3);
            assert_eq!(id3.contains("PRIV:PeakValue"), !usage.removes());
            assert_eq!(id3.contains("PRIV:other"), rest == Use::Ignore);
            assert!(id3.contains("PRIV:raw"));
            assert_eq!(id3.contains("TXXX:Peak"), usage.reads());
            assert!(!plan(&data, &Fields::new(), None)?.writes());
            custom.remove(CustomId(1));
            if plan_of(&path, &custom)?.writes() {
                save(&path, &custom)?;
            }
            assert_eq!(
                read(&path)?
                    .tags
                    .get(Location::Id3)
                    .is_some_and(|(_, items)| items.contains("PRIV:raw")),
                rest == Use::Ignore
            );
        }
    }
    Ok(())
}

#[test]
fn only_known_windows_ids_use_guid_order_and_only_four_byte_counts_can_be_reversed() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let ids = [
        "WM/MediaClassPrimaryID",
        "WM/MediaClassSecondaryID",
        "WM/WMContentID",
        "WM/WMCollectionID",
        "WM/WMCollectionGroupID",
    ];
    let mut frames = ids
        .map(|id| frame(*b"PRIV", 0, format!("{id}\0abcdefghijklmnop").as_bytes()))
        .to_vec();
    frames.push(frame(*b"PCNT", 0, b"\x01\0\0\0\0"));
    frames.push(frame(*b"PRIV", 0, b"WM/OtherID\0abcdefghijklmnop"));
    frames.push(frame(*b"UFID", 0, b"other\0name\n"));
    frames.push(frame(*b"TIT2", 0, b"\x03(data)"));
    seed_frames(&path, 4, &frames)?;
    let data = read(&path)?;
    let id3 = items(&data, Location::Id3);
    for id in ids {
        assert_eq!(
            id3.get(&format!("PRIV:{id}")),
            ["64636261-6665-6867-696a-6b6c6d6e6f70"]
        );
    }
    assert_eq!(id3.get("PRIV:WM/OtherID"), ["abcdefghijklmnop"]);
    assert_eq!(id3.get("UFID:other"), ["Binary data, 5 bytes"]);
    assert_eq!(data.fields[&Field::PlayCount], ["4294967296"]);
    assert_eq!(data.fields[&Title], ["(data)"]);
    Ok(())
}

#[test]
fn musicbrainz_recording_id_has_one_owner_and_no_encoding_byte() -> Result<()> {
    let field = Field::MbRecordingId;
    let id = "77777777-2222-3333-4444-555555555555";
    let other = frame(*b"UFID", 0, b"other\0\x01\x02");
    let expected = frame(
        *b"UFID",
        0,
        format!("http://musicbrainz.org\0{id}").as_bytes(),
    );
    let custom = same_version();
    for version in [3, 4] {
        let (_dir, path) = fixture("mp3")?;
        let old = frame(*b"UFID", 0, b"http://musicbrainz.org\0old");
        seed_frames(&path, version, &[old.clone(), other.clone()])?;
        tags::write(&path, &edit(field, id), &custom)?;
        let bytes = fs::read(&path)?;
        assert_eq!(bytes[3], version);
        assert!(contains(&bytes, &expected) && contains(&bytes, &other));
        assert!(!contains(&bytes, &old) && !contains(&bytes, b"MusicBrainz Track Id"));
        let saved = tags::read(&path, &custom)?;
        assert_eq!(saved.fields[&field], [id]);
        assert!(!plan(&saved, &Fields::new(), None)?.writes());
        for values in [
            vec!["x".repeat(65)],
            vec!["é".into()],
            vec!["a".into(), "b".into()],
        ] {
            let edits = Fields::from([(field, values)]);
            assert!(matches!(
                tags::write(&path, &edits, &custom),
                Err(Error::InvalidValue { .. })
            ));
            assert_eq!(fs::read(&path)?, bytes);
        }
        tags::write(&path, &Fields::from([(field, vec![])]), &custom)?;
        let cleared = fs::read(&path)?;
        assert!(!contains(&cleared, &expected) && contains(&cleared, &other));
    }
    Ok(())
}

#[test]
fn musicbrainz_recording_id_updates_an_existing_text_copy_and_leaves_binary_data_alone()
-> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let field = Field::MbRecordingId;
    let text = frame(*b"TXXX", 0, b"\x03MusicBrainz Track Id\0old");
    let ufid = frame(*b"UFID", 0, b"http://musicbrainz.org\0first");
    seed_frames(&path, 4, &[text, ufid])?;
    assert_eq!(read(&path)?.fields[&field], ["first"]);
    write(&path, &edit(field, "new"))?;
    let saved = read(&path)?;
    let id3 = items(&saved, Location::Id3);
    assert_eq!(id3.get("TXXX:MusicBrainz Track Id"), ["new"]);
    assert_eq!(id3.get("UFID:http://musicbrainz.org"), ["new"]);
    let binary = frame(*b"UFID", 0, b"http://musicbrainz.org\0\x01\x02");
    seed_frames(&path, 4, std::slice::from_ref(&binary))?;
    assert!(matches!(
        write(&path, &edit(field, "new")),
        Err(Error::InvalidValue { .. })
    ));
    write(&path, &edit(Title, "Test"))?;
    assert!(contains(&fs::read(&path)?, &binary));
    Ok(())
}

#[test]
fn removing_one_owner_keeps_the_others_and_lists_every_removed_frame() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let frames = [
        frame(*b"UFID", 0, b"http://musicbrainz.org\0Example ID"),
        frame(*b"UFID", 0, b"other\0\x01\x02"),
        frame(*b"POPM", 0, b"one\0\x81\0\0\0\x01"),
        frame(*b"POPM", 0, b"two\0\x80"),
        frame(*b"RVA2", 0, b"track\0\x01\xfd\0\0"),
        frame(*b"RVA2", 0, b"album\0\x01\xfc\0\0"),
    ];
    seed_frames(&path, 4, &frames)?;
    let mut custom = Custom::default();
    let key = |name| NativeKey::new(Location::Id3, name);
    custom.choose(
        Field::UniqueFileIds,
        Some(vec![key("UFID").with(Use::Remove)]),
    );
    custom.choose(
        Field::Rating,
        Some(vec![
            key("POPM:one").with(Use::Read),
            key("POPM").with(Use::Remove),
        ]),
    );
    custom.choose(
        Field::RelativeVolume,
        Some(vec![
            key("RVA2:track").with(Use::Remove),
            key("RVA2").with(Use::Ignore),
        ]),
    );
    let before = tags::read(&path, &custom)?;
    assert_eq!(before.fields[&Field::Rating], ["3"]);
    let planned = save(&path, &custom)?;
    let preview = tags::Preview::new(&before, &Fields::new(), None, Some(&planned));
    let removed: Vec<_> = preview
        .other
        .iter()
        .filter_map(|change| match change {
            tags::SaveChange::Field { key, before, .. } => Some((key.as_str(), before[0].as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(
        removed,
        [
            ("POPM:two", "128"),
            ("RVA2:track", "-1.50 dB"),
            ("UFID:other", "Binary data, 2 bytes")
        ]
    );
    let bytes = fs::read(&path)?;
    for (i, frame) in frames.iter().enumerate() {
        assert_eq!(contains(&bytes, frame), matches!(i, 0 | 2 | 5));
    }
    Ok(())
}

#[test]
fn damaged_picture_does_not_hide_the_title_in_the_library_or_editor() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    add_pictures(&path, Location::Vorbis)?;
    let mut bytes = fs::read(&path)?;
    let mime = bytes.windows(10).position(|w| w == b"image/jpeg").unwrap();
    bytes[mime] = 0xff;
    fs::write(&path, bytes)?;
    assert!(open(&path, true).is_err());
    assert!(tags::first_picture(&path).is_err());
    let summary = tags::summary(&path)?;
    assert_eq!(
        summary.tags.get(Location::Vorbis).unwrap().1.get("TITLE"),
        ["Old"]
    );
    assert_eq!(read(&path)?.fields[&Title], ["Old"]);
    Ok(())
}

#[test]
fn empty_owner_is_distinct_from_the_rest_and_channels_have_plain_names() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    seed_frames(
        &path,
        4,
        &[
            frame(*b"POPM", 0, b"\0\x64"),
            frame(*b"POPM", 0, b"other\0\x80"),
            frame(*b"RVA2", 0, b"track\0\x02\xfc\0\0"),
        ],
    )?;
    let data = read(&path)?;
    assert_eq!(
        data.fields[&Field::RelativeVolume],
        ["front right -2.00 dB"]
    );
    let mut custom = Custom::default();
    let empty = NativeKey::new(Location::Id3, "POPM:");
    custom.add_key(Field::Rating, &empty).unwrap();
    let data = tags::read(&path, &custom)?;
    assert_eq!(data.fields[&Field::Rating], ["3"]);
    custom.choose(
        Field::Rating,
        Some(vec![
            empty.with(Use::Remove),
            NativeKey::new(Location::Id3, "POPM").with(Use::Ignore),
        ]),
    );
    save(&path, &custom)?;
    let after = read(&path)?;
    let id3 = items(&after, Location::Id3);
    assert!(!id3.contains("POPM:"));
    assert_eq!(id3.get("POPM:other"), ["128"]);
    Ok(())
}
