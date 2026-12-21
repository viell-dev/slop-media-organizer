//! Library window commands, their shortcuts and when they are available.

use std::{path::PathBuf, rc::Rc};

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::grid::Grid;

use super::{Library, Pending, Target};

pub(super) fn shortcuts(app: &gtk::Application) {
    for (action, keys) in [
        ("win.add-folder", &["<Control>o"][..]),
        ("win.refresh", &["F5", "<Control>r"]),
        ("win.edit-tags", &["<Control>e"]),
        ("win.find", &["<Control>f"]),
        (
            "win.add-to-playlist",
            &["<Control>Return", "<Control>KP_Enter"],
        ),
        (
            "win.play-next",
            &["<Control><Shift>Return", "<Control><Shift>KP_Enter"],
        ),
        ("win.play-pause", &["<Control>p"]),
        ("win.stop", &["<Control><Shift>p"]),
        ("win.previous", &["<Control>b"]),
        ("win.next", &["<Control>n"]),
        ("win.shuffle", &["<Control>u"]),
        ("win.repeat", &["<Control>l"]),
        ("win.settings", &["<Control>comma"]),
        ("batch.save", &["<Control>s"]),
    ] {
        app.set_accels_for_action(action, keys);
    }
}

impl Library {
    pub(super) fn install_actions(self: &Rc<Self>, window: &gtk::ApplicationWindow) {
        let add = |name: &str, run: fn(&Rc<Self>)| {
            let action = gio::SimpleAction::new(name, None);
            let library = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                if let Some(library) = library.upgrade() {
                    run(&library);
                }
            });
            window.add_action(&action);
        };
        add("add-folder", |library| {
            glib::spawn_future_local(Rc::clone(library).choose_folder());
        });
        add("refresh", |library| {
            // A folder under Locations is listed again. The index is not concerned.
            if let Some(Target::Place(folder)) = library.navigation.target() {
                library.list_place(Some(folder));
            } else if !library.navigation.open_drive() {
                library.ask_to_refresh_all();
            }
        });
        add("refresh-all", |library| library.ask_to_refresh_all());
        add("edit-tags", Self::edit_selection);
        add("remove-folder", |library| {
            if let Some(Target::Folder { root, .. }) = library.navigation.target() {
                glib::spawn_future_local(Rc::clone(library).remove_folder(root));
            }
        });
        add("find", |library| {
            library.search.grab_focus();
        });
        add("add-to-playlist", |library| library.add_to_playlist(false));
        add("play-next", |library| library.add_to_playlist(true));
        add("play-pause", |library| library.player.toggle());
        add("stop", |library| library.player.stop());
        add("previous", |library| library.player.previous());
        add("next", |library| library.player.next());
        add("shuffle", |library| library.player.change_shuffle());
        add("repeat", |library| {
            library.player.change_repeat();
            library.update_actions();
        });
        add("settings", |library| library.open_settings());
        // These are given the path of a folder, so that a menu command acts on the row it was
        // opened for.
        let add = |name: &str, run: fn(&Rc<Self>, PathBuf)| {
            let action = gio::SimpleAction::new(name, Some(&PathBuf::static_variant_type()));
            let library = Rc::downgrade(self);
            action.connect_activate(move |_, folder| {
                if let Some(library) = library.upgrade()
                    && let Some(folder) = folder.and_then(glib::Variant::get)
                {
                    run(&library, folder);
                }
            });
            window.add_action(&action);
        };
        // Goes to the folder if it is in a library.
        add("add-to-library", Self::show_folder);
        add("refresh-folder", |library, folder| {
            library.ask_to_refresh(&folder);
        });
        add("remove-from-library", |library, folder| {
            let root = library.state.borrow().locate(&folder);
            if let Some((root, _)) = root {
                glib::spawn_future_local(Rc::clone(library).remove_folder(root));
            }
        });
    }

    pub(super) fn action(&self, name: &str) -> Option<gio::SimpleAction> {
        self.window
            .upgrade()?
            .lookup_action(name)
            .and_downcast::<gio::SimpleAction>()
    }

    /// Enable the commands that apply now.
    pub(super) fn update_actions(&self) {
        let state = self.state.borrow();
        let free = state.editor.is_none();
        let idle = state.ready && free;
        let selected = self.canvas.read_grid(Grid::selected_count) > 0;
        let target = self.navigation.target();
        let root = matches!(&target, Some(Target::Folder { path, .. })
            if path.as_os_str().is_empty());
        // A folder or drive under Locations needs no index.
        let place = matches!(target, Some(Target::Place(_) | Target::Drive(_)));
        let remove_queued = state
            .pending
            .iter()
            .any(|(kind, _)| *kind == Pending::Remove);
        let refreshable = idle && !state.roots.is_empty();
        // Before the stored playlist is there, songs would end up in front of it.
        let addable = selected && (state.ready || state.unavailable);
        let [playable, stoppable, previous, next] = self.player.offers();
        for (name, enabled) in [
            ("add-folder", idle),
            ("refresh", if place { free } else { refreshable }),
            ("refresh-all", refreshable),
            ("refresh-folder", refreshable),
            ("edit-tags", (idle || place && free) && selected),
            ("add-to-library", idle),
            ("remove-folder", idle && root && !remove_queued),
            ("remove-from-library", idle && !remove_queued),
            ("add-to-playlist", addable),
            ("play-next", addable),
            ("play-pause", playable),
            ("stop", stoppable),
            ("previous", previous),
            ("next", next),
            // The libraries are among what there is to choose about, so they have to be known.
            ("settings", free && state.ready),
        ] {
            if let Some(action) = self.action(name) {
                action.set_enabled(enabled);
            }
        }
    }
}
