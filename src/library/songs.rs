//! The songs within a recording, each as an entry of its own beside that of the file.
//!
//! A song has what is stored for it, and for everything else the values of its file. Entries for
//! songs are made from those of the files and are not in the index themselves.

use std::{borrow::Cow, collections::HashMap, rc::Rc, sync::Arc, time::Duration};

use super::{Entry, FileId, Info};
use crate::{
    player::Part,
    subtracks::{self, Listed, Mismatch, same_songs},
    tags::{Custom, Field, Kept},
};

/// Where the number of a song begins in a [`FileId`]. No index has as many files as fit below it.
const NUMBER: u32 = 40;

impl FileId {
    /// The identity of one of the songs in this file, counted from 1.
    #[must_use]
    pub fn song(self, number: u32) -> Self {
        Self(self.file().0 + (i64::from(number) << NUMBER))
    }

    /// The file that this is, or that this song is in.
    #[must_use]
    pub fn file(self) -> Self {
        let half = 1 << (NUMBER - 1);
        // Files outside the library can have negative numbers.
        Self(self.0 - ((self.0 + half) >> NUMBER << NUMBER))
    }
}

/// Which song of a recording an entry is.
#[derive(Clone, Debug, PartialEq)]
pub struct Within {
    /// The song.
    pub song: Listed,
    /// What only the library has for the file.
    file: Arc<Kept>,
}

impl Within {
    /// What a playlist stores for this song beside the path of its file.
    #[must_use]
    pub fn position(&self) -> (u32, Part) {
        (self.song.number, self.song.part)
    }

    /// What only the library has for the file.
    pub(crate) fn kept_for_file(&self) -> &Kept {
        &self.file
    }

    /// A song of a file that was not read yet, of which nothing but its place is known.
    #[must_use]
    pub fn unread(number: u32, part: Part) -> Self {
        Self {
            song: Listed::unread(number, part),
            file: Arc::default(),
        }
    }
}

impl Entry {
    /// The songs within this recording, in the order in which they are heard.
    #[must_use]
    pub fn songs(&self, custom: &Custom) -> Vec<Self> {
        let Some(info) = self.content.info().filter(|_| self.within.is_none()) else {
            return Vec::new();
        };
        let length = Duration::from_millis(info.duration_ms);
        let songs = subtracks::list(info.in_file(custom), info.sheet.as_deref(), length);
        let (kept, _) = subtracks::of_songs(self.kept.songs(), &songs);
        let file = Arc::new(self.kept.clone());
        let songs = songs.into_iter().zip(kept).map(|(song, kept)| Self {
            id: self.id.song(song.number),
            root: self.root,
            path: self.path.clone(),
            stamp: self.stamp,
            content: self.content.clone(),
            kept,
            presence: self.presence,
            within: Some(Box::new(Within {
                song,
                file: Arc::clone(&file),
            })),
        });
        songs.collect()
    }

    fn mismatch(&self, custom: &Custom) -> Option<Mismatch> {
        let info = self.content.info().filter(|_| self.within.is_none())?;
        let length = Duration::from_millis(info.duration_ms);
        subtracks::check(info.in_file(custom), info.sheet.as_deref(), length)
    }

    /// Which of the songs within its file this is, if it is not the file.
    #[must_use]
    pub fn number(&self) -> Option<u32> {
        self.within.as_ref().map(|within| within.song.number)
    }

    /// The file itself, or the one that this song is in.
    #[must_use]
    pub fn file(self: &Rc<Self>) -> Rc<Self> {
        let Some(within) = &self.within else {
            return Rc::clone(self);
        };
        Rc::new(Self {
            id: self.id.file(),
            kept: Kept::clone(&within.file),
            within: None,
            ..Self::clone(self)
        })
    }

    /// What this one is in a new state of its file: the file itself, or the same song. If the file
    /// has no such song now, it still is the same part of it.
    #[must_use]
    pub fn in_file(self: &Rc<Self>, file: &Rc<Self>, custom: &Custom) -> Rc<Self> {
        let Some(within) = &self.within else {
            return Rc::clone(file);
        };
        // An unread playlist entry has only the file's id and the stored interval.
        let previous = if self.id == self.id.file() {
            Vec::new()
        } else {
            self.file().songs(custom)
        };
        let mut before: Vec<_> = previous.iter().filter_map(Self::listed).collect();
        // After a refresh the number can already belong to another song. Keep that song in
        // the comparison too, so it can still claim its own title and interval.
        let here = before
            .iter()
            .position(|song| **song == within.song)
            .unwrap_or_else(|| {
                before.push(&within.song);
                before.len() - 1
            });
        let mut songs = file.songs(custom);
        let same = same_songs(
            &before.into_iter().map(Listed::identity).collect::<Vec<_>>(),
            &songs
                .iter()
                .filter_map(Self::listed)
                .map(Listed::identity)
                .collect::<Vec<_>>(),
        );
        let song = same[here].map(|song| songs.swap_remove(song));
        Rc::new(song.unwrap_or_else(|| Self {
            id: file.id.song(within.song.number),
            within: self.within.clone(),
            kept: self.kept.clone(),
            ..Self::clone(file)
        }))
    }

    /// The values that the file has for a field, or the file that this song is in.
    #[must_use]
    pub fn values_of_file<'a>(&'a self, field: Field, custom: &'a Custom) -> Vec<Cow<'a, str>> {
        let kept = self
            .within
            .as_ref()
            .map_or(&self.kept, |within| &within.file);
        let info = self.content.info();
        let in_file = info.map_or_else(Vec::new, |info| info.in_file(custom).values(field));
        match kept.values(field, &in_file) {
            Some(values) => values.iter().map(|value| value.as_str().into()).collect(),
            None => in_file,
        }
    }

    /// How long it takes to play, as far as that is known.
    #[must_use]
    pub fn length(&self) -> Option<Duration> {
        let info = self.content.info()?;
        let whole = Duration::from_millis(info.duration_ms);
        let part = self.listed().map(|song| song.part);
        Some(part.map_or(whole, |part| part.length(Some(whole)).unwrap_or(whole)))
    }

    /// Whether the value of a field comes from the file that this song is in, as the song has none.
    #[must_use]
    pub fn inherits(&self, field: Field) -> bool {
        self.listed()
            .is_some_and(|song| !song.has(field, &self.kept))
    }

    /// Whether there is a place for a field, be it in the library or in what lists the songs of a
    /// file. A file itself says so once it is saved.
    #[must_use]
    pub fn has_place(&self, field: Field, custom: &Custom) -> bool {
        let listed = |info: &Info| {
            let length = Duration::from_millis(info.duration_ms);
            let mut found = subtracks::find(info.in_file(custom), info.sheet.as_deref(), length);
            found
                .next()
                .is_some_and(|found| found.source.has_place(field))
        };
        self.within.is_none() || self.is_indexed() || self.content.info().is_some_and(listed)
    }

    /// The song that this is, if it is not the file.
    pub(super) fn listed(&self) -> Option<&Listed> {
        self.within.as_deref().map(|within| &within.song)
    }
}

/// The rows of a file with these songs, as [`Songs::rows`] has them.
pub(super) fn rows(
    file: &Rc<Entry>,
    songs: &[Rc<Entry>],
    below: bool,
    mut test: impl FnMut(&Rc<Entry>) -> bool,
) -> Vec<Rc<Entry>> {
    if !below {
        let rows: Vec<_> = songs.iter().filter(|song| test(song)).cloned().collect();
        if !rows.is_empty() {
            return rows;
        }
    }
    if !test(file) {
        return Vec::new();
    }
    let songs = songs.iter().filter(|_| below);
    [file].into_iter().chain(songs).cloned().collect()
}

/// The songs of the recordings among some files.
#[derive(Debug, Default)]
pub struct Songs {
    /// Which lists of songs count.
    custom: Custom,
    by_file: HashMap<FileId, Vec<Rc<Entry>>>,
    mismatches: HashMap<FileId, Mismatch>,
}

impl Songs {
    /// Those of no file so far, by the lists that these definitions let count.
    #[must_use]
    pub fn new(custom: Custom) -> Self {
        Self {
            custom,
            ..Self::default()
        }
    }

    /// The definitions that say which lists count.
    #[must_use]
    pub fn custom(&self) -> &Custom {
        &self.custom
    }

    /// Find the songs of a file that is new or has changed, and return those that it had.
    pub fn learn(&mut self, file: &Entry) -> Vec<Rc<Entry>> {
        match file.mismatch(&self.custom) {
            Some(mismatch) => self.mismatches.insert(file.id, mismatch),
            None => self.mismatches.remove(&file.id),
        };
        let songs = file.songs(&self.custom).into_iter();
        let songs: Vec<_> = songs.map(Rc::new).collect();
        let old = if songs.is_empty() {
            self.by_file.remove(&file.id)
        } else {
            self.by_file.insert(file.id, songs)
        };
        old.unwrap_or_default()
    }

    /// What does not fit in the lists of songs that a file has.
    #[must_use]
    pub fn mismatch(&self, file: FileId) -> Option<&Mismatch> {
        self.mismatches.get(&file)
    }

    /// The songs in a file, in the order in which they are heard.
    #[must_use]
    pub fn of(&self, file: FileId) -> &[Rc<Entry>] {
        self.by_file.get(&file).map_or(&[], Vec::as_slice)
    }

    /// The rows that a file has in a list for which a `test` holds: with all of its songs `below` it,
    /// or each song by itself. Then the file is only listed if none of its songs is.
    pub fn rows(
        &self,
        file: &Rc<Entry>,
        below: bool,
        test: impl FnMut(&Rc<Entry>) -> bool,
    ) -> Vec<Rc<Entry>> {
        rows(file, self.of(file.id), below, test)
    }

    /// These files, each followed by the songs in it.
    pub fn among<'a>(
        &'a self,
        files: &'a [Rc<Entry>],
    ) -> impl Iterator<Item = &'a Rc<Entry>> + Clone {
        let songs = |file: &'a Rc<Entry>| [file].into_iter().chain(self.of(file.id));
        files.iter().flat_map(songs)
    }
}
