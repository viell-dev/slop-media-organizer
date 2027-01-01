//! The heart and the stars of the player. A click on them is saved in the file at once, without the
//! tag editor.

use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
};

use gtk::{accessible::Property, gio, glib, prelude::*};
use media_organizer::{
    library::{Edited, FileId, Song, Stamp, save_in_file},
    tags::{self, FAVORITE, Field, Fields, SEPARATOR, Version},
    tr,
};

use super::{
    Library,
    player::{PlayerBar, State},
};
use crate::ui::icons::Icon;

#[derive(Default)]
pub(super) struct Marks {
    /// What is on its way into the files, the one that is being saved first.
    waiting: RefCell<Vec<(Song, Fields)>>,
    /// The versions that the files have had, as each save replaces them. The library only learns of
    /// the last one once it has read the file again.
    versions: RefCell<HashMap<PathBuf, Vec<Version>>>,
}

/// Whether two are the same file, or the same song within one.
fn is_same(one: &Song, other: &Song) -> bool {
    one.path() == other.path() && one.entry.number() == other.entry.number()
}

impl Marks {
    /// Add the value of a tag, or have it removed with none. Returns whether nothing else is being
    /// saved.
    fn add(&self, song: &Song, field: Field, value: String) -> bool {
        let mut songs = self.waiting.borrow_mut();
        let idle = songs.is_empty();
        let known = songs.iter().position(|(other, _)| is_same(other, song));
        let place = known.unwrap_or_else(|| {
            songs.push((song.clone(), Fields::new()));
            songs.len() - 1
        });
        let values = Some(value).filter(|value| !value.is_empty());
        songs[place].1.insert(field, values.into_iter().collect());
        idle
    }

    /// Whether something is on its way into a file.
    pub(super) fn is_saving(&self) -> bool {
        !self.waiting.borrow().is_empty()
    }

    fn first(&self) -> Option<(Song, Fields)> {
        self.waiting.borrow().first().cloned()
    }

    /// Forget `fields` of the first song after an attempt to save them. A value that the user has
    /// changed meanwhile stays, for the song as it is now.
    fn done(&self, fields: &Fields, song: Song) {
        let mut songs = self.waiting.borrow_mut();
        let (first, left) = &mut songs[0];
        *first = song;
        left.retain(|field, value| fields.get(field) != Some(value));
        if left.is_empty() {
            songs.remove(0);
        }
    }

    fn get(&self, song: &Song, field: Field) -> Option<String> {
        let songs = self.waiting.borrow();
        let (_, fields) = songs.iter().find(|(other, _)| is_same(other, song))?;
        fields.get(&field).map(|value| value.concat())
    }

    /// All versions that a file is known to have had since the app read this one. Its entry can be older
    /// than the last save.
    pub(super) fn since(&self, path: &Path, stamp: Stamp) -> Vec<Version> {
        let (read, versions) = (Version::from(stamp), self.versions.borrow());
        let known = versions.get(path).map_or(&[][..], Vec::as_slice);
        let place = known.iter().position(|known| known.is_same_file(&read));
        let since = place.map_or(&[][..], |place| &known[place..]);
        [&[read], since].concat()
    }

    /// The file of a song before a save. The versions from earlier ones count if none but these
    /// have replaced it.
    fn file(&self, song: &Song) -> Edited {
        let (path, versions) = (song.path(), self.versions.borrow());
        let now = song.entry.stamp.map(Version::from);
        let known = versions.get(&path).filter(|known| {
            let last = known.last().zip(now);
            last.is_some_and(|(last, now)| last.is_same_file(&now))
        });
        Edited {
            file: song.entry.id.file(),
            versions: known.cloned().unwrap_or_else(|| now.into_iter().collect()),
            path,
        }
    }

    fn saved(&self, file: &Edited) {
        let mut versions = self.versions.borrow_mut();
        versions.insert(file.path.clone(), file.versions.clone());
    }
}

impl PlayerBar {
    /// The current song, unless it could not be played.
    fn marked(&self) -> Option<Song> {
        let played = self.played.borrow();
        let played = played.as_ref()?;
        (!matches!(played.state, State::Failed(_))).then(|| played.song.clone())
    }

    /// Whether there is a song that can have a value for one of the tags that are shown here.
    pub(super) fn can_mark(&self, field: Field) -> bool {
        let song = self.marked();
        let custom = self.playlist.custom();
        song.is_some_and(|song| song.entry.has_place(field, &custom))
    }

    /// What the current song has for a tag, or is about to have.
    fn mark(&self, field: Field) -> String {
        let Some(song) = self.marked() else {
            return String::new();
        };
        let custom = self.playlist.custom();
        let stored = || song.entry.values(field, &custom).join(SEPARATOR);
        self.marks.get(&song, field).unwrap_or_else(stored)
    }

    pub(super) fn show_marks(&self) {
        let custom = self.playlist.custom();
        let current = self.played.borrow();
        let whole = current
            .as_ref()
            .is_some_and(|played| played.song.is_file() && !played.heard().is_file());
        let label = if whole {
            tr!("Favorite for the whole file")
        } else {
            Field::Favorite.display_name()
        };
        self.favorite.set_tooltip_text(Some(label));
        self.favorite.update_property(&[Property::Label(label)]);
        self.favorite.set_visible(!custom.hidden(Field::Favorite));
        let favorite = self.mark(Field::Favorite) == FAVORITE;
        self.favorite.set_active(favorite);
        Icon::Heart(favorite).show_in(&self.favorite);
        self.stars.set_visible(!custom.hidden(Field::Rating));
        self.stars.show(&self.mark(Field::Rating), whole);
    }
}

impl Library {
    /// Make the current song a favorite, or not any more.
    pub(super) fn change_favorite(self: &Rc<Self>) {
        let favorite = self.player.mark(Field::Favorite) == FAVORITE;
        let value = if favorite { "" } else { FAVORITE };
        self.mark(Field::Favorite, value.to_owned());
    }

    /// Give the current song this many half stars, or no rating with 0.
    pub(super) fn rate(self: &Rc<Self>, halves: u8) {
        let rating = match halves {
            0 => String::new(),
            halves => tags::of_half_stars(halves),
        };
        self.mark(Field::Rating, rating);
    }

    fn mark(self: &Rc<Self>, field: Field, value: String) {
        let song = self.player.marked().filter(|_| self.player.can_mark(field));
        if let Some(song) = song.filter(|_| self.editor().is_none())
            && self.player.mark(field) != value
            && self.player.marks.add(&song, field, value)
        {
            glib::spawn_future_local(Rc::clone(self).save_marks());
        }
        self.player.show_marks();
    }

    /// Save them in one file after the other, until there are no more.
    async fn save_marks(self: Rc<Self>) {
        // The last one is saved too if the user closes the window.
        let app = self
            .window
            .upgrade()
            .and_then(|window| window.application());
        let _running = app.map(|app| app.hold());
        let mut files = Vec::new();
        while let Some((song, fields)) = self.player.marks.first() {
            match self.save_mark(&song, &fields).await {
                Ok((file, saved)) => {
                    files.push(file);
                    self.player.follow(&saved);
                    let custom = self.custom_tags.current();
                    let entry = song.entry.in_file(&saved.entry, &custom);
                    self.player.marks.done(&fields, Song { entry, ..song });
                }
                Err(reason) => {
                    self.not_marked(&song, &fields, &reason);
                    self.player.marks.done(&fields, song);
                }
            }
            self.player.show_marks();
        }
        self.reread_marked(files);
    }

    /// Save the values of a song. Returns its file, and how that is now.
    async fn save_mark(&self, song: &Song, fields: &Fields) -> Result<(Edited, Song), String> {
        let (file, fields) = (self.player.marks.file(song), fields.clone());
        let entry = song.entry.as_ref().clone();
        let custom = self.custom_tags.current();
        let database = self.custom_tags.database().to_owned();
        let beside = self.settings.borrow().subtracks_beside;
        let saving = gio::spawn_blocking(move || {
            save_in_file(database, &entry, file, &fields, (&custom, beside))
        });
        let (entry, file) = saving.await.expect("saving a file does not panic")?;
        self.player.marks.saved(&file);
        let song = Song {
            folder: Rc::clone(&song.folder),
            entry: Rc::new(entry),
        };
        Ok((file, song))
    }

    fn not_marked(&self, song: &Song, fields: &Fields, reason: &str) {
        let failure = if fields.contains_key(&Field::Rating) {
            tr!("Could not save the rating")
        } else {
            tr!("Could not save the favorite")
        };
        let path = song.path();
        let name = path.file_name().unwrap_or_default().display();
        gtk::AlertDialog::builder()
            .modal(true)
            .message(failure)
            .detail(format!("{name}: {reason}"))
            .build()
            .show(self.window.upgrade().as_ref());
    }

    /// Have the lists read these files again.
    fn reread_marked(self: &Rc<Self>, mut files: Vec<Edited>) {
        if files.is_empty() {
            return;
        }
        let serial = {
            let state = self.state.borrow();
            let live = state.live.as_ref();
            for edited in &mut files {
                // The song can be from another list, which had other files by these numbers.
                let listed = live.and_then(|live| live.file(&edited.path));
                edited.file = listed.unwrap_or(FileId(0));
            }
            live.map_or(0, |live| live.serial)
        };
        // This finds those that a library has by their paths.
        self.reread_live(serial, files);
    }
}
