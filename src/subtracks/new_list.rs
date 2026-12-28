//! What a save writes to give a recording another list of songs, or none.

use std::ffi::OsStr;

use super::{
    Beside, ChapterKind, KeptSong, Key, Listed, Placed, Sheet, SongEdits, Source, chapters, find,
    found::{all_keys, new_key},
    list, of_songs,
    plan::carries,
    sheet,
};
use crate::{
    delete::Away,
    tags::{Kept, Location, Metadata},
};

const FOR_OTHERS: &str = "The CUE sheet beside this file is not for this file alone. Give it another \
                          name to have one here";
const NOWHERE: &str = "Choose where to save the subtracks";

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

    /// Whether it can have a list in its tags and one beside it, or why not.
    pub fn possible(data: &Metadata, beside: Option<&Beside>) -> [Result<(), &'static str>; 2] {
        let is_used = beside.is_some_and(|beside| beside.text.is_none());
        let beside = if is_used { Err(FOR_OTHERS) } else { Ok(()) };
        [InTags::of(data).map(drop), beside]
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
        let mut sheets = all_keys(&data.tags);
        let sheet = sheets.find_map(|(source, _)| match source {
            Source::Sheet(key) => Some(key),
            _ => None,
        });
        let new = || new_key(data.format).filter(|_| chapters::lists(&data.tags).next().is_none());
        if let Some(key) = sheet.or_else(new) {
            let writes = is_writable(data, key.location);
            return writes.then_some(Self::Sheet(key)).ok_or(chapters::DISABLED);
        }
        chapters::possible(data).map(Self::Chapters)
    }
}

/// Find out what to write into a file called `name` with these tags and this sheet beside it, of
/// whose songs the library has what is `kept`.
pub(crate) fn arrange(
    data: &Metadata,
    name: &OsStr,
    beside: Option<&Beside>,
    new: &NewList,
    kept: &[KeptSong],
) -> Result<Arranged, &'static str> {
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
    let all = carry_on(edits, songs, &before, &kept);
    let known = source
        .as_ref()
        .filter(|source| !matches!(source, Source::Helium(_)))
        .and_then(|source| source.text(&data.tags, beside));
    let text = divides.then(|| {
        if let Some(known) = known {
            return sheet::edit(&sheet::arrange(known, songs, before.len()), edits);
        }
        let value = |field| data.fields.get(&field)?.first().cloned();
        let text = sheet::create(&name.to_string_lossy(), &sheet::heading(value), songs);
        sheet::edit(&text, &all)
    });

    let mut tags = Vec::new();
    let within = places.tags.then(|| InTags::of(data));
    let chapters = change_chapters(data, songs, &all, within.as_ref());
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
        if goes && source.reads(stored) {
            tags.extend(source.key().map(|key| (key.clone(), None)));
        }
    }
    if let (Some(key), Some(text)) = (target, &text) {
        // The mark says how a file is encoded, which is none here.
        let text = text.trim_start_matches('\u{feff}');
        let same = Source::Sheet(key.clone()).text(&data.tags, None) == Some(text);
        if !same {
            tags.push((key, Some(text.to_owned())));
        }
    }
    let sheet = match (beside.map(|beside| beside.text.as_deref()), text) {
        (Some(None), Some(_)) if places.beside => return Err(FOR_OTHERS),
        (Some(Some(known)), Some(text)) if places.beside => {
            (known != text).then_some(SheetChange::Rewrite(text))
        }
        (None, Some(text)) if places.beside => {
            let name = name.to_string_lossy();
            Some(SheetChange::Create(sheet::name_file(&text, &name)))
        }
        (Some(Some(_)), _) => Some(SheetChange::PutAway),
        _ => None,
    };
    Ok(Arranged {
        tags,
        chapters: chapters?,
        sheet,
    })
}

/// What becomes of the chapters in a file whose tags get a list as in `within`, if they get one.
fn change_chapters(
    data: &Metadata,
    songs: &[Placed],
    values: &SongEdits,
    within: Option<&Result<InTags, &'static str>>,
) -> Result<Option<chapters::Change>, &'static str> {
    let has = chapters::lists(&data.tags).next().is_some();
    let is_list = matches!(within, Some(Ok(InTags::Chapters(_))));
    let stays = is_list || has && within.is_some();
    let starts = songs.iter().map(|song| song.start).filter(|_| stays);
    match chapters::Change::arrange(data, starts, values) {
        // Another list comes before them.
        Err(_) if !is_list && songs.len() > 1 => Ok(None),
        result => result,
    }
}

/// The edits of the songs in a new list that has nothing of the old one, with what those that stay
/// have had so far.
fn carry_on(edits: &SongEdits, songs: &[Placed], before: &[Listed], kept: &[Kept]) -> SongEdits {
    let mut edits = edits.clone();
    for (number, song) in (1..).zip(songs) {
        let was = song.was.and_then(|was| usize::try_from(was).ok());
        let was = was.and_then(|was| was.checked_sub(1));
        let Some((song, kept)) = was.and_then(|was| Some((before.get(was)?, kept.get(was)?)))
        else {
            continue;
        };
        let edits = edits.entry(number).or_default();
        let fields = song.own.keys().copied();
        for field in fields.chain(kept.iter().map(|(field, _)| field)) {
            let own = song.own(field);
            let values = kept.values(field, own).unwrap_or(own);
            if carries(field, songs, before) && !values.is_empty() {
                edits.entry(field).or_insert_with(|| values.to_vec());
            }
        }
    }
    edits
}
