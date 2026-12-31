//! The copy of the index from before an upgrade.

use super::*;

const COPY: &str = "library-before-update.db";

/// The names of what is in a folder, apart from the music.
fn files(folder: &Path) -> Vec<String> {
    let files = fs::read_dir(folder).unwrap().map(|file| file.unwrap());
    let mut names: Vec<_> = files
        .filter(|file| file.file_type().unwrap().is_file())
        .map(|file| file.file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn version(index: &Path) -> i64 {
    let conn = Connection::open(index).unwrap();
    conn.pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap()
}

/// Say that a file was written so many days ago.
fn age(file: &Path, days: u64) {
    let time = SystemTime::now() - Duration::from_hours(days * 24);
    let file = fs::File::options().write(true).open(file).unwrap();
    file.set_modified(time).unwrap();
}

#[test]
fn an_upgrade_keeps_a_copy_that_the_earlier_version_can_open() {
    let dir = tempdir().unwrap();
    let db = index_of_version_2(dir.path());
    // The last changes are still beside the index, as after a crash.
    let conn = Connection::open(&db).unwrap();
    conn.pragma_update(None, "journal_mode", "WAL").unwrap();
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)
        .unwrap();
    conn.execute("UPDATE items SET value = 'Late' WHERE file = 3", [])
        .unwrap();
    drop(conn);
    assert!(dir.path().join("library.db-wal").exists());

    let entries = Store::open(&db).unwrap().entries().unwrap();
    assert_eq!(files(dir.path()), [COPY, "library.db"]);
    let copy = dir.path().join(COPY);
    let conn = Connection::open(&copy).unwrap();
    let titles = "SELECT group_concat(value) FROM items WHERE key = 'TITLE'";
    let titles: String = conn.query_row(titles, [], |row| row.get(0)).unwrap();
    assert_eq!(titles, "Indexed,Late");
    drop(conn);
    assert_eq!(version(&copy), 2);

    // Going back, as the guide says, and then forward again.
    fs::remove_file(&db).unwrap();
    fs::rename(&copy, &db).unwrap();
    assert_eq!(Store::open(&db).unwrap().entries().unwrap(), entries);
    assert_eq!(files(dir.path()), [COPY, "library.db"]);
}

#[test]
fn there_is_one_copy_until_it_is_old() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let copy = dir.path().join(COPY);
    drop(Store::open(&db).unwrap());
    drop(Store::open(&db).unwrap());
    assert_eq!(files(dir.path()), ["library.db"], "nothing was upgraded");

    for earlier in [18, 19] {
        let conn = Connection::open(&db).unwrap();
        testing::go_back(&conn, earlier);
        drop(conn);
        drop(Store::open(&db).unwrap());
        assert_eq!(files(dir.path()), [COPY, "library.db"]);
        assert_eq!(version(&copy), earlier, "the last upgrade counts");
    }

    age(&copy, 29);
    drop(Store::open(&db).unwrap());
    assert_eq!(files(dir.path()), [COPY, "library.db"]);
    age(&copy, 31);
    drop(Store::open(&db).unwrap());
    assert_eq!(files(dir.path()), ["library.db"]);
}

#[test]
fn an_upgrade_goes_on_without_a_copy() {
    let dir = tempdir().unwrap();
    let db = index_of_version_2(dir.path());
    // Nothing can take the place of a folder with a file in it.
    fs::create_dir(dir.path().join(COPY)).unwrap();
    fs::write(dir.path().join(COPY).join("file"), "").unwrap();
    assert_eq!(Store::open(&db).unwrap().entries().unwrap().len(), 3);
    assert_eq!(version(&db), 20);
    assert_eq!(files(dir.path()), ["library.db"]);
}

#[test]
fn a_copy_that_cannot_be_written_leaves_the_earlier_one() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let copy = dir.path().join(COPY);
    drop(Store::open(&db).unwrap());
    let upgrade_from = |earlier| {
        let conn = Connection::open(&db).unwrap();
        testing::go_back(&conn, earlier);
        drop(conn);
        drop(Store::open(&db).unwrap());
        assert_eq!(version(&db), 20);
        assert_eq!(version(&copy), 18);
    };
    upgrade_from(18);
    age(&copy, 5);
    let written = fs::metadata(&copy).unwrap().modified().unwrap();
    // Nothing can be written where a folder with a file in it is.
    let new = dir.path().join(format!("{COPY}.new"));
    fs::create_dir(&new).unwrap();
    fs::write(new.join("file"), "").unwrap();
    upgrade_from(19);
    let now = fs::metadata(&copy).unwrap().modified().unwrap();
    assert_eq!(now, written, "its date tells which upgrade it is from");
}
