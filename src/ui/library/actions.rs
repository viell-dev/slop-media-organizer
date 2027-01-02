//! Library window commands, their shortcuts and when they are available.

use std::{path::PathBuf, rc::Rc};

use gtk::{gio, glib, prelude::*};
use media_organizer::{
    folder::Calculation,
    library::{LibraryId, Playlist},
    tags::Field,
};

use super::{At, Library, Target};
use crate::ui::{guide, replaygain};

/// The calculations for the list. For those that take all files as one, the tag editor shows which
/// files these are.
pub(super) static CALCULATIONS: [&[Calculation]; 1] = [&Calculation::BY_TAGS];

impl Library {
    pub(super) fn install_actions(
        self: &Rc<Self>,
        app: &gtk::Application,
        window: &gtk::ApplicationWindow,
    ) {
        // The action is that of the tag editor's window.
        app.set_accels_for_action("batch.save", &["<Control>s"]);
        guide::install(app);
        let add = |name: &str, keys: &[&str], run: fn(&Rc<Self>)| {
            if !keys.is_empty() {
                app.set_accels_for_action(&format!("win.{name}"), keys);
            }
            let action = gio::SimpleAction::new(name, None);
            let library = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                if let Some(library) = library.upgrade() {
                    // The list follows what is typed with a short delay, and the keys can be faster.
                    library.apply_search();
                    run(&library);
                }
            });
            window.add_action(&action);
        };
        add("add-folder", &["<Control>o"], |library| {
            glib::spawn_future_local(Rc::clone(library).choose_folder());
        });
        add("new-library", &[], |library| library.name_library(None));
        add("refresh", &["F5", "<Control>r"], |library| {
            // A folder under This device is listed again. The index is not concerned.
            if let Some(Target::Place(folder)) = library.navigation.target() {
                library.list_place(Some(folder));
            } else if !library.navigation.open_drive() {
                library.ask_to_refresh_all();
            }
        });
        add("edit-tags", &["<Control>e"], Self::edit_selection);
        add(
            "edit-in-wizard",
            &["<Control><Shift>e"],
            Self::edit_in_wizard,
        );
        add("edit-subtracks", &[], Self::edit_subtracks);
        add("remove-subtracks", &[], Self::remove_subtracks);
        add("rename-files", &["F2"], Self::rename_selection);
        add("convert-files", &[], Self::convert_selection);
        add("rip-songs", &[], Self::rip_selection);
        add("rip-listed", &[], Self::rip_listed);
        add("forget-files", &[], Self::forget_selection);
        add("delete-files", &[], Self::delete_selection);
        add("delete-from-playlist", &[], Self::delete_listed);
        let library = Rc::downgrade(self);
        window.add_action(&replaygain::action(&CALCULATIONS, move |calculation| {
            if let Some(library) = library.upgrade() {
                library.calculate(calculation);
            }
        }));
        add("update", &[], |library| library.offer_update());
        add("find", &["<Control>f"], |library| {
            library.search.grab_focus();
        });
        add(
            "add-to-playlist",
            &["<Control>Return", "<Control>KP_Enter"],
            |library| {
                library.add_to_playlist(library.selected_songs(false), At::End);
            },
        );
        add(
            "play-next",
            &["<Control><Shift>Return", "<Control><Shift>KP_Enter"],
            |library| {
                library.add_to_playlist(library.selected_songs(false), At::Next);
            },
        );
        add("add-subtracks-to-playlist", &[], |library| {
            library.add_to_playlist(library.selected_songs(true), At::End);
        });
        // For the chosen row of the Navigation panel, which is what the list shows.
        add("play-listed", &[], |library| library.play_listed());
        add("add-listed-to-playlist", &[], |library| {
            library.add_to_playlist(library.listed_songs(), At::End);
        });
        Self::add_player_actions(&add);
        let video = Rc::downgrade(&self.player.video);
        window.connect_fullscreened_notify(move |window| {
            if !window.is_fullscreen()
                && let Some(video) = video.upgrade()
            {
                video.unfullscreened();
            }
        });
        add("settings", &["<Control>comma"], |library| {
            library.open_settings();
        });
        self.install_folder_actions(window);
    }

    /// Add the commands of the player with a function that takes their name, keys and work.
    fn add_player_actions(add: &impl Fn(&str, &[&str], fn(&Rc<Self>))) {
        add("play-pause", &["<Control>p"], |library| {
            library.player.toggle();
        });
        add("stop", &["<Control><Shift>p"], |library| {
            library.player.stop();
        });
        add("previous", &["<Control>b"], |library| {
            library.player.previous();
        });
        add("next", &["<Control>n"], |library| library.player.next());
        add("shuffle", &["<Control>u"], |library| {
            library.player.change_shuffle();
        });
        add("repeat", &["<Control>l"], |library| {
            library.player.change_repeat();
            library.update_actions();
        });
        add("crossfade", &[], |library| {
            library.player.change_crossfade();
        });
        add("equalizer", &[], Self::open_equalizer);
        add("picture", &[], |library| {
            library.player.video.change_open();
            library.update_actions();
        });
        add("favorite", &[], Self::change_favorite);
        add("mute", &["<Control>m"], |library| {
            library.player.change_mute();
        });
        add("theater", &[], |library| {
            library.player.video.change_theater();
        });
        add("fullscreen", &["F11"], |library| {
            library.player.video.change_fullscreen();
        });
    }

    fn open_equalizer(self: &Rc<Self>) {
        if let Some(window) = self.window.upgrade() {
            self.player.equalizing.open(window.upcast_ref());
        }
        // The button shows whether the equalizer is on, and not whether its window is open.
        self.player.equalize();
    }

    /// Use library IDs and folder paths so a menu command acts on the row it was opened for.
    fn install_folder_actions(self: &Rc<Self>, window: &gtk::ApplicationWindow) {
        let named = |name: &str, run: fn(&Rc<Self>, LibraryId)| {
            let action = gio::SimpleAction::new(name, Some(&i64::static_variant_type()));
            let library = Rc::downgrade(self);
            action.connect_activate(move |_, id| {
                if let Some(library) = library.upgrade()
                    && let Some(id) = id.and_then(glib::Variant::get)
                {
                    run(&library, LibraryId(id));
                }
            });
            window.add_action(&action);
        };
        named("rename-library", |library, id| {
            library.name_library(Some(id));
        });
        named("remove-library", |library, id| {
            glib::spawn_future_local(Rc::clone(library).remove_library(id));
        });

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
        add("delete-folder", Self::delete_folder);
        add("move-to-library", Self::move_folder);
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
        let change = idle && !state.is_removing() && state.changing == 0;
        let (rows, selected) = self
            .canvas
            .read_grid(|grid| (grid.rows(), grid.selected_count() > 0));
        let playlist = &self.player.playlist.canvas;
        // Only whole files can be deleted or forgotten, and a song within one is a part of it.
        let files = self.selects_files();
        let listed = playlist.read_grid(|grid| {
            let songs = grid.source::<Playlist>();
            let is_file = |record| songs.is_some_and(|songs| songs.song(record).is_file());
            grid.selects(is_file)
        });
        let target = self.navigation.target();
        // A folder or drive under This device needs no index.
        let place = matches!(target, Some(Target::Place(_) | Target::Drive(_)));
        let opens = idle || place && free;
        let editable = opens && selected;
        let lists_cd = state.live.as_ref().is_some_and(|live| live.cd().is_some());
        let refreshable = idle && !state.roots.is_empty();
        // Before the stored playlist is there, songs would end up in front of it.
        let has_playlist = state.ready || state.unavailable;
        let addable = selected && has_playlist;
        let listed_addable = rows > 0 && has_playlist;
        let [playable, stoppable, previous, next] = self.player.offers();
        // The tag editor can have the file open, with other edits.
        let markable = |field| free && self.player.can_mark(field);
        self.player.stars.set_sensitive(markable(Field::Rating));
        for (name, enabled) in [
            ("add-folder", idle),
            ("new-library", change),
            ("rename-library", change),
            ("remove-library", change && state.libraries.len() > 1),
            ("move-to-library", change && state.libraries.len() > 1),
            ("refresh", if place { free } else { refreshable }),
            ("refresh-folder", refreshable),
            // These take all files of the list if none is selected.
            ("edit-tags", opens && rows > 0),
            ("edit-in-wizard", opens && rows > 0),
            ("edit-subtracks", editable && self.selects_recording()),
            ("remove-subtracks", editable && files),
            ("calculate-replaygain", editable),
            // Without the index, nothing would do it.
            ("rename-files", idle && rows > 0),
            // The library has to take the new files.
            ("convert-files", idle && selected),
            ("rip-songs", idle && selected),
            ("rip-listed", idle && lists_cd),
            ("forget-files", idle && files),
            ("delete-files", idle && files),
            ("delete-from-playlist", idle && listed),
            ("delete-folder", idle),
            ("add-to-library", idle),
            ("remove-from-library", change),
            ("add-to-playlist", addable),
            ("add-subtracks-to-playlist", addable),
            ("play-next", addable),
            ("play-listed", listed_addable),
            ("add-listed-to-playlist", listed_addable),
            ("play-pause", playable),
            ("stop", stoppable),
            ("previous", previous),
            ("next", next),
            ("favorite", markable(Field::Favorite)),
            ("theater", self.player.video.has_picture()),
            ("fullscreen", self.player.video.has_picture()),
            // The libraries are among what there is to choose about, so they have to be known.
            ("settings", idle),
            // A restart would stop what another window does, such as a conversion.
            ("update", free),
        ] {
            if let Some(action) = self.action(name) {
                action.set_enabled(enabled);
            }
        }
        self.languages.set_sensitive(idle);
    }
}
