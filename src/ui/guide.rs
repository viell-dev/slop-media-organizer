//! The guide on the website, which F1 opens from every window of the app.

use gtk::{gio, glib, prelude::*};
use media_organizer::tr;

use super::file_manager;

/// The start page, which the package names as its home page.
pub(super) const START: &str = env!("CARGO_PKG_HOMEPAGE");
/// The page that says where to look first and what a report needs.
pub(super) const REPORTING: &str = concat!(env!("CARGO_PKG_HOMEPAGE"), "reporting");
/// The action of the application that opens the start page.
pub(super) const ACTION: &str = "guide";
/// The key for it, as GTK names it. It is the same on Linux and on Windows.
pub(super) const KEY: &str = "F1";

/// Have the key open the guide from every window that the application knows, over the one that is
/// in use.
pub(super) fn install(app: &gtk::Application) {
    let action = gio::SimpleAction::new(ACTION, None);
    action.connect_activate(glib::clone!(
        #[weak]
        app,
        move |_, _| {
            if let Some(window) = app.active_window() {
                open(&window, START);
            }
        }
    ));
    // A window that is built later for the same application replaces the action with one like it.
    app.add_action(&action);
    app.set_accels_for_action(&format!("app.{ACTION}"), &[KEY]);
}

/// Open a page of the guide in the browser. If that fails, say why over `window`, with the address,
/// so that the user can still go there.
pub(super) fn open(window: &gtk::Window, page: &'static str) {
    let window = window.clone();
    glib::spawn_future_local(async move {
        if let Err(reason) = file_manager::browse(&window, page).await {
            gtk::AlertDialog::builder()
                .modal(true)
                .message(tr!("Could not open the guide"))
                .detail(format!("{page}: {reason}"))
                .build()
                .show(Some(&window));
        }
    });
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// The addresses are those of pages that the guide has, as GitHub Pages serves them.
    #[test]
    fn the_app_opens_pages_that_the_guide_has() {
        let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs");
        assert!(START.starts_with("https://") && START.ends_with('/'));
        assert!(docs.join("index.md").is_file());
        let page = REPORTING.strip_prefix(START).unwrap();
        assert!(docs.join(format!("{page}.md")).is_file(), "{page}");
    }
}
