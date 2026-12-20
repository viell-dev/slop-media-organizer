//! Items without text, such as pictures, and the removal of every item that is in the list of no
//! tag.

use super::*;
use crate::tags::{self, CustomId, CustomTag, Found, NativeKey, Plan, text::DATA};
use lofty::{
    ape::ApeTag,
    mp4::Ilst,
    ogg::OggPictureStorage,
    picture::{MimeType, Picture, PictureInformation, PictureType},
};

/// The files with metadata that holds pictures, with the key of the pictures there.
const PICTURES: [(&str, Location, &str); 7] = [
    ("mp3", Location::Id3, "APIC"),
    ("wav", Location::Id3, "APIC"),
    ("aiff", Location::Id3, "APIC"),
    ("flac", Location::Vorbis, "METADATA_BLOCK_PICTURE"),
    ("ogg", Location::Vorbis, "METADATA_BLOCK_PICTURE"),
    ("opus", Location::Vorbis, "METADATA_BLOCK_PICTURE"),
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
            tag.save_to_path(path, options)?;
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
    let data = tags::read(path, custom)?;
    let plan = plan(&data, &Fields::new(), None)?;
    Change::new(&data, plan.clone()).save(path)?;
    Ok(plan)
}

fn data(tag: TagKind, name: &str) -> Found {
    Found {
        tag,
        name: name.into(),
        values: vec![DATA.into()],
    }
}

/// A save checks that the file has the same metadata as when it was read, and it reads the pictures
/// there, which the library does not.
#[test]
fn pictures_are_items_whether_or_not_they_are_read() -> Result<()> {
    for (ext, at, key) in PICTURES {
        let (_dir, path) = fixture(ext)?;
        add_pictures(&path, at)?;
        let light = open(&path, false)?.tags();
        assert_eq!(light, open(&path, true)?.tags(), "{ext}");
        let (_, items) = light.get(at).unwrap();
        assert_eq!(items.get(key), [DATA], "{ext}");
    }
    Ok(())
}

#[test]
fn a_field_with_pictures_can_be_removed() -> Result<()> {
    for (ext, at, key) in PICTURES {
        let (_dir, path) = fixture(ext)?;
        add_pictures(&path, at)?;
        let custom = with_key(NativeKey::new(at, key).with(Use::Remove), |_| {});
        let plan = save(&path, &custom)?;
        let kind = read(&path)?.tags.get(at).unwrap().0;
        assert_eq!(plan.lost, [data(kind, "Cover")], "{ext}");
        assert!(!keys(&path, at)?.contains(&key.to_owned()), "{ext}");
        assert_eq!(read(&path)?.fields[&Title], ["Old"], "{ext}");
    }
    Ok(())
}

/// The pictures go with the rest of the metadata, which Issues has to say.
#[test]
fn metadata_that_is_removed_lists_its_pictures() -> Result<()> {
    for (ext, format, at, key) in [
        ("mp3", Format::Mp3, Location::Id3, "APIC"),
        (
            "flac",
            Format::Flac,
            Location::Vorbis,
            "METADATA_BLOCK_PICTURE",
        ),
    ] {
        let (_dir, path) = fixture(ext)?;
        add_pictures(&path, at)?;
        let kind = read(&path)?.tags.get(at).unwrap().0;
        let custom = settings(|rules| rules.choose(format, at, Use::Remove));
        let plan = save(&path, &custom)?;
        assert!(
            plan.lost.contains(&data(kind, key)),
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
        let spared = NativeKey::new(Location::Id3, "APIC").with(Use::Ignore);
        let custom = with_key(spared, |rules| {
            rules.remove_unmapped = true;
            rules.id3 = version;
        });
        let plan = save(&path, &custom)?;
        for found in [
            data(TagKind::Id3v24, "PRIV"),
            data(TagKind::Ape, "Cover Art (Front)"),
            Found {
                tag: TagKind::Ape,
                name: "REPLAYGAIN_TRACK_GAIN".into(),
                values: vec!["-6.00 dB".into()],
            },
        ] {
            assert!(plan.lost.contains(&found), "{version:?}: {:?}", plan.lost);
        }
        assert_eq!(
            keys(&path, Location::Id3)?,
            ["APIC", "TIPL:producer", "TIT2"],
            "{version:?}"
        );
        assert_eq!(keys(&path, Location::Ape)?, ["Title"], "{version:?}");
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
    let gain = ("REPLAYGAIN_TRACK_GAIN", "-6.00 dB");
    for (ext, at, unmapped) in [
        ("flac", Location::Vorbis, "REPLAYGAIN_TRACK_GAIN"),
        ("ogg", Location::Vorbis, "REPLAYGAIN_TRACK_GAIN"),
        (
            "m4a",
            Location::Mp4,
            "----:com.apple.iTunes:REPLAYGAIN_TRACK_GAIN",
        ),
    ] {
        let (_dir, path) = fixture(ext)?;
        add_pictures(&path, at)?;
        if at == Location::Vorbis {
            let Native::Vorbis(mut tag) = native(&path, true, at)? else {
                unreachable!()
            };
            tag.push(gain.0.into(), gain.1.into());
            tag.save_to_path(&path, WriteOptions::new())?;
        } else {
            let Native::Mp4(mut tag) = native(&path, true, at)? else {
                unreachable!()
            };
            let ident = AtomIdent::Freeform {
                mean: "com.apple.iTunes".into(),
                name: gain.0.into(),
            };
            tag.insert(Atom::new(ident, AtomData::UTF8(gain.1.into())));
            tag.save_to_path(&path, WriteOptions::new())?;
        }
        assert!(keys(&path, at)?.contains(&unmapped.to_owned()), "{ext}");
        let custom = settings(|rules| rules.remove_unmapped = true);
        save(&path, &custom)?;
        let left = keys(&path, at)?;
        assert!(!left.contains(&unmapped.to_owned()), "{ext}: {left:?}");
        assert!(
            !left
                .iter()
                .any(|key| key == "covr" || key.ends_with("PICTURE"))
        );
        assert_eq!(read(&path)?.fields[&Title], ["Old"], "{ext}");
        assert!(!plan_of(&path, &custom)?.writes(), "{ext}");
    }
    Ok(())
}
