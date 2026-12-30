//! Reading videos of every kind, and saving the tags of those that can have some.

use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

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

        // Tags of the others are not read yet.
        let title = data.fields.get(&Field::Title);
        let read = matches!(
            container,
            Container::Mp4
                | Container::QuickTime
                | Container::Matroska
                | Container::WebM
                | Container::Asf
                | Container::Avi
        );
        let expected = read.then(|| vec!["A title".to_owned()]);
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
    let expected = Some(Format::Video(Container::MpegTs));
    assert_eq!(video::inspect(&path).unwrap().format, expected);
    let path = dir.path().join("code.ts");
    fs::write(&path, "export const Greeting = \"Good day\";\n".repeat(60)).unwrap();
    assert!(!is_video(&path).unwrap());

    let path = dir.path().join("Broken.mkv");
    fs::write(&path, "This is no video.").unwrap();
    let error = read(&path, &Custom::default()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "The file cannot be played: it is not a recognized audio or video file"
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
    let video = Some(Format::Video(Container::Mp4));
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
        assert_eq!(video::inspect(&path).unwrap().format, expected, "{name}");
    }
}

/// The packets of all streams, as `FFmpeg` reads them, or `None` without it.
///
/// It has a minute for that. It once did not end on Windows, and the whole check waited for it.
fn packets(path: &Path) -> Option<Vec<u8>> {
    let mut child = Command::new("ffmpeg")
        .args(["-v", "error", "-xerror", "-i"])
        .arg(path)
        .args(["-map", "0", "-c", "copy", "-f", "framemd5", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let mut output = child.stdout.take().unwrap();
    let reader = thread::spawn(move || {
        let mut packets = Vec::new();
        output.read_to_end(&mut packets).map(|_| packets)
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if start.elapsed() > Duration::from_mins(1) {
            let _ = child.kill();
            panic!("{}: FFmpeg did not end within a minute", path.display());
        }
        thread::sleep(Duration::from_millis(5));
    };
    let packets = reader.join().unwrap().unwrap();
    assert!(status.success() && !packets.is_empty());
    Some(packets)
}

/// Videos have tags of their own in these files, whatever their name is, and their picture and
/// sound stay.
#[test]
fn a_save_writes_the_tags_of_a_video() {
    let dir = tempfile::tempdir().unwrap();
    let custom = Custom::default();
    let long = "A longer title than before. ".repeat(60);
    for (name, source, container) in [
        ("Clip.mp4", "mp4", Container::Mp4),
        ("Clip.m4v", "m4v", Container::Mp4),
        ("Clip.m4a", "mp4", Container::Mp4),
        ("Clip.mp3", "mp4", Container::Mp4),
        ("Clip", "mp4", Container::Mp4),
        ("Clip.mov", "mov", Container::QuickTime),
        ("Clip.qt", "mov", Container::QuickTime),
        ("Clip.mkv", "mkv", Container::Matroska),
        ("Clip.mk3d", "mkv", Container::Matroska),
        ("Clip.mka", "mkv", Container::Matroska),
        ("Clip.webm", "webm", Container::WebM),
        ("Clip.ogg", "webm", Container::WebM),
        ("Clip.wmv", "wmv", Container::Asf),
        ("Clip.wma", "wmv", Container::Asf),
        ("Clip.asf", "wmv", Container::Asf),
    ] {
        let path = dir.path().join(name);
        fs::copy(folder().join(format!("video.{source}")), &path).unwrap();
        let before = packets(&path);
        for title in ["Another title", long.trim(), "Short"] {
            let data = read(&path, &custom).unwrap();
            assert_eq!(data.format, Format::Video(container), "{name}");
            let edits = Fields::from([
                (Field::Title, vec![title.to_owned()]),
                (Field::Artist, vec!["One".to_owned(), "Two".to_owned()]),
                (Field::Rating, vec!["4.5".to_owned()]),
            ]);
            let plan = plan(&data, &edits, Some(&Kept::default())).unwrap();
            assert!(plan.library.is_empty(), "{name}: {:?}", plan.library);
            let saved = Change::new(&data, plan).save(&path).unwrap();
            for data in [saved, read(&path, &custom).unwrap()] {
                assert_eq!(data.format, Format::Video(container), "{name}");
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

/// Set the use of a field on **Tag Mapping**, which the tag may not have there yet.
fn choose(custom: &mut Custom, field: Field, key: &NativeKey) {
    let mut keys: Vec<_> = custom.keys(field).cloned().collect();
    if let Some(other) = keys.iter_mut().find(|other| other.same(key)) {
        other.usage = key.usage;
        custom.choose(field, Some(keys));
    } else {
        custom.add_key(field, key).unwrap();
    }
}

/// The settings that the documentation gives for videos with the fields of a song.
#[test]
fn matroska_videos_can_have_the_fields_of_songs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Clip.mkv");
    fs::copy(folder().join("video.mkv"), &path).unwrap();
    let video = Location::MatroskaVideo;
    let mut tags = Matroska::new(TagKind::MatroskaVideo);
    for (key, text) in [
        ("30:TITLE", "A song"),
        ("50:TITLE", "An album"),
        ("30:ARTIST", "Somebody"),
        ("50:ARTIST", "Various"),
    ] {
        tags.replace(key, &[text.to_owned()]).unwrap();
    }
    tags.save(&path).unwrap();
    let shown = |custom: &Custom| {
        let data = read(&path, custom).unwrap();
        let fields = [
            Field::Title,
            Field::Artist,
            Field::Album,
            Field::AlbumArtist,
        ];
        fields.map(|field| data.fields.get(&field).map(|texts| texts.join("|")))
    };
    let some = |texts: [&str; 4]| texts.map(|text| Some(text.to_owned()));
    let mut custom = Custom::default();
    let expected = [Some("An album"), Some("Various"), None, None];
    assert_eq!(shown(&custom), expected.map(|text| text.map(str::to_owned)));

    for (field, group, name) in [
        (Field::Title, Field::Album, "TITLE"),
        (Field::Artist, Field::AlbumArtist, "ARTIST"),
    ] {
        for (tag, level, usage) in [
            (field, 50, Use::Ignore),
            (field, 30, Use::Update),
            (group, 60, Use::Ignore),
            (group, 50, Use::Update),
        ] {
            let name = format!("{level}:{name}");
            choose(&mut custom, tag, &NativeKey::new(video, &name).with(usage));
        }
    }
    let custom = custom.checked(&Custom::default()).unwrap();
    let expected = some(["A song", "Somebody", "An album", "Various"]);
    assert_eq!(shown(&custom), expected);

    let data = read(&path, &custom).unwrap();
    let edits = Fields::from([
        (Field::Title, vec!["Another song".to_owned()]),
        (Field::Album, vec!["Another album".to_owned()]),
    ]);
    let plan = plan(&data, &edits, Some(&Kept::default())).unwrap();
    let saved = Change::new(&data, plan).save(&path).unwrap();
    let expected = some(["Another song", "Somebody", "Another album", "Various"]);
    assert_eq!(shown(&custom), expected);
    let items = saved.tags.get(video).unwrap().1;
    for (key, text) in [
        ("30:TITLE", "Another song"),
        ("50:TITLE", "Another album"),
        ("INFO:TITLE", "Another song"),
        ("ALBUM", "Another album"),
    ] {
        assert_eq!(items.get(key), [text], "{key}");
    }
    assert!(!items.contains("60:TITLE"));
}

/// The settings that the documentation gives for programs that need a level.
#[test]
fn matroska_files_can_have_fields_with_levels_alone() {
    let audio = Location::MatroskaAudio;
    let mut custom = Custom::default();
    for (field, plain, leveled) in [
        (Field::Artist, "ARTIST", "30:ARTIST"),
        (Field::Album, "ALBUM", "50:TITLE"),
    ] {
        let mut set = |name, usage| {
            choose(&mut custom, field, &NativeKey::new(audio, name).with(usage));
        };
        set(leveled, Use::Write);
        set(plain, Use::Update);
    }
    let custom = custom.checked(&Custom::default()).unwrap();
    let (_dir, path) = super::fixture("mka").unwrap();
    let data = read(&path, &custom).unwrap();
    let edits = Fields::from([
        (Field::Artist, vec!["Somebody".to_owned()]),
        (Field::Album, vec!["An album".to_owned()]),
        (Field::Genre, vec!["Folk".to_owned()]),
    ]);
    let plan = plan(&data, &edits, Some(&Kept::default())).unwrap();
    let saved = Change::new(&data, plan).save(&path).unwrap();
    for (field, values) in &edits {
        assert_eq!(saved.fields.get(field), Some(values), "{field:?}");
    }
    let items = saved.tags.get(audio).unwrap().1;
    assert_eq!(items.get("30:ARTIST"), ["Somebody"]);
    assert_eq!(items.get("50:TITLE"), ["An album"]);
    assert_eq!(items.get("GENRE"), ["Folk"]);
    assert!(!items.contains("ARTIST") && !items.contains("ALBUM") && !items.contains("30:GENRE"));
}

/// The settings that the documentation gives for titles in other languages.
#[test]
fn matroska_files_can_have_fields_in_other_languages() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Film.mkv");
    fs::copy(folder().join("video.mkv"), &path).unwrap();
    let video = Location::MatroskaVideo;
    let mut tags = Matroska::new(TagKind::MatroskaVideo);
    for key in ["TITLE@GER", "TITLE@FRE"] {
        tags.replace(key, &["Before".to_owned()]).unwrap();
    }
    tags.save(&path).unwrap();
    let own = |usage| {
        let tag = CustomTag {
            id: CustomId(1),
            name: "German title".to_owned(),
            keys: vec![NativeKey::new(video, "TITLE@GER").with(usage)],
        };
        Custom::from_iter([tag])
    };
    let save = |custom: &Custom, edits: &[(Field, &str)]| {
        let edits = edits
            .iter()
            .map(|(field, text)| (*field, vec![(*text).to_owned()]));
        let data = read(&path, custom).unwrap();
        let plan = plan(&data, &edits.collect(), Some(&Kept::default())).unwrap();
        let saved = Change::new(&data, plan).save(&path).unwrap();
        ["TITLE@GER", "TITLE@FRE"].map(|key| {
            let items = saved.tags.get(video);
            let texts = items.map_or_else(Vec::new, |(_, items)| items.get(key));
            texts.into_iter().map(str::to_owned).collect::<Vec<_>>()
        })
    };
    let title = [(Field::Title, "The title")];
    let german = [(Field::Custom(CustomId(1)), "Der Titel")];
    let saved = save(&Custom::default(), &title);
    assert_eq!(saved, [["Before"], ["Before"]]);
    let saved = save(&own(Use::Update), &german);
    assert_eq!(saved, [["Der Titel"], ["Before"]]);
    let mut custom = own(Use::Ignore);
    let mut rules = Rules::default();
    rules.remove_unmapped = true;
    custom.set_rules(rules);
    assert_eq!(save(&custom, &title), [vec!["Der Titel"], Vec::new()]);
    assert_eq!(save(&own(Use::Remove), &title), [vec![""; 0], Vec::new()]);
    assert_eq!(save(&own(Use::Write), &german)[0], ["Der Titel"]);
}

/// The app has the fields that `FFmpeg` makes of those in a FLAC file, so a save without an edit
/// leaves such a song alone.
#[test]
fn a_song_from_ffmpeg_has_the_own_fields() {
    let (_dir, path) = super::fixture("mka").unwrap();
    let mut tags = Matroska::new(TagKind::MatroskaAudio);
    let expected = [
        (Field::Title, "INFO:TITLE", "A song"),
        (Field::Artist, "ARTIST", "Somebody"),
        (Field::Album, "ALBUM", "An album"),
        (Field::AlbumArtist, "ALBUM_ARTIST", "Various"),
        (Field::TrackNumber, "PART_NUMBER", "3"),
        (Field::TrackTotal, "TRACKTOTAL", "12"),
        (Field::DiscNumber, "DISC", "1"),
        (Field::DiscTotal, "DISCTOTAL", "2"),
        (Field::DiscSubtitle, "DISC_SUBTITLE", "Night"),
        (Field::ReleaseDate, "DATE", "2001-05-03"),
        (Field::Genre, "GENRE", "Folk"),
        (Field::Comment, "COMMENT", "A comment"),
        (Field::Performer, "LEAD_PERFORMER", "A singer"),
        (Field::OriginalLyricist, "ORIGINAL_LYRICIST", "A poet"),
        (Field::Remixer, "REMIXER", "A DJ"),
        (
            Field::ReplayGainTrackGain,
            "REPLAYGAIN_TRACK_GAIN",
            "-3.00 dB",
        ),
        (
            Field::ReplayGainTrackPeak,
            "REPLAYGAIN_TRACK_PEAK",
            "0.900000",
        ),
        (Field::Encoder, "ENCODER", "Lavf63.16.100"),
    ];
    for (_, key, text) in expected {
        tags.replace(key, &[text.to_owned()]).unwrap();
    }
    tags.save(&path).unwrap();
    let data = read(&path, &Custom::default()).unwrap();
    for (field, _, text) in expected {
        assert_eq!(data.fields[&field], [text], "{field:?}");
    }
    let plan = plan(&data, &Fields::new(), Some(&Kept::default())).unwrap();
    assert!(plan.steps.is_empty(), "{:?}", plan.steps);
}

/// What the user enters for any other video stays in the library, and the file is not touched.
#[test]
fn a_save_leaves_other_videos_alone() {
    let custom = Custom::default();
    let edits = Fields::from([
        (Field::Title, vec!["Another title".to_owned()]),
        (Field::Album, vec!["An album".to_owned()]),
    ]);
    for extension in ["avi", "flv", "m2ts", "mpg", "ogv", "ts"] {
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

/// Where this is in a file.
fn places(bytes: &[u8], part: &[u8]) -> Vec<usize> {
    let parts = bytes.windows(part.len()).enumerate();
    parts
        .filter(|(_, other)| *other == part)
        .map(|(at, _)| at)
        .collect()
}

/// `QuickTime` has texts of its own. A save has the same texts in the items of an MP4 file, which
/// more programs know, and only there.
#[test]
fn the_texts_of_quicktime_become_items() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Clip.mov");
    let custom = Custom::default();
    let mut bytes = fs::read(folder().join("video.mov")).unwrap();
    // As in older files: without `ftyp`, with four zeros after the texts, and with the letters of a
    // Macintosh.
    bytes[4..8].copy_from_slice(b"free");
    for name in [b"moov", b"udta"] {
        let at = places(&bytes, name)[0] - 4;
        let size = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) + 4;
        bytes[at..at + 4].copy_from_slice(&size.to_be_bytes());
    }
    bytes.extend([0; 4]);
    let artist = places(&bytes, b"\xa9ART")[0];
    bytes[artist + 6..artist + 9].copy_from_slice(b"\0\0\x83");
    fs::write(&path, bytes).unwrap();
    let before = packets(&path);

    let title = |title: &[&str]| {
        let title = title.iter().map(|&title| title.to_owned()).collect();
        Fields::from([(Field::Title, title)])
    };
    for (edits, expected) in [
        (Fields::new(), Some("A title")),
        (title(&["Another title"]), Some("Another title")),
        (title(&[]), None),
    ] {
        let data = read(&path, &custom).unwrap();
        assert_eq!(data.format, Format::Video(Container::QuickTime));
        let plan = plan(&data, &edits, Some(&Kept::default())).unwrap();
        assert_eq!(plan.steps.is_empty(), edits.is_empty());
        assert!(plan.library.is_empty());
        let is_saved = plan.writes();
        if is_saved {
            Change::new(&data, plan).save(&path).unwrap();
        }
        let data = read(&path, &custom).unwrap();
        let title = data.fields.get(&Field::Title).map(|title| &title[0][..]);
        assert_eq!(title, expected);
        assert_eq!(data.fields[&Field::Artist], ["Én artist"]);
        let bytes = fs::read(&path).unwrap();
        let there = usize::from(expected.is_some());
        assert_eq!(places(&bytes, b"\xa9nam").len(), there);
        assert_eq!(places(&bytes, b"\xa9ART").len(), 1);
        assert_eq!(
            places(&bytes, b"\x83n artist").len(),
            usize::from(!is_saved)
        );
        assert!(packets(&path) == before, "{expected:?}");
    }
}

/// Nothing is written to the fields of an AVI file, but they can go, and nothing moves for that.
#[test]
fn the_fields_of_an_avi_file_can_only_be_removed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Clip.avi");
    fs::copy(folder().join("video.avi"), &path).unwrap();
    let bytes = fs::read(&path).unwrap();
    let before = packets(&path);
    let avi = Format::Video(Container::Avi);
    let set = |usage| {
        let mut custom = Custom::default();
        let mut rules = Rules::default();
        rules.choose(avi, Location::Riff, usage);
        custom.set_rules(rules);
        custom
    };
    let custom = set(Use::Write);
    assert_eq!(custom.rules().of(avi, Location::Riff), Use::Read);
    assert_eq!(
        read(&path, &custom).unwrap().fields[&Field::Artist],
        ["An artist"]
    );

    // The library can keep the values that the file loses.
    let data = read(&path, &set(Use::Take)).unwrap();
    let taken = plan(&data, &Fields::new(), Some(&Kept::default())).unwrap();
    assert!(taken.writes());
    let kept: Vec<_> = taken.library.keys().copied().collect();
    assert_eq!(kept, [Field::Title, Field::Artist]);

    let data = read(&path, &set(Use::Remove)).unwrap();
    let plan = plan(&data, &Fields::new(), Some(&Kept::default())).unwrap();
    let lost: Vec<_> = plan
        .lost
        .iter()
        .map(|found| found.values.concat())
        .collect();
    assert_eq!(lost, ["An artist", "A title"]);
    Change::new(&data, plan).save(&path).unwrap();
    let data = read(&path, &custom).unwrap();
    assert_eq!((data.tags.iter().len(), data.fields.len()), (0, 0));
    let after = fs::read(&path).unwrap();
    assert_eq!(after.len(), bytes.len());
    assert!(places(&after, b"A title").is_empty() && packets(&path) == before);

    // There is no telling where a list ends whose size goes beyond the file.
    let broken = [&after[..], b"LIST\xff\xff\xff\xffINFOINAM\x04\0\0\0Late"].concat();
    fs::write(&path, &broken).unwrap();
    let data = read(&path, &set(Use::Remove)).unwrap();
    assert_eq!(data.tags.iter().len(), 0);
    assert!(packets(&path) == before, "nothing moves");
}
