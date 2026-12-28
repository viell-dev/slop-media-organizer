//! What the index forgets once the app has deleted files.

use super::*;
use crate::delete::{Deleted, Deletion, Guard, Way, What};

fn delete(folder: &Path) -> Deleted {
    let stop = AtomicBool::new(false);
    let what = What::Folder(folder.to_owned());
    let deletion = Deletion::find(what, &Guard::default(), &stop).unwrap();
    deletion.run(Way::Forever, &stop, |_| {})
}

fn known(store: &Store) -> Vec<(FileId, String)> {
    let entries = store.entries().unwrap().into_iter();
    entries
        .map(|entry| (entry.id, slashes(&entry.path)))
        .collect()
}

#[test]
fn a_file_that_was_already_missing_from_a_deleted_folder_is_known_where_it_went() {
    let dir = tempdir().unwrap();
    let music = dir.path().join("Music");
    let album = music.join("Album");
    fs::create_dir_all(&album).unwrap();
    for name in ["1.flac", "2.flac"] {
        fixture("tone.flac", &album.join(name));
    }
    fixture("tone.mp3", &music.join("3.mp3"));
    let mut store = Store::open_in_memory().unwrap();
    let root = store.add_root(MY_LIBRARY, &music).unwrap().id;
    run_refresh(&mut store);
    let files = known(&store);
    let [other, first, second] = &files[..] else {
        panic!("{files:?}");
    };

    // The user has moved it with another program, and deletes the folder with the rest.
    fs::rename(album.join("2.flac"), music.join("2.flac")).unwrap();
    let deleted = delete(&album);
    assert!(deleted.left.is_empty());
    let expected = Forgotten {
        roots: Vec::new(),
        files: vec![first.0],
    };
    assert_eq!(forget_deleted(&mut store, &deleted.gone).unwrap(), expected);
    assert_eq!(known(&store), [other.clone(), second.clone()]);
    run_refresh(&mut store);
    let moved = (second.0, "2.flac".to_owned());
    assert_eq!(known(&store), [moved, other.clone()]);

    let deleted = delete(&music);
    let expected = Forgotten {
        roots: vec![root],
        files: Vec::new(),
    };
    assert_eq!(forget_deleted(&mut store, &deleted.gone).unwrap(), expected);
    assert!(known(&store).is_empty() && store.roots().unwrap().is_empty());
}
