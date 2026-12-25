//! Listing folders that are not in the index.

use std::{
    ffi::OsStr,
    fs, io,
    os::unix::{ffi::OsStrExt, fs::PermissionsExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use tempfile::tempdir;

use super::{fixture, threads};
use crate::{
    library::{Content, LiveEvent, list_folder, read_listed},
    tags::{Custom, Field, Format},
};

const LIMIT: usize = 1000;

/// List a folder to the end, with `top` as the top of the file system.
fn list(folder: &Path, subfolders: bool, top: &Path) -> Vec<LiveEvent> {
    let mut events = Vec::new();
    let stop = AtomicBool::new(false);
    list_folder(folder, subfolders, top, LIMIT, threads(), &stop, |event| {
        events.push(event);
        true
    });
    events
}

type Unlisted = Vec<(PathBuf, io::Error)>;

/// The files of a finished listing, each with what was read, in listing order, and what could
/// not be listed.
fn listed(events: Vec<LiveEvent>) -> (Vec<(PathBuf, Content)>, Unlisted) {
    let mut events = events.into_iter();
    let Some(LiveEvent::Found { files, unlisted }) = events.next() else {
        panic!("a listing starts with the files found");
    };
    let mut contents = vec![None; files.len()];
    let mut finished = false;
    for event in events {
        assert!(!finished, "nothing follows the end");
        match event {
            LiveEvent::Read(batch) => {
                for (position, content) in batch {
                    assert!(contents[position].replace(content).is_none());
                }
            }
            LiveEvent::Finished => finished = true,
            other => panic!("unexpected {other:?}"),
        }
    }
    assert!(finished);
    let contents = contents.into_iter().map(|content| content.expect("read"));
    (files.into_iter().zip(contents).collect(), unlisted)
}

fn names(files: &[(PathBuf, Content)]) -> Vec<&Path> {
    files.iter().map(|(path, _)| path.as_path()).collect()
}

#[test]
fn a_folder_is_listed_and_read_without_a_store() {
    let dir = tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir_all(music.join("Album")).unwrap();
    // A name that is not UTF-8 is listed and read like any other.
    let raw = OsStr::from_bytes(b"caf\xe9.flac");
    fixture("tone.flac", &music.join("Album/b.flac"));
    fixture("tone.flac", &music.join(raw));
    fs::write(music.join("broken.mp3"), b"not audio").unwrap();
    fs::write(music.join("notes.txt"), b"text").unwrap();

    let (files, unlisted) = listed(list(&music, false, Path::new("/")));
    assert_eq!(names(&files), [Path::new("broken.mp3"), Path::new(raw)]);
    assert!(unlisted.is_empty());
    assert!(matches!(
        &files[0].1,
        Content::Unreadable { reason, .. } if &**reason == "Not a recognized audio file"
    ));
    let Content::Readable(info) = &files[1].1 else {
        panic!("the file is read");
    };
    assert_eq!(info.format, Format::Flac);
    assert_eq!(
        info.in_file(&Custom::default()).values(Field::Title),
        [""; 0]
    );

    let (files, _) = listed(list(&music, true, Path::new("/")));
    assert_eq!(
        names(&files),
        [
            Path::new("broken.mp3"),
            Path::new(raw),
            Path::new("Album/b.flac")
        ]
    );
    // An empty folder ends at once.
    let empty = dir.path().join("Empty");
    fs::create_dir(&empty).unwrap();
    assert!(matches!(
        &list(&empty, true, Path::new("/"))[..],
        [LiveEvent::Found { files, unlisted }, LiveEvent::Finished]
            if files.is_empty() && unlisted.is_empty()
    ));
}

#[test]
fn folders_that_cannot_be_read_are_reported() {
    let dir = tempdir().unwrap();
    let music = dir.path().join("Music");
    let locked = music.join("Locked");
    fs::create_dir_all(&locked).unwrap();
    fixture("tone.flac", &music.join("a.flac"));
    fixture("tone.flac", &locked.join("b.flac"));

    let events = list(&dir.path().join("Gone"), true, Path::new("/"));
    assert!(matches!(
        &events[..],
        [LiveEvent::Failed(error)] if error.contains("No such file")
    ));
    let events = list(&music.join("a.flac"), true, Path::new("/"));
    assert!(matches!(&events[..], [LiveEvent::Failed(_)]));

    let permissions = fs::metadata(&locked).unwrap().permissions();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    // An administrator can read the folder anyway.
    let denied = fs::read_dir(&locked).is_err();
    let chosen = list(&locked, false, Path::new("/"));
    let above = list(&music, true, Path::new("/"));
    fs::set_permissions(&locked, permissions).unwrap();
    if denied {
        assert!(matches!(
            &chosen[..],
            [LiveEvent::Failed(error)] if error.contains("Permission denied")
        ));
        let (files, unlisted) = listed(above);
        assert_eq!(names(&files), [Path::new("a.flac")]);
        let [(path, _)] = &unlisted[..] else {
            panic!("one subfolder could not be listed");
        };
        assert_eq!(path, Path::new("Locked"));
    }
}

#[test]
fn only_a_scan_from_the_top_passes_by_the_system_folders() {
    let dir = tempdir().unwrap();
    let top = dir.path().join("top");
    for folder in ["proc", "sys", "dev", "home", "home/proc"] {
        fs::create_dir_all(top.join(folder)).unwrap();
        fs::write(top.join(folder).join("x.mp3"), b"not audio").unwrap();
    }
    fs::write(top.join("top.mp3"), b"not audio").unwrap();
    let files = |folder: &Path, subfolders, top: &Path| {
        let (files, _) = listed(list(folder, subfolders, top));
        let files = files.into_iter().map(|(path, _)| path);
        files.collect::<Vec<_>>()
    };
    let paths = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
    assert_eq!(
        files(&top, true, &top),
        paths(&["top.mp3", "home/x.mp3", "home/proc/x.mp3"])
    );
    assert_eq!(files(&top, false, &top), paths(&["top.mp3"]));
    // Chosen itself, a system folder is listed, as is one of that name elsewhere.
    assert_eq!(files(&top.join("proc"), true, &top), paths(&["x.mp3"]));
    assert_eq!(
        files(&top.join("home"), true, &top),
        paths(&["x.mp3", "proc/x.mp3"])
    );
    // The same folder is listed whole when it is not the top.
    assert_eq!(files(&top, true, dir.path()).len(), 6);
}

#[test]
fn a_folder_over_the_limit_is_counted_and_not_read() {
    let dir = tempdir().unwrap();
    for name in ["a.mp3", "b.mp3", "c.mp3"] {
        fs::write(dir.path().join(name), b"not audio").unwrap();
    }
    let run = |limit| {
        let mut events = Vec::new();
        let stop = AtomicBool::new(false);
        let top = Path::new("/");
        list_folder(dir.path(), true, top, limit, threads(), &stop, |event| {
            events.push(event);
            true
        });
        events
    };
    assert!(matches!(&run(2)[..], [LiveEvent::TooMany(3)]));
    assert!(matches!(
        &run(3)[..],
        [LiveEvent::Found { .. }, .., LiveEvent::Finished]
    ));
}

#[test]
fn a_listing_can_be_cancelled_during_the_scan_and_during_the_reads() {
    let dir = tempdir().unwrap();
    for index in 0..300 {
        fixture("tone.mp3", &dir.path().join(format!("{index}.mp3")));
    }
    let top = Path::new("/");
    // Stopped before or during the scan, a listing reports nothing. The scan's own tests show
    // that it stops between folders.
    let stop = AtomicBool::new(true);
    list_folder(dir.path(), true, top, LIMIT, threads(), &stop, |event| {
        panic!("reported {event:?} with stop already set")
    });

    // Refusing the files found starts no read.
    let stop = AtomicBool::new(false);
    let mut events = Vec::new();
    list_folder(dir.path(), true, top, LIMIT, threads(), &stop, |event| {
        events.push(event);
        false
    });
    assert!(matches!(&events[..], [LiveEvent::Found { files, .. }] if files.len() == 300));

    // The stop flag set during the reads ends them without reading the rest.
    let mut events = Vec::new();
    list_folder(dir.path(), true, top, LIMIT, threads(), &stop, |event| {
        if matches!(event, LiveEvent::Read(_)) {
            stop.store(true, Ordering::Relaxed);
        }
        events.push(event);
        true
    });
    let [LiveEvent::Found { .. }, LiveEvent::Read(batch)] = &events[..] else {
        panic!("expected the files and one batch, got {events:?}");
    };
    assert!((1..=256).contains(&batch.len()));

    // So does refusing a batch.
    let stop = AtomicBool::new(false);
    let mut batches = 0;
    list_folder(dir.path(), true, top, LIMIT, threads(), &stop, |event| {
        assert!(!matches!(event, LiveEvent::Finished));
        batches += usize::from(matches!(event, LiveEvent::Read(_)));
        !matches!(event, LiveEvent::Read(_))
    });
    assert_eq!(batches, 1);
}

#[test]
fn listed_files_are_read_again_under_their_numbers() {
    let dir = tempdir().unwrap();
    let kept = dir.path().join("kept.flac");
    fixture("tone.flac", &kept);
    let files = vec![(7, kept), (3, dir.path().join("gone.flac"))];
    let mut events = Vec::new();
    read_listed(files.clone(), threads(), &AtomicBool::new(false), |event| {
        events.push(event);
        true
    });
    assert!(matches!(events.pop(), Some(LiveEvent::Finished)));
    let mut read: Vec<_> = events
        .into_iter()
        .flat_map(|event| match event {
            LiveEvent::Read(batch) => batch,
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    read.sort_by_key(|(number, _)| *number);
    assert!(matches!(
        &read[..],
        [(3, Content::Unreadable { .. }), (7, Content::Readable(_))]
    ));

    let stop = AtomicBool::new(true);
    read_listed(files, threads(), &stop, |event| {
        panic!("reported {event:?} with stop already set")
    });
}
