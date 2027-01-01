//! What a list in the tags says that no other one does, before a save takes it out.

use std::time::Duration;

use super::{
    Beside, Found, KeptSong, Key, Placed, Song, SongEdits, Source, find,
    found::{Stored, all_keys},
    helium,
    new_list::same_as,
    of_songs,
    plan::same_text,
    sheet,
};
use crate::tags::{Custom, Field, Fields, InFile, SEPARATOR, Use};

/// A list that a save takes out, as its songs are listed elsewhere by then.
#[derive(Debug)]
pub(crate) struct Taken {
    pub key: Key,
    /// What it is to someone who looks at the file.
    pub from: &'static str,
    /// What nothing else has, each as a line for the user.
    pub lost: Vec<String>,
}

/// Add what the lists that are to be read and removed have for these `songs` to the `edits` of those
/// that have nothing there. The user sees the values of `shown` for the whole recording, and the
/// library has what is `kept` for its songs. A list without two songs is none that can move.
pub(crate) fn take(
    (file, shown): (InFile<'_>, &Fields),
    (beside, length): (Option<&Beside>, Duration),
    (songs, edits): (&[Placed], &mut SongEdits),
    kept: &[KeptSong],
) -> Vec<Taken> {
    let Some(first) = find(file, beside, length).next() else {
        return Vec::new();
    };
    let known = first.source.text(file.tags, beside).unwrap_or_default();
    let before = first.clone().list();
    let (kept, _) = of_songs(kept, &before);
    let taken = all_keys(file).filter(|stored| stored.usage == Use::Take);
    let taken = taken.filter_map(|stored| {
        let others = stored.lines_of_others(file.custom);
        let Stored { source, text, .. } = stored;
        let all = source.songs(text)?;
        let found = Found::new(source, Use::Take, all.clone(), length);
        if !found.is_usable() {
            return None;
        }
        let (key, from) = (found.source.key()?.clone(), found.source.name());
        let counts = found.source == first.source;
        if counts && matches!(found.source, Source::Sheet(_)) {
            // All of its text goes into the sheet beside the file.
            return Some(Taken {
                key,
                from,
                lost: others,
            });
        }
        let all = (1..).zip(&all.songs);
        let beyond = all.skip(found.songs.songs.len());
        let about = |(number, song)| found.lines(number, song, file.custom);
        let mut lost: Vec<_> = beyond.flat_map(about).collect();
        if !counts {
            for (field, values) in &found.songs.shared {
                let of_all = [shown, &first.songs.shared].map(|values| values.get(field));
                if !of_all
                    .into_iter()
                    .flatten()
                    .any(|own| says(own, *field, values))
                {
                    lost.push(line(None, *field, values, file.custom));
                }
            }
            let own = found.clone().list();
            let same = same_as(&before, Some(&first), &found);
            for (place, (song, own)) in found.songs.songs.iter().zip(&own).enumerate() {
                let Some(was) = same.iter().position(|same| *same == Some(place)) else {
                    lost.extend(found.lines(own.number, song, file.custom));
                    continue;
                };
                let mut numbered = (1..).zip(songs);
                let now = numbered.find(|(_, song)| song.place_before() == Some(was));
                let Some((number, _)) = now else {
                    continue;
                };
                let known = before[was].values(&kept[was], shown);
                let edits = edits.entry(number).or_default();
                let values = own.own.iter().filter(|(field, _)| !is_count(**field));
                for (&field, values) in values {
                    match known.get(&field) {
                        _ if edits.contains_key(&field) => {}
                        Some(known) if says(known, field, values) => {}
                        None if kept[was].get(field).is_none() => {
                            edits.insert(field, values.clone());
                        }
                        _ => lost.push(line(Some(number), field, values, file.custom)),
                    }
                }
            }
        }
        let unknown = unknown_in(&found.source, text);
        let there = unknown_in(&first.source, known);
        lost.extend(
            unknown
                .into_iter()
                .filter(|line| counts || !there.contains(line)),
        );
        lost.extend(others);
        Some(Taken { key, from, lost })
    });
    let taken = taken.collect();
    edits.retain(|_, edits| !edits.is_empty());
    taken
}

/// What a list has, each song and each other value as a line for the user.
pub(crate) fn lines(stored: &Stored<'_>, custom: &Custom) -> Vec<String> {
    let Stored {
        source,
        usage,
        text,
        ..
    } = stored;
    let others = stored.lines_of_others(custom);
    let Some(songs) = source.songs(text) else {
        let lines = text.lines().map(str::trim);
        return lines
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .chain(others)
            .collect();
    };
    let found = Found::new(source.clone(), *usage, songs, Duration::ZERO);
    let shared = found.songs.shared.iter();
    let shared = shared.map(|(field, values)| line(None, *field, values, custom));
    let songs = (1..).zip(&found.songs.songs);
    let songs = songs.flat_map(|(number, song)| found.lines(number, song, custom));
    let known = shared.chain(songs);
    known
        .chain(unknown_in(source, text))
        .chain(others)
        .collect()
}

impl Stored<'_> {
    /// What the other texts under the same key have, as lines for the user.
    fn lines_of_others(&self, custom: &Custom) -> Vec<String> {
        let others = self.others.iter().map(|text| Stored {
            source: self.source.clone(),
            usage: self.usage,
            text,
            others: Vec::new(),
        });
        others.flat_map(|other| lines(&other, custom)).collect()
    }
}

impl Found {
    /// What the list has for a song with this number in it.
    fn lines(&self, number: u32, song: &Song, custom: &Custom) -> Vec<String> {
        let is_shown = |field| is_count(field) || matches!(field, Field::Title | Field::Artist);
        let values = song.values.iter().filter(|(field, _)| !is_shown(**field));
        let values = values.map(|(field, values)| line(Some(number), *field, values, custom));
        [self.describe(song)].into_iter().chain(values).collect()
    }
}

/// Whether `known` has these values of a field too. A list can have only the year of a date.
fn says(known: &[String], field: Field, values: &[String]) -> bool {
    let is_year = || match (known, values) {
        ([known], [year]) => known.starts_with(&**year),
        _ => false,
    };
    same_text(known, values) || field == Field::RecordingDate && is_year()
}

/// Whether a field only counts the songs.
fn is_count(field: Field) -> bool {
    matches!(field, Field::TrackNumber | Field::TrackTotal)
}

fn line(number: Option<u32>, field: Field, values: &[String], custom: &Custom) -> String {
    let name = custom.display_name(field);
    let values = values.join(SEPARATOR);
    match number {
        Some(number) => format!("{number}. {name}: {values}"),
        None => format!("{name}: {values}"),
    }
}

/// The lines that the app does not know.
fn unknown_in(source: &Source, text: &str) -> Vec<String> {
    match source {
        Source::Beside | Source::Sheet(_) => sheet::unknown(text),
        Source::Helium(_) => helium::unknown(text),
        Source::Chapters(_) => Vec::new(),
    }
}
