//! Create and rename libraries, choose where a folder belongs, and forget a library.

use std::{collections::HashSet, path::PathBuf, rc::Rc};

use gtk::{accessible::Relation, gio, glib, prelude::*};
use media_organizer::{
    library::{self as index, LibraryId, Root, RootId, Store},
    tr, tr_count, tr_in,
};

use super::{Job, Library, Target, lost_values, refresh};
use crate::ui::{appearance::Panel, dialog, icons::Icon};

/// How many of the folders to add the question for their library names.
const SHOWN: usize = 5;

impl Library {
    /// Ask for the name of a new or existing library.
    pub(super) fn name_library(self: &Rc<Self>, rename: Option<LibraryId>) {
        let Some(parent) = self.window.upgrade() else {
            return;
        };
        let libraries = self.state.borrow().libraries.clone();
        let (heading, label, initial) = if let Some(id) = rename {
            let Some(known) = libraries.iter().find(|item| item.id == id) else {
                return;
            };
            (tr!("Rename Library"), tr!("Rename"), known.name.as_str())
        } else {
            (tr!("New Library"), tr!("Create"), "")
        };
        let (window, content) = dialog::titled(parent.upcast_ref(), Icon::Library, heading, 402);
        dialog::set_panel(&window, Panel::Navigation);
        let title = gtk::Label::builder()
            .label(tr_in!("library", "Name"))
            .xalign(0.0)
            .build();
        let name = gtk::Entry::builder()
            .text(initial)
            .activates_default(true)
            .build();
        name.update_relation(&[Relation::LabelledBy(&[title.upcast_ref()])]);
        let is_first = rename.is_some_and(|id| index::Library::is_first(&libraries, id));
        if is_first {
            name.set_placeholder_text(Some(index::Library::first_name()));
        }
        let warning = gtk::Label::builder()
            .label(tr!("A library already has this name."))
            .xalign(0.0)
            .build();
        name.update_relation(&[Relation::DescribedBy(&[warning.upcast_ref()])]);
        content.append(&title);
        content.append(&name);
        content.append(&warning);
        let save = gtk::Button::with_label(label);
        save.add_css_class("suggested-action");
        dialog::buttons(&window, &content, &save);
        let check = glib::clone!(
            #[weak]
            save,
            move |entry: &gtk::Entry| {
                let text = entry.text();
                let valid = index::Library::can_name(&libraries, rename, &text);
                save.set_sensitive(valid);
                warning.set_visible(!valid && (is_first || !text.trim().is_empty()));
            }
        );
        check(&name);
        name.connect_changed(check);
        save.connect_clicked(glib::clone!(
            #[weak]
            name,
            #[weak]
            window,
            #[weak(rename_to = library)]
            self,
            move |_| {
                let name = name.text().to_string();
                window.close();
                library.change_folders(
                    tr!("Could not save the library name"),
                    move |store| store.name_library(rename, &name),
                    Self::named_library,
                );
            }
        ));
        window.present();
        name.grab_focus();
    }

    fn named_library(self: &Rc<Self>, named: index::Library) {
        let id = named.id;
        let mut state = self.state.borrow_mut();
        if let Some(known) = state.libraries.iter_mut().find(|item| item.id == id) {
            *known = named;
        } else {
            state.libraries.push(named);
        }
        drop(state);
        self.show_folders();
        self.navigation.select(&Target::Library(id));
        self.update_summary();
    }

    pub(super) fn move_folder(self: &Rc<Self>, folder: PathBuf) {
        let root = self
            .state
            .borrow()
            .roots
            .iter()
            .find(|root| root.path == folder)
            .cloned();
        if let Some(root) = root {
            self.choose_library(vec![folder], Some(root));
        }
    }

    /// Show only possible destinations. Moving is a change to the index alone.
    pub(super) fn choose_library(self: &Rc<Self>, folders: Vec<PathBuf>, moving: Option<Root>) {
        let Some(parent) = self.window.upgrade() else {
            return;
        };
        let mut libraries = self.state.borrow().libraries.clone();
        let (title, label) = if let Some(root) = &moving {
            libraries.retain(|library| library.id != root.library);
            (tr!("Move to Library"), tr!("Move"))
        } else {
            (tr!("Add to Library"), tr!("Add"))
        };
        if libraries.is_empty() {
            return;
        }
        let (window, content) = dialog::titled(parent.upcast_ref(), Icon::Library, title, 440);
        dialog::set_panel(&window, Panel::Navigation);
        for folder in folders.iter().take(SHOWN) {
            content.append(&refresh::path(folder));
        }
        if let more @ 1.. = folders.len().saturating_sub(SHOWN) {
            let more = tr_count!(
                "and {folders} folder more",
                "and {folders} folders more",
                folders = more
            );
            content.append(&gtk::Label::builder().label(more).xalign(0.0).build());
        }
        let names: Vec<_> = libraries
            .iter()
            .map(|library| library.name.as_str())
            .collect();
        let choice = gtk::DropDown::from_strings(&names);
        let target = gtk::Label::builder()
            .label(tr!("Library"))
            .xalign(0.0)
            .build();
        choice.update_relation(&[Relation::LabelledBy(&[target.upcast_ref()])]);
        content.append(&target);
        content.append(&choice);
        if moving.is_some() {
            let note = gtk::Label::builder()
                .label(tr!(
                    "Files stay where they are. Values kept only in the library move with the folder."
                ))
                .xalign(0.0)
                .wrap(true)
                .build();
            content.append(&note);
        }
        let action = gtk::Button::with_label(label);
        action.add_css_class("suggested-action");
        dialog::buttons(&window, &content, &action);
        action.connect_clicked(glib::clone!(
            #[weak]
            choice,
            #[weak]
            window,
            #[weak(rename_to = library)]
            self,
            move |_| {
                let Some(to) = libraries
                    .get(choice.selected() as usize)
                    .map(|item| item.id)
                else {
                    return;
                };
                window.close();
                if let Some(root) = &moving {
                    let id = root.id;
                    library.change_folders(
                        tr!("Could not move the folder"),
                        move |store| store.move_root(id, to),
                        move |library, ()| library.moved_folder(id, to),
                    );
                } else {
                    library.add_folders(to, folders.clone());
                }
            }
        ));
        window.present();
        choice.grab_focus();
    }

    fn moved_folder(&self, id: RootId, to: LibraryId) {
        let mut state = self.state.borrow_mut();
        let Some(root) = state.roots.iter_mut().find(|root| root.id == id) else {
            return;
        };
        root.library = to;
        drop(state);
        self.show_folders();
        self.navigation.select(&Target::Folder {
            root: id,
            path: PathBuf::new(),
        });
        self.show_work();
    }

    /// Add folders to a library, and show the first one.
    pub(super) fn add_folders(self: &Rc<Self>, id: LibraryId, folders: Vec<PathBuf>) {
        self.end_search();
        self.state.borrow_mut().requested = folders.first().cloned();
        self.change_folders(
            tr!("Could not change the library"),
            move |store| {
                let folders = folders.into_iter();
                let added = folders.map(|folder| {
                    let root = store.add_root(id, &folder);
                    (folder, root)
                });
                Ok(added.collect())
            },
            Self::added_folders,
        );
    }

    /// Use a separate connection for short changes so they do not have to wait for a refresh.
    fn change_folders<T: Send + 'static>(
        self: &Rc<Self>,
        failure: &'static str,
        change: impl FnOnce(&mut Store) -> index::Result<T> + Send + 'static,
        done: impl FnOnce(&Rc<Self>, T) + 'static,
    ) {
        self.state.borrow_mut().changing += 1;
        self.update_actions();
        let database = self.paths.database.clone();
        let job = gio::spawn_blocking(move || change(&mut Store::open(&database)?));
        let library = Rc::clone(self);
        glib::spawn_future_local(async move {
            let result = job.await.expect("changing library folders does not panic");
            library.state.borrow_mut().changing -= 1;
            match result {
                Ok(value) => done(&library, value),
                Err(error) => {
                    library.state.borrow_mut().requested = None;
                    library.refuse(failure, &error.to_string());
                }
            }
            library.update_actions();
        });
    }

    pub(super) async fn remove_library(self: Rc<Self>, id: LibraryId) {
        let (name, roots, files) = {
            let state = self.state.borrow();
            let Some(named) = state.additional_library(id) else {
                return;
            };
            let roots: HashSet<_> = state
                .roots
                .iter()
                .filter(|root| root.library == id)
                .map(|root| root.id)
                .collect();
            let files = state
                .entries
                .iter()
                .filter(|entry| roots.contains(&entry.root))
                .count();
            (named.name.clone(), roots, files)
        };
        let mut lost = Vec::new();
        for &root in &roots {
            match self.custom_tags.kept_in(root) {
                Ok(files) => lost.extend(files),
                Err(error) => {
                    let failure = tr!("Failed to read the library index");
                    self.index_failed(failure, &error.to_string());
                    self.update_issues();
                    return;
                }
            }
        }
        lost.sort_unstable();
        let mut detail = if roots.len() == 1 {
            tr_count!(
                "The library leaves the index along with 1 folder and {files} file. Nothing on \
                 disk is deleted.",
                "The library leaves the index along with 1 folder and {files} files. Nothing on \
                 disk is deleted.",
                files
            )
        } else {
            tr_count!(
                "The library leaves the index along with {folders} folders and {files} file. \
                 Nothing on disk is deleted.",
                "The library leaves the index along with {folders} folders and {files} files. \
                 Nothing on disk is deleted.",
                files,
                folders = roots.len()
            )
        };
        if !lost.is_empty() {
            detail.push_str("\n\n");
            detail.push_str(&lost_values(lost.len()));
        }
        let dialog = gtk::AlertDialog::builder()
            .modal(true)
            .message(tr!("Remove the library “{name}”?", name))
            .detail(detail)
            .buttons([tr!("Cancel"), tr!("Remove Library")])
            .cancel_button(0)
            .default_button(0)
            .build();
        if dialog.choose_future(self.window.upgrade().as_ref()).await == Ok(1) {
            self.remove(Job::RemoveLibrary(id, roots, lost));
        }
    }

    pub(super) fn removed_folders(&self, roots: &HashSet<RootId>) {
        {
            let mut state = self.state.borrow_mut();
            state.roots.retain(|known| !roots.contains(&known.id));
            state
                .failures
                .retain(|(known, _)| known.is_none_or(|id| !roots.contains(&id)));
            state.forget(|entry| roots.contains(&entry.root));
        }
        self.show_names();
        self.show_folders();
        self.refresh_values(true);
        self.show_scope();
    }
}
