//! Opening folders with the program that the desktop has for them.

use std::path::Path;

use gtk::{gio, glib, prelude::*};
use media_organizer::update;

/// What `AppRun` sets for the app in an AppImage. A file manager would take the modules and settings
/// of the app with these, which are made for another version of GTK.
const OURS: [&str; 6] = [
    "APPIMAGE_EXTRACT_AND_RUN",
    "GDK_PIXBUF_MODULE_FILE",
    "GIO_MODULE_DIR",
    "GSETTINGS_SCHEMA_DIR",
    "GTK_EXE_PREFIX",
    "__EGL_EXTERNAL_PLATFORM_CONFIG_FILENAMES",
];

/// Show what is in a folder.
pub(super) async fn open(window: &gtk::Window, folder: &Path) -> Result<(), String> {
    let context = RootExt::display(window).app_launch_context();
    if update::appimage().is_some() {
        for variable in OURS {
            context.unsetenv(variable);
        }
    }
    let folder = gio::File::for_path(folder).uri();
    let opened = gio::AppInfo::launch_default_for_uri_future(&folder, Some(&context)).await;
    opened.map_err(|error: glib::Error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_manager_gets_nothing_that_is_meant_for_the_app() {
        let script = include_str!("../../../packaging/appimage/AppRun");
        let exports = script.lines().filter_map(|line| line.split_once("export "));
        let mut names: Vec<_> = exports
            .filter_map(|(_, export)| export.split_once('='))
            .map(|(name, _)| name)
            .collect();
        names.sort_unstable();
        assert_eq!(names, OURS);
    }
}
