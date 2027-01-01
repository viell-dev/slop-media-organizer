//! What each song in a recording is and has, as opposed to the recording as a whole.

use std::{borrow::Cow, collections::BTreeSet, sync::Arc, time::Duration};

use super::{Beside, Found, Song, Source, find, put};
use crate::{
    player::Part,
    tags::{Field, Fields, InFile, Kept},
};

/// One of the songs in a recording, as that or the sheet beside it lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    /// Which of the songs it is, counted from 1.
    pub number: u32,
    /// From where to where it goes in the file.
    pub part: Part,
    /// What is stored for this song alone.
    pub(super) own: Fields,
    /// What is stored for all songs together. The tags of the file come before it.
    shared: Arc<Fields>,
}

/// What only the library has for one of the songs in a recording.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KeptSong {
    /// From where to where it goes in the file. Another program can put songs before it, so that its
    /// number becomes another one.
    pub part: Part,
    /// The title that it has where it is listed.
    pub title: String,
    /// Its values. There are none for songs within it.
    pub kept: Kept,
}

/// List the songs of a recording with these tags, this sheet beside it and this length.
#[must_use]
pub fn list(file: InFile<'_>, beside: Option<&Beside>, length: Duration) -> Vec<Listed> {
    let found = find(file, beside, length).next();
    found.map_or_else(Vec::new, Found::list)
}

impl Found {
    /// List the songs, each of which goes on until the next one starts.
    pub(super) fn list(self) -> Vec<Listed> {
        let shared = Arc::new(self.songs.shared);
        let mut songs = self.songs.songs;
        // CUE sheets count the songs, while chapters are only in order.
        let is_numbered = |song: &Song| song.values.contains_key(&Field::TrackNumber);
        if matches!(self.source, Source::Chapters(_)) && !songs.iter().any(is_numbered) {
            for (number, song) in (1..).zip(&mut songs) {
                put(&mut song.values, Field::TrackNumber, &format!("{number}"));
            }
        }
        let starts = songs.iter().map(|song| song.start.time());
        let ends: Vec<_> = starts.skip(1).map(Some).chain([None]).collect();
        let songs = (1..).zip(songs).zip(ends);
        let songs = songs.map(|((number, song), end)| Listed {
            number,
            part: Part {
                start: song.start.time(),
                end,
            },
            own: song.values,
            shared: Arc::clone(&shared),
        });
        songs.collect()
    }
}

impl Listed {
    /// A song of a file that was not read yet, of which nothing but its place is known.
    #[must_use]
    pub fn unread(number: u32, part: Part) -> Self {
        Self {
            number,
            part,
            own: Fields::new(),
            shared: Arc::default(),
        }
    }

    /// What is stored for a field of this song alone.
    #[must_use]
    pub fn own(&self, field: Field) -> &[String] {
        self.own.get(&field).map_or(&[], Vec::as_slice)
    }

    /// Whether something is stored for a field of this song, by itself or in the library.
    #[must_use]
    pub fn has(&self, field: Field, kept: &Kept) -> bool {
        !self.own(field).is_empty() || kept.get(field).is_some()
    }

    /// Whether this song has the value of its recording for a field as long as it has none itself,
    /// given what is `kept` for the song.
    #[must_use]
    pub fn follows(&self, field: Field, kept: &Kept) -> bool {
        shares(field) && !goes_with(field).is_some_and(|name| self.has(name, kept))
    }

    /// The values that this song has from its recording while it has none for this field, given what
    /// is `kept` for the song and what the file has.
    #[must_use]
    pub fn inherited<'a>(
        &'a self,
        field: Field,
        kept: &Kept,
        of_file: impl FnOnce() -> Vec<Cow<'a, str>>,
    ) -> Vec<Cow<'a, str>> {
        if !self.follows(field, kept) {
            return Vec::new();
        }
        let values = of_file();
        if !values.is_empty() {
            return values;
        }
        let shared = self.shared.get(&field).or_else(|| {
            // The performer of a sheet is that of each song without one of its own.
            let artist = (field == Field::Artist).then_some(Field::AlbumArtist)?;
            self.shared.get(&artist)
        });
        let shared = shared.into_iter().flatten();
        shared.map(|value| value.as_str().into()).collect()
    }

    /// All that this song has: its own values, what is `kept` for it, and what it has from its `file`.
    pub(crate) fn values(&self, kept: &Kept, file: &Fields) -> Fields {
        let kept_fields = kept.iter().map(|(field, _)| field);
        let own = self.own.keys().copied().chain(kept_fields);
        let shared = self.shared.keys().copied().chain([Field::Artist]);
        let fields: BTreeSet<_> = own.chain(shared).chain(file.keys().copied()).collect();
        let values = fields.into_iter().map(|field| {
            let own = self.own(field).iter().map(|own| own.as_str().into());
            let own: Vec<Cow<'_, str>> = own.collect();
            let values = if let Some(kept) = kept.values(field, &own) {
                kept.to_vec()
            } else if own.is_empty() {
                let of_file = file.get(&field).into_iter().flatten();
                let of_file = || of_file.map(|value| value.as_str().into()).collect();
                let inherited = self.inherited(field, kept, of_file).into_iter();
                inherited.map(Cow::into_owned).collect()
            } else {
                self.own(field).to_vec()
            };
            (field, values)
        });
        values.filter(|(_, values)| !values.is_empty()).collect()
    }

    /// What the list has for this song, by itself or for all of them together. The latter only counts
    /// where the `file` has nothing. What names a disc says nothing about a song.
    pub(super) fn listed(&self, file: &Fields) -> Fields {
        let mut values = self.own.clone();
        let shared = self.shared.keys().copied().chain([Field::Artist]);
        for field in shared.filter(|field| ![Field::DiscId, Field::Barcode].contains(field)) {
            if values.contains_key(&field) || file.get(&field).is_some_and(|own| !own.is_empty()) {
                continue;
            }
            let shared = self.inherited(field, &Kept::default(), Vec::new);
            if !shared.is_empty() {
                values.insert(field, shared.into_iter().map(Cow::into_owned).collect());
            }
        }
        values
    }

    /// What tells it from the others.
    #[must_use]
    pub fn identity(&self) -> Identity<'_> {
        Identity {
            part: self.part,
            title: self.own(Field::Title).first().map_or("", String::as_str),
        }
    }
}

impl KeptSong {
    /// What tells which song it is about.
    #[must_use]
    pub fn identity(&self) -> Identity<'_> {
        Identity {
            part: self.part,
            title: &self.title,
        }
    }
}

/// What tells a song from the others in its recording once these have changed.
#[derive(Clone, Copy, Debug)]
pub struct Identity<'a> {
    /// From where to where it goes.
    pub part: Part,
    /// The title that it has where it is listed.
    pub title: &'a str,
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
#[must_use]
pub fn same_songs(before: &[Identity<'_>], now: &[Identity<'_>]) -> Vec<Option<usize>> {
    match_songs(before, now, false)
}

fn match_songs(
    before: &[Identity<'_>],
    now: &[Identity<'_>],
    kept_only: bool,
) -> Vec<Option<usize>> {
    let mut same = vec![None; before.len()];
    let mut taken = vec![false; now.len()];
    let mut find = |test: &dyn Fn(usize, usize) -> bool| {
        for (old, same) in same
            .iter_mut()
            .enumerate()
            .filter(|(_, same)| same.is_none())
        {
            *same = (0..now.len()).find(|&new| !taken[new] && test(old, new));
            if let Some(new) = *same {
                taken[new] = true;
            }
        }
    };
    let called = |old: usize, new: usize| before[old].is_called(&now[new]);
    let there = |old: usize, new: usize| before[old].has_part_of(&now[new]);
    find(&|old, new| called(old, new) && there(old, new));
    if kept_only {
        // The library leaves out songs without values. A title can look unique just because
        // the other song of that name has no rating. Prefer the place if it is clear.
        let alone = |song: &Identity<'_>, songs: &[Identity<'_>]| {
            songs.iter().filter(|other| other.has_part_of(song)).count() == 1
        };
        find(&|old, new| there(old, new) && alone(&before[old], now) && alone(&now[new], before));
    }
    let only = |song: &Identity<'_>, songs: &[Identity<'_>]| {
        songs.iter().filter(|other| other.is_called(song)).count() == 1
    };
    find(&|old, new| called(old, new) && only(&now[new], now) && only(&before[old], before));
    find(&there);
    same
}

/// What is `kept` for each of these songs, and what is for others, which are not there any more.
pub(crate) fn of_songs(kept: &[KeptSong], songs: &[Listed]) -> (Vec<Kept>, Vec<KeptSong>) {
    let mut each = vec![Kept::default(); songs.len()];
    let mut others = Vec::new();
    let before: Vec<_> = kept.iter().map(KeptSong::identity).collect();
    let now: Vec<_> = songs.iter().map(Listed::identity).collect();
    for (kept, song) in kept.iter().zip(match_songs(&before, &now, true)) {
        match song {
            Some(song) => each[song] = kept.kept.clone(),
            None => others.push(kept.clone()),
        }
    }
    (each, others)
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
            | Field::RecordingWebsite
            | Field::PurchaseInfo
            | Field::PaymentWebsite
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
        | Field::ReleaseSeries
        | Field::MbReleaseId
        | Field::MbReleaseGroupId
        | Field::ItunesAlbumId => Field::Album,
        Field::ComposerSort | Field::MbComposerId | Field::ItunesComposerId => Field::Composer,
        Field::ItunesGenreId => Field::Genre,
        Field::LabelWebsite => Field::Label,
        Field::RadioWebsite => Field::RadioStation,
        _ => return None,
    })
}

#[test]
fn songs_share_the_series_and_links_of_their_release() {
    let mut song = Listed::unread(1, Part::default());
    let kept = Kept::default();
    for field in [
        Field::RecordingWebsite,
        Field::PurchaseInfo,
        Field::PaymentWebsite,
    ] {
        assert!(!song.follows(field, &kept));
    }
    assert!(song.follows(Field::SourceWebsite, &kept));
    for (field, name) in [
        (Field::ReleaseSeries, Field::Album),
        (Field::LabelWebsite, Field::Label),
        (Field::RadioWebsite, Field::RadioStation),
    ] {
        assert!(song.follows(field, &kept));
        song.own.insert(name, vec!["Another".into()]);
        assert!(!song.follows(field, &kept));
    }
}
