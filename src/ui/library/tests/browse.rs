//! The rows for the files of every library by artist, album and other tags.

use std::{fs, path::Path};

use gtk::prelude::*;
use slop_media_organizer::{
    folder::Column,
    grid::{CellId, RecordId},
    tags::{self, Custom, Field, Fields},
};

use super::{
    Library, activate, build, editor_dialog, enabled, field, input, names, paths, refresh, respond,
    row, selected, text, wait_for,
};

const BJORK: [&str; 3] = ["Artist", "B", "Björk"];

/// The groups of names, which all show whether or not a name is in them.
fn groups(after: &[&str]) -> Vec<String> {
    let letters = ('A'..='Z').map(|letter| letter.to_string());
    let last = ["Other"].iter().chain(after);
    ["0-9".to_owned()]
        .into_iter()
        .chain(letters)
        .chain(last.map(|name| (*name).to_owned()))
        .collect()
}

/// Write one value per field. `None` removes a field.
fn tag(path: &Path, values: &[(Field, &str)]) {
    let values = values.iter().map(|(field, text)| {
        let values = text.split("; ").filter(|value| !value.is_empty());
        (*field, values.map(str::to_owned).collect())
    });
    tags::write(path, &Fields::from_iter(values), &Custom::default()).unwrap();
}

/// Browse by artist, album and other tags, edit a file so that it belongs elsewhere, and see the
/// rows follow the files while the tree and the list keep their place.
pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir_all(&music).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    for (name, artist, sort, album, genre, date) in [
        ("a.flac", "Björk", "", "Debut", "Pop; House", "1993-07-05"),
        ("b.flac", "Björk", "", "Post", "Pop", "1995"),
        (
            "c.flac",
            "Björk; The Thom",
            "Björk; Thom, The",
            "Songs",
            "Pop",
            "2001",
        ),
        ("d.flac", "", "", "", "", ""),
    ] {
        let path = music.join(name);
        fs::copy(&fixture, &path).unwrap();
        tag(
            &path,
            &[
                (Field::Artist, artist),
                (Field::ArtistSort, sort),
                (Field::Album, album),
                (Field::Genre, genre),
                (Field::ReleaseDate, date),
            ],
        );
    }
    fs::write(music.join("broken.mp3"), b"not audio").unwrap();
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for(|| library.summary.text() == "Music · 5 files");
    wait_for(|| library.state.borrow().pending.is_empty());

    letters_and_files(&library);
    genres_and_years(&library);
    recordings_and_types(&library, &music);
    edited_files(&library);
    files_on_disk(&library, &music);
    search_count(&library, &music);
    long_list(&library, &music);
    sort_orders(&library, &music);
    window.close();
    wait_for(|| !window.is_visible());

    // The window starts with every file and the library folders in view.
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| library.summary.text() == "Entire collection · 6 files");
    let navigation = &library.navigation;
    assert_eq!(navigation.below(&["My Library"]), ["Music"]);
    navigation.expand_below(&BJORK[..1], true);
    wait_for(|| navigation.below(&BJORK[..1]).len() == 28);
    navigation.expand_below(&BJORK[..2], true);
    wait_for(|| navigation.below(&BJORK[..2]) == ["Bjork", "Björk"]);
    wait_for(|| library.state.borrow().pending.is_empty());

    // Forgetting the files takes their values along, but not the letters.
    let menu = navigation.right_click(1, "Music").expect("a menu opens");
    let (_, action, target) = super::menu_items(&menu.menu_model().unwrap()).remove(1);
    menu.activate_action(&action, Some(&target)).unwrap();
    respond("Remove from Library");
    wait_for(|| library.state.borrow().roots.is_empty());
    wait_for(|| !navigation.is_expandable(&BJORK[..2]));
    assert_eq!(navigation.below(&BJORK[..1]), groups(&[]));
    window.close();
    wait_for(|| !window.is_visible());
}

/// Choose a row and wait for the summary of its files.
fn choose(library: &Library, names: &[&str], summary: &str) {
    library.navigation.choose_below(names);
    wait_for(|| library.summary.text() == summary);
    assert!(!library.navigation.subfolders.is_sensitive());
}

/// Every letter has a row, where names are by their sort order. Each row lists its files, and
/// those without a name are in a row of their own. The row above the letters lists nothing.
fn letters_and_files(library: &Library) {
    let navigation = &library.navigation;
    choose(
        library,
        &["Artist"],
        "Choose a row under Artist to list its files",
    );
    assert_eq!(names(library), [""; 0]);
    navigation.expand_below(&["Artist"], true);
    wait_for(|| navigation.below(&["Artist"]) == groups(&["No Artist"]));
    let expandable = |group: &str| navigation.is_expandable(&["Artist", group]);
    assert!(expandable("B") && expandable("T"));
    assert!(!expandable("A") && !expandable("Other"), "no name is there");
    choose(library, &["Artist", "A"], "A · 0 files");
    choose(library, &["Artist", "B"], "B · 3 files");
    choose(library, &["Artist", "T"], "T · 1 file");
    navigation.expand_below(&["Artist", "T"], true);
    wait_for(|| navigation.below(&["Artist", "T"]) == ["The Thom"]);
    choose(library, &["Artist", "T", "The Thom"], "The Thom · 1 file");
    assert_eq!(names(library), ["c.flac"]);
    navigation.expand_below(&BJORK[..2], true);
    wait_for(|| navigation.below(&BJORK[..2]) == ["Björk"]);
    choose(library, &BJORK, "Björk · 3 files");
    choose(library, &["Artist", "No Artist"], "No Artist · 1 file");
    assert_eq!(names(library), ["d.flac"], "not the file that is not audio");
    navigation.expand_below(&["Artist", "No Artist"], true);
    wait_for(|| navigation.below(&["Artist", "No Artist"]) == ["No Album"]);

    for (row, none) in [
        ("Album artist", "No Album Artist"),
        ("Album", "No Album"),
        ("Label", "No Label"),
        ("Title", "No Title"),
    ] {
        navigation.expand_below(&[row], true);
        wait_for(|| navigation.below(&[row]) == groups(&[none]));
        navigation.expand_below(&[row], false);
    }
    navigation.expand_below(&["Album"], true);
    wait_for(|| navigation.below(&["Album"]).len() == 29);
    assert!(!navigation.is_expandable(&["Album", "No Album"]));
    navigation.expand_below(&["Album", "D"], true);
    wait_for(|| navigation.below(&["Album", "D"]) == ["Debut"]);
    assert!(!navigation.is_expandable(&["Album", "D", "Debut"]));
    navigation.expand_below(&["Album"], false);
}

/// Genres have their artists below them, and decades their years.
fn genres_and_years(library: &Library) {
    let navigation = &library.navigation;
    navigation.expand_below(&["Genre"], true);
    wait_for(|| navigation.below(&["Genre"]) == ["House", "Pop", "No Genre"]);
    let songs = ["Genre", "Pop", "Björk", "Songs"];
    navigation.expand_below(&songs[..2], true);
    wait_for(|| navigation.below(&songs[..2]) == ["Björk", "The Thom"]);
    navigation.expand_below(&songs[..3], true);
    wait_for(|| navigation.below(&songs[..3]) == ["Debut", "Post", "Songs"]);
    choose(library, &songs, "Songs · 1 file");
    assert_eq!(names(library), ["c.flac"]);
    assert!(navigation.is_expandable(&songs[..3]));
    assert!(
        !navigation.is_expandable(&songs),
        "albums are the last level"
    );

    // Collapsing a row above the chosen one chooses that row.
    navigation.expand_below(&songs[..2], false);
    wait_for(|| library.summary.text() == "Pop · 3 files");
    navigation.expand_below(&songs[..1], false);
    wait_for(|| library.summary.text() == "Choose a row under Genre to list its files");

    navigation.expand_below(&["Release year"], true);
    let decades = ["1990s", "2000s", "No Release Year"];
    wait_for(|| navigation.below(&["Release year"]) == decades);
    let year = ["Release year", "1990s", "1993"];
    choose(library, &year[..2], "1990s · 2 files");
    navigation.expand_below(&year[..2], true);
    wait_for(|| navigation.below(&year[..2]) == ["1993", "1995"]);
    choose(library, &year, "1993 · 1 file");
    assert_eq!(names(library), ["a.flac"]);
    navigation.expand_below(&year, true);
    wait_for(|| navigation.below(&year) == ["Debut"]);
    navigation.expand_below(&["Release year"], false);
    wait_for(|| library.summary.text() == "Choose a row under Release year to list its files");
}

/// Years of recording have their albums below them, and so have release types, under the first
/// characters that are there. A file is under each of its types.
fn recordings_and_types(library: &Library, music: &Path) {
    let navigation = &library.navigation;
    let retag = |name: &str, field: Field, value: &str| {
        tag(&music.join(name), &[(field, value)]);
        refresh(library);
        wait_for(|| library.state.borrow().pending.is_empty());
    };
    retag("a.flac", Field::RecordingDate, "1992-11");
    navigation.expand_below(&["Recording year"], true);
    wait_for(|| navigation.below(&["Recording year"]) == ["1990s", "No Recording Year"]);
    let year = ["Recording year", "1990s", "1992"];
    navigation.expand_below(&year[..2], true);
    wait_for(|| navigation.below(&year[..2]) == ["1992"]);
    choose(library, &year, "1992 · 1 file");
    assert_eq!(names(library), ["a.flac"]);
    navigation.expand_below(&year, true);
    wait_for(|| navigation.below(&year) == ["Debut"]);
    navigation.expand_below(&["Recording year"], false);

    for (name, types) in [
        ("a.flac", "Album"),
        ("b.flac", "album; live"),
        ("c.flac", "ep"),
    ] {
        retag(name, Field::ReleaseType, types);
    }
    navigation.expand_below(&["Release type"], true);
    let types = ["Album", "EP", "Live", "No Release Type"];
    wait_for(|| navigation.below(&["Release type"]) == types);
    let post = ["Release type", "Live", "P", "Post"];
    choose(library, &["Release type", "Album"], "Album · 2 files");
    navigation.expand_below(&["Release type", "Album"], true);
    wait_for(|| navigation.below(&["Release type", "Album"]) == ["D", "P"]);
    navigation.expand_below(&post[..2], true);
    wait_for(|| navigation.below(&post[..2]) == ["P"]);
    navigation.expand_below(&post[..3], true);
    wait_for(|| navigation.below(&post[..3]) == ["Post"]);
    assert!(!navigation.is_expandable(&post));
    choose(library, &post[..3], "P · 1 file");

    // The chosen letter stays without a file until another row is chosen.
    retag("b.flac", Field::ReleaseType, "album");
    assert_eq!(navigation.below(&post[..2]), ["P"]);
    assert_eq!(navigation.name(), "P");
    choose(library, &["Release type", "EP"], "EP · 1 file");
    assert_eq!(names(library), ["c.flac"]);
    wait_for(|| navigation.below(&["Release type"]) == ["Album", "EP", "No Release Type"]);
    navigation.expand_below(&["Release type"], false);
}

/// A file edited so that it leaves the chosen album stays in the list, and the album's row in
/// the tree, until another row is chosen. The new artist shows at once.
fn edited_files(library: &std::rc::Rc<Library>) {
    let navigation = &library.navigation;
    navigation.expand_below(&BJORK, true);
    wait_for(|| navigation.below(&BJORK) == ["Debut", "Post", "Songs"]);
    choose(library, &["Artist", "B", "Björk", "Post"], "Post · 1 file");
    edit_artist(library, "b.flac", "Bjork");
    assert_eq!(navigation.below(&BJORK[..2]), ["Bjork", "Björk"]);
    assert_eq!(library.summary.text(), "Post · 1 of 1 file selected");
    assert_eq!(selected(library), ["b.flac"]);
    assert_eq!(navigation.below(&BJORK), ["Debut", "Post", "Songs"]);

    navigation.choose_below(&["Artist", "B", "Bjork"]);
    wait_for(|| library.summary.text() == "Bjork · 1 of 1 file selected");
    wait_for(|| navigation.below(&BJORK) == ["Debut", "Songs"]);

    // The first name under a letter and the last one that leaves it. The letter's row changes
    // both times, while it and the row below it stay chosen.
    let a = ["Artist", "A"];
    edit_artist(library, "b.flac", "Anna");
    assert!(navigation.is_expandable(&a));
    navigation.expand_below(&a, true);
    wait_for(|| navigation.below(&a) == ["Anna"]);
    choose(library, &a, "A · 1 of 1 file selected");
    choose(
        library,
        &["Artist", "A", "Anna"],
        "Anna · 1 of 1 file selected",
    );
    edit_artist(library, "b.flac", "Bjork");
    assert_eq!(library.summary.text(), "Anna · 1 of 1 file selected");
    assert_eq!(navigation.below(&a), ["Anna"]);
    navigation.choose_below(&a);
    wait_for(|| library.summary.text() == "A · 0 files");
    wait_for(|| !navigation.is_expandable(&a));
    assert_eq!(navigation.name(), "A");
    assert_eq!(library.summary.text(), "A · 0 files");
}

/// Change the artist of the file with this name, which is in the list, in the tag editor.
fn edit_artist(library: &std::rc::Rc<Library>, name: &str, artist: &str) {
    input::click_row(&library.canvas, row(library, name));
    wait_for(|| selected(library) == [name] && enabled(library, "edit-tags"));
    activate(library, "edit-tags");
    let (dialog, view) = editor_dialog("Edit Tags of 1 File");
    wait_for(|| view.status.text().is_empty());
    let cell = CellId {
        record: RecordId(0),
        field: field(Column::Tag(Field::Artist)),
    };
    view.canvas
        .with_grid(|grid| assert!(grid.edit(cell, artist)));
    dialog.activate_action("batch.save", None).unwrap();
    wait_for(|| !dialog.is_visible());
    let artists = Column::Tag(Field::Artist);
    wait_for(|| text(library, name, artists) == artist);
    wait_for(|| library.state.borrow().pending.is_empty());
    wait_for(|| !library.state.borrow().values_changed);
}

/// Files that a refresh finds or reads again join the list of the value they have now, and the
/// tree keeps its expanded rows.
fn files_on_disk(library: &Library, music: &Path) {
    let navigation = &library.navigation;
    choose(library, &BJORK, "Björk · 2 files");
    input::click_row(&library.canvas, row(library, "c.flac"));
    fs::copy(music.join("a.flac"), music.join("e.flac")).unwrap();
    tag(&music.join("e.flac"), &[(Field::Album, "Vespertine")]);
    tag(&music.join("d.flac"), &[(Field::Artist, "Björk")]);
    refresh(library);
    wait_for(|| library.state.borrow().pending.is_empty());
    wait_for(|| library.summary.text() == "Björk · 1 of 4 files selected");
    assert_eq!(selected(library), ["c.flac"]);
    assert_eq!(navigation.below(&["Artist"]), groups(&[]), "all have one");
    assert_eq!(navigation.below(&BJORK[..2]), ["Bjork", "Björk"]);
    let albums = ["Debut", "Songs", "Vespertine", "No Album"];
    assert_eq!(navigation.below(&BJORK), albums);
}

/// Under a search, the summary counts the files of the chosen value as they come and go.
fn search_count(library: &Library, music: &Path) {
    library.search.set_text("debut");
    wait_for(|| library.summary.text() == "Björk · 1 of 4 files found");
    assert_eq!(names(library), ["a.flac"]);
    let refresh = || {
        super::refresh(library);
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
    let row = "Choose a row with fewer";
    let retag = |name: &str, field: Field, value: &str| tag(&music.join(name), &[(field, value)]);
    let refresh = || {
        super::refresh(library);
        wait_for(|| library.state.borrow().pending.is_empty());
        library.summary.text()
    };
    assert_eq!(library.summary.text(), hidden("3 files", row));
    retag("c.flac", Field::Title, "Again");
    retag("a.flac", Field::Artist, "Björk");
    assert_eq!(refresh(), hidden("4 files", row));
    retag("a.flac", Field::Artist, "Thom");
    assert_eq!(refresh(), hidden("3 files", row));

    for name in ["c.flac", "d.flac", "e.flac"] {
        retag(name, Field::Title, "Live");
    }
    refresh();
    library.search.set_text("live");
    let words = "Search for more words";
    wait_for(|| library.summary.text() == hidden("3 found files", words));
    retag("d.flac", Field::Title, "Studio");
    refresh();
    wait_for(|| library.summary.text() == "Björk · 2 of 3 files found");
    assert_eq!(names(library), ["c.flac", "e.flac"]);
    library.end_search();
    wait_for(|| library.summary.text() == hidden("3 files", row));
    retag("d.flac", Field::Artist, "Thom");
    refresh();
    wait_for(|| library.summary.text() == "Björk · 2 files");
    for name in ["a.flac", "d.flac"] {
        retag(name, Field::Artist, "Björk");
    }
    assert_eq!(refresh(), hidden("4 files", row));
    library.state.borrow_mut().max_rows = 1_000_000;
    library.show_scope();
    wait_for(|| library.summary.text() == "Björk · 4 files");
}

/// Names that get another sort order move to its letter. The list of that letter gains their
/// files, and the one of the old letter keeps them until another row is chosen.
fn sort_orders(library: &Library, music: &Path) {
    let navigation = &library.navigation;
    let retag = |field: Field, value: &str| {
        tag(&music.join("b.flac"), &[(field, value)]);
        super::refresh(library);
        wait_for(|| library.state.borrow().pending.is_empty());
    };
    let b = ["Artist", "B"];
    retag(Field::Artist, "The Band");
    wait_for(|| navigation.below(&b) == ["Björk"]);
    choose(library, &b, "B · 4 files");
    retag(Field::ArtistSort, "Band, The");
    wait_for(|| navigation.below(&b) == ["The Band", "Björk"]);
    wait_for(|| library.summary.text() == "B · 5 files");
    assert!(names(library).contains(&"b.flac".to_owned()));

    retag(Field::ArtistSort, "Carl");
    wait_for(|| navigation.below(&b) == ["Björk"]);
    assert_eq!(library.summary.text(), "B · 5 files");
    // Neither the sort order nor the file belongs to the letter by now.
    retag(Field::ArtistSort, "");
    assert_eq!(library.summary.text(), "B · 5 files");

    // The count is of the files in the group, whether or not the search finds them.
    library.search.set_text("no file has this");
    wait_for(|| library.summary.text() == "B · 0 of 4 files found");
    retag(Field::ArtistSort, "Band, The");
    wait_for(|| library.summary.text() == "B · 0 of 5 files found");
    retag(Field::ArtistSort, "");
    wait_for(|| library.summary.text() == "B · 0 of 4 files found");
    retag(Field::Artist, "Bjork");
    wait_for(|| library.summary.text() == "B · 0 of 5 files found");
    library.end_search();
    wait_for(|| library.summary.text() == "B · 5 files");
}
