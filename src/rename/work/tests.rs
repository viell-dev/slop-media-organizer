use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    rc::Rc,
    time::{Duration, UNIX_EPOCH},
};

use tempfile::TempDir;

use super::*;
use crate::{
    player::Part,
    subtracks::KeptSong,
    tags::{Field, KeptValue},
    testing::{self, native, slashes},
};

/// How many points are left before something happens.
type Next = (usize, Box<dyn FnOnce()>);

thread_local! {
    static NEXT: RefCell<Option<Next>> = const { RefCell::new(None) };
    /// The points that were passed.
    static PASSED: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn point(what: &'static str) {
    PASSED.with_borrow_mut(|passed| passed.push(what));
    match NEXT.take() {
        Some((0, happen)) => happen(),
        next => NEXT.set(next.map(|(left, happen)| (left - 1, happen))),
    }
}

/// Run something in which the app crashes after passing this many points. Returns `None` if it did.
pub(in crate::rename) fn crash_after<R>(points: usize, run: impl FnOnce() -> R) -> Option<R> {
    NEXT.set(Some((
        points,
        Box::new(|| resume_unwind(Box::new("crash"))),
    )));
    let result = catch_unwind(AssertUnwindSafe(run)).ok();
    NEXT.take();
    result
}

/// What is in a folder: each file with its text, and each folder with nothing.
pub(in crate::rename) type Tree = BTreeMap<String, Option<String>>;

pub(in crate::rename) fn tree(folder: &Path) -> Tree {
    let mut tree = Tree::new();
    let mut pending = vec![folder.to_owned()];
    while let Some(inner) = pending.pop() {
        for entry in fs::read_dir(inner).unwrap() {
            let path = entry.unwrap().path();
            let name = slashes(path.strip_prefix(folder).unwrap());
            if path.is_dir() {
                tree.insert(name, None);
                pending.push(path);
            } else {
                tree.insert(name, Some(fs::read_to_string(&path).unwrap()));
            }
        }
    }
    tree
}

/// Files with their texts, in folders without anything else.
fn files(files: &[(&str, &str)]) -> Tree {
    let mut tree = Tree::new();
    for (path, text) in files {
        for folder in parent(Path::new(path)).ancestors() {
            if !folder.as_os_str().is_empty() {
                tree.insert(slashes(folder), None);
            }
        }
        tree.insert((*path).to_owned(), Some((*text).to_owned()));
    }
    tree
}

fn control(run: impl FnOnce(&Control<'_>)) {
    run(&Control {
        stop: &AtomicBool::new(false),
        progress: &|_| {},
    });
}

/// What a library has for a file that is not in it.
#[expect(clippy::unnecessary_wraps, reason = "reading the library can fail")]
fn not_listed(_: &Path) -> Result<Option<Kept>, String> {
    Ok(None)
}

/// Give a file the time that all of them have.
fn set_time(path: &Path) {
    let time = UNIX_EPOCH + Duration::from_hours(400_000);
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

/// A folder on another drive.
#[cfg(not(windows))]
pub(in crate::rename) fn other_drive() -> TempDir {
    tempfile::tempdir_in("/dev/shm").unwrap()
}

/// How the folders start that count as another drive, as not every computer with Windows has one.
#[cfg(windows)]
const OTHER_DRIVE: &str = "other-drive-";

#[cfg(windows)]
pub(in crate::rename) fn other_drive() -> TempDir {
    // This can be a real one.
    let folder = std::env::var_os("OTHER_DRIVE").map_or_else(std::env::temp_dir, PathBuf::from);
    let mut builder = tempfile::Builder::new();
    builder.prefix(OTHER_DRIVE).tempdir_in(folder).unwrap()
}

#[cfg(windows)]
pub(super) fn number(folder: &Path) -> Option<u64> {
    let is_other = |name: &std::ffi::OsStr| name.to_string_lossy().starts_with(OTHER_DRIVE);
    folder.iter().any(is_other).then_some(0)
}

struct Place {
    /// The folder with the notes.
    notes: TempDir,
    /// The folder with the files.
    here: TempDir,
    /// A folder on another drive.
    there: TempDir,
}

const FILES: [(&str, &str); 5] = [
    ("Old/1.flac", "one"),
    ("Old/2.flac", "two"),
    ("Old/3.flac", "three"),
    ("Old/album.cue", "1.flac 2.flac"),
    ("Old/Scans/back.jpg", "back"),
];

impl Place {
    fn new() -> Self {
        let place = Self {
            notes: tempfile::tempdir().unwrap(),
            here: tempfile::tempdir().unwrap(),
            there: other_drive(),
        };
        for (path, text) in FILES {
            let path = place.here(path);
            fs::create_dir_all(parent(&path)).unwrap();
            fs::write(&path, text).unwrap();
            // Only their names tell some of them apart.
            set_time(&path);
        }
        place
    }

    fn renames(&self) -> Renames {
        Renames::new(self.notes.path())
    }

    fn here(&self, path: &str) -> PathBuf {
        native(&self.here.path().join(path))
    }

    fn there(&self, path: &str) -> PathBuf {
        native(&self.there.path().join(path))
    }

    fn file(from: PathBuf, to: PathBuf) -> File {
        let [from, to] = [from, to].map(|path| native(&path));
        File {
            song: from
                .extension()
                .is_some_and(|extension| extension == "flac"),
            base: parent(parent(&to)).to_owned(),
            from,
            to,
            sheet: None,
            kept: Kept::default(),
        }
    }

    /// The whole folder gets another name, two files take each other's place, one only gets other
    /// capitals, and the sheet follows.
    fn work(&self, target: &Path) -> Work {
        let names = [
            ("1.flac", "2.flac"),
            ("2.flac", "1.flac"),
            ("3.flac", "3.FLAC"),
            ("album.cue", "Album.cue"),
            ("Scans/back.jpg", "Scans/back.jpg"),
        ];
        let from = self.here("Old");
        let file = |(old, new)| Self::file(from.join(old), target.join(new));
        let mut files: Vec<_> = names.map(file).into();
        files[3].sheet = Some(Rewrite {
            before: b"1.flac 2.flac".to_vec(),
            after: b"2.flac 1.flac".to_vec(),
        });
        Work {
            files,
            emptied: vec![self.here("Old/Scans"), self.here("Old")],
            ..Work::default()
        }
    }
}

const RENAMED: [(&str, &str); 5] = [
    ("New/2.flac", "one"),
    ("New/1.flac", "two"),
    ("New/3.FLAC", "three"),
    ("New/Album.cue", "2.flac 1.flac"),
    ("New/Scans/back.jpg", "back"),
];

#[test]
fn files_are_renamed_on_their_drive_and_on_another_one_and_back() {
    for elsewhere in [false, true] {
        let place = Place::new();
        let target = if elsewhere { &place.there } else { &place.here };
        let old = place.here("Old/1.flac");
        let time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1 << 30);
        let old = fs::File::options().write(true).open(&old).unwrap();
        old.set_modified(time).unwrap();
        drop(old);
        control(|control| {
            let renames = place.renames();
            assert_eq!(renames.last(), None);
            let work = place.work(&target.path().join("New"));
            let done = renames.run(&work, control).unwrap();
            assert_eq!(done.left, None);
            let followed = done.renames();
            assert_eq!((followed.copies, followed.files.len()), (false, 3));
            assert_eq!(tree(target.path()), files(&RENAMED));
            if elsewhere {
                assert_eq!(tree(place.here.path()), Tree::new());
            }
            let modified = fs::metadata(target.path().join("New/2.flac")).unwrap();
            assert_eq!(modified.modified().unwrap(), time);
            // Until the library has followed, no other rename can start.
            assert!(matches!(
                renames.run(&work, control),
                Err(Failure::Stuck(_))
            ));
            renames.close(done).unwrap();
            let last = Some(Last {
                copies: false,
                songs: 3,
            });
            assert_eq!(renames.last(), last);

            let (work, notes) = renames.undo(not_listed).unwrap();
            assert_eq!(notes, Vec::<String>::new());
            let done = renames.run(&work, control).unwrap();
            assert_eq!(done.renames().deleted, Vec::<PathBuf>::new());
            renames.close(done).unwrap();
            assert_eq!(tree(place.here.path()), files(&FILES));
            if elsewhere {
                assert_eq!(tree(place.there.path()), Tree::new());
            }
            assert_eq!(renames.last(), None);
            assert_eq!(tree(place.notes.path()), Tree::new());
        });
    }
}

/// Files that are about to be renamed, and what is there before and after that.
struct Scene {
    place: Place,
    work: Work,
    before: [Tree; 2],
    after: [Tree; 2],
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    /// A whole folder gets another name, or goes to another drive.
    Here,
    There,
    /// The same, but the last file cannot get its name.
    BlockedHere,
    BlockedThere,
    Copy,
    /// Two files take each other's names, and nothing else happens.
    Trade,
    /// Two files trade names and a playlist gets the new ones without leaving its folder.
    Playlist,
    Undo,
    UndoCopy,
}

impl Scene {
    fn new(kind: Kind) -> Self {
        let place = Place::new();
        let elsewhere = matches!(kind, Kind::There | Kind::BlockedThere);
        let target = if elsewhere { &place.there } else { &place.here };
        let mut work = place.work(&target.path().join("New"));
        work.copies = matches!(kind, Kind::Copy | Kind::UndoCopy);
        let mut after = files(&RENAMED);
        match kind {
            Kind::BlockedHere | Kind::BlockedThere => {
                fs::create_dir(target.path().join("New")).unwrap();
                fs::write(target.path().join("New/3.FLAC"), "other").unwrap();
            }
            Kind::Trade | Kind::Playlist => {
                let [first, second] = ["Old/1.flac", "Old/2.flac"].map(|path| place.here(path));
                work = Work {
                    files: vec![
                        Place::file(first.clone(), second.clone()),
                        Place::file(second, first),
                    ],
                    ..Work::default()
                };
                let traded = [("Old/2.flac", "one"), ("Old/1.flac", "two")];
                after = files(&[&FILES[2..], &traded].concat());
                if matches!(kind, Kind::Playlist) {
                    let name = "Old/songs.m3u";
                    let path = place.here(name);
                    let mut list = Place::file(path.clone(), path.clone());
                    let text = "2.flac\r\n1.flac";
                    let before = b"1.flac\r\n2.flac".to_vec();
                    fs::write(path, &before).unwrap();
                    list.sheet = Some(Rewrite {
                        before,
                        after: text.as_bytes().to_vec(),
                    });
                    work.files.push(list);
                    after.insert(name.to_owned(), Some(text.to_owned()));
                }
            }
            Kind::Copy => after = files(&[FILES, RENAMED].concat()),
            Kind::Undo | Kind::UndoCopy => {
                let renames = place.renames();
                control(|control| {
                    renames.close(renames.run(&work, control).unwrap()).unwrap();
                });
                work = renames.undo(not_listed).unwrap().0;
                after = files(&FILES);
            }
            Kind::Here | Kind::There => {}
        }
        let before = [tree(place.here.path()), tree(place.there.path())];
        let after = match kind {
            Kind::BlockedHere | Kind::BlockedThere => before.clone(),
            Kind::There => [Tree::new(), after],
            _ => [after, Tree::new()],
        };
        Self {
            place,
            work,
            before,
            after,
        }
    }

    fn run(&self) {
        control(|control| {
            let renames = self.place.renames();
            match renames.run(&self.work, control) {
                Ok(done) => renames.close(done).unwrap(),
                Err(failure) => assert!(matches!(failure, Failure::Failed { .. }), "{failure:?}"),
            }
        });
    }

    fn recover(&self) {
        let renames = self.place.renames();
        match renames.recover().unwrap() {
            Recovered::Nothing => {}
            Recovered::PutBack(lost) => assert_eq!(lost, [""; 0].map(PathBuf::from)),
            Recovered::Finished(done) => renames.close(*done).unwrap(),
        }
    }

    /// Check that either everything has happened or nothing.
    fn assert_whole(&self, kind: Kind, at: (usize, usize)) {
        let folders = [&self.place.here, &self.place.there];
        let now = folders.map(|folder| tree(folder.path()));
        let renames = self.place.renames();
        assert!(!renames.pending.exists());
        if now != self.before {
            assert_eq!(now, self.after, "{kind:?} {at:?}");
            let undone = matches!(kind, Kind::Undo | Kind::UndoCopy);
            assert_eq!(renames.last().is_some(), !undone, "{kind:?} {at:?}");
        }
    }
}

#[test]
fn a_crash_at_any_point_leaves_the_old_files_or_the_new_ones() {
    // The app can crash again while it recovers.
    let crash_twice = |kind| {
        for first in 0.. {
            for second in 0.. {
                let scene = Scene::new(kind);
                if crash_after(first, || scene.run()).is_some() {
                    scene.assert_whole(kind, (first, second));
                    assert!(first > 10, "{kind:?}");
                    return;
                }
                let recovered = crash_after(second, || scene.recover());
                scene.recover();
                scene.assert_whole(kind, (first, second));
                if recovered.is_some() {
                    break;
                }
            }
        }
    };
    std::thread::scope(|scope| {
        for kind in [
            Kind::Here,
            Kind::There,
            Kind::BlockedHere,
            Kind::BlockedThere,
            Kind::Copy,
            Kind::Trade,
            Kind::Playlist,
            Kind::Undo,
            Kind::UndoCopy,
        ] {
            scope.spawn(move || crash_twice(kind));
        }
    });
}

#[test]
fn the_notes_never_say_more_than_is_on_the_drives() {
    for kind in [
        Kind::Here,
        Kind::There,
        Kind::BlockedHere,
        Kind::BlockedThere,
        Kind::Copy,
        Kind::Trade,
        Kind::Undo,
    ] {
        let scene = Scene::new(kind);
        PASSED.take();
        scene.run();
        let (mut synced, mut notes) = (true, 0);
        for point in PASSED.take() {
            match point {
                "rename" | "delete" => synced = false,
                "sync" => synced = true,
                "note" => {
                    assert!(synced, "{kind:?}");
                    notes += 1;
                }
                _ => {}
            }
        }
        assert!(notes > 3);
    }
}

#[test]
fn notes_that_were_cut_off_are_of_what_did_not_happen() {
    let place = Place::new();
    let mut prepared = Prepared::default();
    prepared
        .add(&place.work(&place.there("New")), false)
        .unwrap();
    let renames = place.renames();
    let journal = Journal::create(&renames.pending, prepared.record).unwrap();
    let text = fs::read(&journal.path).unwrap();
    for length in 0..text.len() {
        fs::write(&renames.pending, &text[..length]).unwrap();
        assert_eq!(Record::load(&renames.pending).unwrap().stage, Stage::Noted);
        assert!(matches!(renames.recover(), Ok(Recovered::PutBack(_))));
        assert!(!renames.pending.exists());
    }
    // Notes by a later version are left alone.
    fs::write(&renames.pending, "renames\t4\nready\n").unwrap();
    assert!(matches!(renames.recover(), Err(Failure::Stuck(_))));
    assert!(renames.pending.exists());
    renames.abandon().unwrap();
    assert!(matches!(renames.recover(), Ok(Recovered::Nothing)));
}

#[test]
fn any_name_and_value_can_be_noted() {
    let folder = tempfile::tempdir().unwrap();
    let path = |name: &[u8]| PathBuf::from("/music").join(testing::name(name));
    let kept = KeptValue {
        values: vec!["2019-05-03\t%09".to_owned(), String::new()],
        in_file: vec!["2019\n".to_owned()],
    };
    let cleared = KeptValue::default();
    let record = Record {
        stage: Stage::Copying,
        act: Act::Copy,
        mounts: [None, Some(u64::MAX)]
            .map(|number| Mount {
                folder: "/".into(),
                number,
            })
            .into(),
        files: vec![Moved {
            from: path(b"a\tb\n%\xff.flac"),
            to: path("Žluťoučký kůň 100%.flac".as_bytes()),
            base: "/music".into(),
            song: true,
            was: Mark { size: 7, time: -1 },
            sheet: Some(b"FILE \"a\"\r\n\x00\xe9".to_vec()),
            kept: vec![
                ("release-date".into(), kept.clone()),
                ("title".into(), cleared.clone()),
            ],
            ..Moved::default()
        }],
        ..Record::default()
    };
    let notes = folder.path().join("notes");
    let journal = Journal::create(&notes, record.clone()).unwrap();
    drop(journal);
    // Keep the journal format of alpha.34 if there are no song values.
    assert!(fs::read(&notes).unwrap().starts_with(b"renames\t1\n"));
    let read = Record::load(&notes).unwrap();
    assert_eq!(read, record);
    let fields = [(Field::ReleaseDate, kept), (Field::Title, cleared)];
    assert_eq!(read.files[0].kept(), fields.into_iter().collect());

    // Discs get another first line, as an older build would not keep them whole.
    let discs = [
        (b"a\tb\n%\xff".as_slice(), "new"),
        (b"live", "Žluťoučký kůň"),
    ];
    let discs = discs.map(|(from, to)| journal::Disc {
        from: path(from),
        to: path(to.as_bytes()),
    });
    let record = Record {
        discs: discs.into(),
        ..record
    };
    let notes = folder.path().join("with discs");
    drop(Journal::create(&notes, record.clone()).unwrap());
    assert!(fs::read(&notes).unwrap().starts_with(b"renames\t3\n"));
    assert_eq!(Record::load(&notes).unwrap(), record);
}

#[test]
fn a_copy_keeps_its_song_values_and_a_change_to_one_song_prevents_undo() {
    let place = Place::new();
    let first = KeptSong {
        part: Part {
            start: Duration::from_nanos(13_333_333),
            end: Some(Duration::from_secs(60)),
        },
        title: "L'été\n\t%00".into(),
        kept: [(Field::Genre, KeptValue::default())].into_iter().collect(),
    };
    let last = KeptSong {
        part: Part {
            start: Duration::from_secs(62),
            end: None,
        },
        title: String::new(),
        kept: [(
            Field::Artist,
            KeptValue {
                values: vec!["B".into(), "A".into()],
                in_file: vec!["B\t% A".into()],
            },
        )]
        .into_iter()
        .collect(),
    };
    let mut original = Kept::from_iter([(Field::Composer, KeptValue::default())]);
    original.set_songs(vec![first.clone(), last]);
    let mut changed = original.clone();
    changed.set_songs(vec![first]);
    control(|control| {
        let renames = place.renames();
        let mut work = Work {
            copies: true,
            ..place.work(&place.here("New"))
        };
        for file in &mut work.files {
            file.kept = original.clone();
        }
        let done = renames.run(&work, control).unwrap();
        assert!(
            fs::read(&renames.pending)
                .unwrap()
                .starts_with(b"renames\t2\n")
        );
        let record = Record::load(&renames.pending).unwrap();
        assert_eq!(record.files[0].kept(), original);
        assert_eq!(done.renames().files[0].kept, original);
        renames.close(done).unwrap();

        let (undo, notes) = renames
            .undo(|copy| {
                let kept = if copy.ends_with("1.flac") {
                    &changed
                } else {
                    &original
                };
                Ok(Some(kept.clone()))
            })
            .unwrap();
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("1.flac has changed"));
        renames.close(renames.run(&undo, control).unwrap()).unwrap();
        assert!(place.here("New/1.flac").exists());
        assert!(!place.here("New/2.flac").exists());
    });
}

#[test]
fn undo_keeps_a_copied_recording_and_sheet_together_if_either_changed() {
    for rated in [true, false] {
        let place = Place::new();
        let renames = place.renames();
        let original = place.here("Old/1.cue");
        fs::write(&original, "FILE \"1.flac\" WAVE\n").unwrap();
        let audio = place.here("New/Live.flac");
        let sheet = place.here("New/Live.CUE");
        let other = place.here("New/Live.jpg");
        let mut files = vec![
            Place::file(place.here("Old/1.flac"), audio.clone()),
            Place::file(original, sheet.clone()),
            Place::file(place.here("Old/Scans/back.jpg"), other.clone()),
        ];
        if rated {
            files.reverse();
        }
        let work = Work {
            copies: true,
            files,
            ..Work::default()
        };
        control(|control| {
            renames.close(renames.run(&work, control).unwrap()).unwrap();
            if !rated {
                fs::write(&sheet, "FILE \"Live.flac\" WAVE\nTITLE \"Live\"\n").unwrap();
            }
            let (undo, notes) = renames
                .undo(|path| {
                    if !rated || path != audio {
                        return Ok(None);
                    }
                    let mut kept = Kept::default();
                    let rating = KeptValue {
                        values: vec!["4".into()],
                        in_file: Vec::new(),
                    };
                    kept.set_songs(vec![KeptSong {
                        part: Part {
                            start: Duration::ZERO,
                            end: Some(Duration::from_secs(60)),
                        },
                        title: "Opening".into(),
                        kept: [(Field::Rating, rating)].into_iter().collect(),
                    }]);
                    Ok(Some(kept))
                })
                .unwrap();
            renames.close(renames.run(&undo, control).unwrap()).unwrap();
            assert!(audio.exists() && sheet.exists(), "{notes:?}");
            assert!(!other.exists());
            assert!(
                notes
                    .iter()
                    .any(|note| note.contains("Live.flac") && note.contains("Live.CUE"))
            );
        });
    }
}

#[test]
fn copies_leave_the_files_and_are_deleted_to_undo_them() {
    let place = Place::new();
    control(|control| {
        let renames = place.renames();
        let work = Work {
            copies: true,
            ..place.work(&place.here("New"))
        };
        renames.close(renames.run(&work, control).unwrap()).unwrap();
        let both = files(&[FILES, RENAMED].concat());
        assert_eq!(tree(place.here.path()), both);
        assert!(renames.last().unwrap().copies);

        // A copy that has other tags by now is not only a copy any more. Tags can have room for
        // others, and some programs give a file back the time that it had.
        std::thread::sleep(Duration::from_millis(30));
        fs::write(place.here("New/1.flac"), "changed").unwrap();
        fs::write(place.here("New/3.FLAC"), "third").unwrap();
        set_time(&place.here("New/3.FLAC"));
        fs::remove_file(place.here("New/2.flac")).unwrap();
        let (work, notes) = renames.undo(not_listed).unwrap();
        assert_eq!(notes.len(), 3);
        let done = renames.run(&work, control).unwrap();
        let deleted: HashSet<_> = done.renames().deleted.into_iter().collect();
        assert_eq!(deleted.len(), 2);
        assert!(deleted.contains(&place.here("New/Album.cue")));
        renames.close(done).unwrap();
        let changed = [("New/1.flac", "changed"), ("New/3.FLAC", "third")];
        let rest = [&FILES[..], &changed].concat();
        assert_eq!(tree(place.here.path()), files(&rest));
        assert!(renames.last().is_none());
    });
}

/// A disc says that its files cannot be changed, which is no wish of the user. Who may read them is.
#[cfg(unix)]
#[test]
fn copies_from_a_disc_can_be_changed() {
    use std::os::unix::fs::PermissionsExt;

    let place = Place::new();
    let (own, on_cd) = (
        place.here("Old/1.flac"),
        place.here("gvfs/cdda:host=sr0/Track 1.wav"),
    );
    fs::create_dir_all(parent(&on_cd)).unwrap();
    fs::write(&on_cd, "song").unwrap();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let copies = [own, on_cd].map(|from| {
        fs::set_permissions(&from, fs::Permissions::from_mode(0o440)).unwrap();
        let to = place.here("New").join(from.file_name().unwrap());
        Place::file(from, to)
    });
    let paths = copies.each_ref().map(|file| file.to.clone());
    let work = Work {
        copies: true,
        files: copies.into(),
        ..Work::default()
    };
    control(|control| {
        let renames = place.renames();
        renames.close(renames.run(&work, control).unwrap()).unwrap();
    });
    assert_eq!(mode(&paths[0]), 0o440);
    assert_eq!(mode(&paths[1]), 0o640);
    assert_eq!(fs::read(&paths[1]).unwrap(), b"song");
}

/// As above, with a real disc for Windows, which says that all files on it are read-only.
#[cfg(windows)]
#[test]
#[ignore = "it mounts an image"]
fn copies_from_a_mounted_disc_can_be_changed() {
    use std::{process::Command, time::Instant};

    let image = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/discs/dvd.iso");
    let powershell = |command: &str| {
        let mut shell = Command::new("powershell");
        let output = shell
            .args(["-NoProfile", "-Command", command])
            .env("IMAGE", &image);
        let output = output.output().unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    // The disc can be there before it has a letter.
    let drive = powershell(
        "$null = Mount-DiskImage $env:IMAGE -StorageType ISO
        foreach ($try in 1..100) {
            $letter = (Get-DiskImage $env:IMAGE | Get-Volume).DriveLetter
            if ($letter) { break }
            Start-Sleep -Milliseconds 100
        }
        $letter",
    );
    assert_eq!(drive.len(), 1, "no drive letter: {drive:?}");
    let place = Place::new();
    let from = PathBuf::from(format!("{drive}:/VIDEO_TS/VIDEO_TS.IFO"));
    // Windows can need a moment to read a new disc.
    let start = Instant::now();
    while !from.exists() && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let to = place.here("New/1.ifo");
    let on_disc = fs::metadata(&from).unwrap().permissions().readonly();
    let work = Work {
        copies: true,
        files: vec![Place::file(from, to.clone())],
        ..Work::default()
    };
    control(|control| {
        let renames = place.renames();
        renames.close(renames.run(&work, control).unwrap()).unwrap();
    });
    powershell("Dismount-DiskImage $env:IMAGE");
    assert!(on_disc && !fs::metadata(&to).unwrap().permissions().readonly());
}

#[test]
fn a_copy_stays_if_only_the_library_has_changes_to_it() {
    let place = Place::new();
    control(|control| {
        let renames = place.renames();
        let title = |text: &str| {
            let title = KeptValue {
                values: vec![text.into()],
                in_file: Vec::new(),
            };
            Kept::from_iter([(Field::Title, title)])
        };
        let mut work = Work {
            copies: true,
            ..place.work(&place.here("New"))
        };
        for file in &mut work.files {
            file.kept = title("Same");
        }
        renames.close(renames.run(&work, control).unwrap()).unwrap();

        let failed = renames.undo(|_| Err("The library is gone".into()));
        assert_eq!(failed.unwrap_err(), ["The library is gone"]);
        // Values that were removed are a change too.
        let kept = |copy: &Path| {
            Ok(match copy.file_name().unwrap().to_str().unwrap() {
                "1.flac" => Some(title("Other")),
                "2.flac" => Some(Kept::default()),
                "3.FLAC" => Some(title("Same")),
                _ => None,
            })
        };
        let (work, notes) = renames.undo(kept).unwrap();
        let [first, second] = &notes[..] else {
            panic!("{notes:?}");
        };
        assert!(first.contains("2.flac has changed"), "{first}");
        assert!(second.contains("1.flac has changed"), "{second}");
        renames.close(renames.run(&work, control).unwrap()).unwrap();
        assert!(place.here("New/1.flac").exists());
        assert!(place.here("New/2.flac").exists());
        assert!(!place.here("New/3.FLAC").exists());
    });
}

#[test]
fn a_copy_stays_once_it_is_the_only_one() {
    let place = Place::new();
    control(|control| {
        let renames = place.renames();
        let work = Work {
            copies: true,
            ..place.work(&place.here("New"))
        };
        renames.close(renames.run(&work, control).unwrap()).unwrap();
        fs::remove_file(place.here("Old/1.flac")).unwrap();
        // This is another song now.
        fs::write(place.here("Old/3.flac"), "other").unwrap();
        let (work, notes) = renames.undo(not_listed).unwrap();
        let [first, third] = &notes[..] else {
            panic!("{notes:?}");
        };
        let [first, third] = [first, third].map(slashes);
        assert!(first.contains("New/2.flac stays"), "{first}");
        assert!(third.contains("New/3.FLAC stays"), "{third}");
        renames.close(renames.run(&work, control).unwrap()).unwrap();
        let left = [&FILES[1..2], &FILES[3..], &RENAMED[..1], &RENAMED[2..3]].concat();
        let left = [&left[..], &[("Old/3.flac", "other")]].concat();
        assert_eq!(tree(place.here.path()), files(&left));
    });
}

#[test]
fn a_copy_stays_if_its_original_is_gone_after_a_crash() {
    let scene = Scene::new(Kind::UndoCopy);
    let place = &scene.place;
    let renames = place.renames();
    let mut journal = almost(&renames, &scene.work);
    journal.commit().unwrap();
    drop(journal);
    fs::remove_file(place.here("Old/1.flac")).unwrap();
    fs::write(place.here("Old/2.flac"), "changed").unwrap();
    let Recovered::Finished(done) = renames.recover().unwrap() else {
        panic!("It was committed");
    };
    let deleted = done.renames().deleted;
    assert_eq!(deleted.len(), 3);
    assert!(!deleted.contains(&place.here("New/1.flac")));
    renames.close(*done).unwrap();
    let left = [&[("Old/2.flac", "changed")], &FILES[2..], &RENAMED[..2]].concat();
    assert_eq!(tree(place.here.path()), files(&left));
}

#[test]
fn a_file_in_the_way_or_a_change_puts_everything_back() {
    for elsewhere in [false, true] {
        let place = Place::new();
        let target = if elsewhere { &place.there } else { &place.here };
        let work = place.work(&target.path().join("New"));
        // Someone has put a file there since the names were checked.
        fs::create_dir(target.path().join("New")).unwrap();
        fs::write(target.path().join("New/3.FLAC"), "other").unwrap();
        let before = (tree(place.here.path()), tree(place.there.path()));
        control(|control| {
            let renames = place.renames();
            let failure = renames.run(&work, control).unwrap_err();
            let Failure::Failed { path, reason } = failure else {
                panic!("{failure:?}");
            };
            assert_eq!(path, target.path().join("New/3.FLAC"));
            assert_eq!(reason, "there is something with this name by now");
            assert_eq!((tree(place.here.path()), tree(place.there.path())), before);
            assert!(matches!(renames.recover(), Ok(Recovered::Nothing)));

            // Without the original there is nothing to rename.
            fs::remove_file(target.path().join("New/3.FLAC")).unwrap();
            fs::remove_file(place.here("Old/3.flac")).unwrap();
            assert!(matches!(
                renames.run(&work, control),
                Err(Failure::Failed { .. })
            ));
            assert!(place.here("Old/1.flac").exists());
        });
    }
}

#[test]
fn a_rename_can_be_stopped() {
    let place = Place::new();
    let stop = AtomicBool::new(false);
    let seen = Cell::new(0);
    let progress = |progress: Progress| {
        seen.set(progress.done);
        assert!(progress.done <= progress.total);
        stop.store(progress.done > progress.total / 2, Ordering::Relaxed);
    };
    let control = Control {
        stop: &stop,
        progress: &progress,
    };
    let result = place
        .renames()
        .run(&place.work(&place.there("New")), &control);
    assert_eq!(result.unwrap_err(), Failure::Stopped);
    assert!(seen.get() > 0);
    // Nothing is written if they stay on their drive.
    stop.store(true, Ordering::Relaxed);
    let result = place
        .renames()
        .run(&place.work(&place.here("New")), &control);
    assert_eq!(result.unwrap_err(), Failure::Stopped);
    // There, it can still be stopped until the last file has its name.
    let stop = Rc::new(AtomicBool::new(false));
    let control = Control {
        stop: &stop,
        progress: &|_| {},
    };
    let is_rename = |point: &&&str| **point == "rename";
    for points in 0.. {
        let now = Rc::clone(&stop);
        stop.store(false, Ordering::Relaxed);
        NEXT.set(Some((
            points,
            Box::new(move || now.store(true, Ordering::Relaxed)),
        )));
        PASSED.take();
        let work = place.work(&place.here("New"));
        let result = place.renames().run(&work, &control);
        if result.is_ok() {
            let passed = PASSED.take();
            let renames = passed.iter().filter(is_rename).count();
            assert!(renames >= RENAMED.len());
            assert_eq!(passed[..points].iter().filter(is_rename).count(), renames);
            break;
        }
        assert_eq!(result.unwrap_err(), Failure::Stopped, "{points}");
        assert_eq!(tree(place.here.path()), files(&FILES));
    }
}

#[test]
fn nothing_is_deleted_if_an_original_or_its_copy_changes_meanwhile() {
    const CHANGED: &str = "it has changed in the meantime";
    let old = |place: &Place| place.here("Old/1.flac");
    let copy = |place: &Place| {
        let mut files = fs::read_dir(place.there("New")).unwrap().flatten();
        // There is a folder too.
        let written = |path: &PathBuf| fs::read(path).is_ok_and(|text| text == b"one");
        files.find_map(|file| Some(file.path()).filter(written))
    };
    // There is progress once a file is written, and again once it is compared. Some programs keep
    // the time of a file that they change, and tags can have room for others of the same size.
    for (when, original, text, why) in [
        (1, true, "changed", CHANGED),
        (1, true, "new", CHANGED),
        (3, true, "changed", CHANGED),
        (3, true, "new", CHANGED),
        (
            1,
            false,
            "one",
            "its copy on the other drive differs from it",
        ),
        (3, false, "one", CHANGED),
    ] {
        let place = Place::new();
        let count = Cell::new(0);
        let failure = place.renames().run(
            &place.work(&place.there("New")),
            &Control {
                stop: &AtomicBool::new(false),
                progress: &|_| {
                    count.set(count.get() + 1);
                    if count.get() == when && original {
                        fs::write(old(&place), text).unwrap();
                        set_time(&old(&place));
                    } else if count.get() == when {
                        fs::write(copy(&place).unwrap(), "changed").unwrap();
                    }
                },
            },
        );
        let Err(Failure::Failed { path, reason }) = failure else {
            panic!("{failure:?}");
        };
        assert_eq!(reason, why);
        let left = [&[("Old/1.flac", text)], &FILES[1..]].concat();
        assert_eq!(tree(place.here.path()), files(&left));
        if (when, original) == (3, false) {
            // What someone else has written is left alone.
            assert_eq!(path, place.there("New/2.flac"));
            let left = files(&[("New/2.flac", "changed")]);
            assert_eq!(tree(place.there.path()), left);
        } else {
            assert_eq!(path, old(&place));
            assert_eq!(tree(place.there.path()), Tree::new());
        }
        assert!(matches!(place.renames().recover(), Ok(Recovered::Nothing)));
    }
}

#[test]
fn a_sheet_that_has_changed_since_is_not_written() {
    let place = Place::new();
    let work = place.work(&place.here("New"));
    fs::write(place.here("Old/album.cue"), "REM 1.flac 2.flac").unwrap();
    control(|control| {
        let failure = place.renames().run(&work, control).unwrap_err();
        let expected = Failure::Failed {
            path: place.here("Old/album.cue"),
            reason: "it has changed in the meantime".to_owned(),
        };
        assert_eq!(failure, expected);
    });
    assert!(place.here("Old/1.flac").exists() && !place.here("New").exists());
}

/// An automount needs an open even to appear in the list of mounts. An ordinary folder
/// that opens but is still not mounted must keep the notes for later.
#[cfg(target_os = "linux")]
#[test]
fn recovery_and_undo_try_to_mount_the_drive() {
    use rustix::fs::inotify;
    use std::mem::MaybeUninit;

    let place = Place::new();
    let renames = place.renames();
    let folder = place.here.path();
    let notify = inotify::init(inotify::CreateFlags::NONBLOCK).unwrap();
    inotify::add_watch(&notify, folder, inotify::WatchFlags::OPEN).unwrap();
    let mut buffer = [MaybeUninit::uninit(); 512];
    let mut events = inotify::Reader::new(notify, &mut buffer);
    let record = Record {
        mounts: vec![Mount {
            folder: folder.into(),
            number: None,
        }],
        ..Record::default()
    };
    drop(Journal::create(&renames.pending, record).unwrap());
    assert!(matches!(renames.recover(), Err(Failure::Stuck(_))));
    assert!(events.next().is_ok(), "recovery opens the folder");
    fs::rename(&renames.pending, &renames.last).unwrap();
    let errors = renames.undo(not_listed).unwrap_err();
    assert!(errors[0].ends_with("is not connected."));
    assert!(events.next().is_ok(), "undo opens the folder");
}

#[test]
fn an_interrupted_rename_waits_for_its_drive() {
    let place = Place::new();
    let renames = place.renames();
    let record = Record {
        mounts: vec![Mount {
            folder: "/nowhere".into(),
            number: None,
        }],
        ..Record::default()
    };
    drop(Journal::create(&renames.pending, record).unwrap());
    let Err(Failure::Stuck(reason)) = renames.recover() else {
        panic!("There is no such drive");
    };
    assert_eq!(reason, "the drive at /nowhere is not connected");
    control(|control| {
        let work = place.work(&place.here("New"));
        let failure = renames.run(&work, control);
        assert!(matches!(failure, Err(Failure::Stuck(_))));
        renames.abandon().unwrap();
        assert!(matches!(renames.recover(), Ok(Recovered::Nothing)));
        renames.run(&work, control).unwrap();
    });
}

#[test]
fn files_get_their_names_back_once_a_drive_that_went_away_is_back() {
    let place = Place::new();
    let renames = place.renames();
    let mut journal = almost(&renames, &place.work(&place.here("New")));
    let away = place.notes.path().join("away");
    fs::rename(place.here.path(), &away).unwrap();
    journal.record.mounts[0].folder = "/nowhere".into();
    let reason = renames.put_back(&mut journal).unwrap_err();
    assert_eq!(reason, "/nowhere: the drive is not connected");
    drop(journal);
    fs::rename(&away, place.here.path()).unwrap();
    let recovered = renames.recover().unwrap();
    assert!(matches!(recovered, Recovered::PutBack(lost) if lost.is_empty()));
    assert_eq!(tree(place.here.path()), files(&FILES));
}

#[test]
fn copies_are_deleted_again_without_the_drive_of_the_originals() {
    let place = Place::new();
    let renames = place.renames();
    let work = Work {
        copies: true,
        ..place.work(&place.there("New"))
    };
    let mut journal = almost(&renames, &work);
    let mounts = Mounts::now();
    let [here, there] = [&place.here, &place.there].map(|at| Mount::of(&mounts, at.path()));
    let record = &mut journal.record;
    // Not every computer has two drives.
    let unchanged = [here].into_iter().filter(|here| *here != there);
    assert_eq!(record.unchanged, unchanged.collect());
    let gone = Mount {
        folder: "/nowhere".into(),
        number: None,
    };
    record.unchanged.insert(gone.clone());
    record.mounts.push(gone);
    assert_eq!(renames.put_back(&mut journal), Ok(Vec::new()));
    assert_eq!(tree(place.here.path()), files(&FILES));
    assert_eq!(tree(place.there.path()), files(&[]));
}

/// Do everything up to the point where the rename is committed.
fn almost(renames: &Renames, work: &Work) -> Journal {
    let mut prepared = Prepared::default();
    prepared.add(work, false).unwrap();
    let record = std::mem::take(&mut prepared.record);
    let mut journal = Journal::create(&renames.pending, record).unwrap();
    control(|control| {
        let written = prepared.write(&journal, control).unwrap();
        prepared.note(&mut journal, &written).unwrap();
    });
    for rename in &journal.record.renames {
        rename.make().unwrap();
    }
    journal.placing().unwrap();
    journal
}

#[test]
fn a_crash_before_commit_restores_the_capitals_of_a_folder() {
    let dir = tempfile::tempdir().unwrap();
    let notes = tempfile::tempdir().unwrap();
    let renames = Renames::new(notes.path());
    let old = dir.path().join("album");
    fs::create_dir(&old).unwrap();
    let song = old.join("song.flac");
    fs::write(&song, "one").unwrap();
    set_time(&song);
    let work = Work {
        files: vec![Place::file(song, dir.path().join("Album/song.flac"))],
        ..Work::default()
    };
    drop(almost(&renames, &work));
    assert!(tree(dir.path()).contains_key("Album/song.flac"));
    // On a share this lookup can remain in the cache while recovery undoes the two moves.
    let _ = old.symlink_metadata();
    let Recovered::PutBack(lost) = renames.recover().unwrap() else {
        panic!("The rename was not committed");
    };
    assert_eq!(lost, [""; 0].map(PathBuf::from));
    assert_eq!(tree(dir.path()), files(&[("album/song.flac", "one")]));
}

#[test]
fn an_original_that_changes_at_the_end_goes_back() {
    let place = Place::new();
    let renames = place.renames();
    let mut journal = almost(&renames, &place.work(&place.there("New")));
    check_copies(&journal.record).unwrap();
    let old = place.here("Old/1.flac");
    let mut moved = journal.record.renames.iter();
    let parked = moved.find(|rename| rename.from == old).unwrap();
    fs::write(&parked.to, "changed").unwrap();
    let trouble = check_copies(&journal.record).unwrap_err();
    let expected = Trouble::changed(&old);
    assert_eq!(format!("{trouble:?}"), format!("{expected:?}"));
    // As if it had changed right after that was checked.
    journal.commit().unwrap();
    drop(journal);
    let Recovered::Finished(done) = renames.recover().unwrap() else {
        panic!("It was committed");
    };
    assert_eq!(done.left, None);
    assert_eq!(tree(place.there.path()), files(&RENAMED));
    assert_eq!(tree(place.here.path()), files(&[("Old/1.flac", "changed")]));
}

#[test]
fn an_original_stays_if_its_new_file_is_gone_or_another_one() {
    let place = Place::new();
    let renames = place.renames();
    let mut journal = almost(&renames, &place.work(&place.there("New")));
    journal.commit().unwrap();
    drop(journal);
    fs::remove_file(place.there("New/2.flac")).unwrap();
    fs::write(place.there("New/1.flac"), "changed").unwrap();
    let Recovered::Finished(done) = renames.recover().unwrap() else {
        panic!("It was committed");
    };
    assert_eq!(done.left, None);
    let there = [&[("New/1.flac", "changed")], &RENAMED[2..]].concat();
    assert_eq!(tree(place.there.path()), files(&there));
    assert_eq!(tree(place.here.path()), files(&FILES[..2]));
}

#[test]
fn notes_go_on_after_a_line_that_was_cut_off() {
    let place = Place::new();
    let renames = place.renames();
    let mut journal = almost(&renames, &place.work(&place.here("New")));
    journal.commit().unwrap();
    drop(journal);
    let mut notes = fs::read(&renames.pending).unwrap();
    notes.extend(b"remo");
    fs::write(&renames.pending, notes).unwrap();
    let Recovered::Finished(done) = renames.recover().unwrap() else {
        panic!("It was committed");
    };
    renames.close(*done).unwrap();
    assert_eq!(renames.last().unwrap().songs, 3);
}

#[test]
fn notes_do_not_count_until_they_are_complete() {
    for points in 0.. {
        let scene = Scene::new(Kind::Trade);
        let renames = scene.place.renames();
        drop(almost(&renames, &scene.work));
        // The app crashes while it notes that all files have their names, and again after that.
        let mut notes = fs::read(&renames.pending).unwrap();
        notes.extend(b"result\t0\t3\t1440000000000000000\t0\n");
        fs::write(&renames.pending, notes).unwrap();
        let ended = crash_after(points, || scene.recover()).is_some();
        scene.recover();
        assert_eq!(tree(scene.place.here.path()), scene.before[0], "{points}");
        if ended {
            break;
        }
    }
}

#[test]
fn only_the_same_file_is_put_back_after_a_crash() {
    let place = Place::new();
    let renames = place.renames();
    drop(almost(&renames, &place.work(&place.here("New"))));
    // Someone else has another file with this name by now.
    fs::write(place.here("New/3.FLAC"), "another one").unwrap();
    let Recovered::PutBack(lost) = renames.recover().unwrap() else {
        panic!("Nothing was committed");
    };
    assert_eq!(lost, [place.here("Old/3.flac")]);
    let left = [&FILES[..2], &FILES[3..], &[("New/3.FLAC", "another one")]].concat();
    assert_eq!(tree(place.here.path()), files(&left));
}

#[test]
fn only_a_name_of_ours_is_taken_for_one() {
    assert!(is_own_name(Path::new(&own_name(u64::MAX, 12))));
    assert!(is_own_name(Path::new("x/.rename-0123456789abcdef-1")));
    for name in [
        "~rename-B.flac",
        "~rename-0123456789abcdef-1.flac",
        "~rename-0123456789abcdef-",
        "~rename-012-1",
        "rename-0123456789abcdef-1",
    ] {
        assert!(!is_own_name(Path::new(name)), "{name}");
    }
}

#[test]
fn no_file_stays_under_a_name_of_ours() {
    let place = Place::new();
    let old = place.here("Old/1.flac");
    // The app has crashed after it moved a file out of the way, and another program saves it then.
    let first = place.here("Old").join(own_name(7, 1));
    // Earlier versions used such names.
    let second = place.here("Old/.rename-0000000000000007-2");
    let step = Rename {
        from: old.clone(),
        to: first.clone(),
        mark: Some(Mark::of(&old).unwrap()),
    };
    step.make().unwrap();
    fs::write(&first, "changed again").unwrap();
    assert!(step.put_back().unwrap());
    assert_eq!(fs::read_to_string(&old).unwrap(), "changed again");
    for (to, name) in [(first, "Old/1 (2).flac"), (second, "Old/1 (3).flac")] {
        let step = Rename { to, ..step.clone() };
        step.make().unwrap();
        fs::write(&old, "saved").unwrap();
        assert!(step.put_back().unwrap());
        assert!(place.here(name).exists());
    }
    let left = [
        ("Old/1.flac", "saved"),
        ("Old/1 (2).flac", "changed again"),
        ("Old/1 (3).flac", "saved"),
    ];
    let left = [&left[..], &FILES[1..]].concat();
    assert_eq!(tree(place.here.path()), files(&left));
}

#[test]
fn too_little_space_is_noticed_before_anything_is_written() {
    let place = Place::new();
    let fill = |size| Fill {
        source: Source::Contents(place.here("Old/1.flac")),
        temp: place.there("New/1.flac"),
        size,
        mark: Mark::default(),
    };
    check_space(&[fill(1000), fill(1000)]).unwrap();
    let result = check_space(&[fill(1 << 60), fill(1 << 60)]);
    let Err(Trouble::Space {
        needed,
        left,
        place: at,
    }) = result
    else {
        panic!("{result:?}");
    };
    assert!(needed == 1 << 61 && left < needed);
    assert_eq!(at, place.there.path());
}

#[test]
fn undo_says_what_is_in_its_way() {
    let place = Place::new();
    control(|control| {
        let renames = place.renames();
        assert!(renames.undo(not_listed).is_err());
        let work = place.work(&place.here("New"));
        renames.close(renames.run(&work, control).unwrap()).unwrap();
        // A sheet that was changed since keeps that, but names the old files again.
        let sheet = "FILE \"2.flac\" WAVE\nFILE \"1.flac\" WAVE\nREM 1\n";
        fs::write(place.here("New/Album.cue"), sheet).unwrap();
        fs::create_dir(place.here("Old")).unwrap();
        fs::write(place.here("Old/1.flac"), "another").unwrap();
        assert_eq!(renames.undo(not_listed).unwrap_err().len(), 1);
        fs::remove_file(place.here("Old/1.flac")).unwrap();
        fs::remove_file(place.here("New/3.FLAC")).unwrap();
        let (work, notes) = renames.undo(not_listed).unwrap();
        assert_eq!(notes.len(), 1);
        renames.close(renames.run(&work, control).unwrap()).unwrap();
        let sheet = "FILE \"1.flac\" WAVE\nFILE \"2.flac\" WAVE\nREM 1\n";
        let left = [FILES[0], FILES[1], ("Old/album.cue", sheet), FILES[4]];
        assert_eq!(tree(place.here.path()), files(&left));
    });
}

#[test]
fn links_stay_links_but_copies_do_not() {
    let place = Place::new();
    let link = place.here("Old/link.flac");
    testing::symlink(place.here("Old/1.flac"), &link).unwrap();
    control(|control| {
        let renames = place.renames();
        for (copies, name) in [(true, "copy.flac"), (false, "moved.flac")] {
            let to = place.there(name);
            let work = Work {
                copies,
                files: vec![Place::file(link.clone(), to.clone())],
                ..Work::default()
            };
            renames.close(renames.run(&work, control).unwrap()).unwrap();
            let kind = fs::symlink_metadata(&to).unwrap();
            assert_eq!(kind.is_symlink(), !copies);
            assert_eq!(fs::read_to_string(&to).unwrap(), "one");
            assert_eq!(link.is_symlink(), copies);
        }
    });
}

/// Windows does not rename a file while a program has it open without allowing that. The message
/// names it where it is.
#[cfg(windows)]
#[test]
fn a_file_that_is_in_use_is_named_by_its_old_path() {
    use std::os::windows::fs::OpenOptionsExt;

    let place = Place::new();
    control(|control| {
        let used = place.here("Old/3.flac");
        // Others can only read it.
        let mut program = fs::OpenOptions::new();
        let program = program.read(true).share_mode(1).open(&used).unwrap();
        let work = Work {
            files: vec![Place::file(used.clone(), place.here("New/3.flac"))],
            ..place.work(&place.here("New"))
        };
        let failure = place.renames().run(&work, control).unwrap_err();
        assert!(
            matches!(&failure, Failure::Failed { path, .. } if *path == used),
            "{failure:?}"
        );
        assert_eq!(tree(place.here.path()), files(&FILES));
        drop(program);
    });
}

/// Explorer does this to a folder that gets an icon of its own, and Windows deletes none like that.
#[cfg(windows)]
#[test]
fn a_read_only_folder_is_removed_once_it_is_empty() {
    let place = Place::new();
    for folder in ["Old", "Old/Scans"] {
        testing::set_read_only(&place.here(folder)).unwrap();
    }
    control(|control| {
        let renames = place.renames();
        let work = place.work(&place.here("New"));
        renames.close(renames.run(&work, control).unwrap()).unwrap();
        assert_eq!(tree(place.here.path()), files(&RENAMED));
    });
}

/// Windows does not rename a folder while a program has a file in it open.
#[cfg(windows)]
#[test]
fn a_folder_that_is_in_use_keeps_its_capitals() {
    let place = Place::new();
    control(|control| {
        let renames = place.renames();
        // The whole folder only gets other capitals.
        let work = || Work {
            emptied: Vec::new(),
            ..place.work(&place.here("OLD"))
        };
        let files_in = |folder: &str| {
            let paths = RENAMED.map(|(path, text)| (path.replacen("New", folder, 1), text));
            let paths = paths.each_ref().map(|(path, text)| (path.as_str(), *text));
            files(&paths)
        };
        let used = place.here("Old/used.txt");
        fs::write(&used, "").unwrap();
        let program = fs::File::open(&used).unwrap();
        // If something else fails, the folder is no reason not to put everything back.
        let mut blocked = work();
        fs::write(place.here("Old/4.flac"), "four").unwrap();
        blocked.files[2].to = place.here("OLD/4.flac");
        let failure = renames.run(&blocked, control).unwrap_err();
        assert!(matches!(failure, Failure::Failed { .. }), "{failure:?}");
        fs::remove_file(place.here("Old/4.flac")).unwrap();
        let old = files(&[&FILES[..], &[("Old/used.txt", "")]].concat());
        assert_eq!(tree(place.here.path()), old);

        let done = renames.run(&work(), control).unwrap();
        assert_eq!(done.recased, [place.here("OLD")]);
        // The library gets the paths that there are, also to undo it.
        let moved = done.renames().files;
        let names = moved.iter().map(|file| parent(&file.to).file_name());
        assert_eq!(names.collect::<Vec<_>>(), [Some("Old".as_ref()); 3]);
        renames.close(done).unwrap();
        let mut expected = files_in("Old");
        expected.insert("Old/used.txt".to_owned(), Some(String::new()));
        assert_eq!(tree(place.here.path()), expected);
        let (undo, _) = renames.undo(not_listed).unwrap();
        assert!(
            undo.files
                .iter()
                .all(|file| !file.from.starts_with(place.here("OLD")))
        );
        renames.close(renames.run(&undo, control).unwrap()).unwrap();
        assert_eq!(tree(place.here.path()), old);

        drop(program);
        fs::remove_file(used).unwrap();
        let done = renames.run(&work(), control).unwrap();
        assert_eq!(done.recased, [""; 0].map(PathBuf::from));
        renames.close(done).unwrap();
        assert_eq!(tree(place.here.path()), files_in("OLD"));
        let (undo, _) = renames.undo(not_listed).unwrap();
        renames.close(renames.run(&undo, control).unwrap()).unwrap();
        assert_eq!(tree(place.here.path()), files(&FILES));
    });
}

/// Windows can give the letter of a drive to another one.
#[cfg(windows)]
#[test]
fn an_interrupted_rename_waits_for_the_same_drive() {
    let place = Place::new();
    let renames = place.renames();
    let journal = almost(&renames, &place.work(&place.here("New")));
    let mut record = journal.record.clone();
    drop(journal);
    record.mounts[0].number = Some(1);
    renames.abandon().unwrap();
    drop(Journal::create(&renames.pending, record).unwrap());
    let Err(Failure::Stuck(reason)) = renames.recover() else {
        panic!("This is another drive");
    };
    assert!(reason.ends_with("is not connected"), "{reason}");
}
