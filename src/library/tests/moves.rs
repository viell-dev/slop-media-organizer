//! Files that are moved, renamed or copied between refreshes.

use std::time::{Duration, SystemTime};

use tempfile::TempDir;

use super::*;
use crate::{
    player::Part,
    subtracks::KeptSong,
    tags::{Kept, KeptValue},
    testing::native,
};

/// A library of two folders with files in them, and its database.
struct Moving {
    dir: TempDir,
    store: Store,
    roots: [Root; 2],
}

impl Moving {
    fn new(files: &[&str]) -> Self {
        let dir = tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("library.db")).unwrap();
        let roots = ["A", "B"].map(|name| {
            let path = dir.path().join(name);
            fs::create_dir(&path).unwrap();
            // Without a file, a library folder looks like that of a drive that is not mounted.
            fs::write(path.join("notes.txt"), "").unwrap();
            store.add_root(MY_LIBRARY, &path).unwrap()
        });
        for (age, file) in (1..).zip(files) {
            let path = dir.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fixture("tone.flac", &path);
            let age = Duration::from_millis(1_700_000_000_123 + 10_000 * age);
            set_time(&path, SystemTime::UNIX_EPOCH + age);
        }
        run_refresh(&mut store);
        Self { dir, store, roots }
    }

    fn path(&self, file: &str) -> PathBuf {
        self.dir.path().join(file)
    }

    /// Move a file or folder on its drive.
    fn rename(&self, from: &str, to: &str) {
        let to = self.path(to);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::rename(self.path(from), to).unwrap();
    }

    /// Copy a file with its time, as a file manager does to move it to another drive.
    fn copy(&self, from: &str, to: &str) {
        let (from, to) = (self.path(from), self.path(to));
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(&from, &to).unwrap();
        set_time(&to, fs::metadata(&from).unwrap().modified().unwrap());
    }

    fn remove(&self, file: &str) {
        fs::remove_file(self.path(file)).unwrap();
    }

    /// Every file's identity, with its library folder and path, and whether it was found.
    fn files(&self) -> Vec<(i64, String, bool)> {
        let entries = self.store.entries().unwrap();
        let mut files: Vec<_> = entries
            .iter()
            .map(|entry| {
                let root = self.roots.iter().find(|root| root.id == entry.root);
                let path = root.unwrap().path.join(&entry.path);
                let path = path.strip_prefix(self.dir.path()).unwrap();
                let found = entry.presence == Presence::Found;
                (entry.id.0, slashes(path), found)
            })
            .collect();
        files.sort_unstable();
        files
    }

    /// Refresh, and return how many files were read.
    fn refresh(&mut self, remove_missing: bool) -> usize {
        let what = Refresh {
            remove_missing,
            ..Refresh::default()
        };
        let events = refresh_as(&mut self.store, &what);
        let reads = events.iter().map(|event| match event {
            Event::Read(batch) => batch.len(),
            _ => 0,
        });
        reads.sum()
    }
}

fn set_time(path: &Path, time: SystemTime) {
    let file = fs::File::options().append(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

fn found<const N: usize>(files: [(i64, &str); N]) -> Vec<(i64, String, bool)> {
    files.map(|(id, path)| (id, path.to_owned(), true)).into()
}

#[test]
fn moved_and_renamed_files_keep_their_identity() {
    for remove_missing in [false, true] {
        let files = [
            "A/Song.flac",
            "A/Album/1.flac",
            "A/Album/2.flac",
            "B/4.flac",
        ];
        let mut music = Moving::new(&files);
        let before = music.store.entries().unwrap();
        assert_eq!(
            music.files(),
            found([(1, files[0]), (2, files[1]), (3, files[2]), (4, files[3])])
        );

        // A folder moves to another library folder and a file to this one, one file gets another
        // name, and a new file takes the place of one that moved.
        music.rename("A/Album", "B/New/Album");
        music.rename("B/4.flac", "A/Single.flac");
        music.rename("A/Song.flac", "A/Renamed.flac");
        fixture("tone.flac", &music.path("B/4.flac"));
        assert_eq!(music.refresh(remove_missing), 1, "only the new one");
        let after = [
            (1, "A/Renamed.flac"),
            (2, "B/New/Album/1.flac"),
            (3, "B/New/Album/2.flac"),
            (4, "A/Single.flac"),
            (5, "B/4.flac"),
        ];
        assert_eq!(music.files(), found(after));
        let mut now = music.store.entries().unwrap();
        now.sort_by_key(|entry| entry.id);
        let mut before = before;
        before.sort_by_key(|entry| entry.id);
        for (old, new) in before.iter().zip(&now) {
            assert_eq!((old.stamp, &old.content), (new.stamp, &new.content));
        }
        assert_eq!(music.refresh(remove_missing), 0);
    }
}

/// The listing of a folder tells the versions of its files there.
#[cfg(windows)]
#[test]
fn files_on_a_network_share_keep_their_identity() {
    let dir = tempdir().unwrap();
    let Some(share) = crate::testing::shared(dir.path()) else {
        return;
    };
    let mut store = Store::open(&dir.path().join("library.db")).unwrap();
    let music = share.join("Music");
    let [old, other, new] = ["Song.flac", "Album/1.flac", "Album/2.flac"].map(|f| music.join(f));
    fs::create_dir_all(music.join("Album")).unwrap();
    for file in [&old, &other] {
        fixture("tone.flac", file);
    }
    store.add_root(MY_LIBRARY, &music).unwrap();
    let files = |store: &Store| {
        let entries = store.entries().unwrap().into_iter();
        let mut files: Vec<_> = entries
            .map(|entry| (entry.id, music.join(entry.path), entry.stamp))
            .collect();
        files.sort_unstable_by_key(|(id, ..)| *id);
        files
    };
    let reads = |events: &[Event]| events.iter().any(|event| matches!(event, Event::Read(_)));
    assert!(reads(&run_refresh(&mut store)));
    let before = files(&store);
    for (_, path, stamp) in &before {
        assert_eq!(*stamp, Some(Stamp::of(path).unwrap()));
    }

    fs::rename(&old, &new).unwrap();
    assert!(!reads(&run_refresh(&mut store)), "nothing has changed");
    let after = before.into_iter().map(|(id, path, stamp)| {
        let path = if path == old { new.clone() } else { path };
        (id, path, stamp)
    });
    assert_eq!(files(&store), after.collect::<Vec<_>>());

    fs::write(&other, b"damaged").unwrap();
    assert!(reads(&run_refresh(&mut store)));
}

#[test]
fn files_that_trade_places_keep_their_identity() {
    let names = ["A/1.flac", "A/2.flac", "A/3.flac", "B/4.flac"];
    let mut music = Moving::new(&names);
    let shift = |music: &Moving, names: &[&str]| {
        for pair in names.windows(2).rev() {
            music.rename(pair[0], pair[1]);
        }
    };
    // Two files trade names over two library folders, and the others move on by one name.
    shift(&music, &[names[0], names[3], "A/held.flac"]);
    music.rename("A/held.flac", names[0]);
    shift(&music, &[names[1], names[2], "A/5.flac"]);
    let after = found([(1, names[3]), (2, names[2]), (3, "A/5.flac"), (4, names[0])]);
    assert_eq!(music.refresh(true), 0);
    assert_eq!(music.files(), after);

    // One of them is edited at its new place, which the other one has left.
    shift(&music, &[names[0], names[1]]);
    shift(&music, &["A/5.flac", names[0]]);
    set_time(&music.path(names[2]), SystemTime::now());
    assert_eq!(music.refresh(true), 1);
    let after = found([(1, names[3]), (2, names[2]), (3, names[0]), (4, names[1])]);
    assert_eq!(music.files(), after);

    // A refresh of one folder is enough to see both sides of a trade with another one.
    shift(&music, &[names[0], names[3], "A/held.flac"]);
    music.rename("A/held.flac", names[0]);
    let only_a = Refresh {
        folders: Some(vec![(music.roots[0].id, PathBuf::new())]),
        remove_missing: true,
        ..Refresh::default()
    };
    refresh_as(&mut music.store, &only_a);
    let after = found([(1, names[0]), (2, names[2]), (3, names[3]), (4, names[1])]);
    assert_eq!(music.files(), after);

    // So it is for a file that has only left it.
    shift(&music, &[names[0], "B/new.flac"]);
    refresh_as(&mut music.store, &only_a);
    let after = found([
        (1, "B/new.flac"),
        (2, names[2]),
        (3, names[3]),
        (4, names[1]),
    ]);
    assert_eq!(music.files(), after);
}

/// Linux makes up the inode numbers of some network shares, and can give the number of one file to
/// another one.
#[test]
fn files_that_only_got_other_numbers_are_not_read_again() {
    let names = ["A/1.flac", "A/2.flac", "A/3.flac", "B/4.flac"];
    let places = found([(1, names[0]), (2, names[1]), (3, names[2]), (4, names[3])]);
    let mut music = Moving::new(&names);
    let stamps = |music: &Moving| {
        let entries = music.store.entries().unwrap();
        let stamps = entries.iter();
        let mut stamps: Vec<_> = stamps
            .map(|entry| (entry.id, entry.stamp.unwrap()))
            .collect();
        stamps.sort_unstable_by_key(|(id, _)| *id);
        stamps
    };
    // The index then has each file with the number of the next one.
    let shift = |music: &Moving| {
        let mut others = stamps(music);
        others.rotate_left(1);
        let db = Connection::open(music.path("library.db")).unwrap();
        for ((id, _), (_, other)) in stamps(music).iter().zip(others) {
            let inode = other.inode.cast_signed();
            db.execute("UPDATE files SET inode = ?2 WHERE id = ?1", [id.0, inode])
                .unwrap();
        }
    };
    let before = stamps(&music);
    shift(&music);
    assert_ne!(stamps(&music), before);
    assert_eq!(music.refresh(true), 0);
    assert_eq!(music.files(), places);
    assert_eq!(stamps(&music), before);

    // Nothing tells then that two files have traded names, but their tags are not mixed up.
    for (from, to) in [("1", "held"), ("2", "1"), ("held", "2")] {
        let path = |name| format!("A/{name}.flac");
        music.rename(&path(from), &path(to));
    }
    shift(&music);
    assert_eq!(music.refresh(true), 2);
    assert_eq!(music.files(), places);
    assert_eq!(music.refresh(true), 0);
}

/// Only the end of the scan tells what became of the known files.
#[test]
fn files_that_could_be_known_ones_are_not_listed_before_the_scan_ends() {
    let names = ["A/1.flac", "A/2.flac", "A/3.flac", "B/4.flac", "B/5.flac"];
    let mut music = Moving::new(&names);
    // One file is renamed, one goes to another library folder, and two are copied there, of which
    // one is deleted. The copies cannot be told from files that came from another drive.
    music.rename(names[0], "A/0.flac");
    music.rename(names[1], "B/2.flac");
    music.copy(names[2], "B/New/3.flac");
    music.copy(names[3], "A/New/4.flac");
    music.remove(names[3]);
    set_time(&music.path(names[4]), SystemTime::now());
    for new in ["A/new.flac", "B/New/new.flac"] {
        fixture("tone.flac", &music.path(new));
    }
    let mut early = Vec::new();
    let mut read = 0;
    let what = Refresh::default();
    let stop = AtomicBool::new(false);
    refresh::refresh_at(
        AT_ONCE,
        &mut music.store,
        &what,
        threads(),
        &stop,
        |event| {
            match event {
                Event::Found(files) => {
                    early.extend(files.iter().map(|entry| slashes(&entry.path)));
                }
                Event::Read(batch) => read += batch.len(),
                _ => {}
            }
            true
        },
    )
    .unwrap();
    assert_eq!(early, ["new.flac", "New/new.flac"]);
    assert_eq!(
        read, 5,
        "the new ones, the copies and the one that has changed"
    );
    let expected = [
        (1, "A/0.flac"),
        (2, "B/2.flac"),
        (3, names[2]),
        (4, "A/New/4.flac"),
        (5, names[4]),
        (6, "A/new.flac"),
        (7, "B/New/new.flac"),
        (8, "B/New/3.flac"),
    ];
    assert_eq!(music.files(), found(expected));
    assert_eq!(music.refresh(true), 0);
}

/// What another folder has can be decisive.
#[test]
fn a_refresh_of_one_folder_looks_through_the_others_before_it_decides() {
    let only_a = |music: &mut Moving| {
        let what = Refresh {
            folders: Some(vec![(music.roots[0].id, PathBuf::new())]),
            ..Refresh::default()
        };
        refresh_as(&mut music.store, &what);
    };
    // A new file is where one was that has moved to the other folder.
    let mut music = Moving::new(&["A/1.flac"]);
    music.rename("A/1.flac", "B/moved.flac");
    fixture("tone.flac", &music.path("A/1.flac"));
    only_a(&mut music);
    let after = found([(1, "B/moved.flac"), (2, "A/1.flac")]);
    assert_eq!(music.files(), after);

    // A file was renamed, and is also in the folder by a hard link. Either can be the known one.
    let mut music = Moving::new(&["B/1.flac"]);
    music.rename("B/1.flac", "B/renamed.flac");
    fs::hard_link(music.path("B/renamed.flac"), music.path("A/link.flac")).unwrap();
    only_a(&mut music);
    let missing = (1, "B/1.flac".to_owned(), false);
    let new = found([(2, "A/link.flac"), (3, "B/renamed.flac")]);
    assert_eq!(music.files(), [&[missing][..], &new].concat());
}

#[test]
fn a_file_is_never_taken_for_one_of_several_by_its_name() {
    let names = ["A/1.flac", "A/2.flac"];
    let mut music = Moving::new(&names);
    // The first one has the name of the second by now, and another one too.
    music.rename(names[0], names[1]);
    fs::hard_link(music.path(names[1]), music.path("A/3.flac")).unwrap();
    assert_eq!(music.refresh(false), 2);
    let missing = [(1, names[0]), (2, "A/2 (replaced #2).flac")];
    let missing = missing.map(|(id, path)| (id, path.to_owned(), false));
    let new = found([(3, names[1]), (4, "A/3.flac")]);
    assert_eq!(music.files(), [&missing[..], &new].concat());

    // A file that has moved and changed is a new one, also once it has its old name again.
    let mut music = Moving::new(&names);
    music.rename(names[0], "B/1.flac");
    set_time(&music.path("B/1.flac"), SystemTime::now());
    music.refresh(false);
    music.rename("B/1.flac", names[0]);
    assert_eq!(music.refresh(false), 0);
    let missing = (1, "A/1 (replaced #1).flac".to_owned(), false);
    let files = found([(2, names[1]), (3, names[0])]);
    assert_eq!(music.files(), [&[missing][..], &files].concat());
}

/// A link has the stamp of its file, so only their names tell them apart.
#[test]
fn links_and_their_files_are_never_guessed_at() {
    let names = ["A/1.flac", "A/2.flac", "A/Mix/link.flac"];
    let mut music = Moving::new(&names[..2]);
    fs::create_dir(music.path("A/Mix")).unwrap();
    crate::testing::symlink(music.path(names[0]), music.path(names[2])).unwrap();
    fs::hard_link(music.path(names[1]), music.path("A/Mix/hard.flac")).unwrap();
    assert_eq!(music.refresh(false), 2);
    let before = [
        (1, names[0]),
        (2, names[1]),
        (3, "A/Mix/hard.flac"),
        (4, names[2]),
    ];
    assert_eq!(music.files(), found(before));
    music.rename("A/Mix", "B/Mix");
    music.rename(names[1], "B/2.flac");
    assert_eq!(music.refresh(false), 0);
    let after = [
        (1, names[0]),
        (2, "B/2.flac"),
        (3, "B/Mix/hard.flac"),
        (4, "B/Mix/link.flac"),
    ];
    assert_eq!(music.files(), found(after));

    // The first file trades names with another one. What the index has for it or for the link could
    // be that of either, so it goes to neither.
    for pair in [
        [names[0], "held"],
        ["B/2.flac", names[0]],
        ["held", "B/2.flac"],
    ] {
        music.rename(pair[0], pair[1]);
    }
    music.refresh(false);
    let files = music.files();
    let known: Vec<_> = files
        .iter()
        .filter(|(id, ..)| [1, 4].contains(id))
        .collect();
    assert!(known.iter().all(|(_, _, found)| !found), "{files:?}");
}

/// The index has one file for each path, and would otherwise forget the one that is gone with the
/// values that only the index has for it.
#[test]
fn a_file_whose_place_another_one_has_taken_is_missing_under_another_name() {
    let names = ["A/1.flac", "A/2.flac", "A/3.flac"];
    let mut music = Moving::new(&names);
    music.remove("A/1.flac");
    music.rename("A/2.flac", "A/1.flac");
    let missing = |name: &str| (1, name.to_owned(), false);
    let [second, third] = ["A/1.flac", names[2]];
    let mut after = found([(1, ""), (2, second), (3, third)]);
    after[0] = missing("A/1 (replaced #1).flac");
    assert_eq!(music.refresh(false), 0);
    assert_eq!(music.files(), after);
    assert_eq!(music.refresh(false), 0);
    assert_eq!(music.files(), after);

    // Again, with the file that is there now.
    music.remove("A/1.flac");
    music.rename("A/3.flac", "A/1.flac");
    assert_eq!(music.refresh(false), 0);
    after[1] = (2, "A/1 (replaced #2).flac".to_owned(), false);
    after[2] = (3, "A/1.flac".to_owned(), true);
    assert_eq!(music.files(), after);

    assert_eq!(music.refresh(true), 0);
    assert_eq!(music.files(), found([(3, "A/1.flac")]));
    // A refresh that removes missing files does not need the name to last.
    fixture("tone.flac", &music.path("A/2.flac"));
    music.refresh(true);
    music.remove("A/1.flac");
    music.rename("A/2.flac", "A/1.flac");
    music.refresh(true);
    assert_eq!(music.files(), found([(4, "A/1.flac")]));
}

/// The folders are refreshed one after the other, but the original of a copy can be in any.
#[test]
fn a_copy_is_not_taken_for_a_file_that_was_moved_elsewhere() {
    let all = |_: &Moving| None;
    let only_a = |music: &Moving| Some(vec![(music.roots[0].id, PathBuf::new())]);
    for folders in [all, only_a] {
        let mut music = Moving::new(&["A/other.flac", "B/old.flac", "B/removed.flac"]);
        music.copy("B/old.flac", "A/old.flac");
        music.rename("B/old.flac", "B/new.flac");
        music.remove("B/removed.flac");
        let what = Refresh {
            folders: folders(&music),
            remove_missing: true,
            ..Refresh::default()
        };
        let events = refresh_as(&mut music.store, &what);
        let copy = (4, "A/old.flac".to_owned(), true);
        let files = music.files();
        assert_eq!(files[..2], found([(1, "A/other.flac"), (2, "B/new.flac")]));
        assert_eq!(files.last(), Some(&copy));
        // Looking through the other folders too does not remove anything there.
        let left = files.iter().any(|(id, ..)| *id == 3);
        assert_eq!(left, what.folders.is_some());
        assert_eq!(forgotten(&events).len(), usize::from(!left));
    }
}

#[test]
fn a_file_that_was_missing_is_found_at_its_new_place() {
    let mut music = Moving::new(&["A/1.flac", "A/2.flac"]);
    music.rename("A/1.flac", "Elsewhere/1.flac");
    music.refresh(false);
    let missing = (1, "A/1.flac".to_owned(), false);
    assert_eq!(music.files()[0], missing);
    music.rename("Elsewhere/1.flac", "B/one.flac");
    assert_eq!(music.refresh(true), 0);
    assert_eq!(music.files(), found([(1, "B/one.flac"), (2, "A/2.flac")]));

    // It is gone for good once the library has forgotten it.
    music.rename("B/one.flac", "Elsewhere/1.flac");
    music.refresh(true);
    music.rename("Elsewhere/1.flac", "B/one.flac");
    assert_eq!(music.refresh(true), 1);
    assert_eq!(music.files(), found([(2, "A/2.flac"), (3, "B/one.flac")]));
}

/// A network drive moves a deleted file into a folder for these, where it is still the same file.
#[test]
fn a_file_that_was_deleted_on_a_network_drive_is_missing() {
    let mut music = Moving::new(&["A/Album/1.flac", "A/Album/2.flac"]);
    music.rename("A/Album/1.flac", "A/#recycle/Album/1.flac");
    music.copy(
        "A/Album/2.flac",
        "A/#snapshot/GMT+01-2027.01.01/Album/2.flac",
    );
    assert_eq!(music.refresh(false), 0);
    let mut after = found([(1, "A/Album/1.flac"), (2, "A/Album/2.flac")]);
    after[0].2 = false;
    assert_eq!(music.files(), after);
    assert_eq!(music.refresh(true), 0);
    assert_eq!(music.files(), found([(2, "A/Album/2.flac")]));
}

#[test]
fn a_move_to_another_drive_is_recognized_by_name_size_and_time() {
    let mut music = Moving::new(&["A/1.flac", "A/2.flac", "A/3.flac"]);
    for (from, to) in [("1", "1"), ("2", "other")] {
        let (from, to) = (format!("A/{from}.flac"), format!("B/{to}.flac"));
        music.copy(&from, &to);
        // As on a drive that stores even seconds.
        let time = fs::metadata(music.path(&to)).unwrap().modified().unwrap();
        let time = time.duration_since(SystemTime::UNIX_EPOCH).unwrap();
        let time = Duration::from_secs(time.as_secs() / 2 * 2);
        set_time(&music.path(&to), SystemTime::UNIX_EPOCH + time);
        music.remove(&from);
    }
    assert_eq!(music.refresh(true), 2, "its inode number is another one");
    let expected = [(1, "B/1.flac"), (3, "A/3.flac"), (4, "B/other.flac")];
    assert_eq!(
        music.files(),
        found(expected),
        "a copy with another name is new"
    );
}

/// Every DVD has files with the same names, so its folder tells it from the others.
#[test]
fn discs_are_recognized_on_another_drive_by_their_folders() {
    let index = |place: &str| format!("{place}/VIDEO_TS/VIDEO_TS.IFO");
    let discs = ["Concert", "Flat", "Tour"];
    let old = discs.map(|disc| index(&format!("A/{disc}")));
    let mut videos = Moving::new(&old.each_ref().map(String::as_str));
    let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    for old in &old {
        set_time(&videos.path(old), time);
    }
    videos.refresh(true);
    for (disc, old) in discs.iter().zip(&old) {
        // Someone can have left the inner folder out.
        let new = match *disc {
            "Flat" => "B/Flat/VIDEO_TS.IFO".to_owned(),
            disc => index(&format!("B/{disc}")),
        };
        videos.copy(old, &new);
    }
    // Only now, as both folders are on one drive here, where a new file can get the inode number of
    // one that is gone.
    for old in &old {
        videos.remove(old);
    }
    videos.refresh(true);
    let [one, two] = ["B/Concert", "B/Tour"].map(index);
    let expected = [(1, &*one), (2, "B/Flat/VIDEO_TS.IFO"), (3, &*two)];
    assert_eq!(videos.files(), found(expected));
}

#[test]
fn discs_that_are_library_folders_are_not_taken_for_each_other() {
    let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let index = "VIDEO_TS/VIDEO_TS.IFO";
    let [old, new] = ["A", "B"].map(|root| format!("{root}/{index}"));
    let mut videos = Moving::new(&[&old]);
    set_time(&videos.path(&old), time);
    videos.refresh(false);
    videos.copy(&old, &new);
    videos.remove(&old);
    videos.refresh(false);
    let files = [(1, old, false), (2, new, true)];
    assert_eq!(videos.files(), files);
}

/// Another recording can have taken the place of a file that went to another drive. It could also
/// be that file with changes, and the one on the other drive a copy that was made before.
#[test]
fn a_file_and_its_copy_elsewhere_are_not_guessed_at() {
    for only_a in [true, false] {
        let mut music = Moving::new(&["A/1.flac", "A/2.flac"]);
        music.copy("A/1.flac", "B/1.flac");
        fixture("tone.flac", &music.path("held"));
        set_time(&music.path("held"), SystemTime::now());
        music.rename("held", "A/1.flac");
        let what = Refresh {
            folders: only_a.then(|| vec![(music.roots[0].id, PathBuf::new())]),
            ..Refresh::default()
        };
        refresh_as(&mut music.store, &what);
        let missing = (1, "A/1 (replaced #1).flac".to_owned(), false);
        let files = found([(2, "A/2.flac"), (3, "A/1.flac"), (4, "B/1.flac")]);
        assert_eq!(music.files(), [&[missing][..], &files].concat());
    }

    // With the size and time it had, it is the file itself, such as on a network share.
    let mut music = Moving::new(&["A/1.flac"]);
    music.copy("A/1.flac", "B/1.flac");
    music.copy("A/1.flac", "held");
    music.rename("held", "A/1.flac");
    assert_eq!(music.refresh(false), 1, "only the copy is new");
    let after = found([(1, "A/1.flac"), (2, "B/1.flac")]);
    assert_eq!(music.files(), after);
}

#[test]
fn copies_links_and_changed_files_are_new_files() {
    let files = [
        "A/copied.flac",
        "A/linked.flac",
        "A/twice.flac",
        "A/new.flac",
    ];
    let mut music = Moving::new(&files);
    music.copy("A/copied.flac", "B/copied.flac");
    fs::hard_link(music.path("A/linked.flac"), music.path("B/linked.flac")).unwrap();
    music.copy("A/twice.flac", "B/1/twice.flac");
    music.copy("A/twice.flac", "B/2/twice.flac");
    music.remove("A/twice.flac");
    music.rename("A/new.flac", "B/new.flac");
    set_time(&music.path("B/new.flac"), SystemTime::now());
    assert_eq!(music.refresh(true), 5);
    let mut names = music.files();
    let known = names.drain(..2).collect::<Vec<_>>();
    assert_eq!(known, found([(1, "A/copied.flac"), (2, "A/linked.flac")]));
    assert!(names.iter().all(|(id, ..)| *id > 4), "{names:?}");
    assert_eq!(names.len(), 5);

    // With the original gone, a copy that is known stays what it is.
    music.remove("A/copied.flac");
    assert_eq!(music.refresh(true), 0);
    assert_eq!(music.files()[0], (2, "A/linked.flac".to_owned(), true));
}

#[test]
fn files_of_a_drive_that_is_not_connected_have_not_moved() {
    let mut music = Moving::new(&["A/1.flac"]);
    music.copy("A/1.flac", "B/1.flac");
    let away = |music: &Moving| music.rename("A", "Away");
    away(&music);
    // The library folder is on the drive of the folder above it, so it has another name by now.
    assert_eq!(music.refresh(true), 1);
    assert_eq!(music.files(), found([(1, "B/1.flac")]));

    let mut music = Moving::new(&["A/1.flac"]);
    music.copy("A/1.flac", "B/1.flac");
    away(&music);
    // On a drive of its own, nothing is known about it.
    let db = rusqlite::Connection::open(music.path("library.db")).unwrap();
    db.execute("UPDATE files SET device = device + 1", [])
        .unwrap();
    assert_eq!(music.refresh(true), 1);
    let lost = (1, "A/1.flac".to_owned(), false);
    assert_eq!(music.files(), [lost, found([(2, "B/1.flac")]).remove(0)]);
}

/// Windows can give the letter of a drive to another one, which can have a file with the same path.
#[cfg(windows)]
#[test]
fn a_file_on_another_drive_with_the_same_letter_is_another_one() {
    let mut music = Moving::new(&["A/1.flac", "A/2.flac"]);
    let title = KeptValue {
        values: vec!["Kept".into()],
        in_file: vec!["Tone".into()],
    };
    let kept = Kept::from_iter([(Field::Title, title)]);
    music.store.keep(&[(FileId(1), &kept)]).unwrap();
    let swap = |music: &Moving, change: &str| {
        let db = Connection::open(music.path("library.db")).unwrap();
        let swap = format!("UPDATE files SET device = device {change} 1");
        db.execute(&swap, []).unwrap();
    };
    // The files were on another drive. This one has a copy of the second, and its first file even
    // has the same number.
    swap(&music, "+");
    let one = music.path("A/1.flac");
    let first = fs::read(&one).unwrap();
    fs::write(&one, [&first[..], b"more"].concat()).unwrap();
    assert_eq!(music.refresh(true), 1);
    let away = (1, "A/1 (replaced #1).flac".to_owned(), false);
    let here = found([(2, "A/2.flac"), (3, "A/1.flac")]);
    let files: HashSet<_> = music.files().into_iter().collect();
    assert_eq!(files, here.into_iter().chain([away]).collect());
    let of = |id| music.store.kept(&[FileId(id)]).unwrap()[0].1.clone();
    assert_eq!([of(1), of(3)], [kept, Kept::default()]);
    let entries = music.store.entries().unwrap();
    let entry = entries.iter().find(|entry| entry.id == FileId(1)).unwrap();
    assert_eq!(entry.presence, Presence::Unreachable);
}

/// The app can rename files of a drive that the library does not have yet, such as to undo that.
#[cfg(windows)]
#[test]
fn a_file_is_not_followed_on_another_drive_with_the_same_letter() {
    let mut music = Moving::new(&["A/1.flac", "A/2.flac"]);
    let db = Connection::open(music.path("library.db")).unwrap();
    db.execute("UPDATE files SET device = device + 1", [])
        .unwrap();
    // The drive that is there now has a copy of the second file, and another first one.
    let one = music.path("A/1.flac");
    let first = fs::read(&one).unwrap();
    fs::write(&one, [&first[..], b"more"].concat()).unwrap();
    let moves = [("A/1.flac", "B/1.flac"), ("A/2.flac", "B/2.flac")];
    follow_app(&mut music, &moves, |_| {});
    assert_eq!(music.refresh(true), 0);
    let expected = [
        (1, "A/1.flac".to_owned(), false),
        (2, "B/2.flac".to_owned(), true),
        (3, "B/1.flac".to_owned(), true),
    ];
    let files: HashSet<_> = music.files().into_iter().collect();
    assert_eq!(files, expected.into_iter().collect());
}

/// Files can be moved between the last start of an earlier version and the first one of this, which
/// reads all of them again.
#[test]
fn files_that_swap_names_before_an_upgrade_keep_their_identity() {
    let mut music = Moving::new(&["A/1.flac", "A/2.flac"]);
    let conn = Connection::open(music.path("library.db")).unwrap();
    conn.execute("UPDATE files SET outdated = 1", []).unwrap();
    for (from, to) in [("1", "3"), ("2", "1"), ("3", "2")] {
        let path = |name| format!("A/{name}.flac");
        music.rename(&path(from), &path(to));
    }
    assert_eq!(music.refresh(true), 2);
    assert_eq!(music.files(), found([(1, "A/2.flac"), (2, "A/1.flac")]));
    assert_eq!(music.refresh(true), 0);
}

/// Rename files as the app does, and have the index follow. Returns the events.
fn follow_app(
    music: &mut Moving,
    files: &[(&str, &str)],
    change: impl FnOnce(&mut RenamedFiles),
) -> Vec<Event> {
    let kept = |path: &str| {
        let entries = music.store.entries().unwrap();
        let of = |entry: &&Entry| {
            let root = music.roots.iter().find(|root| root.id == entry.root);
            root.unwrap().path.join(&entry.path) == music.path(path)
        };
        let entry = entries.iter().find(of);
        entry.map_or_default(|entry| entry.kept.clone())
    };
    let files_to = files.iter().map(|(from, to)| Renamed {
        from: music.path(from),
        to: music.path(to),
        kept: kept(from),
    });
    let mut renames = RenamedFiles {
        files: files_to.collect(),
        ..RenamedFiles::default()
    };
    change(&mut renames);
    for (index, (from, to)) in files.iter().enumerate() {
        if renames.copies {
            music.copy(from, to);
        } else {
            music.rename(from, &format!("between {index}"));
        }
    }
    for (index, (_, to)) in files.iter().enumerate().filter(|_| !renames.copies) {
        // Some go to other drives, which gives them another inode.
        if index % 2 == 0 {
            music.rename(&format!("between {index}"), to);
        } else {
            music.copy(&format!("between {index}"), to);
            music.remove(&format!("between {index}"));
        }
    }
    let mut follow = || {
        let mut events = Vec::new();
        let threads = NonZeroUsize::MIN;
        let stop = AtomicBool::new(false);
        super::super::follow(&mut music.store, &renames, threads, &stop, |event| {
            events.push(event);
            true
        })
        .unwrap();
        assert!(matches!(events.last(), Some(Event::Finished)));
        events
    };
    let events = follow();
    // After a crash, it can follow once more, which changes nothing.
    let again = follow();
    let news = |event: &&Event| {
        matches!(
            event,
            Event::Moved(_) | Event::Forgotten(_) | Event::Read(_)
        )
    };
    assert_eq!(again.iter().filter(news).count(), 0, "{again:?}");
    events
}

#[test]
fn files_that_the_app_renames_keep_their_identity() {
    let files = ["A/1.flac", "A/2.flac", "A/3.flac", "B/4.flac", "B/5.flac"];
    let mut music = Moving::new(&files);
    let date = KeptValue {
        values: vec!["2019-05-03".into()],
        in_file: Vec::new(),
    };
    let kept = Kept::from_iter([(Field::OriginalDate, date)]);
    let ids = [FileId(1), FileId(3)].map(|id| (id, &kept));
    music.store.keep(&ids).unwrap();
    // The index still has a file that is gone at one of the new paths.
    music.remove("B/5.flac");
    music.refresh(false);
    fs::create_dir(music.path("Elsewhere")).unwrap();
    fixture("tone.flac", &music.path("Elsewhere/new.flac"));

    let moves = [
        ("A/1.flac", "A/2.flac"),
        ("A/2.flac", "B/5.flac"),
        ("A/3.flac", "Elsewhere/3.flac"),
        ("Elsewhere/new.flac", "A/New/new.flac"),
    ];
    let events = follow_app(&mut music, &moves, |_| {});
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::Forgotten(gone) if *gone == [FileId(3)]))
    );
    let mut expected = found([
        (1, "A/2.flac"),
        (2, "B/5.flac"),
        (4, "B/4.flac"),
        (6, "A/New/new.flac"),
    ]);
    expected.insert(3, (5, "B/5 (replaced #5).flac".to_owned(), false));
    assert_eq!(music.files(), expected);
    assert_eq!(music.store.kept(&[FileId(1)]).unwrap()[0].1, kept);

    // The one that left comes back with what only the index had for it.
    let back = [("Elsewhere/3.flac", "A/3.flac"), ("A/2.flac", "A/1.flac")];
    follow_app(&mut music, &back, |renames| {
        renames.files[0].kept = kept.clone();
    });
    let files = music.files();
    assert_eq!(files.last(), Some(&(7, "A/3.flac".to_owned(), true)));
    assert_eq!(music.store.kept(&[FileId(7)]).unwrap()[0].1, kept);
}

#[test]
fn a_song_alone_travels_with_its_recording_and_survives_replaying_the_notes() {
    let mut music = Moving::new(&["A/1.flac"]);
    let song = KeptSong {
        part: Part {
            start: Duration::from_nanos(13_333_333),
            end: None,
        },
        title: "First".into(),
        kept: [(Field::Artist, KeptValue::default())]
            .into_iter()
            .collect(),
    };
    let mut kept = Kept::default();
    kept.set_songs(vec![song]);
    music.store.keep(&[(FileId(1), &kept)]).unwrap();
    follow_app(&mut music, &[("A/1.flac", "B/2.flac")], |_| {});
    assert_eq!(
        music.store.kept_at(&music.path("B/2.flac")).unwrap(),
        Some(kept.clone())
    );
    let events = follow_app(&mut music, &[("B/2.flac", "A/3.flac")], |renames| {
        renames.copies = true;
    });
    let added = events.iter().find_map(|event| match event {
        Event::Added(files) => Some(files),
        _ => None,
    });
    let [added] = &added.unwrap()[..] else {
        panic!("expected one new file, got {added:?}");
    };
    assert_eq!((added.id, &added.kept), (FileId(2), &kept));
    assert_eq!(music.store.kept_count(Field::Artist).unwrap(), 2);
    let copy = music.path("A/3.flac");
    assert_eq!(music.store.kept_at(&copy).unwrap(), Some(kept.clone()));
    fs::remove_file(&copy).unwrap();
    follow_app(&mut music, &[], |renames| renames.deleted.push(copy));
    assert_eq!(music.store.kept_count(Field::Artist).unwrap(), 1);
    assert_eq!(music.store.kept(&[FileId(1)]).unwrap(), [(FileId(1), kept)]);
}

#[test]
fn copies_that_the_app_makes_are_new_files_with_the_same_values() {
    let mut music = Moving::new(&["A/1.flac", "A/2.flac"]);
    let title = KeptValue {
        values: vec!["Kept".into()],
        in_file: vec!["Tone".into()],
    };
    let kept = Kept::from_iter([(Field::Title, title)]);
    music.store.keep(&[(FileId(1), &kept)]).unwrap();
    let copies = [("A/1.flac", "B/New/1.flac"), ("A/2.flac", "B/New/2.flac")];
    follow_app(&mut music, &copies, |renames| renames.copies = true);
    let files = [
        (1, "A/1.flac"),
        (2, "A/2.flac"),
        (3, "B/New/1.flac"),
        (4, "B/New/2.flac"),
    ];
    assert_eq!(music.files(), found(files));
    let of = |id| music.store.kept(&[FileId(id)]).unwrap()[0].1.clone();
    let values = [kept.clone(), kept.clone(), Kept::default()];
    assert_eq!([of(1), of(3), of(4)], values);
    let at = |path: &str| music.store.kept_at(&native(&music.path(path))).unwrap();
    assert_eq!(at("B/New/1.flac"), Some(kept));
    assert_eq!(at("B/New/2.flac"), Some(Kept::default()));
    assert_eq!(at("B/New/3.flac"), None);
    assert_eq!(music.store.kept_at(Path::new("/elsewhere")).unwrap(), None);

    // Undoing that forgets them.
    let copy = music.path("B/New/1.flac");
    fs::remove_file(&copy).unwrap();
    follow_app(&mut music, &[], |renames| renames.deleted.push(copy));
    assert_eq!(music.files(), found([files[0], files[1], files[3]]));
}

/// The app can be closed while the index follows. That ends the refresh, which could take long.
#[test]
fn copies_have_their_values_before_anything_is_looked_for() {
    let mut music = Moving::new(&["A/1.flac", "B/1.flac"]);
    let title = |text: &str| {
        let title = KeptValue {
            values: vec![text.into()],
            in_file: vec!["Tone".into()],
        };
        Kept::from_iter([(Field::Title, title)])
    };
    let kept = title("Kept");
    music.copy("A/1.flac", "A/2.flac");
    music.copy("A/1.flac", "A/3.flac");
    let mut copies = RenamedFiles {
        files: ["A/2.flac", "A/3.flac", "A/4.flac"]
            .map(|to| Renamed {
                from: music.path("A/1.flac"),
                to: music.path(to),
                kept: kept.clone(),
            })
            .into(),
        copies: true,
        ..RenamedFiles::default()
    };
    // This one has nothing that the next refresh would not find as well.
    copies.files[1].kept = Kept::default();
    let stop = AtomicBool::new(true);
    let follow = |music: &mut Moving, copies: &RenamedFiles| {
        let mut events = Vec::new();
        super::super::follow(&mut music.store, copies, threads(), &stop, |event| {
            events.push(event);
            true
        })
        .unwrap();
        events
    };
    let events = follow(&mut music, &copies);
    let [Event::Added(added)] = &events[..] else {
        panic!("expected only the new file, got {events:?}");
    };
    let known = [(1, "A/1.flac"), (2, "B/1.flac"), (3, "A/2.flac")];
    assert_eq!(music.files(), found(known));
    let [added] = &added[..] else {
        panic!("expected one new file, got {added:?}");
    };
    assert_eq!(added.kept, kept);
    assert!(music.store.entries().unwrap().contains(added));

    // The index can have another file at the path of a copy, which may only have another name now.
    let mut hours = 0;
    let mut copy = |music: &Moving| {
        music.copy("A/1.flac", "B/1.flac");
        hours += 1;
        let time = SystemTime::UNIX_EPOCH + Duration::from_hours(500_000 + hours);
        set_time(&music.path("B/1.flac"), time);
    };
    let room = |events: &[Event]| {
        let [Event::Moved(moved), Event::Added(added)] = events else {
            panic!("expected the old file to make room for the new one, got {events:?}");
        };
        (moved[0].file.0, added[0].id.0)
    };
    let of = |music: &Moving, id| music.store.kept(&[FileId(id)]).unwrap()[0].1.clone();
    copies.files.truncate(1);
    copies.files[0].to = music.path("B/1.flac");
    music.rename("B/1.flac", "B/old.flac");
    copy(&music);
    let (old, first) = room(&follow(&mut music, &copies));
    assert_eq!(old, 2);
    let replaced = (2, "B/1 (replaced #2).flac".to_owned(), false);
    assert!(music.files().contains(&replaced));
    assert_eq!(music.refresh(false), 3, "the copies");
    let files = music.files();
    for file in found([(2, "B/old.flac"), (first, "B/1.flac")]) {
        assert!(files.contains(&file), "{file:?} in {files:?}");
    }
    assert_eq!(
        [2, first].map(|id| of(&music, id)),
        [Kept::default(), kept.clone()]
    );

    // Each has its own values if both have some, or only one of them.
    copies.files[0].kept = title("New");
    music.remove("B/1.flac");
    copy(&music);
    let (old, second) = room(&follow(&mut music, &copies));
    assert_eq!(old, first);
    assert_eq!(
        [first, second].map(|id| of(&music, id)),
        [kept.clone(), title("New")]
    );
    assert!(
        follow(&mut music, &copies).is_empty(),
        "the same file again"
    );

    copies.files[0].kept = Kept::default();
    music.remove("B/1.flac");
    copy(&music);
    let (old, third) = room(&follow(&mut music, &copies));
    assert_eq!(old, second);
    assert_eq!(
        [second, third].map(|id| of(&music, id)),
        [title("New"), Kept::default()]
    );
    assert_eq!(music.refresh(false), 1, "the last one");
    assert_eq!([3, second].map(|id| of(&music, id)), [kept, title("New")]);
}

#[test]
fn values_that_were_changed_after_a_rename_stay_when_that_is_undone() {
    let mut music = Moving::new(&["A/1.flac"]);
    let kept = |text: &str| {
        let title = KeptValue {
            values: vec![text.into()],
            in_file: vec!["Tone".into()],
        };
        Kept::from_iter([(Field::Title, title)])
    };
    let (old, new) = (kept("Old"), kept("New"));
    // Values that were removed after the rename do not come back.
    follow_app(&mut music, &[("A/1.flac", "A/2.flac")], |renames| {
        renames.files[0].kept = old.clone();
    });
    assert_eq!(
        music.store.kept(&[FileId(1)]).unwrap()[0].1,
        Kept::default()
    );
    follow_app(&mut music, &[("A/2.flac", "A/1.flac")], |_| {});

    music.store.keep(&[(FileId(1), &old)]).unwrap();
    follow_app(&mut music, &[("A/1.flac", "A/2.flac")], |_| {});
    music.store.keep(&[(FileId(1), &new)]).unwrap();
    // The notes of the rename have what it was then.
    follow_app(&mut music, &[("A/2.flac", "A/1.flac")], |renames| {
        renames.files[0].kept = old.clone();
    });
    assert_eq!(music.store.kept(&[FileId(1)]).unwrap()[0].1, new);

    // A crash can come after a copy was found, and before it has its values.
    let copy = [("A/1.flac", "B/1.flac")];
    follow_app(&mut music, &copy, |renames| {
        renames.copies = true;
        renames.files[0].kept = Kept::default();
    });
    let of_copy = |music: &Moving| music.store.kept(&[FileId(2)]).unwrap()[0].1.clone();
    assert_eq!(of_copy(&music), Kept::default());
    let again = RenamedFiles {
        files: vec![Renamed {
            from: music.path("A/1.flac"),
            to: music.path("B/1.flac"),
            kept: new.clone(),
        }],
        copies: true,
        ..RenamedFiles::default()
    };
    let stop = AtomicBool::new(false);
    super::super::follow(&mut music.store, &again, threads(), &stop, |_| true).unwrap();
    assert_eq!(of_copy(&music), new);
    // Or after that, when someone may have changed them.
    music.store.keep(&[(FileId(2), &old)]).unwrap();
    super::super::follow(&mut music.store, &again, threads(), &stop, |_| true).unwrap();
    assert_eq!(of_copy(&music), old);
}
