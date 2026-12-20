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
    os::unix::fs::FileExt,
    path::Path,
};

use lofty::{
    id3::{lyrics3::v2::Lyrics3v2Tag, v1::GENRES},
    mpeg::MpegFile,
};

use super::{Error, Field, Items, TagKind};

const LEN: usize = 128;
const SIZE: u64 = LEN as u64;
const MARKER: &[u8; 3] = b"TAG";
/// The start of an APE footer, which has the marker in it, and how much of it comes before that.
const APE: (&[u8], usize) = (b"APETAGEX", 3);
/// The start of a Lyrics3 tag, which comes right before an `ID3v1` tag and is only found with it.
const LYRICS: &[u8] = b"LYRICSBEGIN";
/// The end of the older version of one, which has up to 5100 bytes in between.
const LYRICS_END: (&[u8], u64) = (b"LYRICSEND", 5100);
/// The end of the newer version of one, after six digits with the size of what is before them.
const LYRICS_SIZED: &[u8] = b"LYRICS200";
/// The byte of a genre that has no number.
const NO_GENRE: u8 = 255;
/// The bytes at the end of the comment that hold the track: a zero, then its number.
const TRACK: Range<usize> = 125..127;
/// The room for a comment beside a track number.
const BESIDE_TRACK: usize = 28;

pub(super) const TITLE: &str = "Title";
const ARTIST: &str = "Artist";
const ALBUM: &str = "Album";
const YEAR: &str = "Year";
pub(super) const COMMENT: &str = "Comment";
pub(super) const NUMBER: &str = "Track";
const GENRE: &str = "Genre";

pub(super) struct Tag {
    bytes: [u8; LEN],
    /// What the file has in a Lyrics3 tag that is removed together with this one.
    lyrics: Vec<(&'static str, String)>,
}

impl From<[u8; LEN]> for Tag {
    fn from(bytes: [u8; LEN]) -> Self {
        let lyrics = Vec::new();
        Self { bytes, lyrics }
    }
}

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

/// Fit the values of a field into its place, if it can hold any of them. A comment has less room
/// beside a track number.
pub(super) fn fit(key: &str, values: &[String], track: bool) -> Vec<String> {
    let Some(first) = values.first() else {
        return Vec::new();
    };
    let fitted = match key {
        YEAR => year(first).map(str::to_owned),
        NUMBER => {
            let number = first.parse().ok().filter(|number: &u8| *number != 0);
            number.map(|number| number.to_string())
        }
        GENRE => genre(first).map(|number| GENRES[usize::from(number)].to_owned()),
        _ => {
            let room = if key == COMMENT && track {
                BESIDE_TRACK
            } else {
                30
            };
            plain(&values.join(super::SEPARATOR)).map(|text| {
                let text: String = text.chars().take(room).collect();
                text.trim_end().to_owned()
            })
        }
    };
    fitted.into_iter().filter(|text| !text.is_empty()).collect()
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
        Self::from(bytes)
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
        Ok((tag.starts_with(MARKER) && !ape).then(|| Self::from(tag)))
    }

    /// Take what this tag lacks from an earlier one.
    fn fill_in(&mut self, earlier: &Self) {
        for (key, values) in earlier.items().iter() {
            // A track would take the end of a long comment.
            let room = key != NUMBER
                || self.bytes[TRACK]
                    .iter()
                    .all(|byte| matches!(byte, 0 | b' '));
            if room && !self.items().contains(key) {
                self.set(key, &values.concat());
            }
        }
    }

    /// Note what is in the Lyrics3 tag of the file, as that goes with this one.
    pub(super) fn note_lyrics(&mut self, file: &MpegFile) {
        let none = Lyrics3v2Tag::default();
        let sized = file.lyrics3v2().unwrap_or(&none);
        let lyrics = file.lyrics3().map(|tag| &tag.lyrics);
        let images = sized.images.iter().map(|image| image.filename.clone());
        // The rest are longer forms of the title, artist and album.
        let texts = [
            ("Lyrics3 lyrics", sized.lyrics.as_ref().or(lyrics).cloned()),
            ("Lyrics3 author", sized.author.clone()),
            ("Lyrics3 information", sized.info.clone()),
            (
                "Lyrics3 images",
                Some(images.collect::<Vec<_>>().join("; ")),
            ),
        ];
        let texts = texts
            .into_iter()
            .filter_map(|(key, text)| Some((key, text?)));
        self.lyrics = texts.filter(|(_, text)| !text.trim().is_empty()).collect();
    }

    fn text(&self, key: &str) -> String {
        let mut place = place(key).expect("a text field");
        if key == COMMENT && self.track().is_some() {
            place.end = TRACK.start;
        }
        let bytes = &self.bytes[place];
        let end = bytes.iter().position(|&byte| byte == 0);
        let text = bytes[..end.unwrap_or(bytes.len())].iter();
        let text: String = text.map(|&byte| char::from(byte)).collect();
        text.trim_end().to_owned()
    }

    fn track(&self) -> Option<u8> {
        match self.bytes[TRACK] {
            [0, track] if track != 0 => Some(track),
            _ => None,
        }
    }

    /// The fields with a value.
    pub(super) fn items(&self) -> Items {
        let texts = [TITLE, ARTIST, ALBUM, YEAR, COMMENT];
        let texts = texts.map(|key| (key, self.text(key)));
        let track = self.track().map(|track| (NUMBER, track.to_string()));
        let genre = GENRES.get(usize::from(self.bytes[LEN - 1]));
        let genre = genre.map(|genre| (GENRE, (*genre).to_owned()));
        let items = texts.into_iter().chain(track).chain(genre);
        let items = items.chain(self.lyrics.iter().cloned());
        items.filter(|(_, text)| !text.is_empty()).collect()
    }

    /// Put a text that [fits](fit) into a field, or clear it.
    pub(super) fn set(&mut self, key: &str, text: &str) {
        match key {
            NUMBER => {
                let track = text.parse().unwrap_or(0);
                // Without a track, both bytes belong to the comment.
                if track != 0 || self.track().is_some() {
                    self.bytes[TRACK].copy_from_slice(&[0, track]);
                }
            }
            GENRE => self.bytes[LEN - 1] = genre(text).unwrap_or(NO_GENRE),
            _ => {
                let mut place = place(key).expect("a text field");
                if key == COMMENT && self.track().is_some() {
                    place.end = TRACK.start;
                }
                let bytes = &mut self.bytes[place];
                bytes.fill(0);
                // Characters of Latin-1 are its bytes.
                let text = text.chars().map(|c| u8::try_from(c).unwrap_or(b'?'));
                for (byte, character) in bytes.iter_mut().zip(text) {
                    *byte = character;
                }
            }
        }
    }

    /// Take the tag off the end of a file, together with a Lyrics3 tag.
    pub(super) fn remove(path: &Path) -> super::Result<()> {
        let mut file = File::options().read(true).write(true).open(path)?;
        let mut end = Self::start(&mut file)?;
        while let Some(start) = lyrics(&file, end)? {
            file.set_len(start)?;
            end = Self::start(&mut file)?;
        }
        Ok(file.set_len(end)?)
    }

    /// Replace the tag of a file, or add it at the end.
    pub(super) fn save(&self, path: &Path) -> io::Result<()> {
        let mut file = File::options().read(true).write(true).open(path)?;
        let start = Self::start(&mut file)?;
        file.write_all_at(&self.bytes, start)?;
        file.set_len(start + SIZE)
    }

    /// Where the tags at the end of a file start.
    fn start(file: &mut File) -> io::Result<u64> {
        let mut start = file.metadata()?.len();
        while Self::before(file, start)?.is_some() {
            start -= SIZE;
        }
        Ok(start)
    }
}

/// Where the Lyrics3 tag starts that ends at this place of a file, if there is one.
fn lyrics(file: &File, end: u64) -> super::Result<Option<u64>> {
    let read = |start: u64, length: u64| {
        let mut bytes = Vec::new();
        let mut file = file;
        file.seek(SeekFrom::Start(start))?;
        file.take(length).read_to_end(&mut bytes)?;
        io::Result::Ok(bytes)
    };
    let (marker, most) = LYRICS_END;
    let around = (LYRICS.len() + marker.len()) as u64;
    let last = end.saturating_sub(most + around);
    let bytes = read(last, end - last)?;
    let start = if let Some(text) = bytes.strip_suffix(marker) {
        let start = text.windows(LYRICS.len()).rposition(|text| text == LYRICS);
        start.map(|start| last + start as u64)
    } else if let Some(sized) = bytes.strip_suffix(LYRICS_SIZED) {
        let size = sized
            .last_chunk::<6>()
            .and_then(|size| str::from_utf8(size).ok());
        let size = size.and_then(|size| size.parse::<u64>().ok());
        let start = size.and_then(|size| (last + sized.len() as u64 - 6).checked_sub(size));
        let found = |start: &u64| Ok::<_, io::Error>(read(*start, LYRICS.len() as u64)? == LYRICS);
        match start {
            Some(start) if found(&start)? => Some(start),
            _ => None,
        }
    } else {
        return Ok(None);
    };
    let reason = "the start of the Lyrics3 text before it is missing";
    let start = start.ok_or(Error::NotRemoved(TagKind::Id3v1, reason))?;
    Ok(Some(start))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn fitted(key: &str, value: &str, track: bool) -> String {
        fit(key, &[value.to_owned()], track).concat()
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
        assert_eq!(fit(GENRE, &several, false), ["Rock"]);
        assert_eq!(fit(ARTIST, &several, false), ["Rock; Pop"]);
        assert_eq!(fit(ARTIST, &[], false), [""; 0]);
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
        let tag = Tag::new().bytes;
        assert!(read(&[&[0; 3], &tag[..]].concat()));
        assert!(!read(&tag[..100]) && !read(&[&[0; 3], &tag[..], &[0]].concat()));
        // The footer of an APE tag at this very place.
        let mut ape = [0; LEN + 3];
        ape[..8].copy_from_slice(APE.0);
        assert!(!read(&ape));
    }
}
