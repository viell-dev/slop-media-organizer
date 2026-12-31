//! Add folders to the library: with a dialog, from the file manager, and while it is empty.

use std::{
    path::PathBuf,
    rc::{Rc, Weak},
};

use gtk::{gdk, gio, glib, prelude::*};
use media_organizer::{
    library::{self as index, Files, LibraryId, Refresh, Root},
    tr, tr_count,
};

use super::{Job, Library, window::labelled};
use crate::ui::icons::Icon;

/// What the middle of the list shows for a library without folders, or as long as none has any. It
/// can be scrolled where there is too little space for it, and leaves the headings of the columns
/// free. The `languages` come last, as few need them.
pub(super) fn welcome(languages: &gtk::Box) -> gtk::ScrolledWindow {
    let line = |text: &str, class| {
        gtk::Label::builder()
            .label(text)
            .css_classes([class])
            .justify(gtk::Justification::Center)
            .wrap(true)
            .build()
    };
    let button = labelled(
        Icon::AddFolder,
        tr!("Add Folder"),
        "win.add-folder",
        tr!("Add a folder to the library (Ctrl+O)"),
    );
    button.add_css_class("suggested-action");
    button.set_halign(gtk::Align::Center);
    let hint = if cfg!(windows) {
        tr!("You can also drag folders from Explorer to this window.")
    } else {
        tr!("You can also drag folders from your file manager to this window.")
    };
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .build();
    content.append(&line(tr!("Add a folder to start your library"), "title-3"));
    content.append(&button);
    content.append(&line(hint, "dim-label"));
    content.append(languages);
    gtk::ScrolledWindow::builder()
        .child(&content)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_width(true)
        .propagate_natural_height(true)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .visible(false)
        .build()
}

impl Library {
    pub(super) async fn choose_folder(self: Rc<Self>) {
        let dialog = gtk::FileDialog::builder()
            .title(tr!("Add a Folder"))
            .modal(true)
            .build();
        // Later, the dialog of the desktop knows the last place.
        if self.state.borrow().roots.is_empty()
            && let Some(music) = glib::user_special_dir(glib::UserDirectory::Music)
        {
            dialog.set_initial_folder(Some(&gio::File::for_path(music)));
        }
        let window = self.window.upgrade();
        if let Ok(folder) = dialog.select_folder_future(window.as_ref()).await
            && let Some(path) = folder.path()
        {
            self.show_folder(path);
        }
    }

    /// Show the folder that the app was started with, and add it to the library first if no library
    /// folder contains it. Say so if it was anything else.
    pub(super) fn open(self: &Rc<Self>, given: Vec<PathBuf>) {
        let window = self.window.upgrade().filter(|_| !given.is_empty());
        let Some(window) = window else { return };
        let library = Rc::downgrade(self);
        // Windows only puts a message in the middle of a window that has its size, which it gets with
        // the first frame.
        window.add_tick_callback(move |_, _| {
            glib::spawn_future_local(open(library.clone(), given.clone()));
            glib::ControlFlow::Break
        });
    }

    /// Add the folders that are dropped on the window, as **Add Folder** does.
    pub(super) fn connect_drops(self: &Rc<Self>, window: &gtk::ApplicationWindow) {
        let drops = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        drops.connect_drop(glib::clone!(
            #[weak(rename_to = library)]
            self,
            #[upgrade_or]
            false,
            move |_, files, _, _| {
                let files = files.get::<gdk::FileList>();
                let files = files.map_or_else(|_| Vec::new(), |files| files.files());
                library.take_folders(files.iter().filter_map(FileExt::path).collect())
            }
        ));
        window.add_controller(drops);
    }

    /// Add the folders among these files to the library that is selected now. Return whether the
    /// library can take folders.
    fn take_folders(self: &Rc<Self>, mut files: Vec<PathBuf>) -> bool {
        if files.is_empty() || !self.can_add() {
            return false;
        }
        let selected = self.navigation.library();
        // A share or a drive can take long to say what they are.
        let look = gio::spawn_blocking(move || {
            files.retain(|path| path.is_dir());
            files
        });
        let library = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let folders = look.await.expect("looking for folders does not panic");
            if let Some(library) = library.upgrade() {
                library.add_dropped(selected, folders);
            }
        });
        true
    }

    /// Add these folders, or show the first one if the library has them all.
    fn add_dropped(self: &Rc<Self>, selected: Option<LibraryId>, folders: Vec<PathBuf>) {
        if folders.is_empty() {
            return;
        }
        if !self.can_add() {
            let reason = tr!("The tag editor was opened meanwhile. Close it, and drop them again.");
            return self.refuse(tr!("Could not add the folders"), reason);
        }
        let is_known = |folder: &PathBuf| self.state.borrow().locate(folder).is_some();
        let (mut known, new): (Vec<_>, Vec<_>) = folders.into_iter().partition(is_known);
        if new.is_empty() {
            self.show_folder(known.swap_remove(0));
        } else {
            self.add_new(selected, new);
        }
    }

    fn can_add(&self) -> bool {
        self.action("add-folder")
            .is_some_and(|add| add.is_enabled())
    }

    /// Add folders to the library that was selected, by itself or by a folder in it, or to the only
    /// one. Otherwise ask for one.
    pub(super) fn add_new(self: &Rc<Self>, selected: Option<LibraryId>, folders: Vec<PathBuf>) {
        let library = selected.or_else(|| {
            let state = self.state.borrow();
            match state.libraries.as_slice() {
                [one] => Some(one.id),
                _ => None,
            }
        });
        if let Some(library) = library {
            self.add_folders(library, folders);
        } else {
            self.choose_library(folders, None);
        }
    }

    /// Read the folders that the index has now, and say which it did not take.
    pub(super) fn added_folders(self: &Rc<Self>, added: Vec<(PathBuf, index::Result<Root>)>) {
        let is_one = added.len() == 1;
        let (mut roots, mut failed) = (Vec::new(), Vec::new());
        for (folder, result) in added {
            match result {
                Ok(root) => roots.push(root),
                Err(error) if is_one => failed.push(error.to_string()),
                Err(error) => failed.push(format!("{}: {error}", folder.display())),
            }
        }
        if !failed.is_empty() {
            let failure = if is_one {
                tr!("Could not add the folder").to_owned()
            } else {
                tr_count!(
                    "Could not add {folders} folder",
                    "Could not add {folders} folders",
                    folders = failed.len()
                )
            };
            self.refuse(&failure, &failed.join("\n\n"));
        }
        let folders = roots.iter().map(|root| (root.id, PathBuf::new()));
        let what = Refresh {
            folders: Some(folders.collect()),
            ..Refresh::default()
        };
        let mut state = self.state.borrow_mut();
        // The user can have gone elsewhere meanwhile.
        if state.requested.is_some() {
            state.requested = roots.first().map(|root| root.path.clone());
        }
        if roots.is_empty() {
            return;
        }
        state.roots.extend(roots.iter().cloned());
        drop(state);
        // The list in view, such as its library's, may show the files of the folders once found.
        self.canvas.update_source(|files: &mut Files| {
            for root in &roots {
                files.add_root(root);
            }
        });
        self.show_names();
        self.show_folders();
        self.show_requested();
        self.send(Job::Refresh(what));
        self.update_summary();
    }
}

async fn open(library: Weak<Library>, mut given: Vec<PathBuf>) {
    let one = given.pop().filter(|_| given.is_empty());
    // A share or a drive can take long to say what it is. One that is away may have the folder.
    let look = gio::spawn_blocking(|| one.filter(|path| !path.is_file()));
    let folder = look.await.expect("looking at a path does not panic");
    let Some(library) = library.upgrade() else {
        return;
    };
    match folder {
        Some(folder) => library.show_folder(folder),
        None => library.refuse(
            tr!("The app opens one folder at a time"),
            tr!(
                "For a single file, open the folder that it is in. To add several folders, drag them \
                 to this window."
            ),
        ),
    }
}
