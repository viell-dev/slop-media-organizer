//! Chapters in an audio file. The container supplies the original comments, frames or atom body.
//! Edits are by song number in playback order, starting at one. Only the given fields change.

pub mod id3;
pub mod nero;
pub mod vorbis;

use std::collections::BTreeMap;

use super::{Position, Song, Songs, put};
use crate::tags::{Field, Fields, SEPARATOR};

fn titled(start: Position, title: &str) -> Song {
    let mut values = Fields::new();
    put(&mut values, Field::Title, title);
    Song { start, values }
}

/// A missing edit keeps the old title. An empty edit clears it.
fn title(edits: &BTreeMap<u32, Fields>, number: u32) -> Option<String> {
    let values = edits.get(&number)?.get(&Field::Title)?;
    let value = values.join(SEPARATOR);
    (!value.contains('\0')).then_some(value)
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
