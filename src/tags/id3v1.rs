//! The `ID3v1` tag: 128 bytes at the end of a file, with a few short fields.
//!
//! An edit changes the bytes of its own field, so that the others stay as another program wrote
//! them, whatever encoding and padding that uses.
//!
//! Some programs add a tag behind an old one. These are read as one tag, in which the last one
//! counts and those before it only have what it lacks, and a save leaves one of them.

use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    ops::Range,
    path::Path,
};

use lofty::id3::v1::GENRES;

use super::{Field, Items, position::Positioned, text::Fit};
use crate::tr_mark;

const LEN: usize = 128;
const SIZE: u64 = LEN as u64;
const MARKER: &[u8; 3] = b"TAG";
/// The start of an APE footer, which has the marker in it, and how much of it comes before that.
const APE: (&[u8], usize) = (b"APETAGEX", 3);
/// The byte of a genre that has no number.
const NO_GENRE: u8 = 255;
/// The bytes at the end of the comment that hold the track: a zero, then its number.
const TRACK: Range<usize> = 125..127;
/// The room for a text.
const ROOM: usize = 30;
/// The room for a comment beside a track number.
const BESIDE_TRACK: usize = 28;
const CHARACTERS: &str = tr_mark!("ID3v1 has only the characters of Western European languages");

pub(super) const TITLE: &str = "Title";
pub(super) const ARTIST: &str = "Artist";
pub(super) const ALBUM: &str = "Album";
pub(super) const YEAR: &str = "Year";
pub(super) const COMMENT: &str = "Comment";
pub(super) const NUMBER: &str = "Track";
pub(super) const GENRE: &str = "Genre";

pub(super) struct Tag([u8; LEN]);

/// The name of the place for a field, if there is one. It serves as the key of the field.
pub(super) fn key(field: Field) -> Option<&'static str> {
    Some(match field {
        Field::Title => TITLE,
        Field::Artist => ARTIST,
        Field::Album => ALBUM,
        Field::ReleaseDate => YEAR,
        Field::Comment => COMMENT,
        Field::TrackNumber => NUMBER,
        Field::Genre => GENRE,
        _ => return None,
    })
}

/// The bytes of a text field.
fn place(key: &str) -> Option<Range<usize>> {
    Some(match key {
        TITLE => 3..33,
        ARTIST => 33..63,
        ALBUM => 63..93,
        YEAR => 93..97,
        COMMENT => 97..127,
        _ => return None,
    })
}

/// Fit the values of a field into its place, or as much of them as there is room for. A comment has
/// less room beside a track number.
pub(super) fn fit(key: &str, values: &[String], track: bool) -> Fit {
    let Some(first) = values.first() else {
        return Fit::default();
    };
    let one = || (values.len() > 1).then_some(tr_mark!("ID3v1 has one value in this field"));
    let (fitted, reason) = match key {
        YEAR => {
            let year = year(first).unwrap_or_default();
            let reason =
                (year != first).then_some(tr_mark!("ID3v1 has only a year with four digits"));
            (year.to_owned(), reason.or_else(one))
        }
        NUMBER => {
            let number = first.parse().ok().filter(|number: &u8| *number != 0);
            let number = number.map_or_else(String::new, |number| number.to_string());
            let reason = (number != *first).then_some(tr_mark!(
                "ID3v1 has only numbers from 1 to 255, without leading zeros"
            ));
            (number, reason.or_else(one))
        }
        GENRE => {
            let mut known = values.iter().filter_map(|value| genre(value));
            let genre = known
                .next()
                .map_or("", |number| GENRES[usize::from(number)]);
            let reason =
                (genre != first).then_some(tr_mark!("ID3v1 has only the genres with a number"));
            (genre.to_owned(), reason.or_else(one))
        }
        _ => text(&values.join(super::SEPARATOR), key == COMMENT && track),
    };
    Fit {
        values: Some(fitted)
            .filter(|text| !text.is_empty())
            .into_iter()
            .collect(),
        reason,
    }
}

/// Fit a text into its place, perhaps beside a track number.
fn text(text: &str, track: bool) -> (String, Option<&'static str>) {
    let Some(plain) = plain(text) else {
        return (String::new(), Some(CHARACTERS));
    };
    let room = if track { BESIDE_TRACK } else { ROOM };
    let cut: String = plain.chars().take(room).collect();
    let reason = if cut != plain && track {
        Some(tr_mark!(
            "ID3v1 has room for 28 characters of a comment beside a track number"
        ))
    } else if cut != plain {
        Some(tr_mark!("ID3v1 has room for 30 characters"))
    } else {
        (plain != text).then_some(CHARACTERS)
    };
    (cut.trim_end().to_owned(), reason)
}

/// What a track number leaves of a comment in a tag without one, if that is not all of it.
pub(super) fn beside_track(comment: &str) -> Option<String> {
    let cut: String = comment.chars().take(BESIDE_TRACK).collect();
    (cut != comment).then(|| cut.trim_end().to_owned())
}

/// The year that a date starts with.
fn year(date: &str) -> Option<&str> {
    let digits = date.bytes().take_while(u8::is_ascii_digit).count();
    (digits == 4).then(|| &date[..4])
}

/// The number of a genre.
fn genre(name: &str) -> Option<u8> {
    let mut genres = GENRES.iter();
    let number = genres.position(|genre| genre.eq_ignore_ascii_case(name))?;
    number.try_into().ok()
}

/// A text in Latin-1, the only characters there are. Punctuation that is there in another form
/// gets that. `None` if another character is missing.
fn plain(text: &str) -> Option<String> {
    let mut plain = String::new();
    for character in text.chars() {
        match character {
            '\u{2018}' | '\u{2019}' | '\u{2032}' => plain.push('\''),
            '\u{201c}' | '\u{201d}' | '\u{2033}' => plain.push('"'),
            '\u{2010}'..='\u{2014}' => plain.push('-'),
            '\u{2026}' => plain.push_str("..."),
            ' '..='~' | '\u{a0}'..='\u{ff}' => plain.push(character),
            _ if character.is_whitespace() => plain.push(' '),
            _ => return None,
        }
    }
    Some(plain)
}

impl Tag {
    pub(super) fn new() -> Self {
        let mut bytes = [0; LEN];
        bytes[..MARKER.len()].copy_from_slice(MARKER);
        bytes[LEN - 1] = NO_GENRE;
        Self(bytes)
    }

    /// Read the tag at the end of a file, if there is one.
    pub(super) fn read(file: &mut (impl Read + Seek)) -> io::Result<Option<Self>> {
        let mut end = file.seek(SeekFrom::End(0))?;
        let mut tag: Option<Self> = None;
        while let Some(found) = Self::before(file, end)? {
            end -= SIZE;
            match &mut tag {
                Some(tag) => tag.fill_in(&found),
                None => tag = Some(found),
            }
        }
        Ok(tag)
    }

    /// The tag that ends at this place of a file.
    fn before(file: &mut (impl Read + Seek), end: u64) -> io::Result<Option<Self>> {
        let mut bytes = [0; LEN + APE.1];
        let Some(start) = end.checked_sub(bytes.len() as u64) else {
            return Ok(None);
        };
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(&mut bytes)?;
        let tag: [u8; LEN] = bytes[APE.1..].try_into().expect("the length of a tag");
        // The marker can also be in the text of an APE tag, whose footer then ends the file.
        let ape = bytes.starts_with(APE.0) || tag[LEN - 32..].starts_with(APE.0);
        Ok((tag.starts_with(MARKER) && !ape).then_some(Self(tag)))
    }

    /// Take what this tag lacks from an earlier one.
    fn fill_in(&mut self, earlier: &Self) {
        for (key, values) in earlier.items().iter() {
            // A track would take the end of a long comment.
            let room = key != NUMBER || self.0[TRACK].iter().all(|byte| matches!(byte, 0 | b' '));
            if room && !self.items().contains(key) {
                self.set(key, &values.concat());
            }
        }
    }

    fn text(&self, key: &str) -> String {
        let mut place = place(key).expect("a text field");
        if key == COMMENT && self.track().is_some() {
            place.end = TRACK.start;
        }
        let bytes = &self.0[place];
        let end = bytes.iter().position(|&byte| byte == 0);
        let text = bytes[..end.unwrap_or(bytes.len())].iter();
        let text: String = text.map(|&byte| char::from(byte)).collect();
        text.trim_end().to_owned()
    }

    fn track(&self) -> Option<u8> {
        match self.0[TRACK] {
            [0, track] if track != 0 => Some(track),
            _ => None,
        }
    }

    /// The fields with a value.
    pub(super) fn items(&self) -> Items {
        let texts = [TITLE, ARTIST, ALBUM, YEAR, COMMENT];
        let texts = texts.map(|key| (key, self.text(key)));
        let track = self.track().map(|track| (NUMBER, track.to_string()));
        let genre = GENRES.get(usize::from(self.0[LEN - 1]));
        let genre = genre.map(|genre| (GENRE, (*genre).to_owned()));
        let items = texts.into_iter().chain(track).chain(genre);
        items.filter(|(_, text)| !text.is_empty()).collect()
    }

    /// Put a text that [fits](fit) into a field, or clear it.
    pub(super) fn set(&mut self, key: &str, text: &str) {
        match key {
            NUMBER => {
                let track = text.parse().unwrap_or(0);
                // Without a track, both bytes belong to the comment.
                if track != 0 || self.track().is_some() {
                    self.0[TRACK].copy_from_slice(&[0, track]);
                }
            }
            GENRE => self.0[LEN - 1] = genre(text).unwrap_or(NO_GENRE),
            _ => {
                let mut place = place(key).expect("a text field");
                if key == COMMENT && self.track().is_some() {
                    place.end = TRACK.start;
                }
                let bytes = &mut self.0[place];
                bytes.fill(0);
                // Characters of Latin-1 are its bytes.
                let text = text.chars().map(|c| u8::try_from(c).unwrap_or(b'?'));
                for (byte, character) in bytes.iter_mut().zip(text) {
                    *byte = character;
                }
            }
        }
    }

    /// Take the tag off the end of a file.
    pub(super) fn remove(path: &Path) -> io::Result<()> {
        let mut file = File::options().read(true).write(true).open(path)?;
        let start = Self::start(&mut file)?;
        file.set_len(start)
    }

    /// Replace the tag of a file, or add it at the end.
    pub(super) fn save(&self, path: &Path) -> io::Result<()> {
        let mut file = File::options().read(true).write(true).open(path)?;
        let start = Self::start(&mut file)?;
        file.write_all_at(&self.0, start)?;
        file.set_len(start + SIZE)
    }

    /// Where the tags at the end of a file start.
    pub(super) fn start(file: &mut (impl Read + Seek)) -> io::Result<u64> {
        let mut start = file.seek(SeekFrom::End(0))?;
        while Self::before(file, start)?.is_some() {
            start -= SIZE;
        }
        Ok(start)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn fitted(key: &str, value: &str, track: bool) -> String {
        fit(key, &[value.to_owned()], track).values.concat()
    }

    #[test]
    fn values_are_cut_and_converted_to_fit() {
        let long = "1234567890123456789012345678 0";
        for (key, value, expected) in [
            (TITLE, "Été", "Été"),
            (TITLE, long, long),
            (TITLE, &format!("{long}1"), long),
            (
                ARTIST,
                "\u{201c}A\u{201d} \u{2014} B\u{2026}",
                "\"A\" - B...",
            ),
            (ALBUM, "Łódź", ""),
            (COMMENT, "Two\nlines", "Two lines"),
            (YEAR, "2004-06-05", "2004"),
            (YEAR, "2004", "2004"),
            (YEAR, "Summer", ""),
            (NUMBER, "03", "3"),
            (NUMBER, "0", ""),
            (NUMBER, "256", ""),
            (NUMBER, "A1", ""),
            (GENRE, "rock", "Rock"),
            (GENRE, "Chamber Folk", ""),
        ] {
            assert_eq!(fitted(key, value, false), expected, "{key}: {value}");
        }
        // A track number takes two bytes, and the cut leaves no space at the end.
        let short = "1234567890123456789012345678";
        assert_eq!(fitted(COMMENT, long, true), short);
        assert_eq!(fitted(TITLE, long, true), long);
        let several = ["Rock", "Pop"].map(str::to_owned);
        assert_eq!(fit(GENRE, &several, false).values, ["Rock"]);
        assert!(fit(GENRE, &several, false).reason.is_some());
        let all = Fit {
            values: vec!["Rock; Pop".into()],
            reason: None,
        };
        assert_eq!(fit(ARTIST, &several, false), all);
        assert_eq!(fit(ARTIST, &[], false), Fit::default());
        // The one that has a number is better than nothing.
        let other = ["Chamber Folk", "Folk"].map(str::to_owned);
        assert_eq!(fit(GENRE, &other, false).values, ["Folk"]);
    }

    #[test]
    fn a_track_number_shares_the_comment_bytes() {
        let mut tag = Tag::new();
        assert_eq!(tag.items(), Items::default());
        tag.set(COMMENT, &"c".repeat(30));
        tag.set(NUMBER, "");
        assert_eq!(tag.items().get(COMMENT), ["c".repeat(30)]);
        tag.set(NUMBER, "12");
        assert_eq!(tag.items().get(COMMENT), ["c".repeat(28)]);
        assert_eq!(tag.items().get(NUMBER), ["12"]);
        tag.set(COMMENT, "Short");
        assert_eq!(tag.items().get(NUMBER), ["12"]);
        tag.set(NUMBER, "");
        assert_eq!(tag.items().get(COMMENT), ["Short"]);
        assert!(!tag.items().contains(NUMBER));
    }

    #[test]
    fn only_the_end_of_a_file_is_a_tag() {
        let read = |bytes: &[u8]| Tag::read(&mut Cursor::new(bytes)).unwrap().is_some();
        let tag = Tag::new().0;
        assert!(read(&[&[0; 3], &tag[..]].concat()));
        assert!(!read(&tag[..100]) && !read(&[&[0; 3], &tag[..], &[0]].concat()));
        // The footer of an APE tag at this very place.
        let mut ape = [0; LEN + 3];
        ape[..8].copy_from_slice(APE.0);
        assert!(!read(&ape));
    }
}
