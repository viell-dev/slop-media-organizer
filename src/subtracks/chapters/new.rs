//! Where the editor can replace an entire list. Editing the texts of an existing
//! list is less restrictive, because that keeps the original frames and tracks.

use super::{Change, Kind, Position, Song, Write, id3, nero, vorbis};
use crate::{
    subtracks::{SongEdits, is_chapter},
    tags::{Format, Location, Metadata, TagKind, Use},
    tr_mark,
};

const UNSUPPORTED: &str = tr_mark!("The tags of this kind of file have no place for subtracks");
pub(crate) const DISABLED: &str = tr_mark!("The settings do not let a save write these tags");
const COMPLEX: &str = tr_mark!("The app cannot replace these chapters without losing other data");
const TRACK: &str = tr_mark!("The app cannot replace a QuickTime chapter track");
const LAYOUT: &str = tr_mark!("The app cannot write a new chapter list in this MP4 layout");
const BORDERS: &str = tr_mark!("The chapter borders do not fit in this file");

fn comments(data: &Metadata) -> impl Iterator<Item = (&str, &str)> {
    data.tags
        .get(Location::Vorbis)
        .into_iter()
        .flat_map(|(_, items)| {
            items
                .entries()
                .filter_map(|(name, value, _)| vorbis::key(name).map(|_| (name, value)))
        })
}

fn has_chapters(data: &Metadata) -> bool {
    data.tags.chapters.is_some()
        || data
            .tags
            .iter()
            .any(|(kind, items)| items.keys().any(|key| is_chapter(kind.location(), key)))
}

/// Which kind of chapters can hold a new list, or why the editor cannot put one here.
pub(crate) fn possible(data: &Metadata) -> Result<Kind, &'static str> {
    let kind = match data.format {
        Format::Mp3 | Format::Mp2 | Format::Wav | Format::Rf64 | Format::Bw64 | Format::Aiff => {
            Kind::Id3
        }
        Format::OggVorbis | Format::Opus | Format::Speex | Format::OggFlac => Kind::Vorbis,
        Format::Flac if comments(data).next().is_some() => Kind::Vorbis,
        Format::M4a => Kind::Nero,
        _ => return Err(UNSUPPORTED),
    };
    let location = kind.location();
    let usage = data.custom.rules().of(data.format, location);
    if !data.format.writes(location)
        || !usage.writes()
        || usage == Use::Update && data.tags.get(location).is_none()
    {
        return Err(DISABLED);
    }
    if data.tags.mp4_layout_blocks_chapters {
        return Err(LAYOUT);
    }
    if let Some(list) = &data.tags.chapters {
        if list.kind.location() != location {
            return Err(COMPLEX);
        }
        if !list.replaceable {
            return Err(match list.kind {
                Kind::Nero | Kind::QuickTime => TRACK,
                _ => COMPLEX,
            });
        }
    } else if has_chapters(data)
        && (kind != Kind::Vorbis
            || comments(data).any(|(name, _)| !matches!(vorbis::key(name), Some((_, "" | "NAME"))))
            || vorbis::read(comments(data)).is_none())
    {
        return Err(COMPLEX);
    }
    Ok(kind)
}

impl Change {
    /// Make a whole list at the given starts, or take it out for fewer than two songs.
    /// The caller carries on any values of the old list that belong in the new one.
    ///
    /// # Errors
    ///
    /// Returns the reason if the settings, existing chapters or new borders prevent a save.
    pub fn arrange(
        data: &Metadata,
        starts: impl IntoIterator<Item = Position>,
        edits: &SongEdits,
    ) -> Result<Option<Self>, &'static str> {
        let mut songs: Vec<_> = (1..)
            .zip(starts)
            .map(|(number, start)| Song {
                start,
                values: edits.get(&number).cloned().unwrap_or_default(),
            })
            .collect();
        let remove = songs.len() < 2;
        let existing = super::lists(&data.tags).next();
        if remove && existing.is_none() {
            return Ok(None);
        }
        let kind = super::possible(data)?;
        let length = data.properties.duration();
        if !remove
            && (songs.last().is_some_and(|song| song.start.time() >= length)
                || songs.windows(2).any(|pair| pair[0].start >= pair[1].start))
        {
            return Err(BORDERS);
        }
        // Those after the end of the recording stay, as in a CUE sheet.
        if !remove && let Some((_, before)) = &existing {
            let late = before.songs.iter();
            songs.extend(late.filter(|song| song.start.time() >= length).cloned());
        }
        // Until a border moves, keep explicit ends, time precision and element IDs.
        if let Some((old, before)) = existing
            && old == kind
            && before
                .songs
                .iter()
                .map(|song| song.start)
                .eq(songs.iter().map(|song| song.start))
        {
            return Ok(Self::new(kind, &data.tags, edits));
        }
        let write = match kind {
            Kind::Id3 => {
                let before = data.tags.get(Location::Id3).map(|(kind, _)| kind);
                let v4 = data.in_file().kind_after(Location::Id3, before) == TagKind::Id3v24;
                let list = if remove {
                    None
                } else {
                    let list = id3::create(&songs, length, v4).ok_or(BORDERS)?;
                    list.read(v4).ok_or(BORDERS)?;
                    Some(list)
                };
                Write::Id3(list)
            }
            Kind::Nero => {
                let list = if remove {
                    None
                } else {
                    let bytes = nero::create(&songs).ok_or(BORDERS)?;
                    nero::read(&bytes).ok_or(BORDERS)?;
                    Some(bytes)
                };
                Write::Nero(list)
            }
            Kind::Vorbis => {
                let after = if remove {
                    Vec::new()
                } else {
                    let after = vorbis::create(&songs).ok_or(BORDERS)?;
                    vorbis::read(after.iter().map(|(k, v)| (k.as_str(), v.as_str())))
                        .ok_or(BORDERS)?;
                    after
                };
                let edits = super::stored::changed_comments(&data.tags, &after, true);
                if edits.is_empty() {
                    return Ok(None);
                }
                Write::Comments(edits)
            }
            Kind::QuickTime => return Err(TRACK),
        };
        Ok(Some(Self { kind, write }))
    }
}
