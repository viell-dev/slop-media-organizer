//! What a save writes to give a recording another list of songs, or none.

use std::{ffi::OsStr, time::Duration};

use super::{
    Beside, ChapterKind, Found, KeptSong, Key, Listed, Placed, Position, Sheet, SongEdits, Songs,
    Source, chapters, find,
    found::{all_keys, new_key},
    list, of_songs,
    plan::carries,
    same_songs, sheet,
};
use crate::{
    delete::Away,
    tags::{Field, Fields, Kept, Location, Metadata},
    tr_mark, translation,
};

const FOR_OTHERS: &str = tr_mark!(
    "The CUE sheet beside this file is not for this file alone. Give it another \
     name to have one here"
);
const NOT_USABLE: &str = tr_mark!(
    "The tags have a CUE sheet that does not divide this file, such as one for \
     several files. It stays as it is"
);
const NOWHERE: &str = tr_mark!("Choose where to save the subtracks");

/// Where the songs of a recording are listed.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Places {
    /// In its tags, as a CUE sheet or as chapters.
    pub tags: bool,
    /// In a CUE sheet beside it.
    pub beside: bool,
    /// In the field of Helium Music Manager, which stays as it is.
    pub helium: bool,
}

/// The songs of a recording, with every list that a save can replace or take away. It tells whether
/// another program has changed one of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    /// The songs in the list that counts.
    pub songs: Vec<Listed>,
    /// Where it has a list.
    pub places: Places,
    /// The text of the sheet beside it, if there is one that can be used.
    beside: Option<Box<str>>,
    tags: Vec<(Source, String)>,
    chapters: Vec<(ChapterKind, Songs)>,
}

impl Known {
    /// What a recording with these tags and this sheet beside it has.
    #[must_use]
    pub fn new(data: &Metadata, beside: Option<&Beside>) -> Self {
        let tags = all_keys(&data.tags).map(|(source, text)| (source, text.to_owned()));
        Self {
            songs: list(&data.tags, beside, data.properties.duration()),
            places: Places::of(data, beside),
            beside: beside.and_then(|beside| beside.text.clone()),
            tags: tags.collect(),
            chapters: chapters::lists(&data.tags).collect(),
        }
    }
}

/// A list of songs to save.
#[derive(Clone, Debug)]
pub struct NewList {
    /// The songs. Less than two are none, and take every list away.
    pub songs: Vec<Placed>,
    /// The values that they get, by their number in this list.
    pub edits: SongEdits,
    /// Where to have it. Other lists go.
    pub places: Places,
    /// What becomes of a sheet beside the recording that is not to be there any more.
    pub away: Away,
}

impl NewList {
    /// The list in the tags of a recording as a new one, for the tags of another file with the same
    /// sound, and what it says about all songs together. `None` if they have none.
    pub(crate) fn of_tags(data: &Metadata) -> Option<(Self, Fields)> {
        let found = find(&data.tags, None, data.properties.duration()).next()?;
        let shared = found.songs.shared.clone();
        let songs = (1..).zip(&found.songs.songs);
        let songs = songs.map(|(number, song)| Placed {
            was: Some(number),
            start: song.start,
        });
        let songs = songs.collect();
        let edits = (1..).zip(found.list());
        let list = Self {
            songs,
            edits: edits
                .map(|(number, song)| (number, song.listed(&data.fields)))
                .collect(),
            places: Places {
                tags: true,
                ..Places::default()
            },
            away: Away::Trash,
        };
        Some((list, shared))
    }
}

/// What happens to the sheet beside a recording.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum SheetChange {
    /// It gets this text in place of the one it has.
    Rewrite(String),
    /// There is none yet, and it is to have this text.
    Create(String),
    /// It goes.
    PutAway,
}

impl SheetChange {
    /// The text that it has then, if it is still there.
    pub(crate) fn text(&self) -> Option<&str> {
        match self {
            Self::Rewrite(text) | Self::Create(text) => Some(text),
            Self::PutAway => None,
        }
    }
}

/// What a save of a [`NewList`] writes.
#[derive(Debug)]
pub(crate) struct Arranged {
    /// The texts in the tags that change, and those that go.
    pub tags: Vec<(Key, Option<String>)>,
    pub chapters: Option<chapters::Change>,
    pub sheet: Option<SheetChange>,
}

/// What a list in the tags of a file is.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InTags {
    /// A CUE sheet under this key.
    Sheet(Key),
    /// Chapters.
    Chapters(ChapterKind),
}

impl Places {
    /// Where a recording has a list now.
    #[must_use]
    pub fn of(data: &Metadata, beside: Option<&Beside>) -> Self {
        let lists = |wanted: fn(&Source) -> bool| {
            all_keys(&data.tags).any(|(source, text)| wanted(&source) && source.reads(text))
        };
        Self {
            tags: lists(|source| matches!(source, Source::Sheet(_)))
                || chapters::lists(&data.tags).next().is_some(),
            beside: beside.is_some_and(|beside| beside.text.is_some()),
            helium: lists(|source| matches!(source, Source::Helium(_))),
        }
    }

    /// Whether a save can change what it has in its tags, beside it and from Helium, or why not.
    pub fn possible(data: &Metadata, beside: Option<&Beside>) -> [Result<(), &'static str>; 3] {
        let is_used = beside.is_some_and(|beside| beside.text.is_none());
        let beside = if is_used { Err(FOR_OTHERS) } else { Ok(()) };
        let mut lists = all_keys(&data.tags).filter_map(|(source, _)| match source {
            Source::Helium(key) => Some(key.location),
            _ => None,
        });
        let helium = lists.all(|location| is_writable(data, location));
        let helium = helium.then_some(()).ok_or(chapters::DISABLED);
        [InTags::of(data).map(drop), beside, helium].map(|place| place.map_err(translation::find))
    }
}

impl Source {
    /// Whether a text there lists songs.
    fn reads(&self, text: &str) -> bool {
        match self {
            Self::Beside | Self::Sheet(_) => Sheet::new(text).is_ok(),
            Self::Helium(_) => super::read_helium(text).is_some(),
            // They are not a text.
            Self::Chapters(_) => false,
        }
    }
}

/// Whether the settings let a save write a tag into a file, and the app can.
pub(crate) fn is_writable(data: &Metadata, location: Location) -> bool {
    let usage = data.custom.rules().of(data.format, location);
    usage.writes() && data.format.writes(location)
}

impl InTags {
    /// What a list in the tags of a file is to be: what it has already, or what other programs look
    /// for in this format.
    ///
    /// # Errors
    ///
    /// Returns the reason if it cannot have one, or the app cannot change the one that it has.
    pub fn of(data: &Metadata) -> Result<Self, &'static str> {
        let sheets = || {
            all_keys(&data.tags).filter_map(|(source, text)| match source {
                Source::Sheet(key) => Some((key, Sheet::new(text).is_ok(), text)),
                _ => None,
            })
        };
        let sheet = sheets().find_map(|(key, reads, _)| reads.then_some(key));
        if sheet.is_none() && sheets().any(|(_, _, text)| !text.trim().is_empty()) {
            return Err(NOT_USABLE);
        }
        let new = || new_key(data.format).filter(|_| chapters::lists(&data.tags).next().is_none());
        if let Some(key) = sheet.or_else(new) {
            let writes = is_writable(data, key.location);
            return writes.then_some(Self::Sheet(key)).ok_or(chapters::DISABLED);
        }
        chapters::possible(data).map(Self::Chapters)
    }
}

/// Find out what to write into a file called `name` with these tags and this sheet beside it. The
/// user sees the values of `file` for the whole recording, and the library has what is `kept` for
/// its songs.
pub(crate) fn arrange(
    data: &Metadata,
    (name, file): (&OsStr, &Fields),
    beside: Option<&Beside>,
    new: &NewList,
    kept: &[KeptSong],
) -> Result<Arranged, &'static str> {
    // Songs can be listed in several places, of which the first one counts. The list that is first
    // after the save gets everything from the one that has counted so far, also what that says about
    // all songs. Those behind it only get what that has for each song. What only one of them has
    // stays there.
    let NewList { songs, edits, .. } = new;
    let length = data.properties.duration();
    let source = find(&data.tags, beside, length).next();
    let source = source.map(|found| found.source);
    let divides = songs.len() > 1;
    let places = if divides {
        new.places
    } else {
        Places::default()
    };
    if divides && !places.tags && !places.beside {
        return Err(NOWHERE);
    }

    let before = list(&data.tags, beside, length);
    let (kept, _) = of_songs(kept, &before);
    let own = carry_on(edits, songs, (&before, &kept), |song| song.own.clone());
    let all = carry_on(&own, songs, (&before, &kept), |song| song.listed(file));
    let known = source
        .as_ref()
        .filter(|source| !matches!(source, Source::Helium(_)))
        .and_then(|source| source.text(&data.tags, beside));
    let name = name.to_string_lossy();
    let text = divides.then(|| {
        if let Some(known) = known {
            let arranged = sheet::arrange(known, songs, before.len());
            return arranged.map(|arranged| sheet::edit(&arranged, edits));
        }
        let value = |field| file.get(&field)?.first().cloned();
        let text = sheet::create(&name, &sheet::heading(value), songs)?;
        Ok(sheet::edit(&text, &all))
    });
    let text = text.transpose()?;

    let mut tags = Vec::new();
    let within = places.tags.then(|| InTags::of(data));
    let is_behind = places.beside || matches!(within, Some(Ok(InTags::Sheet(_))));
    let values = [if is_behind { &own } else { &all }, &all];
    let chapters = change_chapters(data, (&before, songs), values, within.as_ref());
    let target = match within {
        // The list beside it comes first, so what cannot change can stay.
        Some(Err(reason)) if !places.beside => return Err(reason),
        Some(Ok(InTags::Sheet(key))) => Some(key),
        _ => None,
    };
    for (source, stored) in all_keys(&data.tags) {
        let goes = match &source {
            Source::Sheet(key) => target.as_ref() != Some(key),
            _ => !places.helium,
        };
        let Some(key) = source.key().filter(|_| goes && source.reads(stored)) else {
            continue;
        };
        // One that cannot change stays too, behind the list beside it.
        if is_writable(data, key.location) || !places.beside {
            tags.push((key.clone(), None));
        }
    }
    if let (Some(key), Some(text)) = (target, &text) {
        let source = Source::Sheet(key.clone());
        let stored = source.text(&data.tags, None);
        let agreeing = stored
            .filter(|stored| known != Some(*stored))
            .map(|stored| agreeing(stored, text, (&before, new), length, !places.beside));
        let agreeing = agreeing.transpose()?.flatten();
        let text = agreeing.as_ref().unwrap_or(text);
        // The mark says how a file is encoded, which is none here.
        let text = text.trim_start_matches('\u{feff}');
        if stored != Some(text) {
            tags.push((key, Some(text.to_owned())));
        }
    }
    let stored = beside.map(|beside| beside.text.as_deref());
    let sheet = match text.filter(|_| places.beside) {
        Some(_) if stored == Some(None) => return Err(FOR_OTHERS),
        Some(text) => match stored.flatten() {
            Some(stored) if known == Some(stored) => {
                (stored != text).then_some(SheetChange::Rewrite(text))
            }
            Some(_) => Some(SheetChange::Rewrite(sheet::name_file(&text, &name))),
            None => Some(SheetChange::Create(sheet::name_file(&text, &name))),
        },
        None => stored.flatten().map(|_| SheetChange::PutAway),
    };
    Ok(Arranged {
        tags,
        chapters: chapters?,
        sheet,
    })
}

/// What another sheet that is `stored` in the tags gets once the one that the user sees has this
/// `text`, and whether it is the first list from now on. There is nothing to keep of one without any
/// of the songs.
fn agreeing(
    stored: &str,
    text: &str,
    (before, NewList { songs, edits, .. }): (&[Listed], &NewList),
    length: Duration,
    is_first: bool,
) -> Result<Option<String>, &'static str> {
    let Ok(own) = Sheet::new(stored) else {
        return Ok(None);
    };
    let own = Found::new(Source::Beside, own.songs, length).list();
    let same = same_in(before, &own);
    let songs = songs.iter().map(|song| {
        let own = song
            .place_before()
            .and_then(|was| own.get((*same.get(was)?)?));
        Placed {
            was: own.map(|own| own.number),
            start: song.start,
        }
    });
    let songs: Vec<_> = songs.collect();
    if songs.iter().all(|song| song.was.is_none()) {
        return Ok(None);
    }
    let arranged = sheet::arrange(stored, &songs, own.len())?;
    let edited = sheet::edit(&arranged, edits);
    let songs = songs.len();
    Ok(Some(sheet::complete(&edited, text, songs, is_first)))
}

/// Which song in another list of the same recording each of these is, if any.
fn same_in(songs: &[Listed], other: &[Listed]) -> Vec<Option<usize>> {
    let near =
        |(a, b): (&Listed, &Listed)| a.part.start.abs_diff(b.part.start) < Duration::from_secs(1);
    // Where they go says more than what each list calls them.
    if songs.len() == other.len() && songs.iter().zip(other).all(near) {
        return (0..songs.len()).map(Some).collect();
    }
    let [songs, other] = [songs, other].map(|songs| songs.iter().map(Listed::identity));
    same_songs(&songs.collect::<Vec<_>>(), &other.collect::<Vec<_>>())
}

/// What becomes of the chapters in a file whose tags get a list as in `within`, if they get one, once
/// the songs that there were `before` are these. They get the first `values`, and `others` where they
/// have none themselves.
fn change_chapters(
    data: &Metadata,
    (before, songs): (&[Listed], &[Placed]),
    [values, others]: [&SongEdits; 2],
    within: Option<&Result<InTags, &'static str>>,
) -> Result<Option<chapters::Change>, &'static str> {
    let now = chapters::lists(&data.tags).next();
    let is_list = matches!(within, Some(Ok(InTags::Chapters(_))));
    let stays = is_list || now.is_some() && within.is_some();
    let mut starts: Vec<_> = songs.iter().map(|song| song.start).collect();
    let mut values = values.clone();
    if let Some((kind, now)) = now {
        keep_chapters((&mut starts, &mut values), (kind, now), (before, songs));
    }
    for (number, others) in others {
        let values = values.entry(*number).or_default();
        for (field, other) in others {
            values.entry(*field).or_insert_with(|| other.clone());
        }
    }
    // Chapters count by themselves.
    let is_place = |number: u32, values: &Fields| {
        let values = values.get(&Field::TrackNumber);
        values.is_none_or(|values| *values == [number.to_string()])
    };
    if values
        .iter()
        .all(|(&number, values)| is_place(number, values))
    {
        for values in values.values_mut() {
            values.remove(&Field::TrackNumber);
        }
    }
    let starts = starts.into_iter().filter(|_| stays);
    match chapters::Change::arrange(data, starts, &values) {
        // Another list comes before them.
        Err(_) if !is_list && songs.len() > 1 => Ok(None),
        result => result,
    }
}

/// Have the chapters `now` stay as they are where the list that counts, which can be a sheet, is as
/// `before`: that has starts in larger steps, and lacks a place for some values.
fn keep_chapters(
    (starts, values): (&mut [Position], &mut SongEdits),
    (kind, songs_now): (ChapterKind, Songs),
    (before, songs): (&[Listed], &[Placed]),
) {
    let known: Vec<_> = songs_now.songs.iter().map(|song| song.start).collect();
    let now = Found {
        source: Source::Chapters(kind),
        songs: songs_now,
        beyond: 0,
    };
    let now = now.list();
    let same = same_in(before, &now);
    for ((number, song), start) in (1..).zip(songs).zip(starts) {
        let was = song.place_before();
        let chapter = was.and_then(|was| same.get(was).copied().flatten());
        let Some((was, chapter)) = was.zip(chapter) else {
            continue;
        };
        let known = known[chapter];
        let stays = song.start.time() == before[was].part.start;
        if stays && known.frame() == song.start.frame() {
            *start = known;
        }
        let values = values.entry(number).or_default();
        for (field, own) in &now[chapter].own {
            if carries(*field, songs, before) {
                values.entry(*field).or_insert_with(|| own.clone());
            }
        }
    }
}

/// The edits of the songs in a new list that has nothing of the old one, with what those that stay
/// have had so far in the library or, as `listed` says, in the list.
fn carry_on(
    edits: &SongEdits,
    songs: &[Placed],
    (before, kept): (&[Listed], &[Kept]),
    listed: impl Fn(&Listed) -> Fields,
) -> SongEdits {
    let mut edits = edits.clone();
    for (number, song) in (1..).zip(songs) {
        let Some((song, kept)) = song
            .place_before()
            .and_then(|was| Some((before.get(was)?, kept.get(was)?)))
        else {
            continue;
        };
        let edits = edits.entry(number).or_default();
        let listed = listed(song);
        let fields = listed.keys().copied();
        for field in fields.chain(kept.iter().map(|(field, _)| field)) {
            let stored = listed.get(&field).map_or(&[][..], Vec::as_slice);
            let values = kept.values(field, song.own(field)).unwrap_or(stored);
            if carries(field, songs, before) && !values.is_empty() {
                edits.entry(field).or_insert_with(|| values.to_vec());
            }
        }
    }
    edits
}
