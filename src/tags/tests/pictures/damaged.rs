//! Pictures that Windows has damaged. The frames are like those that Windows 11 leaves of made-up
//! ones after a change in the **Properties** window.

use super::*;

const FRONT: Kind = Kind::FRONT;

/// What Windows puts in front of a picture, and the description that this was.
const MOVED: [(&[u8], &str); 6] = [
    (b"\0", ""),
    (b"Back\0", "Back"),
    // The first one was in UTF-8, and the second one in Latin-1.
    (b"Zweite \xc3\xa4\0", "Zweite ä"),
    (b"Zweite \xe4\0", "Zweite ä"),
    (b"\xd0\x9e\xd0\xb1\xd0\xbb\0", "Обл"),
    // A BMP image starts like that.
    (b"BMG\0", "BMG"),
];

const FORMATS: [(&str, &[u8]); 6] = [
    ("image/jpeg", b"\xff\xd8\xff\xe0"),
    ("image/png", b"\x89PNG\r\n\x1a\n"),
    ("image/gif", b"GIF89a"),
    ("image/bmp", b"BM"),
    ("image/tiff", b"II*\0"),
    ("image/webp", b"RIFF\x20\0\0\0WEBP"),
];

fn apic(encoding: u8, mime: &str, kind: Kind, rest: &[&[u8]]) -> Vec<u8> {
    let start = [&[encoding], mime.as_bytes(), &[0, kind.code()]].concat();
    [&start, &*rest.concat()].concat()
}

/// An MP3 file with a title and these pictures.
fn song(version: u8, pictures: &[Vec<u8>]) -> Result<(tempfile::TempDir, PathBuf)> {
    let (dir, path) = fixture("mp3")?;
    let title = frame(*b"TIT2", 0, b"\0Old");
    let frames = pictures.iter().map(|body| frame(*b"APIC", 0, body));
    let frames: Vec<_> = [title].into_iter().chain(frames).collect();
    seed_tag(&path, &tag(version, 0, &frames.concat()))?;
    Ok((dir, path))
}

/// Repair all pictures of a file.
fn repair(path: &Path) -> Result<Metadata> {
    let after = stored(path, Location::Id3)?;
    let after = after.iter().map(Picture::repaired).collect();
    set(path, Location::Id3, after)
}

#[test]
fn damaged_pictures_are_read_and_repaired() -> Result<()> {
    for version in [3, 4] {
        for (moved, description) in MOVED {
            for (mime, start) in FORMATS {
                let bytes = bytes(start, 40);
                let damaged = apic(0, mime, FRONT, &[b"\0", moved, &bytes]);
                let (_dir, path) = song(version, std::slice::from_ref(&damaged))?;
                let case = format!("ID3v2.{version}, {mime}, “{description}”");

                let (first, data) = crate::tags::first_picture(&path)?.unwrap();
                assert!(first.is_damaged(), "{case}");
                assert_eq!(first.description, description, "{case}");
                assert_eq!(
                    first.repaired().about() + ", damaged by Windows",
                    first.about()
                );
                assert_eq!(data, bytes, "{case}");
                assert_eq!(crate::tags::picture(&path)?.unwrap(), bytes, "{case}");
                assert_eq!(stored(&path, Location::Id3)?, [first], "{case}");
                // The library reads nothing but the start of the frame.
                assert_eq!(summary(&path)?.tags.picture_text(), "Cover (front)");

                write(&path, &edit(Title, "New"))?;
                let file = fs::read(&path)?;
                assert!(contains(&file, &damaged), "{case}: a save leaves it alone");

                repair(&path)?;
                let found = stored(&path, Location::Id3)?;
                assert_eq!(found, [new_of(&bytes, mime, description)], "{case}");
                assert!(!contains(&fs::read(&path)?, &damaged), "{case}");
            }
        }
    }
    Ok(())
}

/// A picture as a file has it.
fn new_of(bytes: &[u8], mime: &str, description: &str) -> Picture {
    Picture::new(FRONT, description, Some(mime), bytes)
}

/// The frame is the same as if the app had written it in the first place.
#[test]
fn a_repaired_frame_is_as_windows_keeps_it() -> Result<()> {
    let picture = jpeg(40);
    for (moved, start) in [
        (&b"\0"[..], &b"\0image/jpeg\0\x03\0"[..]),
        (b"Back\0", b"\0image/jpeg\0\x03Back\0"),
        (
            b"Zweite \xe4\0",
            b"\x01image/jpeg\0\x03\xff\xfeZ\0w\0e\0i\0t\0e\0 \0\xe4\0\0\0",
        ),
    ] {
        let damaged = apic(0, "image/jpeg", FRONT, &[b"\0", moved, &picture]);
        let (_dir, path) = song(4, &[damaged])?;
        repair(&path)?;
        let file = fs::read(&path)?;
        assert!(contains(&file, &[start, &picture].concat()), "{moved:?}");
    }
    Ok(())
}

#[test]
fn a_repair_leaves_the_other_pictures_of_the_file_alone() -> Result<()> {
    let [one, two] = [jpeg(40), png(40)];
    let whole = apic(3, "image/jpg", BACK, &[b"Tray\0", &one]);
    let pictures = [
        apic(0, "image/jpeg", FRONT, &[b"\0\0", &one]),
        whole.clone(),
        apic(0, "image/png", BACK, &[b"\0\0", &two]),
    ];
    let (_dir, path) = song(4, &pictures)?;
    let found = stored(&path, Location::Id3)?;
    let damaged: Vec<_> = found.iter().map(Picture::is_damaged).collect();
    assert_eq!(damaged, [true, false, true]);
    repair(&path)?;
    let after = stored(&path, Location::Id3)?;
    assert!(!after.iter().any(Picture::is_damaged));
    let digests = |list: &[Picture]| list.iter().map(Picture::digest).collect::<Vec<_>>();
    assert_eq!(digests(&after), digests(&found));
    assert!(contains(&fs::read(&path)?, &whole));

    // It also works for one of them, and together with other changes.
    let (_dir, path) = song(4, &pictures)?;
    let mut after = found.clone();
    after[2] = after[2].described(Kind::OTHER, "Label");
    set(&path, Location::Id3, after)?;
    let found = stored(&path, Location::Id3)?;
    let damaged: Vec<_> = found.iter().map(Picture::is_damaged).collect();
    assert_eq!(damaged, [true, false, false]);
    assert_eq!(found[2].name(), "Other “Label”");
    Ok(())
}

/// Some programs only keep one of several pictures with the same description.
#[test]
fn a_new_picture_gets_another_description_than_a_damaged_one_has_in_the_file() -> Result<()> {
    let front = apic(0, "image/jpeg", FRONT, &[b"\0Original\0", &jpeg(40)]);
    for (description, expected) in [("", "Cover (back)"), ("Original", "Original")] {
        let (_dir, path) = song(4, std::slice::from_ref(&front))?;
        let mut after = stored(&path, Location::Id3)?;
        after.push(
            Picture::with(&png(40))
                .unwrap()
                .described(BACK, description),
        );
        set(&path, Location::Id3, after)?;
        let found = stored(&path, Location::Id3)?;
        assert!(found[0].is_damaged());
        assert!(contains(&fs::read(&path)?, &front));
        assert_eq!(found[1].description, expected);
    }
    Ok(())
}

/// Descriptions of any length move, and most programs do not mind the limit.
#[test]
fn a_long_description_comes_back() -> Result<()> {
    use lofty::id3::v2::{AttachedPictureFrame, Frame, Id3v2Tag};

    let text = "Обложка ".repeat(30);
    for (text, is_read) in [(text.clone(), true), (text.repeat(3), false)] {
        let (_dir, path) = fixture("mp3")?;
        let picture = [text.as_bytes(), b"\0", &jpeg(300)].concat();
        let picture = lofty::picture::Picture::unchecked(picture).build();
        let picture = AttachedPictureFrame::new(lofty::TextEncoding::Latin1, picture);
        let mut id3 = Id3v2Tag::new();
        id3.insert(Frame::Picture(picture));
        id3.save_to_path(&path, WriteOptions::new())?;
        let found = stored(&path, Location::Id3)?;
        assert_eq!(found[0].is_damaged(), is_read);
        if is_read {
            repair(&path)?;
            assert_eq!(stored(&path, Location::Id3)?[0].description, text);
        }
    }
    Ok(())
}

#[test]
fn other_frames_are_not_taken_for_damaged_ones() -> Result<()> {
    let picture = jpeg(40);
    for (encoding, rest) in [
        // Whole ones.
        (0, [b"\0".as_slice(), &picture]),
        (3, [b"\0", &picture]),
        // The description is in its place.
        (0, [b"Tray\0", b"\0\xff\xd8\xff"]),
        // Windows writes Latin-1.
        (3, [b"\0", b"\0\xff\xd8\xff"]),
        (1, [b"\xff\xfe\0\0", b"\0\xff\xd8\xff"]),
        // No picture comes after the first zero byte.
        (0, [b"\0", b"\0\0\xff\xd8\xff"]),
        (0, [b"\0", b"Tray\0Tray"]),
        (0, [b"\0", b"Tray\xff\xd8\xff"]),
        (0, [b"\0", b""]),
    ] {
        let (_dir, path) = song(4, &[apic(encoding, "image/jpeg", FRONT, &rest)])?;
        let (first, data) = crate::tags::first_picture(&path)?.unwrap();
        assert!(!first.is_damaged(), "{rest:?}");
        assert_eq!(data, rest[1]);
    }
    Ok(())
}
