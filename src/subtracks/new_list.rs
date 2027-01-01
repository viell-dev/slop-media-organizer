//! What a save writes to give a recording another list of songs, or none.

use std::{ffi::OsStr, time::Duration};

use super::{
    Beside, ChapterKind, Found, KeptSong, Key, Listed, Placed, Position, Sheet, SongEdits, Songs,
    Source, Stored, chapters, find,
    found::{all_keys, new_key},
    helium, list, of_songs,
    plan::carries,
    same_songs, sheet,
};
use crate::{
    delete::Away,
    tags::{Field, Fields, Kept, Metadata, Use},
    tr, tr_mark, translation,
};

const FOR_OTHERS: &str = tr_mark!(
    "The CUE sheet beside this file is not for this file alone. Rename that CUE \
     file to have one here"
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
}

/// The songs of a recording, with every list that a save can replace or take away. It tells whether
/// another program has changed one of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    /// The songs in the list that counts.
    pub songs: Vec<Listed>,
    /// Where it has a list.
    pub places: Places,
    /// Whether its tags have one, also in the field of Helium.
    pub in_tags: bool,
    /// Whether the settings take a CUE sheet out of its tags.
    pub sheet_goes: bool,
    /// What a save does with the list of Helium, if it has one.
    helium: Option<Use>,
    /// The text of the sheet beside it, if there is one that can be used.
    beside: Option<Box<str>>,
    tags: Vec<(Source, Use, String)>,
    chapters: Vec<(ChapterKind, Songs)>,
}

impl Known {
    /// What a recording with these tags and this sheet beside it has.
    #[must_use]
    pub fn new(data: &Metadata, beside: Option<&Beside>) -> Self {
        let file = data.in_file();
        let length = data.properties.duration();
        let tags = all_keys(file).map(|stored| (stored.source, stored.usage, stored.text.into()));
        let mut lists = find(file, beside, length);
        let in_keys = all_keys(file).filter_map(|stored| {
            let (source, usage) = (stored.source, stored.usage);
            let songs = source.songs(stored.text)?;
            let found = Found::new(source, usage, songs, length);
            // The songs of another one cannot move.
            (usage != Use::Take || found.is_usable()).then_some(found)
        });
        let (helium, sheets): (Vec<_>, Vec<_>) =
            in_keys.partition(|found| matches!(found.source, Source::Helium(_)));
        Self {
            in_tags: lists.any(|found| found.source != Source::Beside),
            sheet_goes: sheets.iter().any(|found| found.usage == Use::Take),
            helium: helium.first().map(|found| found.usage),
            songs: list(file, beside, length),
            places: Places::of(data, beside),
            beside: beside.and_then(|beside| beside.text.clone()),
            tags: tags.collect(),
            chapters: chapters::lists(&data.tags).collect(),
        }
    }

    /// What becomes of the list of Helium once the songs start there, unless it gets them as well.
    #[must_use]
    pub fn helium_note(&self, starts: impl Iterator<Item = Position>) -> Option<&'static str> {
        match self.helium? {
            Use::Take => Some(tr!(
                // Translators: “Its” refers to the audio file.
                "The list of Helium Music Manager in its tags is removed."
            )),
            Use::Update if !helium::has_room(starts) => Some(tr!(
                // Translators: “Its” refers to the audio file.
                "The list of Helium Music Manager in its tags has no room for these subtracks, and \
                 stays as it is."
            )),
            _ => None,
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
        let found = find(data.in_file(), None, data.properties.duration()).next()?;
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
        let mut sheets = sheets(data).filter(|(_, stored)| stored.stays());
        Self {
            tags: sheets.any(|(_, stored)| Sheet::new(stored.text).is_ok())
                || chapters::lists(&data.tags).next().is_some(),
            beside: beside.is_some_and(|beside| beside.text.is_some()),
        }
    }

    /// Whether a save can change what it has in its tags and beside it, or why not.
    pub fn possible(data: &Metadata, beside: Option<&Beside>) -> [Result<(), &'static str>; 2] {
        let is_used = beside.is_some_and(|beside| beside.text.is_none());
        let beside = if is_used { Err(FOR_OTHERS) } else { Ok(()) };
        [InTags::of(data).map(drop), beside].map(|place| place.map_err(translation::find))
    }
}

/// The CUE sheets in the tags of a file, by their keys.
fn sheets(data: &Metadata) -> impl Iterator<Item = (Key, Stored<'_>)> {
    all_keys(data.in_file()).filter_map(|stored| match &stored.source {
        Source::Sheet(key) => Some((key.clone(), stored)),
        _ => None,
    })
}

impl InTags {
    /// What a list in the tags of a file is to be: what it has already, or what other programs look
    /// for in this format.
    ///
    /// # Errors
    ///
    /// Returns the reason if it cannot have one, or the app cannot change the one that it has.
    pub fn of(data: &Metadata) -> Result<Self, &'static str> {
        // One that goes, or that does not count, is not the place for another list.
        let sheets = || sheets(data).filter(|(_, stored)| stored.stays());
        let usable = |(_, stored): &(Key, Stored<'_>)| Sheet::new(stored.text).is_ok();
        let sheet = sheets()
            .find(usable)
            .map(|(key, stored)| (key, stored.usage));
        if sheet.is_none() && sheets().any(|(_, stored)| !stored.text.trim().is_empty()) {
            return Err(NOT_USABLE);
        }
        let file = data.in_file();
        let new = || {
            let has_chapters = chapters::lists(&data.tags).next().is_some();
            let key = new_key(data.format).filter(|_| !has_chapters)?;
            let usage = file.list_use(key.location, &key.name);
            Some((key, usage))
        };
        if let Some((key, usage)) = sheet.or_else(new) {
            let writes = usage.writes();
            return writes.then_some(Self::Sheet(key)).ok_or(chapters::DISABLED);
        }
        chapters::possible(data).map(Self::Chapters)
    }
}

/// Where the songs go whose list, `found`, a save is to take out of the tags of a file, if that has a
/// place for them. The text of a CUE sheet goes into one beside the file as it is, and the list of
/// Helium to where a new one would be.
pub(crate) fn destination(
    data: &Metadata,
    found: &Found,
    beside: Option<&Beside>,
    prefers_beside: bool,
) -> Option<Source> {
    if found.usage != Use::Take {
        return None;
    }
    let is_helium = matches!(found.source, Source::Helium(_));
    let tags = InTags::of(data).ok().filter(|_| is_helium);
    let tags = tags.map(|tags| match tags {
        InTags::Sheet(key) => Source::Sheet(key),
        InTags::Chapters(kind) => Source::Chapters(kind),
    });
    let beside = beside.is_none().then_some(Source::Beside);
    if prefers_beside {
        beside.or(tags)
    } else {
        tags.or(beside)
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
    let counting = find(data.in_file(), beside, length).next();
    let source = counting.as_ref().map(|found| &found.source);
    let divides = songs.len() > 1;
    let places = if divides {
        new.places
    } else {
        Places::default()
    };
    if divides && !places.tags && !places.beside {
        return Err(NOWHERE);
    }

    let before = list(data.in_file(), beside, length);
    let (kept, _) = of_songs(kept, &before);
    let own = carry_on(edits, songs, (&before, &kept), |song| song.own.clone());
    let all = carry_on(&own, songs, (&before, &kept), |song| song.listed(file));
    let known = source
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
    for stored in all_keys(data.in_file()) {
        let (source, usage) = (stored.source, stored.usage);
        let Some(key) = source.key().filter(|key| target.as_ref() != Some(key)) else {
            continue;
        };
        let Some(found) = source.songs(stored.text).filter(|_| usage.reads()) else {
            continue;
        };
        let found = Found::new(source.clone(), usage, found, length);
        let is_helium = matches!(source, Source::Helium(_));
        if is_helium && divides && usage != Use::Take {
            // It comes last, so what cannot change can stay.
            if usage.writes() {
                let lists = (counting.as_ref(), &found);
                let text = with_songs(stored.text, lists, (&before, songs), [&own, &all], length);
                let text = text.filter(|text| text != stored.text);
                tags.extend(text.map(|text| (key.clone(), Some(text))));
            }
        } else if usage == Use::Take && divides && !found.is_usable() {
            // Its songs cannot move.
        } else if usage != Use::Read || !places.beside {
            // One that cannot change stays too, behind the list beside it.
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

/// The list of Helium with these `text` and songs once the recording has other `songs` than `before`.
/// Those that it has already get the first values, and new ones all. `None` if it has no room for them.
fn with_songs(
    text: &str,
    (counting, found): (Option<&Found>, &Found),
    (before, songs): (&[Listed], &[Placed]),
    [own, all]: [&SongEdits; 2],
    length: Duration,
) -> Option<String> {
    let agrees = counting.is_some_and(|counting| counting.agrees(found));
    let same = same_as(before, counting, found);
    let is_as_before = |(place, song): (usize, &Placed)| {
        let was = song.place_before();
        was == Some(place) && song.start.time() == before[place].part.start
    };
    let stays = agrees
        && found.beyond == 0
        && songs.len() == before.len()
        && songs.iter().enumerate().all(is_as_before);
    let there = songs.iter().map(|song| {
        let was = song.place_before().and_then(|was| *same.get(was)?);
        let was = was.and_then(|was| u32::try_from(was + 1).ok());
        Placed {
            was,
            start: song.start,
        }
    });
    let there: Vec<_> = there.collect();
    let values = (1..).zip(&there).filter_map(|(number, song)| {
        let values = if song.was.is_some() { own } else { all };
        Some((number, values.get(&number)?.clone()))
    });
    let text = if stays {
        text.to_owned()
    } else {
        helium::arrange(text, &there, length)?
    };
    Some(helium::edit(&text, &values.collect()))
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
    let own = Found::new(Source::Beside, Use::Update, own.songs, length).list();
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

/// Which song in the list `found` each one in the `counting` list is, if any.
pub(super) fn same_as(
    before: &[Listed],
    counting: Option<&Found>,
    found: &Found,
) -> Vec<Option<usize>> {
    // The lengths of many songs add up to less than a start, as Helium cuts each to whole seconds.
    if counting.is_some_and(|counting| counting.agrees(found)) {
        return (0..before.len()).map(Some).collect();
    }
    same_in(before, &found.clone().list())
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
        usage: Use::Update,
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
