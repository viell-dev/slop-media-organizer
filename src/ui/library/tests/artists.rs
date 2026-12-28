//! **Multiple Artists** and **Multiple Values** in the settings, and what the tag editor makes of it.

use std::{fs, path::Path};

use gtk::prelude::*;
use media_organizer::{
    folder::Column,
    grid::{CellId, RecordId, Select},
    tags::{self, Custom, Field, Fields},
};

use super::{
    Library, build, field, paths, settings::Dialog, tag_settings::open_editor, text, wait_for,
    wait_for_library,
};
use crate::ui::{library::Paths, opened, settings::Settings, widgets};

const ARTIST: &str = "Paper & Glass feat. Kim";

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let song = music.join("a.flac");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    fs::copy(fixture, &song).unwrap();
    let tags = [
        (Field::Title, "One"),
        (Field::Artist, ARTIST),
        (Field::Genre, "Folk/Rock,Blues;Jazz"),
    ];
    let tags = tags.map(|(field, text)| (field, vec![text.to_owned()]));
    tags::write(&song, &Fields::from(tags), &Custom::default()).unwrap();
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music));
    window.present();
    wait_for_library(&library, 1, 0);
    joiners(&library);
    names(&library);
    kept(&library, &paths);
    split(&library, &paths, &song);
    wait_for(|| super::enabled(&library, "settings"));
    other_values(&library, &paths, &song);
    window.close();
    wait_for(|| !window.is_visible());
}

fn open(library: &Library) -> Dialog {
    let dialog = Dialog::open(library);
    dialog.choose("Multiple Artists");
    dialog
}

/// A button of one of the two lists, which have the same ones.
fn press(dialog: &Dialog, list: usize, label: &str) {
    let buttons = dialog.page::<gtk::Button>().into_iter();
    let mut buttons = buttons.filter(|button| button.label().is_some_and(|text| text == label));
    buttons.nth(list).unwrap().emit_clicked();
}

/// The row of a joiner: its text, its replacement and whether it is in sort orders.
fn row(dialog: &Dialog, index: i32) -> (String, String, bool) {
    let list = dialog.page::<gtk::ListBox>().remove(0);
    let row = list.row_at_index(index).unwrap();
    let labels = widgets::<gtk::Label>(&row);
    let check = widgets::<gtk::CheckButton>(&row).remove(0);
    let text = |label: &gtk::Label| label.text().to_string();
    (text(&labels[0]), text(&labels[1]), check.is_active())
}

fn joiners(library: &Library) {
    let dialog = open(library);
    let list = dialog.page::<gtk::ListBox>().remove(0);
    let entries = dialog.page::<gtk::Entry>();
    let usual = Settings::default().splitting.joiners.len();
    let usual = i32::try_from(usual).unwrap();
    assert_eq!(row(&dialog, 0), (", ".into(), String::new(), false));
    assert_eq!(entries[0].text(), ", ", "the first one is selected");

    press(&dialog, 0, "Add");
    let new = list.selected_row().unwrap();
    assert_eq!(new.index(), usual);
    entries[0].set_text(" y ");
    entries[1].set_text(" & ");
    assert_eq!(row(&dialog, usual), (" y ".into(), " & ".into(), true));
    new.activate();
    assert!(!row(&dialog, usual).2);
    // Selecting another one changes neither.
    list.select_row(list.row_at_index(1).as_ref());
    assert_eq!(entries[0].text(), "; ");
    press(&dialog, 0, "Remove");
    assert_eq!(list.selected_row().unwrap().index(), 1);
    assert_eq!(row(&dialog, usual - 1).0, " y ");
    dialog
        .check("Replace joiners when splitting")
        .set_active(true);
    dialog.finish();
}

/// The names in the list.
fn listed(dialog: &Dialog) -> Vec<String> {
    let list = dialog.page::<gtk::ListView>().remove(0);
    let names = list.model().unwrap().snapshot().into_iter();
    let names = names.map(|name| name.downcast::<gtk::StringObject>().unwrap());
    names.map(|name| name.string().into()).collect()
}

fn names(library: &Library) {
    let dialog = open(library);
    let all = listed(&dialog).len();
    let name = dialog.page::<gtk::Entry>().remove(2);
    name.set_text("garfunkel");
    let found = listed(&dialog);
    assert!(found.contains(&"Simon & Garfunkel".to_owned()) && found.len() < 9);
    let index = found.iter().position(|name| name == "Simon & Garfunkel");
    let list = dialog.page::<gtk::ListView>().remove(0);
    let index = index.unwrap().try_into().unwrap();
    assert!(list.model().unwrap().select_item(index, true));
    press(&dialog, 1, "Remove");
    assert_eq!(listed(&dialog).len(), found.len() - 1);

    name.set_text(" Reed & Vale ");
    assert_eq!(listed(&dialog), [""; 0]);
    name.emit_activate();
    assert_eq!(name.text(), "");
    let names = listed(&dialog);
    assert_eq!(names.len(), all);
    let place = names.iter().position(|name| name == "Reed & Vale");
    let selection = list.model().unwrap().selection();
    assert_eq!(selection.nth(0) as usize, place.unwrap());
    name.set_text("reed & vale");
    let buttons = dialog.page::<gtk::Button>().into_iter();
    let buttons = buttons.filter(|button| button.label().is_some_and(|text| text == "Add"));
    let allowed: Vec<_> = buttons.map(|button| button.is_sensitive()).collect();
    assert_eq!(allowed, [true, false], "it is there");
    dialog.finish();
}

fn kept(library: &Library, paths: &Paths) {
    let rules = Settings::load(&paths.settings).splitting;
    assert!(rules.replace);
    assert!(!rules.joiners.iter().any(|joiner| joiner.text == "; "));
    let last = rules.joiners.last().unwrap();
    assert_eq!((&*last.text, last.in_sort_orders), (" y ", false));
    assert!(rules.whole.contains("Reed & Vale"));
    assert!(!rules.whole.contains("Simon & Garfunkel"));

    let dialog = open(library);
    dialog.button("_Reset Page").emit_clicked();
    assert_eq!(row(&dialog, 1).0, "; ");
    assert!(listed(&dialog).contains(&"Simon & Garfunkel".to_owned()));
    dialog.finish();
    let rules = Settings::load(&paths.settings).splitting;
    assert_eq!(rules, Settings::default().splitting);
}

/// Split the artist of a song, and keep one of the names whole from then on.
fn split(library: &Library, paths: &Paths, song: &Path) {
    let press = |window: &gtk::Window, label: &str| {
        let buttons = widgets::<gtk::Button>(window).into_iter();
        let mut buttons = buttons.filter(|button| button.label().is_some_and(|l| l == label));
        buttons.next().expect(label).emit_clicked();
    };
    let (window, view) = open_editor(library, 1);
    view.canvas.with_grid(|grid| {
        let artist = CellId {
            record: RecordId(0),
            field: field(Column::Tag(Field::Artist)),
        };
        let position = grid.position(artist).unwrap();
        grid.select(position, Select::Replace);
    });
    view.canvas.activate_action("grid.split", None).unwrap();
    let dialog = opened("Split Artist of “One”");
    let names = || {
        let entries = widgets::<gtk::Entry>(&dialog).into_iter();
        let entries: Vec<_> = entries.map(|entry| entry.text()).collect();
        entries.join("|")
    };
    assert_eq!(names(), "|Paper| & |Glass| feat. |Kim");
    press(&dialog, "_Never Split…");
    let prompt = opened("Never Split");
    let name = widgets::<gtk::Entry>(&prompt).remove(0);
    name.set_text("Paper & Glass");
    press(&prompt, "_Never Split");
    wait_for(|| !prompt.is_visible());
    let rules = Settings::load(&paths.settings).splitting;
    assert_eq!(rules.whole.added().collect::<Vec<_>>(), ["Paper & Glass"]);
    assert_eq!(names(), "|Paper & Glass| feat. |Kim");
    press(&dialog, "_Split");
    wait_for(|| !dialog.is_visible());
    window.activate_action("batch.save", None).unwrap();
    wait_for(|| !window.is_visible());

    let fields = tags::read(song, &Custom::default()).unwrap().fields;
    assert_eq!(fields[&Field::Artist], [ARTIST]);
    assert_eq!(fields[&Field::ArtistSplit], ["␟Paper & Glass␟ feat. ␟Kim␟"]);
    assert_eq!(fields[&Field::ArtistNames], ["Paper & Glass", "Kim"]);
    let shown = text(library, "a.flac", Column::Tag(Field::Artist));
    assert_eq!(shown, ARTIST, "the library shows the text");
}

/// A second set of rules, independent of the artists, reaches the editor and the file.
fn other_values(library: &Library, paths: &Paths, song: &Path) {
    let dialog = Dialog::open(library);
    dialog.choose("Multiple Values");
    let entries = dialog.page::<gtk::Entry>();
    assert_eq!(entries[0].text(), ";/|");
    entries[0].set_text(",/");
    entries[1].set_text("Folk/Rock");
    entries[1].emit_activate();
    assert!(listed(&dialog).contains(&"Folk/Rock".to_owned()));
    dialog.finish();
    let settings = Settings::load(&paths.settings);
    assert!(settings.values.whole.contains("folk/rock"));
    assert!(!settings.splitting.whole.contains("folk/rock"));
    assert!(settings.splitting.whole.contains("Paper & Glass"));

    let (window, view) = open_editor(library, 1);
    view.canvas.with_grid(|grid| {
        let genre = CellId {
            record: RecordId(0),
            field: field(Column::Tag(Field::Genre)),
        };
        grid.set_column_visible(genre.field, true);
        grid.select(grid.position(genre).unwrap(), Select::Replace);
    });
    view.canvas
        .activate_action("grid.split-selected-values", None)
        .unwrap();
    window.activate_action("batch.save", None).unwrap();
    wait_for(|| !window.is_visible());
    let fields = tags::read(song, &Custom::default()).unwrap().fields;
    assert_eq!(fields[&Field::Genre], ["Folk/Rock", "Blues;Jazz"]);
    assert_eq!(fields[&Field::Artist], [ARTIST]);
}
