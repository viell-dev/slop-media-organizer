mod credits;
mod lookup;
mod pictures;
mod splits;
mod values;

use std::{
    collections::BTreeSet,
    fs, iter,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::Duration,
};

use lofty::properties::FileProperties;

use splits::as_they_are;

use super::{
    names::{Conversion, Reader},
    records::{duration, megabytes},
    *,
};
use crate::{
    disc::tests::disc,
    grid::{CellId, FieldId, Grid, Position, RecordId, Select, Source},
    issues::Issue,
    tags::{
        self, Container, Custom, DatePart, Field, Fields, Format, Items, Kept, KeptChanges,
        Location, Metadata, TagKind, Tags, Version,
    },
    testing::{Locked, slashes, symlink},
};

/// The message of [`broken`].
const BROKEN: &str = "Cannot access the file: entity not found";

pub(super) fn broken() -> tags::Error {
    std::io::Error::from(std::io::ErrorKind::NotFound).into()
}

fn touch(root: &Path, path: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"").unwrap();
}

pub(super) fn paths(names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(PathBuf::from).collect()
}

#[test]
fn scanning_filters_by_extension_and_sorts_naturally() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for path in [
        "Album/Track 10.mp3",
        "Album/Track 9.FLAC",
        "Album/cover.jpg",
        "Album/CD2/01.opus",
        "album 2/01.Ogg",
        "Top.wv",
        "notes.txt",
        "no extension",
    ] {
        touch(root, path);
    }
    fs::create_dir(root.join("Empty")).unwrap();

    let found = scan(root, true).unwrap();
    assert!(found.errors.is_empty(), "{:?}", found.errors);
    // The files of a folder come before those of its subfolders.
    assert_eq!(
        found.files,
        paths(&[
            "Top.wv",
            "Album/Track 9.FLAC",
            "Album/Track 10.mp3",
            "Album/CD2/01.opus",
            "album 2/01.Ogg",
        ])
    );
    assert_eq!(scan(root, false).unwrap().files, paths(&["Top.wv"]));
}

#[test]
fn scanning_includes_dot_names_except_appledouble_files_and_trash_folders() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let audio = [
        ".hack Roots O.S.T. 2/Track 1.mp3",
        ".hidden.flac",
        "._Album/Track 2.mp3",
        ".Trash-song.mp3",
        "$RECYCLE.BIN.mp3",
        "#recycle.mp3",
        "Recycle/song.mp3",
        "lost+found/song.mp3",
    ];
    for path in audio.into_iter().chain([
        "._song.flac",
        ".Trash/Track 1.mp3",
        ".Trash-1000/Track 2.mp3",
        "$Recycle.Bin/S-1-5-21/$RABC123.mp3",
        "System Volume Information/song.mp3",
        "#recycle/Album/Track 3.mp3",
        "#snapshot/GMT+01-2027.01.01-00.00.01/Album/Track 4.mp3",
        "Videos/@eaDir/clip.mp4/SYNOPHOTO_FILM_M.mp4",
        "@Recycle/Album/Track 5.mp3",
        "@Recently-Snapshot/GMT+01_2027-01-01_0000/Album/Track 6.mp3",
        "share/.recycle/Album/Track 7.mp3",
    ]) {
        touch(root, path);
    }
    let found = scan(root, true).unwrap();
    assert!(found.errors.is_empty());
    for path in paths(&audio) {
        assert!(found.files.contains(&path), "missing {path:?}");
    }
    assert_eq!(found.files.len(), audio.len());
}

/// The next CD in the drive has other songs at the same paths.
#[cfg(unix)]
#[test]
fn scanning_only_lists_a_music_cd_by_itself() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    touch(root, "gvfs/cdda:host=sr0/Track 1.wav");
    touch(root, "gvfs/smb-share:server=nas,share=music/Song.wav");
    let found = scan(root, true).unwrap();
    let share = "gvfs/smb-share:server=nas,share=music/Song.wav";
    assert_eq!(found.files, paths(&[share]));
    let found = scan(&root.join("gvfs/cdda:host=sr0"), false).unwrap();
    assert_eq!(found.files, paths(&["Track 1.wav"]));
}

#[test]
fn scanning_lists_file_links_but_not_folder_links() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    touch(root, "Real/song.mp3");
    symlink(root.join("Real/song.mp3"), root.join("Linked song.mp3")).unwrap();
    symlink(root.join("Real"), root.join("Linked folder")).unwrap();
    symlink(root, root.join("Real/Loop")).unwrap();
    symlink(root.join("missing.mp3"), root.join("Dangling.mp3")).unwrap();
    symlink(root.join("missing.jpg"), root.join("Dangling cover.jpg")).unwrap();

    let found = scan(root, true).unwrap();
    assert_eq!(found.files, paths(&["Linked song.mp3", "Real/song.mp3"]));
    let errors: Vec<_> = found.errors.iter().map(|(path, _)| path.clone()).collect();
    assert_eq!(
        errors,
        paths(&["Dangling.mp3"]),
        "links to other files are not resolved"
    );
}

#[test]
fn scanning_reports_unreadable_subfolders_and_continues() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    touch(root, "Locked/hidden.mp3");
    touch(root, "Open/visible.mp3");
    let locked = root.join("Locked");
    let locked = Locked::new(&locked);
    // Privileged users can read the folder anyway, which leaves nothing to test.
    if !locked.holds() {
        return;
    }
    let found = scan(root, true).unwrap();
    assert_eq!(found.files, paths(&["Open/visible.mp3"]));
    assert_eq!(found.errors.len(), 1);
    assert_eq!(found.errors[0].0, PathBuf::from("Locked"));

    assert!(scan(&root.join("Missing"), true).is_err());
}

/// Linux has such a folder at the top of each drive, and only lets the administrator look into it.
#[test]
fn scanning_says_nothing_about_a_folder_for_recovered_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    touch(root, "lost+found/hidden.mp3");
    touch(root, "Open/visible.mp3");
    let locked = root.join("lost+found");
    let locked = Locked::new(&locked);
    if !locked.holds() {
        return;
    }
    let found = scan(root, true).unwrap();
    assert_eq!(found.files, paths(&["Open/visible.mp3"]));
    assert!(found.errors.is_empty(), "{:?}", found.errors);
    // Chosen itself, it says so.
    assert!(scan(&root.join("lost+found"), true).is_err());
}

/// GTK cannot use such names on Windows.
#[cfg(windows)]
#[test]
fn scanning_reports_names_that_are_no_text() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let [song, picture, folder] =
        [".mp3", ".jpg", ""].map(|end| PathBuf::from(crate::testing::not_text("Name", end)));
    for name in [&song, &picture, &folder.join("song.mp3")] {
        fs::create_dir_all(root.join(name).parent().unwrap()).unwrap();
        fs::write(root.join(name), b"").unwrap();
    }
    touch(root, "Song.mp3");
    let found = scan(root, true).unwrap();
    assert_eq!(found.files, paths(&["Song.mp3"]));
    let mut errors: Vec<_> = found.errors.iter().map(|(path, _)| path).collect();
    errors.sort();
    assert_eq!(errors, [&folder, &song]);
    assert_eq!(
        found.errors[0].1.to_string(),
        "its name is not valid Unicode"
    );
}

#[test]
fn a_cancelled_scan_stops_before_the_next_folder() {
    use std::sync::atomic::AtomicBool;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for path in ["a.mp3", "One/b.mp3", "One/Two/c.mp3", "One/Two/Three/d.mp3"] {
        touch(root, path);
    }
    let stop = AtomicBool::new(true);
    assert!(scan_until(root, true, &[], &stop).unwrap().is_none());
    let stop = AtomicBool::new(false);
    let found = scan_until(root, true, &[], &stop).unwrap().unwrap();
    assert_eq!(found.files.len(), 4);

    // Stopped while the second of four folders is read, the scan reads no third one.
    let mut asked = 0;
    let scan = super::scan::walk(
        root,
        true,
        &[],
        |_| None,
        |_| false,
        || {
            asked += 1;
            asked == 3
        },
        |_| {},
    );
    assert!(scan.unwrap().is_none());
    assert_eq!(asked, 3);
    // A scan that fails at its own folder reports that, cancelled or not.
    assert!(scan_until(&root.join("missing"), true, &[], &stop).is_err());
}

/// On a network share, looking at a file costs little only right after its folder was listed.
#[test]
fn a_scan_hands_over_the_files_of_a_folder_before_it_reads_the_next() {
    use std::cell::RefCell;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let files = [
        "2.mp3",
        "10.mp3",
        "Disc 2/a.mp3",
        "Disc 2/Extras/b.mp3",
        "Disc 10/c.mp3",
    ];
    for path in files {
        touch(root, path);
    }
    let steps = RefCell::new(Vec::new());
    let next = || {
        steps.borrow_mut().push("next folder".to_owned());
        false
    };
    let take = |file: super::scan::Media| steps.borrow_mut().push(slashes(&file.path));
    super::scan::walk(root, true, &[], |_| None, |_| false, next, take).unwrap();
    assert_eq!(
        steps.into_inner(),
        [
            "next folder",
            files[0],
            files[1],
            "next folder",
            files[2],
            "next folder",
            files[3],
            "next folder",
            files[4],
        ]
    );
}

#[test]
fn a_scan_can_be_stopped_before_it_looks_into_an_image() {
    let dir = tempfile::tempdir().unwrap();
    fs::copy(disc("dvd.iso"), dir.path().join("dvd.iso")).unwrap();
    for (last, finds) in [(1, false), (2, false), (3, true)] {
        let mut asked = 0;
        let stopped = || {
            asked += 1;
            asked == last
        };
        let scan =
            super::scan::walk(dir.path(), true, &[], |_| None, |_| false, stopped, |_| {}).unwrap();
        assert_eq!(scan.is_some(), finds, "{last}");
    }
}

#[test]
fn a_scan_passes_by_the_folders_it_is_told_to_skip() {
    use std::sync::atomic::AtomicBool;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for path in ["proc/a.mp3", "home/proc/b.mp3", "home/c.mp3", "dev.mp3"] {
        touch(root, path);
    }
    let skip = [Path::new("proc"), Path::new("dev.mp3")];
    let found = scan_until(root, true, &skip, &AtomicBool::new(false)).unwrap();
    let mut found = found.unwrap();
    found.sort();
    assert_eq!(
        found.files,
        paths(&["dev.mp3", "home/c.mp3", "home/proc/b.mp3"]),
        "only folders are skipped, and only at the given paths"
    );
}

pub(super) fn metadata(fields: Fields) -> Metadata {
    tagged(TagKind::Vorbis, fields)
}

/// The metadata of a file that has only this tag, with these values as far as it can hold them.
pub(super) fn tagged(tag: TagKind, fields: Fields) -> Metadata {
    let location = tag.location();
    let format = match location {
        Location::Vorbis => Format::Flac,
        Location::Id3 => Format::Mp3,
        Location::Mp4 => Format::M4a,
        Location::Asf => Format::Wma,
        Location::MatroskaAudio => Format::MatroskaAudio,
        Location::MatroskaVideo => Format::Video(Container::Matroska),
        Location::Ape => Format::MonkeysAudio,
        Location::Riff => Format::Wav,
        Location::Aiff => Format::Aiff,
        Location::Dsdiff => Format::Dsdiff,
        Location::Lyrics3 | Location::Id3v1 => unreachable!("no test has such a tag alone"),
    };
    let mut metadata = Metadata {
        format,
        properties: FileProperties::new(
            Duration::from_millis(3_725_400),
            Some(1_000),
            Some(987),
            Some(44_100),
            Some(16),
            Some(2),
            None,
        ),
        resolution: None,
        size: 12_345_678,
        version: Version {
            file_id: (0, 0),
            size: 12_345_678,
            modified: (0, 0),
        },
        fields: Fields::new(),
        tags: Tags::default(),
        custom: Custom::default(),
        pictures: None,
    };
    let items: Items = if location == Location::Vorbis {
        // These can also have what a save refuses.
        let custom = Custom::default();
        let pairs = fields.into_iter().flat_map(|(field, values)| {
            let mut keys = custom.keys(field);
            let key = keys.find(|key| key.location == location).unwrap();
            values.into_iter().map(|value| (key.name.clone(), value))
        });
        pairs.collect()
    } else {
        let plan = tags::plan(&metadata, &fields, Some(&Kept::default())).unwrap();
        let tags = plan.tags().and_then(|tags| tags.get(location));
        tags.map_or_else(Items::default, |(_, items)| items.clone())
    };
    metadata.tags = Tags::from_iter([(tag, items)]);
    metadata.fields = metadata.in_file().fields();
    metadata
}

fn text(records: &Records, record: u32, column: Column) -> String {
    records.text(RecordId(record), field(column)).into_owned()
}

pub(super) fn field(column: Column) -> FieldId {
    FieldId(COLUMNS.iter().position(|&c| c == column).unwrap())
}

#[test]
fn nul_characters_are_shown_and_make_the_cell_read_only() {
    let mut records = Records::new(PathBuf::new(), paths(&["a.flac"]), Custom::default());
    records.set(
        RecordId(0),
        Ok(metadata(Fields::from([
            (Field::Title, vec!["foo\0bar".into()]),
            (Field::Artist, vec!["Someone".into()]),
        ]))),
    );
    assert_eq!(
        text(&records, 0, Column::Tag(Field::Title)),
        "foo\u{2400}bar"
    );
    let editable = |column| {
        records.editable(CellId {
            record: RecordId(0),
            field: field(column),
        })
    };
    assert!(!editable(Column::Tag(Field::Title)));
    assert!(editable(Column::Tag(Field::Artist)));
}

#[test]
fn fill_down_never_copies_from_a_file_that_failed_or_is_loading() {
    let mut records = Records::new(
        PathBuf::new(),
        paths(&["a.mp3", "b.mp3", "c.mp3", "d.mp3"]),
        Custom::default(),
    );
    records.set(RecordId(0), Err(broken()));
    for record in [1, 3] {
        let artist = vec![format!("Artist {record}")];
        records.set(
            RecordId(record),
            Ok(metadata(Fields::from([(Field::Artist, artist)]))),
        );
    }
    let artist = field(Column::Tag(Field::Artist)).0;
    let mut grid = Grid::new(Box::new(records));
    for (top, expected) in [
        (0, ["", "Artist 1", "", "Artist 3"]),
        (2, ["", "Artist 1", "", "Artist 3"]),
    ] {
        grid.select(
            Position {
                row: top,
                column: artist,
            },
            Select::Replace,
        );
        grid.select(
            Position {
                row: 3,
                column: artist,
            },
            Select::Extend,
        );
        assert_eq!(grid.fill_down(), 0, "row {top} has no value to copy");
        let values: Vec<_> = (0..4)
            .map(|row| {
                grid.text(Position {
                    row,
                    column: artist,
                })
                .into_owned()
            })
            .collect();
        assert_eq!(values, expected);
    }
}

#[test]
fn records_show_paths_at_once_and_tags_once_loaded() {
    let mut records = Records::new(
        PathBuf::from("/music"),
        paths(&["Album/01 Intro.flac", "Loose.mp3", "Album/02 Broken.flac"]),
        Custom::default(),
    );
    assert_eq!(
        records.progress(),
        Progress {
            loaded: 0,
            failed: 0,
            total: 3,
        }
    );
    assert_eq!(text(&records, 0, Column::FileName), "01 Intro.flac");
    assert_eq!(text(&records, 0, Column::Folder), "Album");
    assert_eq!(text(&records, 1, Column::Folder), "");
    assert_eq!(records.issues(), []);
    assert_eq!(text(&records, 0, Column::Tag(Field::Title)), "");
    assert_eq!(records.path(RecordId(1)), Path::new("/music/Loose.mp3"));

    records.set(
        RecordId(0),
        Ok(metadata(Fields::from([
            (Field::Title, vec!["Intro".into()]),
            (Field::Artist, vec!["One".into(), "Two".into()]),
        ]))),
    );
    records.set(RecordId(2), Err(broken()));
    records.set(RecordId(2), Ok(metadata(Fields::new())));
    assert_eq!(
        records.progress(),
        Progress {
            loaded: 1,
            failed: 1,
            total: 3,
        }
    );
    assert!(!records.progress().done());

    assert_eq!(text(&records, 0, Column::Tag(Field::Title)), "Intro");
    assert_eq!(text(&records, 0, Column::Tag(Field::Artist)), "One; Two");
    assert_eq!(text(&records, 0, Column::Tag(Field::Album)), "");
    assert_eq!(text(&records, 0, Column::Format), "FLAC");
    assert_eq!(text(&records, 0, Column::Duration), "62:05");
    assert_eq!(text(&records, 0, Column::Bitrate), "987 kbit/s");
    assert_eq!(text(&records, 0, Column::SampleRate), "44100 Hz");
    assert_eq!(text(&records, 0, Column::Channels), "2");
    assert_eq!(text(&records, 0, Column::Size), "12.3 MB");
    let issue = Issue::new(
        "Failed to read",
        records.root().join("Album/02 Broken.flac"),
        "Cannot access the file: not found",
        BROKEN,
    );
    assert_eq!(records.issues(), [(issue, RecordId(2))]);
    assert_eq!(records.issue_count(), 1);
    assert_eq!(text(&records, 2, Column::Size), "");
}

#[test]
fn only_loaded_and_supported_tags_are_editable() {
    let mut records = Records::new(
        PathBuf::new(),
        paths(&["a.mp3", "b.mp3", "c.mp3", "d.wav"]),
        as_they_are(),
    );
    records.set(RecordId(0), Ok(metadata(Fields::new())));
    records.set(RecordId(2), Err(broken()));
    records.set(RecordId(3), Ok(tagged(TagKind::Riff, Fields::new())));
    let title = field(Column::Tag(Field::Title));
    let album_artist = field(Column::Tag(Field::AlbumArtist));
    let editable = |records: &Records, record, field| {
        records.editable(CellId {
            record: RecordId(record),
            field,
        })
    };
    assert!(editable(&records, 0, title));
    assert!(!editable(&records, 1, title), "still loading");
    assert!(!editable(&records, 2, title), "unreadable");
    assert!(editable(&records, 3, title));
    assert!(
        !editable(&records, 3, album_artist),
        "RIFF INFO has no album artist"
    );
    for (field, column) in COLUMNS.iter().enumerate() {
        if !matches!(column, Column::Tag(_)) {
            assert!(!editable(&records, 0, FieldId(field)), "{column:?}");
        }
    }

    let mut grid = Grid::new(Box::new(records));
    assert!(grid.edit(grid.cell(Position { row: 0, column: 1 }), "New"));
    assert!(!grid.edit(grid.cell(Position { row: 1, column: 1 }), "Lost"));
    assert_eq!(grid.pending_edits(), 1);
}

#[test]
fn sizes_and_durations_sort_by_magnitude_as_text() {
    use crate::natural::compare;

    let sizes = [0, 150_000, 950_000, 9_960_000, 12_345_678, 120_000_000].map(megabytes);
    assert!(
        sizes
            .windows(2)
            .all(|pair| compare(&pair[0], &pair[1]).is_lt()),
        "{sizes:?}"
    );
    assert_eq!(sizes[0], "0.0 MB");
    let durations =
        [59, 61, 599, 3_599, 3_600, 36_000].map(|seconds| duration(Duration::from_secs(seconds)));
    assert!(
        durations
            .windows(2)
            .all(|pair| compare(&pair[0], &pair[1]).is_lt()),
        "{durations:?}"
    );
}

#[test]
fn videos_are_listed_without_source_code() {
    let videos = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/videos");
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("Concert")).unwrap();
    for (name, video) in [
        ("Concert/Trailer.M2TS", "video.m2ts"),
        ("Recording.ts", "video.ts"),
        ("Clip.mkv", "video.mkv"),
        ("._Clip.mkv", "video.mkv"),
    ] {
        fs::copy(videos.join(video), root.join(name)).unwrap();
    }
    fs::write(
        root.join("code.ts"),
        "export const greeting = \"Hi\";\n".repeat(50),
    )
    .unwrap();
    let found = scan(root, true).unwrap();
    assert_eq!(
        found.files,
        paths(&["Clip.mkv", "Recording.ts", "Concert/Trailer.M2TS"])
    );

    // It is not left out in silence if it cannot be looked at, which root always can.
    let locked = root.join("Recording.ts");
    let locked = Locked::new(&locked);
    if locked.holds() {
        let found = scan(root, true).unwrap();
        assert_eq!(found.files, paths(&["Clip.mkv", "Concert/Trailer.M2TS"]));
        assert_eq!(found.errors[0].0, Path::new("Recording.ts"));
    }
}

#[test]
fn rf64_and_bw64_are_listed_with_or_without_the_usual_wav_extension() {
    let dir = tempfile::tempdir().unwrap();
    let files = ["a.bw64", "b.RF64", "c.wav"];
    for name in files {
        touch(dir.path(), name);
    }
    assert_eq!(scan(dir.path(), false).unwrap().files, paths(&files));
}

/// The installer for Windows and the entry for Linux have the app offered for whatever it plays.
#[test]
fn the_system_knows_what_can_be_played() {
    let videos = Container::ALL.into_iter().filter(|kind| !kind.is_disc());
    let videos = videos.flat_map(Container::extensions);
    let all = EXTENSIONS.iter().chain(videos);
    let all: BTreeSet<_> = all.map(|extension| extension.to_lowercase()).collect();

    let installer = include_str!("../../packaging/windows_setup.iss");
    let (_, types) = installer.split_once("#define Types ").unwrap();
    let (types, _) = types.split_once("#define").unwrap();
    let types = types.lines().take_while(|line| !line.starts_with(';'));
    let types = types.flat_map(str::split_ascii_whitespace);
    let types = types.filter_map(|word| word.trim_matches('"').strip_prefix('.'));
    assert_eq!(types.map(str::to_owned).collect::<BTreeSet<_>>(), all);

    #[cfg(unix)]
    {
        use gtk::{gio, glib};

        let entry = glib::KeyFile::new();
        let text = include_str!("../../packaging/io.github.viell_dev.MediaOrganizer.desktop");
        let flags = glib::KeyFileFlags::NONE;
        entry.load_from_data(text, flags).unwrap();
        let types = entry.string_list("Desktop Entry", "MimeType").unwrap();
        let types: Vec<_> = types.iter().map(glib::GStringPtr::as_str).collect();
        assert!(types.is_sorted(), "{types:?}");
        for extension in all {
            // Linux has no type for these two, and several for the last one.
            if ["bw64", "rf64", "ts"].contains(&&*extension) {
                continue;
            }
            let name = Path::new("a").with_extension(&extension);
            let (found, _) = gio::content_type_guess(Some(name), None);
            assert!(types.contains(&&*found), "{extension} is {found}");
        }
    }
}

/// A file with the extension of another format is read, saved and shown as what it is.
#[test]
fn a_file_is_what_it_has_inside() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let dir = tempfile::tempdir().unwrap();
    for (extension, format) in [
        ("aac", "AAC"),
        ("aiff", "AIFF"),
        ("dff", "DFF"),
        ("dsf", "DSF"),
        ("flac", "FLAC"),
        ("m4a", "M4A"),
        ("mka", "MKA"),
        ("mp2", "MP2"),
        ("mp3", "MP3"),
        ("mpc", "MPC"),
        ("oga", "Ogg FLAC"),
        ("ogg", "Ogg"),
        ("opus", "Opus"),
        ("spx", "SPX"),
        ("tak", "TAK"),
        ("tta", "TTA"),
        ("wav", "WAV"),
        ("webm", "MKA"),
        ("wma", "WMA"),
        ("wv", "WV"),
    ] {
        for wrong in [
            "flac", "mp3", "ogg", "m4a", "ape", "aac", "mpc", "tak", "tta", "wma",
        ] {
            let path = dir.path().join(extension).with_extension(wrong);
            fs::copy(fixtures.join("tone").with_extension(extension), &path).unwrap();
            let found = scan(dir.path(), false).unwrap().files;
            assert_eq!(found, [path.strip_prefix(dir.path()).unwrap()]);
            let title = Fields::from([(Field::Title, vec!["New".to_owned()])]);
            tags::write(&path, &title, &Custom::default()).unwrap();
            let mut records = Records::new(dir.path().into(), found, Custom::default());
            records.set(RecordId(0), tags::read(&path, &Custom::default()));
            assert_eq!(text(&records, 0, Column::Format), format, "{path:?}");
            assert_eq!(text(&records, 0, Column::Tag(Field::Title)), "New");
            fs::remove_file(path).unwrap();
        }
    }
}

#[test]
fn loading_reads_every_file_and_reports_failures() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("broken.mp3"), b"not audio").unwrap();
    let mut files = scan(&fixtures, false).unwrap().files;
    let expected = [
        "AAC", "AIFF", "DFF", "DSF", "FLAC", "M4A", "MKA", "MP2", "MP3", "MPC", "Ogg FLAC", "Ogg",
        "Opus", "SPX", "TAK", "TTA", "WAV", "MKA", "WMA", "WV",
    ];
    assert_eq!(files.len(), expected.len());
    let count = u32::try_from(expected.len()).unwrap();
    let mut full: Vec<_> = files.iter().map(|path| fixtures.join(path)).collect();
    files.push(PathBuf::from("broken.mp3"));
    full.push(dir.path().join("broken.mp3"));

    let (sender, receiver) = mpsc::channel();
    let loading = load(
        full,
        NonZeroUsize::new(3).unwrap(),
        |path| tags::read(path, &Custom::default()),
        move |loaded| sender.send(loaded).is_ok(),
    );
    let mut records = Records::new(PathBuf::new(), files, Custom::default());
    for loaded in receiver.iter().take(expected.len() + 1) {
        records.set(loaded.record, loaded.result);
    }
    loading.wait();
    assert_eq!(
        records.progress(),
        Progress {
            loaded: count,
            failed: 1,
            total: count + 1,
        }
    );
    let formats: Vec<_> = (0..count)
        .map(|record| text(&records, record, Column::Format))
        .collect();
    assert_eq!(formats, expected);
    let issues = records.issues().into_iter().map(|(_, record)| record);
    assert_eq!(issues.collect::<Vec<_>>(), [RecordId(count)]);
    assert!(text(&records, 1, Column::Duration).starts_with("0:00"));
}

#[test]
fn loading_goes_on_with_files_that_come_later() {
    let (sender, receiver) = mpsc::channel();
    let (mut feed, loading) = load_fed(
        NonZeroUsize::new(2).unwrap(),
        |path| tags::read(path, &Custom::default()),
        move |loaded| sender.send(loaded.record).is_ok(),
    );
    let missing = |count| vec![PathBuf::from("/nonexistent/a.mp3"); count];
    let next = |count| {
        let mut records: Vec<_> = receiver.iter().take(count).collect();
        records.sort_unstable();
        records
    };
    feed.add(missing(2));
    assert_eq!(next(2), [RecordId(0), RecordId(1)]);
    feed.add(Vec::new());
    feed.add(missing(1));
    assert_eq!(next(1), [RecordId(2)]);
    feed.add(missing(2));
    drop(feed);
    loading.wait();
    assert_eq!(
        next(3),
        [RecordId(3), RecordId(4)],
        "what was given is read"
    );
}

#[test]
fn loading_stops_when_delivery_fails() {
    let paths = vec![PathBuf::from("/nonexistent/a.mp3"); 1_000];
    let deliveries = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&deliveries);
    let loading = load(
        paths,
        NonZeroUsize::new(1).unwrap(),
        |path| tags::read(path, &Custom::default()),
        move |_| {
            counted.fetch_add(1, Ordering::Relaxed);
            false
        },
    );
    loading.wait();
    assert_eq!(deliveries.load(Ordering::Relaxed), 1);
}

#[test]
fn cancelled_loading_stops_after_the_files_being_read() {
    let paths = vec![PathBuf::from("/nonexistent/a.mp3"); 1_000];
    let (started, first) = mpsc::channel();
    let (resume, resumed) = mpsc::channel::<()>();
    let resumed = Mutex::new(resumed);
    let deliveries = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&deliveries);
    let loading = load(
        paths,
        NonZeroUsize::new(1).unwrap(),
        |path| tags::read(path, &Custom::default()),
        move |_| {
            if counted.fetch_add(1, Ordering::Relaxed) == 0 {
                started.send(()).unwrap();
                resumed.lock().unwrap().recv().unwrap();
            }
            true
        },
    );
    first.recv().unwrap();
    loading.cancel();
    resume.send(()).unwrap();
    loading.wait();
    assert_eq!(deliveries.load(Ordering::Relaxed), 1);
}

fn untagged(name: &str) -> Grid {
    let mut records = Records::new(PathBuf::new(), paths(&[name]), Custom::default());
    records.set(RecordId(0), Ok(metadata(Fields::new())));
    Grid::new(Box::new(records))
}

fn first(column: Column) -> CellId {
    CellId {
        record: RecordId(0),
        field: field(column),
    }
}

#[test]
fn lyrics_cells_keep_the_separator_as_text_also_in_a_custom_tag() {
    let mut records = Records::new(PathBuf::new(), paths(&["song.flac"]), Custom::default());
    let row = RecordId(0);
    records.set(row, Ok(tagged(TagKind::Vorbis, Fields::new())));
    let text = "One; two\n[01:23.45]Three; four";
    let lyrics = first(Column::Tag(Field::Lyrics));
    assert!(records.editable(lyrics));
    assert_eq!(records.values(row, Field::Lyrics, text), [text]);
    let mut read_only = Custom::default();
    let key = tags::NativeKey::new(Location::Vorbis, "LYRICS");
    read_only.choose(Field::Lyrics, Some(vec![key.with(tags::Use::Read)]));
    records.set_custom(&read_only);
    assert!(!records.editable(lyrics));
    assert_eq!(
        records.values(row, Field::Genre, "One; two"),
        ["One", "two"]
    );

    let mut custom = Custom::default();
    let mut tag = tags::CustomTag::named(tags::CustomId(3), "Timed text");
    let field = Field::Custom(tag.id);
    tag.keys = vec![tags::NativeKey::new(Location::Vorbis, "UNSYNCEDLYRICS")];
    custom.insert(tag);
    records.set_custom(&custom);
    assert_eq!(records.values(row, field, text), [text]);
}

#[test]
fn invalid_edits_follow_the_native_tag_and_clear_on_correction() {
    let mut records = Records::new(
        "music".into(),
        paths(&["a.mp3", "b.mp3", "c.flac"]),
        as_they_are(),
    );
    for (row, tag) in [
        (0, TagKind::Id3v24),
        (1, TagKind::Id3v23),
        (2, TagKind::Vorbis),
    ] {
        records.set(RecordId(row), Ok(tagged(tag, Fields::new())));
    }
    let mut grid = Grid::new(Box::new(records));
    let date = first(Column::Tag(Field::ReleaseDate));
    assert!(grid.read_only_field(field(Column::FileName)));
    assert!(!grid.read_only_field(date.field));
    assert!(grid.edit(date, "2023-xx-03"));
    assert_eq!(
        grid.invalid_reason(date),
        Some("Use YYYY, YYYY-MM or YYYY-MM-DD")
    );
    assert!(grid.edit(date, "2023-03"));
    assert_eq!(grid.invalid_reason(date), None);
    assert_eq!(grid.undo(), 1);
    assert!(grid.invalid_reason(date).is_some());
    assert!(grid.edit(date, ""));
    assert_eq!(grid.invalid_reason(date), None);

    let older = CellId {
        record: RecordId(1),
        ..date
    };
    assert!(grid.edit(older, "2023-03"));
    assert_eq!(
        grid.invalid_reason(older),
        Some("ID3v2.3 stores a date as YYYY or YYYY-MM-DD")
    );
    let free_text = CellId {
        record: RecordId(2),
        ..date
    };
    assert!(grid.edit(free_text, "Spring 2023"));
    let reason = grid.invalid_reason(free_text);
    assert_eq!(reason, Some("Use YYYY, YYYY-MM or YYYY-MM-DD"));
    assert!(grid.edit(free_text, "2023-03-04T07:00"));
    assert_eq!(grid.invalid_reason(free_text), None);
    let genre = first(Column::Tag(Field::Genre));
    assert!(grid.edit(genre, "A; ; B"));
    assert_eq!(
        grid.invalid_reason(genre),
        Some("Text contains an empty value")
    );
}

const MONTH: Column = Column::DatePart(Field::ReleaseDate, DatePart::Month);

/// What a month makes of the date has to fit the file, as the date itself does.
#[test]
fn a_month_edits_the_date_as_the_native_tag_can_store_it() {
    let names = ["a.mp3", "b.mp3", "c.flac", "d.flac", "e.flac", "f.flac"];
    let mut records = Records::new("music".into(), paths(&names), as_they_are());
    for (row, tag, dates) in [
        (0, TagKind::Id3v24, &["2004"][..]),
        (1, TagKind::Id3v23, &["2004"]),
        (2, TagKind::Vorbis, &["2004-01-31"]),
        (3, TagKind::Vorbis, &["May 2004"]),
        (4, TagKind::Vorbis, &["2004-06", "2005"]),
        (5, TagKind::Vorbis, &["2004-06-05"]),
    ] {
        let dates = dates.iter().map(|&date| date.to_owned());
        let date = Fields::from([(Field::ReleaseDate, dates.collect())]);
        records.set(RecordId(row), Ok(tagged(tag, date)));
    }
    let mut grid = Grid::new(Box::new(records));
    let at = |row, column| CellId {
        record: RecordId(row),
        field: field(column),
    };
    let date = Column::Tag(Field::ReleaseDate);
    assert!(!grid.read_only_field(field(MONTH)));
    let edit = |grid: &mut Grid, row, month| {
        let accepted = grid.edit(at(row, MONTH), month);
        let date = grid.value(at(row, date)).into_owned();
        let reason = grid.invalid_reason(at(row, MONTH));
        (accepted, date, reason)
    };
    let mut expect = |row, month, date: &str, reason| {
        assert_eq!(edit(&mut grid, row, month), (true, date.to_owned(), reason));
    };
    expect(0, "9", "2004-09", None);
    expect(
        0,
        "13",
        "2004-13",
        Some("The month has to be from 01 to 12"),
    );
    let partial = Some("ID3v2.3 stores a date as YYYY or YYYY-MM-DD");
    expect(1, "9", "2004-09", partial);
    expect(1, "", "2004", None);
    let day = Some("The month does not have this day");
    expect(2, "2", "2004-02-31", day);
    expect(2, "3", "2004-03-31", None);
    expect(4, "7", "2004-07; 2005", None);
    let missing = Some("No file can store a date without its year or month");
    expect(5, "", "2004", missing);
    assert!(!grid.editable(at(3, MONTH)), "no place for a month");
    assert_eq!(grid.value(at(3, date)), "May 2004", "as the file has it");
}

/// ID3 writes a total after its number, so an edit of either decides where the total goes.
#[test]
fn a_total_without_a_number_is_marked() {
    let total = |text: &str| Fields::from([(Field::TrackTotal, vec![text.to_owned()])]);
    let mut numbered = total("12");
    numbered.insert(Field::TrackNumber, vec!["3".to_owned()]);
    let names = ["a.mp3", "b.mp3", "c.flac"];
    let mut records = Records::new("music".into(), paths(&names), Custom::default())
        .with_library(vec![Some(Kept::default()); 3]);
    records.set(RecordId(0), Ok(tagged(TagKind::Id3v24, Fields::new())));
    records.set(RecordId(1), Ok(tagged(TagKind::Id3v24, numbered)));
    records.set(RecordId(2), Ok(tagged(TagKind::Vorbis, Fields::new())));
    let mut grid = Grid::new(Box::new(records));
    let cell = |record, tag| CellId {
        record: RecordId(record),
        field: field(Column::Tag(tag)),
    };
    let marked = |grid: &Grid| {
        [0, 1, 2].map(|record| grid.remark(cell(record, Field::TrackTotal)).is_some())
    };
    let listed = |grid: &Grid| {
        let records = grid.source::<Records>().unwrap();
        records.review(grid.changes());
        records
            .previews(iter::empty())
            .into_iter()
            .filter_map(|changed| (!changed.preview.library.is_empty()).then_some(changed.record.0))
            .collect::<Vec<_>>()
    };
    assert_eq!(listed(&grid), Vec::<u32>::new());
    assert_eq!(marked(&grid), [false; 3]);
    grid.edit(cell(0, Field::TrackTotal), "12");
    grid.edit(cell(2, Field::TrackTotal), "12");
    assert_eq!(marked(&grid), [true, false, false]);
    assert_eq!(listed(&grid), [0]);
    grid.edit(cell(0, Field::TrackNumber), "3");
    assert_eq!(marked(&grid), [false; 3]);
    assert_eq!(listed(&grid), Vec::<u32>::new());
    grid.undo();
    assert_eq!(listed(&grid), [0]);
    grid.edit(cell(1, Field::TrackNumber), "");
    assert_eq!(marked(&grid), [true, true, false], "its number was cleared");
    assert_eq!(listed(&grid), [0, 1]);
}

/// Set tags from the names of the selected files.
fn convert(grid: &mut Grid, pattern: &str) -> Conversion {
    let reader = Reader::new(grid, pattern, names::Options::default());
    let records = grid.touched_records();
    reader.unwrap().apply(grid, &records)
}

/// The issues of a grid's files, each with what failed and the reason.
fn reasons(grid: &Grid) -> Vec<String> {
    let records = grid.source::<Records>().unwrap();
    let issues = records.issues();
    assert_eq!(records.issue_count(), issues.len());
    let files = issues.iter().map(|(_, record)| *record).collect::<Vec<_>>();
    assert!(files.is_sorted());
    let issues = issues.iter().map(|(issue, _)| issue);
    issues
        .map(|issue| format!("{}: {}", issue.title(), issue.reason()))
        .collect()
}

#[test]
fn skipped_files_are_issues_until_an_edit_or_undo() {
    let mut grid = untagged("song.flac");
    let title = first(Column::Tag(Field::Title));
    let mismatch = "unmatched %artist%";
    let note = "Skipped: song.flac: Name does not match pattern";
    let result = convert(&mut grid, mismatch);
    assert_eq!((result.changed, result.skipped), (0, 1));
    assert_eq!(reasons(&grid), [note]);
    assert!(grid.edit(title, "Music"));
    assert_eq!(reasons(&grid), [""; 0]);
    convert(&mut grid, mismatch);
    assert_eq!(reasons(&grid), [note]);
    assert_eq!(grid.undo(), 1);
    assert_eq!(reasons(&grid), [""; 0]);
    convert(&mut grid, mismatch);
    let result = convert(&mut grid, "%artist%");
    assert_eq!((result.changed, result.skipped), (1, 0));
    assert_eq!(reasons(&grid), [""; 0]);
    assert_eq!(grid.value(first(Column::Tag(Field::Artist))), "song");
}

#[test]
fn failed_saves_are_issues_until_an_edit_or_a_save() {
    let mut records = Records::new(
        "/music".into(),
        paths(&["a.flac", "b.flac"]),
        Custom::default(),
    );
    records.set(RecordId(0), Ok(metadata(Fields::new())));
    records.set(RecordId(1), Err(broken()));
    let mut grid = Grid::new(Box::new(records));
    let failed_save = |grid: &mut Grid| {
        let error = Err("disk full".to_owned());
        grid.update_source(|records: &mut Records| records.saved(RecordId(0), None, error));
    };
    let unread = "Failed to read: b.flac: Cannot access the file: not found";
    failed_save(&mut grid);
    // A file can have several issues at once.
    convert(&mut grid, "unmatched %artist%");
    let skipped = "Skipped: a.flac: Name does not match pattern";
    let failed = "Failed to save: a.flac: disk full";
    assert_eq!(reasons(&grid), [failed, skipped, unread]);
    assert!(grid.edit(first(Column::Tag(Field::Title)), "Music"));
    assert_eq!(reasons(&grid), [unread]);
    failed_save(&mut grid);
    assert_eq!(reasons(&grid), [failed, unread]);
    let tags = Some(metadata(Fields::new()));
    let kept = Ok(KeptChanges::new());
    grid.update_source(|records: &mut Records| records.saved(RecordId(0), tags, kept));
    assert_eq!(reasons(&grid), [unread]);
}

/// The reason is the same as that of the cell and of a save, and a save does not count the file.
#[test]
fn refused_edits_are_issues_before_a_save() {
    let mut records = Records::new("/music".into(), paths(&["a.mp3", "b.mp3"]), as_they_are());
    for row in 0..2 {
        records.set(RecordId(row), Ok(tagged(TagKind::Id3v24, Fields::new())));
    }
    let mut grid = Grid::new(Box::new(records));
    let hidden = |grid: &Grid| {
        let records = grid.source::<Records>().unwrap();
        records.review(grid.changes());
        // As if no column showed the edits.
        let previews = records.previews(grid.changes());
        assert_eq!(records.preview_count(grid.changes()), previews.len());
        assert_eq!(records.edited_files(), previews.len());
        let files = previews.iter().map(|changed| changed.record.0);
        files.collect::<Vec<_>>()
    };
    let date = first(Column::Tag(Field::ReleaseDate));
    assert!(grid.edit(date, "2021-13"));
    assert!(grid.edit(first(Column::Tag(Field::Title)), "Music"));
    assert_eq!(hidden(&grid), Vec::<u32>::new());
    let reason = format!("Release date: {}", grid.invalid_reason(date).unwrap());
    assert_eq!(reasons(&grid), [format!("Cannot save: a.mp3: {reason}")]);
    let other = CellId {
        record: RecordId(1),
        field: field(Column::Tag(Field::Title)),
    };
    assert!(grid.edit(other, "Other"));
    assert_eq!(hidden(&grid), [1]);

    // A save that has tried it says the same, once.
    let records = grid.source::<Records>().unwrap();
    let edits = &records.file_edits(grid.changes())[&RecordId(0)];
    let refused = records.plan_all(RecordId(0), edits).file.unwrap();
    let refused = refused.unwrap_err();
    assert_eq!(refused, reason);
    grid.update_source(|records: &mut Records| records.saved(RecordId(0), None, Err(refused)));
    assert_eq!(hidden(&grid), [1]);
    assert_eq!(reasons(&grid), [format!("Failed to save: a.mp3: {reason}")]);

    assert!(grid.edit(date, "2021-12"));
    assert_eq!(hidden(&grid), [0, 1]);
    assert_eq!(reasons(&grid), [""; 0]);
}

/// An `ID3v2` tag has no total without a number. Outside the library, that refuses the edit, unless
/// the number comes with another one.
#[test]
fn the_number_beside_a_total_decides_about_it() {
    let mut records = Records::new("/music".into(), paths(&["a.mp3"]), as_they_are());
    records.set(RecordId(0), Ok(tagged(TagKind::Id3v24, Fields::new())));
    let mut grid = Grid::new(Box::new(records));
    let [total, number] =
        [Field::TrackTotal, Field::TrackNumber].map(|field| first(Column::Tag(field)));
    let invalid = |grid: &Grid| {
        let records = grid.source::<Records>().unwrap();
        records.review(grid.changes());
        let invalid = [total, number].map(|cell| grid.invalid_reason(cell).is_some());
        assert_eq!(records.issue_count(), usize::from(invalid.contains(&true)));
        invalid
    };
    assert!(grid.edit(total, "12"));
    assert_eq!(invalid(&grid), [true, false]);
    assert!(grid.edit(number, "3"));
    assert_eq!(invalid(&grid), [false, false]);
    assert!(grid.edit(number, "3/12"));
    assert!(invalid(&grid)[1]);
    assert!(grid.edit(number, ""));
    assert_eq!(invalid(&grid), [true, false]);
}

/// Such a file has something that the choices for metadata change. The next save includes one that could
/// not be saved, also without an edit.
#[test]
fn a_save_includes_files_without_an_edit() {
    let names = ["a.mp3", "b.mp3", "c.mp3", "d.mp3"];
    let mut records = Records::new("/music".into(), paths(&names), Custom::default());
    for (record, kind) in [TagKind::Id3v23, TagKind::Id3v24, TagKind::Id3v23]
        .into_iter()
        .enumerate()
    {
        let title = Fields::from([(Field::Title, vec!["Music".to_owned()])]);
        records.set(
            RecordId(u32::try_from(record).unwrap()),
            Ok(tagged(kind, title)),
        );
    }
    let mut grid = Grid::new(Box::new(records));
    let review = |grid: &Grid| {
        let records = grid.source::<Records>().unwrap();
        records.review(grid.changes());
        let others = records
            .others()
            .iter()
            .map(|record| record.0)
            .collect::<Vec<_>>();
        let previews = records.previews(iter::empty());
        assert_eq!(records.preview_count(iter::empty()), previews.len());
        assert!(previews.iter().all(|Changed { preview, .. }| matches!(
            preview.other.first(),
            Some(crate::tags::SaveChange::Convert(..))
        )));
        assert_eq!(previews.len(), others.len() + records.edited_files());
        (records.edited_files(), others)
    };
    assert_eq!(review(&grid), (0, vec![0, 2]));
    assert!(grid.edit(first(Column::Tag(Field::Title)), "New"));
    assert!(grid.edit(first(Column::Tag(Field::Artist)), "Someone"));
    assert_eq!(review(&grid), (1, vec![2]));

    grid.update_source(|records: &mut Records| {
        records.saved(RecordId(2), None, Err("disk full".to_owned()));
        records.set(RecordId(3), Ok(tagged(TagKind::Id3v22, Fields::new())));
    });
    assert_eq!(review(&grid), (1, vec![2, 3]));
    let failed = "Failed to save: c.mp3: disk full";
    assert_eq!(reasons(&grid)[0], failed);
    let title = CellId {
        record: RecordId(2),
        field: field(Column::Tag(Field::Title)),
    };
    assert!(grid.edit(title, "New"));
    assert_eq!(review(&grid), (2, vec![3]));
    grid.undo();
    assert_eq!(review(&grid), (1, vec![2, 3]));
}

/// A part of a date shows an edit of the whole date if nothing else of it changes.
#[test]
fn previews_have_the_edits_that_no_column_shows() {
    let mut records = Records::new("/music".into(), paths(&["a.flac", "b.flac"]), as_they_are());
    let tags = Fields::from([
        (Field::ReleaseDate, vec!["2004-05-03".to_owned()]),
        (Field::Artist, vec!["Nora Vale feat. Tom Reed".to_owned()]),
    ]);
    for record in [0, 1].map(RecordId) {
        records.set(record, Ok(metadata(tags.clone())));
    }
    let mut grid = Grid::new(Box::new(records));
    let year = Column::DatePart(Field::ReleaseDate, DatePart::Year);
    let shown = [Column::Tag(Field::Title), year].map(field);
    grid.set_column_layout(
        (0..grid.fields()).map(|id| (FieldId(id), shown.contains(&FieldId(id)))),
    );
    let edits = |grid: &Grid| {
        let records = grid.source::<Records>().unwrap();
        records.review(grid.changes());
        let previews = records.previews(grid.unseen_changes());
        assert_eq!(records.preview_count(grid.unseen_changes()), previews.len());
        let edits = previews.into_iter().flat_map(
            |Changed {
                 record, preview, ..
             }| {
                let edits = preview.hidden.into_iter();
                edits.map(move |edit| {
                    let [before, after] = [edit.before, edit.after].map(|values| values.join("; "));
                    format!("{} {}: {before} → {after}", record.0, edit.tag)
                })
            },
        );
        edits.collect::<Vec<_>>()
    };
    let date = Column::Tag(Field::ReleaseDate);
    assert!(grid.edit(first(Column::Tag(Field::Title)), "New"));
    assert!(grid.edit(first(date), "2005-05-03"));
    assert_eq!(edits(&grid), [""; 0]);
    assert!(grid.edit(first(date), "2005-05-03T07:00"));
    let with_time = "0 Release date: 2004-05-03 → 2005-05-03T07:00";
    assert_eq!(edits(&grid), [with_time]);
    // There is no time without a day, so a save would refuse this one.
    assert!(grid.edit(first(date), "2005-05T07:00"));
    assert_eq!(edits(&grid), [""; 0]);
    assert!(grid.edit(first(date), "2005-06"));
    assert_eq!(edits(&grid), ["0 Release date: 2004-05-03 → 2005-06"]);
    let artist = CellId {
        record: RecordId(1),
        field: field(Column::Tag(Field::Artist)),
    };
    // Only how the text is split changes.
    grid.resplit([(artist, splits::SPLIT.to_owned())]);
    assert_eq!(
        edits(&grid),
        [
            "0 Release date: 2004-05-03 → 2005-06",
            &format!("1 Artist split:  → {}", splits::SPLIT),
        ]
    );
    grid.set_column_visible(field(date), true);
    assert_eq!(edits(&grid).len(), 1);
}

#[test]
fn unchanged_conversion_preserves_sort() {
    let mut grid = untagged("song.flac");
    let name = field(Column::FileName).0;
    grid.sort_by_column(name, false);
    convert(&mut grid, "%title%");
    assert!(!grid.sort(name).unwrap().stale);
    convert(&mut grid, "unmatched %artist%");
    grid.sort_by_column(name, false);
    convert(&mut grid, "unmatched %artist%");
    assert!(!grid.sort(name).unwrap().stale);
}

/// A layout saved before there were columns for the parts of a date has no place for them.
#[test]
fn new_parts_follow_their_date_in_a_saved_layout() {
    let mut grid = untagged("a.flac");
    let [title, date] = [Field::Title, Field::ReleaseDate].map(|tag| field(Column::Tag(tag)));
    let [year, month, day] =
        DatePart::ALL.map(|part| field(Column::DatePart(Field::ReleaseDate, part)));
    let mut order = |layout: &[(FieldId, bool)]| {
        grid.set_column_layout(layout.iter().copied());
        grid.column_layout().take(5).collect::<Vec<_>>()
    };
    let hidden = |field| (field, false);
    let [first, last] = [(date, true), (title, false)];
    let expected = [first, hidden(year), hidden(month), hidden(day), last];
    assert_eq!(order(&[first, last]), expected);
    // There was one for the month already, which can be anywhere.
    let month = (month, true);
    let expected = [first, hidden(year), month, hidden(day), last];
    assert_eq!(order(&[first, month, last]), expected);
    let expected = [month, first, hidden(year), hidden(day), last];
    assert_eq!(order(&[month, first, last]), expected);
    let expected = [first, hidden(year), hidden(day), last, month];
    assert_eq!(order(&[first, last, month]), expected);
}

#[test]
fn ratings_sort_by_their_number() {
    let stored = ["0.7", "0.65", "", "0.78", "0", "1", "0.625", "0.6"];
    let mut records = Records::new(PathBuf::new(), paths(&stored), Custom::default());
    for (record, rating) in (0..).zip(stored) {
        let rating = Fields::from([(Field::Rating, vec![rating.to_owned()])]);
        records.set(RecordId(record), Ok(tagged(TagKind::Vorbis, rating)));
    }
    let mut grid = Grid::new(Box::new(records));
    let rating = field(Column::Tag(Field::Rating));
    grid.set_column_visible(rating, true);
    let column = (0..grid.columns()).find(|&column| grid.field(column) == rating);
    let column = column.unwrap();
    grid.sort_by_column(column, false);
    let shown = (0..grid.rows()).map(|row| {
        let cell = grid.cell(Position { row, column });
        grid.value(cell).into_owned()
    });
    assert_eq!(
        shown.collect::<Vec<_>>(),
        ["", "", "3", "3.125", "3.25", "3.5", "3.9", "5"]
    );
    // No stars are no rating.
    let last = grid.cell(Position {
        row: grid.rows() - 1,
        column,
    });
    assert!(grid.edit(last, "0"));
    assert_eq!(grid.value(last), "");
}
