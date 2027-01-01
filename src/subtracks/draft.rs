//! A list of songs that the user changes step by step before it is saved.

use std::{collections::BTreeSet, time::Duration};

use super::{Identity, KeptSong, Listed, Placed, Position, SongEdits, Songs, of_songs, same_songs};
use crate::{
    player::Part,
    tags::{Field, Fields, Kept, SEPARATOR},
    tr, tr_mark, translation,
};

/// The shortest song that a border can leave.
const SHORTEST: Duration = Duration::from_millis(100);
const TOO_NEAR: &str = tr_mark!("A subtrack has to last a tenth of a second");
const NOT_IN_ORDER: &str =
    tr_mark!("Each subtrack has to start after the one before it, and before the end");
const FIRST: &str = tr_mark!("There is no subtrack before the first one");
/// The most songs that a recording can be divided into. CUE sheets have two digits for the number.
pub const MOST: usize = 99;
const TOO_MANY: &str = tr_mark!("A CUE sheet has room for 99 subtracks");

/// One of the songs in a [`Draft`].
#[derive(Clone, Debug, Eq, PartialEq)]
struct Drafted {
    placed: Placed,
    /// The values that it is to have in place of those that are stored.
    edits: Fields,
}

impl Drafted {
    fn new(start: Position) -> Self {
        Self {
            placed: Placed { was: None, start },
            edits: Fields::new(),
        }
    }
}

/// The songs that a recording is to have.
#[derive(Clone, Debug)]
pub struct Draft {
    length: Duration,
    listed: Vec<Listed>,
    /// What only the library has for them.
    kept: Vec<Kept>,
    songs: Vec<Drafted>,
    undo: Vec<Vec<Drafted>>,
    redo: Vec<Vec<Drafted>>,
}

impl Draft {
    /// Start with the songs that a recording of this length has, for which the library has what is
    /// `kept`. One without any starts as one song.
    #[must_use]
    pub fn new(
        listed: Vec<Listed>,
        starts: &[Position],
        length: Duration,
        kept: &[KeptSong],
    ) -> Self {
        let songs = (1..).zip(starts).map(|(number, &start)| Drafted {
            placed: Placed {
                was: Some(number),
                start,
            },
            edits: Fields::new(),
        });
        let mut songs: Vec<_> = songs.collect();
        if songs.is_empty() {
            songs.push(Drafted::new(Position::START));
        }
        Self {
            length,
            kept: of_songs(kept, &listed).0,
            listed,
            songs,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// The number of songs, which is 1 for a recording that is not divided.
    #[must_use]
    pub fn count(&self) -> usize {
        self.songs.len()
    }

    /// The length of the recording.
    #[must_use]
    pub const fn length(&self) -> Duration {
        self.length
    }

    /// Where the song at a place in the list starts.
    ///
    /// # Panics
    ///
    /// Panics if there is none, as the other functions that take a place do.
    #[must_use]
    pub fn start(&self, place: usize) -> Position {
        self.songs[place].placed.start
    }

    /// Where it ends.
    #[must_use]
    pub fn end(&self, place: usize) -> Duration {
        let next = self.songs.get(place + 1);
        next.map_or(self.length, |next| next.placed.start.time())
    }

    /// Which song of the stored list it is, by its place in there.
    #[must_use]
    pub fn was(&self, place: usize) -> Option<usize> {
        self.songs[place].placed.place_before()
    }

    /// The text that it has for a field by itself, or nothing if it has that of the recording.
    #[must_use]
    pub fn text(&self, place: usize, field: Field) -> String {
        let edited = self.songs[place].edits.get(&field);
        let stored = || {
            let was = self.was(place)?;
            let own = self.listed[was].own(field);
            Some(self.kept[was].values(field, own).unwrap_or(own))
        };
        let values = edited.map(Vec::as_slice).or_else(stored);
        values.unwrap_or_default().join(SEPARATOR)
    }

    /// Whether the library has it empty, although the recording has a value for all of its songs.
    #[must_use]
    pub fn stays_empty(&self, place: usize, field: Field) -> bool {
        let kept = || {
            let was = self.was(place)?;
            self.kept[was].values(field, self.listed[was].own(field))
        };
        !self.songs[place].edits.contains_key(&field) && kept().is_some_and(<[_]>::is_empty)
    }

    /// The song that is heard at a time.
    #[must_use]
    pub fn at(&self, time: Duration) -> Option<usize> {
        let starts = |song: &Drafted| song.placed.start.time() <= time;
        self.songs.partition_point(starts).checked_sub(1)
    }

    /// Have a song start here, and return its place.
    ///
    /// # Errors
    ///
    /// Returns why that cannot be.
    pub fn split(&mut self, at: Position) -> Result<usize, &'static str> {
        let place = self.at(at.time()).map_or(0, |song| song + 1);
        let before = place.checked_sub(1).map(|song| self.start(song).time());
        let after = match self.songs.get(place) {
            Some(song) => song.placed.start.time(),
            None => self.length,
        };
        fits(before, at.time(), after)?;
        if self.songs.len() >= MOST {
            return Err(translation::find(TOO_MANY));
        }
        self.change(|songs| songs.insert(place, Drafted::new(at)));
        Ok(place)
    }

    /// Have the song before this one go on through it.
    ///
    /// # Errors
    ///
    /// Returns why that cannot be.
    pub fn join(&mut self, place: usize) -> Result<(), &'static str> {
        if place == 0 {
            return Err(translation::find(FIRST));
        }
        self.change(|songs| drop(songs.remove(place)));
        Ok(())
    }

    /// Have a song start here, up to which the one before it goes on.
    ///
    /// # Errors
    ///
    /// Returns why that cannot be.
    pub fn set_start(&mut self, place: usize, at: Position) -> Result<(), &'static str> {
        let before = place.checked_sub(1).map(|song| self.start(song).time());
        fits(before, at.time(), self.end(place))?;
        self.change(|songs| songs[place].placed.start = at);
        Ok(())
    }

    /// Have songs start elsewhere and give them texts for a field, all in one step. An empty text
    /// is that of the recording.
    ///
    /// # Errors
    ///
    /// Returns why the starts cannot be these. Nothing changes then.
    pub fn edit(
        &mut self,
        starts: &[(usize, Position)],
        texts: &[(usize, Field, String)],
    ) -> Result<(), &'static str> {
        let mut songs = self.songs.clone();
        for &(place, at) in starts {
            songs[place].placed.start = at;
        }
        let mut times = songs.iter().map(|song| song.placed.start.time());
        if !times.clone().is_sorted() || times.any(|time| time > self.length) {
            return Err(translation::find(NOT_IN_ORDER));
        }
        let times = songs.iter().map(|song| song.placed.start.time());
        let ends = times.clone().skip(1).chain([self.length]);
        for (start, end) in times.zip(ends) {
            fits(None, start, end)?;
        }
        for (place, field, text) in texts {
            let text = Some(text).filter(|text| !text.is_empty());
            let values = text.cloned().into_iter().collect();
            songs[*place].edits.insert(*field, values);
        }
        self.change(|now| *now = songs);
        Ok(())
    }

    /// The place nearest to this one at which a song can start without changing the others.
    #[must_use]
    pub fn nearest(&self, place: usize, at: Duration) -> Duration {
        let before = place.checked_sub(1).map(|song| self.start(song).time());
        let first = before.map_or(Duration::ZERO, |before| before + SHORTEST);
        let last = self.end(place).saturating_sub(SHORTEST);
        at.min(last).max(first)
    }

    /// Divide the recording into this many songs of the same length. Those that there are already keep
    /// their names, from the first one on.
    ///
    /// # Errors
    ///
    /// Returns why that cannot be.
    pub fn divide(&mut self, count: usize) -> Result<(), &'static str> {
        if count > MOST {
            return Err(translation::find(TOO_MANY));
        }
        let number = u32::try_from(count).unwrap_or(u32::MAX).max(1);
        if self.length / number < SHORTEST {
            return Err(translation::find(TOO_NEAR));
        }
        let length = self.length.as_millis();
        self.change(|songs| {
            songs.resize_with(count.max(1), || Drafted::new(Position::START));
            for (before, song) in (0..).zip(songs) {
                let start = length * before / u128::from(number);
                song.placed.start = Position::millis(u64::try_from(start).unwrap_or(0));
            }
        });
        Ok(())
    }

    /// Take the songs of another list, such as a sheet from somewhere else, for a recording by this
    /// artist. Those that are the same as here keep everything that it says nothing about.
    ///
    /// # Errors
    ///
    /// Returns why that cannot be.
    pub fn take(&mut self, new: &Songs, artist: &str) -> Result<(), &'static str> {
        let songs: Vec<_> = new.songs.iter().collect();
        let within = songs.iter().filter(|song| song.start.time() < self.length);
        let count = within.count();
        if count < 2 {
            return Err(tr!(
                // Translators: “It” is the CUE sheet being imported.
                "It has no two subtracks before the end of this file"
            ));
        }
        if count > MOST {
            return Err(translation::find(TOO_MANY));
        }
        let songs = &songs[..count];
        let ends = songs[1..].iter().map(|song| Some(song.start.time()));
        let titles = songs
            .iter()
            .map(|song| song.values.get(&Field::Title).map_or("", |title| &title[0]));
        let now = songs.iter().zip(ends.chain([None])).zip(titles);
        let now = now.map(|((song, end), title)| Identity {
            title,
            part: Part {
                start: song.start.time(),
                end,
            },
        });
        let before: Vec<_> = self.listed.iter().map(Listed::identity).collect();
        let same = same_songs(&before, &now.collect::<Vec<_>>());
        let mut was = vec![None; count];
        for (number, place) in (1..).zip(same) {
            if let Some(place) = place {
                was[place] = Some(number);
            }
        }
        // The performer of a sheet is that of each song without one of its own.
        let of_all = new.shared.get(&Field::AlbumArtist);
        let of_all = of_all.filter(|of_all| of_all.join(SEPARATOR) != artist);
        let fields = songs.iter().flat_map(|song| song.values.keys());
        let fields: BTreeSet<_> = fields.copied().collect();
        let songs = songs.iter().zip(was).map(|(song, was)| {
            // A song without a value for something that others have there has none.
            let fields = fields.iter().filter(|_| was.is_some());
            let mut edits: Fields = fields.map(|field| (*field, Vec::new())).collect();
            edits.extend(of_all.map(|of_all| (Field::Artist, of_all.clone())));
            edits.extend(song.values.clone());
            // Its number is its place in the new list.
            edits.remove(&Field::TrackNumber);
            Drafted {
                placed: Placed {
                    was,
                    start: song.start,
                },
                edits,
            }
        });
        let songs = songs.collect();
        self.change(|old| *old = songs);
        Ok(())
    }

    /// Take the last change back, and return whether there was one.
    pub fn undo(&mut self) -> bool {
        let Some(songs) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.songs, songs));
        true
    }

    /// Make the change again that was taken back last.
    pub fn redo(&mut self) -> bool {
        let Some(songs) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(&mut self.songs, songs));
        true
    }

    /// Whether there is something to take back, and something to make again.
    #[must_use]
    pub fn steps(&self) -> [bool; 2] {
        [&self.undo, &self.redo].map(|steps| !steps.is_empty())
    }

    /// Whether anything is another way than it is stored.
    #[must_use]
    pub fn is_changed(&self) -> bool {
        let first = self.undo.first();
        first.is_some_and(|first| *first != self.songs)
    }

    /// The songs of the new list. There are none if the recording is not divided.
    #[must_use]
    pub fn placed(&self) -> Vec<Placed> {
        let songs = self.songs.iter().map(|song| song.placed);
        songs.filter(|_| self.songs.len() > 1).collect()
    }

    /// The values that they get, by their number in the new list.
    #[must_use]
    pub fn edits(&self) -> SongEdits {
        let songs = (1..).zip(&self.songs);
        let songs = songs.filter(|(_, song)| !song.edits.is_empty());
        songs
            .map(|(number, song)| (number, song.edits.clone()))
            .collect()
    }

    fn change(&mut self, change: impl FnOnce(&mut Vec<Drafted>)) {
        let before = self.songs.clone();
        change(&mut self.songs);
        if before != self.songs {
            self.undo.push(before);
            self.redo.clear();
        }
    }
}

/// Whether a border between these ones leaves songs of some length.
fn fits(before: Option<Duration>, at: Duration, after: Duration) -> Result<(), &'static str> {
    let is_near = |start: Duration, end: Duration| end.saturating_sub(start) < SHORTEST;
    if before.is_some_and(|before| is_near(before, at)) || is_near(at, after) {
        return Err(translation::find(TOO_NEAR));
    }
    Ok(())
}

/// A place as the user sees it, such as `5:12.480`.
#[must_use]
pub fn place_text(at: Duration) -> String {
    let millis = (at + Duration::from_micros(500)).as_millis();
    let (seconds, millis) = (millis / 1000, millis % 1000);
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}.{millis:03}")
    } else {
        format!("{minutes}:{seconds:02}.{millis:03}")
    }
}

/// Read a place that the user has typed: seconds, minutes and seconds, or those with hours, each with
/// up to three decimals.
#[must_use]
pub fn read_place(text: &str) -> Option<Position> {
    let text = text.trim().replace(',', ".");
    let (whole, decimals) = text.split_once('.').unwrap_or((&text, ""));
    let is_number = |text: &str| text.bytes().all(|digit| digit.is_ascii_digit());
    if decimals.len() > 3 || !is_number(decimals) {
        return None;
    }
    let parts: Vec<_> = whole.split(':').collect();
    if parts.len() > 3 || parts.iter().any(|part| part.is_empty() || !is_number(part)) {
        return None;
    }
    let mut seconds = 0_u64;
    for (place, part) in parts.iter().enumerate() {
        let part: u64 = part.parse().ok()?;
        if place > 0 && part > 59 {
            return None;
        }
        seconds = seconds.checked_mul(60)?.checked_add(part)?;
    }
    let millis: u64 = format!("{decimals:0<3}").parse().ok()?;
    Some(Position::millis(
        seconds.checked_mul(1000)?.checked_add(millis)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        subtracks::{Beside, Sheet, find, list},
        tags::InFile,
        tags::{KeptValue, Tags},
    };

    const SHEET: &str = "FILE \"a.wav\" WAVE\n\
        TRACK 01 AUDIO\nTITLE \"Tidewater\"\nPERFORMER \"Nora Vale\"\nINDEX 01 00:00:00\n\
        TRACK 02 AUDIO\nTITLE \"Slow Signal\"\nREM GENRE Ambient\nINDEX 01 05:00:36\n\
        TRACK 03 AUDIO\nTITLE \"Pier\"\nINDEX 01 09:00:00\n";

    fn draft(sheet: &str) -> Draft {
        let length = Duration::from_mins(12);
        let beside = Beside::planned(sheet);
        let tags = Tags::default();
        let file = InFile::plain(&tags);
        let found = find(file, Some(&beside), length).next();
        let songs = found.map_or_else(Vec::new, |found| found.songs.songs);
        let starts: Vec<_> = songs.iter().map(|song| song.start).collect();
        Draft::new(list(file, Some(&beside), length), &starts, length, &[])
    }

    fn shown(draft: &Draft) -> Vec<String> {
        let songs = (0..draft.count()).map(|place| {
            let start = place_text(draft.start(place).time());
            format!("{start} {}", draft.text(place, Field::Title))
        });
        songs.map(|song| song.trim_end().to_owned()).collect()
    }

    fn at(text: &str) -> Position {
        read_place(text).unwrap()
    }

    #[test]
    fn a_song_can_be_without_the_artist_of_the_recording() {
        let Draft { length, listed, .. } = draft(SHEET);
        let starts = ["0:00", "5:00.480", "9:00"].map(at);
        let mut kept = Kept::default();
        kept.apply([(Field::Artist, Some(KeptValue::default()))].into());
        let song = KeptSong {
            part: listed[1].part,
            title: "Slow Signal".into(),
            kept,
        };
        let mut draft = Draft::new(listed, &starts, length, &[song]);
        let empty = |draft: &Draft| [0, 1, 2].map(|song| draft.stays_empty(song, Field::Artist));
        assert_eq!(empty(&draft), [false, true, false]);
        draft
            .edit(&[], &[(1, Field::Artist, "Kim".into())])
            .unwrap();
        assert_eq!(empty(&draft), [false; 3]);
    }

    #[test]
    fn a_recording_is_divided_step_by_step() {
        let mut draft = draft("");
        assert_eq!(shown(&draft), ["0:00.000"]);
        assert_eq!(draft.placed(), []);
        assert_eq!(draft.split(at("5:00")), Ok(1));
        assert_eq!(draft.split(at("2:30.5")), Ok(1));
        draft
            .edit(&[], &[(1, Field::Title, "Pier".into())])
            .unwrap();
        assert_eq!(shown(&draft), ["0:00.000", "2:30.500 Pier", "5:00.000"]);
        assert_eq!(draft.end(1), Duration::from_mins(5));
        assert_eq!(draft.end(2), Duration::from_mins(12));
        assert_eq!(draft.at(Duration::from_mins(4)), Some(1));
        assert_eq!(draft.edits().keys().collect::<Vec<_>>(), [&2]);
        assert_eq!(draft.set_start(1, at("3:00")), Ok(()));
        for wrong in ["0:00.099", "4:59.901", "6:00"] {
            assert_eq!(draft.set_start(1, at(wrong)), Err(TOO_NEAR), "{wrong}");
        }
        assert_eq!(draft.split(at("3:00")), Err(TOO_NEAR));
        assert_eq!(draft.split(at("11:59.95")), Err(TOO_NEAR));
        assert_eq!(draft.split(at("13:00")), Err(TOO_NEAR));
        let near = |time| place_text(draft.nearest(1, at(time).time()));
        assert_eq!(
            [near("0"), near("4"), near("9:00")],
            ["0:00.100", "0:04.000", "4:59.900"]
        );
        assert_eq!(draft.join(0), Err(FIRST));
        assert_eq!(draft.join(1), Ok(()));
        assert_eq!(shown(&draft), ["0:00.000", "5:00.000"]);
        for _ in 0..3 {
            assert!(draft.undo());
        }
        assert_eq!(shown(&draft), ["0:00.000", "2:30.500", "5:00.000"]);
        assert!(draft.redo());
        assert_eq!(draft.steps(), [true, true]);
        draft
            .edit(&[], &[(0, Field::Title, "Tidewater".into())])
            .unwrap();
        assert!(!draft.redo());
        while draft.undo() {}
        assert!(!draft.is_changed());
        assert_eq!(draft.count(), 1);
    }

    #[test]
    fn songs_that_stay_are_known_by_their_number() {
        let mut draft = draft(SHEET);
        let starts = [
            "0:00.000 Tidewater",
            "5:00.480 Slow Signal",
            "9:00.000 Pier",
        ];
        assert_eq!(shown(&draft), starts);
        draft.join(1).unwrap();
        draft.split(at("2:00")).unwrap();
        let was: Vec<_> = draft.placed().iter().map(|song| song.was).collect();
        assert_eq!(was, [Some(1), None, Some(3)]);
        assert_eq!(draft.was(2), Some(2));
        assert_eq!(draft.text(0, Field::Artist), "Nora Vale");
        draft
            .edit(&[], &[(0, Field::Artist, String::new())])
            .unwrap();
        assert_eq!(draft.text(0, Field::Artist), "");
        assert_eq!(
            draft.edits()[&1],
            Fields::from([(Field::Artist, Vec::new())])
        );
        draft.divide(4).unwrap();
        let expected = [
            "0:00.000 Tidewater",
            "3:00.000",
            "6:00.000 Pier",
            "9:00.000",
        ];
        assert_eq!(shown(&draft), expected);
        assert_eq!(draft.divide(100), Err(TOO_MANY));
    }

    #[test]
    fn another_sheet_takes_the_place_of_the_songs() {
        let mut draft = draft(SHEET);
        let other = "FILE \"b.wav\" WAVE\nTRACK 01 AUDIO\nTITLE \"Intro\"\nINDEX 01 00:00:00\n\
            TRACK 02 AUDIO\nTITLE \"Tidewater\"\nINDEX 01 00:20:00\n\
            TRACK 03 AUDIO\nTITLE \"Slow Signal\"\nPERFORMER \"Tom Reed\"\nINDEX 01 05:00:36\n\
            TRACK 04 AUDIO\nTITLE \"Too late\"\nINDEX 01 20:00:00\n";
        let other = Sheet::new(other).unwrap().songs;
        draft.take(&other, "").unwrap();
        let expected = [
            "0:00.000 Intro",
            "0:20.000 Tidewater",
            "5:00.480 Slow Signal",
        ];
        assert_eq!(shown(&draft), expected);
        let was: Vec<_> = draft.placed().iter().map(|song| song.was).collect();
        assert_eq!(was, [None, Some(1), Some(2)]);
        assert_eq!(
            draft.text(1, Field::Artist),
            "",
            "the sheet has artists, but none for this one"
        );
        assert_eq!(draft.text(2, Field::Artist), "Tom Reed");
        assert_eq!(draft.text(2, Field::Genre), "Ambient");
        assert!(!draft.edits()[&3].contains_key(&Field::Genre));
        let late = Songs {
            songs: other.songs[2..].to_vec(),
            ..other
        };
        assert!(draft.take(&late, "").is_err());
    }

    #[test]
    fn places_are_read_as_people_type_them() {
        for (text, millis) in [
            ("0", 0),
            ("5:12.480", 312_480),
            ("5:12,5", 312_500),
            ("312.48", 312_480),
            ("1:05:12", 3_912_000),
            (" 90:00 ", 5_400_000),
        ] {
            assert_eq!(read_place(text), Some(Position::millis(millis)), "{text}");
        }
        for text in [
            "", "5:", "5:60", "1:2:3:4", "5.1234", "-1", "1:60:00", "a", "1.2.3",
        ] {
            assert_eq!(read_place(text), None, "{text}");
        }
        for (millis, text) in [(312_480, "5:12.480"), (3_912_005, "1:05:12.005")] {
            assert_eq!(place_text(Duration::from_millis(millis)), text);
        }
    }
}
