//! The tags that a file has besides the one that is shown.

use super::{
    Result, append_chunk, contains, edit, fixture, frame, payload, read, seed_frames, tag,
};
use crate::tags::{
    Error,
    Field::{
        self, Album, Artist, Comment, Composer, Date, Genre, Mood, Title, TitleSort, TrackNumber,
        TrackTotal,
    },
    Fields, Items, Lost, Metadata, Mode, TagKind, Writing,
    save::Change,
};
use lofty::{
    ape::{ApeItem, ApeTag},
    config::WriteOptions,
    tag::{ItemValue, TagExt},
};
use std::{fs, path::Path};

/// An `ID3v1` tag with odd padding, which an edit of another field has to keep.
fn legacy(title: &str, artist: &str, comment: &str, track: u8) -> Vec<u8> {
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

fn writing(modes: &[(TagKind, Mode)]) -> Writing {
    let mut writing = Writing::default();
    for &(kind, mode) in modes {
        writing.set_mode(kind, mode);
    }
    writing
}

fn others(data: &Metadata, kind: TagKind) -> Vec<(&str, Vec<&str>)> {
    data.others
        .get(&kind)
        .map_or_else(Vec::new, |items| items.iter().collect())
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
    let modes = [(TagKind::Ape, Mode::Update), (TagKind::Id3v1, Mode::Update)];
    let after = Change::new(&read(&path)?, edit(Title, "New"), writing(&modes)).save(&path)?;
    assert_eq!(after.others[&TagKind::Ape].get("Title"), ["New"]);
    assert_eq!(after.others[&TagKind::Id3v1].get("Title"), ["New"]);
    Ok(())
}

#[test]
fn others_are_left_alone_unless_asked() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    three(&path)?;
    let before = fs::read(&path)?;
    let data = read(&path)?;
    assert_eq!(
        data.others.keys().copied().collect::<Vec<_>>(),
        [TagKind::Ape, TagKind::Id3v1]
    );
    let change = Change::new(&data, edit(Title, "New"), Writing::default());
    let after = change.save(&path)?;
    assert_eq!(after.fields[&Title], ["New"]);
    assert_eq!(after.others, data.others);
    // The audio and everything after it.
    assert!(fs::read(&path)?.ends_with(payload("mp3", &before)));
    Ok(())
}

#[test]
fn an_edit_reaches_the_tags_that_are_there() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let audio = fs::read(&path)?;
    three(&path)?;
    let before = fs::read(&path)?;
    let data = read(&path)?;
    let update = writing(&Writing::OTHERS.map(|kind| (kind, Mode::Update)));
    let edits = Fields::from([
        (Title, texts(&["New"])),
        (TrackTotal, texts(&["13"])),
        (Composer, texts(&["One", "Two"])),
        (TitleSort, texts(&["New, The"])),
    ]);
    let change = Change::new(&data, edits, update);
    let after = change.save(&path)?;
    assert_eq!(
        others(&after, TagKind::Ape),
        [
            ("Artist", vec!["Somebody"]),
            ("Composer", vec!["One", "Two"]),
            ("Cover Art (Front)", vec!["(data)"]),
            ("Extra", vec!["keep"]),
            ("Title", vec!["New"]),
            ("Titlesort", vec!["New, The"]),
            ("Track", vec!["3/13"]),
        ]
    );
    let bytes = fs::read(&path)?;
    assert!(contains(&bytes, b"Cover Art (Front)\0\xff\xd8\xff"));
    // Only the title of the last tag is new.
    let (was, is) = (
        before.last_chunk::<128>().unwrap(),
        bytes.last_chunk::<128>().unwrap(),
    );
    assert_eq!(is[..6], *b"TAGNew");
    assert_eq!(is[6..33], [0; 27]);
    assert_eq!(is[33..], was[33..]);
    assert!(contains(&bytes, payload("mp3", &audio)));

    // Clearing goes through as well.
    let after = Change::new(&after, Fields::from([(Title, Vec::new())]), update).save(&path)?;
    assert!(!after.fields.contains_key(&Title));
    assert!(!after.others[&TagKind::Ape].contains("Title"));
    assert!(!after.others[&TagKind::Id3v1].contains("Title"));
    Ok(())
}

#[test]
fn missing_tags_are_added_with_everything_they_hold() -> Result<()> {
    let always = writing(&Writing::OTHERS.map(|kind| (kind, Mode::Always)));
    let frames = [
        frame(*b"TIT2", 0, b"\x03Old"),
        frame(*b"TPE1", 0, b"\x03One\0Two"),
        frame(*b"TRCK", 0, b"\x033/12"),
        frame(*b"TDRC", 0, b"\x032004-06-05"),
        frame(*b"TCON", 0, b"\x03(17)"),
    ];
    for (ext, added) in [
        ("mp3", &[TagKind::Ape, TagKind::Id3v1][..]),
        ("wav", &[TagKind::Riff]),
        ("aiff", &[TagKind::Aiff]),
        ("wv", &[]),
        ("flac", &[]),
        ("m4a", &[]),
    ] {
        let (_dir, path) = fixture(ext)?;
        let audio = payload(ext, &fs::read(&path)?).to_vec();
        match ext {
            "mp3" => seed_frames(&path, 4, &frames)?,
            "wav" | "aiff" => append_chunk(&path, *b"ID3 ", &tag(4, 0, &frames.concat()))?,
            _ => {
                let fields = read_fields(&frames)?;
                super::write(&path, &fields)?;
            }
        }
        let data = read(&path)?;
        // No empty tag for a file that has nothing to put there.
        let update = writing(&Writing::OTHERS.map(|kind| (kind, Mode::Update)));
        let after = Change::new(&data, edit(Album, "Album"), update).save(&path)?;
        assert_eq!(after.others, data.others, "{ext}");
        let after = Change::new(&after, edit(Title, "New"), always).save(&path)?;
        assert_eq!(
            after.others.keys().copied().collect::<Vec<_>>(),
            added,
            "{ext}"
        );
        let text = |kind, key: &str| after.others[&kind].get(key).join("|");
        for &kind in added {
            let (title, artist) = match kind {
                TagKind::Riff => ("INAM", "IART"),
                TagKind::Aiff => ("NAME", "AUTH"),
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
        assert!(
            decoded.status.success() && decoded.stderr.is_empty(),
            "{ext}"
        );
        // The edits of a file without any other tag can leave nothing to add.
        let cleared = after
            .fields
            .keys()
            .map(|&field| (field, Vec::new()))
            .collect();
        let cleared = Change::new(&after, cleared, always).save(&path)?;
        assert!(cleared.others.values().all(Items::is_empty), "{ext}");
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
        (Date, "May 2004"),
        (Genre, "Chamber Folk"),
        (TrackNumber, "7"),
        (Composer, long),
    ];
    let edits = edits.map(|(field, value)| (field, texts(&[value])));
    // ID3v2 stores no such date, so it cannot come from there.
    let edits: Fields = edits
        .into_iter()
        .filter(|(field, _)| *field != Date)
        .collect();
    let update = writing(&[(TagKind::Id3v1, Mode::Update)]);
    let data = read(&path)?;
    let change = Change::new(&data, edits, update);
    let after = change.save(&path)?;
    assert_eq!(after.fields[&Title], [long]);
    let stored = &after.others[&TagKind::Id3v1];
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
    let update = writing(&[(TagKind::Ape, Mode::Update), (TagKind::Id3v1, Mode::Always)]);
    let edits = || {
        Fields::from([
            (Artist, texts(&["New"])),
            (Title, Vec::new()),
            (Album, Vec::new()),
        ])
    };
    let change = Change::new(&data, edits(), update);
    // Another program changes one of them in the meantime.
    let bytes = fs::read(&path)?;
    let mut changed = bytes.clone();
    let end = changed.len();
    changed[end - 128..].copy_from_slice(&legacy("Other", "Somebody", "Comment", 3));
    fs::write(&path, &changed)?;
    assert!(matches!(change.save(&path), Err(Error::TagsChanged)));
    assert_eq!(fs::read(&path)?, changed);
    // That does not matter to a save that leaves the tag alone.
    let ape = writing(&[(TagKind::Ape, Mode::Update)]);
    let after = Change::new(&data, edits(), ape).save(&path)?;
    assert_eq!(after.others[&TagKind::Id3v1].get("Title"), ["Other"]);
    assert_eq!(after.others[&TagKind::Ape].get("Artist"), ["New"]);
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
        for mode in [Mode::Update, Mode::Always] {
            let (_dir, path) = fixture("mp3")?;
            // Keep ID3 as the selected tag even when the last number is cleared.
            seed_frames(
                &path,
                4,
                &[frame(*b"TRCK", 0, b"\x033"), frame(*b"TIT2", 0, b"\x03Old")],
            )?;
            add_ape(&path, &[("Title", "Old"), ("Track", "3/12")])?;
            let modes = writing(&[(TagKind::Ape, mode)]);
            let change = Change::new(&read(&path)?, edits.clone(), modes);
            let after = change.save(&path)?;
            assert_eq!(after.others[&TagKind::Ape].get("Track"), expected);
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
            let mut data = read(&path)?;
            assert!(data.untagged);
            data.set_new_id3v23(v3);
            let kind = if v3 { TagKind::Id3v23 } else { TagKind::Id3v24 };
            assert_eq!(data.tag, kind);
            if v3 {
                let partial = Change::new(&data, edit(Date, "2004-06"), Writing::default());
                let refused = partial.save(&path);
                assert!(matches!(
                    refused,
                    Err(Error::InvalidValue { field: Date, .. })
                ));
            }
            let edits = [
                (Artist, "Bj\u{f6}rk"),
                (Date, "2004-06-05"),
                (Mood, "Calm"),
                (TitleSort, "Sort"),
                (Field::ReleaseDate, "2004-06-06"),
                (Field::CatalogNumber, "CN-1"),
                (Field::OriginalDate, "1999"),
            ];
            let edits: Fields = edits.map(|(field, value)| (field, texts(&[value]))).into();
            let after = Change::new(&data, edits.clone(), Writing::default()).save(&path)?;
            assert_eq!((after.tag, after.untagged), (kind, false));
            let mut expected = data.fields.clone();
            expected.extend(edits);
            assert_eq!(after.fields, expected);
            assert_eq!(after.fields.contains_key(&Title), with_legacy);
            let bytes = fs::read(&path)?;
            assert_eq!(bytes[..4], *(if v3 { b"ID3\x03" } else { b"ID3\x04" }));
            assert!(contains(&bytes, &audio));
            // A file with a tag keeps its version.
            let mut again = read(&path)?;
            again.set_new_id3v23(!v3);
            assert_eq!(again.tag, kind);
            let again = Change::new(&again, edit(Title, "Again"), Writing::default());
            assert_eq!(again.save(&path)?.tag, kind);
            assert_eq!(fs::read(&path)?[..4], bytes[..4]);
            if v3 {
                assert!(contains(&bytes, b"TYER") && contains(&bytes, b"TDAT"));
            }
        }
    }
    Ok(())
}

/// What a save with these modes removes, by tag: each field or key with what it has.
fn lost(data: &Metadata, edits: &Fields, writing: Writing) -> Vec<(TagKind, String, String)> {
    let lost = writing.loses(data, edits).into_iter();
    let lost = lost.map(|Lost { tag, name, values }| (tag, name, values.concat()));
    lost.collect()
}

fn gone(tag: TagKind, name: &str, value: &str) -> (TagKind, String, String) {
    (tag, name.to_owned(), value.to_owned())
}

const REMOVE: Mode = Mode::Remove;

#[test]
fn other_tags_are_removed() -> Result<()> {
    let every = writing(&Writing::OTHERS.map(|kind| (kind, REMOVE)));
    let (_dir, path) = fixture("mp3")?;
    let audio = payload("mp3", &fs::read(&path)?).to_vec();
    three(&path)?;
    let data = read(&path)?;
    // One of them goes, and the other one stays as it is.
    for (kind, other) in [
        (TagKind::Ape, TagKind::Id3v1),
        (TagKind::Id3v1, TagKind::Ape),
    ] {
        let (_dir, path) = fixture("mp3")?;
        three(&path)?;
        let change = Change::new(
            &read(&path)?,
            edit(Title, "New"),
            writing(&[(kind, REMOVE)]),
        );
        let after = change.save(&path)?;
        assert_eq!(after.fields[&Title], ["New"]);
        assert_eq!(after.others.len(), 1, "{kind:?}");
        assert_eq!(after.others[&other], data.others[&other]);
    }
    // Another artist than the shown one is no loss.
    let expected = [
        gone(TagKind::Ape, "Cover Art (Front)", "(data)"),
        gone(TagKind::Ape, "Extra", "keep"),
        gone(TagKind::Id3v1, "Album", "Old album"),
        gone(TagKind::Id3v1, "Comment", "Comment"),
        gone(TagKind::Id3v1, "Genre", "Rock"),
        gone(TagKind::Id3v1, "Date", "1999"),
    ];
    assert_eq!(lost(&data, &edit(Title, "New"), every), expected);
    // Neither is a value that the edit replaces or clears.
    let edits = Fields::from([
        (Title, Vec::new()),
        (Album, texts(&["New"])),
        (Genre, texts(&["Pop"])),
    ]);
    let names = |kind| {
        let lost = lost(&data, &edits, writing(&[(kind, REMOVE)]));
        lost.into_iter()
            .map(|(_, name, _)| name)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(TagKind::Ape), ["Cover Art (Front)", "Extra"]);
    assert_eq!(names(TagKind::Id3v1), ["Comment", "Date"]);
    let after = Change::new(&data, edit(Title, "New"), every).save(&path)?;
    assert!(after.others.is_empty());
    assert_eq!(after.fields[&TrackTotal], ["12"]);
    // Nothing is left behind the audio, and a second time there is nothing to do.
    assert!(fs::read(&path)?.ends_with(&audio));
    let newer = edit(Title, "Newer");
    assert_eq!(lost(&after, &newer, every), []);
    let after = Change::new(&after, newer, every).save(&path)?;
    assert!(after.others.is_empty());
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
        let data = read(&path)?;
        assert!(data.others.contains_key(&kind), "{ext}");
        let edits = edit(Artist, "New");
        let (name, value) = if ext == "wav" {
            ("ISBJ", "Ada")
        } else {
            ("Comment", "Note")
        };
        assert_eq!(lost(&data, &edits, every), [gone(kind, name, value)]);
        let after = Change::new(&data, edits, every).save(&path)?;
        assert!(after.others.is_empty(), "{ext}");
        assert_eq!(after.fields[&Title], ["Old"], "{ext}");
        assert_eq!(after.fields[&Artist], ["New"], "{ext}");
        let file = fs::read(&path)?;
        assert!(!contains(&file, b"Ada") && !contains(&file, b"Note"));
        assert_eq!(payload(ext, &file), payload(ext, &before), "{ext}");
    }
    Ok(())
}

#[test]
fn the_tag_in_view_is_never_removed() -> Result<()> {
    let every = writing(&Writing::OTHERS.map(|kind| (kind, REMOVE)));
    for (ext, kind) in [
        ("mp3", TagKind::Ape),
        ("wv", TagKind::Ape),
        ("wav", TagKind::Riff),
        ("aiff", TagKind::Aiff),
        ("flac", TagKind::Vorbis),
        ("m4a", TagKind::Mp4),
    ] {
        let (_dir, path) = fixture(ext)?;
        if ext == "mp3" {
            let audio = payload("mp3", &fs::read(&path)?).to_vec();
            fs::write(&path, audio)?;
            add_ape(&path, &[("Title", "Old")])?;
            add_legacy(&path, &legacy("Old", "", "", 0))?;
        } else {
            super::write(&path, &edit(Title, "Old"))?;
        }
        let data = read(&path)?;
        assert_eq!(data.tag, kind, "{ext}");
        let after = Change::new(&data, edit(Title, "New"), every).save(&path)?;
        assert_eq!((after.tag, after.untagged), (kind, false), "{ext}");
        assert_eq!(after.fields[&Title], ["New"], "{ext}");
        assert!(after.others.is_empty(), "{ext}");
    }
    // A file with only an `ID3v1` tag gets a new tag with all of its values.
    let (_dir, path) = fixture("mp3")?;
    let audio = payload("mp3", &fs::read(&path)?).to_vec();
    fs::write(&path, &audio)?;
    add_legacy(&path, &legacy("Old", "Somebody", "Comment", 3))?;
    let data = read(&path)?;
    assert!(data.untagged);
    assert_eq!(lost(&data, &edit(Title, "New"), every), []);
    let after = Change::new(&data, edit(Title, "New"), every).save(&path)?;
    assert!(after.others.is_empty() && after.tag == TagKind::Id3v24);
    let fields = [Title, Artist, Album, Date, Comment, TrackNumber, Genre];
    let text = |field| after.fields[&field].concat();
    assert_eq!(
        fields.map(text),
        [
            "New",
            "Somebody",
            "Old album",
            "1999",
            "Comment",
            "3",
            "Rock"
        ]
    );
    assert!(fs::read(&path)?.ends_with(&audio));

    // Only what `ID3v2` can hold goes there.
    let mut short = legacy("Old", "", "", 0);
    short[93..97].copy_from_slice(b"99  ");
    fs::write(&path, [&audio[..], &short].concat())?;
    let data = read(&path)?;
    assert!(data.fields[&Title] == ["Old"] && !data.fields.contains_key(&Date));
    assert_eq!(
        lost(&data, &edit(Title, "New"), every),
        [gone(TagKind::Id3v1, "Date", "99")]
    );
    let after = Change::new(&data, edit(Title, "New"), every).save(&path)?;
    assert!(after.others.is_empty());
    Ok(())
}

/// The same value in another form is no loss.
#[test]
fn only_what_the_shown_tag_lacks_is_lost() -> Result<()> {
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
    let both = writing(&[(TagKind::Ape, REMOVE), (TagKind::Id3v1, REMOVE)]);
    let data = read(&path)?;
    let edits = Fields::from([
        (Title, texts(&["New"])),
        (Artist, Vec::new()),
        // Another tag can have this already.
        (Album, texts(&["Other album"])),
        (TrackNumber, texts(&["4"])),
    ]);
    let cover = gone(TagKind::Ape, "Cover Art (Front)", "(data)");
    assert_eq!(lost(&data, &edits, both), [cover]);
    let change = Change::new(&data, edits, both);
    // A change of the tag that is to be removed makes the list outdated.
    let bytes = fs::read(&path)?;
    let mut changed = bytes.clone();
    let at = changed.windows(8).position(|key| key == b"Rating\x004");
    changed[at.unwrap() + 7] = b'3';
    fs::write(&path, &changed)?;
    assert!(matches!(change.save(&path), Err(Error::TagsChanged)));
    assert!(fs::read(&path)? == changed);
    fs::write(&path, &bytes)?;
    assert!(change.save(&path)?.others.is_empty());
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
    let kinds: Vec<_> = data.others.keys().copied().collect();
    assert_eq!(kinds, [TagKind::Ape, TagKind::Id3v1]);
    let legacy = &data.others[&TagKind::Id3v1];
    assert_eq!(legacy.get("Title"), ["Old"]);
    assert_eq!(legacy.get("Comment"), ["Hidden"]);
    assert_eq!(legacy.get("Track"), ["7"]);

    let remove = writing(&[(TagKind::Id3v1, REMOVE)]);
    assert!(lost(&data, &edit(Title, "New"), remove).contains(&gone(
        TagKind::Id3v1,
        "Comment",
        "Hidden"
    )));
    let after = Change::new(&data, edit(Title, "New"), remove).save(&path)?;
    assert_eq!(after.others.keys().collect::<Vec<_>>(), [&TagKind::Ape]);
    assert!(fs::read(&path)?.ends_with(&start[start.len() - 32..]));

    // What is cleared does not come back from an earlier one.
    fs::write(&path, &tagged)?;
    let update = writing(&[(TagKind::Id3v1, Mode::Update)]);
    let clear = Fields::from([(Comment, Vec::new())]);
    let after = Change::new(&read(&path)?, clear, update).save(&path)?;
    let legacy = &after.others[&TagKind::Id3v1];
    assert!(!legacy.contains("Comment"));
    assert_eq!(legacy.get("Track"), ["7"]);
    let both = writing(&[(TagKind::Ape, REMOVE), (TagKind::Id3v1, REMOVE)]);
    assert!(
        Change::new(&after, edit(Title, "New"), both)
            .save(&path)?
            .others
            .is_empty()
    );
    assert!(fs::read(&path)?.ends_with(&audio));
    Ok(())
}

/// A Lyrics3 tag is only found with the `ID3v1` tag behind it.
#[test]
fn lyrics_go_with_the_old_tag() -> Result<()> {
    let remove = writing(&[(TagKind::Id3v1, REMOVE)]);
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 4, &[frame(*b"TIT2", 0, b"\x03Old")])?;
    add_ape(&path, &[("Title", "Old")])?;
    let start = fs::read(&path)?;
    let tag = legacy("Old", "Artist", "", 0);
    let shared = [
        ("Artist", "Artist"),
        ("Album", "Old album"),
        ("Date", "1999"),
        ("Genre", "Rock"),
    ];
    for (lyrics, own) in [
        (
            "LYRICSBEGINLine\r\nLYRICSEND",
            vec![("Lyrics3 lyrics", "Line\r\n")],
        ),
        ("LYRICSBEGININD0000200ETT00003Old000032LYRICS200", vec![]),
        (
            "LYRICSBEGINLYR00004LineINF00004RockAUT00003KimIMG00005a.jpg000059LYRICS200",
            vec![
                ("Lyrics3 lyrics", "Line"),
                ("Lyrics3 author", "Kim"),
                ("Lyrics3 information", "Rock"),
                ("Lyrics3 images", "a.jpg"),
            ],
        ),
    ] {
        fs::write(&path, [&start[..], lyrics.as_bytes(), &tag].concat())?;
        let data = read(&path)?;
        let mut expected = shared.to_vec();
        expected.extend(own);
        let mut lost = lost(&data, &edit(Title, "New"), remove);
        lost.sort_by_key(|lost| expected.iter().position(|(name, _)| *name == lost.1));
        let expected = expected
            .into_iter()
            .map(|(name, value)| gone(TagKind::Id3v1, name, value));
        assert_eq!(lost, expected.collect::<Vec<_>>(), "{lyrics}");
        // It stays with the tag.
        let update = writing(&[(TagKind::Id3v1, Mode::Update)]);
        Change::new(&data, edit(Title, "Newer"), update).save(&path)?;
        assert!(contains(&fs::read(&path)?, lyrics.as_bytes()));
        let after = Change::new(&read(&path)?, edit(Title, "New"), remove).save(&path)?;
        assert_eq!(after.others.keys().collect::<Vec<_>>(), [&TagKind::Ape]);
        assert!(
            fs::read(&path)?.ends_with(&start[start.len() - 32..]),
            "{lyrics}"
        );
    }

    // With a wrong size, it is not certain where it starts.
    let lyrics = b"LYRICSBEGININD0000200000099LYRICS200";
    fs::write(&path, [&start[..], lyrics, &tag].concat())?;
    let remove = [(TagKind::Id3v1, REMOVE)];
    refuses(
        &path,
        &edit(Title, "New"),
        &remove,
        "the start of the Lyrics3 text",
    )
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
    let data = read(&path)?;
    assert_eq!(
        data.others.keys().collect::<Vec<_>>(),
        [&TagKind::Ape],
        "the end of the file"
    );
    let remove = writing(&[(TagKind::Id3v1, REMOVE)]);
    let after = Change::new(&data, edit(Title, "New"), remove).save(&path)?;
    assert_eq!(after.others, data.others);
    let remove = writing(&[(TagKind::Ape, REMOVE)]);
    let after = Change::new(&after, edit(Title, "Newer"), remove).save(&path)?;
    assert!(after.others.is_empty() && fs::read(&path)?.ends_with(&audio));
    Ok(())
}

/// Check that a save with these modes refuses, with the file as it was, and works without them.
fn refuses(path: &Path, edits: &Fields, modes: &[(TagKind, Mode)], reason: &str) -> Result<()> {
    let before = fs::read(path)?;
    let data = read(path)?;
    let change = Change::new(&data, edits.clone(), writing(modes));
    let error = change.save(path).expect_err(reason).to_string();
    assert!(error.contains(reason), "{error}");
    assert!(fs::read(path)? == before, "{reason}");
    let after = Change::new(&data, edits.clone(), Writing::default()).save(path)?;
    assert_eq!(after.others, data.others);
    Ok(())
}

#[test]
fn a_tag_that_is_not_read_in_full_is_not_written() -> Result<()> {
    const ALWAYS: [(TagKind, Mode); 1] = [(TagKind::Ape, Mode::Always)];
    let title = || edit(Title, "New");
    let damaged = "the tag is damaged";
    for (case, reason) in [
        ("lost header", damaged),
        ("other header", damaged),
        ("uncounted item", damaged),
        ("missing item", "an invalid item size"),
        ("same key", "several items with the same key"),
        ("at the start", "the tag is at the start of the file"),
        ("read-only", "Read-only APE metadata"),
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
        let found = read(&path)?.others.contains_key(&TagKind::Ape);
        assert_eq!(found, case != "missing item", "{case}");
        refuses(&path, &title(), &ALWAYS, reason)?;
        let reason = match case {
            "read-only" => "The APE tag cannot be removed: it is marked as read-only",
            _ => reason,
        };
        refuses(&path, &title(), &[(TagKind::Ape, REMOVE)], reason)?;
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
    let change = Change::new(&read(&path)?, title(), Writing::default());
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
        for mode in [Mode::Always, REMOVE] {
            refuses(&path, &edit(Title, "New"), &[(kind, mode)], reason)?;
        }
        // An edit that has no place in the tag leaves it as it is.
        let update = writing(&[(kind, Mode::Always)]);
        Change::new(&read(&path)?, edit(Mood, "Calm"), update).save(&path)?;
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
        (0, edit(Title, "New"), None, long),
        (3, edit(Title, "New"), Some("3"), &long[..29]),
        (0, edit(TrackTotal, "13"), None, long),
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
        let update = writing(&[(TagKind::Id3v1, Mode::Update)]);
        let change = Change::new(&read(&path)?, edits, update);
        let after = change.save(&path)?;
        let stored_now = &after.others[&TagKind::Id3v1];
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
    let always = writing(&[(TagKind::Id3v1, Mode::Always)]);
    let name = "\u{65e5}\u{672c}";
    let change = Change::new(&read(&path)?, edit(Title, name), always);
    let after = change.save(&path)?;
    assert_eq!(after.fields[&Title], [name]);
    assert!(after.others.is_empty());
    // A tag without a title stays as it is.
    add_legacy(&path, &legacy("", "Artist", "", 0))?;
    let data = read(&path)?;
    let change = Change::new(&data, edit(Title, &format!("{name}!")), always);
    let after = change.save(&path)?;
    assert_eq!(after.others, data.others);
    let legacy_free = fs::read(&path)?;
    fs::write(&path, &legacy_free[..legacy_free.len() - 128])?;
    let after = read(&path)?;
    // Nothing is added without a value either.
    let change = Change::new(&after, Fields::from([(Title, Vec::new())]), always);
    assert!(change.save(&path)?.others.is_empty());
    Ok(())
}
