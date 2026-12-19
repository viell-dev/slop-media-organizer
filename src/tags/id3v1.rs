//! The `ID3v1` tag: 128 bytes at the end of a file, with a few short fields.
//!
//! An edit changes the bytes of its own field, so that the others stay as another program wrote
//! them, whatever encoding and padding that uses.

use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    ops::Range,
    os::unix::fs::FileExt,
    path::Path,
};

use lofty::id3::v1::GENRES;

use super::{Error, Field, Items, TagKind};

const LEN: usize = 128;
const MARKER: &[u8; 3] = b"TAG";
/// The start of an APE footer, which has the marker in it, and how much of it comes before that.
const APE: (&[u8], usize) = (b"APETAGEX", 3);
/// The end of a Lyrics3 tag of either version, which comes right before an `ID3v1` tag.
const LYRICS: [&[u8; 9]; 2] = [b"LYRICS200", b"LYRICSEND"];
/// The byte of a genre that has no number.
const NO_GENRE: u8 = 255;
/// The bytes at the end of the comment that hold the track: a zero, then its number.
const TRACK: Range<usize> = 125..127;
/// The room for a comment beside a track number.
const BESIDE_TRACK: usize = 28;
/// Where a shortened text was at least cut off. Programs differ in how much of the comment they
/// use.
const SHORTEST_CUT: usize = 28;

pub(super) const TITLE: &str = "Title";
const ARTIST: &str = "Artist";
const ALBUM: &str = "Album";
const YEAR: &str = "Year";
pub(super) const COMMENT: &str = "Comment";
pub(super) const NUMBER: &str = "Track";
const GENRE: &str = "Genre";

#[derive(Eq, PartialEq)]
pub(super) struct Tag([u8; LEN]);

/// The name of the place for a field, if there is one. It serves as the key of the field.
pub(super) fn key(field: Field) -> Option<&'static str> {
    Some(match field {
        Field::Title => TITLE,
        Field::Artist => ARTIST,
        Field::Album => ALBUM,
        Field::Date => YEAR,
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

/// Fit the values of a field into its place, if it can hold any of them. Also returned is whether
/// they say more than that. A comment has less room beside a track number.
pub(super) fn fit(key: &str, values: &[String], track: bool) -> (Vec<String>, bool) {
    let Some(first) = values.first() else {
        return (Vec::new(), false);
    };
    let kept = |text: Option<String>, more: bool| {
        let text = text.filter(|text| !text.is_empty());
        let loses = more || text.is_none();
        (text.into_iter().collect(), loses)
    };
    match key {
        // The day is not lost: only the year is asked for.
        YEAR => kept(year(first).map(str::to_owned), false),
        NUMBER => {
            let number = first.parse().ok().filter(|number: &u8| *number != 0);
            kept(number.map(|number| number.to_string()), false)
        }
        GENRE => {
            let name = genre(first).map(|number| GENRES[usize::from(number)].to_owned());
            kept(name, values.len() > 1)
        }
        _ => {
            let room = if key == COMMENT && track {
                BESIDE_TRACK
            } else {
                30
            };
            let whole = values.join(super::SEPARATOR);
            let plain = plain(&whole);
            let cut = plain.as_ref().map(|text| {
                let text: String = text.chars().take(room).collect();
                text.trim_end().to_owned()
            });
            let more = cut.as_deref() != Some(whole.trim_end());
            kept(cut, more)
        }
    }
}

/// What a track number leaves of a comment in a tag without one, if that is not all of it.
pub(super) fn beside_track(comment: &str) -> Option<String> {
    let cut: String = comment.chars().take(BESIDE_TRACK).collect();
    (cut != comment).then(|| cut.trim_end().to_owned())
}

/// Whether a field that has `old` has what fits of a value, `fitted`. Other programs may have cut
/// a text earlier.
pub(super) fn same(key: &str, old: &str, fitted: &str) -> bool {
    old == fitted
        || matches!(key, TITLE | ARTIST | ALBUM | COMMENT)
            && old.chars().count() >= SHORTEST_CUT
            && fitted.starts_with(old)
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
        let mut end = [0; LEN + APE.1];
        let Some(start) = file.seek(SeekFrom::End(0))?.checked_sub(end.len() as u64) else {
            return Ok(None);
        };
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(&mut end)?;
        let tag: [u8; LEN] = end[APE.1..].try_into().expect("the length of a tag");
        // The marker can also be in the text of an APE tag, whose footer then ends the file.
        let ape = end.starts_with(APE.0) || tag[LEN - 32..].starts_with(APE.0);
        Ok((tag.starts_with(MARKER) && !ape).then_some(Self(tag)))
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

    /// Take the tag off the end of a file, with the copies that some programs left before it.
    pub(super) fn remove(&self, path: &Path) -> super::Result<()> {
        let mut file = File::options().read(true).write(true).open(path)?;
        while Self::read(&mut file)?.as_ref() == Some(self) {
            let end = file.metadata()?.len() - LEN as u64;
            let mut before = [0; 9];
            file.read_exact_at(&mut before, end.saturating_sub(9))?;
            if LYRICS.contains(&&before) {
                let reason = "the file has Lyrics3 text, which is only found with it";
                return Err(Error::NotRemoved(TagKind::Id3v1, reason));
            }
            file.set_len(end)?;
        }
        Ok(())
    }

    /// Replace the tag of a file, or add it at the end.
    pub(super) fn save(&self, path: &Path) -> io::Result<()> {
        let mut file = File::options().read(true).write(true).open(path)?;
        let replaced = Self::read(&mut file)?.is_some();
        let end = file.metadata()?.len();
        let start = if replaced { end - LEN as u64 } else { end };
        file.write_all_at(&self.0, start)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn fitted(key: &str, value: &str, track: bool) -> (String, bool) {
        let (text, loses) = fit(key, &[value.to_owned()], track);
        (text.concat(), loses)
    }

    #[test]
    fn values_are_cut_and_converted_to_fit() {
        let long = "1234567890123456789012345678 0";
        for (key, value, expected, loses) in [
            (TITLE, "Été", "Été", false),
            (TITLE, long, long, false),
            (TITLE, &format!("{long}1"), long, true),
            (
                ARTIST,
                "\u{201c}A\u{201d} \u{2014} B\u{2026}",
                "\"A\" - B...",
                true,
            ),
            (ALBUM, "Łódź", "", true),
            (COMMENT, "Two\nlines", "Two lines", true),
            (YEAR, "2004-06-05", "2004", false),
            (YEAR, "2004", "2004", false),
            (YEAR, "Summer", "", true),
            (NUMBER, "03", "3", false),
            (NUMBER, "0", "", true),
            (NUMBER, "256", "", true),
            (NUMBER, "A1", "", true),
            (GENRE, "rock", "Rock", false),
            (GENRE, "Chamber Folk", "", true),
        ] {
            let expected = (expected.to_owned(), loses);
            assert_eq!(fitted(key, value, false), expected, "{key}: {value}");
        }
        // A track number takes two bytes, and the cut leaves no space at the end.
        let short = "1234567890123456789012345678";
        assert_eq!(fitted(COMMENT, long, true), (short.to_owned(), true));
        assert_eq!(fitted(TITLE, long, true), (long.to_owned(), false));
        let several = ["Rock", "Pop"].map(str::to_owned);
        assert_eq!(fit(GENRE, &several, false), (vec!["Rock".to_owned()], true));
        assert_eq!(
            fit(ARTIST, &several, false),
            (vec!["Rock; Pop".to_owned()], false)
        );
        assert_eq!(fit(ARTIST, &[], false), (Vec::new(), false));

        assert!(same(TITLE, "1234567890123456789012345678", long));
        assert!(!same(TITLE, "1234", long) && !same(YEAR, "", "2004"));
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
