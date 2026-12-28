//! Files that a refresh finds go where the list would have them.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use gtk::prelude::*;
use media_organizer::{
    folder::Column,
    library::{Entry, Event, Listing, Presence, Refresh},
};

use super::{
    Pending, build, column, names, paths, refresh, row, selected, settled, wait_for,
    wait_for_library,
};
use crate::ui::canvas::input;

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir_all(music.join("Side")).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    let add = |name: &str| fs::copy(&fixture, music.join(name)).unwrap();
    for name in ["b.flac", "d.flac", "Side/x.flac"] {
        add(name);
    }
    let (window, library) = build(app, &paths(dir.path()), Some(music.clone()));
    window.present();
    wait_for_library(&library, 3, 0);
    assert_eq!(names(&library), ["b.flac", "d.flac", "x.flac"]);
    input::click_row(&library.canvas, row(&library, "d.flac"));

    add("c.flac");
    add("Side/a.flac");
    refresh(&library);
    wait_for_library(&library, 5, 0);
    let expected = ["b.flac", "c.flac", "d.flac", "a.flac", "x.flac"];
    assert_eq!(names(&library), expected);
    assert_eq!(selected(&library), ["d.flac"]);

    // A refresh that takes long lists new files while it looks for others.
    let mut new = Entry::clone(&library.state.borrow().entries[0]);
    let (known, root) = (new.id, new.root);
    new.id.0 += 100;
    new.path = "z.flac".into();
    let id = new.id;
    let pending = (Pending::Refresh(Refresh::default()), Arc::default());
    {
        let mut state = library.state.borrow_mut();
        state.progress.restart();
        state.pending.push_back(pending);
    }
    let status = || {
        library.update_status();
        library.status.text().replace("Refreshing · ", "")
    };
    assert_eq!(status(), "Looking for files");
    library.apply(Event::Found(vec![new]));
    assert_eq!(names(&library).last().unwrap(), "z.flac");
    assert_eq!(status(), "Reading tags: 0 of 1 file found so far");
    library.apply(Event::Read(Vec::new()));
    assert_eq!(status(), "Reading tags: 0 of 1 file found so far");
    library.apply(Event::Listed(Listing {
        root,
        folder: PathBuf::new(),
        added: Vec::new(),
        changed: vec![(known, Presence::Found)],
        to_read: 2,
        unlisted: Vec::new(),
    }));
    assert_eq!(status(), "Reading tags: 0 of 3 files");
    library.state.borrow_mut().pending.clear();
    library.apply(Event::Forgotten(vec![id]));
    assert!(status().is_empty() && settled(&library, 5, 0));

    // So do those that were renamed.
    fs::rename(music.join("b.flac"), music.join("e.flac")).unwrap();
    refresh(&library);
    let expected = ["c.flac", "d.flac", "e.flac", "a.flac", "x.flac"];
    wait_for(|| settled(&library, 5, 0) && names(&library) == expected);

    // Under a sort they wait at the end until it is done again.
    let name = column(&library, Column::FileName);
    input::click_heading(&library.canvas, name);
    input::click_heading(&library.canvas, name);
    add("b.flac");
    refresh(&library);
    wait_for_library(&library, 6, 0);
    let waiting = ["x.flac", "e.flac", "d.flac", "c.flac", "a.flac", "b.flac"];
    assert_eq!(names(&library), waiting);
    input::click_heading(&library.canvas, name);
    let sorted = ["x.flac", "e.flac", "d.flac", "c.flac", "b.flac", "a.flac"];
    assert_eq!(names(&library), sorted);
    input::click_heading(&library.canvas, name);
    let expected = ["b.flac", "c.flac", "d.flac", "e.flac", "a.flac", "x.flac"];
    assert_eq!(names(&library), expected);
    window.close();
    wait_for(|| !window.is_visible());
}
