//! Showing the app in the application menu.

use std::fs;

use gtk::prelude::*;
use media_organizer::menu_entry::{MenuEntry, Opens};

use super::{Instance, button, paths, respond, settings::Dialog, settled, wait_for, widgets};

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let share = dir.path().join("share");
    let entry = |name: &str| MenuEntry::new(dir.path().join(name), false, &share);
    let (entry, other) = (entry("this one"), entry("another one"));
    let mut paths = paths(dir.path());
    paths.menu_entry = Some(entry.clone());
    let instance = Instance::default();
    instance.present(app, || Some(paths.clone()), None);
    let library = instance.library.borrow().upgrade().unwrap();
    wait_for(|| settled(&library, 0, 0));

    let open = || {
        let dialog = Dialog::open(&library);
        dialog.choose("Application Menu");
        let option = dialog.check("Show in the application menu");
        (dialog, option)
    };
    let apply = |dialog: &Dialog| button(dialog.window.upcast_ref(), "_Apply").unwrap();
    let (dialog, option) = open();
    assert!(!option.is_active());
    // Nothing happens before the settings are applied, or if they cannot be.
    option.set_active(true);
    assert_eq!(entry.opens(), Opens::Nothing);
    fs::write(&share, "a file in the place of the folder").unwrap();
    apply(&dialog).emit_clicked();
    let shown = |text: &str| {
        let windows = gtk::Window::list_toplevels().into_iter();
        let mut labels = windows.flat_map(|window| widgets::<gtk::Label>(&window));
        labels.any(|label| label.is_mapped() && label.text().contains(text))
    };
    wait_for(|| shown("Could not write "));
    respond("_Close");
    fs::remove_file(&share).unwrap();
    apply(&dialog).emit_clicked();
    assert_eq!(entry.opens(), Opens::This);
    assert!(!apply(&dialog).is_sensitive());
    dialog.window.close();

    // Another copy can take the entry over, and this one can have it back.
    other.set(true).unwrap();
    let (dialog, option) = open();
    assert!(!option.is_active());
    let name = other.app().display().to_string();
    assert!(shown(&name));
    option.set_active(true);
    apply(&dialog).emit_clicked();
    assert!(!shown(&name));
    dialog.window.close();
    let (dialog, option) = open();
    assert!(option.is_active());
    option.set_active(false);
    dialog.finish();
    assert_eq!(entry.opens(), Opens::Nothing);
    library.window.upgrade().unwrap().close();
}
