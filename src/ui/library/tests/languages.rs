//! The languages that a new installation offers, and starting again in one of them.

use std::{fs, path::Path, rc::Rc};

use gtk::prelude::*;
use media_organizer::{translation::Language, update::Next};

use super::{
    Instance, Library, Paths, libraries::command, opened, paths, respond, settings::Dialog,
    settled, wait_for, widgets,
};

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    // A build with one language has nothing to offer. The app then starts again in that one.
    let many = Language::ALL.len() > 1;
    let first = dir.path().join("first");
    starts_again(app, &paths(&first), |library| {
        offer_until_there_is_a_folder(library, &first);
        if many {
            choose_on_the_page(library, &first);
        } else {
            assert!(library.speak(Language::ENGLISH));
        }
    });
    let second = paths(&dir.path().join("second"));
    starts_again(app, &second, |library| {
        if many {
            choose_in_the_settings(library, &second);
        } else {
            let dialog = Dialog::open(library);
            assert!(!dialog.button("Apply and Re_start").is_visible());
            assert!(library.restart_after(Some(&dialog.window), || true));
            wait_for(|| !dialog.window.is_visible());
        }
    });
}

/// Have `ask` do what starts the app again, in a new installation.
fn starts_again(app: &gtk::Application, paths: &Paths, ask: impl FnOnce(&Rc<Library>)) {
    let instance = Instance::default();
    instance.present(app, || Some(paths.clone()), Vec::new());
    let library = instance.library.borrow().upgrade().unwrap();
    wait_for(|| library.welcome.is_visible() && settled(&library, 0, 0));
    ask(&library);
    let window = library.window.upgrade();
    wait_for(|| window.as_ref().is_none_or(|window| !window.is_visible()));
    drop((window, library));
    // Someone who does not wait for that opens the app once more.
    instance.present(app, || unreachable!("it is about to start"), Vec::new());
    let Some(Next::Same(program)) = instance.finish() else {
        panic!("this copy starts again");
    };
    assert_eq!(program, std::env::current_exe().unwrap());
}

/// Every empty library has them, but none does once one of the libraries has a folder.
fn offer_until_there_is_a_folder(library: &Rc<Library>, dir: &Path) {
    let many = Language::ALL.len() > 1;
    assert_eq!(library.languages.is_visible(), many);
    command(library, 0, "Entire collection", "New Library");
    let dialog = opened("New Library");
    widgets::<gtk::Entry>(&dialog)[0].set_text("Books");
    respond("Create");
    wait_for(|| library.summary.text() == "Books");
    assert!(library.welcome.is_visible());
    assert_eq!(library.languages.is_visible(), many);

    let music = dir.join("Music");
    fs::create_dir(&music).unwrap();
    library.show_folder(music.clone());
    wait_for(|| settled(library, 0, 0) && !library.welcome.is_visible());
    library.navigation.choose(0, "My Library");
    assert!(library.welcome.is_visible());
    assert!(!library.languages.is_visible());

    let remove = library.action("remove-from-library").unwrap();
    remove.activate(Some(&music.to_variant()));
    respond("Remove from Library");
    wait_for(|| library.state.borrow().roots.is_empty() && library.languages.is_visible() == many);
    assert!(library.welcome.is_visible());
}

/// The place of a language in the list that is not the one that the app is in.
fn another(list: &gtk::DropDown) -> (u32, Language) {
    let labels = list.model().and_downcast::<gtk::StringList>().unwrap();
    let find = |place| {
        let label = labels.string(place).unwrap();
        Language::ALL
            .iter()
            .find(|language| *language.label() == *label)
    };
    let mut languages = (0..labels.n_items()).filter_map(|place| Some((place, *find(place)?)));
    languages
        .find(|(_, it)| *it != Language::running())
        .unwrap()
}

fn choose_on_the_page(library: &Rc<Library>, dir: &Path) {
    let list = widgets::<gtk::DropDown>(&library.languages).remove(0);
    let running = list.selected();
    let (place, language) = another(&list);
    assert_eq!(Language::sorted()[running as usize], Language::running());
    // Alt with the underlined letter goes there, and a screen reader says what the list is for.
    let label = &widgets::<gtk::Label>(&library.languages)[0];
    assert_eq!(label.mnemonic_widget().as_ref(), Some(list.upcast_ref()));
    assert!(gtk::test_accessible_has_relation(
        &list,
        gtk::AccessibleRelation::LabelledBy
    ));
    assert!(list.child_focus(gtk::DirectionType::TabForward));

    // A restart would stop the work of another window, such as a conversion.
    let work = gtk::Window::new();
    list.set_selected(place);
    library.opened(&work);
    assert!(!list.is_sensitive());
    wait_for(|| list.selected() == running);
    assert_eq!(library.settings.borrow().appearance.language, None);
    library.window_closed();
    assert!(list.is_sensitive());
    work.destroy();

    // Nothing changes if the settings cannot be stored.
    let settings = &library.paths.settings;
    let _ = fs::remove_file(settings);
    fs::create_dir_all(settings).unwrap();
    list.set_selected(place);
    wait_for(|| list.selected() == running);
    respond("_Close");
    assert!(library.window.upgrade().unwrap().is_visible());
    assert_eq!(library.settings.borrow().appearance.language, None);
    fs::remove_dir(settings).unwrap();

    list.set_selected(place);
    stored(&dir.join("config/settings.ini"), language);
}

/// Wait until the app has kept this language for its next start.
fn stored(settings: &Path, language: Language) {
    let line = format!("language={}", language.key);
    wait_for(|| fs::read_to_string(settings).is_ok_and(|stored| stored.contains(&line)));
}

/// The button is there while the app is in another language than the chosen one, and applies the
/// other changes as well.
fn choose_in_the_settings(library: &Library, paths: &Paths) {
    let restart = |dialog: &Dialog| dialog.button("Apply and Re_start");
    let dialog = Dialog::open(library);
    dialog.choose("Appearance");
    let list = &dialog.page::<gtk::DropDown>()[2];
    let running = list.selected();
    let (place, language) = another(list);
    assert!(!restart(&dialog).is_visible());
    list.set_selected(place);
    assert!(restart(&dialog).is_mapped());
    list.set_selected(running);
    assert!(!restart(&dialog).is_visible());
    // It is still there after the user has only applied it.
    list.set_selected(place);
    dialog.finish();
    stored(&paths.settings, language);
    let dialog = Dialog::open(library);
    dialog.choose("Appearance");
    assert!(restart(&dialog).is_mapped());

    // The app goes on if the settings cannot be stored.
    dialog.page::<gtk::DropDown>()[1].set_selected(1);
    let held = paths.settings.with_extension("held");
    fs::rename(&paths.settings, &held).unwrap();
    fs::create_dir(&paths.settings).unwrap();
    restart(&dialog).emit_clicked();
    respond("_Close");
    assert!(dialog.window.is_visible());
    fs::remove_dir(&paths.settings).unwrap();
    fs::rename(&held, &paths.settings).unwrap();

    // Over another window that has work to end, there is no such button.
    assert!(library.restarts_from(&gtk::Window::new()).is_none());
    restart(&dialog).emit_clicked();
    wait_for(|| !dialog.window.is_visible());
    let stored = fs::read_to_string(&paths.settings).unwrap();
    assert!(stored.contains("color-mode=dark"), "{stored}");
}
