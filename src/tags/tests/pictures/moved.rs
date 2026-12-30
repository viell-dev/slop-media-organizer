//! Pictures that move out of metadata that is to be read and removed. A file has two kinds that can
//! hold pictures at most.

use super::*;
use crate::tags::{Kept, Preview, SaveChange, Stuck};

/// Files with the kind that goes and the one that stays. The first is a tag that does not belong
/// there where no save can write it.
const PAIRS: [(&str, Location, Location); 13] = [
    ("mp3", Location::Ape, Location::Id3),
    ("mp3", Location::Id3, Location::Ape),
    ("mp2", Location::Ape, Location::Id3),
    ("mp2", Location::Id3, Location::Ape),
    ("aac", Location::Ape, Location::Id3),
    ("aac", Location::Id3, Location::Ape),
    ("tta", Location::Ape, Location::Id3),
    ("tta", Location::Id3, Location::Ape),
    ("flac", Location::Id3, Location::Vorbis),
    ("wv", Location::Id3, Location::Ape),
    ("mpc", Location::Id3, Location::Ape),
    ("tak", Location::Id3, Location::Ape),
    ("ape", Location::Id3, Location::Ape),
];

const TAKEN: &str = "The file has another picture of this type in its other tag";

/// The settings that read and remove one kind of metadata and do this with the other.
fn take(format: Format, from: Location, to: Location, usage: Use) -> Custom {
    settings(|rules| {
        if format.has(from) {
            rules.choose(format, from, Use::Take);
        } else {
            rules.choose_foreign(Use::Take);
        }
        rules.choose(format, to, usage);
    })
}

/// Settings like the usual ones, with another use for some fields of pictures.
fn with_fields(mut custom: Custom, at: Location, usage: Use) -> Custom {
    let keys = custom.keys(Field::Pictures).cloned();
    let keys = keys.map(|key| {
        if key.location == at {
            key.with(usage)
        } else {
            key
        }
    });
    let keys = keys.collect();
    custom.choose(Field::Pictures, Some(keys));
    custom.checked(&Custom::default()).unwrap()
}

/// A small JPEG picture that differs by its number.
fn small(number: u8) -> Vec<u8> {
    [b"\xff\xd8\xff\xe0".as_slice(), &[number; 40]].concat()
}

fn apic(kind: Kind, description: &str, bytes: &[u8]) -> Vec<u8> {
    let start = [b"\0image/jpg\0".as_slice(), &[kind.code()]].concat();
    let body = [&start, description.as_bytes(), b"\0", bytes].concat();
    frame(*b"APIC", 0, &body)
}

/// Give a file pictures and a title in one kind of metadata, as another program would.
fn give(path: &Path, at: Location, pictures: &[(Kind, &str, &[u8])]) -> Result<()> {
    if at == Location::Id3 {
        let frames = pictures.iter();
        let frames = frames.map(|(kind, description, bytes)| apic(*kind, description, bytes));
        let title = frame(*b"TIT2", 0, b"\0In ID3v2");
        let frames: Vec<_> = frames.chain([title]).collect();
        // The sample of an APE file has such a tag already.
        let data = fs::read(path)?;
        let data = payload("mp3", &data);
        fs::write(path, [&tag(4, 0, &frames.concat()), data].concat())?;
        return Ok(());
    }
    if at == Location::Vorbis {
        fields::seed_comments(path, &[("TITLE", "In Vorbis")])?;
        let pictures = pictures.iter();
        let pictures = pictures.map(|(kind, text, bytes)| new(bytes, *kind, text));
        set(path, at, pictures.collect())?;
        return Ok(());
    }
    let mut ape = lofty::ape::ApeTag::new();
    let title = ItemValue::Text("In APE".into());
    ape.insert(ApeItem::new("Title".into(), title)?);
    for (kind, description, bytes) in pictures {
        let key = new(&small(0), *kind, "").key(at).unwrap();
        let name = if description.is_empty() {
            format!("{key}.jpg")
        } else {
            (*description).to_owned()
        };
        let value = [name.as_bytes(), b"\0", bytes].concat();
        ape.insert(ApeItem::new(key.into(), ItemValue::Binary(value))?);
    }
    let mut file = fs::File::options().read(true).write(true).open(path)?;
    let format = match path.extension().unwrap().to_str().unwrap() {
        "ape" => lofty::file::FileType::Ape,
        "wv" | "mpc" | "tak" => lofty::file::FileType::WavPack,
        _ => lofty::file::FileType::Mpeg,
    };
    ape.save_to_format(&mut file, format, WriteOptions::new())?;
    Ok(())
}

/// The type, the description and the last byte of each picture.
fn about(path: &Path, at: Location) -> Result<Vec<(Kind, String, u8)>> {
    let mut found = Vec::new();
    crate::tags::each_picture(path, |location, picture, bytes| {
        if location == at {
            found.push((picture.kind, picture.description, *bytes.last().unwrap()));
        }
    })?;
    found.sort();
    Ok(found)
}

fn reasons(plan: &Plan) -> Vec<(&str, &str)> {
    let stuck = plan.stuck.iter();
    let stuck = stuck.map(|Stuck { name, reason, .. }| (name.as_str(), *reason));
    stuck.collect()
}

/// Save without any edit, and see that nothing is left for the next save.
fn settle(path: &Path, custom: &Custom) -> Result<Metadata> {
    let data = crate::tags::read(path, custom)?;
    let plan = plan(&data, &Fields::new(), None)?;
    assert_eq!(
        (&plan.lost, &plan.stays, &plan.stuck),
        (&vec![], &vec![], &vec![])
    );
    assert!(plan.writes());
    let saved = Change::new(&data, plan).save(path)?;
    let again = crate::tags::read(path, custom)?;
    for kept in [None, Some(&Kept::default())] {
        for data in [&saved, &again] {
            let next = crate::tags::plan(data, &Fields::new(), kept)?;
            assert!(next.is_empty() && next.stuck.is_empty(), "{next:?}");
        }
    }
    Ok(saved)
}

#[test]
fn pictures_move_with_their_metadata() {
    for (ext, from, to) in PAIRS {
        move_all(ext, from, to).unwrap_or_else(|error| panic!("{ext} from {from:?}: {error}"));
    }
}

fn move_all(ext: &str, from: Location, to: Location) -> Result<()> {
    let (_dir, path) = fixture(ext)?;
    let format = read(&path)?.format;
    let custom = take(format, from, to, Use::Write);
    let empty = fs::read(&path)?;
    let (front, tray) = (small(1), small(2));
    let two = [(Kind::FRONT, "", &front[..]), (BACK, "Tray.jpg", &tray[..])];
    let expected = [
        (Kind::FRONT, String::new(), 1),
        (BACK, "Tray.jpg".to_owned(), 2),
    ];
    let sound = |path: &Path| -> Result<Vec<u8>> {
        let data = fs::read(path)?;
        // The tags of the last one are around all that a player reads.
        if ext == "ape" {
            let start = data.windows(4).position(|w| w == b"MAC ").unwrap();
            return Ok(data[start..start + 1000].to_vec());
        }
        let sound = payload(ext, &data);
        let tag = sound.windows(8).position(|w| w == b"APETAGEX");
        Ok(sound[..tag.unwrap_or(sound.len())].to_vec())
    };
    let before = sound(&path)?;
    // The file has no other tag, or one with a picture of its own.
    for has_other in [false, true] {
        fs::write(&path, &empty)?;
        let mut expected = expected.to_vec();
        if has_other {
            give(&path, to, &[(Kind::of_code(6), "Side A.jpg", &small(3))])?;
            expected.push((Kind::of_code(6), "Side A.jpg".to_owned(), 3));
        }
        give(&path, from, &two)?;
        let data = crate::tags::read(&path, &custom)?;
        let plan = plan(&data, &Fields::new(), Some(&Kept::default()))?;
        assert!(plan.library.is_empty() && plan.lost.is_empty());
        let preview = Preview::new(&data, &Fields::new(), None, Some(&plan));
        let mut moved = Vec::new();
        for change in &preview.pictures {
            let SaveChange::Field {
                kind,
                before,
                after,
                ..
            } = change
            else {
                unreachable!()
            };
            assert_eq!(kind.location(), if after.is_empty() { from } else { to });
            moved.extend([before, after].map(Vec::len));
        }
        assert_eq!(moved.iter().sum::<usize>(), 4, "{:?}", preview.pictures);
        for change in &preview.other {
            if let SaveChange::Field { key, .. } = change {
                assert!(!crate::tags::pictures::pictured(from, key), "{key}");
                assert!(!crate::tags::pictures::pictured(to, key), "{key}");
            }
        }
        let saved = settle(&path, &custom)?;
        assert!(saved.tags.get(from).is_none());
        assert_eq!(about(&path, from)?, []);
        expected.sort();
        assert_eq!(about(&path, to)?, expected);
        assert_eq!(
            saved.tags.picture_text(),
            summary(&path)?.tags.picture_text()
        );
        assert_eq!(sound(&path)?, before);
        if from == Location::Id3 {
            let wrong = b"image/jpg";
            assert!(!contains(&fs::read(&path)?, wrong), "that is no type");
        }
    }
    Ok(())
}

/// What the file has in the tag that goes and in the other one, and what the second has afterwards
/// or why the first one stays.
type Row<'a> = (
    &'a [(Kind, &'a str, &'a [u8])],
    &'a [(Kind, &'a str, &'a [u8])],
    std::result::Result<&'a [(Kind, u8)], &'a [(&'a str, &'a str)]>,
);

fn check(ext: &str, from: Location, to: Location, rows: &[Row<'_>]) -> Result<()> {
    for (number, (old, other, expected)) in rows.iter().enumerate() {
        let (_dir, path) = fixture(ext)?;
        let format = read(&path)?.format;
        let custom = take(format, from, to, Use::Write);
        give(&path, to, other)?;
        give(&path, from, old)?;
        match expected {
            Ok(expected) => {
                settle(&path, &custom)?;
                let found = about(&path, to)?;
                let found: Vec<_> = found.iter().map(|(kind, _, byte)| (*kind, *byte)).collect();
                assert_eq!(found, *expected, "{ext} {number}");
                assert_eq!(about(&path, from)?, []);
            }
            Err(expected) => {
                let data = crate::tags::read(&path, &custom)?;
                for kept in [None, Some(&Kept::default())] {
                    let plan = crate::tags::plan(&data, &Fields::new(), kept)?;
                    assert_eq!(reasons(&plan), *expected, "{ext} {number}");
                    assert_eq!(plan.lost, []);
                    let after = plan.tags().unwrap_or(&data.tags);
                    assert_eq!(after.get(from), data.tags.get(from), "all of it stays");
                }
            }
        }
    }
    Ok(())
}

#[test]
fn a_picture_moves_where_it_has_a_place() -> Result<()> {
    const FRONT: Kind = Kind::FRONT;
    let [one, two, three] = [1, 2, 3].map(small);
    let odd = b"\x01\x02 no picture that the app knows".as_slice();
    let gif = b"GIF89a something\x07".as_slice();
    let unknown = "The app does not know the format of the picture";
    let both_ways: [Row; 7] = [
        // The same one is there, with the same type or with another.
        (
            &[(FRONT, "", &one)],
            &[(FRONT, "Mine", &one)],
            Ok(&[(FRONT, 1)]),
        ),
        (
            &[(FRONT, "", &one)],
            &[(BACK, "", &one)],
            Ok(&[(FRONT, 1), (BACK, 1)]),
        ),
        // Another one of its type is there.
        (
            &[(FRONT, "", &one)],
            &[(FRONT, "", &two)],
            Err(&[("Cover (front)", TAKEN)]),
        ),
        // One of two has a place, and neither moves.
        (
            &[(FRONT, "", &one), (BACK, "", &two)],
            &[(BACK, "", &three)],
            Err(&[("Cover (back)", TAKEN)]),
        ),
        (&[(FRONT, "", odd)], &[], Err(&[("Cover (front)", unknown)])),
        // The user can only add JPEG and PNG pictures, but others that are there move.
        (&[(BACK, "", gif)], &[], Ok(&[(BACK, 7)])),
        (&[], &[(BACK, "", &three)], Ok(&[(BACK, 3)])),
    ];
    check("mp3", Location::Ape, Location::Id3, &both_ways)?;
    check("mp3", Location::Id3, Location::Ape, &both_ways)?;
    check("flac", Location::Id3, Location::Vorbis, &both_ways)?;

    let two_fronts = [(FRONT, "One", &one[..]), (FRONT, "Two", &two[..])];
    let second = "An APE tag can only have one picture of each type";
    let rows: [Row; 1] = [(&two_fronts, &[], Err(&[("Cover (front) “Two”", second)]))];
    check("mp3", Location::Id3, Location::Ape, &rows)?;
    let two_icons = [(ICON, "One", &one[..]), (ICON, "Two", &two[..])];
    let second = "A file can only have one picture of each of the two types for icons";
    let name = format!("{} “Two”", ICON.title());
    let rows: [Row; 2] = [
        (&two_fronts, &[], Ok(&[(FRONT, 1), (FRONT, 2)])),
        (&two_icons, &[], Err(&[(&name, second)])),
    ];
    check("flac", Location::Id3, Location::Vorbis, &rows)?;
    Ok(())
}

#[test]
fn a_large_picture_or_a_link_does_not_move() -> Result<()> {
    let custom = take(Format::Mp3, Location::Ape, Location::Id3, Use::Write);
    let (_dir, path) = fixture("mp3")?;
    let large = jpeg(LIMIT + 1);
    give(&path, Location::Ape, &[(Kind::FRONT, "", &large)])?;
    let data = crate::tags::read(&path, &custom)?;
    let stays = plan(&data, &Fields::new(), None)?;
    let large = "The picture has more than 12 MB";
    assert_eq!(reasons(&stays), [("Cover (front)", large)]);

    let custom = take(Format::Mp3, Location::Id3, Location::Ape, Use::Write);
    let (_dir, path) = fixture("mp3")?;
    let link = b"\0-->\0\x03\0https://example.org/cover.jpg";
    let encrypted = frame(*b"APIC", 0x0004, b"\x01\x02\x03\x04");
    seed_frames(&path, 4, &[encrypted, frame(*b"APIC", 0, link)])?;
    let data = crate::tags::read(&path, &custom)?;
    let stays = plan(&data, &Fields::new(), None)?;
    let expected = [
        ("Image", "The app cannot read this picture"),
        ("Cover (front)", "The file has only a link to the picture"),
    ];
    assert_eq!(reasons(&stays), expected);
    assert!(!stays.writes());
    Ok(())
}

/// A picture can be in the other tag, where a save removes it from another field.
#[test]
fn a_picture_moves_while_the_same_one_goes() -> Result<()> {
    let custom = take(Format::Mp3, Location::Id3, Location::Ape, Use::Write);
    let mut keys: Vec<_> = custom.keys(Field::Pictures).cloned().collect();
    for key in &mut keys {
        if key.location == Location::Ape && key.name == "Cover Art (Back)" {
            *key = key.clone().with(Use::Remove);
        }
    }
    let mut fields = custom.clone();
    fields.choose(Field::Pictures, Some(keys));
    let custom = fields.checked(&Custom::default()).unwrap();
    let (_dir, path) = fixture("mp3")?;
    give(&path, Location::Ape, &[(BACK, "", &small(1))])?;
    give(&path, Location::Id3, &[(Kind::FRONT, "", &small(1))])?;
    let data = crate::tags::read(&path, &custom)?;
    let plan = plan(&data, &Fields::new(), None)?;
    assert_eq!((plan.lost.len(), plan.stuck.len()), (1, 0), "{plan:?}");
    assert_eq!(plan.lost[0].values, ["Cover (back)"]);
    let saved = Change::new(&data, plan).save(&path)?;
    assert!(saved.tags.get(Location::Id3).is_none());
    let expected = [(Kind::FRONT, String::new(), 1)];
    assert_eq!(about(&path, Location::Ape)?, expected);
    Ok(())
}

/// An APE tag has the name of a file for each, and one like its key says nothing.
#[test]
fn a_description_like_a_key_moves_to_an_ape_tag() -> Result<()> {
    let custom = take(Format::Mp3, Location::Id3, Location::Ape, Use::Write);
    for (old, expected) in [
        ("Cover Art (Front)", ""),
        ("cover art (front).JPG", ""),
        ("Cover Art (Back)", "Cover Art (Back).jpg"),
        ("Sleeve.jpg", "Sleeve.jpg"),
        ("Sleeve.png", "Sleeve.png.jpg"),
    ] {
        let (_dir, path) = fixture("mp3")?;
        give(&path, Location::Id3, &[(Kind::FRONT, old, &small(1))])?;
        settle(&path, &custom)?;
        let expected = [(Kind::FRONT, expected.to_owned(), 1)];
        assert_eq!(about(&path, Location::Ape)?, expected, "{old}");
    }
    Ok(())
}

/// A picture under a key that the app cannot read counts as one of its type.
#[test]
fn a_damaged_picture_in_an_ape_tag_keeps_its_place() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let mut ape = lofty::ape::ApeTag::new();
    let damaged = ItemValue::Binary(vec![1, 2, 3]);
    ape.insert(ApeItem::new("COVER ART (FRONT)".into(), damaged)?);
    ape.save_to_path(&path, WriteOptions::new())?;
    give(&path, Location::Id3, &[(Kind::FRONT, "", &small(1))])?;
    let custom = take(Format::Mp3, Location::Id3, Location::Ape, Use::Write);
    let data = crate::tags::read(&path, &custom)?;
    let stays = plan(&data, &Fields::new(), None)?;
    assert_eq!(reasons(&stays), [("Cover (front)", TAKEN)]);
    Ok(())
}

#[test]
fn the_settings_say_where_a_picture_can_go() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    give(&path, Location::Id3, &[])?;
    give(&path, Location::Ape, &[(Kind::FRONT, "", &small(1))])?;
    let original = fs::read(&path)?;
    let to = |usage| take(Format::Mp3, Location::Ape, Location::Id3, usage);
    let no_other = "No other kind of metadata that can have pictures is on Read and write";
    let no_field = "The settings let no save write a picture of this type elsewhere";
    for (custom, reason) in [
        (to(Use::Update), no_other),
        (to(Use::Read), no_other),
        (to(Use::Take), no_other),
        (to(Use::Ignore), no_other),
        (
            with_fields(to(Use::Write), Location::Id3, Use::Ignore),
            no_field,
        ),
        (
            with_fields(to(Use::Write), Location::Id3, Use::Remove),
            no_field,
        ),
    ] {
        let data = crate::tags::read(&path, &custom)?;
        let stays = plan(&data, &Fields::new(), None)?;
        assert_eq!(reasons(&stays), [("Cover (front)", reason)]);
        assert_eq!(stays.stuck[0].tag, TagKind::Ape);
    }
    // One in a field that the settings ignore or remove goes with its tag.
    for usage in [Use::Ignore, Use::Remove] {
        fs::write(&path, &original)?;
        let custom = with_fields(to(Use::Write), Location::Ape, usage);
        let data = crate::tags::read(&path, &custom)?;
        let goes = plan(&data, &Fields::new(), None)?;
        assert_eq!((goes.stuck.len(), goes.lost.len()), (0, 1), "{goes:?}");
        assert_eq!(goes.lost[0].values, ["Cover (front)"]);
        Change::new(&data, goes).save(&path)?;
        assert_eq!(stored(&path, Location::Id3)?.len(), 0);
        assert_eq!(stored(&path, Location::Ape)?.len(), 0);
    }
    // Metadata that is only to be removed takes its pictures with it.
    fs::write(&path, &original)?;
    let custom = settings(|rules| rules.choose(Format::Mp3, Location::Ape, Use::Remove));
    let data = crate::tags::read(&path, &custom)?;
    let goes = plan(&data, &Fields::new(), None)?;
    assert_eq!((goes.stuck.len(), goes.lost.len()), (0, 1), "{goes:?}");
    Ok(())
}

/// The only kind of metadata of a file can be on **Read and remove** too.
#[test]
fn a_picture_stays_in_a_file_with_one_kind_of_metadata() -> Result<()> {
    for (ext, at) in [
        ("flac", Location::Vorbis),
        ("m4a", Location::Mp4),
        ("wma", Location::Asf),
        ("wv", Location::Ape),
    ] {
        let (_dir, path) = fixture(ext)?;
        seed(&path)?;
        set(&path, at, vec![new(&small(1), Kind::FRONT, "")])?;
        let format = read(&path)?.format;
        let custom = settings(|rules| rules.choose(format, at, Use::Take));
        let data = crate::tags::read(&path, &custom)?;
        let stays = plan(&data, &Fields::new(), Some(&Kept::default()))?;
        let only = "This type of file has no other place for pictures";
        let name = if ext == "m4a" {
            "Image"
        } else {
            "Cover (front)"
        };
        assert_eq!(reasons(&stays), [(name, only)], "{ext}");
        assert!(stays.is_empty(), "{ext}");
        // Without the field of the picture, the library takes the texts.
        let custom = with_fields(custom, at, Use::Remove);
        let data = crate::tags::read(&path, &custom)?;
        let goes = plan(&data, &Fields::new(), Some(&Kept::default()))?;
        assert!(goes.stuck.is_empty() && !goes.library.is_empty(), "{ext}");
        Change::new(&data, goes).save(&path)?;
        assert_eq!(stored(&path, at)?, [], "{ext}");
    }
    Ok(())
}

/// The lists of the two kinds of metadata as an edit has them.
fn both(path: &Path, after: [(Location, Vec<Picture>); 2]) -> Result<Edit> {
    let lists = after.map(|(location, after)| {
        let before = stored(path, location)?;
        Ok(List {
            location,
            before,
            after,
        })
    });
    let lists = lists.into_iter().collect::<Result<_>>()?;
    Ok(Edit { lists })
}

/// Save an edit of the pictures, together with one of the title.
fn save_with(path: &Path, custom: &Custom, edit: &Edit) -> Result<Metadata> {
    let data = crate::tags::read(path, custom)?;
    let label = edit.label(&data, None);
    let first = edit.first(&data, None);
    let plan = plan_of(&data, &super::super::edit(Title, "New"), edit)?;
    assert_eq!(plan.lost, []);
    let saved = Change::new(&data, plan).save(path)?;
    assert_eq!(saved.tags.picture_text(), label);
    assert_eq!(saved.fields[&Title], ["New"]);
    let now = crate::tags::first_picture(path)?;
    let now = now.map(|(_, bytes)| Picture::with(&bytes).unwrap().digest());
    assert_eq!(first.map(|picture| picture.digest()), now);
    Ok(saved)
}

/// What the user does to the pictures in the same save decides.
#[test]
fn an_edit_wins_over_the_move() -> Result<()> {
    const FRONT: Kind = Kind::FRONT;
    let [one, two, three] = [1, 2, 3].map(small);
    for (from, to) in [
        (Location::Ape, Location::Id3),
        (Location::Id3, Location::Ape),
    ] {
        let custom = take(Format::Mp3, from, to, Use::Write);
        let (_dir, path) = fixture("mp3")?;
        give(&path, to, &[(FRONT, "", &two)])?;
        give(&path, from, &[(FRONT, "", &one)])?;
        let original = fs::read(&path)?;
        let [old, other] = [from, to].map(|at| stored(&path, at).unwrap().remove(0));
        let back = |picture: &Picture| picture.described(BACK, "");
        let new = new(&three, FRONT, "");
        for (old, other, expected) in [
            // It is taken out, or gives way to a new one.
            (vec![], vec![other.clone()], &[(FRONT, 2)][..]),
            (vec![], vec![new.clone()], &[(FRONT, 3)]),
            (vec![], vec![], &[]),
            // The other one is taken out, or one of them gets another type.
            (vec![old.clone()], vec![], &[(FRONT, 1)]),
            (
                vec![back(&old)],
                vec![other.clone()],
                &[(FRONT, 2), (BACK, 1)],
            ),
            (
                vec![old.clone()],
                vec![back(&other)],
                &[(FRONT, 1), (BACK, 2)],
            ),
            // It is replaced in both.
            (vec![new.clone()], vec![new.clone()], &[(FRONT, 3)]),
        ] {
            fs::write(&path, &original)?;
            let edit = both(&path, [(from, old), (to, other)])?;
            let saved = save_with(&path, &custom, &edit)?;
            assert!(saved.tags.get(from).is_none());
            let found = about(&path, to)?;
            let found: Vec<_> = found.iter().map(|(kind, _, byte)| (*kind, *byte)).collect();
            assert_eq!(found, *expected, "{from:?} {edit:?}");
            let next = plan(&saved, &Fields::new(), None)?;
            assert!(next.is_empty(), "{next:?}");
        }
    }
    // An ID3v2 tag has a place for a new front cover and the old one.
    let custom = take(Format::Mp3, Location::Ape, Location::Id3, Use::Write);
    let (_dir, path) = fixture("mp3")?;
    give(&path, Location::Ape, &[(FRONT, "", &one)])?;
    let old = stored(&path, Location::Ape)?;
    let new = vec![new(&three, FRONT, "")];
    let edit = both(&path, [(Location::Ape, old), (Location::Id3, new)])?;
    save_with(&path, &custom, &edit)?;
    let found = about(&path, Location::Id3)?;
    let found: Vec<_> = found
        .iter()
        .map(|(_, text, byte)| (&**text, *byte))
        .collect();
    assert_eq!(found, [("", 3), ("Cover (front)", 1)]);
    Ok(())
}

/// The same picture can be in both tags, each with a description of its own.
#[test]
fn an_edited_description_moves_to_the_same_picture() -> Result<()> {
    const FRONT: Kind = Kind::FRONT;
    for (from, to) in [
        (Location::Ape, Location::Id3),
        (Location::Id3, Location::Ape),
    ] {
        let custom = take(Format::Mp3, from, to, Use::Write);
        let (_dir, path) = fixture("mp3")?;
        give(&path, to, &[(FRONT, "New.jpg", &small(1))])?;
        give(&path, from, &[(FRONT, "Old.jpg", &small(1))])?;
        let original = fs::read(&path)?;
        let [old, new] = [from, to].map(|at| stored(&path, at).unwrap().remove(0));
        let with = |text| old.described(FRONT, text);
        for (old, new, expected) in [
            (old.clone(), new.clone(), "New.jpg"),
            (with("Edited.jpg"), new.clone(), "Edited.jpg"),
            (with(""), new.clone(), ""),
            // The other one has an edit of its own.
            (with("Edited.jpg"), with("Mine.jpg"), "Mine.jpg"),
            (old.clone(), with("Mine.jpg"), "Mine.jpg"),
        ] {
            fs::write(&path, &original)?;
            let edit = both(&path, [(from, vec![old]), (to, vec![new])])?;
            save_with(&path, &custom, &edit)?;
            assert_eq!(about(&path, to)?, [(FRONT, expected.to_owned(), 1)]);
            assert_eq!(about(&path, from)?, []);
        }
    }
    // Without a field for it, both stay as they are after the edit.
    let custom = take(Format::Mp3, Location::Ape, Location::Id3, Use::Write);
    let custom = with_fields(custom, Location::Id3, Use::Ignore);
    let (_dir, path) = fixture("mp3")?;
    give(&path, Location::Id3, &[(FRONT, "New.jpg", &small(1))])?;
    give(&path, Location::Ape, &[(FRONT, "Old.jpg", &small(1))])?;
    let [ape, id3] = [Location::Ape, Location::Id3].map(|at| stored(&path, at).unwrap());
    let edited = vec![ape[0].described(FRONT, "Edited.jpg")];
    let edit = both(&path, [(Location::Ape, edited), (Location::Id3, id3)])?;
    save_with(&path, &custom, &edit)?;
    let expected = |text: &str| [(FRONT, text.to_owned(), 1)];
    assert_eq!(about(&path, Location::Ape)?, expected("Edited.jpg"));
    assert_eq!(about(&path, Location::Id3)?, expected("New.jpg"));
    Ok(())
}

/// Another description does not make it another picture, so that there is still no place.
#[test]
fn a_new_description_does_not_make_room() -> Result<()> {
    const FRONT: Kind = Kind::FRONT;
    let custom = take(Format::Mp3, Location::Ape, Location::Id3, Use::Write);
    let (_dir, path) = fixture("mp3")?;
    give(&path, Location::Id3, &[(FRONT, "", &small(2))])?;
    give(&path, Location::Ape, &[(FRONT, "", &small(1))])?;
    let [ape, id3] = [Location::Ape, Location::Id3].map(|at| stored(&path, at).unwrap());
    let edited = vec![id3[0].described(FRONT, "Mine")];
    let edit = both(&path, [(Location::Ape, ape), (Location::Id3, edited)])?;
    let saved = save_with(&path, &custom, &edit)?;
    assert_eq!(about(&path, Location::Id3)?, [(FRONT, "Mine".into(), 2)]);
    assert_eq!(about(&path, Location::Ape)?, [(FRONT, String::new(), 1)]);
    let stays = plan(&saved, &Fields::new(), None)?;
    assert_eq!(reasons(&stays), [("Cover (front)", TAKEN)]);
    Ok(())
}

/// A tag that stays is there for other programs, so an edit goes into the fields that it has.
#[test]
fn a_tag_that_stays_gets_the_edits() -> Result<()> {
    const FRONT: Kind = Kind::FRONT;
    let custom = take(Format::Mp3, Location::Ape, Location::Id3, Use::Write);
    let (_dir, path) = fixture("mp3")?;
    give(&path, Location::Id3, &[(FRONT, "", &small(2))])?;
    give(
        &path,
        Location::Ape,
        &[(FRONT, "", &small(1)), (BACK, "", &small(3))],
    )?;
    let untouched = crate::tags::read(&path, &custom)?;
    let before = plan(&untouched, &Fields::new(), None)?;
    assert!(
        !before.writes(),
        "its other title is not a reason to save it"
    );

    // The other picture changes its type there.
    let mut pictures = stored(&path, Location::Ape)?;
    let place = pictures.iter().position(|one| one.kind == BACK).unwrap();
    pictures[place] = pictures[place].described(Kind::of_code(6), "Side A");
    let other = stored(&path, Location::Id3)?;
    let edit = both(&path, [(Location::Ape, pictures), (Location::Id3, other)])?;
    let saved = save_with(&path, &custom, &edit)?;
    assert_eq!(items(&saved, Location::Ape).get("Title"), ["New"]);
    assert_eq!(items(&saved, Location::Id3).get("TIT2"), ["New"]);
    let expected = [
        (FRONT, String::new(), 1),
        (Kind::of_code(6), "Side A.jpg".to_owned(), 3),
    ];
    assert_eq!(about(&path, Location::Ape)?, expected);
    assert_eq!(about(&path, Location::Id3)?, [(FRONT, String::new(), 2)]);
    let next = plan(&saved, &Fields::new(), None)?;
    assert!(!next.writes() && next.stuck.len() == 1);

    // No save can write such a tag, so it can only go as a whole.
    let custom = take(Format::Flac, Location::Id3, Location::Vorbis, Use::Write);
    let (_dir, path) = fixture("flac")?;
    give(&path, Location::Vorbis, &[(FRONT, "", &small(2))])?;
    let two = [(FRONT, "", &small(1)[..]), (BACK, "", &small(3)[..])];
    give(&path, Location::Id3, &two)?;
    let other = stored(&path, Location::Vorbis)?;
    let old = stored(&path, Location::Id3)?;
    let edit = |after: &[Picture]| {
        let lists = [
            (Location::Id3, after.to_vec()),
            (Location::Vorbis, other.clone()),
        ];
        both(&path, lists).unwrap()
    };
    let data = crate::tags::read(&path, &custom)?;
    let refused = crate::tags::pictures_refusal(&data, &edit(&old[..1]));
    assert!(refused.unwrap().contains("only a part"), "{refused:?}");
    assert_eq!(crate::tags::pictures_refusal(&data, &edit(&old)), None);
    let saved = save_with(&path, &custom, &edit(&old[1..]))?;
    assert!(saved.tags.get(Location::Id3).is_none());
    assert_eq!(stored(&path, Location::Vorbis)?.len(), 2);
    Ok(())
}

/// A value without another place keeps its tag outside of the library, and the pictures with it.
#[test]
fn pictures_stay_with_a_text_that_has_no_other_place() -> Result<()> {
    let mut custom = take(Format::Mp3, Location::Ape, Location::Id3, Use::Write);
    let title = NativeKey::new(Location::Ape, "Title").with(Use::Read);
    custom.choose(Title, Some(vec![title]));
    let (_dir, path) = fixture("mp3")?;
    give(&path, Location::Ape, &[(Kind::FRONT, "", &small(1))])?;
    let data = crate::tags::read(&path, &custom)?;
    let outside = plan(&data, &Fields::new(), None)?;
    assert_eq!((outside.stays.len(), outside.stuck.len()), (1, 0));
    assert!(!outside.writes());
    // The library takes the text.
    let inside = plan(&data, &Fields::new(), Some(&Kept::default()))?;
    assert_eq!((inside.stays.len(), inside.stuck.len()), (0, 0));
    Change::new(&data, inside).save(&path)?;
    assert_eq!(stored(&path, Location::Id3)?.len(), 1);
    assert_eq!(stored(&path, Location::Ape)?.len(), 0);
    Ok(())
}

/// The app reads the pictures only of files that need it.
#[test]
fn pictures_are_read_where_they_can_move() -> Result<()> {
    let front = (Kind::FRONT, "", &small(1)[..]);
    let ape = take(Format::Mp3, Location::Ape, Location::Id3, Use::Write);
    let id3 = take(Format::Mp3, Location::Id3, Location::Ape, Use::Write);
    let (_dir, path) = fixture("mp3")?;
    give(&path, Location::Id3, &[front])?;
    assert!(read(&path)?.pictures.is_none(), "as in most files");
    assert_eq!(crate::tags::read(&path, &id3)?.pictures.unwrap().len(), 1);

    // The settings change while the file is open.
    let mut data = read(&path)?;
    data.set_custom(&id3);
    let stays = plan(&data, &Fields::new(), None)?;
    let not_read = "The app has not read the picture yet. Open the file again";
    assert_eq!(reasons(&stays), [("Cover (front)", not_read)]);
    let (_dir, path) = fixture("mp3")?;
    give(&path, Location::Ape, &[front])?;
    let mut data = read(&path)?;
    data.set_custom(&ape);
    let plan = plan(&data, &Fields::new(), None)?;
    assert!(plan.stuck.is_empty() && plan.writes());

    // Another program changes the picture before the save.
    give(&path, Location::Ape, &[(Kind::FRONT, "", &small(2))])?;
    let mut now = read(&path)?;
    now.pictures = data.pictures;
    now.set_custom(&ape);
    let plan = crate::tags::plan(&now, &Fields::new(), None)?;
    let error = Change::new(&now, plan).save(&path).unwrap_err();
    assert!(matches!(error, Error::PicturesChanged), "{error:?}");
    Ok(())
}

/// The other copy goes, so the one that stays has to be one that all programs show.
#[test]
fn a_picture_repairs_the_same_one_that_windows_has_damaged() -> Result<()> {
    let custom = take(Format::Mp3, Location::Ape, Location::Id3, Use::Write);
    let (_dir, path) = fixture("mp3")?;
    let picture = small(1);
    let damaged = [b"Tray\0".as_slice(), &picture].concat();
    give(&path, Location::Id3, &[(Kind::FRONT, "", &damaged)])?;
    give(&path, Location::Ape, &[(Kind::FRONT, "", &picture)])?;
    let before = stored(&path, Location::Id3)?;
    assert!(before[0].is_damaged());
    settle(&path, &custom)?;
    assert_eq!(stored(&path, Location::Id3)?, [before[0].repaired()]);
    assert_eq!(stored(&path, Location::Ape)?, []);

    // One that all programs show is there already.
    let mut both = [
        (Kind::FRONT, "", &*damaged),
        (Kind::FRONT, "Label", &*picture),
    ];
    for _ in 0..2 {
        let (_dir, path) = fixture("mp3")?;
        give(&path, Location::Id3, &both)?;
        give(&path, Location::Ape, &[(Kind::FRONT, "", &picture)])?;
        let before = stored(&path, Location::Id3)?;
        settle(&path, &custom)?;
        assert_eq!(stored(&path, Location::Id3)?, before);
        assert_eq!(stored(&path, Location::Ape)?, []);
        both.reverse();
    }
    Ok(())
}
