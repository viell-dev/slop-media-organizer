//! Renaming files from the library window: it opens **Rename Files** on the selection, has the index
//! thread do the work, and follows it with the playlist and the lists.

use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, SystemTime},
};

use gtk::{glib, prelude::*};
use media_organizer::{
    issues::Issue,
    library::{Entry, RenamedFiles, Song},
    rename, tr, tr_count,
};

use super::{Library, Pending, State, live, worker::Job};
use crate::ui::rename::{Opening, RenameFiles, Renamed, Renaming, open};

/// What the library window keeps about renames.
#[derive(Default)]
pub(super) struct Renames {
    window: std::rc::Weak<RenameFiles>,
    /// The last one, if it can be undone.
    pub(super) last: Option<rename::Last>,
    /// Why one that was interrupted is still halfway.
    pub(super) halfway: Option<String>,
    /// The old and new paths of the files that are being followed. The playlist has the new ones.
    followed: HashMap<PathBuf, PathBuf>,
}

impl Renames {
    /// Whether the playlist follows this move of a file already.
    pub(super) fn has_followed(&self, from: &Path, to: &Path) -> bool {
        self.followed.get(from).is_some_and(|known| known == to)
    }

    /// Keep whether a rename is halfway now, and the last one that can be undone. Returns the files
    /// that were followed.
    fn end(
        &mut self,
        halfway: Option<String>,
        last: Option<rename::Last>,
    ) -> HashMap<PathBuf, PathBuf> {
        self.last = last;
        self.halfway = halfway;
        std::mem::take(&mut self.followed)
    }
}

impl State {
    /// The files of a selection, or songs within them, with the folder that each is in. For a file of a
    /// live list that is in a library too, what the library knows of it.
    pub(super) fn songs(&self, files: &[(Rc<Entry>, PathBuf)], live: bool) -> Vec<rename::Song> {
        let folder = self.live.as_ref().map(live::Live::folder);
        let indexed = if live {
            self.indexed(files.iter().map(|(_, path)| path))
        } else {
            HashMap::new()
        };
        let known = |path| {
            let position = self.positions.get(indexed.get(path)?)?;
            self.entries.get(*position)
        };
        let songs = files.iter().map(|(entry, path)| {
            let root = if live {
                self.locate(path).and_then(|(root, _)| self.root(root))
            } else {
                self.root(entry.root)
            };
            let base = root.map(|root| root.path.as_path()).or(folder);
            let base = base.or(path.parent()).unwrap_or(path);
            rename::Song {
                path: path.clone(),
                base: base.to_owned(),
                in_library: root.is_some(),
                entry: known(path).map_or_else(
                    || Entry::clone(entry),
                    |file| Rc::unwrap_or_clone(entry.in_file(file, self.songs.custom())),
                ),
            }
        });
        songs.collect()
    }

    /// Folders that hold more than one album, or other things. They stay, also when they are empty.
    pub(super) fn shared_folders(&self) -> HashSet<PathBuf> {
        use glib::UserDirectory as Folder;
        let special = [
            Folder::Desktop,
            Folder::Documents,
            Folder::Downloads,
            Folder::Music,
            Folder::Pictures,
            Folder::PublicShare,
            Folder::Templates,
            Folder::Videos,
        ];
        let special = special.into_iter().filter_map(glib::user_special_dir);
        let roots = self.roots.iter().map(|root| root.path.clone());
        let live = self.live.iter().map(|live| live.folder().to_owned());
        let home = [glib::home_dir()];
        special.chain(roots).chain(live).chain(home).collect()
    }

    /// The song at a path: the one of the index, or else one that has the tags of `like`.
    fn song_at(&self, path: &Path, like: Option<&Rc<Entry>>) -> Song {
        if let Some((root, relative)) = self.locate(path)
            && let Some(like) = like
        {
            let folder = self.root(root).map_or(path, |root| &root.path);
            return Song {
                folder: folder.into(),
                entry: Rc::new(Entry {
                    root,
                    path: relative,
                    ..Entry::clone(like)
                }),
            };
        }
        let song = live::unread_song(path);
        let content = like.map(|like| like.content.clone());
        Song {
            entry: Rc::new(Entry {
                content: content.unwrap_or(song.entry.content.clone()),
                ..Entry::clone(&song.entry)
            }),
            ..song
        }
    }

    /// The issue of a rename that is still halfway.
    pub(super) fn halfway_issue(&self) -> Option<Issue> {
        let reason = self.renames.halfway.as_ref()?;
        let text = tr!(
            "The app was interrupted while it renamed files, and cannot finish it or put them \
             back now. It tries again when it starts, when the library is refreshed (F5), and \
             when you open Rename Files."
        );
        let folder = glib::user_data_dir();
        Some(Issue::new(
            tr!("Renaming is still halfway"),
            folder,
            text,
            reason,
        ))
    }
}

impl Library {
    /// Open **Rename Files** on the selected files, or on all in the list.
    pub(super) fn rename_selection(self: &Rc<Self>) {
        let Some((window, selection)) = self.window.upgrade().zip(self.selection()) else {
            return;
        };
        let opening = {
            let state = self.state.borrow();
            Opening {
                songs: state.songs(&selection.files, selection.live.is_some()),
                custom: self.custom_tags.current(),
                folders: state.roots.iter().map(|root| root.path.clone()).collect(),
                shared: state.shared_folders(),
                replacements: self.settings.borrow().replacements.clone(),
                templates: self.paths.templates.clone(),
                last: state.renames.last,
                halfway: state.renames.halfway.is_some(),
            }
        };
        let library = self.this.clone();
        let run = move |what| {
            let library = library.upgrade();
            library.map_or_else(Arc::default, |library| library.rename(what))
        };
        let library = self.this.clone();
        let closed = move || {
            if let Some(library) = library.upgrade() {
                library.window_closed();
            }
        };
        let renaming = open(window.upcast_ref(), opening, run, closed);
        self.state.borrow_mut().renames.window = Rc::downgrade(&renaming);
        if let Some(window) = renaming.window() {
            self.opened(&window);
        }
    }

    /// Have the index thread rename files, before any refresh that is still to be done. Returns what
    /// stops it.
    fn rename(self: &Rc<Self>, what: Renaming) -> Arc<AtomicBool> {
        self.send_first(Job::Rename(what))
    }

    /// Have the index thread do something before any refresh that is still to be done. Returns what
    /// stops it.
    pub(super) fn send_first(self: &Rc<Self>, job: Job) -> Arc<AtomicBool> {
        let interrupted = self.interrupt_refreshes();
        let sent = Pending::of(&job);
        self.send(job);
        let state = self.state.borrow();
        let mut pending = state.pending.iter().rev();
        let job = pending.find(|(kind, _)| *kind == sent);
        let stop = job.map_or_default(|(_, stop)| Arc::clone(stop));
        drop(state);
        for what in interrupted {
            self.send(Job::Refresh(what));
        }
        stop
    }

    /// The window that the user renames files with, if it is open.
    pub(super) fn renaming(&self) -> Option<Rc<RenameFiles>> {
        self.state.borrow().renames.window.upgrade()
    }

    /// Have the playlist follow files to their new paths, all at once, as some can have the old path
    /// of another one.
    pub(super) fn follow_renamed(&self, renamed: &RenamedFiles) {
        if let Some(window) = self.renaming() {
            window.committed();
        }
        if renamed.copies {
            return;
        }
        let songs: Vec<_> = {
            let state = self.state.borrow();
            let files = &renamed.files;
            let indexed = state.indexed(files.iter().map(|file| &file.from));
            let live = state.live.as_ref();
            let songs = files.iter().map(|file| {
                let known = indexed.get(&file.from);
                let known = known.and_then(|id| state.positions.get(id));
                let known = known.map(|position| Rc::clone(&state.entries[*position]));
                let known = known.or_else(|| live?.entry(&file.from));
                (file.from.clone(), state.song_at(&file.to, known.as_ref()))
            });
            songs.collect()
        };
        self.player.follow_all(&songs);
        // The notes of the rename are gone soon, after which nothing would find the files again.
        self.player.playlist.save();
        let paths = renamed.files.iter();
        let paths = paths.map(|file| (file.from.clone(), file.to.clone()));
        self.state.borrow_mut().renames.followed = paths.collect();
    }

    /// Take what came of a rename.
    pub(super) fn renamed(self: &Rc<Self>, renamed: &Renamed, last: Option<rename::Last>) {
        let halfway = match renamed {
            Renamed::Failed(rename::Failure::Stuck(reason)) => Some(reason.clone()),
            _ => None,
        };
        let followed = self.state.borrow_mut().renames.end(halfway, last);
        if matches!(renamed, Renamed::Done { .. } | Renamed::Recovered) {
            self.list_renamed(&followed);
        }
        if let Some(window) = self.renaming() {
            window.ended(renamed, last);
        }
        if let Renamed::Done { notes, undone } = renamed
            && !notes.is_empty()
            && let Some(window) = self.window.upgrade()
        {
            let message = if *undone {
                tr!("The last rename is undone, but there is something to know")
            } else {
                tr!("The files are renamed, but there is something to know")
            };
            gtk::AlertDialog::builder()
                .modal(true)
                .message(message)
                .detail(shortened(notes))
                .build()
                .show(Some(&window));
        }
    }

    /// Take what came of trying again to put back or finish a rename that was interrupted.
    pub(super) fn retried(&self, halfway: Option<String>, last: Option<rename::Last>) {
        let ended = halfway.is_none();
        let followed = self.state.borrow_mut().renames.end(halfway, last);
        if ended {
            self.list_renamed(&followed);
        }
    }

    /// List the folder in view under **This device** again, with the same files selected.
    pub(super) fn list_renamed(&self, followed: &HashMap<PathBuf, PathBuf>) {
        let Some(folder) = self.live_folder() else {
            return;
        };
        let (selected, cursor) = self.selected();
        let now = |(path, number): live::Place| {
            let old = folder.join(&path);
            let new = followed.get(&old).unwrap_or(&old);
            let path = new.strip_prefix(&folder).map_or(path, Path::to_owned);
            (path, number)
        };
        let selected = selected.into_iter().map(now).collect();
        let keep = (selected, cursor.map(now));
        self.list_place_with(Some(folder.clone()), Some(keep));
    }

    pub(super) fn live_folder(&self) -> Option<PathBuf> {
        let state = self.state.borrow();
        Some(state.live.as_ref()?.folder().to_owned())
    }
}

/// How much earlier than the time of the clock a file can be said to be written.
const TICK: Duration = Duration::from_millis(20);

/// The new paths of the files in a list that was stored at some time, by those that the list has. It
/// has the new ones already if they were renamed before that.
pub(super) fn new_paths(
    renamed: RenamedFiles,
    stored: Option<SystemTime>,
) -> HashMap<PathBuf, PathBuf> {
    let known = renamed.when.zip(stored);
    let known = known.is_some_and(|(when, stored)| stored + TICK >= when);
    if known || renamed.copies {
        return HashMap::new();
    }
    let files = renamed.files.into_iter();
    files.map(|file| (file.from, file.to)).collect()
}

/// How many notes a message has room for.
const NOTES: usize = 10;

/// The first ones of many notes, each in a line.
pub(super) fn shortened(notes: &[String]) -> String {
    let mut text = notes[..notes.len().min(NOTES)].join("\n");
    if notes.len() > NOTES {
        let more = tr_count!(
            // Translators: This ends a list of files, or of notes about a rename.
            "and {more} more",
            "and {more} more",
            more = notes.len() - NOTES
        );
        let _ = write!(text, "\n{more}");
    }
    text
}
