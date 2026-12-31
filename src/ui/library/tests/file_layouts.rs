//! Only additional libraries and their folders have columns of their own in Files and Edit Tags.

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
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for_library(&library, 1, 0);
    // With just one library, a change still follows us everywhere.
    assert_eq!(column(&library, Column::Tag(Field::Title)), 0);
    input::drag_column(&library.canvas, 1, -DEFAULT_WIDTH);
    assert!(library.navigation.select(&Target::All));
    assert_eq!(column(&library, Column::Tag(Field::Title)), 1);
    window.close();
    wait_for(|| !window.is_visible());

    // An index with two libraries and the column file from before the change.
    let second = store.name_library(None, "Concerts").unwrap().id;
    let live = dir.path().join("Live");
    fs::create_dir(&live).unwrap();
    fs::copy(music.join("a.flac"), live.join("b.flac")).unwrap();
    store.add_root(second, &live).unwrap();
    fs::write(
        &paths.editor_columns,
        "[Layout]\norder=album,artist,title\nshown=album,artist,title\n",
    )
    .unwrap();
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for_library(&library, 2, 0);
    let nav = &library.navigation;
    let canvas = &library.canvas;
    let sorting = || canvas.read_grid(Grid::sorting);
    let artist = field(Column::Tag(Field::Artist));
    let title = field(Column::Tag(Field::Title));
    input::click_heading(canvas, 0);
    assert_eq!(sorting(), [(artist, false)]);
    assert!(nav.select(&Target::Library(first)));
    assert_eq!(sorting(), [(artist, false)]);
    input::click_heading(canvas, 1);
    input::click_heading(canvas, 1);
    // Leave before the idle callback has saved the latest change.
    input::drag_column(canvas, 1, -DEFAULT_WIDTH - 20);
    assert!(nav.select(&Target::Library(second)));
    assert_eq!(column(&library, Column::Tag(Field::Title)), 1);
    assert_eq!(sorting(), []);
    input::click_heading(canvas, 0);
    input::click_heading(canvas, 0);
    editor(&library, Field::Album, true);
    nav.expand(0, "Concerts", true);
    nav.choose(1, "Live");
    assert_eq!(sorting(), [(artist, true)]);
    editor(&library, Field::Artist, false);
    assert_eq!(column(&library, Column::Tag(Field::Title)), 1);
    nav.choose(0, "This device");
    assert_eq!(sorting(), [(title, true)]);
    assert_eq!(column(&library, Column::Tag(Field::Title)), 0);
    nav.choose(0, "Artist");
    assert_eq!(sorting(), [(title, true)]);
    input::click_heading(canvas, 1);
    nav.choose(0, "Album");
    assert_eq!(sorting(), [(artist, false)]);
    nav.expand(0, "My Library", true);
    nav.choose(1, "Music");
    assert_eq!(sorting(), [(artist, false)]);
    assert_eq!(column(&library, Column::Tag(Field::Title)), 0);
    nav.choose(0, "Entire collection");
    editor(&library, Field::Album, false);
    window.close();
    wait_for(|| !window.is_visible());

    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for_library(&library, 2, 0);
    let nav = &library.navigation;
    let sorted = || library.canvas.read_grid(Grid::sorting);
    assert_eq!(sorted(), []);
    nav.choose(0, "Concerts");
    assert_eq!(sorted(), [(artist, true)]);
    editor(&library, Field::Artist, false);
    nav.choose(0, "My Library");
    assert_eq!(column(&library, Column::Tag(Field::Title)), 0);
    assert_eq!(sorted(), []);
    nav.choose(0, "This device");
    assert_eq!(sorted(), []);
    nav.choose(0, "Album");
    assert_eq!(sorted(), []);
    window.close();
    wait_for(|| !window.is_visible());
}

/// Open the same file from different rows in Navigation. Edit Tags has its own columns, and
/// the first time, Concerts takes a copy of the shared ones of that table.
fn editor(library: &Library, expected: Field, change: bool) {
    select(library, &["b.flac"]);
    wait_for(|| enabled(library, "edit-tags"));
    activate(library, "edit-tags");
    let (window, view) = editor_dialog("Edit Tags of 1 File");
    wait_for(|| view.frame.status.text().is_empty());
    let first = || view.canvas.read_grid(|grid| grid.field(0));
    assert_eq!(first(), field(Column::Tag(expected)));
    if change {
        input::drag_column(&view.canvas, 1, -DEFAULT_WIDTH - 20);
        assert_eq!(first(), field(Column::Tag(Field::Artist)));
    }
    window.close();
    wait_for(|| !window.is_visible() && library.editor().is_none());
}
