//! Offering a newer version of the app, installing it, and starting it.

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use gtk::prelude::*;
use media_organizer::{
    VERSION,
    update::{AppImage, RELEASES_PAGE},
};

use self::github::{BUSY, one, program};
use super::{
    Instance, Library, button, opened, paths, settings::Dialog, settled, wait_for, widgets,
};

#[path = "../../../update/github.rs"]
mod github;

const NEW: &str = "99.0.0";

fn text(window: &gtk::Window) -> String {
    let labels = widgets::<gtk::Label>(window).into_iter();
    let shown = labels.filter(gtk::prelude::WidgetExt::is_mapped);
    let texts: Vec<_> = shown.map(|label| label.text()).collect();
    texts.join("\n")
}

fn press(window: &gtk::Window, label: &str) {
    button(window.upcast_ref(), label).unwrap().emit_clicked();
}

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Media Organizer.AppImage");
    fs::write(&file, program(VERSION)).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    let server = one(NEW, program(NEW), |release| {
        release["body"] = "### Added\n\n- **Video** plays".into();
    });
    let mut paths = paths(dir.path());
    let releases = format!("http://{}/releases", server.address);
    paths.app_image = Some(AppImage::new(file.clone(), VERSION, &releases).unwrap());

    let instance = Instance::default();
    instance.present(app, || Some(paths.clone()), None);
    let library = instance.library.borrow().upgrade().unwrap();
    let updates = library.updates.as_ref().unwrap();
    wait_for(|| settled(&library, 0, 0) && updates.button.is_visible());
    assert_eq!(updates.button.label().as_deref(), Some("Update"));
    choose_not_to_look(&library);
    stop(&library, &file);
    install(&library, &file);

    // The version that is there starts once this one has ended.
    updates.button.emit_clicked();
    let window = opened("Update");
    assert!(text(&window).contains(&format!("Version {NEW} is installed.")));
    // The app only closes if that version is still there.
    let moved = file.with_extension("moved");
    fs::rename(&file, &moved).unwrap();
    press(&window, "Restart Now");
    assert!(text(&window).contains("was moved or deleted"));
    fs::rename(&moved, &file).unwrap();
    press(&window, "Restart Now");
    let library_window = library.window.upgrade();
    wait_for(|| {
        library_window
            .as_ref()
            .is_none_or(|window| !window.is_visible())
    });
    let next = instance.next().take().unwrap();
    assert_eq!(next.version().to_string(), NEW);
}

/// The settings say which version this is, and have a page for that only if it can be updated.
fn choose_not_to_look(library: &Library) {
    let button = &library.updates.as_ref().unwrap().button;
    let look = |wanted| {
        let dialog = Dialog::open(library);
        dialog.choose("Updates");
        let texts = text(&dialog.window);
        dialog.check("Look for new versions").set_active(wanted);
        dialog.finish();
        texts
    };
    let texts = look(false);
    let about = format!("This is version {VERSION}. Version {NEW} is available.");
    assert!(texts.contains(&about), "{texts}");
    assert!(!button.is_visible());
    let texts = look(true);
    assert!(
        texts.contains(&format!("This is version {VERSION}.\n")),
        "{texts}"
    );
    wait_for(|| button.is_visible());
}

/// A download can be stopped, and started again.
fn stop(library: &Library, file: &Path) {
    let busy = BUSY.lock().unwrap();
    library.updates.as_ref().unwrap().button.emit_clicked();
    let window = opened("Update");
    press(&window, "Update");
    wait_for(|| button(window.upcast_ref(), "Cancel").is_some());
    let shown = text(&window);
    assert!(
        shown.contains(&format!("Downloading version {NEW}…")),
        "{shown}"
    );
    press(&window, "Cancel");
    drop(busy);
    wait_for(|| button(window.upcast_ref(), "Later").is_some());
    assert!(text(&window).contains(&format!("Version {NEW} is available.")));
    assert_eq!(fs::read(file).unwrap(), program(VERSION));
    press(&window, "Later");
    wait_for(|| !window.is_visible());
}

/// A version that is not packed as this one expects it is only shown.
pub(super) fn by_hand(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Media Organizer.AppImage");
    fs::write(&file, program(VERSION)).unwrap();
    let server = one(NEW, Vec::new(), |release| release["assets"] = [0; 0].into());
    let mut paths = paths(dir.path());
    let releases = format!("http://{}/releases", server.address);
    paths.app_image = Some(AppImage::new(file, VERSION, &releases).unwrap());
    let instance = Instance::default();
    instance.present(app, || Some(paths.clone()), None);
    let library = instance.library.borrow().upgrade().unwrap();
    let updates = library.updates.as_ref().unwrap();
    wait_for(|| settled(&library, 0, 0) && updates.button.is_visible());
    updates.button.emit_clicked();
    let window = opened("Update");
    assert!(text(&window).contains(&format!("Download it from {RELEASES_PAGE}")));
    let update = button(window.upcast_ref(), "Update");
    assert!(update.is_none_or(|button| !button.is_visible()));
    press(&window, "Later");
    // GTK 4.14 uses the library window once more when it frees this one.
    drop(window);
    library.window.upgrade().unwrap().close();
}

fn install(library: &Library, file: &Path) {
    let offer = &library.updates.as_ref().unwrap().button;
    offer.emit_clicked();
    let window = opened("Update");
    let shown = text(&window);
    let offered = format!("Version {NEW} is available. You have {VERSION}.");
    assert!(shown.contains(&offered), "{shown}");
    assert!(shown.contains("Added\n\n• Video plays"), "{shown}");

    // It says what is wrong, and can try again.
    let moved: PathBuf = file.with_extension("moved");
    fs::rename(file, &moved).unwrap();
    press(&window, "Update");
    wait_for(|| button(window.upcast_ref(), "Try Again").is_some());
    let shown = text(&window);
    assert!(shown.contains("was moved or deleted"), "{shown}");
    fs::rename(&moved, file).unwrap();
    press(&window, "Try Again");
    wait_for(|| button(window.upcast_ref(), "Restart Now").is_some());
    assert_eq!(fs::read(file).unwrap(), program(NEW));
    assert!(!text(&window).contains("was moved or deleted"));
    press(&window, "Later");
    wait_for(|| !window.is_visible());
    assert_eq!(offer.label().as_deref(), Some("Restart to Update"));
}
