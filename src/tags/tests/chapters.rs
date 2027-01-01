//! Chapters in a real tag, through the same planner, writer and read-back as a save in the grid.

use super::{
    Artist, Change, Custom, Fields, Result, Title, edit, fields::seed_comments, fixture, frame, fs,
    payload, read, seed_frames, settings,
};
use crate::{
    subtracks::{self, ChapterKind, Rewritten, SongEdits, Source},
    tags::{self, Field, Id3Version, Metadata},
};
use std::path::Path;

fn list(data: &Metadata) -> Vec<subtracks::Listed> {
    subtracks::list(data.in_file(), None, data.properties.duration())
}

fn save(path: &Path, custom: &Custom, songs: &SongEdits, file: &Fields) -> Result<Metadata> {
    let data = tags::read(path, custom)?;
    let new = Rewritten::new(data.in_file(), None, data.properties.duration(), songs).unwrap();
    let others = tags::Others {
        chapters: new.chapters.as_ref(),
        ..tags::Others::default()
    };
    let plan = tags::plan_with(&data, file, None, &others)?;
    Ok(Change::new(&data, plan).save(path)?)
}

fn chapter(name: u8, start: u32, end: u32, title: &[u8]) -> Vec<u8> {
    let mut body = vec![name, 0];
    body.extend(start.to_be_bytes());
    body.extend(end.to_be_bytes());
    body.extend([255; 8]);
    body.extend(frame(*b"TIT2", 0, title));
    body.extend(frame(*b"PRIV", 0, b"example\0\x01\x02\x03"));
    frame(*b"CHAP", 0, &body)
}

#[test]
fn frame_edits_keep_the_gap_the_table_and_unrelated_frames() -> Result<()> {
    for version in [3, 4] {
        let (_dir, path) = fixture("mp3")?;
        let first = chapter(b'a', 0, 15, b"\0One");
        let second = chapter(b'b', 30, 60, b"\0Two");
        let table = frame(*b"CTOC", 0, b"toc\0\x03\x02a\0b\0");
        seed_frames(&path, version, &[second, table.clone(), first.clone()])?;
        let before = fs::read(&path)?;
        let data = read(&path)?;
        let songs = list(&data);
        assert_eq!(songs.len(), 2);
        assert_eq!(songs[0].part.end.unwrap().as_millis(), 30);
        assert_eq!(songs[1].own(Title), ["Two"]);
        let custom = settings(|rules| {
            rules.id3 = Id3Version::Same;
            rules.remove_unmapped = true;
        });
        let mut fields = edit(Title, "Début");
        fields.insert(Artist, vec!["Kim".into()]);
        let saved = save(
            &path,
            &custom,
            &SongEdits::from([(2, fields)]),
            &edit(Title, "Live"),
        )?;
        let after = fs::read(&path)?;
        assert_eq!(payload("mp3", &before), payload("mp3", &after));
        assert!(super::contains(&after, &table));
        assert!(super::contains(&after, &first));
        assert_eq!(after.windows(8).filter(|s| *s == b"example\0").count(), 2);
        let songs = list(&saved);
        assert_eq!(songs[0].own(Title), ["One"]);
        assert_eq!(songs[1].own(Title), ["Début"]);
        assert_eq!(songs[1].own(Artist), ["Kim"]);
        assert_eq!(saved.fields[&Title], ["Live"]);
    }
    Ok(())
}

/// A frame of any length, as a tag of this version has it.
pub(super) fn long(version: u8, id: [u8; 4], flags: u8, body: &[u8]) -> Vec<u8> {
    let size = tags::to_frame_len(body.len(), version == 4).unwrap();
    [&id, size.as_slice(), &[0, flags], body].concat()
}

fn chapter_with(version: u8, name: u8, start: u32, children: &[Vec<u8>]) -> Vec<u8> {
    let times = [start, start + 20].map(u32::to_be_bytes);
    let header = [&[name, 0], times.as_flattened(), &[255; 8]].concat();
    long(version, *b"CHAP", 0, &[header, children.concat()].concat())
}

/// A tag of any length.
pub(super) fn long_tag(version: u8, frames: &[Vec<u8>]) -> Vec<u8> {
    let frames = frames.concat();
    let size = tags::to_frame_len(frames.len(), true).unwrap();
    [b"ID3", &[version, 0, 0][..], &size, &frames].concat()
}

fn seed_long(path: &Path, version: u8, frames: &[Vec<u8>]) -> Result<()> {
    super::seed_tag(path, &long_tag(version, frames))
}

#[test]
fn chapters_with_long_titles_and_pictures_can_be_saved_in_both_versions() -> Result<()> {
    use Id3Version::{Same, V3, V4};
    let title = "A long title ".repeat(12);
    let text = [b"\0", title.as_bytes()].concat();
    let picture = [b"\0image/jpeg\0\x03\0".as_slice(), &[0x55; 5000]].concat();
    for (version, id3) in [(3, V4), (3, V3), (4, V3), (4, V4), (3, Same)] {
        let children = [
            long(version, *b"TIT2", 0, &text),
            long(version, *b"APIC", 0, &picture),
        ];
        let frames = [
            chapter_with(version, b'a', 0, &children),
            chapter_with(version, b'b', 30, &children),
        ];
        let (_dir, path) = fixture("mp3")?;
        seed_long(&path, version, &frames)?;
        let custom = settings(|rules| rules.id3 = id3);
        // The scan leaves pictures out, which must not make a difference to the save.
        let data = tags::read(&path, &custom)?;
        assert!(!data.tags.chapters.as_ref().unwrap().replaceable);
        assert_eq!(list(&data)[1].own(Title), [title.trim()]);
        let data = save(&path, &custom, &SongEdits::new(), &edit(Title, "Live"));
        let data = data.map_err(|error| format!("{version} {id3:?}: {error}"))?;
        assert_eq!(list(&data)[0].own(Title), [title.trim()]);
        let edits = SongEdits::from([(2, edit(Title, "Début"))]);
        let data = save(&path, &custom, &edits, &Fields::new())?;
        assert_eq!(list(&data)[1].own(Title), ["Début"]);
        let bytes = fs::read(&path)?;
        let kept = bytes.windows(picture.len()).filter(|part| *part == picture);
        assert_eq!(kept.count(), 2, "{version} {id3:?}");
    }
    Ok(())
}

#[test]
fn chapters_follow_the_version_that_a_save_writes() -> Result<()> {
    let children = |genre: &[u8]| {
        [
            frame(*b"TPE1", 0, b"\x03Ada\0Bo"),
            frame(*b"TCON", 0, genre),
        ]
    };
    let own = |data: &Metadata, field| list(data)[1].own(field).to_vec();
    for (version, genre, id3, artists, genres) in [
        (
            4,
            &b"\x03Rock\0Pop"[..],
            Id3Version::V3,
            &["Ada; Bo"][..],
            &["Rock; Pop"][..],
        ),
        (
            3,
            b"\0(4)Eurodisco",
            Id3Version::V4,
            &["Ada", "Bo"],
            &["4", "Eurodisco"],
        ),
    ] {
        let (_dir, path) = fixture("mp3")?;
        let frames = [
            chapter_with(version, b'a', 0, &[]),
            chapter_with(version, b'b', 30, &children(genre)),
        ];
        seed_long(&path, version, &frames)?;
        let custom = settings(|rules| rules.id3 = id3);
        let edits = SongEdits::from([(1, edit(Title, "Début"))]);
        let data = save(&path, &custom, &edits, &edit(Title, "Live"))?;
        assert_eq!(own(&data, Artist), artists);
        assert_eq!(own(&data, Field::Genre), genres);
        assert_eq!(list(&data)[0].own(Title), ["Début"]);
    }
    Ok(())
}

#[test]
fn a_chapter_without_an_end_or_with_its_length_in_front_can_be_edited() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let first = chapter(b'a', 0, 0, b"\0One");
    let second = chapter(b'b', 30, 0, b"\0Two");
    let content = &second[10..];
    let size = u8::try_from(content.len())?;
    let content = [&[0, 0, 0, size], content].concat();
    let second = long(4, *b"CHAP", 3, &content);
    seed_frames(&path, 4, &[first.clone(), second])?;
    let edits = SongEdits::from([(2, edit(Title, "Début"))]);
    let data = save(&path, &Custom::default(), &edits, &Fields::new())?;
    assert_eq!(list(&data)[1].own(Title), ["Début"]);
    assert!(super::contains(&fs::read(&path)?, &first));
    Ok(())
}

#[test]
fn title_only_lists_do_not_conflict_with_an_artist_and_keep_their_other_comments() -> Result<()> {
    let (_dir, path) = fixture("opus")?;
    let comments = [
        ("CHAPTER001", "00:00:00.000"),
        ("CHAPTER001NAME", "One"),
        ("CHAPTER001URL", "example"),
        ("CHAPTER001URL", "other"),
        ("CHAPTER002", "00:00:00.025"),
        ("CHAPTER002NAME", "Two"),
        ("UNRELATED", "gone"),
    ];
    seed_comments(&path, &comments)?;
    let data = read(&path)?;
    let length = data.properties.duration();
    let source = subtracks::find(data.in_file(), None, length)
        .next()
        .unwrap()
        .source;
    assert_eq!(source, Source::Chapters(ChapterKind::Vorbis));
    assert!(source.misfit(Artist, "Ada").is_some());
    let beside = subtracks::Beside::planned(
        "PERFORMER \"Ada\"\nFILE \"tone.opus\" WAVE\n\
        TRACK 01 AUDIO\nTITLE \"One\"\nINDEX 01 00:00:00\n\
        TRACK 02 AUDIO\nTITLE \"Two\"\nINDEX 01 00:00:02\n",
    );
    assert_eq!(
        subtracks::check(data.in_file(), Some(&beside), length),
        None
    );
    let source = subtracks::find(data.in_file(), Some(&beside), length)
        .next()
        .unwrap()
        .source;
    assert_eq!(source, Source::Beside);
    let custom = settings(|rules| rules.remove_unmapped = true);
    let songs = SongEdits::from([
        (1, Fields::from([(Field::Title, Vec::new())])),
        (2, edit(Title, "End")),
    ]);
    let data = save(&path, &custom, &songs, &Fields::new())?;
    assert_eq!(
        super::vorbis(&data).get("CHAPTER001URL"),
        ["example", "other"]
    );
    assert!(!super::vorbis(&data).contains("UNRELATED"));
    assert_eq!(list(&data)[0].own(Title), &[] as &[String]);
    assert_eq!(list(&data)[1].own(Title), ["End"]);
    Ok(())
}

#[test]
fn both_chapter_formats_in_an_audiobook_follow_edits() -> Result<()> {
    let (_dir, path) = fixture("m4a")?;
    for leave_out in [None, Some(b"chap"), Some(b"chpl")] {
        let mut bytes = include_bytes!("chapters.m4b").to_vec();
        if let Some(name) = leave_out {
            let at = bytes.windows(4).position(|part| part == name).unwrap();
            bytes[at..at + 4].copy_from_slice(b"free");
        }
        fs::write(&path, bytes)?;
        let audio = super::mp4::audio(&path)?;
        assert_eq!(list(&read(&path)?)[1].own(Title), ["Two"]);
        for name in ["A longer chapter – 二", ""] {
            let songs = SongEdits::from([(2, edit(Title, name))]);
            let data = save(&path, &Custom::default(), &songs, &edit(Artist, "Jo"))?;
            let songs = list(&data);
            assert_eq!(songs[0].own(Title), ["One"]);
            assert_eq!(songs[1].own(Title).join(""), name);
            assert_eq!(songs[1].part.start.as_millis(), 1000);
            assert_eq!(super::mp4::audio(&path)?, audio);
        }
    }
    Ok(())
}

#[test]
fn each_chapter_in_its_own_chunk_follows_title_edits() -> Result<()> {
    // ffmpeg -f lavfi -i sine=d=3:r=8000 -c:a aac -b:a 16k -fflags +bitexact -flags:a +bitexact
    // With mp4chaps 2.1.4 --import and again with --optimize. One, Two and Three start a second
    // apart. Optimizing puts the text at the end of the audio instead of in a separate mdat.
    let (_dir, path) = fixture("m4a")?;
    for book in [
        &include_bytes!("mp4v2.m4a")[..],
        &include_bytes!("mp4v2-optimized.m4a")[..],
    ] {
        fs::write(&path, book)?;
        let sound = super::mp4::audio(&path)?;
        assert_eq!(list(&read(&path)?)[2].own(Title), ["Three"]);
        for (one, two) in [("New", "Two"), ("Opening", "短"), ("A", "A longer middle")] {
            let edits = SongEdits::from([(1, edit(Title, one)), (2, edit(Title, two))]);
            let data = save(&path, &Custom::default(), &edits, &Fields::new())?;
            let songs = list(&data);
            assert_eq!(songs[0].own(Title), [one]);
            assert_eq!(songs[1].own(Title), [two]);
            assert_eq!(songs[2].own(Title), ["Three"]);
            assert_eq!(songs[2].part.start.as_millis(), 2000);
            assert_eq!(super::mp4::audio(&path)?, sound);
        }
    }
    Ok(())
}

#[test]
fn a_chunk_of_sound_cannot_extend_into_the_chapter_titles() -> Result<()> {
    let (_dir, path) = fixture("m4a")?;
    let mut bytes = include_bytes!("mp4v2-optimized.m4a").to_vec();
    // Increase the last audio sample by one byte so it ends inside the first title.
    let table = bytes.windows(4).position(|w| w == b"stsz").unwrap();
    let size = u32::from_be_bytes(bytes[table - 4..table].try_into()?) as usize;
    bytes[table - 4 + size - 1] += 1;
    fs::write(&path, &bytes)?;
    let edits = SongEdits::from([(1, edit(Title, "New"))]);
    assert!(tags::mp4::chapters::write(&path, &subtracks::chapters::Write::Edit(edits)).is_err());
    assert_eq!(fs::read(&path)?, bytes);
    Ok(())
}

#[test]
fn tracks_before_a_broken_tail_are_read_but_not_rewritten() -> Result<()> {
    let (dir, path) = fixture("m4a")?;
    let book = include_bytes!("chapters.m4b");
    let mut tag = [0; 128];
    tag[..3].copy_from_slice(b"TAG");
    for bytes in [
        book[..book.len() - 10].to_vec(),
        [&book[..], &tag].concat(),
        [&book[..], b"tail"].concat(),
    ] {
        let mp4 = dir.path().join("book.mp4");
        fs::write(&mp4, &bytes)?;
        assert_eq!(tags::video::inspect(&mp4)?.format, None);
        fs::write(&path, &bytes)?;
        if bytes.len() < book.len() {
            // The chapter samples come before the missing audio. The properties reader
            // needs the entire audio, so check the chapters separately in this case.
            let file = fs::File::open(&path)?;
            let binary = tags::mp4::chapters::read(&file, None)?.list.unwrap();
            assert_eq!(binary.songs.songs[1].values[&Title], ["Two"]);
        } else {
            assert_eq!(list(&read(&path)?)[1].own(Title), ["Two"]);
        }
        let edits = SongEdits::from([(1, edit(Title, "New"))]);
        assert!(
            tags::mp4::chapters::write(&path, &subtracks::chapters::Write::Edit(edits)).is_err()
        );
        assert_eq!(fs::read(&path)?, bytes);
    }
    Ok(())
}

#[test]
fn a_fragmented_recording_has_no_chapter_list_in_the_index() -> Result<()> {
    let (_dir, path) = fixture("m4a")?;
    for book in [
        &include_bytes!("fragmented.m4a")[..],
        &include_bytes!("fragments-after-start.m4a")[..],
    ] {
        fs::write(&path, book)?;
        let data = read(&path)?;
        assert!(data.tags.chapters.is_none());
        let mut indexed = data.tags.clone();
        indexed.mp4_layout_blocks_chapters = false;
        assert_eq!(indexed, data.tags);
        assert!(indexed.same(&data.tags));
        let reason = subtracks::chapters::possible(&data).unwrap_err();
        assert!(reason.contains("MP4 layout"), "{reason}");
    }
    Ok(())
}

#[test]
fn chapters_before_the_fragments_are_read_but_not_rewritten() -> Result<()> {
    let (_dir, path) = fixture("m4a")?;
    let book = include_bytes!("fragments-with-chapters.m4a");
    fs::write(&path, book)?;
    let titles = list(&read(&path)?);
    let titles = titles.iter().map(|song| song.own(Title).concat());
    assert_eq!(titles.collect::<Vec<_>>(), ["One", "Two"]);
    let edits = SongEdits::from([(1, edit(Title, "New"))]);
    assert!(tags::mp4::chapters::write(&path, &subtracks::chapters::Write::Edit(edits)).is_err());
    assert_eq!(fs::read(&path)?, book);
    Ok(())
}

#[test]
fn an_unreadable_file_does_not_supply_chapters() -> Result<()> {
    let (_dir, path) = fixture("m4a")?;
    let file = fs::File::options().write(true).open(path)?;
    assert!(tags::mp4::chapters::read(&file, None).is_err());
    Ok(())
}

#[test]
fn conflicting_chapters_and_tracks_with_a_different_timeline_stay_alone() -> Result<()> {
    let (_dir, path) = fixture("m4a")?;
    let original = include_bytes!("chapters.m4b");
    let at = |name| original.windows(4).rposition(|part| part == name).unwrap();
    for index in [at(b"elst") + 19, at(b"chap") + 7, at(b"chpl") + 22] {
        let mut bytes = original.to_vec();
        bytes[index] += 1;
        fs::write(&path, &bytes)?;
        let data = read(&path)?;
        assert!(data.tags.chapters.is_none());
        assert!(subtracks::chapters::possible(&data).is_err());
        let edits = SongEdits::from([(1, edit(Title, "New"))]);
        assert!(
            tags::mp4::chapters::write(&path, &subtracks::chapters::Write::Edit(edits)).is_err()
        );
        assert_eq!(fs::read(&path)?, bytes);
    }
    Ok(())
}

fn arrange(path: &Path, custom: &Custom, starts: &[u64], edits: &SongEdits) -> Result<Metadata> {
    let data = tags::read(path, custom)?;
    let positions = starts.iter().copied().map(subtracks::Position::millis);
    let change = subtracks::ChapterChange::arrange(&data, positions, edits)
        .unwrap()
        .unwrap();
    let others = tags::Others {
        chapters: Some(&change),
        ..tags::Others::default()
    };
    let plan = tags::plan_with(&data, &Fields::new(), None, &others)?;
    Ok(Change::new(&data, plan).save(path)?)
}

#[test]
fn the_editor_can_add_replace_and_remove_chapters() -> Result<()> {
    for ext in [
        "mp3", "mp2", "wav", "aiff", "ogg", "opus", "spx", "oga", "m4a",
    ] {
        let (_dir, path) = fixture(ext)?;
        let custom = Custom::default();
        let original = fs::read(&path)?;
        let mut first = edit(Title, "Début");
        first.insert(Artist, vec!["Kim".into()]);
        let edits = SongEdits::from([(1, first), (2, edit(Title, "二"))]);
        let data = arrange(&path, &custom, &[0, 20], &edits)?;
        let songs = list(&data);
        assert_eq!(songs.len(), 2, "{ext}");
        assert_eq!(songs[1].part.start.as_millis(), 20);
        assert_eq!(songs[1].own(Title), ["二"]);
        if matches!(ext, "mp3" | "mp2" | "wav" | "aiff") {
            assert_eq!(songs[0].own(Artist), ["Kim"]);
        } else {
            assert_eq!(songs[0].own(Artist), &[] as &[String]);
        }
        let data = arrange(&path, &custom, &[0, 15, 30], &edits)?;
        let songs = list(&data);
        assert_eq!(songs.len(), 3);
        assert_eq!(songs[1].part.start.as_millis(), 15);
        assert_eq!(songs[2].own(Title), &[] as &[String]);
        let data = arrange(&path, &custom, &[], &SongEdits::new())?;
        assert_eq!(list(&data), []);
        assert_eq!(
            payload(ext, &original),
            payload(ext, &fs::read(&path)?),
            "{ext}"
        );
    }
    Ok(())
}

#[test]
fn the_editor_leaves_chapter_tracks_tables_and_extra_fields_in_place() -> Result<()> {
    use crate::subtracks::chapters::possible;
    let (_dir, path) = fixture("m4a")?;
    fs::write(&path, include_bytes!("chapters.m4b"))?;
    assert!(possible(&read(&path)?).unwrap_err().contains("QuickTime"));
    let (_dir, path) = fixture("mp3")?;
    let first = chapter(b'a', 0, 15, b"\0One");
    let second = chapter(b'b', 30, 60, b"\0Two");
    seed_frames(&path, 4, &[first, second])?;
    assert!(possible(&read(&path)?).is_err()); // Both have PRIV frames.
    let nested = frame(*b"CTOC", 0, b"toc\0\x03\x01other\0");
    let inner = frame(*b"CTOC", 0, b"other\0\x01\x02a\0b\0");
    seed_frames(&path, 4, &[nested, inner])?;
    assert!(possible(&read(&path)?).is_err());
    let (_dir, path) = fixture("opus")?;
    seed_comments(
        &path,
        &[
            ("CHAPTER000", "00:00:00.000"),
            ("CHAPTER001", "00:00:00.020"),
            ("CHAPTER000URL", "example"),
        ],
    )?;
    assert!(possible(&read(&path)?).is_err());
    Ok(())
}

#[test]
fn the_editor_uses_the_chosen_id3_version_and_the_end_of_the_recording() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let custom = settings(|rules| rules.id3 = Id3Version::V3);
    let edits = SongEdits::from([(1, edit(Title, "Début")), (2, edit(Title, "二"))]);
    let data = arrange(&path, &custom, &[0, 30], &edits)?;
    assert_eq!(list(&data)[0].own(Title), ["Début"]);
    let bytes = fs::read(&path)?;
    assert_eq!(&bytes[..4], b"ID3\x03");
    let end = u32::try_from((data.properties.duration().as_nanos() + 500_000) / 1_000_000)?;
    let at = bytes
        .windows(4)
        .rposition(|window| window == b"ch2\0")
        .unwrap();
    assert_eq!(&bytes[at + 4..at + 8], &30_u32.to_be_bytes());
    assert_eq!(&bytes[at + 8..at + 12], &end.to_be_bytes());
    let custom =
        settings(|rules| rules.choose(tags::Format::Mp3, tags::Location::Id3, tags::Use::Read));
    assert!(subtracks::chapters::possible(&tags::read(&path, &custom)?).is_err());
    Ok(())
}

#[test]
fn the_editor_keeps_an_explicit_end_until_a_border_moves() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let custom = Custom::default();
    let starts = [0, 30];
    arrange(&path, &custom, &starts, &SongEdits::new())?;
    let mut bytes = fs::read(&path)?;
    let end = bytes
        .windows(4)
        .rposition(|window| window == b"ch1\0")
        .unwrap()
        + 8;
    bytes[end..end + 4].copy_from_slice(&15_u32.to_be_bytes());
    fs::write(&path, bytes)?;
    let edits = SongEdits::from([(1, edit(Title, "Début"))]);
    let data = arrange(&path, &custom, &starts, &edits)?;
    assert_eq!(list(&data)[0].own(Title), ["Début"]);
    assert_eq!(&fs::read(&path)?[end..end + 4], &15_u32.to_be_bytes());
    arrange(&path, &custom, &[0, 40], &edits)?;
    assert_eq!(&fs::read(&path)?[end..end + 4], &40_u32.to_be_bytes());
    Ok(())
}

#[test]
fn chapter_starts_must_be_distinct_in_the_file_and_before_its_end() -> Result<()> {
    use subtracks::{ChapterChange, Position};
    let (_dir, path) = fixture("opus")?;
    let data = read(&path)?;
    let starts = [Position::START, Position::ticks(1, 48_000)];
    let edits = SongEdits::new();
    assert!(ChapterChange::arrange(&data, starts, &edits).is_err());
    let starts = [Position::START, Position::millis(60_000)];
    assert!(ChapterChange::arrange(&data, starts, &edits).is_err());
    assert!(ChapterChange::arrange(&data, [], &edits).unwrap().is_none());
    Ok(())
}
