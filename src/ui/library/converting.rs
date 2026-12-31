//! Converting files from the library window: it opens **Convert Files** on the selection, or **Rip
//! Songs** on that of a CD, and has the library take the new files.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use gtk::prelude::*;
use media_organizer::{
    convert::{self, Disc},
    library::{Names, RenamedFiles},
    tags::{is_on_cd, number_on_cd},
};

use super::{Library, live::Live, printable, worker::Job};
use crate::ui::{
    convert::{Change, GetSettings, Opening, RipOpening, Settings, TagSettings, open, open_rip},
    settings::CONVERTING,
};

impl Library {
    /// Open **Convert Files** on the selected files and songs.
    pub(super) fn convert_selection(self: &Rc<Self>) {
        let Some((window, selection)) = self.window.upgrade().zip(self.selected_for_converting())
        else {
            return;
        };
        let live = selection.live.is_some();
        let songs = self.state.borrow().songs(&selection.files, live);
        let opening = Opening {
            songs,
            settings: self.settings_for_converting(),
            change: self.changes_program(),
            choices: self.paths.converting.clone(),
            made: self.takes_new(),
        };
        let converting = open(window.upcast_ref(), opening, self.closes_window());
        if let Some(window) = converting.window() {
            self.opened(&window);
        }
    }

    /// Open **Rip Songs** on the selected songs of a CD.
    pub(super) fn rip_selection(self: &Rc<Self>) {
        let Some((window, selection)) = self.window.upgrade().zip(self.selected_for_converting())
        else {
            return;
        };
        let paths = selection.files.iter().map(|(_, path)| &**path);
        if let Some((folder, songs)) = songs_of_cd(paths) {
            self.rip(window.upcast_ref(), folder, Some(songs));
        }
    }

    /// Open **Rip Songs** on all songs of the CD that is listed, also those that a search leaves out.
    pub(super) fn rip_listed(self: &Rc<Self>) {
        let folder = {
            let mut state = self.state.borrow_mut();
            // A folder still waiting to be shown would change the list under the window.
            state.requested = None;
            state.live.as_ref().and_then(Live::cd).map(Path::to_owned)
        };
        if let Some((window, folder)) = self.window.upgrade().zip(folder) {
            self.rip(window.upcast_ref(), folder, None);
        }
    }

    /// Open **Rip Songs** on these songs of the CD that a folder stands for, or on all of them.
    pub(super) fn rip(
        self: &Rc<Self>,
        window: &gtk::Window,
        folder: PathBuf,
        songs: Option<Vec<u8>>,
    ) {
        let tags = self.this.clone();
        let libraries = {
            let state = self.state.borrow();
            let names = Names::new(&state.roots);
            let folders = state.roots.iter().map(|root| &root.path);
            let folders = folders.map(|folder| (folder.clone(), printable(&names.of(folder))));
            folders.collect()
        };
        let opening = RipOpening {
            songs,
            libraries,
            disc: disc_at(folder),
            settings: self.settings_for_converting(),
            tags: Box::new(move || {
                let library = tags.upgrade();
                library.map_or_default(|library| library.for_look_up())
            }),
            change: self.changes_program(),
            choices: self.paths.converting.clone(),
            templates: self.paths.templates.clone(),
            made: self.takes_new(),
        };
        let ripping = open_rip(window, opening, self.closes_window());
        self.opened(&ripping);
    }

    fn settings_for_converting(&self) -> GetSettings {
        let library = self.this.clone();
        Box::new(move || {
            let library = library.upgrade();
            library.map_or_default(|library| library.for_converting())
        })
    }

    /// What opens the settings for the program that converts files.
    fn changes_program(&self) -> Change {
        let library = self.this.clone();
        Box::new(move |window, applied| {
            if let Some(library) = library.upgrade() {
                let pages = library.open_settings_over(window, applied);
                pages.go_to(CONVERTING);
            }
        })
    }

    fn takes_new(&self) -> Box<dyn Fn(RenamedFiles)> {
        let library = self.this.clone();
        Box::new(move |files| {
            if let Some(library) = library.upgrade() {
                library.take_new(files);
            }
        })
    }

    fn closes_window(&self) -> impl FnOnce() + 'static {
        let library = self.this.clone();
        move || {
            if let Some(library) = library.upgrade() {
                library.window_closed();
            }
        }
    }

    fn for_look_up(&self) -> TagSettings {
        let settings = self.settings.borrow();
        TagSettings {
            names: settings.names.clone(),
            splitting: settings.splitting.clone(),
            values: settings.values.clone(),
            file: self.paths.settings.clone(),
        }
    }

    fn for_converting(&self) -> Settings {
        let roots = &self.state.borrow().roots;
        let settings = self.settings.borrow();
        Settings {
            files: convert::Settings {
                custom: self.custom_tags.current(),
                libraries: roots.iter().map(|root| root.path.clone()).collect(),
                replacements: settings.replacements.clone(),
            },
            program: settings.converter.clone(),
            programs: self.paths.programs.clone(),
        }
    }

    /// List new files, those in library folders and those in the folder in view.
    fn take_new(self: &Rc<Self>, files: RenamedFiles) {
        self.send_first(Job::Add(files));
        self.list_renamed(&HashMap::new());
    }
}

/// The folder of a CD and the numbers of its songs, if these are all from one.
pub(super) fn songs_of_cd<'a>(files: impl Iterator<Item = &'a Path>) -> Option<(PathBuf, Vec<u8>)> {
    let mut files = files.peekable();
    let folder = files.peek()?.parent()?;
    let numbers = files.map(|file| {
        let number = number_on_cd(file)?;
        (is_on_cd(file) && file.parent() == Some(folder)).then_some(number)
    });
    Some((folder.to_owned(), numbers.collect::<Option<_>>()?))
}

type LooksAtDisc = Arc<dyn Fn() -> Result<Disc, String> + Send + Sync>;

#[cfg(test)]
thread_local! {
    /// Used in place of a drive.
    pub(super) static DISC: std::cell::RefCell<Option<LooksAtDisc>> =
        const { std::cell::RefCell::new(None) };
}

/// What looks at the disc that a folder stands for.
fn disc_at(folder: PathBuf) -> LooksAtDisc {
    #[cfg(test)]
    if let Some(disc) = DISC.with_borrow(Clone::clone) {
        return disc;
    }
    Arc::new(move || Disc::open(&folder))
}
