//! Chapters in an audio file. The container supplies the original comments, frames or atom body.
//! Edits are by song number in playback order, starting at one. Only the given fields change.

mod new;
mod stored;
pub(crate) use new::{DISABLED, possible};
pub use stored::Change;
pub(crate) use stored::{Binary, Write};
pub mod id3;
pub mod nero;
pub mod vorbis;

use std::collections::BTreeMap;

use super::{Position, Song, Songs, put};
use crate::tags::{Field, Fields, Location, SEPARATOR};
use crate::tr_mark;

/// How an audio file lists its chapters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    /// Chapter frames, possibly with a table of contents.
    Id3,
    /// Numbered comments in Ogg and FLAC.
    Vorbis,
    /// A Nero chapter list, sometimes accompanied by a matching text track.
    Nero,
    /// A `QuickTime` text track alone.
    QuickTime,
}

impl Kind {
    pub(crate) const fn location(self) -> Location {
        match self {
            Self::Id3 => Location::Id3,
            Self::Vorbis => Location::Vorbis,
            Self::Nero | Self::QuickTime => Location::Mp4,
        }
    }

    pub(crate) fn has_place(self, field: Field) -> bool {
        field == Field::Title || self == Self::Id3 && id3::has_place(field)
    }

    pub(crate) fn misfit(self, field: Field, value: &str) -> Option<&'static str> {
        if !self.has_place(field) {
            return Some(if self == Self::Id3 {
                tr_mark!("The app cannot write this tag in an ID3 chapter")
            } else {
                tr_mark!("These chapters have room only for titles")
            });
        }
        if self == Self::Nero && value.len() > usize::from(u8::MAX) {
            return Some(tr_mark!(
                "A Nero chapter title holds at most 255 bytes of UTF-8"
            ));
        }
        if self == Self::QuickTime && value.len() > usize::from(u16::MAX) {
            return Some(tr_mark!(
                "A QuickTime chapter title holds at most 65,535 bytes of UTF-8"
            ));
        }
        None
    }
}

pub(crate) fn lists(tags: &crate::tags::Tags) -> impl Iterator<Item = (Kind, Songs)> {
    let comments = tags.get(Location::Vorbis).and_then(|(_, items)| {
        let pairs = items.entries().map(|(name, value, _)| (name, value));
        vorbis::read(pairs).map(|songs| (Kind::Vorbis, songs))
    });
    let binary = tags
        .chapters
        .as_ref()
        .filter(|list| !list.songs.songs.is_empty())
        .map(|list| (list.kind, list.songs.clone()));
    comments.into_iter().chain(binary)
}

pub(crate) fn titled(start: Position, title: &str) -> Song {
    let mut values = Fields::new();
    put(&mut values, Field::Title, title);
    Song { start, values }
}

/// A missing edit keeps the old title. An empty edit clears it.
pub(crate) fn title(edits: &BTreeMap<u32, Fields>, number: u32) -> Option<String> {
    let values = edits.get(&number)?.get(&Field::Title)?;
    let value = values.join(SEPARATOR);
    (!value.contains('\0')).then_some(value)
}

fn millis(time: std::time::Duration) -> u128 {
    (time.as_nanos() + 500_000) / 1_000_000
}

fn name(song: &Song) -> String {
    let Some(names) = song.values.get(&Field::Title) else {
        return String::new();
    };
    if names.iter().any(|name| name.contains('\0')) {
        return String::new();
    }
    names.join(SEPARATOR)
}

#[cfg(test)]
fn edits(number: u32, field: Field, value: &str) -> BTreeMap<u32, Fields> {
    let values = if value.is_empty() {
        Vec::new()
    } else {
        vec![value.to_owned()]
    };
    BTreeMap::from([(number, Fields::from([(field, values)]))])
}
