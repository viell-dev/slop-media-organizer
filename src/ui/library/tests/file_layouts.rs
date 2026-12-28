//! Files layouts belong to what Navigation shows. In particular a folder and its library
//! share one, and neither a search nor a restart should switch it.

use super::*;

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    fs::create_dir_all(paths.columns.parent().unwrap()).unwrap();
    fs::write(
        &paths.columns,
        "[Layout]\norder=title,artist\nshown=title,artist\n[Widths]\ntitle=170\n",
    )
    .unwrap();
    fs::create_dir_all(paths.database.parent().unwrap()).unwrap();
    let mut store = Store::open(&paths.database).unwrap();
    let first = store.libraries().unwrap()[0].id;
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    fs::copy(fixture, music.join("a.flac")).unwrap();
    store.add_root(first, &music).unwrap();
    let (window, library) = build(app, &paths, Some(music));
    window.present();
    wait_for(|| settled(&library, 1, 0));
    // With just one library, a change still follows us everywhere.
    assert_eq!(column(&library, Column::Tag(Field::Title)), 0);
    input::drag_column(&library.canvas, 1, -DEFAULT_WIDTH);
    assert!(library.navigation.select(&Target::All));
    assert_eq!(column(&library, Column::Tag(Field::Title)), 1);
    window.close();
    wait_for(|| !window.is_visible());

    // An index with two libraries and the column file from before the change.
    rusqlite::Connection::open(&paths.database)
        .unwrap()
        .execute("INSERT INTO libraries (name) VALUES ('Concerts')", [])
        .unwrap();
    let second = store.libraries().unwrap()[1].id;
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| settled(&library, 1, 0));
    let nav = &library.navigation;
    let canvas = &library.canvas;
    let sorting = || canvas.read_grid(Grid::sorting);
    let artist = field(Column::Tag(Field::Artist));
    let title = field(Column::Tag(Field::Title));
    input::click_heading(canvas, 0);
    assert_eq!(sorting(), [(artist, false)]);
    assert!(nav.select(&Target::Library(first)));
    assert_eq!(sorting(), []);
    input::click_heading(canvas, 1);
    input::click_heading(canvas, 1);
    // Leave before the idle callback has saved the latest change.
    input::drag_column(canvas, 1, -DEFAULT_WIDTH - 20);
    assert!(nav.select(&Target::Library(second)));
    assert_eq!(column(&library, Column::Tag(Field::Title)), 1);
    assert_eq!(sorting(), []);
    nav.choose(0, "This device");
    input::click_heading(canvas, 0);
    input::click_heading(canvas, 0);
    nav.choose(0, "Artist");
    assert_eq!(sorting(), []);
    input::click_heading(canvas, 1);
    nav.choose(0, "Album");
    assert_eq!(sorting(), [(title, false)]);
    nav.choose(1, "Music");
    assert_eq!(sorting(), [(title, true)]);
    assert_eq!(column(&library, Column::Tag(Field::Title)), 0);
    window.close();
    wait_for(|| !window.is_visible());

    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| settled(&library, 1, 0));
    let nav = &library.navigation;
    let sorted = || library.canvas.read_grid(Grid::sorting);
    assert_eq!(sorted(), [(artist, false)]);
    nav.choose(0, "Concerts");
    assert_eq!(sorted(), []);
    nav.choose(0, "My Library");
    assert_eq!(column(&library, Column::Tag(Field::Title)), 0);
    assert_eq!(sorted(), [(title, true)]);
    nav.choose(0, "This device");
    assert_eq!(sorted(), [(artist, true)]);
    nav.choose(0, "Album");
    assert_eq!(sorted(), [(title, false)]);
    window.close();
    wait_for(|| !window.is_visible());
}
