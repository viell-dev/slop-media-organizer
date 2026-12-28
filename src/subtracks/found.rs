//! Which songs a recording has, from everything that says so.

use std::time::Duration;

use super::{Beside, ChapterKind, Sheet, Songs, chapters, read_helium};
use crate::tags::{Format, Location, Tags};

/// The keys of a CUE sheet within the tags. Players look for the first one that a file has.
const SHEETS: [(Location, &str); 5] = [
    (Location::Vorbis, "CUESHEET"),
    (Location::Ape, "CUESHEET"),
    (Location::Id3, "TXXX:CUESHEET"),
    (Location::Mp4, "----:com.apple.iTunes:CUESHEET"),
    (Location::Asf, "CUESHEET"),
];

/// The keys of Helium's field.
const HELIUM: [(Location, &str); 6] = [
    (Location::Id3, "TXXX:#Helium2 MixTag"),
    (Location::Vorbis, "H2_SUBTRACKS"),
    (Location::Ape, "H2_Subtracks"),
    (Location::Mp4, "sutr"),
    (Location::Asf, "H2/Subtracks"),
    (Location::Riff, "SBTR"),
];

/// Where the songs of a recording are listed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Source {
    /// In the CUE sheet beside it.
    Beside,
    /// In a CUE sheet within its tags.
    Sheet(Key),
    /// In the chapters of an audio file.
    Chapters(ChapterKind),
    /// In the field of Helium Music Manager.
    Helium(Key),
}

/// The key of a tag, as it is in the file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Key {
    /// The kind of metadata that it is in.
    pub location: Location,
    /// The key in there.
    pub name: Box<str>,
}

/// The songs that one source lists.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Found {
    /// Where.
    pub source: Source,
    /// Those that start before the end of the recording.
    pub songs: Songs,
    /// How many more it has.
    pub beyond: usize,
}

/// Find the songs of a recording with these tags, this sheet beside it and this length. The first
/// source is the one to go by.
///
/// The sheet beside it comes first: it is there because someone made it for this file, and it is
/// easier to change than what programs have put into the tags.
pub fn find(tags: &Tags, beside: Option<&Beside>, length: Duration) -> impl Iterator<Item = Found> {
    all(tags, beside, length).filter(Found::is_usable)
}

impl Found {
    /// What a source lists for a recording of this length, if that is known.
    pub(super) fn new(source: Source, mut songs: Songs, length: Duration) -> Self {
        let listed = songs.songs.len();
        if !length.is_zero() {
            songs.songs.retain(|song| song.start.time() < length);
        }
        let beyond = listed - songs.songs.len();
        Self {
            source,
            songs,
            beyond,
        }
    }

    /// Whether it says anything about this recording: one song is as good as none.
    pub(super) fn is_usable(&self) -> bool {
        self.songs.songs.len() > 1
    }
}

/// Everything that lists songs, also if none of them are in the recording.
pub(super) fn all(
    tags: &Tags,
    beside: Option<&Beside>,
    length: Duration,
) -> impl Iterator<Item = Found> {
    let sheet = |text: &str| Sheet::new(text).ok().map(|sheet| sheet.songs);
    let beside = beside.and_then(|beside| beside.text.as_deref());
    let beside = beside
        .into_iter()
        .filter_map(move |text| Some((Source::Beside, sheet(text)?)));
    let sheets = stored(tags, &SHEETS).filter_map(move |(key, text)| {
        let songs = sheet(text)?;
        Some((Source::Sheet(key), songs))
    });
    let helium = stored(tags, &HELIUM)
        .filter_map(|(key, text)| Some((Source::Helium(key), read_helium(text)?)));
    let chapters = chapters::lists(tags).map(|(kind, songs)| (Source::Chapters(kind), songs));
    let all = beside.chain(sheets).chain(chapters).chain(helium);
    all.map(move |(source, songs)| Found::new(source, songs, length))
}

/// Every tag that is there to list the songs of a recording, with its text.
pub(super) fn all_keys(tags: &Tags) -> impl Iterator<Item = (Source, &str)> {
    let sheets = stored(tags, &SHEETS).map(|(key, text)| (Source::Sheet(key), text));
    let helium = stored(tags, &HELIUM).map(|(key, text)| (Source::Helium(key), text));
    sheets.chain(helium)
}

/// The key for a CUE sheet in a file without one, in the formats in which other programs look for it.
pub(super) fn new_key(format: Format) -> Option<Key> {
    let (location, name) = match format {
        Format::Flac => (Location::Vorbis, "CUESHEET"),
        Format::WavPack | Format::MonkeysAudio | Format::Tak | Format::Tta | Format::Musepack => {
            (Location::Ape, "Cuesheet")
        }
        _ => return None,
    };
    let name = name.into();
    Some(Key { location, name })
}

pub(crate) fn is_chapter(location: Location, key: &str) -> bool {
    location == Location::Vorbis && chapters::vorbis::key(key).is_some()
        || location == Location::Id3 && matches!(key, "CHAP" | "CTOC")
}

/// Whether a tag with this key lists the songs of a recording.
pub(crate) fn is_source(location: Location, key: &str) -> bool {
    if is_chapter(location, key) {
        return true;
    }
    let mut keys = SHEETS.iter().chain(&HELIUM);
    keys.any(|(place, known)| *place == location && known.eq_ignore_ascii_case(key))
}

/// What the tags have under any of these keys, in any case.
fn stored<'a>(
    tags: &'a Tags,
    keys: &'static [(Location, &str)],
) -> impl Iterator<Item = (Key, &'a str)> {
    keys.iter().filter_map(|&(location, wanted)| {
        let (_, items) = tags.get(location)?;
        let mut items = items.iter();
        let (name, values) = items.find(|(key, _)| key.eq_ignore_ascii_case(wanted))?;
        let name = name.into();
        Some((Key { location, name }, *values.first()?))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tags::{Field, Items, TagKind};

    const HOUR: Duration = Duration::from_hours(1);

    fn sheet(names: &[&str]) -> String {
        let songs = (1..).zip(names).map(|(number, name)| {
            let start = 10 * (number - 1);
            format!("TRACK {number:02} AUDIO\nTITLE \"{name}\"\nINDEX 01 {start:02}:00:00\n")
        });
        let start = "PERFORMER \"Ada Fern\"\nFILE \"a.wav\" WAVE\n";
        start.to_owned() + &songs.collect::<String>()
    }

    fn beside(text: &str) -> Beside {
        Beside::planned(text)
    }

    fn tags<const N: usize>(kinds: [(TagKind, &str, &str); N]) -> Tags {
        let kinds = kinds.map(|(kind, key, value)| (kind, Items::from_iter([(key, value)])));
        kinds.into_iter().collect()
    }

    fn titles(found: &Found) -> Vec<&str> {
        let songs = found.songs.songs.iter();
        songs
            .map(|song| song.values[&Field::Title][0].as_str())
            .collect()
    }

    #[test]
    fn the_sheet_beside_a_recording_comes_first() {
        const HELIUM: &str = "<Tracks><Track><Title>E</Title><SongLength>9</SongLength></Track>\
            <Track><Title>F</Title><SongLength>9</SongLength></Track></Tracks>";
        let inside = sheet(&["C", "D"]);
        let comments = Items::from_iter([
            ("CUESHEET", inside.as_str()),
            ("CHAPTER001", "00:00:00.000"),
            ("CHAPTER001NAME", "G"),
            ("CHAPTER002", "00:00:10.000"),
            ("CHAPTER002NAME", "H"),
        ]);
        let helium = Items::from_iter([("TXXX:#Helium2 MixTag", HELIUM)]);
        let tags = Tags::from_iter([(TagKind::Vorbis, comments), (TagKind::Id3v24, helium)]);
        let beside = beside(&sheet(&["A", "B"]));
        let all: Vec<_> = find(&tags, Some(&beside), HOUR).collect();
        assert_eq!(
            all.iter().map(titles).collect::<Vec<_>>(),
            [["A", "B"], ["C", "D"], ["G", "H"], ["E", "F"]]
        );
        assert_eq!(all[0].source, Source::Beside);
        let key = |location, name: &str| Key {
            location,
            name: name.into(),
        };
        assert_eq!(
            all[1].source,
            Source::Sheet(key(Location::Vorbis, "CUESHEET"))
        );
        let helium = key(Location::Id3, "TXXX:#Helium2 MixTag");
        assert_eq!(all[2].source, Source::Chapters(ChapterKind::Vorbis));
        assert_eq!(all[3].source, Source::Helium(helium));
        assert_eq!(all[0].songs.shared[&Field::AlbumArtist], ["Ada Fern"]);
        assert_eq!(find(&tags, None, HOUR).next().unwrap(), all[1]);
        assert!(find(&Tags::default(), None, HOUR).next().is_none());
    }

    #[test]
    fn keys_are_found_as_other_programs_write_them() {
        let text = sheet(&["A", "B"]);
        for (kind, key) in [
            (TagKind::Ape, "Cuesheet"),
            (TagKind::Id3v23, "TXXX:cuesheet"),
            (TagKind::Mp4, "----:com.apple.iTunes:cuesheet"),
        ] {
            let tags = tags([(kind, key, &text)]);
            let found = find(&tags, None, HOUR).next().expect(key);
            let Source::Sheet(stored) = found.source else {
                panic!("{key} is a sheet");
            };
            assert_eq!(&*stored.name, key);
        }
        let unusable = tags([(TagKind::Ape, "Cuesheet", "FILE \"a.wav\" WAVE")]);
        assert!(find(&unusable, None, HOUR).next().is_none());
    }

    #[test]
    fn a_song_that_starts_after_the_end_is_left_out() {
        let sheet = beside(&sheet(&["A", "B", "C", "D"]));
        let tags = Tags::default();
        let songs = |minutes| {
            let mut all = find(&tags, Some(&sheet), Duration::from_mins(minutes));
            all.next()
                .map(|found| (found.songs.songs.len(), found.beyond))
        };
        assert_eq!(songs(31), Some((4, 0)));
        assert_eq!(songs(30), Some((3, 1)));
        assert_eq!(songs(11), Some((2, 2)));
        // One song alone is the recording.
        assert_eq!(songs(10), None);
        // The length is not known.
        assert_eq!(songs(0), Some((4, 0)));
    }
}
