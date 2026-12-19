use std::{
    collections::HashSet,
    ffi::OsString,
    fs,
    num::NonZeroUsize,
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::PermissionsExt,
    },
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

use rusqlite::{Connection, config::DbConfig, params};
use tempfile::tempdir;

use super::*;
use crate::{
    folder::COLUMNS,
    grid::{FieldId, RecordId, Source},
    tags::{self, Custom, CustomId, CustomTag, Draft, Field, Location, TagKind},
};
use std::rc::Rc;

mod browse;
mod live;
mod search;

/// The library every index starts with.
const MY_LIBRARY: LibraryId = LibraryId(1);

const STAMP: Stamp = Stamp {
    size: u64::MAX,
    modified_ns: i64::MIN,
    device: 1 << 63,
    inode: u64::MAX - 1,
};

/// A FLAC file's content, with the fields as its Vorbis comments.
fn readable(fields: Fields) -> Content {
    let items = fields
        .into_iter()
        .flat_map(|(field, values)| {
            let key = field.key().replace('-', "").to_ascii_uppercase();
            values.into_iter().map(move |value| (key.clone(), value))
        })
        .collect();
    Content::Readable(Box::new(Info {
        format: "FLAC".into(),
        duration_ms: u64::MAX,
        bitrate_kbps: Some(999),
        sample_rate: Some(48_000),
        channels: Some(2),
        size: u64::MAX - 10,
        tag: TagKind::Vorbis,
        items,
    }))
}

#[test]
fn reopen_preserves_raw_paths_unsigned_values_and_ordered_tags() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let root = store
        .add_root(
            MY_LIBRARY,
            &dir.path().join(OsString::from_vec(b"Music\xff".to_vec())),
        )
        .unwrap();
    let path = PathBuf::from(OsString::from_vec(b"Track\xfe.flac".to_vec()));
    let ids = store
        .insert_files(root.id, std::slice::from_ref(&path))
        .unwrap();
    let content = readable(Fields::from([
        (
            Field::Artist,
            vec!["Zed".into(), "Anna".into(), "Zed".into()],
        ),
        (Field::Title, vec!["Title".into()]),
    ]));
    store
        .apply(&[Update::Read {
            id: ids[0],
            stamp: STAMP,
            content: content.clone(),
        }])
        .unwrap();
    drop(store);

    let conn = Connection::open(&db).unwrap();
    assert_eq!(
        conn.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        3
    );
    assert_eq!(
        conn.pragma_query_value(None, "journal_mode", |row| row.get::<_, String>(0))
            .unwrap(),
        "wal"
    );
    // An item no field uses is kept, as a custom tag may name it later.
    conn.execute(
        "INSERT INTO items VALUES (?1, 'MYRATING', 0, 'Five')",
        [ids[0].0],
    )
    .unwrap();
    drop(conn);
    let Content::Readable(mut info) = content else {
        unreachable!()
    };
    info.items.push("MYRATING", "Five");
    let content = Content::Readable(info);

    let store = Store::open(&db).unwrap();
    assert_eq!(store.roots().unwrap(), std::slice::from_ref(&root));
    assert_eq!(
        store.entries().unwrap(),
        [Entry {
            id: ids[0],
            root: root.id,
            path,
            stamp: Some(STAMP),
            content,
            missing: false,
        }]
    );
}

#[test]
fn newer_schema_is_refused_without_modifying_database() {
    let dir = tempdir().unwrap();
    for journal in ["delete", "wal"] {
        let db = dir.path().join(format!("{journal}.db"));
        let conn = Connection::open(&db).unwrap();
        conn.pragma_update(None, "journal_mode", journal).unwrap();
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)
            .unwrap();
        conn.execute_batch("CREATE TABLE future (data TEXT); PRAGMA user_version = 4;")
            .unwrap();
        drop(conn);
        let wal = dir.path().join(format!("{journal}.db-wal"));
        let original_db = fs::read(&db).unwrap();
        let original_wal = fs::read(&wal).ok();
        assert_eq!(original_wal.is_some(), journal == "wal");

        let Err(error) = Store::open(&db) else {
            panic!("newer library schema was accepted");
        };
        assert!(matches!(error, Error::NewerSchema(4)));
        assert!(error.to_string().contains("version 4"));
        assert!(
            fs::read(&db).unwrap() == original_db,
            "{journal} database bytes changed"
        );
        assert!(fs::read(&wal).ok() == original_wal, "{journal} WAL changed");
    }
}

#[test]
fn roots_reject_overlap_and_removal_cascades_without_reusing_ids() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let base = dir.path().join("parent");
    let music = base.join("Music");
    fs::create_dir_all(&music).unwrap();
    let path = PathBuf::from("track.mp3");
    fs::write(music.join(&path), b"keep this file").unwrap();
    let root = store.add_root(MY_LIBRARY, &music.join(".")).unwrap();
    assert_eq!(root.path, music);
    assert_eq!(store.entries().unwrap(), []);
    assert!(store.add_root(MY_LIBRARY, &base.join("Music2")).is_ok());
    for candidate in [&music, &music.join("album"), &base] {
        let error = store.add_root(MY_LIBRARY, candidate).unwrap_err();
        assert!(matches!(&error, Error::OverlappingRoot(existing) if existing == &music));
        assert!(error.to_string().contains(music.to_str().unwrap()));
    }
    let id = store
        .insert_files(root.id, std::slice::from_ref(&path))
        .unwrap()[0];
    store
        .apply(&[Update::Read {
            id,
            stamp: STAMP,
            content: readable(Fields::from([(Field::Artist, vec!["Anna".into()])])),
        }])
        .unwrap();
    store.remove_root(root.id).unwrap();

    assert_eq!(store.entries().unwrap(), []);
    assert_eq!(fs::read(music.join(&path)).unwrap(), b"keep this file");
    let rows = Connection::open(&db)
        .unwrap()
        .query_row("SELECT count(*) FROM items", [], |row| row.get::<_, i64>(0))
        .unwrap();
    assert_eq!(rows, 0);

    let new_root = store.add_root(MY_LIBRARY, &music).unwrap();
    let new_id = store.insert_files(new_root.id, &[path]).unwrap()[0];
    assert_ne!(root.id, new_root.id);
    assert_ne!(id, new_id);
}

#[test]
fn entries_follow_natural_root_and_component_order() {
    let mut store = Store::open_in_memory().unwrap();
    let later = store.add_root(MY_LIBRARY, Path::new("/Music 10")).unwrap();
    let earlier = store.add_root(MY_LIBRARY, Path::new("/Music 2")).unwrap();
    let paths = ["Album 10/1.flac", "Album 2/10.flac", "Album 2/2.flac"].map(PathBuf::from);
    let ids = store.insert_files(earlier.id, &paths).unwrap();
    let last = store.insert_files(later.id, &["1.flac".into()]).unwrap()[0];

    assert_eq!(store.roots().unwrap(), [earlier, later]);
    assert_eq!(
        store
            .entries()
            .unwrap()
            .into_iter()
            .map(|entry| (entry.id, entry.path))
            .collect::<Vec<_>>(),
        [
            (ids[2], paths[2].clone()),
            (ids[1], paths[1].clone()),
            (ids[0], paths[0].clone()),
            (last, "1.flac".into()),
        ]
    );
}

#[test]
fn apply_replaces_reads_and_only_toggles_availability_for_missing_and_present() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let root = store.add_root(MY_LIBRARY, dir.path()).unwrap();
    let paths = ["1.flac".into(), "2.flac".into()];
    let ids = store.insert_files(root.id, &paths).unwrap();
    let id = ids[0];
    let full = readable(Fields::from([
        (Field::Title, vec!["Original".into()]),
        (Field::Artist, vec!["First".into(), "Second".into()]),
    ]));
    store
        .apply(&[
            Update::Read {
                id,
                stamp: STAMP,
                content: full.clone(),
            },
            Update::Missing(id),
        ])
        .unwrap();
    assert_eq!(store.insert_files(root.id, &paths).unwrap(), ids);
    let missing = &store.entries().unwrap()[0];
    assert!(missing.missing);
    assert_eq!(missing.stamp, Some(STAMP));
    assert_eq!(missing.content, full);

    store.apply(&[Update::Present(id)]).unwrap();
    let present = &store.entries().unwrap()[0];
    assert_eq!(
        *present,
        Entry {
            missing: false,
            ..missing.clone()
        }
    );

    let unknown = FileId(1000);
    let changed = readable(Fields::from([(Field::Artist, vec!["Only".into()])]));
    store
        .apply(&[
            Update::Missing(id),
            Update::Missing(unknown),
            Update::Present(unknown),
            Update::Read {
                id: unknown,
                stamp: STAMP,
                content: full,
            },
            Update::Read {
                id,
                stamp: STAMP,
                content: changed.clone(),
            },
        ])
        .unwrap();
    let entries = store.entries().unwrap();
    assert_eq!(entries.len(), 2);
    assert!(!entries[0].missing);
    assert_eq!(entries[0].content, changed);
    assert_eq!(entries[1].content, Content::Unread);
    assert_eq!(entries[1].stamp, None);

    let broken = Content::Unreadable {
        reason: "Damaged".into(),
        error: "broken file".into(),
    };
    store
        .apply(&[Update::Read {
            id,
            stamp: STAMP,
            content: broken.clone(),
        }])
        .unwrap();
    assert_eq!(store.entries().unwrap()[0].content, broken);
    let (format, tags) = Connection::open(&db)
        .unwrap()
        .query_row(
            "SELECT format, (SELECT count(*) FROM items WHERE file = ?1)
             FROM files WHERE id = ?1",
            params![id.0],
            |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, i64>(1)?)),
        )
        .unwrap();
    assert_eq!((format, tags), (None, 0));
}

#[test]
fn field_keys_round_trip_and_match_column_settings() {
    let keys = [
        "title",
        "artist",
        "album",
        "album-artist",
        "track-number",
        "track-total",
        "disc-number",
        "disc-total",
        "date",
        "genre",
        "composer",
        "comment",
        "title-sort",
        "artist-sort",
        "album-sort",
        "album-artist-sort",
        "composer-sort",
        "original-artist",
        "original-album",
        "original-date",
        "release-date",
        "conductor",
        "lyricist",
        "remixer",
        "label",
        "catalog-number",
        "barcode",
        "isrc",
        "bpm",
        "key",
        "mood",
        "grouping",
        "subtitle",
        "disc-subtitle",
        "copyright",
        "encoded-by",
    ];
    for (field, key) in Field::ALL.into_iter().zip(keys) {
        assert_eq!(field.key(), key);
        assert_eq!(Field::from_key(key), Some(field));
        assert_eq!(crate::folder::Column::Tag(field).key(), key);
    }
    assert_eq!(Field::from_key("unknown"), None);
}

/// The schema of the first index version, which stored field values.
const SCHEMA_1: &str = "
    CREATE TABLE roots (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        path BLOB NOT NULL UNIQUE
    );
    CREATE TABLE files (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        root INTEGER NOT NULL REFERENCES roots(id) ON DELETE CASCADE,
        path BLOB NOT NULL,
        missing INTEGER NOT NULL DEFAULT 0,
        size INTEGER,
        modified_ns INTEGER,
        device INTEGER,
        inode INTEGER,
        state INTEGER NOT NULL DEFAULT 0 CHECK (state IN (0, 1, 2)),
        error TEXT,
        format TEXT,
        duration_ms INTEGER,
        bitrate_kbps INTEGER,
        sample_rate INTEGER,
        channels INTEGER,
        info_size INTEGER,
        UNIQUE (root, path)
    );
    CREATE TABLE tags (
        file INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
        field TEXT NOT NULL,
        position INTEGER NOT NULL,
        value TEXT NOT NULL,
        PRIMARY KEY (file, field, position)
    ) WITHOUT ROWID;
    PRAGMA user_version = 1;
";

#[test]
fn an_index_of_the_first_version_keeps_its_files_and_reads_them_again() {
    let dir = tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    fixture("tone.flac", &music.join("tone.flac"));
    fixture("tone.mp3", &music.join("gone.mp3"));
    let db = dir.path().join("library.db");
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(SCHEMA_1).unwrap();
    conn.execute(
        "INSERT INTO roots (path) VALUES (?1)",
        [music.as_os_str().as_bytes()],
    )
    .unwrap();
    // One file read without trouble, one that failed and one that has since gone missing.
    conn.execute_batch(
        "INSERT INTO files (root, path, size, modified_ns, device, inode, state, format,
                            duration_ms, info_size)
         VALUES (1, CAST('tone.flac' AS BLOB), 1, 2, 3, 4, 1, 'FLAC', 1000, 1);
         INSERT INTO files (root, path, size, modified_ns, device, inode, state, error)
         VALUES (1, CAST('broken.flac' AS BLOB), 1, 2, 3, 4, 2, 'Bad');
         INSERT INTO files (root, path, missing, state, format, duration_ms, info_size)
         VALUES (1, CAST('lost.flac' AS BLOB), 1, 1, 'FLAC', 1000, 1);
         INSERT INTO tags VALUES (1, 'title', 0, 'Stale'), (3, 'title', 0, 'Lost');",
    )
    .unwrap();
    drop(conn);

    let mut store = Store::open(&db).unwrap();
    let roots = store.roots().unwrap();
    assert_eq!(roots[0].path, music);
    assert_eq!(store.libraries().unwrap(), [my_library()]);
    assert_eq!(roots[0].library, MY_LIBRARY);
    let entries = store.entries().unwrap();
    assert_eq!(
        entries
            .iter()
            .map(|entry| (entry.path.to_str().unwrap(), entry.missing, &entry.content))
            .collect::<Vec<_>>(),
        [
            ("broken.flac", false, &Content::Unread),
            ("lost.flac", true, &Content::Unread),
            ("tone.flac", false, &Content::Unread),
        ]
    );
    assert_eq!(store.custom_tags().unwrap(), Custom::default());
    let conn = Connection::open(&db).unwrap();
    assert_eq!(
        conn.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        3
    );
    assert!(
        conn.prepare("SELECT * FROM tags").is_err(),
        "the field values are dropped"
    );

    // The stamp of the read file would otherwise have let the refresh skip it.
    run_refresh(&mut store, &roots);
    let entries = store.entries().unwrap();
    let read = entries
        .iter()
        .find(|entry| entry.path == Path::new("tone.flac"))
        .unwrap();
    let Content::Readable(info) = &read.content else {
        panic!("the file was not read again");
    };
    assert_eq!(info.tag, TagKind::Vorbis);
    assert_eq!(
        info.fields(&Custom::default()),
        tags::read(&music.join("tone.flac"), &Custom::default())
            .unwrap()
            .fields
    );
    // Opening it again changes nothing.
    drop(store);
    assert_eq!(Store::open(&db).unwrap().entries().unwrap(), entries);
}

/// The index as version 2 created it.
const SCHEMA_2: &str = "
    CREATE TABLE roots (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        path BLOB NOT NULL UNIQUE
    );
    CREATE TABLE files (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        root INTEGER NOT NULL REFERENCES roots(id) ON DELETE CASCADE,
        path BLOB NOT NULL,
        missing INTEGER NOT NULL DEFAULT 0,
        size INTEGER,
        modified_ns INTEGER,
        device INTEGER,
        inode INTEGER,
        state INTEGER NOT NULL DEFAULT 0 CHECK (state IN (0, 1, 2)),
        error TEXT,
        format TEXT,
        duration_ms INTEGER,
        bitrate_kbps INTEGER,
        sample_rate INTEGER,
        channels INTEGER,
        info_size INTEGER,
        tag TEXT,
        UNIQUE (root, path)
    );
    CREATE TABLE items (
        file INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
        key TEXT NOT NULL,
        position INTEGER NOT NULL,
        value TEXT NOT NULL,
        PRIMARY KEY (file, key, position)
    ) WITHOUT ROWID;
    CREATE TABLE custom_tags (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL,
        id3 TEXT,
        vorbis TEXT,
        ape TEXT,
        mp4 TEXT,
        riff TEXT
    );
    PRAGMA user_version = 2;
";

/// An index of version 2 at `library.db` in `dir`, with the library folders `Music` and `More`
/// in it and a third one removed again, so that its ID is used up.
///
/// `Music` has a file whose stored title differs from the file on disk, so that reading it
/// again would show, and one that could not be read. `More` has a file that has gone missing.
fn index_of_version_2(dir: &Path) -> PathBuf {
    let music = dir.join("Music");
    let more = dir.join("More");
    for folder in [&music, &more] {
        fs::create_dir(folder).unwrap();
    }
    fixture("tone.flac", &music.join("tone.flac"));
    fs::write(music.join("broken.mp3"), b"not audio").unwrap();
    let db = dir.join("library.db");
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(SCHEMA_2).unwrap();
    for folder in [&music, &more, &dir.join("Removed")] {
        conn.execute(
            "INSERT INTO roots (path) VALUES (?1)",
            [folder.as_os_str().as_bytes()],
        )
        .unwrap();
    }
    conn.execute("DELETE FROM roots WHERE id = 3", []).unwrap();
    let stamp = Stamp::of(&music.join("tone.flac")).unwrap();
    conn.execute(
        "INSERT INTO files (root, path, size, modified_ns, device, inode, state, format,
                            duration_ms, info_size, tag)
         VALUES (1, CAST('tone.flac' AS BLOB), ?1, ?2, ?3, ?4, 1, 'FLAC', 1000, 1, 'vorbis')",
        params![
            i64::try_from(stamp.size).unwrap(),
            stamp.modified_ns,
            i64::from_ne_bytes(stamp.device.to_ne_bytes()),
            i64::from_ne_bytes(stamp.inode.to_ne_bytes()),
        ],
    )
    .unwrap();
    conn.execute_batch(
        "INSERT INTO files (root, path, size, modified_ns, device, inode, state, error)
         VALUES (1, CAST('broken.mp3' AS BLOB), 1, 2, 3, 4, 2, 'Bad');
         INSERT INTO files (root, path, missing, size, modified_ns, device, inode, state, format,
                            duration_ms, info_size, tag)
         VALUES (2, CAST('lost.flac' AS BLOB), 1, 1, 2, 3, 4, 1, 'FLAC', 1000, 1, 'vorbis');
         INSERT INTO items VALUES (1, 'TITLE', 0, 'Indexed'), (3, 'TITLE', 0, 'Lost');
         INSERT INTO custom_tags (name, vorbis) VALUES ('Occasion', 'OCCASION');",
    )
    .unwrap();
    db
}

/// Each file's name, whether it is missing, and its title or the outcome of its read.
fn titles(store: &Store) -> Vec<(String, bool, String)> {
    let entries = store.entries().unwrap();
    let titles = entries.iter().map(|entry| {
        let title = match &entry.content {
            Content::Readable(info) => info.field(Field::Title, &Custom::default()).join("; "),
            Content::Unread => "unread".to_owned(),
            Content::Unreadable { reason, error } => format!("{reason} | {error}"),
        };
        let name = entry.path.to_str().unwrap().to_owned();
        (name, entry.missing, title)
    });
    titles.collect()
}

/// Version 3 puts every library folder of a version 2 index into My Library and keeps what
/// was read. A read error stored without a short reason is its own reason until the next
/// refresh, which reads only that file.
#[test]
fn an_index_of_the_second_version_moves_its_folders_into_my_library() {
    let dir = tempdir().unwrap();
    let db = index_of_version_2(dir.path());
    let (music, more) = (dir.path().join("Music"), dir.path().join("More"));

    let mut store = Store::open(&db).unwrap();
    assert_eq!(store.libraries().unwrap(), [my_library()]);
    let roots = store.roots().unwrap();
    assert_eq!(
        roots,
        [
            Root {
                id: RootId(2),
                library: MY_LIBRARY,
                path: more.clone(),
            },
            Root {
                id: RootId(1),
                library: MY_LIBRARY,
                path: music.clone(),
            },
        ]
    );
    assert_eq!(store.custom_tags().unwrap().len(), 1);
    assert_eq!(
        titles(&store),
        [
            ("lost.flac".to_owned(), true, "Lost".to_owned()),
            ("broken.mp3".to_owned(), false, "Bad | Bad".to_owned()),
            ("tone.flac".to_owned(), false, "Indexed".to_owned()),
        ]
    );

    // The refresh reads only the file that had failed.
    let events = run_refresh(&mut store, &roots);
    let read: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::Read(batch) => Some(batch.len()),
            _ => None,
        })
        .collect();
    assert_eq!(read, [1]);
    assert_eq!(
        titles(&store),
        [
            ("lost.flac".to_owned(), true, "Lost".to_owned()),
            (
                "broken.mp3".to_owned(),
                false,
                "Not a recognized audio file | Cannot read audio metadata: no format could be \
                 determined from the provided file"
                    .to_owned()
            ),
            ("tone.flac".to_owned(), false, "Indexed".to_owned()),
        ]
    );
}

/// The folders table that the upgrade rebuilds keeps its links: no reference dangles, a
/// folder's ID is not used again, and removing a folder still removes its files. A new index
/// has the same schema.
#[test]
fn the_upgrade_to_the_third_version_keeps_references_and_used_ids() {
    let dir = tempdir().unwrap();
    let db = index_of_version_2(dir.path());
    let mut store = Store::open(&db).unwrap();
    let conn = Connection::open(&db).unwrap();
    assert_eq!(
        conn.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        3
    );
    let dangling = conn
        .prepare("PRAGMA foreign_key_check")
        .unwrap()
        .query_map([], |_| Ok(()))
        .unwrap()
        .count();
    assert_eq!(dangling, 0);
    let schema = |conn: &Connection| {
        conn.prepare("SELECT name, sql FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%'")
            .unwrap()
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })
            .unwrap()
            .collect::<rusqlite::Result<std::collections::BTreeSet<_>>>()
            .unwrap()
    };
    let new = dir.path().join("new.db");
    drop(Store::open(&new).unwrap());
    assert_eq!(schema(&conn), schema(&Connection::open(&new).unwrap()));
    drop(conn);
    let added = store
        .add_root(MY_LIBRARY, &dir.path().join("Later"))
        .unwrap();
    assert_eq!(added.id, RootId(4));
    store.remove_root(RootId(1)).unwrap();
    assert_eq!(
        titles(&store),
        [("lost.flac".to_owned(), true, "Lost".to_owned())]
    );
    // Opening it again changes nothing.
    drop(store);
    let store = Store::open(&db).unwrap();
    assert_eq!(store.libraries().unwrap(), [my_library()]);
    assert_eq!(store.roots().unwrap().len(), 2);
    assert_eq!(
        titles(&store),
        [("lost.flac".to_owned(), true, "Lost".to_owned())]
    );
}

fn my_library() -> Library {
    Library {
        id: MY_LIBRARY,
        name: "My Library".into(),
    }
}

/// Each library folder belongs to one library, and folders cannot overlap even across
/// libraries.
#[test]
fn library_folders_belong_to_one_library_and_never_overlap() {
    let mut store = Store::open_in_memory().unwrap();
    assert_eq!(store.libraries().unwrap(), [my_library()]);
    let second = store.add_library("Audiobooks").unwrap();
    assert_eq!(second.id, LibraryId(2));
    assert_eq!(
        store.libraries().unwrap(),
        [my_library(), second.clone()],
        "in the order they were created"
    );

    let music = store
        .add_root(MY_LIBRARY, Path::new("/media/Music"))
        .unwrap();
    let books = store
        .add_root(second.id, Path::new("/media/Books"))
        .unwrap();
    assert_eq!((music.library, books.library), (MY_LIBRARY, second.id));
    assert_eq!(store.roots().unwrap(), [books.clone(), music.clone()]);
    for (library, path) in [
        (second.id, "/media/Music"),
        (second.id, "/media/Music/Spoken"),
        (second.id, "/media"),
        (MY_LIBRARY, "/media/Books/Series"),
    ] {
        let error = store.add_root(library, Path::new(path)).unwrap_err();
        assert!(
            matches!(&error, Error::OverlappingRoot(existing)
                if *existing == music.path || *existing == books.path),
            "{path}: {error}"
        );
    }
    let error = store
        .add_root(LibraryId(9), Path::new("/else"))
        .unwrap_err();
    assert!(matches!(error, Error::UnknownLibrary), "{error}");
    assert_eq!(store.roots().unwrap().len(), 2);

    // Files stay with their folder, and so with its library.
    let ids = store
        .insert_files(books.id, &[PathBuf::from("a.mp3")])
        .unwrap();
    let entries = store.entries().unwrap();
    assert_eq!((entries[0].id, entries[0].root), (ids[0], books.id));
}

/// The schema ties a library to its folders, files and their values, which go with it. Its ID
/// is not used again, and other libraries and the custom tags stay.
#[test]
fn deleting_a_library_takes_its_folders_and_files_along() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    store.add_custom_tag(&Draft::named("Occasion")).unwrap();
    let second = store.add_library("Audiobooks").unwrap();
    for (library, path) in [(MY_LIBRARY, "/media/Music"), (second.id, "/media/Books")] {
        let root = store.add_root(library, Path::new(path)).unwrap();
        let ids = store
            .insert_files(root.id, &[PathBuf::from("a.flac")])
            .unwrap();
        let fields = Fields::from([(Field::Title, vec![path.to_owned()])]);
        store
            .apply(&[Update::Read {
                id: ids[0],
                stamp: STAMP,
                content: readable(fields),
            }])
            .unwrap();
    }

    // The app has no command for this yet.
    let conn = Connection::open(&db).unwrap();
    conn.pragma_update(None, "foreign_keys", true).unwrap();
    conn.execute("DELETE FROM libraries WHERE id = ?1", [second.id.0])
        .unwrap();
    assert_eq!(store.libraries().unwrap(), [my_library()]);
    assert_eq!(store.roots().unwrap().len(), 1);
    assert_eq!(
        titles(&store),
        [("a.flac".to_owned(), false, "/media/Music".to_owned())]
    );
    let items = "SELECT count(*) FROM items";
    let items: i64 = conn.query_row(items, [], |row| row.get(0)).unwrap();
    assert_eq!(items, 1);
    assert_eq!(store.custom_tags().unwrap().len(), 1);
    assert_eq!(store.add_library("Later").unwrap().id, LibraryId(3));
}

/// A refresh stores a short reason and the full message for each file it cannot read, and a
/// missing file's reason says the refresh did not find it. The next refresh tries an unreadable
/// file again although its size and time are the same.
#[test]
fn refresh_gives_unreadable_and_missing_files_their_reasons() {
    let dir = tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    fixture("tone.flac", &music.join("gone.flac"));
    fixture("tone.flac", &music.join("locked.flac"));
    fixture("tone.flac", &music.join("unlocked.flac"));
    fs::write(music.join("unknown.mp3"), b"not audio").unwrap();
    let whole = fs::read(music.join("gone.flac")).unwrap();
    fs::write(music.join("cut.flac"), &whole[..whole.len() / 2]).unwrap();
    let [locked, unlocked] = ["locked.flac", "unlocked.flac"].map(|name| music.join(name));
    let permissions = fs::metadata(&locked).unwrap().permissions();
    for path in [&locked, &unlocked] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
    }
    // An administrator can read the files anyway.
    let denied = fs::File::open(&locked).is_err();

    let mut store = Store::open_in_memory().unwrap();
    let roots = [store.add_root(MY_LIBRARY, &music).unwrap()];
    run_refresh(&mut store, &roots);
    let failed = |store: &Store| {
        let entries = store.entries().unwrap().into_iter();
        let failed = entries.filter(|entry| matches!(entry.content, Content::Unreadable { .. }));
        failed.count()
    };
    assert_eq!(failed(&store), if denied { 4 } else { 2 });
    fs::set_permissions(&unlocked, permissions).unwrap();
    fs::remove_file(music.join("gone.flac")).unwrap();
    run_refresh(&mut store, &roots);
    assert_eq!(failed(&store), if denied { 3 } else { 2 });

    let entries = store.entries().unwrap();
    let problem = |name: &str| {
        let entry = entries.iter().find(|entry| entry.path == Path::new(name));
        entry.unwrap().problem()
    };
    assert_eq!(
        problem("unknown.mp3"),
        Some((
            "Not a recognized audio file",
            "Cannot read audio metadata: no format could be determined from the provided file"
        ))
    );
    let (reason, error) = problem("cut.flac").unwrap();
    assert_eq!(reason, "Damaged tags or audio data");
    assert!(error.contains(": "), "{error}");
    if denied {
        let (reason, error) = problem("locked.flac").unwrap();
        assert_eq!(reason, "Cannot access the file: permission denied");
        assert!(
            error.starts_with("Cannot access audio file: Permission denied"),
            "{error}"
        );
    }
    assert_eq!(problem("unlocked.flac"), None);
    assert_eq!(problem("gone.flac"), Some((MISSING, MISSING_DETAIL)));
    assert!(MISSING.contains("the last refresh did not find it"));

    // The list of problem files has each of them with its folder, reason and full message.
    let problems = Problems::new(&roots, &entries);
    let rows: Vec<_> = (0..problems.records())
        .map(|record| {
            let text = |field| problems.text(RecordId(record), FieldId(field)).into_owned();
            let entry = entries
                .iter()
                .find(|entry| entry.id == problems.file(RecordId(record)));
            assert_eq!(text(0), entry.unwrap().path.to_str().unwrap());
            assert_eq!(text(1), "Music");
            let folder = problems.detail(RecordId(record), FieldId(1)).unwrap();
            assert_eq!(folder, music.to_str().unwrap());
            assert_eq!(problems.detail(RecordId(record), FieldId(0)), None);
            let detail = problems.detail(RecordId(record), FieldId(2)).unwrap();
            assert_eq!(entry.unwrap().problem(), Some((text(2).as_str(), &*detail)));
            text(0)
        })
        .collect();
    let expected: &[&str] = if denied {
        &["cut.flac", "gone.flac", "locked.flac", "unknown.mp3"]
    } else {
        &["cut.flac", "gone.flac", "unknown.mp3"]
    };
    assert_eq!(rows, expected);
    assert_eq!(
        (0..3)
            .map(|field| problems.title(FieldId(field)))
            .collect::<Vec<_>>(),
        ["File name", "Folder", "Reason"]
    );
}

#[test]
fn custom_tags_are_checked_stored_and_keep_their_identity() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    assert!(store.custom_tags().unwrap().is_empty());

    let rating = store.add_custom_tag(&Draft::named("My Rating")).unwrap();
    assert_eq!(rating.name, "My Rating");
    assert_eq!(rating.location(Location::Id3), Some("TXXX:My Rating"));
    assert_eq!(rating.location(Location::Vorbis), Some("MY RATING"));
    assert_eq!(rating.location(Location::Riff), None);
    let mood = store.add_custom_tag(&Draft::named("Occasion")).unwrap();
    assert_ne!(mood.id, rating.id);

    // Another connection sees the definitions, and its own are checked against them.
    let mut other = Store::open(&db).unwrap();
    assert_eq!(
        other.custom_tags().unwrap().iter().collect::<Vec<_>>(),
        [&rating, &mood]
    );
    for draft in [
        Draft::named("my rating"),
        Draft::named("Title"),
        Draft {
            name: "Stars".into(),
            locations: [
                String::new(),
                "MY RATING".into(),
                String::new(),
                String::new(),
                String::new(),
            ],
        },
        Draft {
            name: "Stars".into(),
            locations: [
                String::new(),
                "ARTIST".into(),
                String::new(),
                String::new(),
                String::new(),
            ],
        },
        Draft {
            name: "Stars".into(),
            locations: Default::default(),
        },
    ] {
        assert!(
            matches!(
                other.add_custom_tag(&draft),
                Err(Error::InvalidCustomTag(_))
            ),
            "{draft:?} was accepted"
        );
    }
    assert_eq!(other.custom_tags().unwrap().len(), 2);

    // A rename keeps the identity, and with it the column key.
    let mut draft = rating.draft();
    draft.name = "Stars".into();
    draft.locations[Location::Riff as usize] = "irtg".into();
    let renamed = other.update_custom_tag(rating.id, &draft).unwrap();
    assert_eq!(renamed.id, rating.id);
    assert_eq!(renamed.location(Location::Riff), Some("IRTG"));
    assert_eq!(
        Field::Custom(renamed.id).key(),
        Field::Custom(rating.id).key()
    );
    assert_eq!(store.custom_tags().unwrap().get(rating.id), Some(&renamed));

    store.remove_custom_tag(mood.id).unwrap();
    assert!(matches!(
        other.update_custom_tag(mood.id, &mood.draft()),
        Err(Error::UnknownCustomTag)
    ));
    // The freed name and locations can be used again, under a new identity.
    let again = other.add_custom_tag(&Draft::named("Occasion")).unwrap();
    assert!(again.id > mood.id);
    drop((store, other));
    assert_eq!(
        Store::open(&db)
            .unwrap()
            .custom_tags()
            .unwrap()
            .iter()
            .collect::<Vec<_>>(),
        [&renamed, &again]
    );
}

#[test]
fn a_custom_tag_shows_indexed_values_without_another_read() {
    let dir = tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let flac = music.join("tone.flac");
    let mp3 = music.join("tone.mp3");
    fixture("tone.flac", &flac);
    fixture("tone.mp3", &mp3);
    // Written while a definition existed, as by another program.
    let writing: Custom = [CustomTag {
        id: CustomId(1),
        name: "Written".into(),
        locations: [
            Some("TXXX:Occasion".into()),
            Some("OCCASION".into()),
            None,
            None,
            None,
        ],
    }]
    .into_iter()
    .collect();
    let value = Fields::from([(Field::Custom(CustomId(1)), vec!["Party".into()])]);
    tags::write(&flac, &value, &writing).unwrap();
    tags::write(&mp3, &value, &writing).unwrap();

    let mut store = Store::open(&dir.path().join("library.db")).unwrap();
    let root = store.add_root(MY_LIBRARY, &music).unwrap();
    let roots = [root];
    run_refresh(&mut store, &roots);
    let entries = store.entries().unwrap();
    let mut files = Files::new(
        &roots,
        entries.iter().cloned().map(Rc::new),
        store.custom_tags().unwrap(),
    );
    assert_eq!(files.fields(), COLUMNS.len());

    // Defining the tag after the read shows the values the index already holds.
    let occasion = store.add_custom_tag(&Draft::named("Occasion")).unwrap();
    let mapping = files.set_custom(&store.custom_tags().unwrap());
    assert_eq!(mapping.len(), COLUMNS.len());
    assert!(
        mapping
            .iter()
            .enumerate()
            .all(|(from, &to)| to == Some(FieldId(from)))
    );
    let field = FieldId(COLUMNS.len());
    assert_eq!(files.fields(), COLUMNS.len() + 1);
    assert_eq!(files.title(field), "Occasion");
    assert_eq!(
        files.field_key(field).unwrap(),
        format!("custom-{}", occasion.id.0)
    );
    assert!(files.shown_by_default(field));
    for record in [0, 1] {
        assert_eq!(files.text(RecordId(record), field), "Party");
    }

    // Changing where it is stored follows at once too, and the key stays.
    let mut draft = occasion.draft();
    draft.name = "Event".into();
    draft.locations[Location::Vorbis as usize] = "EVENT".into();
    store.update_custom_tag(occasion.id, &draft).unwrap();
    let kept = files.set_custom(&store.custom_tags().unwrap());
    assert_eq!(kept.last(), Some(&Some(field)), "the column stays in place");
    assert_eq!(files.title(field), "Event");
    assert_eq!(
        files.field_key(field).unwrap(),
        format!("custom-{}", occasion.id.0)
    );
    let texts: Vec<_> = [0, 1]
        .map(|record| files.text(RecordId(record), field).into_owned())
        .into();
    assert_eq!(texts, ["", "Party"], "only the MP3 file still has the item");

    // Removing it removes the column and leaves the files alone.
    store.remove_custom_tag(occasion.id).unwrap();
    let mapping = files.set_custom(&store.custom_tags().unwrap());
    assert_eq!(mapping.last(), Some(&None));
    assert_eq!(files.fields(), COLUMNS.len());
    assert_eq!(
        tags::read(&flac, &writing).unwrap().fields[&Field::Custom(CustomId(1))],
        ["Party"]
    );
}

fn fixture(name: &str, path: &Path) {
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name),
        path,
    )
    .unwrap();
}

fn threads() -> NonZeroUsize {
    NonZeroUsize::new(2).unwrap()
}

fn run_refresh(store: &mut Store, roots: &[Root]) -> Vec<Event> {
    let mut events = Vec::new();
    refresh(store, roots, threads(), &AtomicBool::new(false), |event| {
        events.push(event);
        true
    })
    .unwrap();
    events
}

fn assert_listing(events: &[Event], root: RootId, to_read: usize) -> &Listing {
    let [Event::Listed(listing), batches @ .., Event::Finished] = events else {
        panic!("expected listing, reads and completion, got {events:?}");
    };
    assert_eq!(listing.root, root);
    assert_eq!(listing.to_read, to_read);
    assert_eq!(
        batches
            .iter()
            .map(|batch| match batch {
                Event::Read(batch) => batch.len(),
                other => panic!("expected read batch, got {other:?}"),
            })
            .sum::<usize>(),
        to_read
    );
    listing
}

#[test]
fn refresh_persists_reads_then_only_rereads_changed_and_unreadable_files() {
    let dir = tempdir().unwrap();
    let music = dir.path().join("Music");
    let album = music.join("album");
    fs::create_dir_all(&album).unwrap();
    let flac = album.join("tone.flac");
    let mp3 = album.join("tone.mp3");
    fixture("tone.flac", &flac);
    fixture("tone.mp3", &mp3);
    fs::write(music.join("broken.mp3"), b"not audio").unwrap();

    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let root = store.add_root(MY_LIBRARY, &music).unwrap();
    let roots = [root.clone()];
    let events = run_refresh(&mut store, &roots);
    let listing = assert_listing(&events, root.id, 3);
    assert_eq!(listing.added.len(), 3);
    assert_eq!(listing.unlisted, 0);
    assert!(listing.added.iter().all(|entry| {
        entry.stamp.is_none() && !entry.missing && entry.content == Content::Unread
    }));

    let observer = Store::open(&db).unwrap();
    let entries = observer.entries().unwrap();
    assert_eq!(entries.len(), 3);
    for (entry, added) in entries.iter().zip(&listing.added) {
        assert_eq!((entry.id, &entry.path), (added.id, &added.path));
        let path = music.join(&entry.path);
        assert_eq!(entry.stamp, Some(Stamp::of(&path).unwrap()));
        if path.file_name().unwrap() == "broken.mp3" {
            assert_eq!(
                entry.problem(),
                Some((
                    "Not a recognized audio file",
                    "Cannot read audio metadata: no format could be determined from the \
                     provided file"
                ))
            );
        } else {
            let metadata = tags::read(&path, &Custom::default()).unwrap();
            let Content::Readable(info) = &entry.content else {
                panic!("fixture was unreadable");
            };
            assert_eq!(info.fields(&Custom::default()), metadata.fields);
            assert_eq!((info.tag, &info.items), (metadata.tag, &metadata.items));
            assert_eq!(info.size, metadata.size);
            assert_eq!(
                info.duration_ms,
                u64::try_from(metadata.properties.duration().as_millis()).unwrap()
            );
        }
    }

    let events = run_refresh(&mut store, &roots);
    assert_eq!(assert_listing(&events, root.id, 1).added, []);
    assert_eq!(observer.entries().unwrap(), entries);

    let title = vec!["A longer title for the edited FLAC file".into()];
    tags::write(
        &flac,
        &Fields::from([(Field::Title, title.clone())]),
        &Custom::default(),
    )
    .unwrap();
    let events = run_refresh(&mut store, &roots);
    assert_listing(&events, root.id, 2);
    let read: HashSet<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::Read(batch) => Some(batch.iter().map(|(id, ..)| *id)),
            _ => None,
        })
        .flatten()
        .collect();
    let broken = entries.iter().find(|entry| entry.problem().is_some());
    assert_eq!(read, HashSet::from([entries[0].id, broken.unwrap().id]));
    let edited = observer.entries().unwrap();
    assert_eq!(&edited[1..], &entries[1..]);
    let Content::Readable(info) = &edited[0].content else {
        panic!("edited FLAC was unreadable");
    };
    assert_eq!(info.field(Field::Title, &Custom::default()), title);
}

#[test]
fn refresh_preserves_last_reads_when_files_go_missing_or_scans_fail() {
    let dir = tempdir().unwrap();
    let music = dir.path().join("Music");
    let album = music.join("album");
    fs::create_dir_all(&album).unwrap();
    let path = album.join("track.flac");
    fixture("tone.flac", &path);

    let mut store = Store::open_in_memory().unwrap();
    let root = store.add_root(MY_LIBRARY, &music).unwrap();
    let roots = [root.clone()];
    assert_listing(&run_refresh(&mut store, &roots), root.id, 1);
    let entries = store.entries().unwrap();
    let id = entries[0].id;

    let held = dir.path().join("held.flac");
    fs::rename(&path, &held).unwrap();
    let events = run_refresh(&mut store, &roots);
    assert_eq!(assert_listing(&events, root.id, 0).missing, [id]);
    assert_eq!(
        store.entries().unwrap(),
        [Entry {
            missing: true,
            ..entries[0].clone()
        }]
    );

    fs::rename(&held, &path).unwrap();
    let events = run_refresh(&mut store, &roots);
    assert_eq!(assert_listing(&events, root.id, 0).present, [id]);
    assert_eq!(store.entries().unwrap(), entries);

    let permissions = fs::metadata(&album).unwrap().permissions();
    fs::set_permissions(&album, fs::Permissions::from_mode(0o000)).unwrap();
    let unreadable = fs::read_dir(&album).is_err();
    let events = run_refresh(&mut store, &roots);
    fs::set_permissions(&album, permissions).unwrap();
    if unreadable {
        let listing = assert_listing(&events, root.id, 0);
        assert_eq!(listing.unlisted, 1);
        assert_eq!(listing.missing, []);
        assert_eq!(store.entries().unwrap(), entries);
    }

    fs::rename(&music, dir.path().join("unmounted")).unwrap();
    let events = run_refresh(&mut store, &roots);
    assert!(matches!(
        &events[..],
        [Event::RootFailed { root: failed, error }, Event::Finished]
            if *failed == root.id && !error.is_empty()
    ));
    assert_eq!(store.entries().unwrap(), entries);
}

#[test]
fn refresh_honors_stop_before_start_and_callback_cancel_after_listing() {
    let dir = tempdir().unwrap();
    fixture("tone.flac", &dir.path().join("track.flac"));

    let mut store = Store::open_in_memory().unwrap();
    let roots = [store.add_root(MY_LIBRARY, dir.path()).unwrap()];
    let stop = AtomicBool::new(true);
    refresh(&mut store, &roots, threads(), &stop, |_| {
        panic!("emitted an event with stop already set")
    })
    .unwrap();
    assert_eq!(store.entries().unwrap(), []);

    stop.store(false, Ordering::Relaxed);
    let mut events = Vec::new();
    refresh(&mut store, &roots, threads(), &stop, |event| {
        events.push(event);
        false
    })
    .unwrap();
    assert!(matches!(&events[..], [Event::Listed(listing)] if listing.to_read == 1));
    let entries = store.entries().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].content, Content::Unread);
    assert_listing(&run_refresh(&mut store, &roots), roots[0].id, 1);
}

#[test]
fn refresh_cancellation_after_a_read_batch_leaves_remaining_files_unread() {
    let dir = tempdir().unwrap();
    for index in 0..257 {
        fixture("tone.mp3", &dir.path().join(format!("{index}.mp3")));
    }
    let mut store = Store::open_in_memory().unwrap();
    let roots = [store.add_root(MY_LIBRARY, dir.path()).unwrap()];
    let mut events = Vec::new();
    refresh(
        &mut store,
        &roots,
        threads(),
        &AtomicBool::new(false),
        |event| {
            let keep_going = matches!(event, Event::Listed(_));
            events.push(event);
            keep_going
        },
    )
    .unwrap();
    let [Event::Listed(listing), Event::Read(batch)] = &events[..] else {
        panic!("expected a listing and one read batch");
    };
    assert_eq!(listing.to_read, 257);
    assert!((1..=256).contains(&batch.len()));
    let entries = store.entries().unwrap();
    assert_eq!(
        entries.iter().filter(|entry| entry.stamp.is_some()).count(),
        batch.len()
    );
    assert_listing(
        &run_refresh(&mut store, &roots),
        roots[0].id,
        257 - batch.len(),
    );
}

#[test]
#[ignore = "manual timing on a 100,000-file index"]
fn loads_one_million_tag_values() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let root = store.add_root(MY_LIBRARY, dir.path()).unwrap();
    let paths: Vec<_> = (0..100_000)
        .rev()
        .map(|id| format!("Album {}/Track {}.flac", id / 20, id % 20).into())
        .collect();
    let ids = store.insert_files(root.id, &paths).unwrap();
    let content = readable(Fields::from([
        (
            Field::Artist,
            (0..8).map(|id| format!("Artist {id}")).collect(),
        ),
        (Field::Album, vec!["Album".into()]),
        (Field::Title, vec!["Track".into()]),
    ]));
    for chunk in ids.chunks(256) {
        let updates: Vec<_> = chunk
            .iter()
            .map(|id| Update::Read {
                id: *id,
                stamp: STAMP,
                content: content.clone(),
            })
            .collect();
        store.apply(&updates).unwrap();
    }
    drop(store);

    let store = Store::open(&db).unwrap();
    let start = Instant::now();
    let entries = store.entries().unwrap();
    eprintln!(
        "Loaded 100,000 files and 1,000,000 tag values in {:?}",
        start.elapsed()
    );
    assert_eq!(entries.len(), 100_000);
    for (entry, path) in entries.iter().zip(paths.iter().rev()) {
        assert_eq!(&entry.path, path);
        assert_eq!(entry.content, content);
    }
}

#[test]
fn reread_commits_new_values_and_marks_vanished_files_missing() {
    let dir = tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let kept = music.join("kept.flac");
    let gone = music.join("gone.flac");
    let control = music.join("control.flac");
    for path in [&kept, &gone, &control] {
        fixture("tone.flac", path);
    }
    let mut store = Store::open_in_memory().unwrap();
    let root = store.add_root(MY_LIBRARY, &music).unwrap();
    run_refresh(&mut store, std::slice::from_ref(&root));
    let entries = store.entries().unwrap();
    let id = |name: &str| {
        entries
            .iter()
            .find(|entry| entry.path == Path::new(name))
            .unwrap()
            .id
    };

    let title = vec!["Saved".to_owned()];
    tags::write(
        &kept,
        &Fields::from([(Field::Title, title.clone())]),
        &Custom::default(),
    )
    .unwrap();
    tags::write(
        &control,
        &Fields::from([(Field::Title, title.clone())]),
        &Custom::default(),
    )
    .unwrap();
    fs::remove_file(&gone).unwrap();
    let mut events = Vec::new();
    reread(
        &mut store,
        vec![(id("kept.flac"), kept.clone()), (id("gone.flac"), gone)],
        threads(),
        &AtomicBool::new(false),
        |event| {
            events.push(event);
            true
        },
    )
    .unwrap();
    let [Event::Missing(missing), Event::Read(batch)] = &events[..] else {
        panic!("expected the missing file, then one read batch, got {events:?}");
    };
    assert_eq!(missing, &[id("gone.flac")]);
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].0, id("kept.flac"));

    let after = store.entries().unwrap();
    let find = |name: &str| after.iter().find(|entry| entry.id == id(name)).unwrap();
    let Content::Readable(info) = &find("kept.flac").content else {
        panic!("reread file is readable");
    };
    assert_eq!(info.field(Field::Title, &Custom::default()), title);
    assert_eq!(find("kept.flac").stamp, Some(Stamp::of(&kept).unwrap()));
    assert!(find("gone.flac").missing);
    assert_eq!(find("gone.flac").content, entries[1].content);
    // A file that was not reread keeps its indexed values, even though it changed on disk.
    let original = entries.iter().find(|entry| entry.id == id("control.flac"));
    assert_eq!(Some(find("control.flac")), original);
}

#[test]
fn reread_leaves_files_of_an_unreadable_library_folder_alone() {
    let dir = tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let file = music.join("song.flac");
    fixture("tone.flac", &file);
    let mut store = Store::open_in_memory().unwrap();
    let root = store.add_root(MY_LIBRARY, &music).unwrap();
    run_refresh(&mut store, std::slice::from_ref(&root));
    let before = store.entries().unwrap();

    // The whole folder goes away, as when its drive is disconnected.
    fs::rename(&music, dir.path().join("Elsewhere")).unwrap();
    let mut events = Vec::new();
    reread(
        &mut store,
        vec![(before[0].id, file)],
        threads(),
        &AtomicBool::new(false),
        |event| {
            events.push(event);
            true
        },
    )
    .unwrap();
    let [Event::RootFailed { root: failed, .. }] = &events[..] else {
        panic!("expected only the folder failure, got {events:?}");
    };
    assert_eq!(*failed, root.id);
    assert_eq!(
        store.entries().unwrap(),
        before,
        "the file is not marked missing"
    );
}

fn entry(id: i64, root: RootId, path: &str, content: Content, missing: bool) -> Entry {
    Entry {
        id: FileId(id),
        root,
        path: path.into(),
        stamp: None,
        content,
        missing,
    }
}

#[test]
fn files_show_index_states_and_values() {
    use crate::folder::Column;

    let music = Root {
        id: RootId(1),
        library: MY_LIBRARY,
        path: "/media/Music".into(),
    };
    let other = Root {
        id: RootId(2),
        library: MY_LIBRARY,
        path: "/".into(),
    };
    let entries = [
        entry(
            1,
            music.id,
            "Artist/Album/01.flac",
            readable(Fields::from([(
                Field::Artist,
                vec!["A".into(), "B\0C".into()],
            )])),
            false,
        ),
        entry(2, music.id, "Artist/Album/02.flac", Content::Unread, false),
        entry(3, music.id, "Artist/03.flac", Content::Unread, false),
        entry(4, music.id, "04.flac", readable(Fields::new()), true),
        entry(5, other.id, "Album 10/x.mp3", Content::Unread, false),
        entry(6, other.id, "Album 9/y.mp3", Content::Unread, false),
    ];
    let field = |column| FieldId(COLUMNS.iter().position(|&c| c == column).unwrap());
    let roots = [music.clone(), other.clone()];
    let unknown = entry(7, RootId(9), "a.flac", Content::Unread, false);
    let files = Files::new(
        &roots,
        entries.iter().chain([&unknown]).cloned().map(Rc::new),
        Custom::default(),
    );
    let text = |record, column| files.text(RecordId(record), field(column)).into_owned();
    assert_eq!(
        files.records(),
        6,
        "a file of an unknown folder has no path"
    );
    assert_eq!(text(0, Column::FileName), "01.flac");
    assert_eq!(text(0, Column::Folder), "Music/Artist/Album");
    assert_eq!(text(0, Column::Tag(Field::Artist)), "A; B\u{2400}C");
    assert_eq!(text(0, Column::Format), "FLAC");
    assert_eq!(text(0, Column::Bitrate), "999 kbps");
    assert_eq!(text(0, Column::Status), "");
    assert_eq!(text(1, Column::Status), "Not read yet");
    assert_eq!(
        text(3, Column::Format),
        "FLAC",
        "a missing file keeps its values"
    );
    assert_eq!(text(3, Column::Folder), "Music");
    assert_eq!(text(4, Column::Folder), "/Album 10");
    assert_eq!(files.path(RecordId(4)), Path::new("/Album 10/x.mp3"));
    assert_eq!(files.record(FileId(3)), Some(RecordId(2)));
    assert_eq!(
        files.field_key(field(Column::Tag(Field::Title))).unwrap(),
        "title"
    );
    assert!(!files.editable(crate::grid::CellId {
        record: RecordId(0),
        field: field(Column::Tag(Field::Title)),
    }));

    let mut files = files;
    let mut changed = entries[1].clone();
    changed.missing = true;
    assert!(files.replace(Rc::new(changed)));
    assert_eq!(files.text(RecordId(1), field(Column::Status)), MISSING);
    assert!(!files.replace(Rc::new(entry(
        9,
        music.id,
        "new.flac",
        Content::Unread,
        false
    ))));
    let added = files.push(Rc::new(entry(
        9,
        music.id,
        "new.flac",
        Content::Unread,
        false,
    )));
    assert_eq!((added, files.records()), (Some(RecordId(6)), 7));
    assert_eq!(files.push(Rc::new(unknown.clone())), None);
    files.add_root(&Root {
        id: RootId(9),
        library: MY_LIBRARY,
        path: "/new".into(),
    });
    assert_eq!(files.push(Rc::new(unknown)), Some(RecordId(7)));
    assert_eq!(files.path(RecordId(7)), Path::new("/new/a.flac"));
}

/// Status shows the short reason of a problem, and its detail is the full message.
#[test]
fn status_details_the_full_message_behind_a_short_reason() {
    use crate::folder::Column;

    let music = Root {
        id: RootId(1),
        library: MY_LIBRARY,
        path: "/media/Music".into(),
    };
    let broken = Content::Unreadable {
        reason: "Damaged".into(),
        error: "Bad\0 frame".into(),
    };
    let entries = [
        entry(1, music.id, "01.flac", readable(Fields::new()), false),
        entry(2, music.id, "02.flac", Content::Unread, false),
        entry(3, music.id, "03.flac", broken.clone(), false),
        entry(4, music.id, "04.flac", readable(Fields::new()), true),
        entry(5, music.id, "05.flac", broken, true),
        entry(6, music.id, "06.flac", Content::Unread, true),
    ];
    let files = Files::new(
        &[music],
        entries.iter().cloned().map(Rc::new),
        Custom::default(),
    );
    let field = |column| FieldId(COLUMNS.iter().position(|&c| c == column).unwrap());
    let status = |record| {
        let text = files.text(RecordId(record), field(Column::Status));
        let detail = files.detail(RecordId(record), field(Column::Status));
        (text.into_owned(), detail.map(std::borrow::Cow::into_owned))
    };
    assert_eq!(status(0), (String::new(), None));
    assert_eq!(status(1), ("Not read yet".to_owned(), None));
    assert_eq!(
        status(2),
        ("Damaged".to_owned(), Some("Bad\u{2400} frame".to_owned()))
    );
    // A missing file says so, whatever its last read was.
    for record in 3..6 {
        assert_eq!(
            status(record),
            (MISSING.to_owned(), Some(MISSING_DETAIL.to_owned()))
        );
    }
    assert_eq!(files.detail(RecordId(2), field(Column::FileName)), None);
}

#[test]
fn scopes_and_folders_follow_libraries_and_paths_per_library_folder() {
    let music = Root {
        id: RootId(1),
        library: MY_LIBRARY,
        path: "/media/Music".into(),
    };
    let other = Root {
        id: RootId(2),
        library: LibraryId(2),
        path: "/".into(),
    };
    let entries = [
        entry(1, music.id, "Artist/Album/01.flac", Content::Unread, false),
        entry(2, music.id, "Artist/03.flac", Content::Unread, true),
        entry(3, music.id, "04.flac", Content::Unread, false),
        entry(4, other.id, "Album 10/x.mp3", Content::Unread, false),
        entry(5, other.id, "Album 9/y.mp3", Content::Unread, false),
    ];
    let roots = [music, other];
    let tree = folders(&roots, &entries);
    let names = |folders: &[Folder]| {
        folders
            .iter()
            .map(|folder| folder.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&tree), ["Music", "/"]);
    assert_eq!(names(&tree[0].children), ["Artist"]);
    assert_eq!(tree[0].children[0].path, Path::new("Artist"));
    assert_eq!(names(&tree[0].children[0].children), ["Album"]);
    assert_eq!(
        tree[0].children[0].children[0].path,
        Path::new("Artist/Album")
    );
    assert_eq!(names(&tree[1].children), ["Album 9", "Album 10"]);
    assert_eq!(tree[1].children[0].children, []);

    let shown = |scope: &Scope| {
        let listed = scope.filter(&roots);
        entries
            .iter()
            .filter(|entry| listed(entry))
            .map(|entry| entry.id.0)
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&Scope::Library(MY_LIBRARY)), [1, 2, 3]);
    assert_eq!(shown(&Scope::Library(LibraryId(2))), [4, 5]);
    assert_eq!(shown(&Scope::Library(LibraryId(3))), []);
    let folder = |path: &str, subfolders| Scope::Folder {
        root: roots[0].id,
        path: path.into(),
        subfolders,
    };
    assert_eq!(shown(&folder("", true)), [1, 2, 3]);
    assert_eq!(shown(&folder("", false)), [3]);
    assert_eq!(shown(&folder("Artist", true)), [1, 2]);
    assert_eq!(shown(&folder("Artist", false)), [2]);
    assert_eq!(shown(&folder("Artist/Album", false)), [1]);
    // A folder name that only shares a prefix is a different folder.
    assert_eq!(shown(&folder("Art", true)), []);
}
