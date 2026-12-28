//! The heart and the stars of the player, which are saved in the file at once.

use std::{fs, path::Path};

use gtk::{gdk, prelude::*};
use media_organizer::{
    folder::Column,
    grid::CellId,
    tags::{self, Custom, Field, Fields, Use, Version},
};

use super::{
    Canvas, Library, activate, build, editor_dialog, enabled, field, input, names, paths,
    play::tag, playlist::add, respond, row, wait_for,
};
use crate::ui::{icons::Icon, testing::press_key};

/// Make songs favorites and rate them while they play, also several times in a row and in a file that
/// cannot be written.
pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let silence = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/playback/silence.flac");
    let [first, second] = ["first", "second"].map(|name| {
        let path = music.join(name).with_extension("flac");
        fs::copy(&silence, &path).unwrap();
        tag(&path, name);
        path
    });
    let rating = Fields::from([(Field::Rating, vec!["3.73".to_owned()])]);
    tags::write(&second, &rating, &Custom::default()).unwrap();
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for(|| library.summary.text() == "Music · 2 files");
    wait_for(|| library.state.borrow().is_idle());
    let player = &library.player;
    let press = |key| press_key(&player.stars, key, gdk::ModifierType::empty());
    let shows = |favorite, rating: &str| {
        player.favorite.is_active() == favorite
            && Icon::of(&player.favorite) == Some(Icon::Heart(favorite))
            && player.stars.tooltip_text().as_deref() == Some(rating)
    };
    assert!(!player.favorite.is_sensitive() && !player.stars.is_sensitive());

    add(&library, &["first.flac", "second.flac"]);
    input::double_click_row(&library.canvas, row(&library, "first.flac"));
    wait_for(|| player.favorite.is_sensitive() && player.stars.is_sensitive());
    assert!(shows(false, "Not rated"));
    // The bar shows it before the file has it. What changes in the meantime is saved after that.
    activate(&library, "favorite");
    assert!(shows(true, "Not rated"));
    assert_eq!(stored(&first), ["", ""]);
    for _ in 0..3 {
        assert!(press(gdk::Key::Right));
    }
    assert!(shows(true, "1.5 stars"));
    wait_for(|| stored(&first) == ["1", "1.5"]);
    // Both lists have the new values, and the song plays on.
    let songs = &player.playlist.canvas;
    wait_for(|| listed(&library.canvas, "first") == ["1", "1.5"]);
    wait_for(|| listed(songs, "first") == ["1", "1.5"]);
    assert!(shows(true, "1.5 stars") && enabled(&library, "stop"));
    activate(&library, "favorite");
    assert!(press(gdk::Key::Home));
    assert!(shows(false, "Not rated"));
    wait_for(|| stored(&first) == ["", ""]);
    wait_for(|| listed(&library.canvas, "first") == ["", ""]);

    // A rating between two steps goes to the next one either way.
    input::double_click_row(&library.canvas, row(&library, "second.flac"));
    wait_for(|| shows(false, "3.73 stars"));
    assert!(press(gdk::Key::Left));
    assert!(shows(false, "3.5 stars"));
    wait_for(|| stored(&second) == ["", "3.5"]);
    wait_for(|| listed(&library.canvas, "second") == ["", "3.5"]);

    browse(&library);

    // The tag editor may have other edits of the same file.
    input::click_row(&library.canvas, row(&library, "second.flac"));
    wait_for(|| enabled(&library, "edit-tags"));
    activate(&library, "edit-tags");
    let (editor, _) = editor_dialog("Edit Tags of 1 File");
    assert!(!enabled(&library, "favorite") && !player.stars.is_sensitive());
    assert!(shows(false, "3.5 stars"));
    editor.close();
    wait_for(|| enabled(&library, "favorite") && player.stars.is_sensitive());

    // What cannot be saved does not stay, and the user is told why. The player needs a good file, so it
    // has to have opened it by now, and it keeps the one that it has open.
    wait_for(|| !player.time.text().starts_with("0:00"));
    // Closing the editor starts a reread. Let it finish while the file still has its rating.
    wait_for(|| library.state.borrow().is_idle());
    let damaged = dir.path().join("damaged");
    fs::write(&damaged, b"not audio").unwrap();
    fs::rename(damaged, &second).unwrap();
    activate(&library, "favorite");
    assert!(shows(true, "3.5 stars"));
    respond("_Close");
    assert!(shows(false, "3.5 stars"));
    assert_eq!(fs::read(&second).unwrap(), b"not audio");

    only_in_library(&library, &first);
    hidden(&library);
    window.close();
    wait_for(|| !window.is_visible());
}

/// The navigation follows, with a rating between two steps in the lower one.
fn browse(library: &Library) {
    let navigation = &library.navigation;
    navigation.expand_below(&["Rating"], true);
    let halves = ["5", "4.5", "4", "3.5", "3", "2.5", "2", "1.5", "1", "0.5"];
    wait_for(|| navigation.below(&["Rating"]) == halves);
    navigation.choose_below(&["Rating", "3.5"]);
    wait_for(|| names(library) == ["second.flac"]);
    navigation.choose_below(&["Favorite"]);
    wait_for(|| names(library).is_empty());
    activate(library, "favorite");
    wait_for(|| names(library) == ["second.flac"]);
    // As after other edits, a file stays in the list until the user comes back to it.
    activate(library, "favorite");
    wait_for(|| listed(&library.canvas, "second") == ["", "3.5"]);
    navigation.choose_below(&["Rating", "3.5"]);
    navigation.choose_below(&["Favorite"]);
    wait_for(|| names(library).is_empty());
    navigation.choose_below(&["My Library", "Music"]);
    wait_for(|| names(library).len() == 2);
}

/// With fields that the app ignores, the library keeps the marks and the file stays as it is.
fn only_in_library(library: &Library, file: &Path) {
    let mut custom = library.custom_tags.current();
    let fields = [Field::Favorite, Field::Rating];
    custom.choose_for_all(&fields, Use::Ignore).unwrap();
    library.custom_tags.replace(&custom).unwrap();
    input::double_click_row(&library.canvas, row(library, "first.flac"));
    let stars = &library.player.stars;
    wait_for(|| stars.tooltip_text().as_deref() == Some("Not rated") && stars.is_sensitive());
    let state = || (fs::read(file).unwrap(), Version::at(file).unwrap().file_id);
    let before = state();
    activate(library, "favorite");
    assert!(press_key(stars, gdk::Key::End, gdk::ModifierType::empty()));
    wait_for(|| listed(&library.canvas, "first") == ["1", "5"]);
    assert_eq!(stored(file), ["", ""]);
    assert!(state() == before, "the file was replaced");
}

/// The bar has no place for tags that the user has hidden.
fn hidden(library: &Library) {
    let player = &library.player;
    let shown = || (player.favorite.is_visible(), player.stars.is_visible());
    assert_eq!(shown(), (true, true));
    let mut custom = library.custom_tags.current();
    custom.set_hidden(Field::Rating, true);
    library.custom_tags.replace(&custom).unwrap();
    wait_for(|| shown() == (true, false));
}

/// What a list has for the song with this title.
fn listed(canvas: &Canvas, title: &str) -> [String; 2] {
    canvas.read_grid(|grid| {
        let text = |record, tag| {
            let field = field(Column::Tag(tag));
            grid.value(CellId { record, field }).into_owned()
        };
        let mut records = (0..grid.rows()).filter_map(|row| grid.record_at(row));
        let song = records.find(|&record| text(record, Field::Title) == title);
        [Field::Favorite, Field::Rating].map(|tag| text(song.unwrap(), tag))
    })
}

fn stored(path: &Path) -> [String; 2] {
    let data = tags::read(path, &Custom::default()).unwrap();
    [Field::Favorite, Field::Rating].map(|field| data.in_file().values(field).concat())
}
