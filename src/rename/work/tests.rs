use std::{cell::Cell, collections::BTreeMap, sync::atomic::Ordering};

use tempfile::TempDir;

use super::*;
use crate::tags::{Field, KeptValue};

/// What is in a folder: each file with its text, and each folder with nothing.
type Tree = BTreeMap<String, Option<String>>;

fn tree(folder: &Path) -> Tree {
    let mut tree = Tree::new();
    let mut pending = vec![folder.to_owned()];
    while let Some(inner) = pending.pop() {
        for entry in fs::read_dir(inner).unwrap() {
            let path = entry.unwrap().path();
            let name = path.strip_prefix(folder).unwrap().display().to_string();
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
                tree.insert(folder.display().to_string(), None);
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
            there: tempfile::tempdir_in("/dev/shm").unwrap(),
        };
        for (path, text) in FILES {
            let path = place.here(path);
            fs::create_dir_all(parent(&path)).unwrap();
            fs::write(path, text).unwrap();
        }
        place
    }

    fn renames(&self) -> Renames {
        Renames::new(self.notes.path())
    }

    fn here(&self, path: &str) -> PathBuf {
        self.here.path().join(path)
    }

    fn there(&self, path: &str) -> PathBuf {
        self.there.path().join(path)
    }

    fn file(from: PathBuf, to: PathBuf) -> File {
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
        files[3].sheet = Some(b"2.flac 1.flac".to_vec());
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
        fs::File::open(&old).unwrap().set_modified(time).unwrap();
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

            let (work, notes) = renames.undo().unwrap();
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

#[test]
fn a_crash_at_any_time_leaves_the_old_files_or_the_new_ones() {
    for elsewhere in [false, true] {
        for steps in 0.. {
            let place = Place::new();
            let target = if elsewhere { &place.there } else { &place.here };
            let mut prepared = Prepared::default();
            let work = place.work(&target.path().join("New"));
            prepared.add(&work, false).unwrap();
            let record = std::mem::take(&mut prepared.record);
            let renames = place.renames();
            let mut journal = Journal::create(&renames.pending, record).unwrap();
            let mut all = false;
            control(|control| {
                if steps == 0 {
                    return;
                }
                prepared.write(&journal, control).unwrap();
                if steps == 1 {
                    return;
                }
                prepared.note(&mut journal).unwrap();
                for rename in journal.record.renames.iter().take(steps - 2) {
                    rename.make().unwrap();
                }
                all = steps - 2 > journal.record.renames.len();
                if all {
                    journal.commit().unwrap();
                }
            });
            // The notes are read again as they are on the drive.
            let mut noted = Record::load(&renames.pending).unwrap();
            if steps >= 2 {
                assert_eq!(noted, journal.record);
            }
            noted.mounts.clear();
            drop(journal);
            match renames.recover().unwrap() {
                Recovered::PutBack(lost) => {
                    assert!(!all && lost.is_empty());
                    assert_eq!(tree(place.here.path()), files(&FILES), "{steps}");
                    assert!(renames.last().is_none());
                }
                Recovered::Finished(done) => {
                    assert!(all);
                    renames.close(*done).unwrap();
                    assert_eq!(tree(target.path()), files(&RENAMED));
                    assert!(renames.last().is_some());
                }
                Recovered::Nothing => panic!("The notes are lost"),
            }
            if elsewhere {
                let empty = if all { &place.here } else { &place.there };
                assert_eq!(tree(empty.path()), Tree::new());
            }
            assert!(matches!(renames.recover(), Ok(Recovered::Nothing)));
            if all {
                assert!(steps > 6);
                break;
            }
        }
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
    fs::write(&renames.pending, "renames\t2\nready\n").unwrap();
    assert!(matches!(renames.recover(), Err(Failure::Stuck(_))));
    assert!(renames.pending.exists());
    renames.abandon().unwrap();
    assert!(matches!(renames.recover(), Ok(Recovered::Nothing)));
}

#[test]
fn any_name_and_value_can_be_noted() {
    let folder = tempfile::tempdir().unwrap();
    let path = |name: &[u8]| {
        let name = <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(name);
        PathBuf::from("/music").join(name)
    };
    let kept = KeptValue {
        values: vec!["2019-05-03\t%09".to_owned(), String::new()],
        in_file: vec!["2019\n".to_owned()],
    };
    let cleared = KeptValue::default();
    let record = Record {
        stage: Stage::Copying,
        act: Act::Copy,
        mounts: vec!["/".into()],
        files: vec![Moved {
            from: path(b"a\tb\n%\xff.flac"),
            to: path("Žluťoučký kůň 100%.flac".as_bytes()),
            base: "/music".into(),
            song: true,
            sheet: Some(b"FILE \"a\"\r\n\x00\xe9".to_vec()),
            kept: vec![
                ("release-date".into(), kept.clone()),
                ("title".into(), cleared.clone()),
            ],
            mark: Mark::default(),
        }],
        ..Record::default()
    };
    let notes = folder.path().join("notes");
    let journal = Journal::create(&notes, record.clone()).unwrap();
    drop(journal);
    let read = Record::load(&notes).unwrap();
    assert_eq!(read, record);
    let fields = [(Field::ReleaseDate, kept), (Field::Title, cleared)];
    assert_eq!(read.files[0].kept(), fields.into_iter().collect());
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

        // A copy that has other tags by now is not only a copy any more.
        fs::write(place.here("New/1.flac"), "changed").unwrap();
        fs::remove_file(place.here("New/2.flac")).unwrap();
        let (work, notes) = renames.undo().unwrap();
        assert_eq!(notes.len(), 2);
        let done = renames.run(&work, control).unwrap();
        let deleted: HashSet<_> = done.renames().deleted.into_iter().collect();
        assert_eq!(deleted.len(), 3);
        assert!(deleted.contains(&place.here("New/3.FLAC")));
        renames.close(done).unwrap();
        let rest = [&FILES[..], &[("New/1.flac", "changed")]].concat();
        assert_eq!(tree(place.here.path()), files(&rest));
        assert!(renames.last().is_none());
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
        let (work, notes) = renames.undo().unwrap();
        let [note] = &notes[..] else {
            panic!("{notes:?}");
        };
        assert!(note.contains("New/2.flac stays"), "{note}");
        renames.close(renames.run(&work, control).unwrap()).unwrap();
        assert!(place.here("New/2.flac").is_file());
        assert!(!place.here("New/1.flac").exists());
    });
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
fn the_writing_of_files_can_be_stopped() {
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
    assert_eq!(tree(place.here.path()), files(&FILES));
    assert_eq!(tree(place.there.path()), Tree::new());
}

#[test]
fn nothing_is_deleted_if_an_original_or_its_copy_changes_meanwhile() {
    let old = |place: &Place| place.here("Old/1.flac");
    let copy = |place: &Place| {
        let mut files = fs::read_dir(place.there("New")).unwrap().flatten();
        let written = |path: &PathBuf| fs::read(path).unwrap() == b"one";
        files.find_map(|file| Some(file.path()).filter(written))
    };
    // There is progress once a file is written, and again once it is compared.
    let cases: [(usize, bool, &str); 3] = [
        (1, true, "it has changed while it was copied"),
        (3, true, "it has changed in the meantime"),
        (1, false, "its copy on the other drive differs from it"),
    ];
    for (when, original, why) in cases {
        let place = Place::new();
        let count = Cell::new(0);
        let failure = place.renames().run(
            &place.work(&place.there("New")),
            &Control {
                stop: &AtomicBool::new(false),
                progress: &|_| {
                    count.set(count.get() + 1);
                    if count.get() == when {
                        let changed = if original {
                            old(&place)
                        } else {
                            copy(&place).unwrap()
                        };
                        fs::write(changed, "changed").unwrap();
                    }
                },
            },
        );
        let Err(Failure::Failed { path, reason }) = failure else {
            panic!("{failure:?}");
        };
        assert_eq!((path, &*reason), (old(&place), why));
        let text = if original { "changed" } else { "one" };
        let left = [&[("Old/1.flac", text)], &FILES[1..]].concat();
        assert_eq!(tree(place.here.path()), files(&left));
        assert_eq!(tree(place.there.path()), Tree::new());
        assert!(matches!(place.renames().recover(), Ok(Recovered::Nothing)));
    }
}

#[test]
fn an_interrupted_rename_waits_for_its_drive() {
    let place = Place::new();
    let renames = place.renames();
    let record = Record {
        mounts: vec!["/nowhere".into()],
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

/// Do everything up to the point where the rename is committed.
fn almost(renames: &Renames, work: &Work) -> Journal {
    let mut prepared = Prepared::default();
    prepared.add(work, false).unwrap();
    let record = std::mem::take(&mut prepared.record);
    let mut journal = Journal::create(&renames.pending, record).unwrap();
    control(|control| prepared.write(&journal, control).unwrap());
    prepared.note(&mut journal).unwrap();
    for rename in &journal.record.renames {
        rename.make().unwrap();
    }
    journal
}

#[test]
fn an_original_that_changes_at_the_end_goes_back() {
    let place = Place::new();
    let renames = place.renames();
    let mut journal = almost(&renames, &place.work(&place.there("New")));
    journal.commit().unwrap();
    let old = place.here("Old/1.flac");
    let mut moved = journal.record.renames.iter();
    let parked = moved.find(|rename| rename.from == old).unwrap();
    fs::write(&parked.to, "changed").unwrap();
    drop(journal);
    let Recovered::Finished(done) = renames.recover().unwrap() else {
        panic!("It was committed");
    };
    assert_eq!(done.left, None);
    assert_eq!(tree(place.there.path()), files(&RENAMED));
    assert_eq!(tree(place.here.path()), files(&[("Old/1.flac", "changed")]));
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
fn no_file_stays_under_a_hidden_name() {
    let place = Place::new();
    let old = place.here("Old/1.flac");
    // The app has crashed after it moved a file out of the way, and another program saves it then.
    let [first, second] = [1, 2].map(|count| place.here("Old").join(own_name(7, count)));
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
        assert!(renames.undo().is_err());
        let work = place.work(&place.here("New"));
        renames.close(renames.run(&work, control).unwrap()).unwrap();
        // A sheet that was changed since keeps that, but names the old files again.
        let sheet = "FILE \"2.flac\" WAVE\nFILE \"1.flac\" WAVE\nREM 1\n";
        fs::write(place.here("New/Album.cue"), sheet).unwrap();
        fs::create_dir(place.here("Old")).unwrap();
        fs::write(place.here("Old/1.flac"), "another").unwrap();
        assert_eq!(renames.undo().unwrap_err().len(), 1);
        fs::remove_file(place.here("Old/1.flac")).unwrap();
        fs::remove_file(place.here("New/3.FLAC")).unwrap();
        let (work, notes) = renames.undo().unwrap();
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
    std::os::unix::fs::symlink(place.here("Old/1.flac"), &link).unwrap();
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
