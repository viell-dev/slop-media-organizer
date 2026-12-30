//! What a save does with each kind of metadata and each key.

use super::{fields::FORMATS, *};
use crate::tags::{
    self,
    Field::{self, Bpm, Mood},
    Found, Kept, KeptValue, NativeKey, Plan, SaveChange,
};
use lofty::{
    ape::{ApeItem, ApeTag},
    config::WriteOptions,
    file::AudioFile,
    mpeg::MpegFile,
    tag::{ItemValue, TagExt},
};

/// An `ID3v1` tag with odd padding, which an edit of another field has to keep.
pub(super) fn legacy(title: &str, artist: &str, comment: &str, track: u8) -> Vec<u8> {
    let mut tag = b"TAG".to_vec();
    for (text, end) in [
        (title, 33),
        (artist, 63),
        ("Old album", 93),
        ("1999", 97),
        (comment, 127),
    ] {
        tag.extend(text.as_bytes());
        tag.resize(end, b' ');
    }
    if track != 0 {
        tag[125..].copy_from_slice(&[0, track]);
    }
    tag.push(17);
    tag
}

fn add_legacy(path: &Path, tag: &[u8]) -> Result<()> {
    Ok(fs::write(path, [&fs::read(path)?, tag].concat())?)
}

fn add_ape(path: &Path, items: &[(&str, &str)]) -> Result<()> {
    let mut tag = ApeTag::new();
    for (key, text) in items {
        tag.insert(ApeItem::new(
            (*key).to_owned(),
            ItemValue::Text((*text).to_owned()),
        )?);
    }
    let cover = ItemValue::Binary(vec![0xff, 0xd8, 0xff]);
    tag.insert(ApeItem::new("Cover Art (Front)".to_owned(), cover)?);
    Ok(tag.save_to_path(path, WriteOptions::new())?)
}

fn choices(format: Format, choices: &[(Location, Use)]) -> Custom {
    settings(|rules| {
        for &(location, usage) in choices {
            rules.choose(format, location, usage);
        }
    })
}

fn mp3(path: &Path, choices_for_mp3: &[(Location, Use)]) -> Result<Metadata> {
    Ok(tags::read(path, &choices(Format::Mp3, choices_for_mp3))?)
}

fn found(tag: TagKind, name: &str, value: &str) -> Found {
    Found {
        tag,
        field: Field::ALL
            .into_iter()
            .find(|field| field.english_name() == name),
        name: name.into(),
        values: texts(&[value]),
    }
}

fn texts(values: &[&str]) -> Vec<String> {
    values.iter().map(|&value| value.to_owned()).collect()
}

/// An MP3 file with three tags.
fn three(path: &Path) -> Result<()> {
    let frames = [
        frame(*b"TIT2", 0, b"\x03Old"),
        frame(*b"TPE1", 0, b"\x03Artist"),
        frame(*b"TRCK", 0, b"\x033/12"),
    ];
    seed_frames(path, 4, &frames)?;
    add_ape(
        path,
        &[
            ("Title", "Old"),
            ("Artist", "Somebody"),
            ("Track", "3/12"),
            ("Extra", "keep"),
        ],
    )?;
    add_legacy(path, &legacy("Old", "Somebody", "Comment", 3))
}

#[test]
fn others_are_written_after_long_padding() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    three(&path)?;
    // Lofty's probe gives up on a second tag and on long padding.
    let start = |title: &[u8]| tag(4, 0, &frame(*b"TIT2", 0, title));
    let start = [start(b"\x03One"), start(b"\x03Old"), vec![0; 3000]].concat();
    let file = [&start, payload("mp3", &fs::read(&path)?)].concat();
    fs::write(&path, file)?;
    let after = change(&read(&path)?, &edit(Title, "New"))?.save(&path)?;
    for at in [Location::Ape, Location::Id3v1] {
        assert_eq!(items(&after, at).get("Title"), ["New"]);
    }
    Ok(())
}

#[test]
fn read_only_metadata_survives_byte_for_byte() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    three(&path)?;
    let before = fs::read(&path)?;
    let data = mp3(
        &path,
        &[(Location::Ape, Use::Read), (Location::Id3v1, Use::Ignore)],
    )?;
    let after = change(&data, &edit(Title, "New"))?.save(&path)?;
    assert_eq!(after.fields[&Title], ["New"]);
    assert!(fs::read(path)?.ends_with(payload("mp3", &before)));
    Ok(())
}

#[test]
fn an_edit_reaches_the_tags_that_are_there() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let audio = fs::read(&path)?;
    three(&path)?;
    let before = fs::read(&path)?;
    let data = read(&path)?;
    let edits = Fields::from([
        (Title, texts(&["New"])),
        (TrackTotal, texts(&["13"])),
        (Composer, texts(&["One", "Two"])),
        (TitleSort, texts(&["New, The"])),
    ]);
    let (preview, after) = preview_save(&path, &data, &edits)?;
    assert!(preview.other.contains(&field_change(
        TagKind::Ape,
        Some(Field::Artist),
        "Artist",
        &["Somebody"],
        &["Artist"]
    )));
    assert!(
        !has_key(&preview, "TRCK"),
        "only the total changed, as entered"
    );
    // Nothing is added to a tag that is only updated.
    let kept = [
        ("Artist", vec!["Artist"]),
        ("Cover Art (Front)", vec!["Cover (front)"]),
        ("Extra", vec!["keep"]),
        ("Title", vec!["New"]),
        ("Track", vec!["3/13"]),
    ];
    assert_eq!(
        items(&after, Location::Ape).iter().collect::<Vec<_>>(),
        kept
    );
    let file = MpegFile::read_from(
        &mut fs::File::open(&path)?,
        lofty::config::ParseOptions::new(),
    )?;
    for title in [
        file.id3v2().unwrap().title(),
        file.ape().unwrap().title(),
        file.id3v1().unwrap().title(),
    ] {
        assert_eq!(title.as_deref(), Some("New"));
    }
    assert_eq!(
        file.ape()
            .unwrap()
            .get("Track")
            .unwrap()
            .text_values()
            .unwrap()
            .collect::<Vec<_>>(),
        ["3/13"]
    );
    let bytes = fs::read(&path)?;
    assert!(contains(&bytes, b"Cover Art (Front)\0\xff\xd8\xff"));
    // The title and the conflicting artist change. The rest keeps its padding.
    let (was, is) = (
        before.last_chunk::<128>().unwrap(),
        bytes.last_chunk::<128>().unwrap(),
    );
    assert_eq!(is[..6], *b"TAGNew");
    assert_eq!(is[6..33], [0; 27]);
    assert_eq!(&is[33..39], b"Artist");
    assert_eq!(is[39..63], [0; 24]);
    assert_eq!(is[63..], was[63..]);
    assert!(contains(&bytes, payload("mp3", &audio)));

    // Clearing goes through as well.
    let after = change(&after, &Fields::from([(Title, Vec::new())]))?.save(&path)?;
    assert!(!after.fields.contains_key(&Title));
    assert!(!items(&after, Location::Ape).contains("Title"));
    assert!(!items(&after, Location::Id3v1).contains("Title"));
    Ok(())
}

#[test]
fn missing_tags_are_added_with_everything_they_hold() -> Result<()> {
    let frames = [
        frame(*b"TIT2", 0, b"\x03Old"),
        frame(*b"TPE1", 0, b"\x03One\0Two"),
        frame(*b"TRCK", 0, b"\x033/12"),
        frame(*b"TDRC", 0, b"\x032004-06-05"),
        frame(*b"TCON", 0, b"\x03(17)"),
    ];
    let id3 = tag(4, 0, &frames.concat());
    for (ext, added) in [
        ("mp3", &[TagKind::Ape, TagKind::Id3v1][..]),
        ("wav", &[TagKind::Riff]),
        ("aiff", &[TagKind::Aiff]),
        ("dff", &[TagKind::Dsdiff]),
        ("wv", &[]),
        ("flac", &[]),
        ("m4a", &[]),
        ("mka", &[]),
    ] {
        let (_dir, path) = fixture(ext)?;
        let audio = payload(ext, &fs::read(&path)?).to_vec();
        match ext {
            "mp3" => seed_tag(&path, &id3)?,
            "wav" | "aiff" | "dff" => append_chunk(&path, *b"ID3 ", &id3)?,
            _ => {
                let fields = read_fields(&frames)?;
                super::write(&path, &fields)?;
            }
        }
        let data = read(&path)?;
        let custom = |usage| {
            settings(|rules| {
                for kind in added {
                    rules.choose(data.format, kind.location(), usage);
                }
            })
        };
        let before = tags::read(&path, &custom(Use::Update))?;
        let after = change(&before, &edit(Album, "Album"))?.save(&path)?;
        assert!(
            added
                .iter()
                .all(|kind| after.tags.get(kind.location()).is_none())
        );
        let data = tags::read(&path, &custom(Use::Write))?;
        let (preview, after) = preview_save(&path, &data, &edit(Title, "New"))?;
        let text = |kind: TagKind, key: &str| items(&after, kind.location()).get(key).join("|");
        for &kind in added {
            assert!(preview.other.contains(&SaveChange::Add(kind)));
            let (title, artist) = match kind {
                TagKind::Riff => ("INAM", "IART"),
                TagKind::Aiff => ("NAME", "AUTH"),
                TagKind::Dsdiff => ("DITI", "DIAR"),
                _ => ("Title", "Artist"),
            };
            assert_eq!(text(kind, title), "New", "{ext}");
            let artists = if kind == TagKind::Ape {
                "One|Two"
            } else {
                "One; Two"
            };
            assert_eq!(text(kind, artist), artists, "{ext}");
        }
        match ext {
            "mp3" => {
                assert!(!has_key(&preview, "Track"), "the pair moves unchanged");
                assert_eq!(text(TagKind::Ape, "Year"), "2004-06-05");
                assert_eq!(text(TagKind::Id3v1, "Year"), "2004");
                assert_eq!(text(TagKind::Id3v1, "Track"), "3");
                assert_eq!(text(TagKind::Id3v1, "Genre"), "Rock");
                assert_eq!(text(TagKind::Id3v1, "Album"), "Album");
            }
            "wav" => assert_eq!(text(TagKind::Riff, "ICRD"), "2004-06-05"),
            _ => {}
        }
        let bytes = fs::read(&path)?;
        if ext == "mp3" {
            assert!(contains(&bytes, &audio));
        } else {
            assert_eq!(payload(ext, &bytes), audio, "{ext}");
        }
        let decoded = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&path)
            .args(["-f", "null", "-"])
            .output()?;
        let clean = decoded.status.success() && decoded.stderr.is_empty();
        assert!(clean, "{ext}");
        // The edits of a file without any other tag can leave nothing to add.
        let cleared = after
            .fields
            .keys()
            .map(|&field| (field, Vec::new()))
            .collect();
        let cleared = change(&after, &cleared)?.save(&path)?;
        assert!(
            cleared.tags.iter().all(|(_, items)| items.is_empty()),
            "{ext}"
        );
    }
    Ok(())
}

/// The fields that these frames have.
fn read_fields(frames: &[Vec<u8>]) -> Result<Fields> {
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 4, frames)?;
    Ok(read(&path)?.fields)
}

#[test]
fn what_does_not_fit_is_shortened() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 4, &[frame(*b"TIT2", 0, b"\x03Old")])?;
    add_legacy(
        &path,
        &legacy("Old", "Artist", "A comment that takes 30 chars.", 0),
    )?;
    let long = "A title that is longer than thirty characters";
    let edits = [
        (Title, long),
        (Artist, "Don\u{2019}t"),
        (Album, "\u{65e5}\u{672c}"),
        (Genre, "Chamber Folk"),
        (TrackNumber, "7"),
        (Composer, long),
    ];
    let edits = edits.map(|(field, value)| (field, texts(&[value]))).into();
    let data = mp3(&path, &[(Location::Id3v1, Use::Write)])?;
    let (preview, after) = preview_save(&path, &data, &edits)?;
    assert!(preview.other.contains(&field_change(
        TagKind::Id3v1,
        Some(Field::Title),
        "Title",
        &["Old"],
        &["A title that is longer than th"]
    )));
    assert!(!has_key(&preview, "TIT2"));
    assert_eq!(after.fields[&Title], [long]);
    let stored = items(&after, Location::Id3v1);
    assert_eq!(stored.get("Title"), ["A title that is longer than th"]);
    assert_eq!(stored.get("Track"), ["7"]);
    assert_eq!(stored.get("Comment"), ["A comment that takes 30 char"]);
    assert!(!stored.contains("Album") && !stored.contains("Genre"));
    Ok(())
}

#[test]
fn values_that_differ_are_replaced() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    three(&path)?;
    let data = read(&path)?;
    let edits = || {
        Fields::from([
            (Artist, texts(&["New"])),
            (Title, Vec::new()),
            (Album, Vec::new()),
        ])
    };
    let pending = change(&data, &edits())?;
    // Another program changes one of them in the meantime.
    let bytes = fs::read(&path)?;
    let mut changed = bytes.clone();
    let end = changed.len();
    changed[end - 128..].copy_from_slice(&legacy("Other", "Somebody", "Comment", 3));
    fs::write(&path, &changed)?;
    assert!(matches!(pending.save(&path), Err(Error::TagsChanged)));
    assert_eq!(fs::read(&path)?, changed);
    // After a fresh read the user can leave that tag alone.
    let data = mp3(&path, &[(Location::Id3v1, Use::Ignore)])?;
    let after = change(&data, &edits())?.save(&path)?;
    assert_eq!(items(&after, Location::Id3v1).get("Title"), ["Other"]);
    assert_eq!(items(&after, Location::Ape).get("Artist"), ["New"]);
    Ok(())
}

/// A number and its total are one item of an APE tag, so an edit of one writes both.
#[test]
fn a_total_that_only_another_tag_has_stays_with_its_number() -> Result<()> {
    for (edits, expected) in [
        (edit(TrackNumber, "4"), &["4/12"][..]),
        (edit(TrackTotal, "13"), &["3/13"]),
        (Fields::from([(TrackTotal, Vec::new())]), &["3"]),
        // It has no place without the number.
        (Fields::from([(TrackNumber, Vec::new())]), &[]),
    ] {
        for mode in [Use::Update, Use::Write] {
            let (_dir, path) = fixture("mp3")?;
            seed_frames(
                &path,
                4,
                &[frame(*b"TRCK", 0, b"\x033"), frame(*b"TIT2", 0, b"\x03Old")],
            )?;
            add_ape(&path, &[("Title", "Old"), ("Track", "3/12")])?;
            let data = mp3(&path, &[(Location::Ape, mode)])?;
            assert_eq!(data.fields[&TrackTotal], ["12"]);
            let after = change(&data, &edits)?.save(&path)?;
            assert_eq!(items(&after, Location::Ape).get("Track"), expected);
        }
    }
    Ok(())
}

#[test]
fn a_new_tag_has_the_chosen_version() -> Result<()> {
    for v3 in [false, true] {
        for with_legacy in [false, true] {
            let (_dir, path) = fixture("mp3")?;
            // The fixture has a tag of its own.
            let audio = payload("mp3", &fs::read(&path)?).to_vec();
            fs::write(&path, &audio)?;
            if with_legacy {
                add_legacy(&path, &legacy("Legacy", "Somebody", "Comment", 3))?;
            }
            let custom =
                settings(|rules| rules.id3 = if v3 { Id3Version::V3 } else { Id3Version::V4 });
            let data = tags::read(&path, &custom)?;
            assert!(data.tags.get(Location::Id3).is_none());
            let kind = if v3 { TagKind::Id3v23 } else { TagKind::Id3v24 };
            if v3 {
                assert!(matches!(
                    plan(&data, &edit(ReleaseDate, "2004-06"), None),
                    Err(Error::InvalidValue {
                        field: ReleaseDate,
                        ..
                    })
                ));
            }
            let edits = [
                (Artist, "Bj\u{f6}rk"),
                (ReleaseDate, "2004-06-05"),
                (Mood, "Calm"),
                (TitleSort, "Sort"),
                (Field::ReleaseDate, "2004-06-06"),
                (Field::CatalogNumber, "CN-1"),
                (Field::OriginalDate, "1999"),
            ];
            let edits: Fields = edits.map(|(field, value)| (field, texts(&[value]))).into();
            let after = change(&data, &edits)?.save(&path)?;
            assert_eq!(after.tags.get(Location::Id3).unwrap().0, kind);
            let mut expected = data.fields.clone();
            expected.extend(edits);
            assert_eq!(after.fields, expected);
            assert_eq!(after.fields.contains_key(&Title), with_legacy);
            let bytes = fs::read(&path)?;
            assert_eq!(bytes[..4], *(if v3 { b"ID3\x03" } else { b"ID3\x04" }));
            assert!(contains(&bytes, &audio));
            let again = tags::read(&path, &same_version())?;
            let saved = change(&again, &edit(Title, "Again"))?.save(&path)?;
            assert_eq!(saved.tags.get(Location::Id3).unwrap().0, kind);
            assert_eq!(fs::read(&path)?[..4], bytes[..4]);
            if v3 {
                assert!(contains(&bytes, b"TYER") && contains(&bytes, b"TDAT"));
            }
        }
    }
    Ok(())
}

#[test]
fn other_tags_are_removed() -> Result<()> {
    let both = [(Location::Ape, Use::Remove), (Location::Id3v1, Use::Remove)];
    let (_dir, path) = fixture("mp3")?;
    let audio = payload("mp3", &fs::read(&path)?).to_vec();
    three(&path)?;
    let data = mp3(&path, &both)?;
    for (kind, other) in [
        (Location::Ape, Location::Id3v1),
        (Location::Id3v1, Location::Ape),
    ] {
        let (_dir, path) = fixture("mp3")?;
        three(&path)?;
        let before = mp3(&path, &[(kind, Use::Remove), (other, Use::Read)])?;
        let after = change(&before, &edit(Title, "New"))?.save(&path)?;
        assert_eq!(after.fields[&Title], ["New"]);
        assert!(after.tags.get(kind).is_none());
        assert_eq!(items(&read(&path)?, other), items(&data, other));
    }
    // Another artist than the shown one is no loss.
    let expected = [
        found(TagKind::Ape, "Pictures", "Cover (front)"),
        found(TagKind::Ape, "Extra", "keep"),
        found(TagKind::Id3v1, "Album", "Old album"),
        found(TagKind::Id3v1, "Comment", "Comment"),
        found(TagKind::Id3v1, "Genre", "Rock"),
        found(TagKind::Id3v1, "Release date", "1999"),
    ];
    let edits = edit(Title, "New");
    let planned = plan(&data, &edits, None)?;
    assert_eq!(planned.lost, expected);
    // Neither is a value that the edit replaces or clears.
    let edits = Fields::from([
        (Title, Vec::new()),
        (Album, texts(&["New"])),
        (Genre, texts(&["Pop"])),
    ]);
    let losses = plan(&data, &edits, None)?.lost;
    let names = losses
        .iter()
        .map(|found| found.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(names, ["Pictures", "Extra", "Comment", "Release date"]);
    let after = change(&data, &edit(Title, "New"))?.save(&path)?;
    assert_eq!(after.tags.iter().len(), 1);
    assert_eq!(after.fields[&TrackTotal], ["12"]);
    // Nothing is left behind the audio, and a second time there is nothing to do.
    assert!(fs::read(&path)?.ends_with(&audio));
    let newer = edit(Title, "Newer");
    assert_eq!(plan(&after, &newer, None)?.lost, []);
    let after = change(&after, &newer)?.save(&path)?;
    assert_eq!(after.tags.iter().len(), 1);
    assert!(fs::read(&path)?.ends_with(&audio));

    for (ext, kind, chunks) in [
        (
            "wav",
            TagKind::Riff,
            vec![(
                *b"LIST",
                b"INFOINAM\x04\0\0\0Old\0inam\x04\0\0\0Alt\0ISBJ\x04\0\0\0Ada\0".to_vec(),
            )],
        ),
        (
            "aiff",
            TagKind::Aiff,
            vec![(*b"NAME", b"Old ".to_vec()), (*b"ANNO", b"Note".to_vec())],
        ),
    ] {
        let (_dir, path) = fixture(ext)?;
        let before = fs::read(&path)?;
        append_chunk(&path, *b"ID3 ", &tag(4, 0, &frame(*b"TIT2", 0, b"\x03Old")))?;
        for (id, content) in chunks {
            append_chunk(&path, id, &content)?;
        }
        let data = tags::read(
            &path,
            &choices(read(&path)?.format, &[(kind.location(), Use::Remove)]),
        )?;
        assert!(data.tags.get(kind.location()).is_some(), "{ext}");
        let edits = edit(Artist, "New");
        let (name, value) = if ext == "wav" {
            ("ISBJ", "Ada")
        } else {
            ("Comment", "Note")
        };
        assert_eq!(plan(&data, &edits, None)?.lost, [found(kind, name, value)]);
        let after = change(&data, &edits)?.save(&path)?;
        assert_eq!(after.tags.iter().len(), 1, "{ext}");
        assert_eq!(after.fields[&Title], ["Old"], "{ext}");
        assert_eq!(after.fields[&Artist], ["New"], "{ext}");
        let file = fs::read(&path)?;
        assert!(!contains(&file, b"Ada") && !contains(&file, b"Note"));
        assert_eq!(payload(ext, &file), payload(ext, &before), "{ext}");
    }
    Ok(())
}

#[test]
fn only_values_without_another_copy_are_lost() -> Result<()> {
    let long = "A title that is longer than thirty characters";
    let gain = "-6.54 dB";
    let (_dir, path) = fixture("mp3")?;
    let frames = [
        frame(*b"TIT2", 0, &[b"\x03", long.as_bytes()].concat()),
        frame(*b"TPE1", 0, b"\x03One\0Two"),
        frame(*b"TALB", 0, b"\x03Album"),
        frame(*b"TRCK", 0, b"\x033/12"),
        frame(*b"TDRC", 0, b"\x031999-05-03"),
        frame(
            *b"TXXX",
            0,
            &[b"\x03replaygain_track_gain\0", gain.as_bytes()].concat(),
        ),
        frame(*b"TXXX", 0, b"\x03Rating\x005"),
    ];
    seed_frames(&path, 4, &frames)?;
    add_ape(
        &path,
        &[
            ("Title", long),
            ("Artist", "One\0Two"),
            ("Album", "Other album"),
            ("Track", "3/13"),
            ("Year", "1999"),
            ("REPLAYGAIN_TRACK_GAIN", gain),
            ("Rating", "4"),
            ("Blank", ""),
        ],
    )?;
    add_legacy(&path, &{
        let mut tag = legacy(&long[..30], "One; Two", "", 3);
        // The same album and year, and no genre.
        tag[63..93].copy_from_slice(format!("{:<30}", "Album").as_bytes());
        tag[127] = 255;
        tag
    })?;
    let data = mp3(
        &path,
        &[(Location::Ape, Use::Remove), (Location::Id3v1, Use::Remove)],
    )?;
    let edits = Fields::from([
        (Title, texts(&["New"])),
        (Artist, Vec::new()),
        // Another tag can have this already.
        (Album, texts(&["Other album"])),
        (TrackNumber, texts(&["4"])),
    ]);
    // The rating is in a field that the app ignores.
    let lost = [("Pictures", "Cover (front)"), ("Rating", "4")];
    let lost = lost.map(|(name, value)| found(TagKind::Ape, name, value));
    assert_eq!(plan(&data, &edits, None)?.lost, lost);
    let pending = change(&data, &edits)?;
    // A change of the tag that is to be removed makes the list outdated.
    let bytes = fs::read(&path)?;
    let mut changed = bytes.clone();
    let at = changed.windows(8).position(|key| key == b"Rating\x004");
    changed[at.unwrap() + 7] = b'3';
    fs::write(&path, &changed)?;
    assert!(matches!(pending.save(&path), Err(Error::TagsChanged)));
    assert!(fs::read(&path)? == changed);
    fs::write(&path, &bytes)?;
    assert_eq!(pending.save(&path)?.tags.iter().len(), 1);
    Ok(())
}

/// Some programs add a tag behind an old one, which is then read and saved as a part of it.
#[test]
fn old_tags_in_a_row_are_one() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 4, &[frame(*b"TIT2", 0, b"\x03Old")])?;
    let audio = payload("mp3", &fs::read(&path)?).to_vec();
    add_ape(&path, &[("Title", "Old")])?;
    let start = fs::read(&path)?;
    let tags = [
        legacy("Oldest", "Artist", "Hidden", 0),
        legacy("Older", "Artist", "", 7),
        legacy("Old", "Artist", "", 0),
    ];
    let tagged = [&start[..], &tags.concat()].concat();
    fs::write(&path, &tagged)?;
    let data = read(&path)?;
    assert_eq!(data.tags.iter().len(), 3);
    let legacy = items(&data, Location::Id3v1);
    assert_eq!(legacy.get("Title"), ["Old"]);
    assert_eq!(legacy.get("Comment"), ["Hidden"]);
    assert_eq!(legacy.get("Track"), ["7"]);

    let data = mp3(&path, &[(Location::Id3v1, Use::Remove)])?;
    let planned = plan(&data, &edit(Title, "New"), None)?;
    assert!(
        planned
            .lost
            .contains(&found(TagKind::Id3v1, "Comment", "Hidden"))
    );
    let after = Change::new(&data, planned).save(&path)?;
    assert!(after.tags.get(Location::Id3v1).is_none());
    assert!(fs::read(&path)?.ends_with(&start[start.len() - 32..]));

    // What is cleared does not come back from an earlier one.
    fs::write(&path, &tagged)?;
    let clear = Fields::from([(Comment, Vec::new())]);
    let after = change(&read(&path)?, &clear)?.save(&path)?;
    let legacy = items(&after, Location::Id3v1);
    assert!(!legacy.contains("Comment"));
    assert_eq!(legacy.get("Track"), ["7"]);
    let data = mp3(
        &path,
        &[(Location::Ape, Use::Remove), (Location::Id3v1, Use::Remove)],
    )?;
    assert_eq!(
        change(&data, &edit(Title, "New"))?
            .save(&path)?
            .tags
            .iter()
            .len(),
        1
    );
    assert!(fs::read(&path)?.ends_with(&audio));
    Ok(())
}

/// A Lyrics3 tag is only found with the `ID3v1` tag behind it.
#[test]
fn lyrics_go_with_the_old_tag() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 4, &[frame(*b"TIT2", 0, b"\x03Old")])?;
    add_ape(&path, &[("Title", "Old")])?;
    let start = fs::read(&path)?;
    let tag = legacy("Old", "Artist", "", 0);
    for (lyrics, own) in [
        ("LYRICSBEGINLine\r\nLYRICSEND", vec![("Lyrics", "Line\r\n")]),
        ("LYRICSBEGININD0000200ETT00003Old000032LYRICS200", vec![]),
        (
            "LYRICSBEGINLYR00004LineINF00004RockAUT00003KimIMG00005a.jpg000059LYRICS200",
            vec![("IMG", "a.jpg"), ("INF", "Rock"), ("Lyrics", "Line")],
        ),
    ] {
        fs::write(&path, [&start[..], lyrics.as_bytes(), &tag].concat())?;
        let data = mp3(&path, &[(Location::Id3v1, Use::Remove)])?;
        let mut expected: Vec<_> = own
            .into_iter()
            .map(|(key, value)| found(TagKind::Lyrics3, key, value))
            .collect();
        expected.extend(
            [
                ("Album", "Old album"),
                ("Artist", "Artist"),
                ("Genre", "Rock"),
                ("Release date", "1999"),
            ]
            .map(|(key, value)| found(TagKind::Id3v1, key, value)),
        );
        let planned = plan(&data, &edit(Title, "New"), None)?;
        assert_eq!(planned.lost, expected, "{lyrics}");
        let inside = plan(&data, &edit(Title, "New"), Some(&Kept::default()))?;
        assert_eq!(inside.lost, expected, "{lyrics}");
        let after = Change::new(&data, planned).save(&path)?;
        assert!(after.tags.get(Location::Lyrics3).is_none());
        assert!(after.tags.get(Location::Id3v1).is_none());
        assert!(!contains(&fs::read(&path)?, b"LYRICSBEGIN"));
        assert!(after.tags.get(Location::Ape).is_some());
        fs::write(&path, [&start[..], lyrics.as_bytes(), &tag].concat())?;
        change(&read(&path)?, &edit(Title, "Newer"))?.save(&path)?;
        assert!(contains(&fs::read(&path)?, lyrics.as_bytes()));
    }
    Ok(())
}

#[test]
fn text_in_an_ape_tag_is_not_taken_for_an_old_tag() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 4, &[frame(*b"TIT2", 0, b"\x03Old")])?;
    let audio = payload("mp3", &fs::read(&path)?).to_vec();
    // It is followed by the cover and the footer.
    add_ape(&path, &[("Comment", &format!("TAG{}", "x".repeat(64)))])?;
    let file = fs::read(&path)?;
    assert!(file[file.len() - 128..].starts_with(b"TAG"));
    let data = mp3(&path, &[(Location::Id3v1, Use::Remove)])?;
    assert!(data.tags.get(Location::Id3v1).is_none());
    let after = change(&data, &edit(Title, "New"))?.save(&path)?;
    assert_eq!(
        items(&after, Location::Ape).get("Comment"),
        items(&data, Location::Ape).get("Comment")
    );
    let data = mp3(&path, &[(Location::Ape, Use::Remove)])?;
    let after = change(&data, &edit(Title, "Newer"))?.save(&path)?;
    assert!(after.tags.get(Location::Ape).is_none() && fs::read(&path)?.ends_with(&audio));
    Ok(())
}

fn refuses(path: &Path, edits: &Fields, at: Location, usage: Use, reason: &str) -> Result<()> {
    let before = fs::read(path)?;
    let format = read(path)?.format;
    let using = |usage| tags::read(path, &choices(format, &[(at, usage)]));
    let pending = change(&using(usage)?, edits)?;
    let error = pending
        .save(path)
        .err()
        .unwrap_or_else(|| panic!("{at:?} {usage:?} {reason}"))
        .to_string();
    assert!(error.contains(reason), "{error}");
    assert!(fs::read(path)? == before, "{reason}");
    let data = using(Use::Ignore)?;
    change(&data, edits)?.save(path)?;
    assert_eq!(using(Use::Ignore)?.tags.get(at), data.tags.get(at));
    fs::write(path, before)?;
    Ok(())
}

#[test]
fn a_tag_that_is_not_read_in_full_is_not_written() -> Result<()> {
    let title = || edit(Title, "New");
    let damaged = "the tag is damaged";
    for (case, reason) in [
        ("lost header", damaged),
        ("other header", damaged),
        ("uncounted item", damaged),
        ("missing item", "an invalid item size"),
        ("same key", "several items with the same key"),
        ("at the start", "the tag is at the start of the file"),
        ("read-only", "The APEv2 tag marks something as read-only"),
    ] {
        let (_dir, path) = fixture("mp3")?;
        seed_frames(&path, 4, &[frame(*b"TIT2", 0, b"\x03Old")])?;
        let file = fs::read(&path)?;
        let audio = payload("mp3", &file).to_vec();
        add_ape(&path, &[("Title", "Old"), ("Extra", "keep"), ("Extrb", "")])?;
        let mut ape = fs::read(&path)?.split_off(file.len());
        let footer = ape.len() - 32;
        let mut before_audio = Vec::new();
        match case {
            "lost header" => drop(ape.drain(..32)),
            "other header" => ape[12] ^= 1,
            "uncounted item" => ape[footer + 16] -= 1,
            "missing item" => ape[footer + 16] += 1,
            "same key" => {
                let key = ape.windows(5).position(|key| key == b"Extrb").unwrap();
                ape[key..key + 5].copy_from_slice(b"EXTRA");
            }
            "at the start" => before_audio = std::mem::take(&mut ape),
            _ => {
                for flags in [20, footer + 20] {
                    ape[flags] |= 1;
                }
            }
        }
        let id3 = &file[..file.len() - audio.len()];
        fs::write(&path, [id3, &before_audio, &audio, &ape].concat())?;
        // Nothing is read of a tag that ends too early. Another one must not go behind it.
        let found = read(&path)?.tags.get(Location::Ape).is_some();
        assert_eq!(found, case != "missing item", "{case}");
        refuses(&path, &title(), Location::Ape, Use::Write, reason)?;
        if found {
            refuses(&path, &title(), Location::Ape, Use::Remove, reason)?;
        }
        assert!(contains(&fs::read(&path)?, &audio));
    }

    // The same goes for the tag that is shown.
    let (_dir, path) = fixture("wv")?;
    super::write(&path, &edit(Title, "Old"))?;
    super::write(&path, &edit(Artist, "Somebody"))?;
    let mut file = fs::read(&path)?;
    let count = file.len() - 16;
    file[count] -= 1;
    fs::write(&path, &file)?;
    let change = change(&read(&path)?, &title())?;
    assert!(
        change
            .save(&path)
            .unwrap_err()
            .to_string()
            .contains(damaged)
    );
    assert!(fs::read(&path)? == file);
    Ok(())
}

#[test]
fn text_chunks_that_are_not_read_in_full_are_not_written() -> Result<()> {
    let id3 = tag(4, 0, &frame(*b"TIT2", 0, b"\x03Old"));
    let info = |title: &[u8; 4]| [b"INFOINAM\x04\0\0\0", &title[..]].concat();
    for (ext, kind, chunks, reason) in [
        (
            "aiff",
            TagKind::Aiff,
            [(*b"AUTH", b"One ".to_vec()), (*b"AUTH", b"Two ".to_vec())],
            "several text chunks of the same kind",
        ),
        (
            "aiff",
            TagKind::Aiff,
            // Two comments, of which it counts one.
            [
                (
                    *b"COMT",
                    b"\0\x01\0\0\0\x01\0\0\0\x04One \0\0\0\x02\0\0\0\x04Two ".to_vec(),
                ),
                (*b"ANNO", b"Note".to_vec()),
            ],
            "more than its comments",
        ),
        (
            "wav",
            TagKind::Riff,
            [(*b"LIST", info(b"One ")), (*b"LIST", info(b"Two "))],
            "several RIFF INFO lists",
        ),
    ] {
        let (_dir, path) = fixture(ext)?;
        append_chunk(&path, *b"ID3 ", &id3)?;
        for (id, content) in chunks {
            append_chunk(&path, id, &content)?;
        }
        for mode in [Use::Write, Use::Remove] {
            refuses(&path, &edit(Title, "New"), kind.location(), mode, reason)?;
        }
        let data = tags::read(
            &path,
            &choices(read(&path)?.format, &[(kind.location(), Use::Read)]),
        )?;
        change(&data, &edit(Mood, "Calm"))?.save(&path)?;
        let file = fs::read(&path)?;
        assert!(
            contains(&file, b"One ") && contains(&file, b"Two "),
            "{ext}"
        );
    }
    Ok(())
}

#[test]
fn a_comment_only_changes_for_a_new_track_number() -> Result<()> {
    let long = "Don\u{92}t cut this comment, never!";
    for (stored, edits, expected, comment) in [
        (0, edit(Title, "New"), Some("3"), &long[..29]),
        (3, edit(Title, "New"), Some("3"), &long[..29]),
        (0, edit(TrackTotal, "13"), Some("3"), &long[..29]),
        (0, edit(TrackNumber, "300"), None, long),
        (3, edit(TrackNumber, "4"), Some("4"), &long[..29]),
        (3, edit(TrackNumber, "300"), None, &long[..29]),
        (0, edit(TrackNumber, "4"), Some("4"), &long[..29]),
    ] {
        let (_dir, path) = fixture("mp3")?;
        seed_frames(&path, 4, &[frame(*b"TRCK", 0, b"\x033/12")])?;
        let mut tag = legacy("Title", "Artist", "", 0);
        for (byte, character) in tag[97..].iter_mut().zip(long.chars()) {
            *byte = u8::try_from(character)?;
        }
        if stored != 0 {
            tag[125..127].copy_from_slice(&[0, stored]);
        }
        add_legacy(&path, &tag)?;
        let before = fs::read(&path)?;
        let data = mp3(&path, &[(Location::Id3v1, Use::Write)])?;
        let after = change(&data, &edits)?.save(&path)?;
        let stored_now = &items(&after, Location::Id3v1);
        let text = |key| stored_now.get(key).first().copied();
        assert_eq!(text("Track"), expected);
        assert_eq!(text("Comment"), Some(comment));
        // The bytes are those that were there, whatever encoding they are in.
        let file = fs::read(&path)?;
        let [before, after] = [&before, &file].map(|file| &file[file.len() - 128..][97..125]);
        assert_eq!(before, after);
    }
    Ok(())
}

#[test]
fn a_tag_that_would_hold_nothing_is_not_added() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let always = choices(Format::Mp3, &[(Location::Id3v1, Use::Write)]);
    let name = "\u{65e5}\u{672c}";
    let pending = change(&tags::read(&path, &always)?, &edit(Title, name))?;
    let after = pending.save(&path)?;
    assert_eq!(after.fields[&Title], [name]);
    assert_eq!(after.tags.iter().len(), 1);
    // A tag without a title stays as it is.
    add_legacy(&path, &legacy("", "Artist", "", 0))?;
    let data = tags::read(&path, &always)?;
    let pending = change(&data, &edit(Title, &format!("{name}!")))?;
    let after = pending.save(&path)?;
    assert_eq!(
        after.tags.get(Location::Id3v1),
        data.tags.get(Location::Id3v1)
    );
    let legacy_free = fs::read(&path)?;
    fs::write(&path, &legacy_free[..legacy_free.len() - 128])?;
    let after = tags::read(&path, &always)?;
    let clear = after
        .fields
        .keys()
        .map(|&field| (field, Vec::new()))
        .collect();
    let saved = change(&after, &clear)?.save(&path)?;
    assert!(saved.tags.get(Location::Id3v1).is_none());
    Ok(())
}

fn field_change(
    kind: TagKind,
    tag: Option<Field>,
    key: &str,
    before: &[&str],
    after: &[&str],
) -> SaveChange {
    SaveChange::Field {
        kind,
        tag: tag.map(|field| (field, field.display_name().to_owned())),
        key: key.to_owned(),
        before: texts(before),
        after: texts(after),
    }
}

fn has_key(preview: &tags::Preview, name: &str) -> bool {
    preview
        .other
        .iter()
        .any(|change| matches!(change, SaveChange::Field { key, .. } if key == name))
}

/// Check both directions against the items read back from disk. These fixtures have no renamed
/// fields. The union of their keys catches insertions as well as removals and replacements.
fn verify_preview(path: &Path, data: &Metadata, edits: &Fields, planned: Plan) -> Result<Metadata> {
    let preview = tags::Preview::new(data, edits, Some(&Kept::default()), Some(&planned));
    let after = verify(path, data, planned)?;
    let mut listed = preview.other;
    let mut expect = |change: SaveChange| {
        let Some(index) = listed.iter().position(|actual| *actual == change) else {
            panic!("missing {change:?} in {listed:?} for {path:?} {edits:?}");
        };
        listed.swap_remove(index);
    };
    for at in Location::ALL {
        let old = data.tags.get(at);
        let new = after.tags.get(at);
        if old == new {
            continue;
        }
        // Some containers retain a mandatory empty block after their last item is removed.
        let new = new.filter(|(_, items)| !items.is_empty());
        let kind = match (old, new) {
            (None, None) => continue,
            (None, Some((kind, _))) => {
                expect(SaveChange::Add(kind));
                kind
            }
            (Some((kind, _)), None) => {
                expect(SaveChange::Remove(kind));
                kind
            }
            (Some((from, _)), Some((to, _))) => {
                if from != to {
                    expect(SaveChange::Convert(from, to));
                }
                to
            }
        };
        let keys: std::collections::BTreeSet<_> = old
            .into_iter()
            .chain(new)
            .flat_map(|(_, items)| items.iter().map(|(key, _)| key))
            .collect();
        for key in keys {
            let before = old.map_or_else(Vec::new, |(_, items)| items.get(key));
            let saved = new.map_or_else(Vec::new, |(_, items)| items.get(key));
            if before == saved {
                continue;
            }
            let mut owners = data.custom.owners(kind, key).peekable();
            if owners.peek().is_none() {
                expect(field_change(kind, None, key, &before, &saved));
            }
            for (field, slot) in owners {
                let was = data.in_file().stored(slot);
                let now = after.in_file().stored(slot);
                if was == now
                    || edits.get(&field).is_some_and(|typed| *typed == now)
                    || old.is_none() && data.in_file().values(field) == now
                    || new.is_none() && after.in_file().values(field) == was
                {
                    continue;
                }
                expect(field_change(
                    kind,
                    Some(field),
                    key,
                    &was.iter().map(AsRef::as_ref).collect::<Vec<_>>(),
                    &now.iter().map(AsRef::as_ref).collect::<Vec<_>>(),
                ));
            }
        }
    }
    assert!(
        listed.is_empty(),
        "unexpected {listed:?} for {path:?} {edits:?}"
    );
    if let Some(title) = edits.get(&Title) {
        let saved = after.fields.get(&Title).cloned().unwrap_or_default();
        let entry = preview.library.iter().find(|value| value.tag == "Title");
        assert_eq!(
            entry.map(|e| (&e.values, &e.in_file)),
            (*title != saved).then_some((title, &saved))
        );
    }
    Ok(after)
}

/// List what will change, then save that plan and read the file again.
fn preview_save(path: &Path, data: &Metadata, edits: &Fields) -> Result<(tags::Preview, Metadata)> {
    let planned = plan(data, edits, None)?;
    let preview = tags::Preview::new(data, edits, None, Some(&planned));
    Ok((preview, verify(path, data, planned)?))
}

/// Save through the verified copy, then check what a fresh read of the original path finds.
/// The plan has no replacement tags when it leaves the file alone.
fn verify(path: &Path, data: &Metadata, planned: Plan) -> Result<Metadata> {
    let expected = planned.tags().unwrap_or(&data.tags).clone();
    if planned.writes() {
        Change::new(data, planned).save(path)?;
    }
    let after = tags::read(path, &data.custom)?;
    assert!(
        expected.same(&after.tags),
        "{expected:?} vs {:?}",
        after.tags
    );
    Ok(after)
}

#[test]
fn the_six_uses_apply_to_each_format_and_to_each_key() -> Result<()> {
    use Use::{Ignore, Read, Remove, Take, Update, Write};
    for ext in FORMATS.into_iter().chain(["ape"]) {
        let (_dir, path) = fixture(ext)?;
        let format = read(&path)?.format;
        let original = fs::read(&path)?;
        for &(at, _) in format.metadata() {
            if !format.writes(at) {
                continue;
            }
            let key = tags::keys::own_key(Title, at).unwrap();
            let only = |usage| {
                settings(|rules| {
                    for &(other, _) in format.metadata() {
                        rules.choose(format, other, if other == at { usage } else { Ignore });
                    }
                })
            };
            for (usage, reads, stored) in [
                (Write, true, "New"),
                (Update, true, "New"),
                (Read, true, "Old"),
                (Take, true, ""),
                (Remove, false, ""),
                (Ignore, false, "Old"),
            ] {
                for by_key in [false, true] {
                    let mut custom = only(if by_key { Write } else { usage });
                    if by_key {
                        custom.choose(Title, Some(vec![NativeKey::new(at, key).with(usage)]));
                    }
                    fs::write(&path, &original)?;
                    let bare = tags::read(&path, &custom)?;
                    let case = format!("{ext} {at:?} {usage:?} by key {by_key}");
                    let absent = plan(&bare, &edit(Title, "New"), Some(&Kept::default()))?;
                    let add = usage == Write;
                    assert_eq!(absent.library.contains_key(&Title), !add, "{case}");
                    let saved = verify_preview(&path, &bare, &edit(Title, "New"), absent)?;
                    let added = saved
                        .tags
                        .get(at)
                        .is_some_and(|(_, items)| items.get(key) == ["New"]);
                    assert_eq!(added, add, "{case} missing");
                    fs::write(&path, &original)?;
                    tags::write(&path, &edit(Title, "Old"), &only(Write))?;
                    let data = tags::read(&path, &custom)?;
                    assert_eq!(data.fields.contains_key(&Title), reads, "{case}");
                    assert_eq!(items(&data, at).get(key), ["Old"], "{case}");
                    let planned = plan(&data, &edit(Title, "New"), Some(&Kept::default()))?;
                    assert_eq!(
                        planned.library.contains_key(&Title),
                        matches!(usage, Read | Take | Remove | Ignore),
                        "{case}"
                    );
                    let after = verify_preview(&path, &data, &edit(Title, "New"), planned)
                        .unwrap_or_else(|e| panic!("{case}: {e}"));
                    let actual = after
                        .tags
                        .get(at)
                        .map_or_else(String::new, |(_, items)| items.get(key).concat());
                    assert_eq!(actual, stored, "{case}");
                }
            }
        }
    }
    Ok(())
}

#[test]
fn read_and_remove_moves_a_value_or_leaves_it_in_place() -> Result<()> {
    for by_key in [false, true] {
        for destination in [Use::Write, Use::Ignore] {
            let (_dir, path) = fixture("mp3")?;
            bare_mp3(&path)?;
            let mut trailer = legacy("Only", "", "", 0);
            trailer[33..127].fill(0);
            trailer[127] = 255;
            add_legacy(&path, &trailer)?;
            let source = if by_key { Use::Update } else { Use::Take };
            let mut custom = choices(
                Format::Mp3,
                &[(Location::Id3, destination), (Location::Id3v1, source)],
            );
            if by_key {
                custom.choose(
                    Title,
                    Some(vec![
                        NativeKey::new(Location::Id3, "TIT2"),
                        NativeKey::new(Location::Id3v1, "Title").with(Use::Take),
                    ]),
                );
            }
            let data = tags::read(&path, &custom)?;
            assert_eq!(data.fields, edit(Title, "Only"));
            let outside = plan(&data, &Fields::new(), None)?;
            let inside = plan(&data, &Fields::new(), Some(&Kept::default()))?;
            assert!(inside.stays.is_empty() && outside.lost.is_empty());
            if destination == Use::Write {
                assert!(outside.stays.is_empty() && inside.library.is_empty());
                assert_eq!(inside, outside);
            } else {
                assert_eq!(outside.stays, [found(TagKind::Id3v1, "Title", "Only")]);
                assert_eq!(inside.lost, outside.stays);
                assert!(!outside.writes());
                assert_eq!(
                    inside.library[&Title],
                    Some(KeptValue {
                        values: texts(&["Only"]),
                        in_file: Vec::new()
                    })
                );
            }
            let saved = verify(&path, &data, inside)?;
            assert!(
                saved
                    .tags
                    .get(Location::Id3v1)
                    .is_none_or(|(_, items)| items.is_empty())
            );
            if destination == Use::Write {
                assert_eq!(items(&saved, Location::Id3).get("TIT2"), ["Only"]);
            }
        }
    }
    Ok(())
}

#[test]
fn foreign_id3_in_flac() -> Result<()> {
    foreign_id3("flac")
}

#[test]
fn foreign_id3_in_wavpack() -> Result<()> {
    foreign_id3("wv")
}

fn foreign_id3(ext: &str) -> Result<()> {
    for (usage, reads, removes) in [
        (Use::Read, true, false),
        (Use::Take, true, true),
        (Use::Remove, false, true),
        (Use::Ignore, false, false),
    ] {
        let (_dir, path) = fixture(ext)?;
        let prefix = tag(4, 0, &frame(*b"TIT2", 0, b"\x03Foreign"));
        fs::write(&path, [prefix.clone(), fs::read(&path)?].concat())?;
        let custom = settings(|rules| rules.choose_foreign(usage));
        let data = tags::read(&path, &custom).unwrap_or_else(|e| panic!("{ext} {usage:?} {e}"));
        assert_eq!(
            items(&data, Location::Id3).get("TIT2"),
            ["Foreign"],
            "{ext}"
        );
        assert_eq!(data.fields.contains_key(&Title), reads);
        let planned = plan(&data, &Fields::new(), None)?;
        let lost = if usage == Use::Remove {
            vec![found(TagKind::Id3v24, "Title", "Foreign")]
        } else {
            Vec::new()
        };
        assert_eq!(planned.lost, lost);
        let after = verify(&path, &data, planned)?;
        assert_eq!(fs::read(path)?.starts_with(&prefix), !removes);
        let at = if ext == "wv" {
            Location::Ape
        } else {
            Location::Vorbis
        };
        assert_eq!(
            after
                .tags
                .get(at)
                .map_or_else(Vec::new, |(kind, items)| tags::text::texts(
                    kind, items, "TITLE"
                )),
            if reads { vec!["Foreign"] } else { vec![] }
        );
    }
    Ok(())
}

#[test]
fn the_library_keeps_the_whole_value_when_only_part_fits() -> Result<()> {
    for (ext, field, value, part) in [
        (
            "mp3",
            Title,
            "123456789012345678901234567890!",
            "123456789012345678901234567890",
        ),
        ("mp3", ReleaseDate, "2004-06-05", "2004"),
        ("m4a", Bpm, "120.6", "121"),
    ] {
        let (_dir, path) = fixture(ext)?;
        let data = tags::read(
            &path,
            &choices(
                Format::Mp3,
                &[(Location::Id3, Use::Ignore), (Location::Id3v1, Use::Write)],
            ),
        )?;
        let edits = edit(field, value);
        let outside = plan(&data, &edits, None);
        assert!(matches!(outside, Err(Error::InvalidValue { field: f, .. }) if f == field));
        let planned = plan(&data, &edits, Some(&Kept::default()))?;
        assert_eq!(
            planned.library[&field],
            Some(KeptValue {
                values: texts(&[value]),
                in_file: texts(&[part])
            })
        );
        let after = verify(&path, &data, planned)?;
        assert_eq!(after.fields[&field], [part]);
    }
    Ok(())
}

#[test]
fn id3_version_changes_also_apply_without_an_edit() -> Result<()> {
    for (version, choice, expected) in [
        (2, Id3Version::V4, 4),
        (3, Id3Version::V4, 4),
        (4, Id3Version::V3, 3),
        (2, Id3Version::Same, 4),
        (3, Id3Version::Same, 3),
        (4, Id3Version::Same, 4),
    ] {
        let (_dir, path) = fixture("mp3")?;
        let title = if version == 2 {
            b"TT2\0\0\x04\0Old".to_vec()
        } else {
            frame(*b"TIT2", 0, b"\0Old")
        };
        seed_frames(&path, version, &[title])?;
        let custom = settings(|rules| rules.id3 = choice);
        let data = tags::read(&path, &custom)?;
        let planned = plan(&data, &Fields::new(), None)?;
        assert_eq!(planned.writes(), version != expected);
        let preview = tags::Preview::new(&data, &Fields::new(), None, Some(&planned));
        let after = verify(&path, &data, planned)?;
        let from = data.tags.get(Location::Id3).unwrap().0;
        let to = after.tags.get(Location::Id3).unwrap().0;
        let conversion = (from != to).then_some(SaveChange::Convert(from, to));
        assert_eq!(preview.other, conversion.as_slice());
        assert_eq!(after.fields[&Title], ["Old"]);
        assert_eq!(fs::read(path)?[3], expected);
    }
    Ok(())
}

/// Give each fixture all the metadata the reader accepts, including foreign tags.
fn filled(path: &Path, ext: &str, with_lyrics: bool) -> Result<Vec<Location>> {
    let format = read(path)?.format;
    let mut locations = Vec::new();
    let custom = settings(|rules| {
        for &(at, _) in format.metadata() {
            if format.writes(at) {
                locations.push(at);
                rules.choose(format, at, Use::Write);
            }
        }
    });
    tags::write(path, &edit(Title, "First"), &custom)?;
    if with_lyrics
        || matches!(
            ext,
            "mp3" | "aac" | "tta" | "flac" | "wv" | "ape" | "mpc" | "tak"
        )
    {
        if matches!(ext, "mp3" | "aac" | "tta" | "ape") {
            if ext == "ape" {
                locations.push(Location::Id3v1);
            }
            let file = fs::read(path)?;
            fs::write(path, &file[..file.len() - 128])?;
        } else {
            locations.push(Location::Id3v1);
        }
        if with_lyrics || matches!(ext, "mp3" | "aac" | "tta" | "flac") {
            add_legacy(path, b"LYRICSBEGINLYR00004Line000023LYRICS200")?;
            locations.push(Location::Lyrics3);
        }
        add_legacy(path, &legacy("Other", "Artist", "Comment", 3))?;
    }
    if ext == "ape" {
        locations.push(Location::Id3);
    }
    if matches!(ext, "flac" | "mpc" | "tak") {
        let foreign = tag(4, 0, &frame(*b"TALB", 0, b"\x03Album"));
        fs::write(path, [foreign, fs::read(path)?].concat())?;
        locations.push(Location::Id3);
    }
    locations.sort_unstable();
    Ok(locations)
}

#[test]
fn plans_match_a_fresh_read_of_every_fixture() -> Result<()> {
    for ext in FORMATS.into_iter().chain(["ape"]) {
        matrix(ext, false)?;
    }
    Ok(())
}

#[test]
fn ogg_flac_with_trailers() -> Result<()> {
    matrix("oga", true)
}

#[test]
fn ogg_with_trailers() -> Result<()> {
    matrix("ogg", true)
}

#[test]
fn opus_with_trailers() -> Result<()> {
    matrix("opus", true)
}

#[test]
fn speex_with_trailers() -> Result<()> {
    matrix("spx", true)
}

#[test]
fn a_very_short_speex_file_is_read() -> Result<()> {
    let (_dir, path) = fixture("spx")?;
    let mut data = fs::read(&path)?;
    let page = data.windows(4).rposition(|bytes| bytes == b"OggS").unwrap();
    // How many samples there are up to the end of the page.
    data[page + 6..page + 14].copy_from_slice(&5_u64.to_le_bytes());
    fs::write(&path, data)?;
    assert_eq!(read(&path)?.properties.duration().as_millis(), 1);
    Ok(())
}

/// Some programs add a Lyrics3 tag without taking out the one that is there.
#[test]
fn an_ape_tag_in_front_of_several_others_is_read_and_updated() -> Result<()> {
    let mut items = Vec::new();
    for (key, text) in [("Title", "Old"), ("Extra", "Kept")] {
        let length = u32::try_from(text.len())?;
        items.extend([length.to_le_bytes(), [0; 4]].concat());
        items.extend([key.as_bytes(), b"\0", text.as_bytes()].concat());
    }
    let size = u32::try_from(items.len() + 32)?;
    let numbers = [2000, size, 2, 0, 0, 0].map(u32::to_le_bytes);
    let ape = [&items, &b"APETAGEX"[..], numbers.as_flattened()].concat();
    let lyrics = b"LYRICSBEGINLYR00004Line000023LYRICS200";
    let behind = [&lyrics.repeat(2)[..], b"TAGOld", &[0; 122]].concat();
    for ext in ["mp3", "mp2", "aac", "tta", "wv", "mpc", "tak"] {
        let (_dir, path) = fixture(ext)?;
        let sound = fs::read(&path)?;
        let sound = payload(ext, &sound);
        let length = {
            fs::write(&path, sound)?;
            read(&path)?.properties.duration()
        };
        fs::write(&path, [sound, &ape, &behind].concat())?;
        let before = read(&path)?;
        assert_eq!(before.fields[&Title], ["Old"], "{ext}");
        assert_eq!(before.properties.duration(), length, "{ext}");
        let custom = settings(|rules| {
            rules.choose(before.format, Location::Ape, Use::Write);
            rules.choose(before.format, Location::Id3v1, Use::Remove);
        });
        tags::write(&path, &edit(Title, "New"), &custom)?;
        let saved = fs::read(&path)?;
        assert_eq!(read(&path)?.fields[&Title], ["New"], "{ext}");
        assert!(contains(&saved, b"Extra\0Kept"), "{ext}");
        let ends = saved.windows(8).filter(|bytes| *bytes == b"APETAGEX");
        assert_eq!(ends.count(), 2, "{ext}: the start and the end of one");
        assert!(!contains(&saved, b"TAGOld"), "{ext}");
    }
    Ok(())
}

/// The reader leaves out a comment without a name, and those that are not counted.
#[test]
fn damaged_vorbis_comments_are_not_written() -> Result<()> {
    for ext in ["oga", "ogg", "opus", "spx", "flac"] {
        let (_dir, path) = fixture(ext)?;
        write(&path, &edit(Title, "Old"))?;
        let whole = fs::read(&path)?;
        let find = |name: &[u8]| whole.windows(name.len()).position(|bytes| bytes == name);
        let title = find(b"TITLE=").unwrap();
        let first = find(b"encoder=").unwrap_or(title);
        let mut unnamed = whole.clone();
        unnamed[title + 5] = b':';
        let mut uncounted = whole.clone();
        let count = uncounted[first - 8..first - 4].as_mut_array().unwrap();
        *count = (u32::from_le_bytes(*count) - 1).to_le_bytes();
        for data in [unnamed, uncounted] {
            fs::write(&path, &data)?;
            let error = write(&path, &edit(Artist, "New")).unwrap_err();
            assert!(error.to_string().contains("lose data"), "{ext}: {error}");
            assert_eq!(fs::read(&path)?, data, "{ext}");
        }
    }
    Ok(())
}

fn matrix(ext: &str, with_lyrics: bool) -> Result<()> {
    let (_dir, path) = fixture(ext)?;
    let locations = filled(&path, ext, with_lyrics).unwrap_or_else(|e| panic!("seeding {ext} {e}"));
    let original = fs::read(&path)?;
    let before = read(&path).unwrap_or_else(|e| panic!("{ext} {e}"));
    let present: Vec<_> = before
        .tags
        .iter()
        .map(|(kind, _)| kind.location())
        .collect();
    assert_eq!(present, locations, "{ext}");
    let mut cases = vec![(None, Fields::new()), (None, edit(Title, "Changed"))];
    for &at in &locations {
        cases.push((Some(at), Fields::new()));
    }
    for field in before.fields.keys() {
        cases.push((None, Fields::from([(*field, Vec::new())])));
    }
    for (remove, edits) in cases {
        fs::write(&path, &original)?;
        let custom = settings(|rules| {
            if let Some(at) = remove {
                if before.format.has(at) {
                    rules.choose(before.format, at, Use::Remove);
                } else {
                    rules.choose_foreign(Use::Remove);
                }
            }
        });
        let data = tags::read(&path, &custom)?;
        let planned = plan(&data, &edits, Some(&Kept::default()))?;
        let saved = verify_preview(&path, &data, &edits, planned)
            .unwrap_or_else(|error| panic!("{ext} {remove:?} {edits:?}: {error}"));
        if let Some(at) = remove {
            assert!(
                saved.tags.get(at).is_none_or(|(_, items)| items.is_empty()),
                "{ext} {at:?}"
            );
        }
        if edits == edit(Title, "Changed") {
            assert_eq!(saved.fields[&Title], ["Changed"]);
        }
    }
    Ok(())
}

#[test]
fn the_first_writable_key_with_a_value_wins_across_metadata() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    three(&path)?;
    let mut data = read(&path)?;
    assert_eq!(data.fields[&Artist], ["Artist"]);
    let mut custom = Custom::default();
    let ape = NativeKey::new(Location::Ape, "Artist");
    let id3 = NativeKey::new(Location::Id3, "TPE1");
    custom.choose(Artist, Some(vec![ape.clone(), id3.clone()]));
    data.set_custom(&custom);
    assert_eq!(data.fields[&Artist], ["Somebody"]);
    custom.choose(Artist, Some(vec![ape.with(Use::Read), id3]));
    data.set_custom(&custom);
    assert_eq!(data.fields[&Artist], ["Artist"]);
    let mut rules = Rules::default();
    rules.choose(Format::Mp3, Location::Id3, Use::Read);
    rules.choose(Format::Mp3, Location::Ape, Use::Write);
    assert_eq!(rules.of(Format::Wav, Location::Id3), Use::Write);
    assert_eq!(rules.of(Format::WavPack, Location::Ape), Use::Write);
    let mut custom = Custom::default();
    custom.set_rules(rules);
    data.set_custom(&custom);
    assert_eq!(data.fields[&Artist], ["Somebody"]);
    Ok(())
}

#[test]
fn removing_the_only_key_reports_what_is_lost() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    fields::seed_comments(&path, &[("TITLE", "Only")])?;
    let mut custom = Custom::default();
    custom.choose(
        Title,
        Some(vec![
            NativeKey::new(Location::Vorbis, "TITLE").with(Use::Remove),
        ]),
    );
    let data = tags::read(&path, &custom)?;
    assert!(!data.fields.contains_key(&Title));
    let planned = plan(&data, &Fields::new(), None)?;
    assert_eq!(planned.lost, [found(TagKind::Vorbis, "Title", "Only")]);
    let saved = verify(&path, &data, planned)?;
    assert!(!saved.fields.contains_key(&Title));
    Ok(())
}

#[test]
fn ignore_and_remove_apply_to_the_halves_of_a_shared_key() -> Result<()> {
    for (number, total, expected) in [
        (Use::Ignore, Use::Remove, "3"),
        (Use::Remove, Use::Remove, ""),
        (Use::Ignore, Use::Ignore, "3/12"),
    ] {
        let (_dir, path) = fixture("mp3")?;
        seed_frames(
            &path,
            4,
            &[
                frame(*b"TRCK", 0, b"\x033/12"),
                frame(*b"TIT2", 0, b"\x03Old"),
            ],
        )?;
        let mut custom = Custom::default();
        for (field, usage) in [(TrackNumber, number), (TrackTotal, total)] {
            custom.choose(
                field,
                Some(vec![NativeKey::new(Location::Id3, "TRCK").with(usage)]),
            );
        }
        let data = tags::read(&path, &custom)?;
        assert_eq!(data.fields, edit(Title, "Old"));
        let saved = verify(&path, &data, plan(&data, &Fields::new(), None)?)?;
        assert_eq!(items(&saved, Location::Id3).get("TRCK").concat(), expected);
    }
    Ok(())
}

/// Give the fields of a tag in one kind of metadata another use.
fn with_use(custom: &mut Custom, field: Field, at: Location, usage: Use) {
    let keys: Vec<_> = custom.keys(field).cloned().collect();
    let keys = keys.into_iter();
    let keys = keys.map(|key| {
        if key.location == at {
            key.with(usage)
        } else {
            key
        }
    });
    custom.choose(field, Some(keys.collect()));
    *custom = custom.checked(&Custom::default()).unwrap();
}

/// A key holds both halves, whatever the settings say of either.
#[test]
fn a_total_leaves_a_number_that_has_no_tag() -> Result<()> {
    for (ext, at, key) in [
        ("mp3", Location::Id3, "TRCK"),
        ("m4a", Location::Mp4, "trkn"),
        ("wv", Location::Ape, "Track"),
    ] {
        let (_dir, path) = fixture(ext)?;
        let both = [(TrackNumber, texts(&["3"])), (TrackTotal, texts(&["12"]))];
        write(&path, &both.into())?;
        let mut custom = Custom::default();
        let keys = custom.keys(TrackNumber).filter(|key| key.location != at);
        let keys = keys.cloned().collect();
        custom.choose(TrackNumber, Some(keys));
        let data = tags::read(&path, &custom)?;
        assert_eq!(data.fields.get(&TrackNumber), None);
        assert_eq!(data.fields[&TrackTotal], ["12"]);
        let saved = verify(&path, &data, plan(&data, &edit(TrackTotal, "15"), None)?)?;
        assert_eq!(items(&saved, at).get(key), ["3/15"]);
    }
    Ok(())
}

/// Only an atom of an M4A file has a place for a total alone.
#[test]
fn a_total_goes_with_a_number_that_is_removed() -> Result<()> {
    for (ext, at, key, kind) in [
        ("mp3", Location::Id3, "TRCK", TagKind::Id3v24),
        ("wv", Location::Ape, "Track", TagKind::Ape),
    ] {
        let (_dir, path) = fixture(ext)?;
        let both = [(TrackNumber, texts(&["3"])), (TrackTotal, texts(&["12"]))];
        write(&path, &both.into())?;
        let mut custom = Custom::default();
        with_use(&mut custom, TrackNumber, at, Use::Remove);
        let data = tags::read(&path, &custom)?;
        let edits = edit(Title, "New");
        let inside = plan(&data, &edits, Some(&Kept::default()))?;
        assert_eq!(inside.library[&TrackTotal].as_ref().unwrap().values, ["12"]);
        let outside = plan(&data, &edits, None)?;
        let lost = [
            found(kind, "Track", "3/12"),
            found(kind, "Total tracks", "12"),
        ];
        assert_eq!(outside.lost, lost);
        let saved = verify(&path, &data, outside)?;
        assert_eq!(items(&saved, at).get(key), [""; 0]);
    }
    Ok(())
}

/// The last two bytes of an `ID3v1` comment are the place of the track.
#[test]
fn a_comment_that_is_to_stay_keeps_a_new_track_out() -> Result<()> {
    let comment = "123456789012345678901234567890";
    for usage in [Use::Ignore, Use::Read] {
        let (_dir, path) = fixture("mp3")?;
        seed_frames(&path, 4, &[frame(*b"TRCK", 0, b"\x033/12")])?;
        add_legacy(&path, &legacy("Title", "Artist", comment, 0))?;
        let mut custom = choices(Format::Mp3, &[(Location::Id3v1, Use::Write)]);
        with_use(&mut custom, Comment, Location::Id3v1, usage);
        let data = tags::read(&path, &custom)?;
        let planned = plan(&data, &edit(TrackNumber, "4"), None)?;
        assert_eq!(planned.lost, []);
        let saved = verify(&path, &data, planned)?;
        let old = items(&saved, Location::Id3v1);
        assert_eq!(
            (old.get("Comment"), old.get("Track")),
            (vec![comment], vec![])
        );
        assert_eq!(items(&saved, Location::Id3).get("TRCK"), ["4/12"]);

        // There is no other place for it.
        with_use(&mut custom, TrackNumber, Location::Id3, Use::Ignore);
        let data = tags::read(&path, &custom)?;
        let refused = plan(&data, &edit(TrackNumber, "5"), None);
        let refused = refused.unwrap_err().to_string();
        assert!(refused.contains("The comment is in its place"), "{refused}");
    }
    Ok(())
}

/// Such a value is not edited, so that nothing refuses the save.
#[test]
fn a_value_that_another_version_shortens_is_lost() -> Result<()> {
    for usage in [Use::Write, Use::Take] {
        let (_dir, path) = fixture("mp3")?;
        write(&path, &edit(ReleaseDate, "2004-06"))?;
        let mut custom = settings(|rules| rules.id3 = Id3Version::V3);
        if usage == Use::Take {
            with_use(&mut custom, ReleaseDate, Location::Id3, usage);
        }
        let data = tags::read(&path, &custom)?;
        let inside = plan(&data, &Fields::new(), Some(&Kept::default()))?;
        assert_eq!(inside.lost.is_empty(), usage == Use::Write);
        assert_eq!(
            inside.library[&ReleaseDate].as_ref().unwrap().values,
            ["2004-06"]
        );
        let outside = plan(&data, &Fields::new(), None)?;
        assert_eq!(
            outside.lost,
            [found(TagKind::Id3v24, "Release date", "2004-06")]
        );
        assert_eq!(outside.stays, []);
        let preview = tags::Preview::new(&data, &Fields::new(), None, Some(&outside));
        assert!(preview.other.contains(&field_change(
            TagKind::Id3v23,
            Some(Field::ReleaseDate),
            "TDRC",
            &["2004-06"],
            &["2004"]
        )));
        let saved = verify(&path, &data, outside)?;
        assert_eq!(saved.fields[&ReleaseDate], ["2004"]);
    }
    Ok(())
}

#[test]
fn a_tag_with_a_read_only_frame_is_not_removed() -> Result<()> {
    let locked = tag(4, 0, &frame(*b"TIT2", 0x1000, b"\x03Old"));
    for (ext, format) in [("mp3", Format::Mp3), ("wav", Format::Wav)] {
        let (_dir, path) = fixture(ext)?;
        if ext == "mp3" {
            seed_tag(&path, &locked)?;
        } else {
            append_chunk(&path, *b"id3 ", &locked)?;
        }
        let before = fs::read(&path)?;
        let data = tags::read(&path, &choices(format, &[(Location::Id3, Use::Remove)]))?;
        let refused = change(&data, &Fields::new())?.save(&path);
        assert!(matches!(refused, Err(Error::ReadOnly(TagKind::Id3v24))));
        assert!(fs::read(&path)? == before);
    }
    Ok(())
}

/// Removing a duplicate year leaves the other copy and the more precise library date intact.
#[test]
fn a_year_that_stays_in_the_file_is_not_lost_with_a_library_only_date() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let frames = [
        frame(*b"TIT2", 0, b"\x00Old"),
        frame(*b"TYER", 0, b"\x002004"),
    ];
    seed_frames(&path, 3, &frames)?;
    let mut trailer = legacy("Old", "", "", 0);
    trailer[33..93].fill(0);
    trailer[93..97].copy_from_slice(b"2004");
    trailer[127] = 255;
    add_legacy(&path, &trailer)?;
    let custom = settings(|rules| {
        rules.choose(Format::Mp3, Location::Id3v1, Use::Remove);
        rules.id3 = Id3Version::Same;
    });
    let data = tags::read(&path, &custom)?;
    let mut kept = Kept::default();
    let precise = KeptValue {
        values: texts(&["2004-06"]),
        in_file: texts(&["2004"]),
    };
    kept.apply([(ReleaseDate, Some(precise))].into_iter().collect());
    let planned = plan(&data, &Fields::new(), Some(&kept))?;
    assert_eq!(planned.lost, []);
    assert!(planned.library.is_empty());
    let saved = verify(&path, &data, planned)?;
    assert!(saved.tags.get(Location::Id3v1).is_none());
    assert_eq!(saved.fields[&ReleaseDate], ["2004"]);
    Ok(())
}

/// Only the library can keep these values once a save removes their metadata.
#[test]
fn values_moved_to_the_library_leave_a_loss_in_the_file() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 4, &[frame(*b"TIT2", 0, b"\x03Title")])?;
    add_ape(
        &path,
        &[
            ("Title", "Title"),
            ("MP3GAIN_UNDO", "+004,+004,N"),
            ("Lyrics", "Line"),
        ],
    )?;
    let mut custom = choices(Format::Mp3, &[(Location::Ape, Use::Take)]);
    // Only the APE field supplies lyrics here, so there is no other place for them.
    let lyrics = NativeKey::new(Location::Ape, "Lyrics");
    custom.choose(Field::Lyrics, Some(vec![lyrics]));
    // The picture would stay too, and the rest with it.
    let cover = NativeKey::new(Location::Ape, "Cover Art (Front)").with(Use::Ignore);
    custom.choose(Field::Pictures, Some(vec![cover]));
    let data = tags::read(&path, &custom)?;
    let outside = plan(&data, &Fields::new(), None)?;
    assert!(!outside.writes());
    assert_eq!(outside.stays.len(), 2);
    let inside = plan(&data, &Fields::new(), Some(&Kept::default()))?;
    assert_eq!(
        inside.lost,
        [
            found(TagKind::Ape, "Pictures", "Cover (front)"),
            found(TagKind::Ape, "Lyrics", "Line"),
            found(TagKind::Ape, "MP3Gain undo", "+004,+004,N"),
        ]
    );
    for field in [Field::Mp3GainUndo, Field::Lyrics] {
        assert!(inside.library[&field].is_some());
    }
    let saved = Change::new(&data, inside).save(&path)?;
    assert!(saved.tags.get(Location::Ape).is_none());
    Ok(())
}

#[test]
fn removed_foreign_frames_are_listed_in_the_library() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    let frames = [
        frame(*b"TIT2", 0, b"\x03Old"),
        frame(*b"TXXX", 0, b"\x03MusicBrainz Album Id\0abc"),
        frame(*b"USLT", 0, b"\x03eng\0Line"),
    ];
    fs::write(
        &path,
        [tag(4, 0, &frames.concat()), fs::read(&path)?].concat(),
    )?;
    let mut custom = settings(|rules| rules.choose_foreign(Use::Take));
    custom.choose(Title, Some(vec![NativeKey::new(Location::Id3, "TIT2")]));
    let data = tags::read(&path, &custom)?;
    let inside = plan(&data, &Fields::new(), Some(&Kept::default()))?;
    assert!(inside.lost.iter().any(|entry| entry.field == Some(Title)));
    // Read and remove moves lyrics and the release ID to the main fields of the file.
    for field in [Field::MbReleaseId, Field::Lyrics] {
        assert!(!inside.lost.iter().any(|entry| entry.field == Some(field)));
    }
    let saved = verify(&path, &data, inside)?;
    assert!(saved.tags.get(Location::Id3).is_none());
    assert_eq!(vorbis(&saved).get("LYRICS"), ["Line"]);
    assert_eq!(vorbis(&saved).get("MUSICBRAINZ_ALBUMID"), ["abc"]);
    Ok(())
}

#[test]
fn preview_joins_values_like_the_cell_and_library() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 3, &[frame(*b"TPE1", 0, b"\0A; B")])?;
    let data = tags::read(&path, &settings(|rules| rules.id3 = Id3Version::Same))?;
    let kept: Kept = [(
        Artist,
        KeptValue {
            values: texts(&["A", "B"]),
            in_file: texts(&["A; B"]),
        },
    )]
    .into_iter()
    .collect();
    assert_eq!(kept.remark((Artist, None), data.in_file()), None);
    assert_eq!(kept.names(|f| data.in_file().values(f), &data.custom), "");
    for edits in [Fields::new(), Fields::from([(Artist, texts(&["C", "D"]))])] {
        let planned = plan(&data, &edits, Some(&kept))?;
        let preview = tags::Preview::new(&data, &edits, Some(&kept), Some(&planned));
        assert!(
            preview.library.is_empty() && preview.other.is_empty(),
            "{preview:?}"
        );
        verify(&path, &data, planned)?;
    }
    Ok(())
}

#[test]
fn preview_skips_a_mistake_but_keeps_other_marks() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 3, &[frame(*b"TYER", 0, b"\x002004")])?;
    let data = tags::read(&path, &settings(|rules| rules.id3 = Id3Version::Same))?;
    let edits = edit(ReleaseDate, "abc");
    let kept = Kept::default();
    assert!(plan(&data, &edits, Some(&kept)).is_err());
    assert!(
        tags::remark_on_edit((ReleaseDate, None), |_| texts(&["abc"]), data.in_file()).is_none()
    );
    let preview = tags::Preview::new(&data, &edits, Some(&kept), None);
    assert!(preview.library.is_empty(), "{preview:?}");
    let kept: Kept = [(
        Field::OriginalDate,
        KeptValue {
            values: texts(&["2004-06"]),
            in_file: vec![],
        },
    )]
    .into_iter()
    .collect();
    assert!(
        kept.remark((Field::OriginalDate, None), data.in_file())
            .is_some()
    );
    let preview = tags::Preview::new(&data, &edits, Some(&kept), None);
    assert_eq!(preview.library.len(), 1);
    assert_eq!(preview.library[0].values, ["2004-06"]);
    assert_eq!(preview.other, []);
    Ok(())
}

#[test]
fn preview_names_the_distinct_artist_of_removed_metadata() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    three(&path)?;
    let data = mp3(
        &path,
        &[(Location::Ape, Use::Remove), (Location::Id3v1, Use::Read)],
    )?;
    let edits = Fields::new();
    let planned = plan(&data, &edits, None)?;
    let preview = tags::Preview::new(&data, &edits, None, Some(&planned));
    assert!(!has_key(&preview, "Artist"), "a second copy survives");
    let data = mp3(
        &path,
        &[(Location::Ape, Use::Remove), (Location::Id3v1, Use::Remove)],
    )?;
    let (preview, _) = preview_save(&path, &data, &edits)?;
    assert!(
        preview.other.contains(&field_change(
            TagKind::Ape,
            Some(Field::Artist),
            "Artist",
            &["Somebody"],
            &[]
        )),
        "{preview:?}"
    );
    assert!(preview.other.contains(&field_change(
        TagKind::Ape,
        Some(Field::Pictures),
        "Cover Art (Front)",
        &["Cover (front)"],
        &[]
    )));
    assert!(
        preview
            .other
            .contains(&field_change(TagKind::Ape, None, "Extra", &["keep"], &[]))
    );
    Ok(())
}

/// Check every permitted use of each encoded key, both on its own and alongside edits.
/// A split with bars depends on the artist of that side of the change.
#[test]
fn preview_reads_encoded_fields_in_their_file() -> Result<()> {
    for release in ["7", "4", "13"] {
        encoded_fields(release)?;
    }
    Ok(())
}

fn encoded_fields(release: &str) -> Result<()> {
    use Field::{ArtistSplit, ReleaseType, ReplayGainTrackGain};
    let (_dir, path) = fixture("flac")?;
    fields::seed_comments(
        &path,
        &[
            ("RELEASE_TYPE", release),
            ("R128_TRACK_GAIN", "-1664"),
            ("ARTIST", "Nora Vale feat. Tom Reed"),
            ("H2_MULTIPLE_ARTISTS", "|Nora Vale|feat.|Tom Reed|"),
        ],
    )?;
    let original = fs::read(&path)?;
    for (field, name) in [
        (ReleaseType, "RELEASE_TYPE"),
        (ReplayGainTrackGain, "R128_TRACK_GAIN"),
        (ArtistSplit, "H2_MULTIPLE_ARTISTS"),
    ] {
        let key = NativeKey::new(Location::Vorbis, name);
        for &usage in key.uses(field) {
            let mut custom = Custom::default();
            let gain = NativeKey::new(Location::Vorbis, "REPLAYGAIN_TRACK_GAIN");
            let r128 = NativeKey::new(Location::Vorbis, "R128_TRACK_GAIN");
            custom.choose(
                ReplayGainTrackGain,
                Some(vec![gain.with(Use::Write), r128.with(Use::Read)]),
            );
            let keys = custom
                .keys(field)
                .cloned()
                .map(|k| if k.same(&key) { k.with(usage) } else { k })
                .collect();
            custom.choose(field, Some(keys));
            for edits in [
                Fields::new(),
                edit(ReplayGainTrackGain, "-2.50 dB"),
                edit(ReplayGainTrackGain, "-2.5 dB"),
                edit(Artist, "Someone else"),
            ] {
                fs::write(&path, &original)?;
                let data = tags::read(&path, &custom)?;
                let planned = plan(&data, &edits, Some(&Kept::default()))?;
                let saved = verify_preview(&path, &data, &edits, planned)?;
                let next = plan(&saved, &Fields::new(), Some(&Kept::default()))?;
                let preview =
                    tags::Preview::new(&saved, &Fields::new(), Some(&Kept::default()), Some(&next));
                assert_eq!(preview.other, [], "{name} {usage:?} {edits:?}");
            }
        }
    }
    Ok(())
}
