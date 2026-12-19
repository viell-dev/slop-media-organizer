//! Giving back the space of what the index has forgotten.

use super::*;

/// The size of the index with the files that SQLite has beside it.
fn size(folder: &Path) -> u64 {
    let files = fs::read_dir(folder).unwrap();
    files
        .map(|file| file.unwrap().metadata().unwrap().len())
        .sum()
}

#[test]
fn the_index_shrinks_once_enough_of_it_is_free() {
    let dir = tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("library.db")).unwrap();
    let other = Store::open(&dir.path().join("library.db")).unwrap();
    let root = |store: &mut Store, name: &str, files: usize| {
        let root = store.add_root(MY_LIBRARY, Path::new(name)).unwrap().id;
        let paths: Vec<_> = (0..files).map(|n| format!("{n}.flac").into()).collect();
        let ids = store.insert_files(root, &paths).unwrap();
        let comment = vec!["Long ".repeat(800)];
        let content = readable(Fields::from([(Field::Comment, comment)]));
        let read = |id| Update::Read {
            id,
            stamp: STAMP,
            content: &content,
        };
        let updates: Vec<_> = ids.into_iter().map(read).collect();
        store.apply(&updates).unwrap();
        root
    };
    // Most of the index is free, but that is little.
    let few = root(&mut store, "/Few", 100);
    store.remove_root(few, &[]).unwrap();
    assert!(!store.compact().unwrap());
    // Much is free, but that is little of the index.
    let [some, _, many] = [("/Some", 900), ("/Stays", 1500), ("/Many", 1500)]
        .map(|(name, files)| root(&mut store, name, files));
    store.remove_root(some, &[]).unwrap();
    assert!(!store.compact().unwrap());

    store.remove_root(many, &[]).unwrap();
    let (before, entries) = (size(dir.path()), store.entries().unwrap());
    assert!(store.compact().unwrap());
    let after = size(dir.path());
    assert!(after * 3 < before * 2, "{before} bytes became {after}");
    assert!(!store.compact().unwrap());
    assert_eq!(store.entries().unwrap(), entries);
    assert_eq!(other.entries().unwrap(), entries);
    assert_eq!(entries.len(), 1500);
}
