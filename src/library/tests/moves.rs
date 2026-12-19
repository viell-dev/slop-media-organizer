//! Files that are moved, renamed or copied between refreshes.

use std::time::{Duration, SystemTime};

use tempfile::TempDir;

use super::*;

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
                (entry.id.0, path.display().to_string(), found)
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
            "A/Album/1.flac",
            "A/Album/2.flac",
            "A/Song.flac",
            "B/4.flac",
        ];
        let mut music = Moving::new(&files);
        let before = music.store.entries().unwrap();
        assert_eq!(
            music.files(),
            found([(1, files[0]), (2, files[1]), (3, files[2]), (4, files[3])])
        );

        // A folder moves to another library folder and a file to this one, one file gets another
        // name, and another file takes the place of one that moved.
        music.rename("A/Album", "B/New/Album");
        music.rename("B/4.flac", "A/Single.flac");
        music.rename("A/Song.flac", "A/Renamed.flac");
        fixture("tone.flac", &music.path("B/4.flac"));
        assert_eq!(music.refresh(remove_missing), 2, "none of the first three");
        let after = [
            (1, "B/New/Album/1.flac"),
            (2, "B/New/Album/2.flac"),
            (3, "A/Renamed.flac"),
        ];
        let files = music.files();
        assert_eq!(files[..3], found(after));
        // The path that another file has now still belongs to the one it had.
        assert_eq!(files[3], (4, "B/4.flac".to_owned(), true));
        assert_eq!(files[4].1, "A/Single.flac");
        let mut now = music.store.entries().unwrap();
        now.sort_by_key(|entry| entry.id);
        let mut before = before;
        before.sort_by_key(|entry| entry.id);
        for (old, new) in before.iter().zip(&now).take(3) {
            assert_eq!((old.stamp, &old.content), (new.stamp, &new.content));
        }
        assert_eq!(music.refresh(remove_missing), 0);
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
