//! Edits of pictures, in each kind of metadata that holds them. The pictures are made up.

mod damaged;
mod moved;

use super::*;
use crate::tags::{
    Field, Id3Version, Metadata, NativeKey, Others, Plan,
    pictures::{DESCRIPTION, Edit, Kind, LIMIT, List, Picture, fit, takes_new, writable},
    plan_with, summary,
};

const BACK: Kind = Kind::of_code(4);
const ICON: Kind = Kind::of_code(1);

/// The files that can have pictures, with the kind of metadata that a new one goes to.
const FILES: [(&str, Location); 18] = [
    ("mp3", Location::Id3),
    ("aac", Location::Id3),
    ("tta", Location::Id3),
    ("wav", Location::Id3),
    ("aiff", Location::Id3),
    ("dsf", Location::Id3),
    ("dff", Location::Id3),
    ("flac", Location::Vorbis),
    ("oga", Location::Vorbis),
    ("ogg", Location::Vorbis),
    ("opus", Location::Vorbis),
    ("spx", Location::Vorbis),
    ("wv", Location::Ape),
    ("mpc", Location::Ape),
    ("tak", Location::Ape),
    ("m4a", Location::Mp4),
    ("wma", Location::Asf),
    ("mp2", Location::Id3),
];

/// Something that starts as a picture, with what an unsynchronized tag has to escape.
fn bytes(start: &[u8], size: usize) -> Vec<u8> {
    let rest = (start.len()..size).map(|place| match place % 7 {
        0 => 0xff,
        1 => [0, 0xe0, 0xfb][place % 3],
        _ => place.to_le_bytes()[0] ^ place.to_le_bytes()[1],
    });
    start.iter().copied().chain(rest).collect()
}

fn jpeg(size: usize) -> Vec<u8> {
    bytes(b"\xff\xd8\xff\xe0", size)
}

fn png(size: usize) -> Vec<u8> {
    bytes(b"\x89PNG\r\n\x1a\n", size)
}

fn new(bytes: &[u8], kind: Kind, description: &str) -> Picture {
    let picture = Picture::with(bytes).unwrap();
    picture.described(kind, description)
}

fn stored(path: &Path, at: Location) -> Result<Vec<Picture>> {
    let mut found = Vec::new();
    crate::tags::each_picture(path, |location, picture, bytes| {
        assert_eq!(picture.size(), bytes.len());
        if location == at {
            found.push(picture);
        }
    })?;
    Ok(found)
}

/// An edit of one kind of metadata.
fn edit_of(data: &Metadata, path: &Path, at: Location, after: Vec<Picture>) -> Result<Edit> {
    let before = stored(path, at)?;
    let after = fit(data.format, at, &before, after)?;
    let list = List {
        location: at,
        before,
        after,
    };
    Ok(Edit { lists: vec![list] })
}

fn plan_of(data: &Metadata, edits: &Fields, edit: &Edit) -> std::result::Result<Plan, Error> {
    let others = Others {
        pictures: Some(edit),
        ..Others::default()
    };
    plan_with(data, edits, None, &others)
}

/// Save an edit of the pictures, and check that the file has them and that the label was right.
fn save_edit(path: &Path, custom: &Custom, edits: &Fields, edit: &Edit) -> Result<Metadata> {
    let data = crate::tags::read(path, custom)?;
    let label = edit.label(&data, None);
    if edits.is_empty() && edit.is_empty() {
        assert_eq!(data.tags.picture_text(), label);
        return Ok(data);
    }
    let saved = Change::new(&data, plan_of(&data, edits, edit)?).save(path);
    let saved = saved.map_err(|error| format!("{edit:?}: {error}"))?;
    assert_eq!(saved.tags.picture_text(), label);
    assert_eq!(summary(path)?.tags.picture_text(), label);
    assert!(
        !crate::tags::replaces(saved.in_file(), Field::Pictures),
        "the next save leaves them alone"
    );
    for list in &edit.lists {
        let mut expected = list.after.clone();
        if list.location == Location::Ape {
            expected.sort_by_key(|picture| picture.kind);
        }
        let mut found = stored(path, list.location)?;
        if list.location == Location::Ape {
            found.sort_by_key(|picture| picture.kind);
        }
        assert_eq!(found, expected);
    }
    Ok(saved)
}

fn set(path: &Path, at: Location, after: Vec<Picture>) -> Result<Metadata> {
    let custom = Custom::default();
    let edit = edit_of(&read(path)?, path, at, after)?;
    save_edit(path, &custom, &Fields::new(), &edit)
}

#[test]
fn pictures_come_change_and_go_in_every_file() {
    for (ext, at) in FILES {
        come_change_and_go(ext, at).unwrap_or_else(|error| panic!("{ext}: {error}"));
    }
}

fn come_change_and_go(ext: &str, at: Location) -> Result<()> {
    let (_dir, path) = fixture(ext)?;
    seed(&path)?;
    let sound = payload(ext, &fs::read(&path)?).to_vec();
    let has_types = at != Location::Mp4;
    let check = |label: &str| -> Result<()> {
        let data = read(&path)?;
        let label = if has_types || label.is_empty() {
            label.to_owned()
        } else {
            let others = label.find(" (+").map(|start| &label[start..]);
            format!("Image{}", others.unwrap_or_default())
        };
        assert_eq!(data.tags.picture_text(), label, "{ext}");
        assert_eq!(data.fields[&Artist], ["Original"], "{ext}");
        assert_extra(&path)?;
        assert_eq!(payload(ext, &fs::read(&path)?), sound, "{ext}");
        Ok(())
    };
    let data = read(&path)?;
    assert!(takes_new(data.in_file(), at), "{ext}");
    let front = new(&jpeg(900), Kind::FRONT, "");
    assert!(writable(data.in_file(), at, &front), "{ext}");

    set(&path, at, vec![front])?;
    check("Cover (front)")?;
    assert_eq!(crate::tags::picture(&path)?.unwrap(), jpeg(900));
    // More than a field of 64 KB can have.
    let back = new(&png(70_001), BACK, "Rückseite");
    set(&path, at, vec![stored(&path, at)?.remove(0), back])?;
    check(if at == Location::Ape {
        "Rückseite.png (+1)"
    } else {
        "Cover (front) (+1)"
    })?;
    // Another type and description for a stored picture, which keeps its bytes.
    let mut pictures = stored(&path, at)?;
    let place = pictures.iter().position(|one| one.size() == 900).unwrap();
    pictures[place] = pictures[place].described(Kind::of_code(6), "Side A");
    set(&path, at, pictures)?;
    let pictures = stored(&path, at)?;
    let label = pictures.iter().find(|one| one.size() == 900).unwrap();
    assert_eq!(label.kind.title() == "Media", has_types, "{ext}");
    assert_eq!(label.own_description().starts_with("Side A"), has_types);
    assert_eq!(pictures.len(), 2, "{ext}");
    // Other bytes in the same place, together with an edit of a text.
    let mut pictures = pictures;
    let place = pictures.iter().position(|one| one.size() != 900).unwrap();
    pictures[place] = new(&jpeg(66_000), Kind::FRONT, "");
    let edit = edit_of(&read(&path)?, &path, at, pictures)?;
    let custom = Custom::default();
    let saved = save_edit(&path, &custom, &super::edit(Title, "New"), &edit)?;
    assert_eq!(saved.fields[&Title], ["New"]);
    assert_eq!(stored(&path, at)?.len(), 2, "{ext}");
    // An edit of a text leaves them alone.
    let before = stored(&path, at)?;
    write(&path, &super::edit(Title, "Newer"))?;
    assert_eq!(stored(&path, at)?, before, "{ext}");
    set(&path, at, Vec::new())?;
    check("")?;
    assert_eq!(crate::tags::picture(&path)?, None);
    Ok(())
}

#[test]
fn a_picture_can_have_as_many_bytes_as_the_limit() -> Result<()> {
    let large = jpeg(LIMIT);
    assert!(Picture::with(&jpeg(LIMIT + 1)).is_err());
    for (ext, at) in FILES {
        if ["aac", "mp2", "dff", "spx", "mpc", "tak"].contains(&ext) {
            continue;
        }
        let (_dir, path) = fixture(ext)?;
        let sound = payload(ext, &fs::read(&path)?).to_vec();
        set(&path, at, vec![new(&large, Kind::FRONT, "")])?;
        assert!(crate::tags::picture(&path)?.unwrap() == large, "{ext}");
        assert_eq!(payload(ext, &fs::read(&path)?), sound, "{ext}");
        set(&path, at, Vec::new())?;
        let size = fs::metadata(&path)?.len();
        assert!(size < 1_000_000, "{ext} {size}");
    }
    Ok(())
}

/// Other programs have to find what the app wrote.
#[test]
fn ffmpeg_finds_the_cover() -> Result<()> {
    // It wants to know how large they are, so these are drawn.
    let drawn = |name, size| -> Result<Vec<u8>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(name);
        let status = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i"])
            .arg(format!("testsrc2=size={size},noise=alls=100"))
            .args(["-frames:v", "1", "-q:v", "1"])
            .arg(&path)
            .status()?;
        assert!(status.success());
        Ok(fs::read(path)?)
    };
    let pictures = [
        (drawn("a.jpg", "640x640")?, ""),
        (drawn("a.png", "32x32")?, "Vorne"),
    ];
    assert!(pictures[0].0.len() > 65_536);
    for (ext, at) in FILES {
        // FFmpeg reads no pictures from these, or not in this place.
        if ["aac", "dff"].contains(&ext) {
            continue;
        }
        for (data, name) in &pictures {
            // It does not look for pictures where Windows has those above 64 KB.
            if ext == "wma" && data.len() > 65_535 {
                continue;
            }
            let (_dir, path) = fixture(ext)?;
            seed(&path)?;
            set(&path, at, vec![new(data, Kind::FRONT, name)])?;
            let output = std::process::Command::new("ffmpeg")
                .args(["-v", "fatal", "-i"])
                .arg(&path)
                .args(["-map", "0:v:0", "-c", "copy", "-f", "data", "-"])
                .output()?;
            let error = String::from_utf8_lossy(&output.stderr);
            assert!(output.stdout == *data, "{ext} {name:?}: {error}");
        }
    }
    Ok(())
}

/// A tag keeps its own pictures, whatever the others in the file have.
#[test]
fn each_kind_of_metadata_has_its_own_pictures() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let front = |more: usize| new(&jpeg(500 + more), Kind::FRONT, "");
    set(
        &path,
        Location::Id3,
        vec![front(1), new(&png(300), BACK, "")],
    )?;
    let data = read(&path)?;
    // Such a tag is only updated.
    assert!(!takes_new(data.in_file(), Location::Ape));
    let edit = edit_of(&data, &path, Location::Ape, vec![front(1)])?;
    assert!(plan_of(&data, &Fields::new(), &edit).is_err());

    // An APE tag that another program has written.
    let mut ape = lofty::ape::ApeTag::new();
    let value = [b"cover.jpg\0", &jpeg(700)[..]].concat();
    ape.insert(ApeItem::new(
        "Cover Art (Front)".into(),
        ItemValue::Binary(value),
    )?);
    ape.save_to_path(&path, WriteOptions::new())?;
    let data = read(&path)?;
    assert!(writable(data.in_file(), Location::Ape, &front(1)));
    let id3 = stored(&path, Location::Id3)?;
    let old = stored(&path, Location::Ape)?;
    assert_eq!(old[0].description, "cover.jpg");
    assert_eq!(old[0].size(), 700);

    set(&path, Location::Ape, vec![front(2)])?;
    assert_eq!(stored(&path, Location::Id3)?, id3);
    let ape = stored(&path, Location::Ape)?;
    set(&path, Location::Id3, id3[1..].to_vec())?;
    assert_eq!(stored(&path, Location::Ape)?, ape);

    // Both in one save, where the lists of the two have other pictures.
    let mut lists = edit_of(&read(&path)?, &path, Location::Id3, vec![front(3)])?.lists;
    lists.extend(edit_of(&read(&path)?, &path, Location::Ape, Vec::new())?.lists);
    let edit = Edit { lists };
    save_edit(&path, &Custom::default(), &Fields::new(), &edit)?;
    assert_eq!(stored(&path, Location::Id3)?.len(), 1);
    assert_eq!(stored(&path, Location::Ape)?, []);
    Ok(())
}

/// Two of the same picture are two pictures, whether they are in one tag or in two.
#[test]
fn a_file_with_the_same_picture_twice_can_be_saved() -> Result<()> {
    let art = || frame(*b"APIC", 0, b"\0image/jpeg\0\x03\0\xff\xd8\xff\xd9");
    let title = frame(*b"TIT2", 0, b"\0Old");
    let one = tag(4, 0, &[title.clone(), art(), art()].concat());
    let two = [tag(4, 0, &[title, art()].concat()), tag(4, 0, &art())].concat();
    for tags in [one, two] {
        let (_dir, path) = fixture("mp3")?;
        fs::write(&path, [tags, fs::read(&path)?].concat())?;
        let data = read(&path)?;
        assert_eq!(data.tags.picture_text(), "Cover (front) (+1)");
        write(&path, &edit(Title, "New"))?;
        let found = stored(&path, Location::Id3)?;
        assert_eq!(found.len(), 2);
        assert_eq!(found[0], found[1]);
        // The edit takes one away, and then the other one.
        set(&path, Location::Id3, found[1..].to_vec())?;
        assert_eq!(stored(&path, Location::Id3)?, found[1..]);
        set(&path, Location::Id3, Vec::new())?;
    }
    Ok(())
}

/// The frames of the other pictures keep every byte, also what the app would write in another way.
#[test]
fn an_id3v2_picture_that_stays_keeps_its_frame() -> Result<()> {
    for version in [3, 4] {
        let (_dir, path) = fixture("mp3")?;
        let data = b"\xff\xd8\xff\xd9";
        let part = [&b"\x01image/jpg\0\x05"[..], b"\xfe\xff\0A\0\0", data].concat();
        let inner = frame(*b"APIC", 0, b"\0image/png\0\x03\0\x89PNG\r\n\x1a\n");
        let chapter = [b"one\0", &[0; 8][..], &[0xff; 8], &inner].concat();
        let frames = [
            frame(*b"APIC", 0, &part),
            frame(*b"TPE1", 0, b"\0Caf\xe9"),
            frame(*b"CHAP", 0, &chapter),
        ];
        let front = frame(*b"APIC", 0, b"\0image/jpeg\0\x03Front\0\xff\xd8\xff\xd8");
        seed_frames(&path, version, &[&frames[..], &[front]].concat())?;
        let custom = same_version();
        let before = stored(&path, Location::Id3)?;
        assert_eq!(before.len(), 2);
        assert_eq!(before[0].description, "A");
        assert_eq!(before[1].own_description(), "Front");

        let cover = new(&jpeg(400), Kind::FRONT, "Ünder");
        let after = vec![before[0].clone(), cover];
        let edit = edit_of(&read(&path)?, &path, Location::Id3, after)?;
        save_edit(&path, &custom, &Fields::new(), &edit)?;
        let file = fs::read(&path)?;
        assert_eq!(file[3], version);
        for kept in &frames {
            assert!(contains(&file, kept));
        }
        assert!(!contains(&file, b"\xff\xd8\xff\xd8"));
        // Windows would damage a picture with a description in UTF-8.
        assert!(contains(&file, b"\x01image/jpeg\0\x03\xff\xfe\xdc\0n\0"));
    }
    Ok(())
}

/// A save converts such a tag, and its pictures have to be the same ones before and after that.
#[test]
fn pictures_in_an_id3v2_2_tag_stay_change_and_go() -> Result<()> {
    let art = |head: &[u8], bytes: &[u8]| id3::old(*b"PIC", &[head, bytes].concat());
    let title = id3::old(*b"TT2", b"\0Old");
    let frames = [
        title,
        art(b"\0JPG\x03Vorn\xe9\0", &jpeg(200)),
        art(b"\x01PNG\x04\xff\xfeR\0\xfc\0\0\0", &png(210)),
        art(b"\x01PNG\x05\xfe\xff\0B\0\0", &png(220)),
        art(b"\0JPG\x06\0", &jpeg(230)),
    ];
    for version in [Id3Version::V3, Id3Version::V4, Id3Version::Same] {
        let (_dir, path) = fixture("mp3")?;
        seed_tag(&path, &tag(2, 0, &frames.concat()))?;
        let custom = settings(|rules| rules.id3 = version);
        let before = stored(&path, Location::Id3)?;
        let names: Vec<_> = before.iter().map(|one| one.description.as_str()).collect();
        assert_eq!(names, ["Vorné", "Rü", "B", ""]);

        let mut after = before.clone();
        after[1] = new(&jpeg(300), BACK, "New");
        after[2] = after[2].described(Kind::OTHER, "Bü");
        after.pop();
        let edit = edit_of(&read(&path)?, &path, Location::Id3, after.clone())?;
        save_edit(&path, &custom, &Fields::new(), &edit)?;
        assert_eq!(stored(&path, Location::Id3)?, after, "{version:?}");
        assert_eq!(read(&path)?.fields[&Title], ["Old"]);
        set(&path, Location::Id3, Vec::new())?;
    }
    Ok(())
}

/// Only two formats and links are known there, but programs also write others.
#[test]
fn an_id3v2_2_tag_can_have_pictures_in_other_formats() -> Result<()> {
    let art = |head: &[u8], bytes: &[u8]| id3::old(*b"PIC", &[head, bytes].concat());
    for (head, data) in [
        (&b"\0GIF\x03A\0"[..], &b"GIF89a"[..]),
        (b"\0jpg\x03A\0", b"\xff\xd8\xff\xd9"),
        (b"\0-->\x03A\0", b"https://example.org/cover.jpg"),
        (b"\0\0\0\0\x03A\0", b"\x89PNG\r\n\x1a\n"),
    ] {
        let (_dir, path) = fixture("mp3")?;
        let frames = [art(head, data), art(b"\0JPG\x04\0", &jpeg(200))];
        seed_tag(&path, &tag(2, 0, &frames.concat()))?;
        let mut after = stored(&path, Location::Id3)?;
        assert_eq!(after.len(), 2);
        assert_eq!(after[0].is_link(), head.contains(&b'>'));
        assert_eq!(read(&path)?.tags.picture_text(), "A (+1)");
        after[1] = new(&jpeg(300), BACK, "New");
        set(&path, Location::Id3, after)?;
        assert!(contains(&fs::read(&path)?, data));
    }
    Ok(())
}

/// Some programs only keep the last picture with a description, so each gets one of its own.
#[test]
fn id3v2_pictures_get_different_descriptions() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let picture = |size, kind| new(&jpeg(size), kind, "");
    set(&path, Location::Id3, vec![picture(100, Kind::FRONT)])?;
    let mut after = stored(&path, Location::Id3)?;
    after.extend([picture(200, BACK), picture(300, BACK), picture(400, BACK)]);
    set(&path, Location::Id3, after)?;
    let found = stored(&path, Location::Id3)?;
    let names: Vec<_> = found.iter().map(|one| one.description.as_str()).collect();
    let expected = ["", "Cover (back)", "Cover (back) (2)", "Cover (back) (3)"];
    assert_eq!(names, expected);
    assert!(found.iter().all(|one| one.own_description().is_empty()));

    let long = "Ä".repeat(DESCRIPTION);
    let two = vec![new(&jpeg(9), BACK, &long), new(&jpeg(8), BACK, &long)];
    set(&path, Location::Id3, two)?;
    let names = stored(&path, Location::Id3)?;
    assert_eq!(names[0].description, long);
    assert_eq!(names[1].description, format!("{} (2)", "Ä".repeat(60)));

    // So does the same picture once more, but not two of them that a file has.
    let twice = || vec![picture(100, Kind::FRONT); 2];
    let names = |before: &[Picture]| -> Vec<_> {
        let after = fit(Format::Mp3, Location::Id3, before, twice()).unwrap();
        after.into_iter().map(|one| one.description).collect()
    };
    assert_eq!(names(&twice()[..1]), ["", "Cover (front)"]);
    assert_eq!(names(&twice()), ["", ""]);
    Ok(())
}

#[test]
fn some_pictures_do_not_fit_together() {
    let two = |kind| vec![new(&jpeg(9), kind, "A"), new(&jpeg(8), kind, "B")];
    let fits = |format, at, before: &[Picture], after| fit(format, at, before, after).is_ok();
    assert!(!fits(Format::WavPack, Location::Ape, &[], two(BACK)));
    assert!(!fits(Format::Flac, Location::Vorbis, &[], two(ICON)));
    assert!(!fits(Format::Mp3, Location::Id3, &[], two(ICON)));
    // They can stay if they are in the file.
    assert!(fits(Format::Mp3, Location::Id3, &two(ICON), two(ICON)));
    assert!(fits(Format::Flac, Location::Vorbis, &[], two(BACK)));
    assert!(fits(Format::M4a, Location::Mp4, &[], two(ICON)));

    let large = || vec![new(&jpeg(LIMIT), BACK, ""), new(&jpeg(600_000), ICON, "")];
    assert!(!fits(Format::OggFlac, Location::Vorbis, &[], large()));
    assert!(fits(Format::Opus, Location::Vorbis, &[], large()));
    let small = vec![new(&jpeg(LIMIT), Kind::FRONT, "Cover")];
    assert!(fits(Format::OggFlac, Location::Vorbis, &[], small));
}

/// Two Ogg FLAC pictures just below the limit that `fit` has.
#[test]
fn an_ogg_flac_file_can_be_filled_with_pictures() -> Result<()> {
    let (_dir, path) = fixture("oga")?;
    seed(&path)?;
    let pictures = vec![
        new(&jpeg(LIMIT), Kind::FRONT, ""),
        new(&png(530_000), BACK, "Back"),
    ];
    set(&path, Location::Vorbis, pictures)?;
    assert_extra(&path)
}

/// The app makes no picture of a type that an APE tag has no key for, and shows no name that is only
/// the key again.
#[test]
fn an_ape_tag_names_its_pictures_as_files() -> Result<()> {
    let (_dir, path) = fixture("wv")?;
    let after = vec![
        new(&jpeg(90), Kind::FRONT, ""),
        new(&png(90), BACK, "Scan"),
        new(&jpeg(80), Kind::of_code(6), "disc.JPG"),
    ];
    set(&path, Location::Ape, after)?;
    let found = stored(&path, Location::Ape)?;
    let name = |kind| found.iter().find(|one| one.kind == kind).unwrap();
    assert_eq!(name(Kind::FRONT).description, "");
    assert_eq!(name(BACK).description, "Scan.png");
    assert_eq!(name(Kind::of_code(6)).description, "disc.JPG");
    let file = fs::read(&path)?;
    assert!(contains(
        &file,
        b"Cover Art (Front)\0Cover Art (Front).jpg\0"
    ));
    Ok(())
}

/// Separate atoms for pictures are one after the save, in the same order.
#[test]
fn mp4_pictures_keep_their_order() -> Result<()> {
    let (_dir, path) = fixture("m4a")?;
    data::two_cover_atoms(&path)?;
    let before = stored(&path, Location::Mp4)?;
    assert_eq!(before.len(), 2);
    let cover = new(&png(100), Kind::FRONT, "Not kept");
    let after = vec![cover, before[1].clone(), before[0].clone()];
    set(&path, Location::Mp4, after)?;
    let found = stored(&path, Location::Mp4)?;
    assert_eq!(found[1..], [before[1].clone(), before[0].clone()]);
    assert_eq!(crate::tags::picture(&path)?.unwrap(), png(100));
    // The same picture twice.
    let twice = vec![found[0].clone(), found[0].clone()];
    set(&path, Location::Mp4, twice)?;
    Ok(())
}

/// The sound follows the tag here, so it has to move. That is not worth it for a few texts, or
/// possible with fragments.
#[test]
fn an_mp4_file_without_its_picture_is_small_again() -> Result<()> {
    for (file, shrinks) in [(mp4::AUDIOBOOK, true), (mp4::FRAGMENTED, false)] {
        let (_dir, path) = fixture("m4a")?;
        fs::write(&path, file)?;
        let sound = mp4::audio(&path)?;
        let mut before = file.len();
        for size in [300_000, 100_000, 90_000, 0] {
            let after = (size > 0).then(|| new(&jpeg(size), Kind::FRONT, ""));
            set(&path, Location::Mp4, after.into_iter().collect())?;
            assert_eq!(mp4::audio(&path)?, sound);
            let len = fs::read(&path)?.len();
            match size {
                300_000 => assert!(len > before + 300_000),
                90_000 => assert_eq!(len, before),
                _ => assert_eq!(len < before, shrinks, "{size}"),
            }
            before = len;
        }
        assert!(!shrinks || before < file.len() + 5_000, "{before}");
        write(&path, &edit(Title, "New"))?;
        assert_eq!(fs::read(&path)?.len(), before);
        assert_eq!(mp4::audio(&path)?, sound);
    }
    Ok(())
}

/// Such a file says where other data in it is, such as a document. That is not updated, so nothing can
/// move.
#[test]
fn an_mp4_file_with_items_keeps_them_in_place() -> Result<()> {
    let atom = |id: &[u8; 4], parts: &[&[u8]]| -> Vec<u8> {
        let body = parts.concat();
        let size = u32::try_from(body.len() + 8).unwrap();
        [&size.to_be_bytes()[..], id, &body].concat()
    };
    let (_dir, path) = fixture("m4a")?;
    let cover = |size| vec![new(&jpeg(size), Kind::FRONT, "")];
    set(&path, Location::Mp4, cover(200_000))?;
    let mut file = fs::read(&path)?;
    let item = b"<metadata>kept</metadata>";
    let [place, size] = [file.len() + 8, item.len()].map(|n| u32::try_from(n).unwrap());
    let handler = atom(b"hdlr", &[&[0; 8], b"meta", &[0; 13]]);
    let version = b"\0\0\0\0\x44\0\0\x01\0\x01\0\0\0\x01";
    let places = [place.to_be_bytes(), size.to_be_bytes()].concat();
    let places = atom(b"iloc", &[version, &places]);
    file.extend(atom(b"mdat", &[item]));
    file.extend(atom(b"meta", &[&[0; 4], &handler, &places]));
    fs::write(&path, &file)?;

    let place = usize::try_from(place)?;
    for size in [100_000, 0] {
        let after = if size > 0 { cover(size) } else { Vec::new() };
        set(&path, Location::Mp4, after)?;
        let file = fs::read(&path)?;
        assert_eq!(&file[place..place + item.len()], item);
        assert!(contains(&file, &places));
    }
    let before = fs::read(&path)?;
    assert!(set(&path, Location::Mp4, cover(300_000)).is_err());
    assert!(fs::read(&path)? == before);
    Ok(())
}

fn ape_picture(key: &str, data: &[u8]) -> ApeItem {
    let value = ItemValue::Binary([key.as_bytes(), b".jpg\0", data].concat());
    ApeItem::new(key.into(), value).unwrap()
}

#[test]
fn an_ape_tag_keeps_the_letters_of_its_keys() -> Result<()> {
    let (_dir, path) = fixture("wv")?;
    let mut tag = lofty::ape::ApeTag::new();
    tag.insert(ape_picture("COVER ART (FRONT)", &jpeg(200)));
    tag.save_to_path(&path, WriteOptions::new())?;
    let mut after = stored(&path, Location::Ape)?;
    after.push(new(&jpeg(300), BACK, "Back"));
    set(&path, Location::Ape, after)?;
    let key = b"COVER ART (FRONT)\0COVER ART (FRONT).jpg";
    assert!(contains(&fs::read(&path)?, key));
    // A new one gets the usual key.
    set(&path, Location::Ape, vec![new(&jpeg(70), Kind::FRONT, "")])?;
    assert!(!contains(&fs::read(&path)?, b"COVER ART"));
    Ok(())
}

/// Many MP3 files have an APE tag for one purpose.
#[test]
fn metadata_that_is_only_updated_gets_no_more_pictures() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let mut tag = lofty::ape::ApeTag::new();
    let gain = ItemValue::Text("-5 dB".into());
    tag.insert(ApeItem::new("REPLAYGAIN_TRACK_GAIN".into(), gain)?);
    tag.save_to_path(&path, WriteOptions::new())?;
    let front = || new(&jpeg(100), Kind::FRONT, "");
    let edit = edit_of(&read(&path)?, &path, Location::Ape, vec![front()])?;
    assert!(plan_of(&read(&path)?, &Fields::new(), &edit).is_err());

    tag.insert(ape_picture("Cover Art (Front)", &jpeg(200)));
    tag.save_to_path(&path, WriteOptions::new())?;
    let two = vec![front(), new(&jpeg(90), BACK, "")];
    let edit = edit_of(&read(&path)?, &path, Location::Ape, two)?;
    assert!(plan_of(&read(&path)?, &Fields::new(), &edit).is_err());
    set(&path, Location::Ape, vec![front()])?;
    Ok(())
}

/// Outside of the library, a tag that is to be removed stays if a value has no other place.
#[test]
fn a_tag_that_stays_keeps_its_pictures() -> Result<()> {
    use crate::tags::{CustomId, CustomTag};

    let (_dir, path) = fixture("mp3")?;
    let mut tag = lofty::ape::ApeTag::new();
    let only = ItemValue::Text("Only here".into());
    tag.insert(ApeItem::new("MyField".into(), only)?);
    tag.insert(ape_picture("Cover Art (Front)", &jpeg(100)));
    tag.save_to_path(&path, WriteOptions::new())?;
    let mut custom = settings(|rules| rules.choose(Format::Mp3, Location::Ape, Use::Take));
    let mut mine = CustomTag::named(CustomId(1), "Mine");
    mine.keys = vec![NativeKey::new(Location::Ape, "MyField").with(Use::Read)];
    custom.insert(mine);
    let custom = custom.checked(&Custom::default()).unwrap();

    let data = crate::tags::read(&path, &custom)?;
    let ape = stored(&path, Location::Ape)?;
    let new = vec![new(&jpeg(120), Kind::FRONT, "")];
    let mut edit = edit_of(&data, &path, Location::Id3, new)?;
    edit.lists
        .extend(edit_of(&data, &path, Location::Ape, ape.clone())?.lists);
    save_edit(&path, &custom, &Fields::new(), &edit)?;
    assert_eq!(stored(&path, Location::Ape)?, ape);
    Ok(())
}

/// The file says how large a picture is, and only a new one gets that from its bytes.
#[test]
fn a_flac_picture_that_stays_keeps_its_size() -> Result<()> {
    use lofty::{ogg::OggPictureStorage, picture::PictureInformation};

    let (_dir, path) = fixture("flac")?;
    let art = jpeg(80);
    let widths = |path: &Path| -> Result<Vec<u32>> {
        let Native::Vorbis(tag) = native(path, true, Location::Vorbis)? else {
            unreachable!()
        };
        let pictures = tag.pictures().iter();
        Ok(pictures.map(|(_, size)| size.width).collect())
    };
    let Native::Vorbis(mut tag) = native(&path, true, Location::Vorbis)? else {
        unreachable!()
    };
    for (kind, width) in [(Kind::FRONT, 0), (BACK, 500)] {
        let size = PictureInformation {
            width,
            ..PictureInformation::default()
        };
        let picture = new(&art, kind, "").build(art.clone());
        tag.insert_picture(picture, Some(size))?;
    }
    tag.save_to_path(&path, WriteOptions::new())?;
    assert_eq!(widths(&path)?, [0, 500]);
    let list = stored(&path, Location::Vorbis)?;
    set(&path, Location::Vorbis, list[1..].to_vec())?;
    assert_eq!(widths(&path)?, [500]);
    let other = list[1].described(BACK, "Other");
    set(&path, Location::Vorbis, vec![other])?;
    assert_eq!(widths(&path)?, [500]);
    Ok(())
}

/// The settings have the last word, also those that change after the edit.
#[test]
fn the_settings_can_keep_pictures_as_they_are() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    set(&path, Location::Vorbis, vec![new(&jpeg(90), BACK, "")])?;
    let before = stored(&path, Location::Vorbis)?;
    let with = |usage| {
        let mut custom = Custom::default();
        let key = NativeKey::new(Location::Vorbis, "METADATA_BLOCK_PICTURE").with(usage);
        custom.choose(Field::Pictures, Some(vec![key]));
        custom.checked(&Custom::default()).unwrap()
    };
    let same = edit_of(&read(&path)?, &path, Location::Vorbis, before.clone())?;
    let other = edit_of(&read(&path)?, &path, Location::Vorbis, Vec::new())?;
    assert!(same.is_empty() && !other.is_empty());
    for custom in [
        with(Use::Ignore),
        with(Use::Remove),
        settings(|rules| rules.choose(Format::Flac, Location::Vorbis, Use::Read)),
    ] {
        let data = crate::tags::read(&path, &custom)?;
        assert!(!writable(data.in_file(), Location::Vorbis, &before[0]));
        let error = plan_of(&data, &Fields::new(), &other).unwrap_err();
        assert!(matches!(error, Error::InvalidValue { .. }), "{error:?}");
        assert!(plan_of(&data, &Fields::new(), &same).is_ok());
    }
    // A save that removes the pictures looks for the same ones.
    let custom = with(Use::Remove);
    let data = crate::tags::read(&path, &custom)?;
    let plan = plan_of(&data, &Fields::new(), &same)?;
    Change::new(&data, plan).save(&path)?;
    assert_eq!(stored(&path, Location::Vorbis)?, []);

    // Only those of one type go, and the label knows that.
    let (_dir, path) = fixture("wv")?;
    let both = [(80, Kind::FRONT), (90, BACK)];
    let both = both.map(|(size, kind)| new(&jpeg(size), kind, ""));
    set(&path, Location::Ape, both.to_vec())?;
    let mut custom = Custom::default();
    let keys = custom.keys(Field::Pictures).cloned();
    let keys = keys.map(|key| match key.name.as_str() {
        "Cover Art (Back)" => key.with(Use::Remove),
        _ => key,
    });
    let keys = keys.collect();
    custom.choose(Field::Pictures, Some(keys));
    let custom = custom.checked(&Custom::default()).unwrap();
    let data = crate::tags::read(&path, &custom)?;
    let mut after = stored(&path, Location::Ape)?;
    let front = after.iter().position(|one| one.kind == Kind::FRONT);
    after[front.unwrap()] = new(&jpeg(100), Kind::FRONT, "");
    let edit = edit_of(&data, &path, Location::Ape, after)?;
    let label = edit.label(&data, None);
    let saved = Change::new(&data, plan_of(&data, &Fields::new(), &edit)?).save(&path)?;
    assert_eq!(saved.tags.picture_text(), "Cover (front)");
    assert_eq!(label, "Cover (front)");
    Ok(())
}

/// The app cannot read an encrypted picture, so an edit of the others does not touch it.
#[test]
fn a_picture_that_cannot_be_read_stays() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let encrypted = frame(*b"APIC", 0x0004, b"\x01\x02\x03\x04");
    let art = frame(*b"APIC", 0, b"\0image/jpeg\0\x03\0\xff\xd8\xff\xd9");
    seed_frames(&path, 4, &[encrypted.clone(), art])?;
    assert_eq!(stored(&path, Location::Id3)?.len(), 1);
    let two = vec![new(&jpeg(70), BACK, ""), new(&jpeg(80), Kind::FRONT, "")];
    for after in [two, Vec::new()] {
        set(&path, Location::Id3, after)?;
        assert!(contains(&fs::read(&path)?, &encrypted));
    }
    Ok(())
}

/// A compressed one can be read, and stays compressed.
#[test]
fn a_compressed_picture_can_stay_change_and_go() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let packed = [
        0, 0, 0, 18, 120, 156, 99, 200, 204, 77, 76, 79, 213, 207, 42, 72, 77, 103, 96, 102, 248,
        127, 227, 255, 77, 0, 57, 161, 7, 139,
    ];
    let packed = frame(*b"APIC", 9, &packed);
    seed_frames(&path, 4, std::slice::from_ref(&packed))?;
    let mut after = stored(&path, Location::Id3)?;
    assert_eq!(after.len(), 1);
    after.push(new(&jpeg(70), BACK, ""));
    let data = read(&path)?;
    let edit = edit_of(&data, &path, Location::Id3, after.clone())?;
    // A scan does not unpack it, so the label is another one than after a save.
    Change::new(&data, plan_of(&data, &Fields::new(), &edit)?).save(&path)?;
    assert_eq!(stored(&path, Location::Id3)?.len(), 2);
    assert!(contains(&fs::read(&path)?, &packed));
    after[0] = after[0].described(Kind::FRONT, "Front");
    set(&path, Location::Id3, after)?;
    assert!(!contains(&fs::read(&path)?, &packed));
    set(&path, Location::Id3, Vec::new())?;
    Ok(())
}

/// A picture can be only a link to one.
#[test]
fn a_link_can_stay_and_go() -> Result<()> {
    let link = b"\0-->\0\x03\0https://example.org/cover.jpg";
    let (_dir, path) = fixture("mp3")?;
    let frames = [frame(*b"APIC", 0, link), frame(*b"TIT2", 0, b"\0Old")];
    seed_frames(&path, 4, &frames)?;
    let before = stored(&path, Location::Id3)?;
    assert!(before[0].is_link());
    let back = new(&jpeg(70), BACK, "");
    set(&path, Location::Id3, vec![before[0].clone(), back.clone()])?;
    assert!(contains(&fs::read(&path)?, link));
    set(&path, Location::Id3, vec![back])?;
    assert!(!contains(&fs::read(&path)?, link));
    Ok(())
}
