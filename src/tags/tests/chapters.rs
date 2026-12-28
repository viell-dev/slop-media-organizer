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
    subtracks::list(&data.tags, None, data.properties.duration())
}

fn save(path: &Path, custom: &Custom, songs: &SongEdits, file: &Fields) -> Result<Metadata> {
    let data = tags::read(path, custom)?;
    let new = Rewritten::new(&data.tags, None, data.properties.duration(), songs).unwrap();
    let plan = tags::plan_with_songs(&data, file, None, &[], new.chapters.as_ref())?;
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
    let source = subtracks::find(&data.tags, None, length)
        .next()
        .unwrap()
        .source;
    assert_eq!(source, Source::Chapters(ChapterKind::Vorbis));
    assert!(source.misfit(Artist, "Ada").is_some());
    let beside = subtracks::Beside {
        stamp: subtracks::SheetStamp {
            size: 1,
            modified_ns: 1,
        },
        text: Some(
            "PERFORMER \"Ada\"\nFILE \"tone.opus\" WAVE\n\
            TRACK 01 AUDIO\nTITLE \"One\"\nINDEX 01 00:00:00\n\
            TRACK 02 AUDIO\nTITLE \"Two\"\nINDEX 01 00:00:02\n"
                .into(),
        ),
    };
    assert_eq!(subtracks::check(&data.tags, Some(&beside), length), None);
    let source = subtracks::find(&data.tags, Some(&beside), length)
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
fn conflicting_chapters_and_tracks_with_a_different_timeline_stay_alone() -> Result<()> {
    let (_dir, path) = fixture("m4a")?;
    let original = include_bytes!("chapters.m4b");
    let at = |name| original.windows(4).rposition(|part| part == name).unwrap();
    for index in [at(b"elst") + 19, at(b"chap") + 7, at(b"chpl") + 22] {
        let mut bytes = original.to_vec();
        bytes[index] += 1;
        fs::write(&path, &bytes)?;
        let file = fs::File::open(&path)?;
        assert!(tags::mp4::chapters::read(&file).is_none());
        let edits = SongEdits::from([(1, edit(Title, "New"))]);
        assert!(tags::mp4::chapters::edit(&path, &edits).is_err());
        assert_eq!(fs::read(&path)?, bytes);
    }
    Ok(())
}
