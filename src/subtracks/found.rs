//! Which songs a recording has, from everything that says so.

use std::time::Duration;

use super::{Beside, ChapterKind, Sheet, Songs, chapters, helium, read_helium};
use crate::tags::{Field, Format, InFile, Location, Metadata, Use};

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
    /// In an XML list in the format of `H2_SUBTRACKS`.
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
    /// What a save does with it.
    pub usage: Use,
    /// Those that start before the end of the recording.
    pub songs: Songs,
    /// How many more it has.
    pub beyond: usize,
}

/// A tag that is there to list the songs of a recording.
pub(crate) struct Stored<'a> {
    pub source: Source,
    /// What the user chose for it under Tag Mapping.
    pub usage: Use,
    pub text: &'a str,
    /// Other texts under the same key, which list nothing and go with it.
    pub others: Vec<&'a str>,
}

impl Stored<'_> {
    /// Whether it counts, and is still there after a save.
    pub(super) fn stays(&self) -> bool {
        matches!(self.usage, Use::Update | Use::Read)
    }
}

/// Find the songs of a recording with these tags, this sheet beside it and this length. The first
/// source is the one to go by. Lists that the settings ignore or remove do not count.
///
/// The sheet beside it comes first: it is there because someone made it for this file, and it is
/// easier to change than what programs have put into the tags.
pub fn find<'a>(
    file: InFile<'a>,
    beside: Option<&'a Beside>,
    length: Duration,
) -> impl Iterator<Item = Found> + use<'a> {
    all(file, beside, length).filter(Found::is_usable)
}

impl Found {
    /// What a source lists for a recording of this length, if that is known.
    pub(super) fn new(source: Source, usage: Use, mut songs: Songs, length: Duration) -> Self {
        let listed = songs.songs.len();
        if !length.is_zero() {
            songs.songs.retain(|song| song.start.time() < length);
        }
        let beyond = listed - songs.songs.len();
        Self {
            source,
            usage,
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
pub(super) fn all<'a>(
    file: InFile<'a>,
    beside: Option<&'a Beside>,
    length: Duration,
) -> impl Iterator<Item = Found> + use<'a> {
    let beside = beside.and_then(|beside| beside.text.as_deref());
    let beside = beside.into_iter().map(|text| Stored {
        source: Source::Beside,
        usage: Use::Update,
        text,
        others: Vec::new(),
    });
    let songs = |stored: Stored<'_>| {
        let songs = stored.source.songs(stored.text)?;
        Some((stored.source, stored.usage, songs))
    };
    let read = |stored: &Stored<'_>| stored.usage.reads();
    let chapters = chapters::lists(file.tags).map(move |(kind, songs)| {
        let usage = if file.writes(kind.location()) {
            Use::Update
        } else {
            Use::Read
        };
        (Source::Chapters(kind), usage, songs)
    });
    let sheets = stored(file, &SHEETS, Source::Sheet).filter(read);
    let helium = stored(file, &HELIUM, Source::Helium).filter(read);
    let all = beside.chain(sheets).filter_map(songs).chain(chapters);
    let all = all
        .chain(helium.filter_map(songs))
        .chain(added(file).filter(read).filter_map(songs));
    all.map(move |(source, usage, songs)| Found::new(source, usage, songs, length))
}

impl Source {
    /// A list that can follow edits but is never the destination for a new list.
    pub(crate) fn is_secondary(&self) -> bool {
        match self {
            Self::Helium(_) => true,
            Self::Sheet(key) => !is_source(key.location, &key.name),
            Self::Beside | Self::Chapters(_) => false,
        }
    }

    /// The songs that a text there lists.
    pub(super) fn songs(&self, text: &str) -> Option<Songs> {
        match self {
            Self::Beside | Self::Sheet(_) => Sheet::new(text).ok().map(|sheet| sheet.songs),
            Self::Helium(_) => read_helium(text),
            // They are not a text.
            Self::Chapters(_) => None,
        }
    }
}

/// Every tag that is there to list the songs of a recording, also one that does not count.
pub(crate) fn all_keys(file: InFile<'_>) -> impl Iterator<Item = Stored<'_>> {
    let sheets = stored(file, &SHEETS, Source::Sheet);
    sheets
        .chain(stored(file, &HELIUM, Source::Helium))
        .chain(added(file))
}

/// Whether a file has such a tag.
#[must_use]
pub fn in_tags(data: &Metadata) -> bool {
    all_keys(data.in_file()).next().is_some()
}

/// The keys of such tags in a kind of metadata.
pub(crate) fn keys(location: Location) -> impl Iterator<Item = &'static str> {
    let keys = SHEETS.iter().chain(&HELIUM);
    keys.filter(move |(place, _)| *place == location)
        .map(|(_, name)| *name)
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
    keys(location).any(|known| known.eq_ignore_ascii_case(key))
}

/// What the tags have under any of these keys, in any case.
fn stored<'a>(
    file: InFile<'a>,
    keys: &'static [(Location, &str)],
    source: fn(Key) -> Source,
) -> impl Iterator<Item = Stored<'a>> {
    keys.iter().filter_map(move |&(location, wanted)| {
        let (_, items) = file.tags.get(location)?;
        let (name, values) = items
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(wanted))?;
        entry(file, location, name, &values, source)
    })
}

/// Fields on the user's list come last, in their order there. Only the text tells which reader
/// to use. Keep unreadable texts too, for the warnings and for **Remove**.
fn added(file: InFile<'_>) -> impl Iterator<Item = Stored<'_>> {
    let keys = file.custom.keys(Field::Subtracks);
    let keys = keys.filter(|key| !key.default && !is_source(key.location, &key.name));
    keys.filter_map(move |key| {
        let (_, items) = file.tags.get(key.location)?;
        let (name, values) = items.iter().find(|(name, _)| key.is(key.location, name))?;
        let source = if helium::parse(values.first()?).is_some() {
            Source::Helium
        } else {
            Source::Sheet
        };
        entry(file, key.location, name, &values, source)
    })
}

fn entry<'a>(
    file: InFile<'a>,
    location: Location,
    name: &str,
    values: &[&'a str],
    source: fn(Key) -> Source,
) -> Option<Stored<'a>> {
    let text = *values.first()?;
    let others = values.iter().skip(1).copied();
    let others = others.filter(|other| *other != text).collect();
    let usage = file.list_use(location, name);
    let name = name.into();
    Some(Stored {
        source: source(Key { location, name }),
        usage,
        text,
        others,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tags::{Field, Items, TagKind, Tags};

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

    fn find(tags: &Tags, beside: Option<&Beside>, length: Duration) -> Vec<Found> {
        super::find(InFile::plain(tags), beside, length).collect()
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
        let all = find(&tags, Some(&beside), HOUR);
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
        assert_eq!(find(&tags, None, HOUR)[0], all[1]);
        assert_eq!(find(&Tags::default(), None, HOUR), []);
    }

    #[test]
    fn added_lists_come_after_the_built_in_ones_in_the_order_of_the_tag() {
        use crate::tags::{Custom, NativeKey};
        let cue = sheet(&["A", "B"]);
        let xml = "<Track><SongLength>9</SongLength></Track>".repeat(2);
        let comments = Items::from_iter([
            ("MY_CUE", cue.as_str()),
            ("MY_XML", xml.as_str()),
            ("H2_SUBTRACKS", xml.as_str()),
        ]);
        let tags = Tags::from_iter([(TagKind::Vorbis, comments)]);
        let mut custom = Custom::default();
        for name in ["MY_XML", "MY_CUE"] {
            let key = NativeKey::new(Location::Vorbis, name);
            custom.add_key(Field::Subtracks, &key).unwrap();
        }
        let lists = |custom: &Custom| {
            let file = InFile {
                custom,
                ..InFile::plain(&tags)
            };
            super::find(file, None, HOUR)
                .map(|list| list.source.name())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            lists(&custom),
            ["list in H2_SUBTRACKS", "list in MY_XML", "list in MY_CUE"]
        );
        let mut reordered = custom.clone();
        let mut keys: Vec<_> = custom.keys(Field::Subtracks).cloned().collect();
        let end = keys.len() - 1;
        keys.swap(end - 1, end);
        reordered.choose(Field::Subtracks, Some(keys));
        assert!(!custom.lists_alike(&reordered));
        assert_eq!(
            lists(&reordered),
            ["list in H2_SUBTRACKS", "list in MY_CUE", "list in MY_XML"]
        );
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
            let found = find(&tags, None, HOUR);
            let Source::Sheet(stored) = &found[0].source else {
                panic!("{key} is a sheet");
            };
            assert_eq!(&*stored.name, key);
        }
        let unusable = tags([(TagKind::Ape, "Cuesheet", "FILE \"a.wav\" WAVE")]);
        assert_eq!(find(&unusable, None, HOUR), []);
    }

    #[test]
    fn a_song_that_starts_after_the_end_is_left_out() {
        let sheet = beside(&sheet(&["A", "B", "C", "D"]));
        let tags = Tags::default();
        let songs = |minutes| {
            let all = find(&tags, Some(&sheet), Duration::from_mins(minutes));
            all.first()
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
