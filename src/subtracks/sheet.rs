//! CUE sheets, which list the songs of a recording with where they start.

mod arrange;
mod complete;
mod edit;

use std::{
    ffi::OsStr,
    fmt,
    fs::File,
    io::{self, Read as _},
    path::Path,
};

use super::{Position, Song, Songs, put};
use crate::{
    encoding::decode,
    tags::{Field, Fields},
    tr, tr_mark, translation,
};

pub(crate) use arrange::name_file;
pub(super) use arrange::{arrange, create, heading};
pub(crate) use complete::{complete, unknown};
pub(crate) use edit::{edit, has_place, leave_out, misfit};

/// The largest sheet that is read. Real ones have a few kilobytes.
pub(crate) const LARGEST: u64 = 1 << 20;

/// Whether a file is a sheet, by its name.
pub(crate) fn is_sheet(name: &OsStr) -> bool {
    let extension = Path::new(name).extension();
    extension.is_some_and(|extension| extension.eq_ignore_ascii_case("cue"))
}

/// A sheet for one recording.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Sheet {
    /// The name of the audio file in it, which is often that of a file it was converted from.
    pub file: String,
    /// The songs.
    pub songs: Songs,
}

/// Why a sheet does not divide a recording into songs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unusable {
    /// It is for several audio files, as that of an album with a file for each song.
    SeveralFiles,
    /// It has fewer than two songs.
    TooFew,
    /// A song has no start, or none after that of the song before.
    Start,
}

impl Unusable {
    const fn reason(self) -> &'static str {
        match self {
            Self::SeveralFiles => tr_mark!(
                // Translators: “It” is the CUE sheet being imported.
                "It is for several audio files."
            ),
            Self::TooFew => tr_mark!(
                // Translators: “It” is the CUE sheet being imported.
                "It has fewer than two songs."
            ),
            Self::Start => tr_mark!(
                // Translators: “Its” refers to the CUE sheet being imported.
                "The starts of its songs are missing or not in order."
            ),
        }
    }
}

impl fmt::Display for Unusable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.reason())
    }
}

impl std::error::Error for Unusable {}

/// What a line can say about a song, and about all of them. `REM` lines have a name of their own.
const VALUES: [(&str, Option<Field>, Option<Field>); 19] = {
    use Field as F;
    [
        ("TITLE", Some(F::Title), Some(F::Album)),
        ("PERFORMER", Some(F::Artist), Some(F::AlbumArtist)),
        ("SONGWRITER", Some(F::Writer), Some(F::Writer)),
        ("ISRC", Some(F::Isrc), None),
        ("CATALOG", None, Some(F::Barcode)),
        ("REM GENRE", Some(F::Genre), Some(F::Genre)),
        ("REM DATE", Some(F::ReleaseDate), Some(F::ReleaseDate)),
        ("REM COMPOSER", Some(F::Composer), Some(F::Composer)),
        // For all songs, it is about the program that made the sheet.
        ("REM COMMENT", Some(F::Comment), None),
        ("REM DISCID", None, Some(F::DiscId)),
        ("REM DISCNUMBER", None, Some(F::DiscNumber)),
        ("REM TOTALDISCS", None, Some(F::DiscTotal)),
        (
            "REM REPLAYGAIN_TRACK_GAIN",
            Some(F::ReplayGainTrackGain),
            None,
        ),
        (
            "REM REPLAYGAIN_TRACK_PEAK",
            Some(F::ReplayGainTrackPeak),
            None,
        ),
        (
            "REM REPLAYGAIN_TRACK_RANGE",
            Some(F::ReplayGainTrackRange),
            None,
        ),
        (
            "REM REPLAYGAIN_ALBUM_GAIN",
            None,
            Some(F::ReplayGainAlbumGain),
        ),
        (
            "REM REPLAYGAIN_ALBUM_PEAK",
            None,
            Some(F::ReplayGainAlbumPeak),
        ),
        (
            "REM REPLAYGAIN_ALBUM_RANGE",
            None,
            Some(F::ReplayGainAlbumRange),
        ),
        (
            "REM REPLAYGAIN_REFERENCE_LOUDNESS",
            None,
            Some(F::ReplayGainReferenceLoudness),
        ),
    ]
};

impl Sheet {
    /// Read the sheet in a file, whatever its encoding is.
    ///
    /// # Errors
    /// Fails if it cannot be read, is far too large, or does not divide a recording into songs.
    pub fn read(path: &Path) -> io::Result<Self> {
        let mut bytes = Vec::new();
        File::open(path)?
            .take(LARGEST + 1)
            .read_to_end(&mut bytes)?;
        if u64::try_from(bytes.len()).is_ok_and(|size| size > LARGEST) {
            return Err(io::Error::other(tr!("It is too large to be a CUE sheet.")));
        }
        let (_, text) = decode(&bytes);
        Self::new(&text).map_err(|why| io::Error::other(translation::find(why.reason())))
    }

    /// Read the text of a sheet.
    ///
    /// # Errors
    /// Returns why it does not divide a recording into songs.
    pub fn new(text: &str) -> Result<Self, Unusable> {
        let sheet = Self::parse(text)?;
        if sheet.songs.songs.len() < 2 {
            return Err(Unusable::TooFew);
        }
        Ok(sheet)
    }

    /// A sheet with just one song can be read too, even though it lists no subtracks.
    pub(super) fn parse(text: &str) -> Result<Self, Unusable> {
        let mut file = None;
        let mut several = false;
        let mut shared = Fields::new();
        // The songs, with where they start as far as that is known. There is no sound of data tracks.
        let mut songs: Vec<(Option<Position>, Fields)> = Vec::new();
        let mut is_audio = true;
        for line in split_mark(text).1.lines() {
            if let Some((start, end)) = file_name(line) {
                several |= file.replace(line[start..end].to_owned()).is_some();
                continue;
            }
            let (command, rest) = first_word(line);
            if command.eq_ignore_ascii_case("TRACK") {
                let (number, kind) = first_word(rest);
                is_audio = kind.trim().eq_ignore_ascii_case("AUDIO");
                if is_audio {
                    let mut values = Fields::new();
                    let number = number.trim_start_matches('0');
                    put(&mut values, Field::TrackNumber, number);
                    songs.push((None, values));
                }
            } else if !is_audio {
                // This is about something else.
            } else if command.eq_ignore_ascii_case("INDEX") {
                let (number, time) = first_word(rest);
                // The gap before a song has the number 0, and belongs to the song before.
                if number.parse() == Ok(1) {
                    let (start, _) = songs.last_mut().ok_or(Unusable::Start)?;
                    *start = Some(position(time.trim()).ok_or(Unusable::Start)?);
                }
            } else if let Some((known, value)) = value(command, rest) {
                let (_, of_song, of_all) = VALUES[known];
                match songs.last_mut() {
                    Some((_, values)) => of_song.map(|field| put(values, field, value)),
                    None => of_all.map(|field| put(&mut shared, field, value)),
                };
            }
        }
        if songs.is_empty() {
            return Err(Unusable::TooFew);
        }
        let songs = songs.into_iter().map(|(start, values)| {
            let start = start.ok_or(Unusable::Start)?;
            Ok(Song { start, values })
        });
        let songs: Vec<_> = songs.collect::<Result<_, _>>()?;
        if several {
            return Err(Unusable::SeveralFiles);
        }
        if !songs.is_sorted_by(|one, next| one.start < next.start) {
            return Err(Unusable::Start);
        }
        Ok(Self {
            file: file.unwrap_or_default(),
            songs: Songs { shared, songs },
        })
    }
}

/// Split off the mark that says how a file is encoded, which belongs to no line.
fn split_mark(text: &str) -> (&str, &str) {
    let sheet = text.trim_start_matches('\u{feff}');
    text.split_at(text.len() - sheet.len())
}

/// Split off the first word of a line.
fn first_word(line: &str) -> (&str, &str) {
    let line = line.trim_start();
    let end = line.find(char::is_whitespace).unwrap_or(line.len());
    let (word, rest) = line.split_at(end);
    (word, rest.trim_start())
}

/// Whether a line starts a track, of music or of data.
fn is_track(line: &str) -> bool {
    first_word(line).0.eq_ignore_ascii_case("TRACK")
}

/// Whether a line starts a song.
fn is_song(line: &str) -> bool {
    let (_, kind) = first_word(first_word(line).1);
    is_track(line) && kind.trim().eq_ignore_ascii_case("AUDIO")
}

/// Which of the [`VALUES`] a line has, with its value.
fn value<'a>(command: &str, rest: &'a str) -> Option<(usize, &'a str)> {
    let (name, rest) = if command.eq_ignore_ascii_case("REM") {
        first_word(rest)
    } else {
        (command, rest)
    };
    let is_remark = name.len() != command.len() || name.as_ptr() != command.as_ptr();
    let mut known = VALUES.iter();
    let known = known.position(|(known, ..)| match known.strip_prefix("REM ") {
        Some(known) => is_remark && known.eq_ignore_ascii_case(name),
        None => !is_remark && known.eq_ignore_ascii_case(name),
    })?;
    Some((known, unquoted(rest)))
}

/// A value without its quotation marks. Some programs leave them out, also around several words.
fn unquoted(value: &str) -> &str {
    let value = value.trim_end();
    let Some(quoted) = value.strip_prefix('"') else {
        return value;
    };
    // There is no way to write one within a value, but some programs do it all the same.
    quoted.strip_suffix('"').unwrap_or(quoted)
}

/// The place that a time such as `62:05:74` stands for, in minutes, seconds and 1/75 of a second.
fn position(time: &str) -> Option<Position> {
    let mut parts = time.split(':').map(|part| part.parse::<u64>().ok());
    let (minutes, seconds, frames) = (parts.next()??, parts.next()??, parts.next()??);
    if parts.next().is_some() || seconds > 59 || frames > 74 {
        return None;
    }
    let seconds = minutes.checked_mul(60)?.checked_add(seconds)?;
    let frames = seconds.checked_mul(75)?.checked_add(frames)?;
    Some(Position::frames(frames))
}

/// Where the name of the file is in a line such as `FILE "Some name.flac" WAVE`, if it has one.
pub(crate) fn file_name(line: &str) -> Option<(usize, usize)> {
    let text = line.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let (command, rest) = text.split_at_checked(4)?;
    if !command.eq_ignore_ascii_case("FILE") || !rest.starts_with([' ', '\t']) {
        return None;
    }
    let rest = rest.trim_start();
    let start = line.len() - rest.len();
    if let Some(quoted) = rest.strip_prefix('"') {
        let end = quoted.find('"')?;
        return (end > 0).then_some((start + 1, start + 1 + end));
    }
    // The kind of the file is the last word.
    let end = rest.trim_end().rfind([' ', '\t'])?;
    Some((start, start + rest[..end].trim_end().len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: &str = "\u{feff}REM GENRE Jazz\r\nREM DATE 2019\r\nREM COMMENT \"ExactAudioCopy v1.6\"\r\n\
        PERFORMER \"The Quiet Hours\"\r\nTITLE \"Low Season\"\r\nCATALOG 0123456789012\r\n\
        FILE \"Low Season.wav\" WAVE\r\n  TRACK 01 AUDIO\r\n    TITLE \"Harbor Lights\"\r\n\
        \x20   FLAGS DCP\r\n    REM REPLAYGAIN_TRACK_GAIN -7.03 dB\r\n    INDEX 01 00:00:33\r\n\
        \x20 TRACK 02 AUDIO\r\n    TITLE \"A \"Quoted\" Pier\"\r\n    performer Nora Vale\r\n\
        \x20   REM COMPOSER \"Ada Fern\"\r\n    INDEX 00 04:01:00\r\n    INDEX 01 04:03:74\r\n\
        \x20   INDEX 02 05:00:00\r\n";

    fn values(values: &Fields) -> Vec<(Field, &str)> {
        let values = values.iter();
        values
            .map(|(field, value)| (*field, &value[0][..]))
            .collect()
    }

    #[test]
    fn a_sheet_has_the_songs_of_a_recording() {
        let Sheet { file, songs } = Sheet::new(SHEET).unwrap();
        assert_eq!(file, "Low Season.wav");
        let expected = [
            (Field::Album, "Low Season"),
            (Field::AlbumArtist, "The Quiet Hours"),
            (Field::ReleaseDate, "2019"),
            (Field::Genre, "Jazz"),
            (Field::Barcode, "0123456789012"),
        ];
        assert_eq!(values(&songs.shared), expected);
        let [first, second] = &songs.songs[..] else {
            panic!("{songs:?}");
        };
        assert_eq!(first.start, Position::frames(33));
        let expected = [
            (Field::Title, "Harbor Lights"),
            (Field::TrackNumber, "1"),
            (Field::ReplayGainTrackGain, "-7.03 dB"),
        ];
        assert_eq!(values(&first.values), expected);
        assert_eq!(second.start, Position::frames((4 * 60 + 3) * 75 + 74));
        let expected = [
            (Field::Title, "A \"Quoted\" Pier"),
            (Field::Artist, "Nora Vale"),
            (Field::TrackNumber, "2"),
            (Field::Composer, "Ada Fern"),
        ];
        assert_eq!(values(&second.values), expected);
    }

    #[test]
    fn some_sheets_do_not_divide_a_recording() {
        let (first, _) = SHEET.split_once("  TRACK 02").unwrap();
        for (sheet, why) in [
            (String::new(), Unusable::TooFew),
            (first.to_owned(), Unusable::TooFew),
            (
                SHEET.replace("  TRACK 02", "FILE \"02.wav\" WAVE\r\n  TRACK 02"),
                Unusable::SeveralFiles,
            ),
            (SHEET.replace("INDEX 01 04:03:74", ""), Unusable::Start),
            (SHEET.replace("04:03:74", "04:03:75"), Unusable::Start),
            (SHEET.replace("04:03:74", "00:00:33"), Unusable::Start),
            (SHEET.replace("  TRACK 01 AUDIO", ""), Unusable::Start),
            (
                SHEET.replace("TRACK 02 AUDIO", "TRACK 02 MODE1/2352"),
                Unusable::TooFew,
            ),
        ] {
            assert_eq!(Sheet::new(&sheet).unwrap_err(), why, "{sheet}");
        }
    }

    #[test]
    fn an_hour_is_no_limit() {
        for (time, frames) in [
            ("00:00:00", 0),
            ("99:59:74", 449_999),
            ("7:5:3", 31_878),
            ("150:00:00", 675_000),
        ] {
            assert_eq!(position(time), Some(Position::frames(frames)));
        }
        for time in ["", "1:2", "1:2:3:4", "00:60:00", "a:00:00", "-1:00:00"] {
            assert_eq!(position(time), None, "{time}");
        }
    }
}
