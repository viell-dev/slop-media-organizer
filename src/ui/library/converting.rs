//! Converting files from the library window: it opens **Convert Files** on the selection, and has the
//! library take the new files.

use std::{collections::HashMap, rc::Rc};

use gtk::prelude::*;
use media_organizer::{convert, library::RenamedFiles};

use super::{Library, worker::Job};
use crate::ui::{
    convert::{Opening, Settings, open},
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
        let [settings, change, made, closed] = [(); 4].map(|()| self.this.clone());
        let opening = Opening {
            songs,
            settings: Box::new(move || {
                let library = settings.upgrade();
                library.map_or_else(Settings::default, |library| library.for_converting())
            }),
            change: Box::new(move |window, applied| {
                if let Some(library) = change.upgrade() {
                    let pages = library.open_settings_over(window, applied);
                    pages.go_to(CONVERTING);
                }
            }),
            choices: self.paths.converting.clone(),
            made: Box::new(move |files| {
                if let Some(library) = made.upgrade() {
                    library.take_new(files);
                }
            }),
        };
        let converting = open(window.upcast_ref(), opening, move || {
            if let Some(library) = closed.upgrade() {
                library.window_closed();
            }
        });
        if let Some(window) = converting.window() {
            self.opened(&window);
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
