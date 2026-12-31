//! The way to the guide: F1 from every window, and the page **About** of the settings.

use gtk::prelude::*;
use media_organizer::VERSION;

use super::{Instance, paths, respond, settings::Dialog, wait_for, wait_for_library, widgets};
use crate::ui::{
    file_manager::browser,
    guide::{ACTION, KEY, REPORTING, START},
};

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    // A copy without updates and without an entry in the application menu.
    let paths = paths(dir.path());
    let instance = Instance::default();
    instance.present(app, || Some(paths.clone()), Vec::new());
    let library = instance.library.borrow().upgrade().unwrap();
    wait_for_library(&library, 0, 0);
    let window = library.window.upgrade().unwrap();
    // No browser opens. The test sees which addresses the app asks for.
    browser::answer(Ok(()));
    let asked = |addresses: &[&str]| wait_for(|| browser::addresses() == addresses);
    let action = format!("app.{ACTION}");

    // The key belongs to the application, so it works in the main window.
    assert_eq!(app.accels_for_action(&action), [KEY]);
    WidgetExt::activate_action(&window, &action, None).unwrap();
    asked(&[START]);

    // A dialog is a window of the application as well, so the key reaches it too.
    let dialog = Dialog::open(&library);
    assert_eq!(dialog.window.application().as_ref(), Some(app));
    WidgetExt::activate_action(&dialog.window, &action, None).unwrap();
    asked(&[START, START]);

    // The page is the last one of its group, which this copy has nothing else in.
    let pages: gtk::ListBox = widgets(&dialog.window).remove(0);
    let names = (0..).map_while(|index| pages.row_at_index(index));
    let names: Vec<_> = names
        .map(|row| widgets::<gtk::Label>(&row)[0].text())
        .collect();
    let at = names.iter().position(|name| name == "About").unwrap();
    assert_eq!(names[at - 1], "Audio");
    assert_eq!(names[at + 1], "Metadata in Files");
    let reset = dialog.button("_Reset Page");
    assert!(reset.is_sensitive());
    dialog.choose("About");
    assert!(!reset.is_sensitive(), "the page has no settings");

    // The name and the version can be selected and copied.
    let version = format!("Media Organizer {VERSION}");
    let labels = dialog.page::<gtk::Label>();
    let label = labels.iter().find(|label| label.text() == version).unwrap();
    assert!(label.is_selectable());

    let guide = dialog.button("Open _Guide");
    assert!(guide.tooltip_text().unwrap().ends_with("(F1)"));
    guide.emit_clicked();
    asked(&[START, START, START]);
    dialog.button("Report a _Problem").emit_clicked();
    asked(&[START, START, START, REPORTING]);

    // Without a browser, the app says why and where the page is.
    browser::answer(Err("No browser here".to_owned()));
    guide.emit_clicked();
    let shown = |text: &str| {
        let windows = gtk::Window::list_toplevels().into_iter();
        let mut labels = windows.flat_map(|window| widgets::<gtk::Label>(&window));
        labels.any(|label| label.is_mapped() && label.text().contains(text))
    };
    wait_for(|| shown("Could not open the guide"));
    assert!(shown(&format!("{START}: No browser here")));
    respond("_Close");
    browser::leave();

    dialog.choose("Navigation");
    assert!(reset.is_sensitive());
    dialog.window.close();
    wait_for(|| !dialog.window.is_visible());
    window.close();
}
