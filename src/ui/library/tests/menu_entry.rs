//! Showing the app in the application menu.

use std::{fs, path::Path};

use gtk::prelude::*;
use media_organizer::menu_entry::{MenuEntry, Opens};

use super::{
    Instance, Library, button, paths, respond, settings::Dialog, wait_for, wait_for_library,
    widgets,
};

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let share = dir.path().join("share");
    let entry = |name: &str| MenuEntry::new(dir.path().join(name), false, &share);
    let (entry, other) = (entry("this one"), entry("another one"));
    let mut paths = paths(dir.path());
    paths.menu_entry = Some(entry.clone());
    let instance = Instance::default();
    instance.present(app, || Some(paths.clone()), Vec::new());
    let library = instance.library.borrow().upgrade().unwrap();
    wait_for_library(&library, 0, 0);
    // GTK 4.14 crashes if a dialog that was closed is held for longer than the window behind it.
    show_and_hide(&library, &paths.settings, &share, [&entry, &other]);
    library.window.upgrade().unwrap().close();
}

fn show_and_hide(library: &Library, settings: &Path, share: &Path, entries: [&MenuEntry; 2]) {
    let [entry, other] = entries;
    let open = || {
        let dialog = Dialog::open(library);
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
    fs::write(share, "a file in the place of the folder").unwrap();
    apply(&dialog).emit_clicked();
    let shown = |text: &str| {
        let windows = gtk::Window::list_toplevels().into_iter();
        let mut labels = windows.flat_map(|window| widgets::<gtk::Label>(&window));
        labels.any(|label| label.is_mapped() && label.text().contains(text))
    };
    wait_for(|| shown("Could not write "));
    respond("_Close");
    fs::remove_file(share).unwrap();
    apply(&dialog).emit_clicked();
    assert_eq!(entry.opens(), Opens::This);
    assert!(!apply(&dialog).is_sensitive());
    dialog.window.close();

    // Another copy can take the entry over, and this one can have it back.
    other.set_with(true, || Ok(())).unwrap();
    let (dialog, option) = open();
    assert!(!option.is_active());
    let name = other.app().display().to_string();
    assert!(shown(&name));
    option.set_active(true);
    // It stays as it is if the settings cannot be stored.
    let held = settings.with_extension("held");
    fs::rename(settings, &held).unwrap();
    fs::create_dir(settings).unwrap();
    apply(&dialog).emit_clicked();
    respond("_Close");
    assert_eq!(entry.opens(), Opens::Other(name.clone()));
    fs::remove_dir(settings).unwrap();
    fs::rename(&held, settings).unwrap();
    apply(&dialog).emit_clicked();
    assert!(!shown(&name));
    dialog.window.close();
    let (dialog, option) = open();
    assert!(option.is_active());
    option.set_active(false);
    dialog.finish();
    assert_eq!(entry.opens(), Opens::Nothing);
}
