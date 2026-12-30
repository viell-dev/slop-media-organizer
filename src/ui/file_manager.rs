//! Files and folders in the file manager of the system, which is the Explorer on Windows.

#[cfg_attr(windows, path = "file_manager/windows.rs")]
#[cfg_attr(not(windows), path = "file_manager/unix.rs")]
mod system;

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use gtk::{gio, glib, prelude::*};
use media_organizer::{
    issues::{access_reason, full},
    library::{Presence, Song},
    tags::is_on_cd,
    tr, tr_mark, translation,
};

const LABEL: &str = if cfg!(windows) {
    tr_mark!("Show in Explorer")
} else {
    tr_mark!("Show in File Manager")
};
const GROUP: &str = "file-manager";
/// The names of the actions. Each takes the path of what the command is about.
const SELECT: &str = "select";
const OPEN: &str = "open";

/// The command that shows a song selected in its folder. It is off without one, for a missing file
/// and for a song of a music CD, which is not in a folder.
pub(super) fn song_item(song: Option<&Song>) -> gio::MenuItem {
    let path = song.and_then(|song| {
        let path = song.path();
        (song.entry.presence != Presence::Missing && !is_on_cd(&path)).then_some(path)
    });
    item(SELECT, path.as_deref())
}

/// The command that shows a file or folder selected in the folder it is in.
pub(super) fn select_item(path: Option<&Path>) -> gio::MenuItem {
    item(SELECT, path)
}

/// The command that shows what is in a folder.
pub(super) fn open_item(folder: &Path) -> gio::MenuItem {
    item(OPEN, Some(folder))
}

fn item(action: &str, path: Option<&Path>) -> gio::MenuItem {
    let item = gio::MenuItem::new(Some(translation::find(LABEL)), None);
    let target = path.map(ToVariant::to_variant);
    // GTK turns a command off that does not have the path its action takes.
    item.set_action_and_target_value(Some(&format!("{GROUP}.{action}")), target.as_ref());
    item
}

/// Make the commands work in the menus of a window.
pub(super) fn install(window: &impl IsA<gtk::Window>) {
    let window: &gtk::Window = window.upcast_ref();
    let actions = gio::SimpleActionGroup::new();
    for name in [SELECT, OPEN] {
        let action = gio::SimpleAction::new(name, Some(&PathBuf::static_variant_type()));
        let window = window.downgrade();
        action.connect_activate(move |action, path| {
            if let Some(window) = window.upgrade()
                && let Some(path) = path.and_then(glib::Variant::get::<PathBuf>)
            {
                glib::spawn_future_local(show(window, path, action.name() == OPEN));
            }
        });
        actions.add_action(&action);
    }
    window.insert_action_group(GROUP, Some(&actions));
}

/// Show what is in a folder.
pub(super) fn open(window: &gtk::Window, folder: PathBuf) {
    glib::spawn_future_local(show(window.clone(), folder, true));
}

/// Show what is in a folder, or something selected in the folder it is in.
async fn show(window: gtk::Window, path: PathBuf, open: bool) {
    let shown = match look(path.clone(), open).await {
        Err(error) => Err(access_reason(&error)),
        Ok(()) if open => system::open(&window, &path).await,
        Ok(()) => select(&window, &path).await,
    };
    if let Err(reason) = shown {
        gtk::AlertDialog::builder()
            .modal(true)
            .message(if open {
                tr!("Could not open the folder")
            } else {
                tr!("Could not show the file")
            })
            .detail(format!("{}: {reason}", full(&path)))
            .build()
            .show(Some(&window));
    }
}

/// Open a web page in the browser.
pub(super) async fn browse(widget: &impl IsA<gtk::Widget>, address: &str) -> Result<(), String> {
    #[cfg(test)]
    if let Some(outcome) = browser::asked(address) {
        return outcome;
    }
    system::browse(widget, address).await
}

/// Open a temporary image with the desktop's default viewer.
pub(super) async fn view(window: &gtk::Window, path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(path)));
        launcher
            .launch_future(Some(window))
            .await
            .map_err(|error| error.to_string())
    }
    #[cfg(not(windows))]
    system::open(window, path).await
}

/// Make sure that something is still there. This can take a while on a network drive.
async fn look(path: PathBuf, folder: bool) -> io::Result<()> {
    let look = move || {
        if folder && !fs::metadata(&path)?.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        fs::symlink_metadata(&path).map(drop)
    };
    gio::spawn_blocking(look)
        .await
        .expect("a look does not panic")
}

/// The path that the command in an open menu has, if it is on.
#[cfg(test)]
pub(super) fn target(menu: &gtk::PopoverMenu) -> Option<PathBuf> {
    let model = menu.menu_model().unwrap();
    // A list has the commands for its rows in a section before those for its columns.
    let model = model.item_link(0, "section").unwrap_or(model);
    let text = |index, name| {
        let value = model.item_attribute_value(index, name, None)?;
        value.get::<String>()
    };
    let index = (0..model.n_items())
        .find(|&index| {
            text(index, gio::MENU_ATTRIBUTE_LABEL).as_deref() == Some(translation::find(LABEL))
        })
        .expect("the menu has the command");
    let path = model.item_attribute_value(index, gio::MENU_ATTRIBUTE_TARGET, None)?;
    path.get()
}

async fn select(window: &gtk::Window, path: &Path) -> Result<(), String> {
    let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(path)));
    let shown = launcher.open_containing_folder_future(Some(window)).await;
    match path.parent() {
        // Not every file manager can select something.
        Some(folder) if shown.is_err() => system::open(window, folder).await,
        _ => shown.map_err(|error| error.to_string()),
    }
}

/// What a test puts in the place of the browser, to see which addresses the app asks for.
#[cfg(test)]
pub(super) mod browser {
    use std::cell::RefCell;

    struct StandIn {
        /// The addresses so far, in order.
        asked: Vec<String>,
        /// What the browser says to each address.
        outcome: Result<(), String>,
    }

    thread_local! {
        static STAND_IN: RefCell<Option<StandIn>> = const { RefCell::new(None) };
    }

    /// Take the place of the browser from now on, with this answer to each address.
    pub(in crate::ui) fn answer(outcome: Result<(), String>) {
        STAND_IN.with_borrow_mut(|stand_in| {
            let asked = stand_in.take().map_or_else(Vec::new, |before| before.asked);
            *stand_in = Some(StandIn { asked, outcome });
        });
    }

    /// The addresses that were asked for so far, in order.
    pub(in crate::ui) fn addresses() -> Vec<String> {
        let asked = |stand_in: &Option<StandIn>| stand_in.as_ref().map(|it| it.asked.clone());
        STAND_IN.with_borrow(asked).expect("a test that stands in")
    }

    /// Give the place back to the browser of the system.
    pub(in crate::ui) fn leave() {
        STAND_IN.set(None);
    }

    pub(super) fn asked(address: &str) -> Option<Result<(), String>> {
        STAND_IN.with_borrow_mut(|stand_in| {
            let stand_in = stand_in.as_mut()?;
            stand_in.asked.push(address.to_owned());
            Some(stand_in.outcome.clone())
        })
    }
}
