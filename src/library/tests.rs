use std::{
    collections::HashSet,
    fs,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant, SystemTime},
};

use rusqlite::{Connection, config::DbConfig, params};
use tempfile::tempdir;

use super::*;
use crate::{
    folder::{COLUMNS, Column},
    grid::{FieldId, RecordId, Source},
    paths::to_bytes,
    tags::{
        self, Container, Custom, CustomId, CustomTag, DatePart, Field, Fields, Format, Id3Version,
        Kept, Location, NativeKey, TagKind, Tags, Use,
    },
    testing::{self, Locked, go_back, separate_musicians, slashes},
};
use std::rc::Rc;

mod before;
mod browse;
mod compact;
mod definitions;
mod deleted;
mod edited_songs;
mod kept;
mod kinds;
mod list;
mod live;
mod moves;
mod new_lists;
mod search;
mod songs;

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
            let custom = Custom::default();
            let mut keys = custom.keys(field);
            let key = keys.find(|key| key.location == Location::Vorbis);
            let key = key.expect("every tag has a field").name.clone();
            values.into_iter().map(move |value| (key.clone(), value))
        })
        .collect();
    Content::Readable(Arc::new(Info {
        format: Format::Flac,
        duration_ms: u64::MAX,
        bitrate_kbps: Some(999),
        sample_rate: Some(48_000),
        channels: Some(2),
        resolution: Some((1920, 1080)),
        size: u64::MAX - 10,
        tags: Tags::from_iter([(TagKind::Vorbis, items)]),
        sheet: None,
    }))
}

/// Vorbis comments with one more item.
fn with(tags: &Tags, key: &str, value: &str) -> Tags {
    let (kind, items) = tags.get(Location::Vorbis).unwrap();
    Tags::from_iter([(kind, items.with(key, value))])
}

#[test]
fn reopen_preserves_raw_paths_unsigned_values_and_ordered_tags() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let root = store
        .add_root(MY_LIBRARY, &dir.path().join(testing::name(b"Music\xff")))
        .unwrap();
    let path = PathBuf::from(testing::name(b"Track\xfe.flac"));
    let ids = store
        .insert_files(root.id, std::slice::from_ref(&path))
        .unwrap();
    let mut content = readable(Fields::from([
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
            content: &content,
        }])
        .unwrap();
    drop(store);

    let conn = Connection::open(&db).unwrap();
    assert_eq!(
        conn.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        20
    );
    // One new version is enough for all new formats of a release.
    assert_eq!(
        (Format::ALL.len(), Container::ALL.len()),
        (26, 12),
        "raise the version of the index, as an earlier build cannot read one with new formats"
    );
    assert_eq!(
        conn.pragma_query_value(None, "journal_mode", |row| row.get::<_, String>(0))
            .unwrap(),
        "wal"
    );
    // An item no field uses is kept, as a custom tag may name it later.
    conn.execute(
        "INSERT INTO items VALUES (?1, 'vorbis', 'MYRATING', 0, 'Five')",
        [ids[0].0],
    )
    .unwrap();
    drop(conn);
    let info = content.info_mut().unwrap();
    info.tags = with(&info.tags, "MYRATING", "Five");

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
            kept: Kept::default(),
            presence: Presence::Found,
            within: None,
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
        conn.execute_batch("CREATE TABLE future (data TEXT); PRAGMA user_version = 21;")
            .unwrap();
        drop(conn);
        let wal = dir.path().join(format!("{journal}.db-wal"));
        let original_db = fs::read(&db).unwrap();
        let original_wal = fs::read(&wal).ok();
        assert_eq!(original_wal.is_some(), journal == "wal");

        let Err(error) = Store::open(&db) else {
            panic!("newer library schema was accepted");
        };
        assert!(matches!(error, Error::NewerSchema(21)));
        assert!(error.to_string().contains("Update the app"));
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
    if cfg!(unix) {
        let cd = store.add_root(MY_LIBRARY, Path::new("/run/user/1000/gvfs/cdda:host=sr0"));
        assert!(matches!(cd, Err(Error::MusicCd)));
    }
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
            content: &readable(Fields::from([(Field::Artist, vec!["Anna".into()])])),
        }])
        .unwrap();
    store.remove_root(root.id, &[]).unwrap();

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
    let paths = [
        "Album 10/1.flac",
        "Album 2/10.flac",
        "Album 2/2.flac",
        "Album 2/1/1.flac",
        "Single.flac",
    ]
    .map(PathBuf::from);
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
        // The files of a folder come before those of its subfolders.
        [
            (ids[4], paths[4].clone()),
            (ids[2], paths[2].clone()),
            (ids[1], paths[1].clone()),
            (ids[3], paths[3].clone()),
            (ids[0], paths[0].clone()),
            (last, "1.flac".into()),
        ]
    );
}

#[test]
fn apply_replaces_reads_and_keeps_them_when_files_go() {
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
                content: &full,
            },
            Update::Presence(id, Presence::Missing),
        ])
        .unwrap();
    assert_eq!(store.insert_files(root.id, &paths).unwrap(), ids);
    let missing = &store.entries().unwrap()[0];
    assert_eq!(missing.presence, Presence::Missing);
    assert_eq!(missing.stamp, Some(STAMP));
    assert_eq!(missing.content, full);

    for presence in [Presence::Unreachable, Presence::Found] {
        store.apply(&[Update::Presence(id, presence)]).unwrap();
        let entry = &store.entries().unwrap()[0];
        assert_eq!(
            *entry,
            Entry {
                presence,
                ..missing.clone()
            }
        );
    }

    let unknown = FileId(1000);
    let changed = readable(Fields::from([(Field::Artist, vec!["Only".into()])]));
    store
        .apply(&[
            Update::Presence(id, Presence::Missing),
            Update::Presence(unknown, Presence::Missing),
            Update::Remove(unknown),
            Update::Read {
                id: unknown,
                stamp: STAMP,
                content: &full,
            },
            Update::Read {
                id,
                stamp: STAMP,
                content: &changed,
            },
        ])
        .unwrap();
    let entries = store.entries().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].presence, Presence::Found);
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
            content: &broken,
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
fn apply_forgets_removed_files_with_their_items() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let root = store.add_root(MY_LIBRARY, dir.path()).unwrap();
    let paths = ["1.flac".into(), "2.flac".into()];
    let ids = store.insert_files(root.id, &paths).unwrap();
    let content = readable(Fields::from([(Field::Title, vec!["Title".into()])]));
    let read = |id| Update::Read {
        id,
        stamp: STAMP,
        content: &content,
    };
    store.apply(&[read(ids[0]), read(ids[1])]).unwrap();
    let entries = store.entries().unwrap();
    store.apply(&[Update::Remove(ids[0])]).unwrap();
    assert_eq!(store.entries().unwrap(), &entries[1..]);
    let items = "SELECT count(*) FROM items";
    let conn = Connection::open(&db).unwrap();
    let items = conn.query_row(items, [], |row| row.get::<_, i64>(0));
    assert_eq!(items, Ok(1));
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
        "release-date",
        "genre",
        "composer",
        "comment",
        "title-sort",
        "artist-sort",
        "album-sort",
        "album-artist-sort",
        "composer-sort",
        "original-artist",
        "original-lyricist",
        "original-album",
        "original-date",
        "recording-date",
        "conductor",
        "performer",
        "ensemble",
        "lyricist",
        "writer",
        "arranger",
        "remixer",
        "dj-mixer",
        "mixer",
        "engineer",
        "producer",
        "label",
        "label-code",
        "catalog-number",
        "barcode",
        "medium",
        "release-type",
        "release-status",
        "release-country",
        "compilation",
        "isrc",
        "bpm",
        "key",
        "mood",
        "language",
        "grouping",
        "work",
        "movement-name",
        "movement-number",
        "movement-total",
        "subtitle",
        "version",
        "album-subtitle",
        "album-version",
        "disc-subtitle",
        "description",
        "keywords",
        "recording-location",
        "copyright",
        "recording-copyright",
        "license",
        "website",
        "contact",
        "encoded-by",
        "encoder",
        "original-file-name",
        "file-owner",
        "radio-station",
    ];
    for (field, key) in Field::ALL.into_iter().zip(keys) {
        assert_eq!(field.key(), key);
        assert_eq!(Field::from_key(key), Some(field));
        assert_eq!(Column::Tag(field).key(), key);
    }
    assert_eq!(Field::from_key("unknown"), None);
    for (date, part, key) in [
        (Field::ReleaseDate, DatePart::Month, "release-date-month"),
        (Field::RecordingDate, DatePart::Day, "recording-date-day"),
    ] {
        assert_eq!(Column::DatePart(date, part).key(), key);
    }
    let keys: HashSet<_> = COLUMNS.iter().map(|column| column.key()).collect();
    assert_eq!(keys.len(), COLUMNS.len());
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
    conn.execute("INSERT INTO roots (path) VALUES (?1)", [to_bytes(&music)])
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
            .map(|entry| {
                let missing = entry.presence == Presence::Missing;
                (entry.path.to_str().unwrap(), missing, &entry.content)
            })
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
        20
    );
    assert!(
        conn.prepare("SELECT * FROM tags").is_err(),
        "the field values are dropped"
    );

    // The stamp of the read file would otherwise have let the refresh skip it.
    run_refresh(&mut store);
    let entries = store.entries().unwrap();
    let read = entries
        .iter()
        .find(|entry| entry.path == Path::new("tone.flac"))
        .unwrap();
    let Content::Readable(info) = &read.content else {
        panic!("the file was not read again");
    };
    let metadata = tags::read(&music.join("tone.flac"), &Custom::default()).unwrap();
    assert_eq!(info.tags, metadata.tags);
    assert_eq!(info.in_file(&Custom::default()).fields(), metadata.fields);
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
        conn.execute("INSERT INTO roots (path) VALUES (?1)", [to_bytes(folder)])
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
         VALUES (1, CAST('broken.mp3' AS BLOB), 1, 2, (SELECT device FROM files), 4, 2, 'Bad');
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
            Content::Readable(info) => info
                .in_file(&Custom::default())
                .values(Field::Title)
                .join("; "),
            Content::Unread => "unread".to_owned(),
            Content::Unreadable { reason, error } => format!("{reason} | {error}"),
        };
        let name = entry.path.to_str().unwrap().to_owned();
        (name, entry.presence == Presence::Missing, title)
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

    // The refresh reads the file that had failed, and the other one as the index now has the items
    // of every kind of metadata.
    let events = run_refresh(&mut store);
    let read: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::Read(batch) => Some(batch.len()),
            _ => None,
        })
        .collect();
    assert_eq!(read.iter().sum::<usize>(), 2);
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
            ("tone.flac".to_owned(), false, String::new()),
        ]
    );
}

/// The folders table that the upgrade rebuilds keeps its links: no reference dangles, a
/// folder's ID is not used again, and removing a folder still removes its files. A new index
/// has the same schema.
#[test]
fn the_upgrade_from_the_second_version_keeps_references_and_used_ids() {
    let dir = tempdir().unwrap();
    let db = index_of_version_2(dir.path());
    let mut store = Store::open(&db).unwrap();
    let conn = Connection::open(&db).unwrap();
    assert_eq!(
        conn.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        20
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
    store.remove_root(RootId(1), &[]).unwrap();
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
    let second = store.name_library(None, "Audiobooks").unwrap();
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

#[test]
fn the_oldest_library_stays_even_if_the_original_one_is_gone() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let second = store.name_library(None, "Concerts").unwrap();
    let third = store.name_library(None, "Books").unwrap();
    let empty = HashSet::new();
    assert!(matches!(
        store.remove_library(MY_LIBRARY, &empty, &[]),
        Err(Error::FirstLibrary)
    ));
    // An earlier version could remove My Library.
    Connection::open(&db)
        .unwrap()
        .execute("DELETE FROM libraries WHERE id = 1", [])
        .unwrap();
    store.name_library(Some(second.id), "Music").unwrap();
    assert!(matches!(
        store.remove_library(second.id, &empty, &[]),
        Err(Error::FirstLibrary)
    ));
    assert!(store.remove_library(third.id, &empty, &[]).unwrap());
    assert_eq!(store.libraries().unwrap()[0].id, second.id);
}

/// The schema ties a library to its folders, files and their values, which go with it. Its ID
/// is not used again, and other libraries and the custom tags stay.
#[test]
fn deleting_a_library_takes_its_folders_and_files_along() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    definitions::define(&mut store, "Occasion");
    let second = store.name_library(None, "Audiobooks").unwrap();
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
                content: &readable(fields),
            }])
            .unwrap();
    }

    let roots = store
        .roots()
        .unwrap()
        .into_iter()
        .filter(|root| root.library == second.id)
        .map(|root| root.id)
        .collect();
    assert!(store.remove_library(second.id, &roots, &[]).unwrap());
    let conn = Connection::open(&db).unwrap();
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
    assert_eq!(store.name_library(None, "Later").unwrap().id, LibraryId(3));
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
    let [lock, unlock] = [&locked, &unlocked].map(|path| Locked::new(path));
    // Root can read the files anyway.
    let denied = lock.holds();

    let mut store = Store::open_in_memory().unwrap();
    store.add_root(MY_LIBRARY, &music).unwrap();
    run_refresh(&mut store);
    let failed = |store: &Store| {
        let entries = store.entries().unwrap().into_iter();
        let failed = entries.filter(|entry| matches!(entry.content, Content::Unreadable { .. }));
        failed.count()
    };
    assert_eq!(failed(&store), if denied { 4 } else { 2 });
    drop(unlock);
    fs::remove_file(music.join("gone.flac")).unwrap();
    run_refresh(&mut store);
    assert_eq!(failed(&store), if denied { 3 } else { 2 });

    let entries = store.entries().unwrap();
    let problem = |name: &str| {
        let entry = entries.iter().find(|entry| entry.path == Path::new(name));
        entry.unwrap().problem()
    };
    assert_eq!(
        problem("unknown.mp3"),
        Some((
            "Not a recognized audio file".into(),
            "Cannot read audio metadata: no format could be determined from the provided file"
                .into()
        ))
    );
    let (reason, error) = problem("cut.flac").unwrap();
    assert_eq!(reason, "Damaged tags or audio data");
    assert!(error.contains(": "), "{error}");
    if denied {
        let (reason, error) = problem("locked.flac").unwrap();
        assert_eq!(reason, "Cannot access the file: permission denied");
        let denied = fs::File::open(&locked).unwrap_err();
        assert_eq!(error, format!("Cannot access the file: {denied}"));
    }
    assert_eq!(problem("unlocked.flac"), None);
    assert_eq!(problem("gone.flac"), None, "a missing file is no problem");
    let gone = entries
        .iter()
        .find(|entry| entry.presence == Presence::Missing)
        .unwrap();
    assert_eq!(gone.path, Path::new("gone.flac"));
    assert_eq!(gone.note().as_deref(), Some(MISSING));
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

/// Refresh, and list no file before the end of the scan, however long that takes.
fn refresh(
    store: &mut Store,
    what: &Refresh,
    threads: NonZeroUsize,
    stop: &AtomicBool,
    emit: impl FnMut(Event) -> bool,
) -> Result<()> {
    let never = refresh::Pace {
        first: Duration::MAX,
        next: Duration::MAX,
        early: 0,
    };
    refresh::refresh_at(never, store, what, threads, stop, emit)
}

fn run_refresh(store: &mut Store) -> Vec<Event> {
    refresh_as(store, &Refresh::default())
}

fn refresh_as(store: &mut Store, what: &Refresh) -> Vec<Event> {
    let mut events = Vec::new();
    refresh(store, what, threads(), &AtomicBool::new(false), |event| {
        // This one depends on the time that it takes.
        if !matches!(event, Event::Looking(_)) {
            events.push(event);
        }
        true
    })
    .unwrap();
    events
}

/// The files that a refresh has forgotten.
fn forgotten(events: &[Event]) -> &[FileId] {
    let mut forgotten = events.iter().filter_map(|event| match event {
        Event::Forgotten(files) => Some(files),
        _ => None,
    });
    forgotten.next().map_or(&[], Vec::as_slice)
}

fn assert_listing(events: &[Event], root: RootId, to_read: usize) -> &Listing {
    let [Event::Listed(listing), batches @ .., Event::Finished] = events else {
        panic!("expected listing, reads and completion, got {events:?}");
    };
    let forgotten = usize::from(matches!(batches.last(), Some(Event::Forgotten(_))));
    let batches = &batches[..batches.len() - forgotten];
    assert_eq!(listing.root, root);
    assert_eq!(listing.to_read, to_read);
    assert_eq!(
        batches
            .iter()
            .map(|batch| match batch {
                Event::Read(batch) => batch.len(),
                // The values of an upgraded index can follow what is read.
                Event::Kept(_) => 0,
                other => panic!("expected read batch, got {other:?}"),
            })
            .sum::<usize>(),
        to_read
    );
    listing
}

/// In the upgrade tests only the video clips have a resolution.
fn formats(entries: &[Entry]) -> Vec<Format> {
    entries
        .iter()
        .map(|entry| {
            let info = entry.content.info().unwrap();
            assert_eq!(
                info.resolution.is_some(),
                matches!(info.format, Format::Video(_))
            );
            info.format
        })
        .collect()
}

/// Versions before the ninth had videos that are named like songs as songs.
#[test]
fn an_upgrade_finds_the_videos_among_the_songs() {
    let dir = tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    fixture("../videos/video.mp4", &music.join("clip.m4a"));
    fixture("tone.m4a", &music.join("song.m4a"));
    fixture("tone.flac", &music.join("tone.flac"));
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let root = store.add_root(MY_LIBRARY, &music).unwrap();
    assert_listing(&run_refresh(&mut store), root.id, 3);
    let expected = store.entries().unwrap();
    assert_eq!(
        formats(&expected),
        [Format::Video(Container::Mp4), Format::M4a, Format::Flac]
    );
    drop(store);

    let conn = Connection::open(&db).unwrap();
    conn.execute(
        "UPDATE files SET format = 'm4a' WHERE format = 'mp4-video'",
        [],
    )
    .unwrap();
    go_back(&conn, 8);
    drop(conn);
    let mut store = Store::open(&db).unwrap();
    assert_eq!(
        formats(&store.entries().unwrap()),
        [Format::M4a, Format::M4a, Format::Flac]
    );
    assert_listing(&run_refresh(&mut store), root.id, 2);
    assert_eq!(store.entries().unwrap(), expected);
    assert_listing(&run_refresh(&mut store), root.id, 0);
}

#[test]
fn an_upgrade_reads_the_tags_and_streams_of_windows_media_once() {
    let dir = tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    fixture("../videos/video.wmv", &music.join("clip.wmv"));
    fixture("tone.wma", &music.join("song.asf"));
    fixture("tone.flac", &music.join("tone.flac"));
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let root = store.add_root(MY_LIBRARY, &music).unwrap();
    assert_listing(&run_refresh(&mut store), root.id, 3);
    let expected = store.entries().unwrap();
    assert_eq!(
        formats(&expected),
        [Format::Video(Container::Asf), Format::Wma, Format::Flac]
    );
    drop(store);

    let conn = Connection::open(&db).unwrap();
    conn.execute("UPDATE files SET format = 'asf' WHERE format = 'wma'", [])
        .unwrap();
    go_back(&conn, 13);
    drop(conn);
    let mut store = Store::open(&db).unwrap();
    assert_listing(&run_refresh(&mut store), root.id, 2);
    assert_eq!(store.entries().unwrap(), expected);
    assert_listing(&run_refresh(&mut store), root.id, 0);
}

/// Before version 18, each musician was under the instrument, and no tag could have them.
#[test]
fn an_upgrade_shows_the_musicians_and_reads_their_order() {
    let dir = tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let custom = Custom::default();
    for name in ["kept.mp3", "list.mp3"] {
        let path = music.join(name);
        fixture("tone.mp3", &path);
        let mut alone = Custom::default();
        let list = NativeKey::new(Location::Id3, "TMCL");
        alone.choose(Field::Performer, Some(vec![list]));
        let values = ["Tom Reed (piano)", "Nora Vale (bass)"].map(str::to_owned);
        let edits = Fields::from([(Field::Performer, values.into())]);
        tags::write(&path, &edits, &alone).unwrap();
    }
    fixture("tone.flac", &music.join("tone.flac"));
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let root = store.add_root(MY_LIBRARY, &music).unwrap();
    assert_listing(&run_refresh(&mut store), root.id, 3);
    let mut expected = store.entries().unwrap();
    let performers = |store: &Store, file: usize| {
        let entries = store.entries().unwrap();
        let entry = &entries[file];
        let in_file = entry.content.info().unwrap().in_file(&custom);
        let in_file = in_file.values(Field::Performer);
        let kept = entry.kept.values(Field::Performer, &in_file);
        kept.map_or_else(|| in_file.join("; "), |kept| kept.join("; "))
    };
    drop(store);

    let conn = Connection::open(&db).unwrap();
    let keep =
        "INSERT INTO kept (file, field, in_file, position, value) VALUES (?1, ?2, 0, 0, 'Ann')";
    conn.execute(keep, params![expected[0].id.0, Field::Performer.key()])
        .unwrap();
    separate_musicians(&conn, &[("bass", "Nora Vale"), ("piano", "Tom Reed")]);
    go_back(&conn, 17);
    drop(conn);
    let mut store = Store::open(&db).unwrap();
    // The library keeps the value that it had for a file.
    assert_eq!(performers(&store, 0), "Ann");
    assert_eq!(performers(&store, 1), "Nora Vale (bass); Tom Reed (piano)");
    let events = run_refresh(&mut store);
    assert_listing(&events, root.id, 2);
    // Whoever shows the library hears about its own values together with the order in the file.
    let kept = events.iter().filter_map(|event| match event {
        Event::Kept(files) => Some(files),
        _ => None,
    });
    let kept: Vec<_> = kept.flatten().collect();
    let [(file, kept)] = kept[..] else {
        panic!("{kept:?}");
    };
    assert_eq!(*file, expected[0].id);
    let known = &kept.get(Field::Performer).unwrap().in_file;
    assert_eq!(known, &["Tom Reed (piano)", "Nora Vale (bass)"]);
    assert_eq!(performers(&store, 0), "Ann");
    assert_eq!(performers(&store, 1), "Tom Reed (piano); Nora Vale (bass)");
    let mut after = store.entries().unwrap();
    for entry in [&mut expected[0], &mut after[0]] {
        entry.kept = Kept::default();
    }
    assert_eq!(after, expected);
    assert_listing(&run_refresh(&mut store), root.id, 0);
}

#[test]
fn an_upgrade_reads_files_with_chapters_once() {
    let dir = tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    fixture("../../src/tags/tests/chapters.m4b", &music.join("book.m4b"));
    fixture("tone.flac", &music.join("tone.flac"));
    fixture("tone.mp3", &music.join("tone.mp3"));
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let root = store.add_root(MY_LIBRARY, &music).unwrap();
    assert_listing(&run_refresh(&mut store), root.id, 3);
    let expected = store.entries().unwrap();
    assert_eq!(expected[0].songs(&Custom::default()).len(), 2);
    drop(store);

    // Version 16 had nothing of those in an M4A file, and only a note of those in an ID3 tag.
    let conn = Connection::open(&db).unwrap();
    let old = "DELETE FROM items WHERE metadata = 'chapters';
        INSERT INTO items (file, metadata, key, position, value)
        SELECT id, 'id3', 'CHAP', 0, CAST('Binary data' AS BLOB) FROM files WHERE format = 'mp3';";
    conn.execute_batch(old).unwrap();
    go_back(&conn, 16);
    drop(conn);
    let mut store = Store::open(&db).unwrap();
    assert_eq!(
        store.entries().unwrap()[0].songs(&Custom::default()).len(),
        0
    );
    assert_listing(&run_refresh(&mut store), root.id, 2);
    assert_eq!(store.entries().unwrap(), expected);
    assert_listing(&run_refresh(&mut store), root.id, 0);
}

#[test]
fn a_refresh_reads_a_file_again_if_the_sheet_beside_it_changed() {
    let dir = tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir_all(music.join("Live")).unwrap();
    fixture("tone.flac", &music.join("Live/Set.flac"));
    fixture("tone.flac", &music.join("Live/Other.flac"));
    fixture("tone.flac", &music.join("Single.flac"));
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let root = store.add_root(MY_LIBRARY, &music).unwrap();
    assert_listing(&run_refresh(&mut store), root.id, 3);
    let sheets = |store: &Store| {
        let entries = store.entries().unwrap();
        let sheet = |entry: &Entry| entry.content.info()?.sheet.as_deref()?.text.clone();
        entries.iter().filter_map(sheet).collect::<Vec<_>>()
    };
    assert_eq!(sheets(&store).len(), 0);

    let path = music.join("Live/Set.cue");
    let text = |title: &str| {
        format!(
            "FILE \"Set.wav\" WAVE\nTRACK 01 AUDIO\nTITLE \"{title}\"\nINDEX 01 00:00:00\n\
             TRACK 02 AUDIO\nINDEX 01 00:00:20\n"
        )
    };
    for title in ["One", "Another"] {
        fs::write(&path, text(title)).unwrap();
        assert_listing(&run_refresh(&mut store), root.id, 1);
        assert_eq!(sheets(&store), [text(title).into()]);
        assert_listing(&run_refresh(&mut store), root.id, 0);
    }
    // One that is of no use is not looked at each time either.
    fs::write(&path, "FILE a.wav WAVE\nFILE b.wav WAVE\n").unwrap();
    assert_listing(&run_refresh(&mut store), root.id, 1);
    assert_eq!(sheets(&store).len(), 0);
    assert_listing(&run_refresh(&mut store), root.id, 0);
    fs::remove_file(&path).unwrap();
    assert_listing(&run_refresh(&mut store), root.id, 1);
    assert_listing(&run_refresh(&mut store), root.id, 0);

    // An older index knows of no sheets.
    drop(store);
    fs::write(&path, text("One")).unwrap();
    let conn = Connection::open(&db).unwrap();
    go_back(&conn, 15);
    drop(conn);
    let mut store = Store::open(&db).unwrap();
    assert_listing(&run_refresh(&mut store), root.id, 1);
    assert_eq!(sheets(&store), [text("One").into()]);
}

/// What is in a file tells whether it is a recording or source code, but only once.
#[test]
fn a_refresh_does_not_open_recordings_that_have_not_changed() {
    let dir = tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir_all(music.join("Concerts")).unwrap();
    let path = music.join("Concerts/recording.ts");
    fixture("../videos/video.ts", &path);
    let mut store = Store::open(&dir.path().join("library.db")).unwrap();
    let root = store.add_root(MY_LIBRARY, &music).unwrap();
    assert_listing(&run_refresh(&mut store), root.id, 1);

    // Something else in it goes unnoticed if its size and time are the same.
    let known = fs::metadata(&path).unwrap();
    let length = known.len().try_into().unwrap();
    fs::write(&path, vec![b' '; length]).unwrap();
    let file = fs::File::options().append(true).open(&path).unwrap();
    file.set_modified(known.modified().unwrap()).unwrap();
    let presence = |store: &Store| store.entries().unwrap()[0].presence;
    assert_listing(&run_refresh(&mut store), root.id, 0);
    assert_eq!(presence(&store), Presence::Found);
    let subfolder = Refresh {
        folders: Some(vec![(root.id, "Concerts".into())]),
        ..Refresh::default()
    };
    assert_listing(&refresh_as(&mut store, &subfolder), root.id, 0);
    assert_eq!(presence(&store), Presence::Found);

    file.set_modified(SystemTime::now()).unwrap();
    assert_listing(&run_refresh(&mut store), root.id, 0);
    assert_eq!(presence(&store), Presence::Missing);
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
    let events = run_refresh(&mut store);
    let listing = assert_listing(&events, root.id, 3);
    assert_eq!(listing.added.len(), 3);
    assert!(listing.unlisted.is_empty());
    assert!(listing.added.iter().all(|entry| {
        entry.stamp.is_none()
            && entry.presence == Presence::Found
            && entry.content == Content::Unread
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
                    "Not a recognized audio file".into(),
                    "Cannot read audio metadata: no format could be determined from the \
                     provided file"
                        .into()
                ))
            );
        } else {
            let metadata = tags::read(&path, &Custom::default()).unwrap();
            let Content::Readable(info) = &entry.content else {
                panic!("fixture was unreadable");
            };
            let custom = Custom::default();
            assert_eq!(info.in_file(&custom).fields(), metadata.fields);
            assert_eq!((info.format, &info.tags), (metadata.format, &metadata.tags));
            assert_eq!(info.size, metadata.version.size);
            assert_eq!(
                info.duration_ms,
                u64::try_from(metadata.properties.duration().as_millis()).unwrap()
            );
        }
    }

    let events = run_refresh(&mut store);
    assert_eq!(assert_listing(&events, root.id, 1).added, []);
    assert_eq!(observer.entries().unwrap(), entries);

    let title = vec!["A longer title for the edited FLAC file".into()];
    tags::write(
        &flac,
        &Fields::from([(Field::Title, title.clone())]),
        &Custom::default(),
    )
    .unwrap();
    let events = run_refresh(&mut store);
    assert_listing(&events, root.id, 2);
    let read: HashSet<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::Read(batch) => Some(batch.iter().map(|(id, ..)| *id)),
            _ => None,
        })
        .flatten()
        .collect();
    // The broken file is the first one, before those of the subfolder.
    assert!(entries[0].problem().is_some());
    assert_eq!(read, HashSet::from([entries[0].id, entries[1].id]));
    let edited = observer.entries().unwrap();
    assert_eq!((&edited[0], &edited[2]), (&entries[0], &entries[2]));
    let Content::Readable(info) = &edited[1].content else {
        panic!("edited FLAC was unreadable");
    };
    assert_eq!(info.in_file(&Custom::default()).values(Field::Title), title);
}

/// Files that go away keep their last reads, and so do files in folders that cannot be read. A
/// refresh that removes forgets only the former.
#[test]
fn refresh_tells_missing_files_from_unreachable_ones() {
    let dir = tempdir().unwrap();
    let music = dir.path().join("Music");
    let album = music.join("album");
    fs::create_dir_all(&album).unwrap();
    let path = album.join("track.flac");
    fixture("tone.flac", &path);
    fixture("tone.flac", &music.join("kept.flac"));

    let mut store = Store::open_in_memory().unwrap();
    let root = store.add_root(MY_LIBRARY, &music).unwrap();
    assert_listing(&run_refresh(&mut store), root.id, 2);
    let entries = store.entries().unwrap();
    let [kept, id] = [entries[0].id, entries[1].id];
    let marked = |presences: [Presence; 2]| {
        let mut entries = entries.clone();
        for (entry, presence) in entries.iter_mut().zip(presences) {
            entry.presence = presence;
        }
        entries
    };
    let removing = Refresh {
        remove_missing: true,
        ..Refresh::default()
    };

    let held = dir.path().join("held.flac");
    fs::rename(&path, &held).unwrap();
    let events = run_refresh(&mut store);
    let listing = assert_listing(&events, root.id, 0);
    assert_eq!(listing.changed, [(id, Presence::Missing)]);
    let missing = marked([Presence::Found, Presence::Missing]);
    assert_eq!(store.entries().unwrap(), missing);

    // While the folder cannot be read, the file is still known to be missing.
    let lock = Locked::new(&album);
    let unreadable = lock.holds();
    if unreadable {
        let events = refresh_as(&mut store, &removing);
        let listing = assert_listing(&events, root.id, 0);
        assert!(listing.changed.is_empty() && forgotten(&events).is_empty());
        assert_eq!(store.entries().unwrap(), missing);
    }
    drop(lock);

    fs::rename(&held, &path).unwrap();
    let events = run_refresh(&mut store);
    let listing = assert_listing(&events, root.id, 0);
    assert_eq!(listing.changed, [(id, Presence::Found)]);
    assert_eq!(store.entries().unwrap(), entries);

    if unreadable {
        let lock = Locked::new(&album);
        let events = refresh_as(&mut store, &removing);
        drop(lock);
        let listing = assert_listing(&events, root.id, 0);
        let [(path, error)] = &listing.unlisted[..] else {
            panic!("one folder could not be listed");
        };
        assert_eq!(path, Path::new("album"));
        assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
        assert_eq!(listing.changed, [(id, Presence::Unreachable)]);
        assert_eq!(forgotten(&events), []);
        assert_eq!(
            store.entries().unwrap(),
            marked([Presence::Found, Presence::Unreachable])
        );
    }

    // The whole library folder goes, then an empty one is in its place, as where a drive is
    // mounted.
    let away = dir.path().join("unmounted");
    fs::rename(&music, &away).unwrap();
    let events = refresh_as(&mut store, &removing);
    let [
        Event::Failed {
            root: failed,
            folder,
            error,
            changed,
        },
        Event::Finished,
    ] = &events[..]
    else {
        panic!("expected the folder to fail, got {events:?}");
    };
    assert_eq!((*failed, folder.as_path()), (root.id, Path::new("")));
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    // Which file was found first, and so has the lower number, depends on the file system.
    let mut lost = vec![(kept, Presence::Unreachable)];
    lost.extend((!unreadable).then_some((id, Presence::Unreachable)));
    lost.sort_by_key(|(id, _)| *id);
    assert_eq!(changed, &lost);
    let unreachable = marked([Presence::Unreachable; 2]);
    assert_eq!(store.entries().unwrap(), unreachable);
    fs::create_dir(&music).unwrap();
    let events = refresh_as(&mut store, &removing);
    assert_eq!(assert_listing(&events, root.id, 0).changed, []);
    assert_eq!(store.entries().unwrap(), unreachable);

    // Back again, without the file that went missing meanwhile.
    fs::remove_dir(&music).unwrap();
    fs::rename(&away, &music).unwrap();
    fs::remove_file(&path).unwrap();
    let events = refresh_as(&mut store, &removing);
    let listing = assert_listing(&events, root.id, 0);
    let changed = [(kept, Presence::Found), (id, Presence::Missing)];
    assert_eq!(listing.changed, changed);
    assert_eq!(forgotten(&events), [id]);
    assert_eq!(store.entries().unwrap(), &entries[..1]);
}

/// A refresh of some folders leaves the rest of the library alone, and one that is forced reads
/// files that look unchanged.
#[test]
fn refresh_covers_the_folders_it_is_given_and_rereads_when_forced() {
    let dir = tempdir().unwrap();
    let [music, other] = ["Music", "Other"].map(|name| dir.path().join(name));
    for folder in [music.join("a/deep"), music.join("ab"), other.clone()] {
        fs::create_dir_all(folder).unwrap();
    }
    for path in ["a/1.flac", "a/deep/2.flac", "ab/3.flac"] {
        fixture("tone.flac", &music.join(path));
    }
    fixture("tone.flac", &other.join("4.flac"));
    let mut store = Store::open_in_memory().unwrap();
    let root = store.add_root(MY_LIBRARY, &music).unwrap();
    let elsewhere = store.add_root(MY_LIBRARY, &other).unwrap();
    run_refresh(&mut store);
    let names = |store: &Store| -> Vec<String> {
        let entries = store.entries().unwrap();
        entries.iter().map(|entry| slashes(&entry.path)).collect()
    };
    assert_eq!(
        names(&store),
        ["a/1.flac", "a/deep/2.flac", "ab/3.flac", "4.flac"]
    );

    // Every folder changes, and only the one asked for is looked at.
    let part = |root: &Root, folder: &str, remove_missing: bool| Refresh {
        folders: Some(vec![(root.id, folder.into())]),
        remove_missing,
        reread: false,
    };
    for path in ["a/deep/2.flac", "ab/3.flac"] {
        fs::remove_file(music.join(path)).unwrap();
    }
    fixture("tone.flac", &music.join("a/deep/5.flac"));
    fixture("tone.flac", &music.join("ab/6.flac"));
    fs::remove_file(other.join("4.flac")).unwrap();
    fixture("tone.flac", &other.join("7.flac"));
    let events = refresh_as(&mut store, &part(&root, "a", false));
    let listing = assert_listing(&events, root.id, 1);
    assert_eq!(listing.folder, Path::new("a"));
    assert_eq!(listing.added[0].path, Path::new("a/deep/5.flac"));
    assert_eq!(listing.changed.len(), 1);
    assert_eq!(
        names(&store),
        [
            "a/1.flac",
            "a/deep/2.flac",
            "a/deep/5.flac",
            "ab/3.flac",
            "4.flac"
        ]
    );

    // Before it forgets a file, it looks for that one everywhere, and forgets no other one.
    let removing = part(&root, "a", true);
    assert_eq!(forgotten(&refresh_as(&mut store, &removing)).len(), 1);
    let all = ["a/1.flac", "a/deep/5.flac", "ab/3.flac", "ab/6.flac"];
    assert_eq!(names(&store), [&all[..], &["4.flac", "7.flac"]].concat());

    // A folder that was deleted has no files left.
    fs::remove_dir_all(music.join("a/deep")).unwrap();
    let events = refresh_as(&mut store, &part(&root, "a/deep", true));
    assert_eq!(forgotten(&events).len(), 1);
    let left = ["a/1.flac", "ab/3.flac", "ab/6.flac", "4.flac", "7.flac"];
    assert_eq!(names(&store), left);

    let mut forced = part(&root, "a", false);
    forced.reread = true;
    assert_listing(&refresh_as(&mut store, &forced), root.id, 1);

    // A library folder that has been removed is passed over.
    let mut both = part(&root, "", true);
    both.folders
        .as_mut()
        .unwrap()
        .push((elsewhere.id, PathBuf::new()));
    store.remove_root(root.id, &[]).unwrap();
    let events = refresh_as(&mut store, &both);
    assert_listing(&events, elsewhere.id, 0);
    assert_eq!(forgotten(&events).len(), 1);
    assert_eq!(names(&store), ["7.flac"]);
}

/// A drive can have another device number each time it is mounted, which is no reason to read all
/// its files again.
#[test]
fn a_stamp_continues_on_another_device_but_not_after_a_change() {
    let same = Stamp { device: 7, ..STAMP };
    assert!(same.continues(&STAMP));
    for changed in [
        Stamp { size: 1, ..STAMP },
        Stamp {
            modified_ns: 1,
            ..STAMP
        },
        Stamp { inode: 1, ..STAMP },
    ] {
        assert!(!changed.continues(&STAMP));
    }
}

#[test]
fn refresh_honors_stop_before_start_and_callback_cancel_after_listing() {
    let dir = tempdir().unwrap();
    fixture("tone.flac", &dir.path().join("track.flac"));

    let mut store = Store::open_in_memory().unwrap();
    let roots = [store.add_root(MY_LIBRARY, dir.path()).unwrap()];
    let stop = AtomicBool::new(true);
    refresh(&mut store, &Refresh::default(), threads(), &stop, |_| {
        panic!("emitted an event with stop already set")
    })
    .unwrap();
    assert_eq!(store.entries().unwrap(), []);

    stop.store(false, Ordering::Relaxed);
    let mut events = Vec::new();
    refresh(&mut store, &Refresh::default(), threads(), &stop, |event| {
        events.push(event);
        false
    })
    .unwrap();
    assert!(matches!(&events[..], [Event::Listed(listing)] if listing.to_read == 1));
    let entries = store.entries().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].content, Content::Unread);
    assert_listing(&run_refresh(&mut store), roots[0].id, 1);
}

/// List the new files that were found each time that the refresh asks for some.
const AT_ONCE: refresh::Pace = refresh::Pace {
    first: Duration::ZERO,
    next: Duration::ZERO,
    early: 2,
};

#[test]
fn new_files_are_listed_and_read_before_the_scan_ends() {
    let dir = tempdir().unwrap();
    let names = [
        "1.flac",
        "2.flac",
        "10.flac",
        "Disc 2/a.flac",
        "Disc 10/a.flac",
    ];
    for name in names {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fixture("tone.flac", &path);
    }
    let mut store = Store::open_in_memory().unwrap();
    let root = store.add_root(MY_LIBRARY, dir.path()).unwrap().id;
    // The window goes away as soon as it has the first files.
    let run = |store: &mut Store, go_on: bool| {
        let mut events = Vec::new();
        let (what, stop) = (Refresh::default(), AtomicBool::new(false));
        refresh::refresh_at(AT_ONCE, store, &what, threads(), &stop, |event| {
            let early = matches!(event, Event::Looking(_));
            events.push(event);
            early || go_on
        })
        .unwrap();
        assert!(matches!(events.remove(0), Event::Looking(at) if at == root));
        events
    };
    let events = run(&mut store, false);
    let [Event::Found(first)] = &events[..] else {
        panic!("expected only new files, got {events:?}");
    };
    let entries = store.entries().unwrap();
    assert_eq!(&entries, first);
    assert!(entries.iter().all(|entry| entry.content == Content::Unread));

    let events = run(&mut store, true);
    let mut found: Vec<_> = first.iter().map(|entry| slashes(&entry.path)).collect();
    let (mut read, mut read_early) = (0, 0);
    let mut listed = false;
    for event in &events {
        match event {
            Event::Found(files) => {
                assert!(!listed, "only the scan finds files like that");
                found.extend(files.iter().map(|entry| slashes(&entry.path)));
            }
            Event::Listed(listing) => {
                assert!(listing.added.is_empty() && listing.unlisted.is_empty());
                assert_eq!(listing.to_read, first.len(), "those of the refresh before");
                listed = true;
                read_early = read;
            }
            Event::Read(batch) => read += batch.len(),
            event => assert!(matches!(event, Event::Finished), "{event:?}"),
        }
    }
    assert!(listed && matches!(events.last(), Some(Event::Finished)));
    assert_eq!(found, names, "in the order of the list");
    assert_eq!(read, names.len(), "each file once");
    assert!(read_early <= AT_ONCE.early, "the others wait");
    let entries = store.entries().unwrap();
    assert!(entries.iter().all(|entry| entry.content.info().is_some()));
    assert_listing(&run_refresh(&mut store), entries[0].root, 0);
}

/// A refresh of files that are read quickly writes again as soon as it has written.
#[test]
fn others_can_write_between_two_transactions() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let mut other = Store::open(&db).unwrap();
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let (begun, writes) = std::sync::mpsc::channel();
        let stop = &stop;
        scope.spawn(move || {
            let custom = Custom::default();
            while !stop.load(Ordering::Relaxed) {
                let writing = store.stage_custom_tags(&custom, &custom).unwrap();
                let _ = begun.send(());
                std::thread::sleep(Duration::from_millis(30));
                writing.commit().unwrap();
                store::let_others_write();
            }
        });
        writes.recv().unwrap();
        let start = Instant::now();
        let added = other.add_root(MY_LIBRARY, dir.path());
        stop.store(true, Ordering::Relaxed);
        added.unwrap();
        assert!(start.elapsed() < Duration::from_secs(5));
    });
}

/// The app adds a folder and changes tags through connections of their own.
#[test]
fn a_refresh_waits_for_what_others_write() {
    let dir = tempdir().unwrap();
    let (music, db) = (dir.path().join("Music"), dir.path().join("library.db"));
    fs::create_dir(&music).unwrap();
    fixture("tone.flac", &music.join("a.flac"));
    let mut store = Store::open(&db).unwrap();
    store.add_root(MY_LIBRARY, &music).unwrap();
    let mut other = Store::open(&db).unwrap();
    let (listed, found) = std::sync::mpsc::channel();
    let (begun, writes) = std::sync::mpsc::channel();
    let custom = Custom::default();
    std::thread::scope(|scope| {
        let refreshing = scope.spawn(move || {
            let stop = AtomicBool::new(false);
            let mut read = 0;
            refresh(&mut store, &Refresh::default(), threads(), &stop, |event| {
                match event {
                    // It reads the file next, while the other one has begun to write.
                    Event::Listed(_) => {
                        listed.send(()).unwrap();
                        writes.recv().unwrap();
                    }
                    Event::Read(batch) => read += batch.len(),
                    _ => {}
                }
                true
            })
            .map(|()| read)
        });
        found.recv().unwrap();
        let writing = other.stage_custom_tags(&custom, &custom).unwrap();
        begun.send(()).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(!refreshing.is_finished(), "it waits");
        writing.commit().unwrap();
        assert_eq!(refreshing.join().unwrap().unwrap(), 1);
    });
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
        &Refresh::default(),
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
    assert_listing(&run_refresh(&mut store), roots[0].id, 257 - batch.len());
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
                content: &content,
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
    store.add_root(MY_LIBRARY, &music).unwrap();
    run_refresh(&mut store);
    let entries = store.entries().unwrap();
    let id = |name: &str| {
        entries
            .iter()
            .find(|entry| entry.path == Path::new(name))
            .unwrap()
            .id
    };

    let title = vec!["Saved".to_owned()];
    let old = version(&kept);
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
        &[
            edited(id("kept.flac"), &kept, &[old, version(&kept)]),
            edited(id("gone.flac"), &gone, &[]),
        ],
        threads(),
        &AtomicBool::new(false),
        |event| {
            events.push(event);
            true
        },
    )
    .unwrap();
    let [Event::Kept(_), Event::Absent(absent), Event::Read(batch)] = &events[..] else {
        panic!("expected the missing file, then one read batch, got {events:?}");
    };
    assert_eq!(absent, &[(id("gone.flac"), Presence::Missing)]);
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].0, id("kept.flac"));

    let after = store.entries().unwrap();
    let find = |name: &str| after.iter().find(|entry| entry.id == id(name)).unwrap();
    let Content::Readable(info) = &find("kept.flac").content else {
        panic!("reread file is readable");
    };
    assert_eq!(info.in_file(&Custom::default()).values(Field::Title), title);
    assert_eq!(find("kept.flac").stamp, Some(Stamp::of(&kept).unwrap()));
    assert_eq!(find("gone.flac").presence, Presence::Missing);
    assert_eq!(find("gone.flac").content, entries[1].content);
    // A file that was not reread keeps its indexed values, even though it changed on disk.
    let original = entries.iter().find(|entry| entry.id == id("control.flac"));
    assert_eq!(Some(find("control.flac")), original);
}

#[test]
fn reread_marks_files_of_a_library_folder_that_is_gone_as_unreachable() {
    let dir = tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let file = music.join("song.flac");
    fixture("tone.flac", &file);
    let mut store = Store::open_in_memory().unwrap();
    store.add_root(MY_LIBRARY, &music).unwrap();
    run_refresh(&mut store);
    let before = store.entries().unwrap();

    // The whole folder goes away, as when its drive is disconnected.
    fs::rename(&music, dir.path().join("Elsewhere")).unwrap();
    let mut events = Vec::new();
    reread(
        &mut store,
        &[edited(before[0].id, &file, &[])],
        threads(),
        &AtomicBool::new(false),
        |event| {
            events.push(event);
            true
        },
    )
    .unwrap();
    let [Event::Kept(_), Event::Absent(absent)] = &events[..] else {
        panic!("expected only the lost file, got {events:?}");
    };
    assert_eq!(absent, &[(before[0].id, Presence::Unreachable)]);
    assert_eq!(
        store.entries().unwrap(),
        [Entry {
            presence: Presence::Unreachable,
            ..before[0].clone()
        }]
    );
}

fn version(path: &Path) -> Version {
    Version::at(path).unwrap()
}

/// A file that an editor had open.
fn edited(file: FileId, path: &Path, versions: &[Version]) -> Edited {
    Edited {
        file,
        path: path.to_owned(),
        versions: versions.to_vec(),
    }
}

fn entry(id: i64, root: RootId, path: &str, content: Content, missing: bool) -> Entry {
    let presence = if missing {
        Presence::Missing
    } else {
        Presence::Found
    };
    Entry {
        id: FileId(id),
        root,
        path: path.into(),
        stamp: None,
        content,
        kept: Kept::default(),
        presence,
        within: None,
    }
}

#[test]
fn files_show_index_states_and_values() {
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
    assert_eq!(slashes(text(0, Column::Folder)), "Music/Artist/Album");
    assert_eq!(text(0, Column::Tag(Field::Artist)), "A; B\u{2400}C");
    // Without a title, its column still tells which file it is.
    let title = field(Column::Tag(Field::Title));
    assert_eq!(files.text(RecordId(0), title), "");
    assert_eq!(files.stand_in(RecordId(0), title).unwrap(), "01.flac");
    let artist = field(Column::Tag(Field::Artist));
    assert_eq!(files.stand_in(RecordId(0), artist), None);
    assert_eq!(text(0, Column::Format), "FLAC");
    assert_eq!(text(0, Column::Bitrate), "999 kbit/s");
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
    changed.presence = Presence::Missing;
    assert!(files.replace(Rc::new(changed)));
    let name = field(Column::FileName);
    assert_eq!(files.detail(RecordId(1), name).unwrap(), MISSING);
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

/// The detail of a file's name says why the file has no values, or old ones.
#[test]
fn a_file_name_tells_what_is_wrong_with_the_file() {
    let music = Root {
        id: RootId(1),
        library: MY_LIBRARY,
        path: "/media/Music".into(),
    };
    let broken = Content::Unreadable {
        reason: "Bad\0 frame".into(),
        error: "Everything".into(),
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
    let detail = |record, column| {
        let detail = files.detail(RecordId(record), field(column));
        detail.map(std::borrow::Cow::into_owned)
    };
    for record in 0..2 {
        assert_eq!(detail(record, Column::FileName), None);
    }
    let note = detail(2, Column::FileName);
    assert_eq!(note.as_deref(), Some("Bad\u{2400} frame"));
    assert_eq!(detail(2, Column::Folder), None);
    // A missing file says so, whatever its last read was.
    for record in 3..6 {
        assert_eq!(detail(record, Column::FileName).as_deref(), Some(MISSING));
    }
    let mut lost = entries[2].clone();
    lost.presence = Presence::Unreachable;
    assert_eq!(
        (lost.note().as_deref(), lost.problem()),
        (Some(UNREACHABLE), None)
    );
}

/// Lists, searches and the tree of folders call library folders by the same names.
#[test]
fn files_of_folders_with_the_same_name_are_told_apart() {
    let roots = [(1, "/mnt/old/Music"), (2, "/mnt/new/Music")].map(|(id, path)| Root {
        id: RootId(id),
        library: LibraryId(id),
        path: path.into(),
    });
    let entries = [
        entry(1, roots[0].id, "Ada/01.flac", Content::Unread, false),
        entry(2, roots[1].id, "Ada/01.flac", Content::Unread, true),
    ]
    .map(Rc::new);
    let names = |folders: Vec<Folder>| folders.into_iter().map(|folder| folder.name);
    let tree = folders(&roots, entries.iter().map(AsRef::as_ref));
    assert!(names(tree).eq(["Music (old)", "Music (new)"]));
    // Also where the other one is not in view.
    assert!(names(unavailable_folders(&roots, &entries)).eq(["Music (new)"]));

    let folder = FieldId(COLUMNS.iter().position(|&c| c == Column::Folder).unwrap());
    let shown = |source: &dyn Source| {
        [0, 1].map(|record| source.text(RecordId(record), folder).replace('\\', "/"))
    };
    let mut files = Files::new(&roots, entries.iter().cloned(), Custom::default());
    let longer = ["Music (old)/Ada", "Music (new)/Ada"];
    assert_eq!(shown(&files), longer);
    let mut playlist = Playlist::new(Custom::default());
    playlist.add([0, 1].map(|record| files.song(RecordId(record))));
    playlist.set_names(Names::new(&roots));
    assert_eq!(shown(&playlist), longer);

    let mut texts = Texts::default();
    let targets = Targets {
        folder: true,
        ..Targets::default()
    };
    let query = Query::new("old");
    let mut found = |roots: &[Root]| {
        let mut test = texts.filter(&query, &targets, roots, &Custom::default());
        [0, 1].map(|index: usize| test(&entries[index]))
    };
    assert_eq!(found(&roots), [true, false]);

    // Without the other folder, the name is short again.
    let names = Names::new(&roots[..1]);
    assert!(files.set_names(names.clone()) && !files.set_names(names));
    assert_eq!(shown(&files), ["Music/Ada"; 2]);
    assert_eq!(found(&roots[..1]), [false, false]);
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
        entry(3, music.id, "04.mkv", readable(Fields::new()), false),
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

    let entries = entries.map(Rc::new);
    let shown = |scope: &Scope| {
        let mut order = SortOrder::default();
        let listed = scope.filter(&roots, &entries, &Songs::default(), &mut order);
        entries
            .iter()
            .filter(|entry| listed(entry))
            .map(|entry| entry.id.0)
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&Scope::Library(MY_LIBRARY)), [1, 2, 3]);
    assert_eq!(shown(&Scope::Library(LibraryId(2))), [4, 5]);
    assert_eq!(shown(&Scope::Library(LibraryId(3))), [0; 0]);
    let folder = |path: &str, subfolders| Scope::Folder {
        root: roots[0].id,
        path: path.into(),
        subfolders,
        unavailable: false,
    };
    assert_eq!(shown(&folder("", true)), [1, 2, 3]);
    assert_eq!(shown(&folder("", false)), [3]);
    assert_eq!(shown(&folder("Artist", true)), [1, 2]);
    assert_eq!(shown(&folder("Artist", false)), [2]);
    assert_eq!(shown(&folder("Artist/Album", false)), [1]);
    // A folder name that only shares a prefix is a different folder.
    assert_eq!(shown(&folder("Art", true)), [0; 0]);

    assert_eq!(shown(&Scope::All), [1, 2, 3, 4, 5]);
    assert_eq!(shown(&Scope::Unavailable), [2]);
    let unavailable = |path: &str, subfolders| Scope::Folder {
        root: roots[0].id,
        path: path.into(),
        subfolders,
        unavailable: true,
    };
    assert_eq!(shown(&unavailable("", true)), [2]);
    assert_eq!(shown(&unavailable("", false)), [0; 0]);
    assert_eq!(shown(&unavailable("Artist", false)), [2]);
    let tree = unavailable_folders(&roots, &entries);
    assert_eq!(
        names(&tree),
        ["Music"],
        "the other folder has all its files"
    );
    assert_eq!(names(&tree[0].children), ["Artist"]);
    assert_eq!(tree[0].children[0].children, []);
}
