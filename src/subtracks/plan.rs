//! What a save makes of the songs in a recording: what is written where they are listed, and what
//! only the library can have.

use std::{collections::BTreeMap, time::Duration};

use super::{
    Beside, Found, KeptSong, Key, Listed, Placed, Songs, Source, chapters, find, helium, of_songs,
    same_songs, sheet,
};
use crate::tags::{Field, Fields, InFile, Kept, KeptChanges, KeptValue, SEPARATOR, Tags};

/// The values that songs are to have, by their number. A song without values for a field follows its
/// file there again, unless it is to [have none](is_none).
pub type SongEdits = BTreeMap<u32, Fields>;

/// Whether these values of an edit, which are one empty text, are for a song that is to have no value
/// although its file has one.
#[must_use]
pub fn is_none(values: &[String]) -> bool {
    matches!(values, [value] if value.is_empty())
}

/// Add edits to others, which they replace where both are for the same field of a song.
fn add_edits(all: &mut SongEdits, edits: &SongEdits) {
    for (song, edits) in edits {
        all.entry(*song).or_default().extend(edits.clone());
    }
}

/// What lists in the tags of a file still lack if only the list that counts could be saved.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Late {
    /// The values that the songs are to have in them.
    pub(crate) edits: SongEdits,
    /// The lists as they are without these values.
    lists: Vec<(Source, Songs)>,
}

impl Late {
    /// Whether no list lacks anything.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lists.is_empty()
    }

    /// What the other lists with these `keys` lack, until they have all that is listed for each song
    /// `before` the save, and these edits.
    pub(crate) fn all(
        file: InFile<'_>,
        length: Duration,
        (before, edits): (&[Listed], &SongEdits),
        keys: &[&Key],
    ) -> Self {
        let lists = find(file, None, length).skip(1);
        let lists = lists.filter(|found| found.source.key().is_some_and(|key| keys.contains(&key)));
        let songs = before.iter().map(|song| (song.number, song.own.clone()));
        let mut all = Self {
            edits: songs.collect(),
            lists: lists.map(|found| (found.source, found.songs)).collect(),
        };
        add_edits(&mut all.edits, edits);
        all
    }

    /// The same lists with other edits that they lack.
    pub(crate) fn with(&self, edits: SongEdits) -> Self {
        let lists = self.lists.clone();
        Self { edits, lists }
    }

    /// Whether this is one of the lists, and nobody has changed it since.
    fn has(&self, found: &Found) -> bool {
        let mut lists = self.lists.iter();
        lists.any(|(source, songs)| *source == found.source && *songs == found.songs)
    }
}

/// Where the songs of a recording are listed, and the text that this has with other values.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rewritten {
    /// The sheet or tag that lists them.
    pub source: Source,
    /// What it has now.
    pub before: String,
    /// What it is to have.
    pub after: String,
    /// Chapters span several comments, frames or atoms instead of one text.
    pub(crate) chapters: Option<chapters::Change>,
}

impl Rewritten {
    /// Give songs other values. Returns nothing if the recording has no songs. What the sheet or
    /// tag has no place for is not in the text. One that a save leaves alone stays as it is.
    #[must_use]
    pub fn new(
        file: InFile<'_>,
        beside: Option<&Beside>,
        length: Duration,
        edits: &SongEdits,
    ) -> Option<Self> {
        let found = find(file, beside, length).next()?;
        let none = SongEdits::new();
        let edits = if found.usage.writes() { edits } else { &none };
        Self::of(found.source, file.tags, beside, edits)
    }

    /// Give the songs these values in the other lists that a recording has in its tags as well, so
    /// that every program finds the same. Lists of other songs stay as they are, and so do those in
    /// tags that the settings keep a save from. Those that are `late` get what they lack too. Also
    /// returns what they all lack if the save gets no further than the list that counts.
    pub(crate) fn others(
        file: InFile<'_>,
        beside: Option<&Beside>,
        length: Duration,
        edits: &SongEdits,
        late: &Late,
    ) -> (Vec<Self>, Late) {
        let mut lists = find(file, beside, length);
        let Some(first) = lists.next() else {
            return Default::default();
        };
        let (mut others, mut lacking) = (Vec::new(), late.clone());
        add_edits(&mut lacking.edits, edits);
        lacking.lists.clear();
        for found in lists.filter(|other| other.usage.writes()) {
            let edits = if late.has(&found) {
                &lacking.edits
            } else if first.agrees(&found) {
                edits
            } else {
                continue;
            };
            let new = Self::of(found.source.clone(), file.tags, beside, edits);
            if let Some(new) = new.filter(Self::changes) {
                others.push(new);
                lacking.lists.push((found.source, found.songs));
            }
        }
        (others, lacking)
    }

    fn of(source: Source, tags: &Tags, beside: Option<&Beside>, edits: &SongEdits) -> Option<Self> {
        if let Source::Chapters(kind) = source {
            return Some(Self {
                source,
                before: String::new(),
                after: String::new(),
                chapters: chapters::Change::new(kind, tags, edits),
            });
        }
        let before = source.text(tags, beside)?.to_owned();
        let after = match source {
            Source::Beside | Source::Sheet(_) => sheet::edit(&before, edits),
            Source::Helium(_) => helium::edit(&before, edits),
            Source::Chapters(_) => unreachable!(),
        };
        Some(Self {
            source,
            before,
            after,
            chapters: None,
        })
    }

    /// The text of a sheet with these values for the sheet beside a recording with this `name`.
    pub(crate) fn as_sheet(&self, edits: &SongEdits, name: &str) -> String {
        sheet::name_file(&sheet::edit(&self.before, edits), name)
    }

    /// Whether there is anything to write.
    #[must_use]
    pub fn changes(&self) -> bool {
        self.chapters.is_some() || self.before != self.after
    }
}

impl Source {
    /// The text that lists the songs.
    pub(crate) fn text<'a>(&self, tags: &'a Tags, beside: Option<&'a Beside>) -> Option<&'a str> {
        match self {
            Self::Chapters(_) => None,
            Self::Beside => beside?.text.as_deref(),
            Self::Sheet(key) | Self::Helium(key) => {
                let (_, items) = tags.get(key.location)?;
                let (_, values) = items.iter().find(|(name, _)| *name == &*key.name)?;
                values.first().copied()
            }
        }
    }

    /// The kind of metadata that has it, if it is not the sheet beside the file.
    pub(crate) fn key(&self) -> Option<&Key> {
        match self {
            Self::Beside | Self::Chapters(_) => None,
            Self::Sheet(key) | Self::Helium(key) => Some(key),
        }
    }

    pub(crate) fn location(&self) -> Option<crate::tags::Location> {
        match self {
            Self::Chapters(kind) => Some(kind.location()),
            _ => self.key().map(|key| key.location),
        }
    }

    /// Whether it has a place for a field of a song.
    pub(crate) fn has_place(&self, field: Field) -> bool {
        match self {
            Self::Beside | Self::Sheet(_) => sheet::has_place(field),
            Self::Helium(_) => helium::has_place(field),
            Self::Chapters(kind) => kind.has_place(field),
        }
    }

    /// Why it does not hold a value of a song as it is, if so.
    #[must_use]
    pub fn misfit(&self, field: Field, value: &str) -> Option<&'static str> {
        match self {
            Self::Beside | Self::Sheet(_) => sheet::misfit(field, value),
            Self::Helium(_) => helium::misfit(field, value),
            Self::Chapters(kind) => kind.misfit(field, value),
        }
    }
}

/// What the library keeps for the songs of a recording around a save.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KeptSongs {
    /// Before it.
    pub before: Vec<KeptSong>,
    /// While the sheet or file can still have either its old values or the new ones.
    pub during: Vec<KeptSong>,
    /// Once that has the new ones.
    pub after: Vec<KeptSong>,
}

impl KeptSongs {
    /// Whether the library changes.
    #[must_use]
    pub fn changes(&self) -> bool {
        self.before != self.after
    }
}

/// Whether two lists of values are the same text. A sheet has a line for all values of a field.
pub(super) fn same_text(one: &[String], other: &[String]) -> bool {
    one == other || one.join(SEPARATOR) == other.join(SEPARATOR)
}

/// What the library is to keep for the songs of a recording, given how they were listed `before` a
/// save and how they are `after` it, and what it has `kept` so far. It keeps what is not in the
/// list. That can be what the user typed or what it had before.
#[must_use]
pub fn kept_after(
    before: &[Listed],
    after: &[Listed],
    kept: &[KeptSong],
    edits: &SongEdits,
) -> KeptSongs {
    let identities = |songs: &[Listed]| songs.iter().map(|song| song.part).collect::<Vec<_>>();
    // The app never moves songs, and a new title does not make a song another one.
    let places = if identities(before) == identities(after) {
        (0..before.len()).map(Some).collect()
    } else {
        let [before, after] = [before, after].map(|songs| songs.iter().map(Listed::identity));
        same_songs(&before.collect::<Vec<_>>(), &after.collect::<Vec<_>>())
    };
    let (each, others) = of_songs(kept, before);
    let none = Fields::new();
    let songs = before.iter().zip(each).zip(places);
    let songs = songs.map(|((song, known), place)| {
        let now = place.map(|place| &after[place]);
        let in_list = |field| now.map_or(&[][..], |song| song.own(field));
        let edits = edits.get(&song.number).unwrap_or(&none);
        let changes = kept_song(song, &known, edits, in_list);
        let song = now.unwrap_or(song);
        around(known, changes).map(|kept| KeptSong {
            part: song.part,
            title: song.identity().title.to_owned(),
            kept,
        })
    });
    let all: Vec<_> = songs.collect();
    let [during, after] = [0, 1].map(|state| {
        let songs = all.iter().map(|states| &states[state]).chain(&others);
        let songs = songs.filter(|song| !song.kept.is_empty()).cloned();
        let mut songs: Vec<_> = songs.collect();
        songs.sort_by_key(|song| song.part.start);
        songs
    });
    KeptSongs {
        before: kept.to_vec(),
        during,
        after,
    }
}

/// What the library is to keep for the `songs` of a new list, which are listed like this `after` a
/// save, given how they were listed `before` it and what it has `kept` so far. The `file` has these
/// values for the whole recording. If there are no songs any more, the library keeps everything, as
/// the user can take the list out of the trash.
#[must_use]
pub(crate) fn kept_in_new(
    [before, after]: [&[Listed]; 2],
    songs: &[Placed],
    kept: &[KeptSong],
    (edits, file): (&SongEdits, &Fields),
) -> KeptSongs {
    if after.is_empty() {
        let [before, during, after] = [(); 3].map(|()| kept.to_vec());
        return KeptSongs {
            before,
            during,
            after,
        };
    }
    let (known, others) = of_songs(kept, before);
    let none = Fields::new();
    let all = songs;
    let songs = songs.iter().zip(after).map(|(placed, now)| {
        let was = placed.place_before();
        let known = was.and_then(|was| known.get(was)).cloned();
        let known = known.unwrap_or_default();
        let song = was.and_then(|was| before.get(was)).unwrap_or(now);
        let edits = edits.get(&now.number).unwrap_or(&none);
        let mut changes = kept_song(song, &known, edits, |field| now.own(field));
        // The new list can have no place for something that the old one had.
        let listed = now.listed(file);
        for (field, values) in song.listed(file).into_iter().filter(|_| was.is_some()) {
            let own = song.own(field);
            let decided = edits.contains_key(&field) || known.values(field, own).is_some();
            let differs = !same_text(&values, listed.get(&field).map_or(&[], Vec::as_slice));
            if differs && !decided && carries(field, all, before) {
                let in_file = now.own(field).to_vec();
                changes.insert(field, Some(KeptValue { values, in_file }));
            }
        }
        around(known, changes).map(|kept| KeptSong {
            part: now.part,
            title: now.identity().title.to_owned(),
            kept,
        })
    });
    let songs: Vec<_> = songs.collect();
    // The file can have either list for a moment.
    let moved = kept.iter().filter(|old| {
        let mut now = songs.iter().map(|[during, _]| during);
        !others.contains(old) && !now.any(|now| now.part == old.part)
    });
    let [mut during, mut after] = [0, 1].map(|state| {
        let songs = songs.iter().map(|states| &states[state]).chain(&others);
        let songs = songs.filter(|song| !song.kept.is_empty()).cloned();
        songs.collect::<Vec<_>>()
    });
    during.extend(moved.cloned());
    for songs in [&mut during, &mut after] {
        songs.sort_by_key(|song| song.part.start);
    }
    KeptSongs {
        before: kept.to_vec(),
        during,
        after,
    }
}

/// Whether songs in a new list still have what they had for a field `before`. Other numbers can be
/// right once there are more songs or less.
pub(super) fn carries(field: Field, songs: &[Placed], before: &[Listed]) -> bool {
    let mut numbers = (1..).zip(songs);
    let same =
        songs.len() == before.len() && numbers.all(|(number, song)| song.was == Some(number));
    same || !matches!(field, Field::TrackNumber | Field::TrackTotal)
}

/// What the library has for a song while its list can still be the old one, and then.
fn around(known: Kept, changes: KeptChanges) -> [Kept; 2] {
    let (mut during, mut after) = (known.clone(), known);
    let new = changes.iter().filter(|(_, value)| value.is_some());
    during.apply(new.map(|(field, value)| (*field, value.clone())).collect());
    after.apply(changes);
    [during, after]
}

fn kept_song<'a>(
    song: &Listed,
    kept: &Kept,
    edits: &Fields,
    in_list: impl Fn(Field) -> &'a [String],
) -> KeptChanges {
    let value = |field, values: &[String]| {
        let in_list = in_list(field);
        if is_none(values) {
            return Some(KeptValue {
                values: Vec::new(),
                in_file: in_list.to_vec(),
            });
        }
        // Without a value of its own, it has that of its file.
        let differs = !same_text(values, in_list);
        differs.then(|| KeptValue {
            values: values.to_vec(),
            in_file: in_list.to_vec(),
        })
    };
    let edited = edits
        .iter()
        .map(|(&field, values)| (field, value(field, values)));
    let known = kept.iter().filter(|(field, _)| !edits.contains_key(field));
    let known = known.filter_map(|(field, known)| {
        // One that does not count, as another program has changed the list since, stays as it is.
        let values = kept.values(field, song.own(field))?;
        let is_empty = known.values.is_empty() && known.in_file.is_empty();
        (!is_empty).then(|| (field, value(field, values)))
    });
    edited.chain(known).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        subtracks::list,
        tags::{Items, Location, TagKind},
    };

    const HOUR: Duration = Duration::from_hours(1);

    const SHEET: &str = "FILE \"a.wav\" WAVE\n\
        TRACK 01 AUDIO\nTITLE \"Tidewater\"\nPERFORMER \"Nora Vale\"\nINDEX 01 00:00:00\n\
        TRACK 02 AUDIO\nTITLE \"Slow Signal\"\nINDEX 01 05:00:00\n";

    fn beside(text: &str) -> Beside {
        Beside::planned(text)
    }

    fn texts(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    fn edits(edits: &[(u32, Field, &[&str])]) -> SongEdits {
        let mut all = SongEdits::new();
        for (number, field, values) in edits {
            let song = all.entry(*number).or_default();
            song.insert(*field, texts(values));
        }
        all
    }

    /// What the library keeps after these edits of a sheet, as a text for each song.
    fn save(sheet: &str, kept: &[KeptSong], edits: &SongEdits) -> (String, Vec<KeptSong>) {
        let tags = Tags::default();
        let before = beside(sheet);
        let rewritten = Rewritten::new(InFile::plain(&tags), Some(&before), HOUR, edits).unwrap();
        let after = beside(&rewritten.after);
        let [before, now] =
            [&before, &after].map(|sheet| list(InFile::plain(&tags), Some(sheet), HOUR));
        let kept = kept_after(&before, &now, kept, edits);
        (rewritten.after, kept.after)
    }

    fn shown(kept: &[KeptSong]) -> Vec<String> {
        let songs = kept.iter().map(|song| {
            let values = song.kept.iter().map(|(field, value)| {
                let [values, in_file] = [&value.values, &value.in_file].map(|v| v.join("; "));
                format!("{}={values} ({in_file})", field.key())
            });
            let values: Vec<_> = values.collect();
            format!("{}: {}", song.title, values.join(", "))
        });
        songs.collect()
    }

    #[test]
    fn the_library_keeps_what_a_sheet_has_no_place_for() {
        let first = edits(&[
            (1, Field::Title, &["Night \"Tide\""]),
            (1, Field::Mood, &["Calm"]),
            (1, Field::Genre, &["Folk", "Jazz"]),
            (2, Field::Artist, &["Ada Fern"]),
            (2, Field::TrackNumber, &["12"]),
        ]);
        let (sheet, kept) = save(SHEET, &[], &first);
        assert!(sheet.contains("TITLE \"Night 'Tide'\""), "{sheet}");
        assert!(sheet.contains("REM GENRE \"Folk; Jazz\""), "{sheet}");
        assert_eq!(
            shown(&kept),
            [
                "Night 'Tide': title=Night \"Tide\" (Night 'Tide'), mood=Calm ()",
                "Slow Signal: track-number=12 (2)",
            ]
        );

        // Other edits leave them alone, and find them after a new title.
        let second = edits(&[(1, Field::Title, &["Tide"]), (2, Field::Title, &["Pier"])]);
        let (sheet, kept) = save(&sheet, &kept, &second);
        assert_eq!(
            shown(&kept),
            ["Tide: mood=Calm ()", "Pier: track-number=12 (2)"]
        );

        // An empty cell follows the file again, or the list where that has a value all the same.
        let third = edits(&[
            (1, Field::Mood, &[]),
            (1, Field::Artist, &[]),
            (2, Field::TrackNumber, &["2"]),
        ]);
        let (sheet, kept) = save(&sheet, &kept, &third);
        assert!(!sheet.contains("Nora Vale"), "{sheet}");
        assert_eq!(kept, []);
    }

    #[test]
    fn values_for_songs_that_are_gone_and_empty_ones_stay() {
        let song = |title: &str, field, value: KeptValue| KeptSong {
            part: list(InFile::plain(&Tags::default()), Some(&beside(SHEET)), HOUR)[1].part,
            title: title.to_owned(),
            kept: [(field, value)].into_iter().collect(),
        };
        let mood = KeptValue {
            values: texts(&["Calm"]),
            in_file: Vec::new(),
        };
        let mut gone = song("Gone", Field::Mood, mood);
        gone.part.start = Duration::from_mins(50);
        gone.part.end = Some(Duration::from_mins(55));
        let kept = [
            song("Slow Signal", Field::Genre, KeptValue::default()),
            gone,
        ];
        let title = edits(&[(2, Field::Title, &["Pier"])]);
        let (_, kept) = save(SHEET, &kept, &title);
        assert_eq!(shown(&kept), ["Pier: genre= ()", "Gone: mood=Calm ()"]);
        let genre = edits(&[(2, Field::Genre, &[])]);
        let (_, kept) = save(SHEET, &kept, &genre);
        assert_eq!(shown(&kept), ["Gone: mood=Calm ()"]);
    }

    #[test]
    fn titles_can_trade_places() {
        let mood = edits(&[(1, Field::Mood, &["Calm"]), (2, Field::Mood, &["Loud"])]);
        let (sheet, kept) = save(SHEET, &[], &mood);
        let titles = edits(&[
            (1, Field::Title, &["Slow Signal"]),
            (2, Field::Title, &["Tidewater"]),
        ]);
        let (_, kept) = save(&sheet, &kept, &titles);
        assert_eq!(
            shown(&kept),
            ["Slow Signal: mood=Calm ()", "Tidewater: mood=Loud ()"]
        );
    }

    #[test]
    fn a_reason_goes_with_everything_that_does_not_fit() {
        let key = |location, name: &str| super::super::Key {
            location,
            name: name.into(),
        };
        let helium = "<Track><Title>A</Title><BPM>0</BPM><SongLength>10</SongLength></Track>\
            <Track><Title>B</Title><SongLength>10</SongLength></Track>";
        let items = Items::from_iter([("H2_SUBTRACKS", helium), ("CUESHEET", SHEET)]);
        let tags: Tags = [(TagKind::Vorbis, items)].into_iter().collect();
        for source in [
            Source::Sheet(key(Location::Vorbis, "CUESHEET")),
            Source::Helium(key(Location::Vorbis, "H2_SUBTRACKS")),
        ] {
            let text = source.text(&tags, None).unwrap();
            let list = |text: &str| {
                let found = match source {
                    Source::Helium(_) => helium::read(text),
                    _ => super::super::Sheet::new(text).ok().map(|sheet| sheet.songs),
                };
                found.unwrap().songs
            };
            for (field, value) in [
                (Field::Title, "New"),
                (Field::Title, "Two\nlines"),
                (Field::Title, "A \"quoted\" one"),
                (Field::Artist, "A & B <C>"),
                (Field::Bpm, "121"),
                (Field::Bpm, "121.5"),
                (Field::Bpm, "0"),
                (Field::RecordingDate, "2009"),
                (Field::RecordingDate, "2009-05-01"),
                (Field::ReleaseDate, "2009-05-01"),
                (Field::DiscNumber, "2"),
                (Field::TrackNumber, "2"),
                (Field::Mood, "Calm"),
                (Field::ReplayGainTrackGain, "-1.00 dB"),
                (Field::Rating, "4"),
            ] {
                let edits = edits(&[(1, field, &[value])]);
                let after = match source {
                    Source::Helium(_) => helium::edit(text, &edits),
                    _ => sheet::edit(text, &edits),
                };
                let own = list(&after)[0].values.get(&field).cloned();
                let fits = own.unwrap_or_default() == [value];
                let misfit = source.misfit(field, value);
                assert_eq!(
                    misfit.is_none(),
                    fits,
                    "{source:?} {field:?} {value} {misfit:?}"
                );
            }
        }
    }
}
