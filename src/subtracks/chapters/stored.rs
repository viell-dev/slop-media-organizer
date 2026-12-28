//! What the library needs from chapters. A save edits the original frames or atoms, so the index
//! need not keep pictures or a copy of the media in a text track.

use std::sync::Arc;

use super::{Field, Fields, Kind, Position, Song, Songs, vorbis};
use crate::{
    subtracks::SongEdits,
    tags::{Location, SEPARATOR, TagKind, Tags},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Binary {
    pub kind: Kind,
    pub songs: Songs,
}

impl Binary {
    pub(crate) fn stored(&self) -> (&'static str, String) {
        let kind = match self.kind {
            Kind::Id3 => "id3",
            Kind::Nero => "nero",
            Kind::QuickTime => "quicktime",
            Kind::Vorbis => unreachable!("comments already have items"),
        };
        let songs = self.songs.songs.iter().map(|song| {
            let at = song.start;
            let fields = song
                .values
                .iter()
                .map(|(field, texts)| (field.key(), texts));
            (at.units, at.per_second, fields.collect::<Vec<_>>())
        });
        (
            kind,
            serde_json::to_string(&songs.collect::<Vec<_>>()).expect("numbers and strings"),
        )
    }

    pub(crate) fn load(kind: &str, text: &str) -> Option<Self> {
        type Row = (u64, u32, Vec<(String, Vec<String>)>);
        let kind = match kind {
            "id3" => Kind::Id3,
            "nero" => Kind::Nero,
            "quicktime" => Kind::QuickTime,
            _ => return None,
        };
        let rows: Vec<Row> = serde_json::from_str(text).ok()?;
        let mut songs = Songs::default();
        for (units, per_second, fields) in rows {
            if per_second == 0 {
                return None;
            }
            let start = Position { units, per_second };
            let mut values = Fields::new();
            for (key, texts) in fields {
                values.insert(Field::from_key(&key)?, texts);
            }
            songs.songs.push(Song { start, values });
        }
        Some(Self { kind, songs })
    }
}

/// A change to a list of chapters. Vorbis comments are ordinary edits to text fields.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Change {
    Comments(Vec<(String, Vec<String>)>),
    Chapters(Kind, SongEdits),
}

impl Change {
    pub(crate) fn new(kind: Kind, tags: &Tags, edits: &SongEdits) -> Option<Self> {
        if kind == Kind::Vorbis {
            let (_, items) = tags.get(Location::Vorbis)?;
            let pairs = items.entries().map(|(key, value, _)| (key, value));
            let after = vorbis::edit(pairs, edits)?;
            let mut names = Vec::new();
            for (key, title) in &after {
                if matches!(vorbis::key(key), Some((_, "NAME")))
                    && items.get(key) != [title.as_str()]
                {
                    names.push((key.clone(), vec![title.clone()]));
                }
            }
            for key in items.keys() {
                if let Some((_, "NAME")) = vorbis::key(key)
                    && !after.iter().any(|(name, _)| name == key)
                {
                    names.push((key.to_owned(), Vec::new()));
                }
            }
            return (!names.is_empty()).then_some(Self::Comments(names));
        }
        let mut changes = SongEdits::new();
        let list = tags.chapters.as_ref()?;
        for (number, song) in (1..).zip(&list.songs.songs) {
            let Some(fields) = edits.get(&number) else {
                continue;
            };
            for (&field, values) in fields {
                if !kind.has_place(field) || values.iter().any(|value| value.contains('\0')) {
                    continue;
                }
                let mut values = values.clone();
                if kind != Kind::Id3 {
                    let mut text = values.join(SEPARATOR);
                    let limit = if kind == Kind::Nero {
                        usize::from(u8::MAX)
                    } else {
                        usize::from(u16::MAX)
                    };
                    text.truncate(text.floor_char_boundary(limit));
                    values = vec![text];
                }
                values.retain(|value| !value.is_empty());
                if song.values.get(&field).map_or(&[][..], Vec::as_slice) != values {
                    changes.entry(number).or_default().insert(field, values);
                }
            }
        }
        (!changes.is_empty()).then_some(Self::Chapters(kind, changes))
    }
}

impl Binary {
    /// Predict what the reader will see after a change, including the version a save writes.
    pub(crate) fn edited(&self, edits: &SongEdits, tag: TagKind) -> Arc<Self> {
        let mut after = self.clone();
        for (number, song) in (1..).zip(&mut after.songs.songs) {
            let Some(fields) = edits.get(&number) else {
                continue;
            };
            for (&field, values) in fields {
                let mut values = if tag == TagKind::Id3v23 {
                    vec![values.join(SEPARATOR)]
                } else {
                    values.clone()
                };
                for text in &mut values {
                    *text = text.trim().to_owned();
                }
                values.retain(|value| !value.is_empty());
                if values.is_empty() {
                    song.values.remove(&field);
                } else {
                    song.values.insert(field, values);
                }
            }
            if self.kind == Kind::Id3 && !song.values.contains_key(&Field::TrackNumber) {
                song.values.remove(&Field::TrackTotal);
            }
        }
        Arc::new(after)
    }
}
