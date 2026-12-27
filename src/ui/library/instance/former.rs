//! The folders of versions up to `0.1.0-alpha.26`, which were called `slop-media-organizer`.

use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::{Connection, ErrorCode, OpenFlags, config::DbConfig};

use super::{INDEX, patiently};

const FORMER: &str = "slop-media-organizer";

/// Give the folders of an earlier version the names of `own`, which are those for the settings and for
/// the data. Returns the folders to use, which are the former ones if both cannot be renamed. Returns
/// `None` if an earlier version is open, as those take no other lock than that of SQLite.
pub(super) fn take_over(own: [PathBuf; 2]) -> Option<[PathBuf; 2]> {
    // The former folders can be there again if an earlier version was started since. That one began
    // without a library.
    if own[1].join(INDEX).exists() {
        return Some(own);
    }
    let former = own.each_ref().map(|folder| folder.with_file_name(FORMER));
    let index = former[1].join(INDEX);
    // Another start waits for this one with it.
    let kept = patiently(|| match keep(&index) {
        Err(error) if error.sqlite_error_code() == Some(ErrorCode::DatabaseBusy) => None,
        kept => Some(kept),
    })?;
    if kept.is_err() && is_there(&former[1]) {
        // Opening the library says what is wrong with it.
        return Some(former);
    }
    // The data comes last, as an index in the new folder says that both are done.
    let has_settings = is_there(&former[0]);
    if rename(&former[0], &own[0]) {
        if rename(&former[1], &own[1]) {
            return Some(own);
        }
        if has_settings {
            let _ = fs::rename(&own[0], &former[0]);
        }
    }
    Some(former)
}

/// Keep everything else from a library index until this is dropped, without changing it.
fn keep(index: &Path) -> rusqlite::Result<Connection> {
    let index = Connection::open_with_flags(index, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    index.busy_timeout(Duration::ZERO)?;
    index.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
    // Without this, only a transaction of another connection would be in the way.
    index.pragma_update(None, "locking_mode", "EXCLUSIVE")?;
    index.execute_batch("BEGIN EXCLUSIVE")?;
    Ok(index)
}

/// Give a folder its new name, unless there is nothing to rename. Returns whether that worked.
fn rename(former: &Path, own: &Path) -> bool {
    if !is_there(former) {
        return true;
    }
    // An empty folder is not in the way, but one of another program is.
    let _ = fs::remove_dir(own);
    !is_there(own) && fs::rename(former, own).is_ok()
}

/// Whether there is something with this name, also a link to a drive that is not there, or a folder
/// that cannot be looked at now.
fn is_there(path: &Path) -> bool {
    fs::symlink_metadata(path).map_or_else(|error| error.kind() != ErrorKind::NotFound, |_| true)
}

/// Windows cannot rename a folder with a file that is open.
#[cfg(all(test, not(windows)))]
mod tests {
    use media_organizer::{PROGRAM, library::Store};

    use super::*;

    /// The new folders, and those of an earlier version with settings and a library.
    fn folders(dir: &Path) -> [[PathBuf; 2]; 2] {
        let [own, former] =
            [PROGRAM, FORMER].map(|name| ["config", "data"].map(|kind| dir.join(kind).join(name)));
        for folder in &former {
            fs::create_dir_all(folder).unwrap();
        }
        fs::write(former[0].join("settings.ini"), "all").unwrap();
        Store::open(&former[1].join(INDEX)).unwrap();
        [own, former]
    }

    fn settings(folder: &Path) -> String {
        fs::read_to_string(folder.join("settings.ini")).unwrap()
    }

    #[test]
    fn both_folders_are_renamed_once() {
        let dir = tempfile::tempdir().unwrap();
        let [own, former] = folders(dir.path());
        let start = || take_over(own.clone()).unwrap();
        // Something can have made a new one already, which is empty.
        fs::create_dir(&own[1]).unwrap();
        assert_eq!(start(), own);
        assert_eq!(settings(&own[0]), "all");
        assert!(own[1].join(INDEX).exists());
        assert!(!is_there(&former[0]) && !is_there(&former[1]));
        // The earlier version starts again, without anything.
        fs::create_dir(&former[0]).unwrap();
        fs::write(former[0].join("settings.ini"), "none").unwrap();
        assert_eq!(start(), own);
        assert_eq!(settings(&own[0]), "all");
    }

    #[test]
    fn a_first_start_makes_no_folders_and_an_interrupted_one_is_finished() {
        let dir = tempfile::tempdir().unwrap();
        let own = ["config", "data"].map(|kind| dir.path().join(kind).join(PROGRAM));
        assert_eq!(take_over(own.clone()).unwrap(), own);
        assert!(!is_there(&own[0]) && !is_there(&own[1]));
        let [own, former] = folders(dir.path());
        fs::rename(&former[0], &own[0]).unwrap();
        assert_eq!(take_over(own.clone()).unwrap(), own);
        assert_eq!(settings(&own[0]), "all");
        assert!(own[1].join(INDEX).exists());
    }

    #[test]
    fn neither_is_renamed_if_one_cannot_be() {
        for blocked in 0..2 {
            let dir = tempfile::tempdir().unwrap();
            let [own, former] = folders(dir.path());
            fs::create_dir(&own[blocked]).unwrap();
            let other = own[blocked].join("of another program");
            fs::write(&other, "").unwrap();
            // The next start finds the same ones.
            for _ in 0..2 {
                assert_eq!(take_over(own.clone()).unwrap(), former);
                assert_eq!(settings(&former[0]), "all");
                assert!(former[1].join(INDEX).exists() && other.exists());
                assert!(!is_there(&own[1 - blocked]));
            }
        }
    }

    #[test]
    fn nothing_is_renamed_while_an_earlier_version_is_open() {
        let dir = tempfile::tempdir().unwrap();
        let [own, former] = folders(dir.path());
        let index = former[1].join(INDEX);
        let store = Store::open(&index).unwrap();
        assert_eq!(take_over(own.clone()), None);
        assert!(is_there(&former[0]) && is_there(&former[1]));
        drop(store);
        assert_eq!(take_over(own.clone()), Some(own));
    }

    #[test]
    fn an_index_is_taken_over_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let [own, former] = folders(dir.path());
        // As after a power cut, the last changes are still in a file beside it.
        let from = tempfile::tempdir().unwrap();
        let store = Connection::open(from.path().join(INDEX)).unwrap();
        store
            .execute_batch(
                "PRAGMA journal_mode = WAL; PRAGMA user_version = 1000; CREATE TABLE later (x);",
            )
            .unwrap();
        let files = [INDEX.to_owned(), format!("{INDEX}-wal")];
        let contents = files.each_ref().map(|name| {
            fs::copy(from.path().join(name), former[1].join(name)).unwrap();
            fs::read(former[1].join(name)).unwrap()
        });
        assert_ne!(contents[1], b"");
        assert_eq!(take_over(own.clone()).unwrap(), own);
        let kept = files.map(|name| fs::read(own[1].join(name)).unwrap());
        assert!(kept == contents, "the index has changed");
        // One that cannot be opened is left where it is.
        let dir = tempfile::tempdir().unwrap();
        let [own, former] = folders(dir.path());
        fs::write(former[1].join(INDEX), "damaged".repeat(1000)).unwrap();
        assert_eq!(take_over(own).unwrap(), former);
    }
}
