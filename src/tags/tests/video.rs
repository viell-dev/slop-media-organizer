//! Reading videos of every kind, and saving the tags of those that can have some.

use std::{fs, path::Path, process::Command, time::Duration};

use super::super::{save::Change, *};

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
    assert!(is_video(&path).unwrap());
    assert_eq!(video::container(&path).unwrap(), Some(Container::MpegTs));
    let path = dir.path().join("code.ts");
    fs::write(&path, "export const Greeting = \"Good day\";\n".repeat(60)).unwrap();
    assert!(!is_video(&path).unwrap());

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

/// The packets of all streams, as `FFmpeg` reads them, or `None` without it.
fn packets(path: &Path) -> Option<Vec<u8>> {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-xerror", "-i"])
        .arg(path)
        .args(["-map", "0", "-c", "copy", "-f", "framemd5", "-"])
        .output()
        .ok()?;
    assert!(output.status.success() && !output.stdout.is_empty());
    Some(output.stdout)
}

/// An MP4 video has the tags of a song, whatever its name is, and its picture and sound stay.
#[test]
fn a_save_writes_the_tags_of_an_mp4_video() {
    let dir = tempfile::tempdir().unwrap();
    let custom = Custom::default();
    let long = "A longer title than before. ".repeat(60);
    for name in ["Clip.mp4", "Clip.m4v", "Clip.m4a", "Clip.mp3", "Clip"] {
        let path = dir.path().join(name);
        let extension = if name == "Clip.m4v" { "m4v" } else { "mp4" };
        fs::copy(folder().join(format!("video.{extension}")), &path).unwrap();
        let before = packets(&path);
        for title in ["Another title", long.trim(), "Short"] {
            let data = read(&path, &custom).unwrap();
            assert_eq!(data.format, Format::Video(Container::Mp4), "{name}");
            let edits = Fields::from([
                (Field::Title, vec![title.to_owned()]),
                (Field::Artist, vec!["One".to_owned(), "Two".to_owned()]),
                (Field::Rating, vec!["4.5".to_owned()]),
            ]);
            let plan = plan(&data, &edits, Some(&Kept::default())).unwrap();
            assert!(plan.library.is_empty(), "{name}: {:?}", plan.library);
            let saved = Change::new(&data, plan).save(&path).unwrap();
            for data in [saved, read(&path, &custom).unwrap()] {
                assert_eq!(data.format, Format::Video(Container::Mp4), "{name}");
                assert_eq!(data.resolution, Some((64, 48)), "{name}");
                for (field, values) in &edits {
                    assert_eq!(data.fields.get(field), Some(values), "{name}: {field:?}");
                }
            }
            assert!(packets(&path) == before, "{name}: {title}");
        }
    }
}

/// Songs and videos in MP4 files each have settings of their own.
#[test]
fn a_save_leaves_mp4_videos_alone_if_the_settings_say_so() {
    let mut custom = Custom::default();
    let mut rules = Rules::default();
    let video = Format::Video(Container::Mp4);
    rules.choose(video, Location::Mp4, Use::Read);
    assert_eq!(rules.of(video, Location::Mp4), Use::Read);
    assert_eq!(rules.of(Format::M4a, Location::Mp4), Use::Write);
    custom.set_rules(rules);
    let data = read(&folder().join("video.mp4"), &custom).unwrap();
    assert_eq!(data.fields[&Field::Title], ["A title"]);
    let edits = Fields::from([(Field::Title, vec!["Another title".to_owned()])]);
    let plan = plan(&data, &edits, Some(&Kept::default())).unwrap();
    assert!(plan.steps.is_empty(), "{:?}", plan.steps);
    let mut kept = Kept::default();
    kept.apply(plan.library.clone());
    let remark = kept.remark((Field::Title, None), data.in_file());
    let expected = "Only in the library: The settings give this tag no field that a save writes in \
                    such files";
    assert_eq!(remark.as_deref(), Some(expected));
}

/// What the user enters for any other video stays in the library, and the file is not touched.
#[test]
fn a_save_leaves_other_videos_alone() {
    let custom = Custom::default();
    let edits = Fields::from([
        (Field::Title, vec!["Another title".to_owned()]),
        (Field::Album, vec!["An album".to_owned()]),
    ]);
    for extension in [
        "avi", "flv", "m2ts", "mkv", "mov", "mpg", "ogv", "ts", "webm", "wmv",
    ] {
        let data = read(&folder().join(format!("video.{extension}")), &custom).unwrap();
        let plan = plan(&data, &edits, Some(&Kept::default())).unwrap();
        assert!(plan.steps.is_empty(), "{extension}: {:?}", plan.steps);
        let mut kept = Kept::default();
        kept.apply(plan.library.clone());
        for (field, values) in &edits {
            let shown = kept.values(*field, &[""; 0]);
            assert_eq!(shown, Some(&values[..]), "{extension}: {field:?}");
            let remark = kept.remark((*field, None), data.in_file());
            let expected = "Only in the library: The app cannot write tags to this kind of video";
            assert_eq!(remark.as_deref(), Some(expected), "{extension}: {field:?}");
        }
    }
}
