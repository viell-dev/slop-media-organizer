//! **Multiple Artists** in the settings.

use std::fs;

use gtk::prelude::*;

use super::{Library, build, paths, settings::Dialog, settled, wait_for};
use crate::ui::{library::Paths, settings::Settings, widgets};

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music));
    window.present();
    wait_for(|| settled(&library, 0, 0));
    joiners(&library);
    names(&library);
    kept(&library, &paths);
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
    assert_eq!(entries[0].text(), " & ");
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
    assert!(!rules.joiners.iter().any(|joiner| joiner.text == " & "));
    let last = rules.joiners.last().unwrap();
    assert_eq!((&*last.text, last.in_sort_orders), (" y ", false));
    assert!(rules.whole.contains("Reed & Vale"));
    assert!(!rules.whole.contains("Simon & Garfunkel"));

    let dialog = open(library);
    dialog.button("_Reset Page").emit_clicked();
    assert_eq!(row(&dialog, 1).0, " & ");
    assert!(listed(&dialog).contains(&"Simon & Garfunkel".to_owned()));
    dialog.finish();
    let rules = Settings::load(&paths.settings).splitting;
    assert_eq!(rules, Settings::default().splitting);
}
