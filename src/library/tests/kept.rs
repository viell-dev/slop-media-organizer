//! The values that only the index has for a file.

use super::{definitions::define, *};
use crate::tags::{KeptChanges, KeptValue};

const NONE: &[FileId] = &[];

fn keep(store: &mut Store, file: FileId, field: Field, value: &str, in_file: &str) {
    let values = |text: &str| {
        let text = Some(text).filter(|text| !text.is_empty());
        text.map(str::to_owned).into_iter().collect()
    };
    let value = KeptValue {
        values: values(value),
        in_file: values(in_file),
    };
    let changes = KeptChanges::from([(field, Some(value))]);
    store.keep(file, &changes).unwrap();
}

/// A library folder with these copies of a fixture, and its files by name.
fn indexed(folder: &Path, files: &[&str]) -> (Store, Vec<Entry>) {
    for file in files {
        fixture("tone.flac", &folder.join(file));
    }
    let mut store = Store::open_in_memory().unwrap();
    store.add_root(MY_LIBRARY, folder).unwrap();
    run_refresh(&mut store);
    let entries = store.entries().unwrap();
    (store, entries)
}

#[test]
fn kept_values_belong_to_a_file_and_count_while_it_has_no_others() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let date = |text: &str| Fields::from([(Field::Date, vec![text.to_owned()])]);
    let custom = Custom::default();
    let path = music.join("a.flac");
    fixture("tone.flac", &path);
    fixture("tone.flac", &music.join("b.flac"));
    tags::write(&path, &date("2004"), &custom).unwrap();
    let mut store = Store::open(&db).unwrap();
    let root = store.add_root(MY_LIBRARY, &music).unwrap().id;
    run_refresh(&mut store);
    let [a, b] = [0, 1].map(|index| store.entries().unwrap()[index].id);

    keep(&mut store, a, Field::Date, "2004-06", "2004");
    keep(&mut store, a, Field::AlbumArtist, "Me", "");
    keep(&mut store, a, Field::AlbumArtist, "You", "");
    // The other values of a field follow in their order.
    let several = KeptValue {
        values: ["B", "A"].map(str::to_owned).to_vec(),
        in_file: Vec::new(),
    };
    let several = KeptChanges::from([(Field::Genre, Some(several))]);
    store.keep(b, &several).unwrap();
    drop(store);

    let mut store = Store::open(&db).unwrap();
    let shown = |store: &Store| -> Vec<_> {
        let entries = store.entries().unwrap().into_iter();
        let fields = [Field::Date, Field::AlbumArtist, Field::Genre];
        entries
            .map(|entry| {
                let text = |field| entry.values(field, &custom).join("; ");
                (fields.map(text), entry.kept_names(&custom))
            })
            .collect()
    };
    let names = |names: &str| names.to_owned();
    let texts = |texts: [&str; 3]| texts.map(str::to_owned);
    assert_eq!(
        shown(&store),
        [
            (texts(["2004-06", "You", ""]), names("Album artist; Date")),
            (texts(["", "", "B; A"]), names("Genre")),
        ]
    );
    let entries = store.entries().unwrap();
    assert_eq!(
        store.kept(&[b, a]).unwrap(),
        [(b, entries[1].kept.clone()), (a, entries[0].kept.clone())]
    );

    // Another program's value counts, and the rest stays.
    tags::write(&path, &date("2005"), &custom).unwrap();
    run_refresh(&mut store);
    assert_eq!(
        shown(&store)[0],
        (texts(["2005", "You", ""]), names("Album artist"))
    );

    // Nothing is kept for a file that the index no longer has.
    let none = KeptChanges::from([(Field::Genre, None)]);
    store.keep(b, &none).unwrap();
    assert!(!store.entries().unwrap()[1].has_kept(&custom));
    assert_eq!(store.kept_count(Field::AlbumArtist).unwrap(), 1);
    store.remove_root(root).unwrap();
    assert_eq!(store.kept_count(Field::AlbumArtist).unwrap(), 0);
    keep(&mut store, a, Field::AlbumArtist, "Me", "");
    assert_eq!(store.kept_count(Field::AlbumArtist).unwrap(), 0);
}

#[test]
fn the_values_of_a_custom_tag_go_with_it() {
    let dir = tempdir().unwrap();
    let (mut store, entries) = indexed(dir.path(), &["a.flac"]);
    let [notes, mood] = ["Notes", "Rack"].map(|name| Field::Custom(define(&mut store, name).id));
    for field in [notes, mood] {
        keep(&mut store, entries[0].id, field, "Mine", "");
    }
    let custom = store.custom_tags().unwrap();
    let mut left = custom.clone();
    let Field::Custom(id) = notes else {
        unreachable!();
    };
    left.remove(id);
    store.set_custom_tags(&custom, &left).unwrap();
    assert_eq!(
        [notes, mood].map(|field| store.kept_count(field).unwrap()),
        [0, 1]
    );
    assert_eq!(store.entries().unwrap()[0].kept_names(&left), "Rack");
}

#[test]
fn missing_files_with_kept_values_are_spared() {
    let dir = tempdir().unwrap();
    let names = ["a.flac", "b.flac", "c.flac", "d.flac"];
    let (mut store, entries) = indexed(dir.path(), &names);
    let [a, b, c, d] = [0, 1, 2, 3].map(|index| entries[index].id);
    keep(&mut store, b, Field::Genre, "Mine", "");
    keep(&mut store, c, Field::Genre, "Mine", "");
    for name in &names[..3] {
        fs::remove_file(dir.path().join(name)).unwrap();
    }
    let what = Refresh {
        remove_missing: true,
        ..Refresh::default()
    };
    for (forgotten_first, spared) in [(&[a][..], [b, c]), (NONE, [b, c])] {
        let events = refresh_as(&mut store, &what);
        let spares = events.iter().filter_map(|event| match event {
            Event::Spared(files) => Some(files.as_slice()),
            _ => None,
        });
        assert_eq!(spares.collect::<Vec<_>>(), [spared]);
        let forgets = events.iter().find_map(|event| match event {
            Event::Forgotten(files) => Some(files.as_slice()),
            _ => None,
        });
        assert_eq!(forgets, Some(forgotten_first));
    }
    let left = store.entries().unwrap();
    let left = left.iter().map(|entry| (entry.id, entry.presence));
    assert_eq!(
        left.collect::<Vec<_>>(),
        [
            (b, Presence::Missing),
            (c, Presence::Missing),
            (d, Presence::Found),
        ]
    );
    // One of them returns before the user agrees to forget them.
    fixture("tone.flac", &dir.path().join("c.flac"));
    run_refresh(&mut store);
    assert_eq!(store.forget(&[b, c, d]).unwrap(), [b]);
    let left = store.entries().unwrap();
    assert_eq!(
        left.iter().map(|entry| entry.id).collect::<Vec<_>>(),
        [c, d]
    );
    assert_eq!(left[0].values(Field::Genre, &Custom::default()), ["Mine"]);
}
