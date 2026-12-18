//! The rows of a library for its artists, albums and genres.

use std::{fs, path::Path};

use gtk::prelude::*;
use slop_media_organizer::{
    folder::Column,
    grid::{CellId, RecordId},
    tags::{self, Custom, Field, Fields},
};

use super::{
    Library, Paths, activate, build, editor_dialog, field, input, names, places, respond, row,
    selected, wait_for,
};

const ARTISTS: [&str; 2] = ["My Library", "Artists"];

/// Write one value per field. `None` removes a field.
fn tag(path: &Path, values: &[(Field, &str)]) {
    let values = values.iter().map(|(field, text)| {
        let values = text.split("; ").filter(|value| !value.is_empty());
        (*field, values.map(str::to_owned).collect())
    });
    tags::write(path, &Fields::from_iter(values), &Custom::default()).unwrap();
}

/// Browse a library by artist, album and genre, edit a file so that it belongs elsewhere, and
/// see the rows follow the files while the tree and the list keep their place.
pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir_all(&music).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    for (name, artist, album, genre) in [
        ("a.flac", "Björk", "Debut", "Pop; House"),
        ("b.flac", "Björk", "Post", "Pop"),
        ("c.flac", "Björk; Thom", "Songs", "Pop"),
        ("d.flac", "", "", ""),
    ] {
        let path = music.join(name);
        fs::copy(&fixture, &path).unwrap();
        tag(
            &path,
            &[
                (Field::Artist, artist),
                (Field::Album, album),
                (Field::Genre, genre),
            ],
        );
    }
    fs::write(music.join("broken.mp3"), b"not audio").unwrap();
    let paths = Paths {
        database: dir.path().join("data/library.sqlite3"),
        columns: dir.path().join("config/library-columns.ini"),
        editor_columns: dir.path().join("config/columns.ini"),
        places: places(dir.path()),
    };
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for(|| library.summary.text() == "Music · 5 files");
    wait_for(|| library.state.borrow().pending.is_empty());

    rows_and_files(&library);
    edited_files(&library);
    files_on_disk(&library, &music);
    search_count(&library, &music);
    long_list(&library, &music);
    window.close();
    wait_for(|| !window.is_visible());

    // A library starts with its library folders in view.
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| library.summary.text() == "My Library · 6 files");
    assert_eq!(
        library.navigation.below(&["My Library", "Folders"]),
        ["Music"]
    );
    library.navigation.expand_below(&ARTISTS, true);
    wait_for(|| library.navigation.below(&ARTISTS) == ["Bjork", "Björk"]);
    wait_for(|| library.state.borrow().pending.is_empty());

    // Forgetting the files takes their values along.
    library
        .navigation
        .choose_below(&["My Library", "Folders", "Music"]);
    activate(&library, "remove-folder");
    respond("Remove from Library");
    wait_for(|| library.state.borrow().roots.is_empty());
    wait_for(|| library.navigation.below(&ARTISTS).is_empty());
    window.close();
    wait_for(|| !window.is_visible());
}

/// Each row lists its files, and those without a value are in a row of their own.
fn rows_and_files(library: &Library) {
    let navigation = &library.navigation;
    assert_eq!(
        navigation.below(&["My Library"]),
        ["Artists", "Album Artists", "Albums", "Genres", "Folders"]
    );
    let choose = |names: &[&str], summary: &str| {
        navigation.choose_below(names);
        wait_for(|| library.summary.text() == summary);
        assert!(!navigation.subfolders.is_sensitive());
    };
    choose(&ARTISTS, "Artists · 5 files");
    choose(&["My Library", "Folders"], "Folders · 5 files");
    navigation.expand_below(&ARTISTS, true);
    wait_for(|| navigation.below(&ARTISTS) == ["Björk", "Thom", "No Artist"]);
    choose(&["My Library", "Artists", "Björk"], "Björk · 3 files");
    choose(&["My Library", "Artists", "Thom"], "Thom · 1 file");
    assert_eq!(names(library), ["c.flac"]);
    choose(
        &["My Library", "Artists", "No Artist"],
        "No Artist · 1 file",
    );
    assert_eq!(names(library), ["d.flac"], "not the file that is not audio");

    navigation.expand_below(&["My Library", "Album Artists"], true);
    wait_for(|| navigation.below(&["My Library", "Album Artists"]) == ["No Album Artist"]);
    navigation.expand_below(&["My Library", "Albums"], true);
    wait_for(|| {
        navigation.below(&["My Library", "Albums"]) == ["Debut", "Post", "Songs", "No Album"]
    });
    navigation.expand_below(&["My Library", "Genres"], true);
    let genres = ["House", "Pop", "No Genre"];
    wait_for(|| navigation.below(&["My Library", "Genres"]) == genres);
    navigation.expand_below(&["My Library", "Genres", "Pop"], true);
    wait_for(|| navigation.below(&["My Library", "Genres", "Pop"]) == ["Björk", "Thom"]);
    navigation.expand_below(&["My Library", "Genres", "Pop", "Björk"], true);
    let albums = ["Debut", "Post", "Songs"];
    wait_for(|| navigation.below(&["My Library", "Genres", "Pop", "Björk"]) == albums);
    let songs = ["My Library", "Genres", "Pop", "Björk", "Songs"];
    choose(&songs, "Songs · 1 file");
    assert_eq!(names(library), ["c.flac"]);
    assert!(navigation.is_expandable(&songs[..4]));
    assert!(
        !navigation.is_expandable(&songs),
        "albums are the last level"
    );

    // Collapsing a row above the chosen one chooses that row.
    navigation.expand_below(&["My Library", "Genres", "Pop"], false);
    wait_for(|| library.summary.text() == "Pop · 3 files");
    navigation.expand_below(&["My Library", "Genres"], false);
    wait_for(|| library.summary.text() == "Genres · 5 files");
}

/// A file edited so that it leaves the chosen album stays in the list, and the album's row in
/// the tree, until another row is chosen. The new artist shows at once.
fn edited_files(library: &std::rc::Rc<Library>) {
    let navigation = &library.navigation;
    let bjork = ["My Library", "Artists", "Björk"];
    navigation.expand_below(&bjork, true);
    wait_for(|| navigation.below(&bjork) == ["Debut", "Post", "Songs"]);
    navigation.choose_below(&["My Library", "Artists", "Björk", "Post"]);
    wait_for(|| library.summary.text() == "Post · 1 file");
    input::click_row(&library.canvas, row(library, "b.flac"));
    wait_for(|| library.summary.text() == "Post · 1 of 1 file selected");
    activate(library, "edit-tags");
    let (dialog, view) = editor_dialog("Edit Tags of 1 File");
    wait_for(|| view.status.text() == "1 file");
    let artist = CellId {
        record: RecordId(0),
        field: field(Column::Tag(Field::Artist)),
    };
    view.canvas
        .with_grid(|grid| assert!(grid.edit(artist, "Bjork")));
    dialog.activate_action("batch.save", None).unwrap();
    wait_for(|| !dialog.is_visible());
    let artists = ["Bjork", "Björk", "Thom", "No Artist"];
    wait_for(|| navigation.below(&ARTISTS) == artists);
    wait_for(|| library.state.borrow().pending.is_empty());
    assert_eq!(library.summary.text(), "Post · 1 of 1 file selected");
    assert_eq!(selected(library), ["b.flac"]);
    assert_eq!(navigation.below(&bjork), ["Debut", "Post", "Songs"]);

    navigation.choose_below(&["My Library", "Artists", "Bjork"]);
    wait_for(|| library.summary.text() == "Bjork · 1 of 1 file selected");
    wait_for(|| navigation.below(&bjork) == ["Debut", "Songs"]);
}

/// Files that a refresh finds or reads again join the list of the value they have now, and the
/// tree keeps its expanded rows.
fn files_on_disk(library: &Library, music: &Path) {
    let navigation = &library.navigation;
    navigation.choose_below(&["My Library", "Artists", "Björk"]);
    wait_for(|| library.summary.text() == "Björk · 2 files");
    input::click_row(&library.canvas, row(library, "c.flac"));
    fs::copy(music.join("a.flac"), music.join("e.flac")).unwrap();
    tag(&music.join("e.flac"), &[(Field::Album, "Vespertine")]);
    tag(&music.join("d.flac"), &[(Field::Artist, "Björk")]);
    activate(library, "refresh");
    wait_for(|| library.state.borrow().pending.is_empty());
    wait_for(|| library.summary.text() == "Björk · 1 of 4 files selected");
    assert_eq!(selected(library), ["c.flac"]);
    assert_eq!(navigation.below(&ARTISTS), ["Bjork", "Björk", "Thom"]);
    assert_eq!(
        navigation.below(&["My Library", "Artists", "Björk"]),
        ["Debut", "Songs", "Vespertine", "No Album"]
    );
}

/// Under a search, the summary counts the files of the chosen value as they come and go.
fn search_count(library: &Library, music: &Path) {
    library.search.set_text("debut");
    wait_for(|| library.summary.text() == "Björk · 1 of 4 files found");
    assert_eq!(names(library), ["a.flac"]);
    let refresh = || {
        activate(library, "refresh");
        wait_for(|| library.state.borrow().pending.is_empty());
    };
    tag(&music.join("c.flac"), &[(Field::Artist, "Thom")]);
    refresh();
    wait_for(|| library.summary.text() == "Björk · 1 of 3 files found");
    tag(&music.join("c.flac"), &[(Field::Artist, "Björk")]);
    tag(&music.join("a.flac"), &[(Field::Artist, "Thom")]);
    refresh();
    // The listed file stays until the list is made again.
    wait_for(|| library.summary.text() == "Björk · 1 of 4 files found");
    library.end_search();
    wait_for(|| library.summary.text() == "Björk · 3 files");
}

/// A list too long to show counts the files of the chosen value as they come and go, also under a
/// search, and shows them once they fit.
fn long_list(library: &Library, music: &Path) {
    library.state.borrow_mut().max_rows = 2;
    library.show_scope();
    let hidden = |files: &str, advice: &str| {
        format!("Björk has {files}, more than the 2 a list can show. {advice}.")
    };
    let folder = "Choose a folder with fewer";
    let retag = |name: &str, field: Field, value: &str| tag(&music.join(name), &[(field, value)]);
    let refresh = || {
        activate(library, "refresh");
        wait_for(|| library.state.borrow().pending.is_empty());
        library.summary.text()
    };
    assert_eq!(library.summary.text(), hidden("3 files", folder));
    retag("c.flac", Field::Title, "Again");
    retag("a.flac", Field::Artist, "Björk");
    assert_eq!(refresh(), hidden("4 files", folder));
    retag("a.flac", Field::Artist, "Thom");
    assert_eq!(refresh(), hidden("3 files", folder));

    for name in ["c.flac", "d.flac", "e.flac"] {
        retag(name, Field::Comment, "Live");
    }
    refresh();
    library.search.set_text("live");
    let words = "Search for more words";
    wait_for(|| library.summary.text() == hidden("3 found files", words));
    retag("d.flac", Field::Comment, "Studio");
    refresh();
    wait_for(|| library.summary.text() == "Björk · 2 of 3 files found");
    assert_eq!(names(library), ["c.flac", "e.flac"]);
    library.end_search();
    wait_for(|| library.summary.text() == hidden("3 files", folder));
    retag("d.flac", Field::Artist, "Thom");
    refresh();
    wait_for(|| library.summary.text() == "Björk · 2 files");
    for name in ["a.flac", "d.flac"] {
        retag(name, Field::Artist, "Björk");
    }
    assert_eq!(refresh(), hidden("4 files", folder));
    library.state.borrow_mut().max_rows = 1_000_000;
    library.show_scope();
    wait_for(|| library.summary.text() == "Björk · 4 files");
}
