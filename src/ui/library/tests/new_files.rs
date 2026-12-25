//! Files that a refresh finds go where the list would have them.

use std::{fs, path::Path};

use gtk::prelude::*;
use slop_media_organizer::folder::Column;

use super::{build, column, names, paths, refresh, row, selected, settled, wait_for};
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
    wait_for(|| settled(&library, 3, 0));
    assert_eq!(names(&library), ["b.flac", "d.flac", "x.flac"]);
    input::click_row(&library.canvas, row(&library, "d.flac"));

    add("c.flac");
    add("Side/a.flac");
    refresh(&library);
    wait_for(|| settled(&library, 5, 0));
    let expected = ["b.flac", "c.flac", "d.flac", "a.flac", "x.flac"];
    assert_eq!(names(&library), expected);
    assert_eq!(selected(&library), ["d.flac"]);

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
    wait_for(|| settled(&library, 6, 0));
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
