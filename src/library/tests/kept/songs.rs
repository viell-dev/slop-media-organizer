//! Library values of individual songs, including ones no longer listed in the recording.

use super::*;
use crate::{library::store::SongChanges, player::Part, subtracks::KeptSong};

const fn change<'a>(before: &'a [KeptSong], after: &'a [KeptSong]) -> SongChanges<'a> {
    SongChanges { before, after }
}

fn song(start: u64, field: Field, value: KeptValue) -> KeptSong {
    KeptSong {
        part: Part {
            start: Duration::from_nanos(start),
            end: None,
        },
        title: format!("Song {start}"),
        kept: [(field, value)].into_iter().collect(),
    }
}

fn several() -> KeptValue {
    KeptValue {
        values: vec!["B".into(), "A".into()],
        in_file: vec!["First".into(), "Second".into()],
    }
}

fn with_songs(songs: Vec<KeptSong>) -> Kept {
    let mut kept = Kept::default();
    kept.set_songs(songs);
    kept
}

#[test]
fn an_index_from_version_15_keeps_the_file_values_and_can_keep_songs() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let folder = dir.path().join("Music");
    fs::create_dir(&folder).unwrap();
    let path = folder.join("set.flac");
    fixture("tone.flac", &path);
    let mut store = Store::open(&db).unwrap();
    let root = store.add_root(MY_LIBRARY, &folder).unwrap().id;
    run_refresh(&mut store);
    let file = store.entries().unwrap()[0].id;
    keep(&mut store, file, Field::AlbumArtist, "Someone", "");
    let mut expected = store.kept_at(&path).unwrap().unwrap();
    drop(store);
    go_back(&Connection::open(&db).unwrap(), 15);

    let mut store = Store::open(&db).unwrap();
    assert_eq!(store.kept_at(&path).unwrap().unwrap(), expected);
    let mut first = song(13_333_333, Field::Genre, several());
    first.part.end = Some(Duration::from_nanos(99_999_999));
    first.title = "An old title".into();
    let last = song(111_111_111, Field::AlbumArtist, KeptValue::default());
    let songs = with_songs(vec![last, first]);
    store.keep(&[(file, &songs)]).unwrap();
    expected.set_songs(songs.songs().to_vec());
    drop(store);

    let mut store = Store::open(&db).unwrap();
    run_refresh(&mut store);
    let entry = store.entries().unwrap().remove(0);
    assert_eq!(entry.songs(&Custom::default()), [] as [Entry; 0]);
    assert_eq!(entry.kept, expected);
    assert_eq!(store.kept_at(&path).unwrap().unwrap(), expected);
    assert_eq!(store.kept(&[file]).unwrap(), [(file, expected)]);
    assert_eq!(store.kept_count(Field::AlbumArtist).unwrap(), 1);
    assert!(store.remove_root(root, &[file]).unwrap());
    assert_eq!(store.kept_count(Field::Genre).unwrap(), 0);
    let conn = Connection::open(&db).unwrap();
    for table in ["subtracks", "subtrack_kept"] {
        let count = format!("SELECT COUNT(*) FROM {table}");
        assert_eq!(
            conn.query_row(&count, [], |row| row.get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}

#[test]
fn deleting_a_tag_warns_once_per_file_and_forgets_only_its_values() {
    let dir = tempdir().unwrap();
    let (mut store, entries) = indexed(dir.path(), &["a.flac", "b.flac", "c.flac"]);
    let [a, b, c] = [0, 1, 2].map(|i| entries[i].id);
    let root = entries[0].root;
    let id = define(&mut store, "Guests").id;
    let guests = Field::Custom(id);
    keep(&mut store, a, guests, "On file", "");
    let mut one = song(0, guests, several());
    one.kept
        .apply(KeptChanges::from([(Field::Composer, Some(several()))]));
    let two = song(42, guests, KeptValue::default());
    let mixed = with_songs(vec![one, two.clone()]);
    let only_empty = with_songs(vec![two]);
    store.keep(&[(a, &mixed), (b, &only_empty)]).unwrap();
    let _other = define(&mut store, "Place");
    assert_eq!(store.kept_count(guests).unwrap(), 2);
    assert_eq!(store.kept_in(root).unwrap(), [a, b]);
    assert!(!store.remove_root(root, &[a]).unwrap());
    assert_eq!(store.entries().unwrap()[1].kept, only_empty);
    assert_eq!(store.entries().unwrap()[0].kept.songs(), mixed.songs());

    let from = store.custom_tags().unwrap();
    let mut to = from.clone();
    to.remove(id);
    drop(store.stage_custom_tags(&from, &to).unwrap());
    assert_eq!(store.kept_count(guests).unwrap(), 2);
    store.set_custom_tags(&from, &to).unwrap();
    assert_eq!(store.kept_count(guests).unwrap(), 0);
    assert_eq!(store.kept_in(root).unwrap(), [a]);
    let remaining = with_songs(vec![song(0, Field::Composer, several())]);
    assert_eq!(
        store.kept(&[b, a, c]).unwrap(),
        [(b, Kept::default()), (a, remaining), (c, Kept::default())]
    );
}

#[test]
fn missing_recordings_are_spared_even_for_a_cleared_value_without_a_matching_song() {
    let dir = tempdir().unwrap();
    // Leave another file so the folder is known to be available.
    let (mut store, entries) = indexed(dir.path(), &["a.flac", "b.flac", "c.flac"]);
    let [a, b] = [entries[0].id, entries[1].id];
    let kept = with_songs(vec![song(100, Field::Genre, KeptValue::default())]);
    store.keep(&[(b, &kept)]).unwrap();
    for name in ["a.flac", "b.flac"] {
        fs::remove_file(dir.path().join(name)).unwrap();
    }
    let events = refresh_as(
        &mut store,
        &Refresh {
            remove_missing: true,
            ..Refresh::default()
        },
    );
    assert_eq!(forgotten(&events), [a]);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::Spared(files) if files == &[b]))
    );
    assert_eq!(store.entries().unwrap()[0].kept, kept);
    assert_eq!(store.forget(&[b]).unwrap(), [b]);
    assert_eq!(store.kept_count(Field::Genre).unwrap(), 0);
}

#[test]
fn both_commits_and_a_rollback_compare_and_change_the_file_and_its_songs_together() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let folder = dir.path().join("Music");
    fs::create_dir(&folder).unwrap();
    let path = folder.join("set.flac");
    fixture("tone.flac", &path);
    let mut store = Store::open(&db).unwrap();
    let root = store.add_root(MY_LIBRARY, &folder).unwrap().id;
    run_refresh(&mut store);
    let id = store.entries().unwrap()[0].id;
    let file = edited(id, &path, &[version(&path)]);
    let mut other = Store::open(&db).unwrap();
    let now = |store: &Store| store.kept_at(&path).unwrap().unwrap();
    let one = song(0, Field::Artist, several());
    let two = song(100, Field::Title, KeptValue::default());
    let original = with_songs(vec![one.clone()]);
    store.keep(&[(id, &original)]).unwrap();
    let both = [one, two.clone()];
    let after = [two];
    let none = KeptChanges::new();
    let incoming = KeptChanges::from([(Field::Composer, Some(several()))]);

    // Replacing the file fails. Dropping the staged removals keeps the union.
    let undo = store
        .take_values(&file, &incoming, Some(change(original.songs(), &both)))
        .unwrap();
    let union = now(&other);
    assert_eq!(union.songs(), both);
    assert_eq!(union.get(Field::Composer), Some(&several()));
    drop(
        store
            .stage_after(&file, &none, &incoming, Some(change(&both, &after)))
            .unwrap(),
    );
    assert_eq!(now(&other), union);
    store
        .stage_after(
            &file,
            &undo,
            &incoming,
            Some(change(&both, original.songs())),
        )
        .unwrap()
        .commit()
        .unwrap();
    assert_eq!(now(&other), original);

    // A changed song prevents even the file values from getting overwritten.
    assert!(matches!(
        store.take_values(&file, &incoming, Some(change(&[], &both))),
        Err(Error::UnknownFile)
    ));
    assert_eq!(now(&other), original);
    store
        .take_values(&file, &incoming, Some(change(original.songs(), &both)))
        .unwrap();
    other
        .stage_after(&file, &none, &none, Some(change(&both, &after)))
        .unwrap()
        .commit()
        .unwrap();
    assert!(matches!(
        store.stage_after(
            &file,
            &undo,
            &incoming,
            Some(change(&both, original.songs()))
        ),
        Err(Error::UnknownFile)
    ));
    let kept = now(&store);
    assert_eq!(kept.songs(), after);
    assert_eq!(kept.get(Field::Composer), Some(&several()));

    // A change to a file field can prevent the removal of song values as well.
    keep(&mut other, id, Field::Composer, "New", "");
    assert!(matches!(
        store.stage_after(&file, &none, &incoming, Some(change(&after, &[]))),
        Err(Error::UnknownFile)
    ));
    assert_eq!(now(&store).songs(), after);
    keep_all(&mut store, id, &undo);
    assert_eq!(now(&other).songs(), after);
    store
        .stage_after(&file, &none, &none, Some(change(&after, &[])))
        .unwrap()
        .commit()
        .unwrap();
    assert!(now(&other).is_empty());
    assert!(other.remove_root(root, &[]).unwrap());
    assert!(matches!(
        store.take_values(&file, &none, Some(change(&[], &both))),
        Err(Error::UnknownFile)
    ));
}
