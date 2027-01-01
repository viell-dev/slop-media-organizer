//! Whether the lists of songs that a recording has are right for it, as far as that can be told.

use std::{iter, time::Duration};

use super::{
    Beside, Found, Key, Sheet, Song, Source, Unusable, find,
    found::{all, all_keys},
    helium,
};
use crate::{
    folder::clock,
    tags::{self, Field, InFile, SEPARATOR},
    tr, tr_count, tr_in,
};

/// What does not fit in the lists of songs of a recording.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Mismatch {
    /// What it is.
    pub reason: String,
    /// An example.
    pub detail: Option<String>,
}

/// Look for a sheet that could not be read, for songs that start after the end of the recording, and
/// for lists of other songs than the one to go by.
#[must_use]
pub fn check(file: InFile<'_>, beside: Option<&Beside>, length: Duration) -> Option<Mismatch> {
    if let Some(problem) = beside.and_then(|beside| beside.problem.as_deref()) {
        return Some(Mismatch {
            reason: tags::display_reason(problem).into_owned(),
            detail: None,
        });
    }
    let problem = check_lists(file, beside, length);
    let lists = all_keys(file).filter(|stored| stored.usage.reads());
    let fields = lists.filter_map(|stored| {
        let key = stored.source.key()?;
        if stored.text.trim().is_empty() {
            return None;
        }
        // A sheet for a whole album or a list of one song can be right for every file.
        let broken = match stored.source {
            Source::Sheet(_) => matches!(
                Sheet::parse(stored.text),
                Err(Unusable::TooFew | Unusable::Start)
            ),
            Source::Helium(_) => helium::parse(stored.text).is_none(),
            Source::Beside | Source::Chapters(_) => false,
        };
        broken.then(|| key.name.to_string())
    });
    let fields: Vec<_> = fields.collect();
    if fields.is_empty() {
        return problem;
    }
    let unreadable = tr!(
        "The app could not read the subtracks in {fields}",
        fields = fields.join(", ")
    );
    if let Some(mut problem) = problem {
        problem.reason = format!("{}. {unreadable}", problem.reason);
        return Some(problem);
    }
    Some(Mismatch {
        reason: unreadable,
        detail: None,
    })
}

/// What does not fit among the lists the app can read.
fn check_lists(file: InFile<'_>, beside: Option<&Beside>, length: Duration) -> Option<Mismatch> {
    let all: Vec<_> = all(file, beside, length).collect();
    let beyond = all.iter().find(|found| found.beyond > 0);
    if let Some(Found { source, beyond, .. }) = beyond {
        return Some(Mismatch {
            reason: tr_count!(
                // Translators: {source} is a CUE sheet or a list of chapters or songs.
                "The {source} has {count} subtrack that starts after the end of the file. It is left out",
                "The {source} has {count} subtracks that start after the end of the file. They are left out",
                count = *beyond,
                source = source.name()
            ),
            detail: None,
        });
    }
    let mut usable = all.iter().filter(|found| found.is_usable());
    let used = usable.next()?;
    let (other, differences) = usable
        .map(|other| (other, used.differences(other)))
        .find(|(_, differences)| !differences.is_empty())?;
    let [first, second] = [used, other].map(|found| found.source.name());
    let number = differences[0];
    let songs = [used, other].map(|found| {
        let song = found.songs.songs.get(number);
        let song = song.map_or_else(
            || tr_in!("missing subtrack", "none").to_owned(),
            |song| found.describe(song),
        );
        tr!(
            // Translators: The list that describes the subtrack, then its start time, artist and title.
            "{source}: {song}",
            source = found.source.heading(),
            song
        )
    });
    let mut lines = vec![tr!("Subtrack {number}", number = number + 1)];
    lines.extend(songs);
    let more = differences.len() - 1;
    if more > 0 {
        lines.push(tr_count!(
            // Translators: More subtracks that differ between the two lists.
            "{more} more is different",
            "{more} more are different",
            more
        ));
    }
    Some(Mismatch {
        reason: tr!(
            // Translators: Two lists of subtracks for the same recording, for example two CUE sheets.
            "The app goes by the {first}. The {second} lists other subtracks",
            first,
            second
        ),
        detail: Some(lines.join("\n")),
    })
}

/// Whether a recording has lists of other songs than the one to go by, in which a save can change
/// that.
#[must_use]
pub fn differ(file: InFile<'_>, beside: Option<&Beside>, length: Duration) -> bool {
    let mut usable = find(file, beside, length);
    let used = usable.next();
    used.is_some_and(|used| usable.any(|other| other.usage.writes() && !used.agrees(&other)))
}

impl Key {
    /// The list in this field, as named in the preview of a save.
    pub(crate) fn list_name(&self) -> String {
        tr!(
            // Translators: In “The {source} has {count} subtracks”. {field} can be CUESHEET.
            "list in {field}",
            field = self.name
        )
    }
}

impl Source {
    /// What it is to someone who looks at the file.
    pub(crate) fn name(&self) -> String {
        match self {
            Self::Beside => tr!(
                // Translators: In “The {source} has {count} subtracks”. “It” is the audio file.
                "CUE sheet beside it"
            )
            .to_owned(),
            Self::Chapters(_) => tr!(
                // Translators: In “The {source} has {count} subtracks”. “Its” refers to the audio file.
                "list of chapters in its tags"
            )
            .to_owned(),
            Self::Sheet(key) | Self::Helium(key) => key.list_name(),
        }
    }

    /// The same list at the start of a line comparing two subtracks.
    pub(crate) fn heading(&self) -> String {
        match self {
            Self::Beside => tr_in!(
                "subtrack list heading",
                // Translators: A subtrack list heading. The pronoun refers to the audio file.
                "CUE sheet beside it"
            )
            .to_owned(),
            Self::Chapters(_) => tr_in!(
                "subtrack list heading",
                // Translators: A subtrack list heading. The pronoun refers to the audio file.
                "List of chapters in its tags"
            )
            .to_owned(),
            Self::Sheet(key) | Self::Helium(key) => {
                tr_in!("subtrack list heading", "List in {field}", field = key.name)
            }
        }
    }
}

impl Found {
    /// Whether this list and another one have the same songs.
    pub(super) fn agrees(&self, other: &Self) -> bool {
        self.differences(other).is_empty()
    }

    /// The places in the lists at which this one and another have different songs.
    fn differences(&self, other: &Self) -> Vec<usize> {
        let whole_seconds = |found: &Self| matches!(found.source, Source::Helium(_));
        let whole_seconds = whole_seconds(self) || whole_seconds(other);
        let [songs, others] = [self, other].map(|found| {
            let songs = found.songs.songs.iter().map(Some);
            songs.chain(iter::repeat(None))
        });
        let count = self.songs.songs.len().max(other.songs.songs.len());
        let pairs = songs.zip(others).take(count).enumerate();
        let different = pairs.filter(|(place, pair)| {
            let (Some(song), Some(there)) = pair else {
                return true;
            };
            // The lengths of all songs before it can be cut to whole seconds.
            let cut = if whole_seconds { *place } else { 0 };
            let near = Duration::from_secs(1 + u64::try_from(cut).unwrap_or(0));
            let differs = |field| {
                let [one, two] = [self.value(song, field), other.value(there, field)];
                !one.is_empty() && !two.is_empty() && one != two
            };
            song.start.time().abs_diff(there.start.time()) >= near
                || differs(Field::Title)
                || differs(Field::Artist)
        });
        different.map(|(place, _)| place).collect()
    }

    fn value(&self, song: &Song, field: Field) -> String {
        let shared = &self.songs.shared;
        let own = song.values.get(&field).or_else(|| shared.get(&field));
        let of_all = || shared.get(&Field::AlbumArtist);
        let values = own.or_else(|| of_all().filter(|_| field == Field::Artist));
        values.map_or_else(String::new, |values| values.join(SEPARATOR))
    }

    pub(super) fn describe(&self, song: &Song) -> String {
        let names = [Field::Artist, Field::Title].map(|field| self.value(song, field));
        let names = names.iter().filter(|name| !name.is_empty());
        let names: Vec<_> = names.map(String::as_str).collect();
        let start = clock(song.start.time().as_secs());
        format!("{start} {}", names.join(" – "))
            .trim_end()
            .to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tags::{Items, TagKind};

    const SHEET: &str = "PERFORMER \"Nora Vale\"\nFILE \"a.wav\" WAVE\n\
        TRACK 01 AUDIO\nTITLE \"Tidewater\"\nINDEX 01 00:00:00\n\
        TRACK 02 AUDIO\nTITLE \"Slow Signal\"\nPERFORMER \"Tom Reed\"\nINDEX 01 04:10:37\n\
        TRACK 03 AUDIO\nTITLE \"Pier\"\nINDEX 01 09:00:70\n";
    const HELIUM: &str = "<Tracks>\
        <Track><Title>Tidewater</Title><SongLength>250</SongLength></Track>\
        <Track><Artist>Tom Reed</Artist><Title>Slow Signal</Title><SongLength>289</SongLength></Track>\
        <Track><Title>Pier</Title><SongLength>60</SongLength></Track></Tracks>";

    fn checked(beside: Option<&str>, tags: &[(TagKind, &str, &str)], minutes: u64) -> [String; 2] {
        let beside = beside.map(Beside::planned);
        let tags = tags.iter();
        let tags = tags.map(|(kind, key, text)| (*kind, Items::from_iter([(*key, *text)])));
        let length = Duration::from_mins(minutes);
        let tags = tags.collect();
        let file = InFile::plain(&tags);
        let found = check(file, beside.as_ref(), length);
        let has_two = found.as_ref().is_some_and(|found| found.detail.is_some());
        assert_eq!(differ(file, beside.as_ref(), length), has_two);
        found.map_or_else(Default::default, |found| {
            [found.reason, found.detail.unwrap_or_default()]
        })
    }

    #[test]
    fn lists_of_the_same_songs_are_fine() {
        let sheet = (TagKind::Vorbis, "CUESHEET", SHEET);
        let helium = (TagKind::Id3v24, "TXXX:#Helium2 MixTag", HELIUM);
        let other_program = SHEET.replace("04:10:37", "04:10:39").replace('\n', "\r\n");
        let several = "FILE \"a.wav\" WAVE\nTRACK 01 AUDIO\nINDEX 01 00:00:00\n\
            FILE \"b.wav\" WAVE\nTRACK 02 AUDIO\nINDEX 01 00:00:00\n";
        for (beside, tags) in [
            (Some(SHEET), &[][..]),
            (Some(&other_program), &[sheet, helium]),
            (Some(several), &[sheet]),
            (None, &[sheet, helium]),
            (None, &[]),
        ] {
            assert_eq!(checked(beside, tags, 10), ["", ""], "{beside:?}");
        }
    }

    #[test]
    fn lists_of_other_songs_are_named() {
        let title = SHEET.replace("Slow Signal", "Slower Signal");
        let sheet = (TagKind::Vorbis, "CUESHEET", &*title);
        let [reason, detail] = checked(Some(SHEET), &[sheet], 10);
        let expected = "The app goes by the CUE sheet beside it. \
                        The list in CUESHEET lists other subtracks";
        assert_eq!(reason, expected);
        let expected = "Subtrack 2\nCUE sheet beside it: 4:10 Tom Reed – Slow Signal\n\
                        List in CUESHEET: 4:10 Tom Reed – Slower Signal";
        assert_eq!(detail, expected);

        let fewer = &SHEET[..SHEET.find("TRACK 03").unwrap()];
        let fewer = fewer.replace("04:10:37", "04:20:00");
        let helium = (TagKind::Vorbis, "H2_SUBTRACKS", HELIUM);
        let [reason, detail] = checked(Some(&fewer), &[helium], 10);
        assert!(reason.contains(". The list in H2_SUBTRACKS"), "{reason}");
        assert!(detail.ends_with("\n1 more is different"), "{detail}");
        let [_, detail] = checked(Some(&fewer.replace("04:20:00", "04:10:00")), &[helium], 10);
        assert!(
            detail.contains("Subtrack 3\nCUE sheet beside it: none\n"),
            "{detail}"
        );
    }

    #[test]
    fn songs_after_the_end_are_counted() {
        let [reason, _] = checked(Some(SHEET), &[], 5);
        let expected = "The CUE sheet beside it has 1 subtrack that starts after the end of \
                        the file. It is left out";
        assert_eq!(reason, expected);
        // Not even two are left of this one.
        let [reason, detail] = checked(Some(SHEET), &[], 1);
        assert!(reason.contains("has 2 subtracks that start"), "{reason}");
        assert_eq!(detail, "");
        // Nobody knows where the end is.
        assert_eq!(checked(Some(SHEET), &[], 0), ["", ""]);
    }
}
