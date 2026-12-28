//! The field of Helium Music Manager for the songs in a recording. It has only the length of each
//! song, in whole seconds.

use super::{Position, Song, Songs, put};
use crate::tags::{Field, Fields};

/// The elements that have a tag of their own here.
const TAGS: [(&str, Field); 8] = [
    ("Title", Field::Title),
    ("Artist", Field::Artist),
    ("Genre", Field::Genre),
    ("RecordingYear", Field::RecordingDate),
    ("CurrentCD", Field::DiscNumber),
    ("TotalCD", Field::DiscTotal),
    ("BPM", Field::Bpm),
    ("ISRC", Field::Isrc),
];

/// Read the songs, or nothing if the text has no two of them with a length.
#[must_use]
pub fn read(text: &str) -> Option<Songs> {
    let mut songs = Vec::new();
    let mut start = 0_u64;
    for (number, track) in (1..).zip(elements(text, "Track")) {
        let mut values = Fields::new();
        for (name, field) in TAGS {
            // It writes a zero for a number that is not known.
            let value = elements(track, name).next().map(plain);
            if let Some(value) = value.filter(|value| value != "0") {
                put(&mut values, field, &value);
            }
        }
        put(&mut values, Field::TrackNumber, &format!("{number}"));
        songs.push(Song {
            start: Position::millis(start.checked_mul(1000)?),
            values,
        });
        let length = elements(track, "SongLength").next()?;
        let length: u64 = length.trim().parse().ok().filter(|&length| length > 0)?;
        start = start.checked_add(length)?;
    }
    let shared = Fields::new();
    (songs.len() > 1).then_some(Songs { shared, songs })
}

/// What is in each element with this name. Helium writes none with attributes.
fn elements<'a>(text: &'a str, name: &str) -> impl Iterator<Item = &'a str> {
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    let mut rest = text;
    std::iter::from_fn(move || {
        let (_, inside) = rest.split_once(&open)?;
        let (inside, after) = inside.split_once(&close)?;
        rest = after;
        Some(inside)
    })
}

/// A text without the escapes of XML, such as `&#32;` for a space.
fn plain(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        plain.push_str(before);
        let known = after.split_once(';').and_then(|(name, after)| {
            let character = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let code = name.strip_prefix('#')?;
                    let code = match code.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16),
                        None => code.parse(),
                    };
                    char::from_u32(code.ok()?)?
                }
            };
            Some((character, after))
        });
        let (character, after) = known.unwrap_or(('&', after));
        plain.push(character);
        rest = after;
    }
    plain + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Tracks>\n<Track>\n\
        <Artist>Nora&#32;Vale</Artist>\n<RecordingYear>2009</RecordingYear>\n\
        <Title>Salt&#32;&amp;&#x20;Wire</Title>\n<CurrentCD>1</CurrentCD>\n<BPM>0</BPM>\n\
        <SongLength>242</SongLength>\n<Rating>0</Rating>\n</Track>\n<Track>\n\
        <Artist></Artist>\n<Title>R&D; &unknown;</Title>\n<SongLength>61</SongLength>\n\
        </Track>\n</Tracks>";

    #[test]
    fn songs_start_where_the_ones_before_end() {
        let Songs { shared, songs } = read(TWO).unwrap();
        assert!(shared.is_empty());
        let starts: Vec<_> = songs.iter().map(|song| song.start).collect();
        assert_eq!(starts, [Position::START, Position::millis(242_000)]);
        let values = |song: &Song| -> Vec<_> {
            let values = song.values.iter();
            values
                .map(|(field, value)| (*field, value.join("|")))
                .collect()
        };
        let expected = [
            (Field::Title, "Salt & Wire"),
            (Field::Artist, "Nora Vale"),
            (Field::TrackNumber, "1"),
            (Field::DiscNumber, "1"),
            (Field::RecordingDate, "2009"),
        ];
        assert_eq!(
            values(&songs[0]),
            expected.map(|(field, value)| (field, value.to_owned()))
        );
        let expected = [(Field::Title, "R&D; &unknown;"), (Field::TrackNumber, "2")];
        assert_eq!(
            values(&songs[1]),
            expected.map(|(field, value)| (field, value.to_owned()))
        );
    }

    #[test]
    fn without_all_lengths_there_are_no_songs() {
        for (from, to) in [
            ("<SongLength>242</SongLength>", ""),
            ("242", "0"),
            ("242", "long"),
            ("242", "18446744073709551615"),
            ("<Title>", "</Track>"),
        ] {
            assert_eq!(read(&TWO.replacen(from, to, 1)), None, "{to}");
        }
        let (one, _) = TWO.split_once("</Track>").unwrap();
        assert_eq!(read(&format!("{one}</Track>")), None);
        assert_eq!(read(""), None);
    }
}
