//! What a new file gets from the tags of the one that it was made from, which can have another format.

use std::{borrow::Cow, collections::BTreeSet, ffi::OsStr, path::Path};

use super::{
    Custom, Error, Field, Fields, InFile, Kept, Location, Metadata, NativeKey, Others, Plan, Use,
    mistakes,
    pictures::{self, Edit, Kind, LIMIT, List, Picture},
    plan_with, read,
    save::Change,
};
use crate::subtracks::{
    self, Beside, KeptSong, Listed, NewList, SongEdits, Source, arrange, kept_in_new,
};

/// Names of texts that describe the data in a file, and not the song. Programs write them as they
/// make the file, and those of another one are wrong.
const TECHNICAL: [&str; 10] = [
    "BPS",
    "COMPATIBLE_BRANDS",
    "DURATION",
    "LENGTH",
    "MAJOR_BRAND",
    "MINOR_VERSION",
    "NUMBER_OF_BYTES",
    "NUMBER_OF_FRAMES",
    "TOOL NAME",
    "TOOL VERSION",
];

/// How the names of others start.
const TECHNICAL_STARTS: [&str; 5] = [
    "_STATISTICS_",
    "ENCODER",
    "ENCODING",
    "ISVBR",
    "WAVEFORMATEXTENSIBLE_",
];

/// A file with tags, and what only the library has for it.
#[derive(Clone, Copy)]
pub(crate) struct Original<'a> {
    pub path: &'a Path,
    pub data: &'a Metadata,
    pub kept: &'a Kept,
    /// The song within it that becomes a file of its own, if not all of it, with what only the library
    /// has for that.
    pub song: Option<&'a (Listed, Kept)>,
}

/// Which parts of a file a new one gets.
#[derive(Clone, Copy)]
pub(crate) struct Parts {
    /// The tags and the subtracks.
    pub tags: bool,
    pub pictures: bool,
}

/// What came of it besides the tags of the new file.
#[derive(Debug, Default)]
pub(crate) struct Carried {
    /// What the library is to keep for the new file, if it gets that.
    pub kept: Kept,
    /// What the new file does not have, as sentences.
    pub notes: Vec<String>,
}

/// Give a new file that has no tags these parts of another one, but for the fields that are `without`
/// a meaning in it. It is going to be called `name`. If it is not going to be in the library, that
/// cannot keep what the file has no place for.
///
/// # Errors
/// Fails if the new file cannot be written, which is of no use then.
pub(crate) fn carry(
    original: Original<'_>,
    (to, name): (&Path, &OsStr),
    parts: Parts,
    without: impl Fn(Field) -> bool,
    in_library: bool,
) -> Result<Carried, Error> {
    let Original {
        path,
        data,
        kept,
        song,
    } = original;
    let nothing = Kept::default();
    let kept = if parts.tags { kept } else { &nothing };
    let custom = &data.custom;
    let new = read(to, custom)?;
    let file = new.in_file();
    let mut carried = Carried::default();
    let notes = &mut carried.notes;

    let (shown, _) = kept.shown(&data.fields);
    let mut values = match song {
        Some((song, kept)) => song.values(kept, &shown),
        None => shown.into_owned(),
    };
    values.retain(|&field, values| {
        let is_text = field.has_text_column() || field.companion_of().is_some();
        parts.tags && is_text && !without(field) && !values.is_empty()
    });
    while let Some((field, reason)) = mistakes(file, &values) {
        values.remove(&field);
        notes.push(format!("{}: {reason}.", custom.display_name(field)));
    }
    let mut items = Vec::new();
    if parts.tags {
        items = other_texts(data, file, &values, notes);
    }
    let mut edit = None;
    if parts.pictures {
        edit = images(path, file, notes).unwrap_or_else(|error| {
            notes.push(format!("Its pictures could not be read: {error}."));
            None
        });
    }
    let mut list = NewList::of_tags(data).filter(|_| parts.tags && song.is_none());
    if let Some((list, shared)) = &mut list {
        for values in list.edits.values_mut().chain([shared]) {
            values.retain(|&field, _| !without(field));
        }
    }
    let arranged = list.as_ref().and_then(|(list, shared)| {
        // Another list says the same about all songs, as far as the file itself does not.
        let mut heading = values.clone();
        for (field, texts) in shared {
            heading.entry(*field).or_insert_with(|| texts.clone());
        }
        let arranged = arrange(&new, (name, &heading), None, list, &[]);
        let failed = |reason| {
            notes.push(format!(
                "The subtracks in its tags were not copied: {reason}."
            ));
        };
        arranged.map_err(failed).ok()
    });
    let songs = arranged.iter().flat_map(|arranged| &arranged.tags);
    let songs: Vec<_> = songs.map(|(key, text)| (key, text.as_deref())).collect();
    let others = Others {
        songs: &songs,
        chapters: arranged
            .as_ref()
            .and_then(|arranged| arranged.chapters.as_ref()),
        pictures: edit.as_ref(),
        items: &items,
    };
    let mut plan = plan_with(&new, &values, Some(&nothing), &others)?;
    let mut songs = if song.is_none() {
        let list = list.map(|(list, _)| list);
        songs_after((path, data, kept), &new, (&plan, &values), list)
    } else {
        Vec::new()
    };
    for song in &mut songs {
        song.kept.forget(&without);
    }
    let library = std::mem::take(&mut plan.library);
    if in_library {
        carried.kept.apply(library);
        carried.kept.set_songs(songs);
    } else {
        for field in library.keys() {
            let reason = plan.reasons.get(field).copied();
            let reason = reason.unwrap_or("The file has no place for all of it");
            notes.push(format!("{}: {reason}.", custom.display_name(*field)));
        }
        if let Some(reason) = missing_song_tags(&songs, custom) {
            notes.push(reason);
        }
    }
    if plan.writes() {
        Change::new(&new, plan).fill(to)?;
    }
    Ok(carried)
}

/// A conversion outside the library has nowhere to keep these subtrack values.
fn missing_song_tags(songs: &[KeptSong], custom: &Custom) -> Option<String> {
    let fields = songs.iter().flat_map(|song| song.kept.iter());
    let fields: BTreeSet<_> = fields.map(|(field, _)| field).collect();
    if fields.is_empty() {
        return None;
    }
    let names: Vec<_> = fields
        .into_iter()
        .map(|field| custom.display_name(field))
        .collect();
    Some(format!(
        "There is no place for values of its subtracks: {}.",
        names.join(", ")
    ))
}

/// What only the library can have for the songs within the new file, which gets a `list` of them in its
/// tags. That can have less room than the one of the original.
fn songs_after(
    (path, data, kept): (&Path, &Metadata, &Kept),
    new: &Metadata,
    (plan, values): (&Plan, &Fields),
    list: Option<NewList>,
) -> Vec<KeptSong> {
    let known = kept.songs();
    let length = data.properties.duration();
    let beside = Beside::read(path).ok().flatten();
    let source = subtracks::find(&data.tags, beside.as_ref(), length).next();
    // The new file gets the same sheet beside it, if that is the list that counts.
    let is_beside = source.is_some_and(|found| found.source == Source::Beside);
    let Some(list) = list.filter(|_| !is_beside) else {
        return known.to_vec();
    };
    let before = subtracks::list(&data.tags, None, length);
    let written = plan.tags().unwrap_or(&new.tags);
    let after = subtracks::list(written, None, new.properties.duration());
    let edits = SongEdits::new();
    kept_in_new([&before, &after], &list.songs, known, (&edits, values)).after
}

/// The kind of metadata of a file that a save writes and that can have pictures and texts of any name.
fn main_metadata(file: InFile<'_>) -> Option<Location> {
    let rules = file.custom.rules();
    let mut locations = file.format.metadata().iter().map(|(location, _)| *location);
    locations.find(|&location| {
        file.format.writes(location)
            && rules.of(file.format, location) == Use::Write
            && pictures::holds(location)
    })
}

/// The name that a program or a user gave to a text, if its key has one.
fn own_name(location: Location, key: &str) -> Option<&str> {
    match location {
        Location::Id3 => key.strip_prefix("TXXX:"),
        Location::Vorbis | Location::Ape => Some(key),
        Location::Mp4 => key
            .strip_prefix("----:")?
            .split_once(':')
            .map(|(_, name)| name),
        // Those with this start belong to the system.
        Location::Asf => Some(key).filter(|key| !key.starts_with("WM")),
        // Others say which part of the file they are about, or in which language they are.
        Location::MatroskaAudio | Location::MatroskaVideo => {
            Some(key).filter(|key| !key.contains(':'))
        }
        Location::Riff
        | Location::Aiff
        | Location::Dsdiff
        | Location::Lyrics3
        | Location::Id3v1 => None,
    }
    .filter(|name| !name.is_empty())
}

fn is_technical(name: &str) -> bool {
    let name = name.to_uppercase();
    TECHNICAL.contains(&&*name) || TECHNICAL_STARTS.iter().any(|start| name.starts_with(start))
}

/// The texts of a file that belong to no tag, under the keys that they get in the new one. It gets
/// these `values` for its tags.
fn other_texts(
    data: &Metadata,
    file: InFile<'_>,
    values: &Fields,
    notes: &mut Vec<String>,
) -> Vec<(NativeKey, Vec<String>)> {
    let custom: &Custom = file.custom;
    let Some(to) = main_metadata(file).filter(|_| !custom.rules().remove_unmapped) else {
        return Vec::new();
    };
    let mut items: Vec<(NativeKey, Vec<String>)> = Vec::new();
    let mut lost: Vec<Cow<'_, str>> = Vec::new();
    for (kind, stored) in data.tags.iter() {
        let from = kind.location();
        for key in stored.keys() {
            let is_list = subtracks::is_source(from, key) || subtracks::is_chapter(from, key);
            let texts = stored.values(key);
            let texts: Vec<_> = texts.into_iter().filter(|text| !text.is_empty()).collect();
            let has_owner = custom.owners(kind, key).next().is_some();
            if is_list
                || has_owner
                || texts.is_empty()
                || own_name(from, key).is_some_and(is_technical)
            {
                continue;
            }
            // The same kind of metadata has all of its keys, such as a comment with a description.
            let new = if from == to {
                Some(NativeKey::new(to, key))
                    .filter(|key| to != Location::Id3 || key.name.contains(':'))
            } else {
                own_name(from, key).and_then(|name| NativeKey::named(to, name))
            };
            let Some(new) = new else {
                // What is left are the fields of a format, not those of a user.
                if own_name(from, key).is_some() {
                    lost.push(key.into());
                }
                continue;
            };
            // It can be the key of a tag in this kind of metadata, and the settings can take it out.
            let mut owners = custom.owners(file.kind_after(to, None), &new.name);
            let is_taken = owners.any(|(field, slot)| {
                let goes = matches!(slot.key.usage, Use::Remove | Use::Take);
                goes || values.contains_key(&field)
            }) || items.iter().any(|(known, _)| known.same(&new));
            drop(owners);
            if is_taken {
                continue;
            }
            items.push((new, texts.into_iter().map(str::to_owned).collect()));
        }
    }
    if !lost.is_empty() {
        notes.push(format!("There is no place for {}.", lost.join(", ")));
    }
    items
}

/// The pictures of a file as the new one gets them, if there are any.
fn images(path: &Path, file: InFile<'_>, notes: &mut Vec<String>) -> Result<Option<Edit>, Error> {
    let mut after: Vec<Picture> = Vec::new();
    let to = main_metadata(file);
    let mut left_out = |picture: &Picture, reason: &str| {
        let picture = picture.about();
        notes.push(format!("{picture} was not copied, as {reason}."));
    };
    super::each_picture(path, |from, picture, bytes| {
        if after.iter().any(|known| known.digest() == picture.digest()) {
            return;
        }
        let mut new = picture.moved();
        // MP4 files do not say what a picture shows, and players take the first one for the cover.
        if from == Location::Mp4 && after.is_empty() {
            new.kind = Kind::FRONT;
        }
        if picture.is_link() {
            left_out(&picture, "it is only a link");
        } else if bytes.len() > LIMIT {
            left_out(&picture, "it has more than 12 MB");
        } else if new.mime().is_empty() {
            left_out(&picture, "the app does not know its format");
        } else if to.is_some_and(|to| pictures::writable(file, to, &new)) {
            new.fill(bytes);
            after.push(new);
        }
    })?;
    let Some(location) = to.filter(|_| !after.is_empty()) else {
        return Ok(None);
    };
    match pictures::fit(file.format, location, &[], after) {
        Ok(after) => Ok(Some(Edit {
            lists: vec![List {
                location,
                before: Vec::new(),
                after,
            }],
        })),
        Err(reason) => {
            notes.push(format!("Its pictures were not copied: {reason}."));
            Ok(None)
        }
    }
}
