//! The songs within a recording, each as an entry of its own beside that of the file.
//!
//! A song has what is stored for it, and for everything else the values of its file. Entries for
//! songs are made from those of the files and are not in the index themselves.

use std::{borrow::Cow, collections::HashMap, rc::Rc, sync::Arc, time::Duration};

use super::{Entry, FileId};
use crate::{
    player::Part,
    subtracks,
    tags::{Custom, Field, Fields, Kept},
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

/// What tells one song of a recording from the others.
#[derive(Clone, Debug, PartialEq)]
pub struct Within {
    /// Which of the songs it is, counted from 1.
    pub number: u32,
    /// From where to where it goes in the file.
    pub part: Part,
    /// What is stored for this song alone.
    own: Fields,
    /// What is stored for all songs together. The tags of the file come before it.
    shared: Arc<Fields>,
    /// What only the library has for the file.
    file: Kept,
}

impl Within {
    /// A song of a file that was not read yet, of which nothing but its place is known.
    #[must_use]
    pub fn unread(number: u32, part: Part) -> Self {
        Self {
            number,
            part,
            own: Fields::new(),
            shared: Arc::default(),
            file: Kept::default(),
        }
    }
}

impl Entry {
    /// The songs within this recording, in the order in which they are heard.
    #[must_use]
    pub fn songs(&self) -> Vec<Self> {
        let Some(info) = self.content.info().filter(|_| self.within.is_none()) else {
            return Vec::new();
        };
        let length = Duration::from_millis(info.duration_ms);
        let mut found = subtracks::find(&info.tags, info.sheet.as_deref(), length);
        let Some(songs) = found.next().map(|found| found.songs) else {
            return Vec::new();
        };
        let shared = Arc::new(songs.shared);
        let starts = songs.songs.iter().map(|song| song.start.time());
        let ends: Vec<_> = starts.skip(1).map(Some).chain([None]).collect();
        let songs = (1..).zip(songs.songs).zip(ends);
        let songs = songs.map(|((number, song), end)| Self {
            id: self.id.song(number),
            root: self.root,
            path: self.path.clone(),
            stamp: self.stamp,
            content: self.content.clone(),
            kept: Kept::default(),
            presence: self.presence,
            within: Some(Box::new(Within {
                number,
                part: Part {
                    start: song.start.time(),
                    end,
                },
                own: song.values,
                shared: Arc::clone(&shared),
                file: self.kept.clone(),
            })),
        });
        songs.collect()
    }

    /// Which of the songs within its file this is, if it is not the file.
    #[must_use]
    pub fn number(&self) -> Option<u32> {
        self.within.as_ref().map(|within| within.number)
    }

    /// The file itself, or the one that this song is in.
    #[must_use]
    pub fn file(self: &Rc<Self>) -> Rc<Self> {
        let Some(within) = &self.within else {
            return Rc::clone(self);
        };
        Rc::new(Self {
            id: self.id.file(),
            kept: within.file.clone(),
            within: None,
            ..Self::clone(self)
        })
    }

    /// What this one is in a new state of its file: the file itself, or the same song. If the file
    /// has no such song now, it still is the same part of it.
    #[must_use]
    pub fn in_file(self: &Rc<Self>, file: &Rc<Self>) -> Rc<Self> {
        let Some(within) = &self.within else {
            return Rc::clone(file);
        };
        let before = self.file().songs();
        let here = before.iter().position(|song| song.id == self.id);
        let before: Vec<_> = before
            .iter()
            .filter_map(|song| song.within.as_deref())
            .collect();
        let (before, here) = match here {
            Some(here) => (before, here),
            // It was not read, or the file had no such song before either.
            None => (vec![&**within], 0),
        };
        let mut songs = file.songs();
        let now = songs.iter().filter_map(|song| song.within.as_deref());
        let same = same_songs(
            &before.into_iter().map(Within::identity).collect::<Vec<_>>(),
            &now.map(Within::identity).collect::<Vec<_>>(),
        );
        let song = same[here].map(|song| songs.swap_remove(song));
        Rc::new(song.unwrap_or_else(|| Self {
            id: file.id.song(within.number),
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
            Some(values) => borrowed(values).collect(),
            None => in_file,
        }
    }

    /// How long it takes to play, as far as that is known.
    #[must_use]
    pub fn length(&self) -> Option<Duration> {
        let info = self.content.info()?;
        let whole = Duration::from_millis(info.duration_ms);
        let part = self.within.as_deref().map(|within| within.part);
        Some(part.map_or(whole, |part| part.length(Some(whole)).unwrap_or(whole)))
    }

    /// Whether the value of a field comes from the file that this song is in, as the song has none.
    #[must_use]
    pub fn inherits(&self, field: Field) -> bool {
        self.within.is_some() && !self.has(field)
    }

    /// Whether something is stored for a field of this song, by itself or in the library.
    fn has(&self, field: Field) -> bool {
        let own = |within: &Within| within.own.contains_key(&field);
        self.within.as_deref().is_some_and(own) || self.kept.get(field).is_some()
    }

    /// The values that this song has from its file.
    pub(super) fn inherited<'a>(
        &'a self,
        within: &'a Within,
        field: Field,
        custom: &'a Custom,
    ) -> Vec<Cow<'a, str>> {
        if self.has(field) || !shares(field) || goes_with(field).is_some_and(|name| self.has(name))
        {
            return Vec::new();
        }
        let values = self.values_of_file(field, custom);
        if !values.is_empty() {
            return values;
        }
        let shared = within.shared.get(&field).or_else(|| {
            // The performer of a sheet is that of each song without one of its own.
            let artist = (field == Field::Artist).then_some(Field::AlbumArtist)?;
            within.shared.get(&artist)
        });
        shared.map_or_else(Vec::new, |values| borrowed(values).collect())
    }
}

/// What tells a song from the others in its recording once these have changed.
#[derive(Clone, Copy, Debug)]
pub(super) struct Identity<'a> {
    pub(super) part: Part,
    /// The title that it has where it is listed.
    pub(super) title: &'a str,
}

impl Identity<'_> {
    /// Whether two are about the same part of the recording. Formats count in steps of up to a
    /// second.
    fn has_part_of(&self, other: &Self) -> bool {
        let near = |a: Duration, b: Duration| a.abs_diff(b) < Duration::from_secs(1);
        near(self.part.start, other.part.start)
            && match (self.part.end, other.part.end) {
                (Some(a), Some(b)) => near(a, b),
                (a, b) => a.is_none() && b.is_none(),
            }
    }

    fn is_called(&self, other: &Self) -> bool {
        !self.title.is_empty() && self.title == other.title
    }
}

/// Which of the songs of now each song of before is, if any. No two are the same one.
///
/// The number says nothing, as another program can have put a song before it. A song is the same if
/// it has both the title and the place, or else one of them: the title, if no other song is called
/// that, or the place from start to end.
pub(super) fn same_songs(before: &[Identity<'_>], now: &[Identity<'_>]) -> Vec<Option<usize>> {
    let mut same = vec![None; before.len()];
    let mut taken = vec![false; now.len()];
    let mut find = |test: &dyn Fn(usize, usize) -> bool| {
        for old in 0..before.len() {
            if same[old].is_none()
                && let Some(new) = (0..now.len()).find(|&new| !taken[new] && test(old, new))
            {
                (same[old], taken[new]) = (Some(new), true);
            }
        }
    };
    let called = |old: usize, new: usize| before[old].is_called(&now[new]);
    let there = |old: usize, new: usize| before[old].has_part_of(&now[new]);
    find(&|old, new| called(old, new) && there(old, new));
    let only = |song: &Identity<'_>, songs: &[Identity<'_>]| {
        songs.iter().filter(|other| other.is_called(song)).count() == 1
    };
    find(&|old, new| called(old, new) && only(&now[new], now) && only(&before[old], before));
    find(&there);
    same
}

impl Within {
    fn identity(&self) -> Identity<'_> {
        let title = self.own.get(&Field::Title).and_then(|title| title.first());
        Identity {
            part: self.part,
            title: title.map_or("", String::as_str),
        }
    }

    /// What is stored for a field of this song alone.
    pub(super) fn own(&self, field: Field) -> Vec<Cow<'_, str>> {
        let values = self.own.get(&field);
        values.map_or_else(Vec::new, |values| borrowed(values).collect())
    }
}

fn borrowed(values: &[String]) -> impl Iterator<Item = Cow<'_, str>> {
    values.iter().map(|value| value.as_str().into())
}

/// Whether all songs of a recording can have the same value for a field, so that they have that of
/// the file. Others name or measure one recording, or tell what someone thinks of it.
fn shares(field: Field) -> bool {
    !matches!(
        field,
        Field::Title
            | Field::TitleSort
            | Field::Subtitle
            | Field::Version
            | Field::TrackNumber
            | Field::TrackTotal
            | Field::MovementName
            | Field::MovementNumber
            | Field::MovementTotal
            | Field::Lyrics
            | Field::Isrc
            | Field::MbRecordingId
            | Field::MbReleaseTrackId
            | Field::AcoustId
            | Field::AcoustFingerprint
            | Field::ItunesContentId
            | Field::UniqueFileIds
            | Field::ReplayGainTrackGain
            | Field::ReplayGainTrackPeak
            | Field::ReplayGainTrackRange
            | Field::PlayCount
            | Field::Favorite
            | Field::Rating
    )
}

/// The field that says whose values these are. A song with another name there has other ones.
fn goes_with(field: Field) -> Option<Field> {
    Some(match field {
        Field::ArtistSort
        | Field::ArtistSplit
        | Field::ArtistSortSplit
        | Field::ArtistNames
        | Field::MbArtistId
        | Field::ItunesArtistId => Field::Artist,
        Field::AlbumArtistSort
        | Field::AlbumArtistSplit
        | Field::AlbumArtistSortSplit
        | Field::AlbumArtistNames
        | Field::MbReleaseArtistId => Field::AlbumArtist,
        Field::AlbumSort
        | Field::AlbumSubtitle
        | Field::AlbumVersion
        | Field::MbReleaseId
        | Field::MbReleaseGroupId
        | Field::ItunesAlbumId => Field::Album,
        Field::ComposerSort | Field::MbComposerId | Field::ItunesComposerId => Field::Composer,
        Field::ItunesGenreId => Field::Genre,
        _ => return None,
    })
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
pub struct Songs(HashMap<FileId, Vec<Rc<Entry>>>);

impl Songs {
    /// Find the songs of a file that is new or has changed, and return those that it had.
    pub fn learn(&mut self, file: &Entry) -> Vec<Rc<Entry>> {
        let songs: Vec<_> = file.songs().into_iter().map(Rc::new).collect();
        let old = if songs.is_empty() {
            self.0.remove(&file.id)
        } else {
            self.0.insert(file.id, songs)
        };
        old.unwrap_or_default()
    }

    /// The songs in a file, in the order in which they are heard.
    #[must_use]
    pub fn of(&self, file: FileId) -> &[Rc<Entry>] {
        self.0.get(&file).map_or(&[], Vec::as_slice)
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
