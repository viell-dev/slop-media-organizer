//! The choice of where the folders of a template are.

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
};

use gtk::{accessible::Property, gio, glib, prelude::*};
use media_organizer::{rename::Place, tr};

/// The name of a folder that is one of the library folders and the only one with that name.
pub(in crate::ui::rename) fn library_name(folder: &Path, libraries: &[PathBuf]) -> Option<String> {
    let own = folder.file_name()?;
    let mut alike = libraries
        .iter()
        .filter(|other| other.file_name() == Some(own));
    let is_only = alike.next()? == folder && alike.next().is_none();
    is_only.then(|| own.to_string_lossy().into_owned())
}

/// The row for a place.
fn title(place: &Place, libraries: &[PathBuf]) -> String {
    let Place::Folder(folder) = place else {
        return tr!(
            // Translators: The end of a sentence that starts with “Move and rename” or “Copy and
            // rename”.
            "in the library folder of each file"
        )
        .to_owned();
    };
    match library_name(folder, libraries) {
        Some(library) => tr!(
            // Translators: The end of a sentence that starts with “Move and rename” or “Copy and
            // rename”. {library} is the name of a folder.
            "into the library folder {library}",
            library
        ),
        None => tr!(
            // Translators: The end of a sentence that starts with “Move and rename” or “Copy and
            // rename”. {folder} is the path of a folder.
            "into {folder}",
            folder = folder.display()
        ),
    }
}

/// Told the place that the user chooses.
type Listener = Box<dyn Fn(Place)>;

pub(super) struct Places {
    pub(super) widget: gtk::DropDown,
    window: glib::WeakRef<gtk::Window>,
    libraries: Vec<PathBuf>,
    /// The places that are offered, before the row for another one.
    offered: RefCell<Vec<Place>>,
    chosen: RefCell<Place>,
    changed: RefCell<Option<Listener>>,
}

impl Places {
    pub(super) fn new(window: &gtk::Window, place: &Place, libraries: &[PathBuf]) -> Rc<Self> {
        let widget = gtk::DropDown::builder().hexpand(true).build();
        widget.update_property(&[Property::Label(tr!("Where the folders are"))]);
        let places = Rc::new(Self {
            widget,
            window: window.downgrade(),
            libraries: libraries.to_vec(),
            offered: RefCell::default(),
            chosen: RefCell::new(place.clone()),
            changed: RefCell::default(),
        });
        places.fill();
        places.widget.connect_selected_notify(glib::clone!(
            #[weak]
            places,
            move |choice| {
                let place = places
                    .offered
                    .borrow()
                    .get(choice.selected() as usize)
                    .cloned();
                match place {
                    Some(place) => places.choose(place),
                    None => {
                        glib::spawn_future_local(places.ask());
                    }
                }
            }
        ));
        places
    }

    pub(super) fn connect_changed(&self, changed: impl Fn(Place) + 'static) {
        self.changed.replace(Some(Box::new(changed)));
    }

    /// Offer the library folders and the chosen place.
    fn fill(&self) {
        let chosen = self.chosen.borrow().clone();
        let libraries = self.libraries.iter().cloned().map(Place::Folder);
        let mut places: Vec<_> = [Place::Own].into_iter().chain(libraries).collect();
        if !places.contains(&chosen) {
            places.push(chosen.clone());
        }
        let names = places.iter().map(|place| title(place, &self.libraries));
        let mut names: Vec<_> = names.collect();
        let other = tr!(
            // Translators: The end of a sentence that starts with “Move and rename” or “Copy and
            // rename”. It lets the user choose a folder.
            "into another folder"
        );
        names.push(other.to_owned());
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        let index = places.iter().position(|place| *place == chosen);
        // The first row is chosen while the list changes, which is not the user's choice.
        self.offered.replace(vec![chosen]);
        self.widget.set_model(Some(&gtk::StringList::new(&names)));
        self.offered.replace(places);
        let index = index.and_then(|index| u32::try_from(index).ok());
        self.widget.set_selected(index.unwrap_or(0));
    }

    fn choose(&self, place: Place) {
        if *self.chosen.borrow() == place {
            return;
        }
        self.chosen.replace(place.clone());
        if let Some(changed) = &*self.changed.borrow() {
            changed(place);
        }
    }

    /// Have the user choose another folder. Without one, everything stays as it is.
    async fn ask(self: Rc<Self>) {
        let dialog = gtk::FileDialog::builder()
            .title(tr!("Choose a Folder"))
            .modal(true)
            .build();
        if let Place::Folder(folder) = &*self.chosen.borrow() {
            dialog.set_initial_folder(Some(&gio::File::for_path(folder)));
        }
        let window = self.window.upgrade();
        let folder = dialog.select_folder_future(window.as_ref()).await;
        if let Some(path) = folder.ok().and_then(|folder| folder.path()) {
            self.choose(Place::Folder(path));
        }
        self.fill();
    }
}
