//! Opening folders with GTK.

use std::path::Path;

use gtk::{gio, prelude::*};

/// Show what is in a folder.
pub(super) async fn open(window: &gtk::Window, folder: &Path) -> Result<(), String> {
    let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(folder)));
    match launcher.launch_future(Some(window)).await {
        // The user was asked for a program and chose none.
        Err(error) if error.matches(gtk::DialogError::Dismissed) => Ok(()),
        opened => opened.map_err(|error| error.to_string()),
    }
}
