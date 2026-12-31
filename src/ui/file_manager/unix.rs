//! Opening folders with the program that the desktop has for them.

use std::{ffi::OsString, path::Path};

use gtk::{gio, glib, prelude::*};
use media_organizer::{environment, update};

/// What `AppRun` sets for a bundled GTK. A file manager would take the modules and settings
/// of the app with these, which are made for another version of GTK.
const OURS: [&str; 7] = [
    "APPIMAGE_EXTRACT_AND_RUN",
    "GDK_PIXBUF_MODULE_FILE",
    "GIO_LAUNCH_DESKTOP",
    "GIO_MODULE_DIR",
    "GSETTINGS_SCHEMA_DIR",
    "GTK_EXE_PREFIX",
    "__EGL_EXTERNAL_PLATFORM_CONFIG_FILENAMES",
];

fn clear(context: &impl IsA<gio::AppLaunchContext>) {
    if update::bundle_directory().is_some() {
        for variable in OURS {
            context.unsetenv(variable);
        }
    }
}

/// Open a folder or picture.
pub(super) async fn open(window: &gtk::Window, path: &Path) -> Result<(), String> {
    let uri = gio::File::for_path(path).uri();
    launch(window, &uri)
        .await
        .map_err(|error| error.to_string())
}

/// Open a web page.
pub(super) async fn browse(widget: &impl IsA<gtk::Widget>, address: &str) -> Result<(), String> {
    launch(widget, address)
        .await
        .map_err(|error| error.to_string())
}

/// Ask the desktop to open a folder, a picture or a web page in its usual language.
async fn launch(widget: &impl IsA<gtk::Widget>, uri: &str) -> Result<(), glib::Error> {
    let context = widget.display().app_launch_context();
    clear(&context);
    restore(&context, environment::inherited());
    gio::AppInfo::launch_default_for_uri_future(uri, Some(&context)).await
}

fn restore(
    context: &impl IsA<gio::AppLaunchContext>,
    variables: impl IntoIterator<Item = (&'static str, Option<OsString>)>,
) {
    for (name, value) in variables {
        match value {
            Some(value) => context.setenv(name, value),
            None => context.unsetenv(name),
        }
    }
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

    #[test]
    fn another_program_keeps_the_desktops_language() {
        let context = gio::AppLaunchContext::new();
        for language in [Some("de:fr"), Some(""), None] {
            context.setenv("LANGUAGE", "sv");
            restore(&context, [("LANGUAGE", language.map(Into::into))]);
            let variables = context.environment();
            let found = variables
                .iter()
                .find_map(|s| s.to_str()?.strip_prefix("LANGUAGE="));
            assert_eq!(found, language);
        }
    }
}
