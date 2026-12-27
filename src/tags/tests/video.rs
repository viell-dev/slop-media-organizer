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
    assert!(is_media(&path).unwrap());
    assert_eq!(container(&path).unwrap(), Some(Container::MpegTs));
    let path = dir.path().join("code.ts");
    fs::write(&path, "export const Greeting = \"Good day\";\n".repeat(60)).unwrap();
    assert!(!is_media(&path).unwrap());

    let path = dir.path().join("Broken.mkv");
    fs::write(&path, "This is no video.").unwrap();
    let error = read(&path, &Custom::default()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "The video cannot be played: it is not a recognized audio or video file"
    );
    assert_eq!(error.reason(), error.to_string());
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
