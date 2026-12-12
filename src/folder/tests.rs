use std::{
    fs,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};

use lofty::{file::FileType, properties::FileProperties};

use super::{
    records::{duration, megabytes},
    *,
};
use crate::{
    grid::{CellId, FieldId, Grid, Position, RecordId, Source},
    tags::{Field, Fields, Metadata, TagKind},
};

fn touch(root: &Path, path: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"").unwrap();
}

fn paths(names: &[&str]) -> Vec<PathBuf> {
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
        ".hidden.mp3",
        "._resource fork.mp3",
        ".cache/hidden folder.mp3",
    ] {
        touch(root, path);
    }
    fs::create_dir(root.join("Empty")).unwrap();

    let found = scan(root, true).unwrap();
    assert!(found.errors.is_empty(), "{:?}", found.errors);
    assert_eq!(
        found.files,
        paths(&[
            "Album/CD2/01.opus",
            "Album/Track 9.FLAC",
            "Album/Track 10.mp3",
            "album 2/01.Ogg",
            "Top.wv",
        ])
    );
    assert_eq!(scan(root, false).unwrap().files, paths(&["Top.wv"]));
}

#[cfg(unix)]
#[test]
fn scanning_lists_file_links_but_not_folder_links() {
    use std::os::unix::fs::symlink;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    touch(root, "Real/song.mp3");
    symlink(root.join("Real/song.mp3"), root.join("Linked song.mp3")).unwrap();
    symlink(root.join("Real"), root.join("Linked folder")).unwrap();
    symlink(root, root.join("Real/Loop")).unwrap();
    symlink(root.join("missing.mp3"), root.join("Dangling.mp3")).unwrap();

    let found = scan(root, true).unwrap();
    assert_eq!(found.files, paths(&["Linked song.mp3", "Real/song.mp3"]));
    let errors: Vec<_> = found.errors.iter().map(|(path, _)| path.clone()).collect();
    assert_eq!(errors, paths(&["Dangling.mp3"]));
}

#[cfg(unix)]
#[test]
fn scanning_reports_unreadable_subfolders_and_continues() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    touch(root, "Locked/hidden.mp3");
    touch(root, "Open/visible.mp3");
    let locked = root.join("Locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    // Privileged users can read the folder anyway, which leaves nothing to test.
    let readable = fs::read_dir(&locked).is_ok();
    let found = scan(root, true);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    if readable {
        return;
    }
    let found = found.unwrap();
    assert_eq!(found.files, paths(&["Open/visible.mp3"]));
    assert_eq!(found.errors.len(), 1);
    assert_eq!(found.errors[0].0, PathBuf::from("Locked"));

    assert!(scan(&root.join("Missing"), true).is_err());
}

fn metadata(fields: Fields) -> Metadata {
    tagged(TagKind::Vorbis, fields)
}

fn tagged(tag: TagKind, fields: Fields) -> Metadata {
    Metadata {
        format: FileType::Flac,
        properties: FileProperties::new(
            Duration::from_millis(3_725_400),
            Some(1_000),
            Some(987),
            Some(44_100),
            Some(16),
            Some(2),
            None,
        ),
        size: 12_345_678,
        fields,
        tag,
    }
}

fn text(records: &Records, record: u32, column: Column) -> String {
    let field = COLUMNS.iter().position(|&c| c == column).unwrap();
    records.text(RecordId(record), FieldId(field)).into_owned()
}

#[test]
fn records_show_paths_at_once_and_tags_once_loaded() {
    let mut records = Records::new(
        PathBuf::from("/music"),
        paths(&["Album/01 Intro.flac", "Loose.mp3", "Album/02 Broken.flac"]),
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
    assert_eq!(text(&records, 0, Column::Status), "Loading…");
    assert_eq!(text(&records, 0, Column::Tag(Field::Title)), "");
    assert_eq!(records.path(RecordId(1)), Path::new("/music/Loose.mp3"));

    records.set(
        RecordId(0),
        Ok(metadata(Fields::from([
            (Field::Title, vec!["Intro".into()]),
            (Field::Artist, vec!["One".into(), "Two".into()]),
        ]))),
    );
    records.set(RecordId(2), Err("Unknown audio format".into()));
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
    assert_eq!(text(&records, 0, Column::Bitrate), "987 kbps");
    assert_eq!(text(&records, 0, Column::SampleRate), "44100 Hz");
    assert_eq!(text(&records, 0, Column::Channels), "2");
    assert_eq!(text(&records, 0, Column::Size), "12.3 MB");
    assert_eq!(text(&records, 0, Column::Status), "");
    assert_eq!(text(&records, 2, Column::Status), "Unknown audio format");
    assert_eq!(text(&records, 2, Column::Size), "");
}

#[test]
fn only_loaded_tag_cells_the_tag_can_store_are_editable() {
    let mut records = Records::new(PathBuf::new(), paths(&["a.mp3", "b.mp3", "c.mp3", "d.wav"]));
    records.set(RecordId(0), Ok(metadata(Fields::new())));
    records.set(RecordId(2), Err("broken".into()));
    records.set(RecordId(3), Ok(tagged(TagKind::Riff, Fields::new())));
    let title = FieldId(1);
    let column = |wanted| FieldId(COLUMNS.iter().position(|&c| c == wanted).unwrap());
    let album_artist = column(Column::Tag(Field::AlbumArtist));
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
fn loading_reads_every_file_and_reports_failures() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("broken.mp3"), b"not audio").unwrap();
    let mut files = scan(&fixtures, false).unwrap().files;
    assert_eq!(files.len(), 8);
    files.push(PathBuf::from("broken.mp3"));
    let mut full: Vec<_> = files[..8].iter().map(|path| fixtures.join(path)).collect();
    full.push(dir.path().join("broken.mp3"));

    let (sender, receiver) = mpsc::channel();
    let loading = load(full, NonZeroUsize::new(3).unwrap(), move |loaded| {
        sender.send(loaded).is_ok()
    });
    let mut records = Records::new(PathBuf::new(), files);
    for loaded in receiver.iter().take(9) {
        records.set(loaded.record, loaded.result);
    }
    loading.wait();
    assert_eq!(
        records.progress(),
        Progress {
            loaded: 8,
            failed: 1,
            total: 9,
        }
    );
    let formats: Vec<_> = (0..8)
        .map(|record| text(&records, record, Column::Format))
        .collect();
    assert_eq!(
        formats,
        [
            "AIFF",
            "FLAC",
            "MP4",
            "MPEG audio",
            "Ogg Vorbis",
            "Opus",
            "WAV",
            "WavPack"
        ]
    );
    assert_ne!(text(&records, 8, Column::Status), "");
    assert!(text(&records, 1, Column::Duration).starts_with("0:00"));
}

#[test]
fn loading_stops_when_delivery_fails() {
    let paths = vec![PathBuf::from("/nonexistent/a.mp3"); 1_000];
    let (sender, receiver) = mpsc::channel();
    let loading = load(paths, NonZeroUsize::new(2).unwrap(), move |loaded| {
        sender.send(loaded).is_ok()
    });
    drop(receiver);
    loading.wait();
}
