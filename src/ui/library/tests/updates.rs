//! Offering a newer version of the app, installing it, and starting it.

use std::{
    fs,
    path::{Path, PathBuf},
};

use gtk::prelude::*;
use media_organizer::{
    VERSION,
    update::{App, Next, RELEASES_PAGE},
};

use self::github::{BUSY, installed, one, program};
use super::{
    Instance, Library, button, opened, paths, settings::Dialog, settled, wait_for, widgets,
};

#[path = "../../../update/github.rs"]
mod github;

const NEW: &str = "99.0.0";
const BETA: &str = "99.0.0-beta.1";

fn text(window: &gtk::Window) -> String {
    let labels = widgets::<gtk::Label>(window).into_iter();
    let shown = labels.filter(gtk::prelude::WidgetExt::is_mapped);
    let texts: Vec<_> = shown.map(|label| label.text()).collect();
    texts.join("\n")
}

fn press(window: &gtk::Window, label: &str) {
    button(window.upcast_ref(), label).unwrap().emit_clicked();
}

/// A copy of the app in `folder` that can be updated, and the server that has the newer version.
pub(super) fn updatable(folder: &Path) -> (App, github::Server) {
    let copy = installed(folder, VERSION);
    let server = one(NEW, program(NEW), |release| release["body"] = "".into());
    let releases = format!("http://{}/releases", server.address);
    (App::new(copy, VERSION, &releases).unwrap(), server)
}

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let copy = installed(dir.path(), VERSION);
    let server = one(NEW, program(NEW), |release| {
        release["body"] = "### Added\n\n- **Video** plays".into();
    });
    let mut paths = paths(dir.path());
    let releases = format!("http://{}/releases", server.address);
    paths.copy = Some(App::new(copy.clone(), VERSION, &releases).unwrap());

    let instance = Instance::default();
    instance.present(app, || Some(paths.clone()), Vec::new());
    let library = instance.library.borrow().upgrade().unwrap();
    let updates = library.updates.as_ref().unwrap();
    wait_for(|| settled(&library, 0, 0) && updates.button.is_visible());
    assert_eq!(updates.button.label().as_deref(), Some("Update"));
    choose_not_to_look(&library);
    check(&library);
    stop(&library);
    install(&library, &copy);
    // It stays installed if the user wants other versions from now on.
    let dialog = Dialog::open(&library);
    dialog.choose("Updates");
    dialog.page::<gtk::DropDown>()[0].set_selected(1);
    dialog.finish();
    // A restart for another reason, such as another language, starts it too.
    let next = updates.next();
    assert!(matches!(next, Some(Next::Updated(next)) if next.version().to_string() == NEW));

    // The new version starts once this one has ended.
    updates.button.emit_clicked();
    let window = opened("Update");
    let ready = if cfg!(windows) { "ready" } else { "installed" };
    assert!(text(&window).contains(&format!("Version {NEW} is {ready}.")));
    // The app only closes if that version is still there. Windows does not let it go.
    #[cfg(unix)]
    {
        let moved = copy.with_extension("moved");
        fs::rename(&copy, &moved).unwrap();
        press(&window, "Restart Now");
        assert!(text(&window).contains("was moved or deleted"));
        fs::rename(&moved, &copy).unwrap();
    }
    press(&window, "Restart Now");
    let library_window = library.window.upgrade();
    wait_for(|| {
        library_window
            .as_ref()
            .is_none_or(|window| !window.is_visible())
    });
    let Some(Next::Updated(next)) = instance.finish() else {
        panic!("the new version starts");
    };
    assert_eq!(next.version().to_string(), NEW);
}

/// The settings say which version this is, and have a page for that only if it can be updated.
fn choose_not_to_look(library: &Library) {
    let button = &library.updates.as_ref().unwrap().button;
    let look = |wanted| {
        let dialog = Dialog::open(library);
        dialog.choose("Updates");
        let texts = text(&dialog.window);
        dialog.check("Check automatically").set_active(wanted);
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

/// The user can look for a new version at any time, also if the app does not look by itself.
fn check(library: &Library) {
    let button = &library.updates.as_ref().unwrap().button;
    let dialog = Dialog::open(library);
    dialog.choose("Updates");
    dialog.check("Check automatically").set_active(false);
    press(&dialog.window, "_Apply");
    wait_for(|| !button.is_visible());
    let busy = BUSY.lock().unwrap();
    press(&dialog.window, "Check for _Updates");
    let about = |what: &str| {
        let about = format!("This is version {VERSION}. {what}\n");
        assert!(text(&dialog.window).contains(&about), "{about}");
    };
    about("Looking for a newer one…");
    // It only asks once at a time.
    press(&dialog.window, "Check for _Updates");
    drop(busy);
    wait_for(|| button.is_visible());
    about(&format!(
        "Version {NEW} is available. Choose Update in the title bar to see what is new."
    ));
    dialog.check("Check automatically").set_active(true);
    dialog.finish();
}

/// A download can be stopped, and started again.
fn stop(library: &Library) {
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
    assert_eq!(version(library), VERSION);
    press(&window, "Later");
    wait_for(|| !window.is_visible());
}

/// A version that is not packed as this one expects it is only shown.
pub(super) fn by_hand(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let copy = installed(dir.path(), VERSION);
    let server = one(NEW, Vec::new(), |release| release["assets"] = [0; 0].into());
    let mut paths = paths(dir.path());
    let releases = format!("http://{}/releases", server.address);
    paths.copy = Some(App::new(copy, VERSION, &releases).unwrap());
    let instance = Instance::default();
    instance.present(app, || Some(paths.clone()), Vec::new());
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

/// The user chooses how finished a version has to be.
pub(super) fn channels(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let copy = installed(dir.path(), VERSION);
    let server = one(BETA, program(BETA), |_| {});
    let mut paths = paths(dir.path());
    let releases = format!("http://{}/releases", server.address);
    paths.copy = Some(App::new(copy.clone(), VERSION, &releases).unwrap());
    let instance = Instance::default();
    instance.present(app, || Some(paths.clone()), Vec::new());
    let library = instance.library.borrow().upgrade().unwrap();
    wait_for(|| settled(&library, 0, 0));
    choose_a_channel(&library);
    let settings = fs::read_to_string(&paths.settings).unwrap();
    assert!(settings.contains("channel=alpha"), "{settings}");
    fail_to_check(&library, copy);
    check_and_cancel(&library);
    // GTK 4.14 uses the library window once more when it frees a dialog, so nothing has those here.
    library.window.upgrade().unwrap().close();
}

/// Betas and alphas are only there once the advanced settings are unlocked.
fn choose_a_channel(library: &Library) {
    let button = &library.updates.as_ref().unwrap().button;
    let dialog = Dialog::open(library);
    dialog.choose("Updates");
    let says = |what: &str| text(&dialog.window).contains(what);
    wait_for(|| says("It is the newest one."));
    assert!(!button.is_visible());

    let list = dialog.page::<gtk::DropDown>().remove(0);
    let names = || {
        let model = list.model().and_downcast::<gtk::StringList>().unwrap();
        (0..).map_while(|at| model.string(at)).collect::<Vec<_>>()
    };
    assert_eq!(names(), ["Stable", "Release candidates"]);
    dialog.choose_advanced("Tag Mapping");
    dialog.choose("Updates");
    assert_eq!(names(), ["Stable", "Release candidates", "Betas", "Alphas"]);
    assert_eq!(list.selected(), 0);
    let apply = dialog.button("_Apply");
    assert!(!apply.is_sensitive(), "nothing was chosen");
    list.set_selected(2);
    assert!(says("still need testing") && apply.is_sensitive());
    // It looks for what is chosen, also before that is applied, and then does not look again.
    press(&dialog.window, "Check for _Updates");
    wait_for(|| button.is_visible());
    dialog.apply();
    assert!(button.is_visible() && says(&format!("Version {BETA} is available.")));
    list.set_selected(1);
    dialog.apply();
    assert!(!button.is_visible());
    wait_for(|| says("It is the newest one."));
    // What counts is the choice that is applied, also while a check for another one goes on.
    let busy = BUSY.lock().unwrap();
    list.set_selected(2);
    press(&dialog.window, "Check for _Updates");
    list.set_selected(0);
    dialog.apply();
    drop(busy);
    wait_for(|| says("It is the newest one."));
    assert!(!button.is_visible());
    list.set_selected(3);
    dialog.apply();
    wait_for(|| button.is_visible());
    dialog.finish();
}

/// What was found for one choice does not stay if the check for another one fails.
fn fail_to_check(library: &Library, copy: PathBuf) {
    let updates = library.updates.as_ref().unwrap();
    let nowhere = App::new(copy, VERSION, "http://127.0.0.1:1").unwrap();
    let there = updates.installed.replace(nowhere);
    let dialog = Dialog::open(library);
    dialog.choose("Updates");
    dialog.page::<gtk::DropDown>()[0].set_selected(0);
    press(&dialog.window, "Check for _Updates");
    wait_for(|| text(&dialog.window).contains("Could not read the list of versions"));
    assert!(!updates.button.is_visible());
    updates.installed.replace(there);
    dialog.finish();
    assert!(!updates.button.is_visible());
}

/// What was found for a choice does not stay if the user does not apply that.
fn check_and_cancel(library: &Library) {
    let button = &library.updates.as_ref().unwrap().button;
    let dialog = Dialog::open(library);
    dialog.choose("Updates");
    dialog.page::<gtk::DropDown>()[0].set_selected(2);
    press(&dialog.window, "Check for _Updates");
    wait_for(|| button.is_visible());
    press(&dialog.window, "_Cancel");
    wait_for(|| !dialog.window.is_visible());
    assert!(!button.is_visible());
}

/// The version that a restart starts.
fn version(library: &Library) -> String {
    let updates = library.updates.as_ref().unwrap();
    updates.installed.borrow().version().to_string()
}

#[cfg_attr(
    windows,
    expect(unused_variables, reason = "an update does not need the copy")
)]
fn install(library: &Library, copy: &Path) {
    let offer = &library.updates.as_ref().unwrap().button;
    offer.emit_clicked();
    let window = opened("Update");
    let shown = text(&window);
    let offered = format!("Version {NEW} is available. You have {VERSION}.");
    assert!(shown.contains(&offered), "{shown}");
    assert!(shown.contains("Added\n\n• Video plays"), "{shown}");

    // It says what is wrong, and can try again.
    #[cfg(unix)]
    let again = {
        let moved = copy.with_extension("moved");
        fs::rename(copy, &moved).unwrap();
        press(&window, "Update");
        wait_for(|| button(window.upcast_ref(), "Try Again").is_some());
        let shown = text(&window);
        assert!(shown.contains("was moved or deleted"), "{shown}");
        fs::rename(&moved, copy).unwrap();
        "Try Again"
    };
    #[cfg(windows)]
    let again = "Update";
    press(&window, again);
    wait_for(|| button(window.upcast_ref(), "Restart Now").is_some());
    assert_eq!(version(library), NEW);
    assert!(!text(&window).contains("was moved or deleted"));
    press(&window, "Later");
    wait_for(|| !window.is_visible());
    assert_eq!(offer.label().as_deref(), Some("Restart to Update"));
}
