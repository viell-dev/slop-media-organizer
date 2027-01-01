//! What happens to a list in the tags that a save takes out.

use std::time::Duration;

use super::{
    Beside, Found, KeptSong, Key, Listed, Placed, Position, Song, SongEdits, Source, find,
    found::{Stored, all_keys},
    helium,
    new_list::same_as,
    of_songs, place_text,
    plan::same_text,
    sheet,
};
use crate::{
    tags::{Custom, Field, Fields, InFile, Kept, SEPARATOR, Use},
    tr_in,
};

/// A list that a save takes out, as its songs are listed elsewhere by then.
#[derive(Debug)]
pub(crate) struct Taken {
    pub key: Key,
    /// What it is to someone who looks at the file.
    pub from: &'static str,
}

/// A list that is not in the tags any more after a save, for whatever reason.
#[derive(Debug)]
pub(crate) struct Gone {
    pub source: Source,
    /// What the settings say about it.
    pub usage: Use,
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
    let before = first.clone().list();
    let (kept, _) = of_songs(kept, &before);
    let taken = all_keys(file).filter(|stored| stored.usage == Use::Take);
    let taken = taken.filter_map(|stored| {
        let songs_in_it = stored.source.songs(stored.text)?;
        let found = Found::new(stored.source, Use::Take, songs_in_it, length);
        if !found.is_usable() {
            return None;
        }
        let (key, from) = (found.source.key()?.clone(), found.source.name());
        if found.source != first.source {
            let same = same_as(&before, Some(&first), &found);
            for (number, song) in (1..).zip(songs) {
                let Some(was) = song.place_before() else {
                    continue;
                };
                let Some(own) = same.get(was).copied().flatten() else {
                    continue;
                };
                let known = before[was].values(&kept[was], shown);
                let edits = edits.entry(number).or_default();
                for (&field, values) in &found.songs.songs[own].values {
                    let has = known.contains_key(&field) || kept[was].get(field).is_some();
                    if !is_count(field) && !has {
                        edits.entry(field).or_insert_with(|| values.clone());
                    }
                }
            }
        }
        Some(Taken { key, from })
    });
    let taken = taken.collect();
    edits.retain(|_, edits| !edits.is_empty());
    taken
}

/// A save of a file, to tell what goes with the lists that it takes out of the tags.
pub(crate) struct Around<'a> {
    /// The file with the sheet beside it before the save, and after it.
    pub before: (InFile<'a>, Option<&'a Beside>),
    pub after: (InFile<'a>, Option<&'a Beside>),
    pub length: Duration,
    /// The songs that it has then.
    pub songs: &'a [Placed],
    /// What the user has typed for the whole file, and for each song.
    pub typed: (&'a Fields, &'a SongEdits),
    /// What the user sees then for the whole file.
    pub shown: &'a Fields,
    /// What the library has then for the songs.
    pub kept: &'a [KeptSong],
}

/// The songs before a save and after it.
struct Lists {
    first: Option<Found>,
    before: Vec<Listed>,
    now: Option<Found>,
    after: Vec<Listed>,
    /// What the library has for each of them after it.
    kept: Vec<Kept>,
    /// The lines that the app does not know in every list that stays.
    unknown: Vec<String>,
}

impl Around<'_> {
    /// The lists that go, unless they belong to another tag, which says so itself.
    pub(crate) fn gone(&self) -> Vec<Gone> {
        let ((file, beside), (written, sheet)) = (self.before, self.after);
        let gone = all_keys(file).filter(|stored| {
            let Some(key) = stored.source.key() else {
                return false;
            };
            let kind = file.tags.get(key.location).map(|(kind, _)| kind);
            let list = kind.and_then(|kind| file.list_of_subtracks(kind, &key.name));
            list.is_some() && stored.source.text(written.tags, None).is_none()
        });
        let gone: Vec<_> = gone.collect();
        if gone.is_empty() {
            return Vec::new();
        }
        let list = |found: &Option<Found>| found.clone().map_or_else(Vec::new, Found::list);
        let first = find(file, beside, self.length).next();
        let now = find(written, sheet, self.length).next();
        let after = list(&now);
        let stays = sheet.and_then(|sheet| sheet.text.as_deref());
        let stays = stays.map(|text| unknown_in(&Source::Beside, text));
        let others = all_keys(written).map(|stored| unknown_in(&stored.source, stored.text));
        let lists = Lists {
            before: list(&first),
            first,
            kept: of_songs(self.kept, &after).0,
            now,
            after,
            unknown: stays.into_iter().chain(others).flatten().collect(),
        };
        let gone = gone.into_iter().map(|stored| Gone {
            lost: self.lost(&stored, &lists),
            usage: stored.usage,
            source: stored.source,
        });
        gone.collect()
    }

    /// What nothing has after the save of what a list says.
    fn lost(&self, stored: &Stored<'_>, lists: &Lists) -> Vec<String> {
        let custom = self.before.0.custom;
        let Lists {
            first, now, after, ..
        } = lists;
        let others = stored.lines_of_others(custom);
        let is = |found: &Option<Found>, source| {
            let found = found.as_ref();
            found.is_some_and(|found| found.source == source)
        };
        let is_sheet = matches!(stored.source, Source::Sheet(_));
        if is_sheet && is(first, stored.source.clone()) && is(now, Source::Beside) {
            // All of its text is in the sheet beside the file.
            return others;
        }
        let Some(all) = stored.source.songs(stored.text) else {
            return lines(stored, custom);
        };
        let found = Found::new(
            stored.source.clone(),
            stored.usage,
            all.clone(),
            self.length,
        );
        if !found.is_usable() {
            return lines(stored, custom);
        }
        let mut lost = Vec::new();
        for (field, values) in &found.songs.shared {
            let of_all = now.as_ref().map(|now| &now.songs.shared);
            let of_all = [Some(self.shown), of_all].into_iter().flatten();
            let mut of_all = of_all.filter_map(|values| values.get(field));
            let is_typed = self.typed.0.contains_key(field);
            if !is_typed && !of_all.any(|own| says(own, *field, values)) {
                lost.push(line(None, *field, values, custom));
            }
        }
        // A list that did not count can only be compared with the new one.
        let is_new = lists.before.is_empty();
        let (base, counting) = if is_new {
            (after, now)
        } else {
            (&lists.before, first)
        };
        let same = same_as(base, counting.as_ref(), &found);
        let songs = (1..).zip(&found.songs.songs).enumerate();
        for (place, (number, song)) in songs {
            let Some(was) = same.iter().position(|same| *same == Some(place)) else {
                lost.extend(found.lines(number, song, custom));
                continue;
            };
            let mut songs = self.songs.iter();
            let now = songs.position(|song| song.place_before() == Some(was));
            // The user has taken a song out that is not there any more.
            if let Some(now) = if is_new { Some(was) } else { now } {
                lost.extend(self.lost_of_song((&found, place), lists, (&base[was], now)));
            }
        }
        let beyond = (1..).zip(&all.songs).skip(found.songs.songs.len());
        lost.extend(beyond.flat_map(|(number, song)| found.lines(number, song, custom)));
        let unknown = unknown_in(&found.source, stored.text).into_iter();
        lost.extend(unknown.filter(|line| !lists.unknown.contains(line)));
        lost.extend(others);
        lost
    }

    /// The same for the song at a place in the list, which `was` this one in the list that counts and is
    /// the one at the place `now` after the save.
    fn lost_of_song(
        &self,
        (found, place): (&Found, usize),
        lists: &Lists,
        (was, now): (&Listed, usize),
    ) -> Vec<String> {
        let custom = self.before.0.custom;
        let song = &found.songs.songs[place];
        let missing = |number, known: &Fields, typed: Option<&Fields>| {
            let values = song.values.iter().filter(|(field, _)| !is_count(**field));
            let values = values.filter(|(field, values)| {
                let has = |known: &Vec<String>| says(known, **field, values);
                !typed.is_some_and(|typed| typed.contains_key(field))
                    && !known.get(field).is_some_and(has)
            });
            let lines = values.map(|(field, values)| line(Some(number), *field, values, custom));
            lines.collect::<Vec<_>>()
        };
        let (Some(listed), Some(counting)) = (lists.after.get(now), &lists.now) else {
            // The file is one song again. What was seen of this one goes as the user wants it.
            let seen = was.values(&Kept::default(), self.shown);
            return missing(was.number, &seen, None);
        };
        let number = listed.number;
        // What the user has typed is in the place of what was seen before, which a list that did not
        // count is not.
        let is_seen = !lists.before.is_empty();
        let typed = self.typed.1.get(&number).filter(|_| is_seen);
        let mut lost = Vec::new();
        let start = counting.songs.songs[now].start;
        let placed = self.songs.get(now).filter(|_| is_seen);
        let moves = placed.is_some_and(|song| song.start.time() != was.part.start);
        if !moves && !found.source.fits(place, song.start, start) {
            let name = tr_in!("place in a file", "Start");
            lost.push(format!(
                "{number}. {name}: {}",
                place_text(song.start.time())
            ));
        }
        let known = listed.values(&lists.kept[now], self.shown);
        lost.extend(missing(number, &known, typed));
        lost
    }
}

impl Source {
    /// Whether the song at this place in a list has the `start` that the list would have for the
    /// `exact` one. Helium cuts the length of each song before it to whole seconds.
    fn fits(&self, place: usize, start: Position, exact: Position) -> bool {
        if !matches!(self, Self::Helium(_)) {
            return start.frame() == exact.frame();
        }
        let (start, exact) = (start.time(), exact.time());
        let cut = Duration::from_secs(u64::try_from(place.max(1)).unwrap_or(1));
        start.saturating_sub(exact) <= Duration::from_millis(500)
            && exact.saturating_sub(start) < cut
    }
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
