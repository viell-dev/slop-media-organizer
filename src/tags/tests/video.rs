//! Reading videos of every kind, and leaving them as they are.

use std::{fs, path::Path, time::Duration};

use super::super::*;

fn folder() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/videos")
}

#[test]
fn each_kind_of_video_is_read() {
    for (extension, container) in [
        ("avi", Container::Avi),
        ("flv", Container::Flash),
        ("m2ts", Container::MpegTs),
        ("m4v", Container::Mp4),
        ("mkv", Container::Matroska),
        ("mov", Container::QuickTime),
        ("mp4", Container::Mp4),
        ("mpg", Container::MpegPs),
        ("ogv", Container::Ogg),
        ("ts", Container::MpegTs),
        ("webm", Container::WebM),
        ("wmv", Container::Asf),
    ] {
        let data = read(
            &folder().join(format!("video.{extension}")),
            &Custom::default(),
        );
        let data = data.unwrap_or_else(|error| panic!("{extension}: {error}"));
        assert_eq!(data.format, Format::Video(container), "{extension}");
        assert_eq!(Format::from_code(data.format.code()), Some(data.format));
        assert!(data.format.goes_by(extension));
        assert_eq!(data.resolution, Some((64, 48)), "{extension}");
        let properties = &data.properties;
        let length = properties.duration();
        let expected = Duration::from_millis(250)..Duration::from_millis(500);
        assert!(expected.contains(&length), "{extension}: {length:?}");
        assert_eq!(properties.channels(), Some(1), "{extension}");
        let rate = if extension == "webm" { 48_000 } else { 44_100 };
        assert_eq!(properties.sample_rate(), Some(rate), "{extension}");
        assert!(properties.overall_bitrate().is_some_and(|rate| rate > 100));

        // The tags of MP4 are those of a song. Others are not read yet.
        let title = data.fields.get(&Field::Title);
        let expected = (container == Container::Mp4).then(|| vec!["A title".to_owned()]);
        assert_eq!(title, expected.as_ref(), "{extension}");
    }
}

/// The name only decides if the content does not tell.
#[test]
fn a_video_is_what_it_has_inside() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Named wrongly.avi");
    fs::copy(folder().join("video.mkv"), &path).unwrap();
    let format = read(&path, &Custom::default()).unwrap().format;
    assert_eq!(format, Format::Video(Container::Matroska));

    // A recording that starts in the middle of a packet, and one with something before it.
    let stream = fs::read(folder().join("video.ts")).unwrap();
    let path = dir.path().join("Recording.ts");
    fs::write(&path, &stream[100..]).unwrap();
    assert!(is_stream(&path).unwrap());
    assert_eq!(video::container(&path).unwrap(), Some(Container::MpegTs));
    let path = dir.path().join("code.ts");
    fs::write(&path, "export const Greeting = \"Good day\";\n".repeat(60)).unwrap();
    assert!(!is_stream(&path).unwrap());

    let path = dir.path().join("Broken.mkv");
    fs::write(&path, "This is no video.").unwrap();
    let error = read(&path, &Custom::default()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "The video cannot be played: it is not a recognized audio or video file"
    );
    assert_eq!(error.reason(), error.to_string());
}

/// An audiobook in an MP4 file, whose second track is of another kind and has the titles of its
/// chapters or not.
fn book(second: [u8; 4], chapters: bool) -> Vec<u8> {
    let mut bytes = include_bytes!("chapters.m4b").to_vec();
    let mut change = |name: &[u8], after: usize, from: &[u8], to: &[u8]| {
        let mut at = 0;
        let mut changed = false;
        while let Some(next) = bytes[at..].windows(4).position(|part| part == name) {
            at += next + 4;
            if bytes[at + after - 4..][..4] == *from {
                bytes[at + after - 4..][..4].copy_from_slice(to);
                changed = true;
            }
        }
        assert!(changed || from == to);
    };
    // The kind of a track is 8 bytes after the name of its atom.
    change(b"hdlr", 12, b"text", &second);
    if !chapters {
        change(b"tref", 8, b"chap", b"cdsc");
    }
    bytes
}

/// An MP4 file is a song or a video by its tracks. If they do not tell, its name does.
#[test]
fn an_mp4_file_is_a_song_if_it_has_no_video() {
    let dir = tempfile::tempdir().unwrap();
    let (audiobook, film) = (book(*b"text", true), book(*b"vide", false));
    // Its chapters have pictures.
    let podcast = book(*b"vide", true);
    let video = Some(Container::Mp4);
    for (name, bytes, expected) in [
        ("Book.m4b", &audiobook[..], None),
        ("Song.MP4", &audiobook, None),
        ("Podcast.m4a", &podcast, None),
        ("Podcast.mp4", &podcast, None),
        ("Film.mp4", &film, video),
        ("Film.m4a", &film, video),
        ("Film.mp3", &film, video),
        ("Film", &film, video),
        // As far as a download has come, without the kinds of the tracks.
        ("Part.mp4", &audiobook[..300], video),
        ("Part.m4a", &audiobook[..300], None),
        ("Cut.m4a", &audiobook[..audiobook.len() - 9], None),
        ("Empty.mp4", b"", video),
        ("Text.mp4", b"This is no video at all.", video),
        ("Text.mp3", b"This is no song at all.", None),
    ] {
        let path = dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        assert_eq!(video::container(&path).unwrap(), expected, "{name}");
    }
}

/// A video that is named like a song is still none, so that a save does not write to it.
#[test]
fn a_video_with_the_name_of_a_song_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let custom = Custom::default();
    let video = fs::read(folder().join("video.mp4")).unwrap();
    for name in ["Clip.m4a", "Clip.mp3", "Clip"] {
        let path = dir.path().join(name);
        fs::write(&path, &video).unwrap();
        let data = read(&path, &custom).unwrap();
        assert_eq!(data.format, Format::Video(Container::Mp4), "{name}");
        assert_eq!(data.fields[&Field::Title], ["A title"]);
        let edits = Fields::from([(Field::Title, vec!["Another title".to_owned()])]);
        assert!(write(&path, &edits, &custom).is_err(), "{name}");
        let steps = plan(&data, &edits, Some(&Kept::default())).unwrap().steps;
        assert!(steps.is_empty(), "{name}: {steps:?}");
        assert!(fs::read(&path).unwrap() == video, "{name}");
    }
}

/// What the user enters stays in the library, and the file is not touched.
#[test]
fn a_save_leaves_videos_alone() {
    let custom = Custom::default();
    let edits = Fields::from([
        (Field::Title, vec!["Another title".to_owned()]),
        (Field::Artist, Vec::new()),
        (Field::Album, vec!["An album".to_owned()]),
    ]);
    for extension in ["m4v", "mkv"] {
        let data = read(&folder().join(format!("video.{extension}")), &custom).unwrap();
        let plan = plan(&data, &edits, Some(&Kept::default())).unwrap();
        assert!(plan.steps.is_empty(), "{extension}: {:?}", plan.steps);
        let mut kept = Kept::default();
        kept.apply(plan.library.clone());
        for (field, values) in &edits {
            let in_file = data.fields.get(field).cloned().unwrap_or_default();
            let shown = kept.values(*field, &in_file).unwrap_or(&in_file);
            assert_eq!(shown, values.as_slice(), "{extension}: {field:?}");
            let remark = kept.remark((*field, None), data.in_file());
            let expected = "Only in the library: The app does not write tags to videos yet";
            let differs = *values != in_file;
            assert_eq!(
                remark.as_deref(),
                differs.then_some(expected),
                "{extension}: {field:?}"
            );
        }
    }
}
