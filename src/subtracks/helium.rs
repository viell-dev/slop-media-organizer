//! The field of Helium Music Manager for the songs in a recording. It has only the length of each
//! song, in whole seconds.

use std::{collections::BTreeMap, fmt::Write as _, ops::Range, time::Duration};

use super::{Placed, Position, Song, Songs, put};
use crate::tags::{Field, Fields, SEPARATOR};
use crate::tr_mark;

/// The elements that have a tag of their own here, and whether they are numbers.
const TAGS: [(&str, Field, bool); 8] = [
    ("Title", Field::Title, false),
    ("Artist", Field::Artist, false),
    ("Genre", Field::Genre, false),
    ("RecordingYear", Field::RecordingDate, true),
    ("CurrentCD", Field::DiscNumber, true),
    ("TotalCD", Field::DiscTotal, true),
    ("BPM", Field::Bpm, true),
    ("ISRC", Field::Isrc, false),
];

/// Read at least two songs. The last can have no length, as it goes to the end of the file.
#[must_use]
pub fn read(text: &str) -> Option<Songs> {
    parse(text).filter(|list| list.songs.len() > 1)
}

/// A list with just one song can be read too, even though it lists no subtracks.
pub(super) fn parse(text: &str) -> Option<Songs> {
    let mut songs = Vec::new();
    let mut start = 0_u64;
    let mut tracks = (1..).zip(elements(text, TRACK)).peekable();
    while let Some((number, track)) = tracks.next() {
        let mut values = Fields::new();
        for (name, field, is_number) in TAGS {
            // It writes a zero for a number that is not known.
            let value = elements(track, name).next().map(plain);
            if let Some(value) = value.filter(|value| !is_number || value != "0") {
                put(&mut values, field, &value);
            }
        }
        put(&mut values, Field::TrackNumber, &format!("{number}"));
        songs.push(Song {
            start: Position::millis(start.checked_mul(1000)?),
            values,
        });
        let Some(length) = elements(track, LENGTH).next() else {
            if tracks.peek().is_some() || track.contains("<SongLength") {
                return None;
            }
            break;
        };
        let length: u64 = length.trim().parse().ok().filter(|&length| length > 0)?;
        start = start.checked_add(length)?;
    }
    let shared = Fields::new();
    (!songs.is_empty()).then_some(Songs { shared, songs })
}

/// Give songs these values, by their number. There is no place for every field. What cannot be
/// written stays as it was, as does everything else.
///
/// `text` is one that can be read.
pub(crate) fn edit(text: &str, edits: &BTreeMap<u32, Fields>) -> String {
    let mut text = text.to_owned();
    for (number, fields) in edits {
        for (name, field, is_number) in TAGS {
            let Some(values) = fields.get(&field) else {
                continue;
            };
            let value = values.join(SEPARATOR);
            let value = match (field, value.get(..4)) {
                (Field::RecordingDate, Some(year)) => year.to_owned(),
                _ => value,
            };
            let value = match value.as_str() {
                "" if is_number => "0".to_owned(),
                digits if is_number && !digits.bytes().all(|digit| digit.is_ascii_digit()) => {
                    continue;
                }
                value => escaped(value),
            };
            let before = usize::try_from(*number).unwrap_or(0).checked_sub(1);
            let song = before.and_then(|before| places(&text, TRACK).nth(before));
            let Some(song) = song else {
                continue;
            };
            let old = places(&text[song.clone()], name).next();
            if let Some(old) = old {
                text.replace_range(song.start + old.start..song.start + old.end, &value);
            } else if !values.is_empty() {
                text.insert_str(song.end, &format!("<{name}>{value}</{name}>\n"));
            }
        }
    }
    text
}

/// The elements of a song that say how long it is, and of the list around it.
const LENGTH: &str = "SongLength";
const TRACK: &str = "Track";

/// Whether the field can have songs that start there in a recording of this `length`: the first one
/// at the start itself, each in a later second than the one before, and the last one before the end.
fn has_room(songs: &[Placed], length: Duration) -> bool {
    let starts: Vec<_> = songs.iter().map(|song| seconds(song.start)).collect();
    let is_first = songs
        .first()
        .is_some_and(|song| song.start == Position::START);
    let is_within = |last: &u64| Duration::from_secs(*last) < length;
    is_first && starts.is_sorted_by(|one, next| one < next) && starts.last().is_some_and(is_within)
}

/// The nearest whole second.
fn seconds(place: Position) -> u64 {
    let place = place.time();
    place.as_secs() + u64::from(place.subsec_millis() >= 500)
}

/// Give a recording of this `length` other songs. Those that the field has already keep everything
/// that it says about them. `None` if it has [no room](has_room) for them.
///
/// `text` is one that can be read.
pub(crate) fn arrange(text: &str, songs: &[Placed], length: Duration) -> Option<String> {
    if !has_room(songs, length) {
        return None;
    }
    let starts = || songs.iter().map(|song| song.start);
    let (open, close) = (TRACK.len() + 2, TRACK.len() + 3);
    let tracks = places(text, TRACK).map(|track| track.start - open..track.end + close);
    let tracks: Vec<_> = tracks.collect();
    let [first, second, ..] = &tracks[..] else {
        return None;
    };
    let empty = emptied(&text[first.clone()]);
    let end = Position::millis(u64::try_from(length.as_millis()).ok()?);
    let ends = starts().skip(1).chain([end]).map(seconds);
    let songs = songs.iter().zip(ends).map(|(song, end)| {
        let was = song.place_before().and_then(|was| tracks.get(was));
        let mut track = was.map_or_else(|| empty.clone(), |was| text[was.clone()].to_owned());
        let length = end.saturating_sub(seconds(song.start)).max(1);
        let place = places(&track, LENGTH).next();
        if let Some(place) = place {
            track.replace_range(place, &length.to_string());
        } else {
            // The former last song can now have another after it.
            let line = if track.contains("\r\n") { "\r\n" } else { "\n" };
            let element = format!("<SongLength>{length}</SongLength>{line}");
            track.insert_str(track.len() - close, &element);
        }
        track
    });
    let songs: Vec<_> = songs.collect();
    let last = tracks.last()?;
    let songs = songs.join(&text[first.end..second.start]);
    Some(format!(
        "{}{songs}{}",
        &text[..first.start],
        &text[last.end..]
    ))
}

/// A song with the same elements that says nothing yet.
fn emptied(track: &str) -> String {
    let mut empty = String::with_capacity(track.len());
    let mut rest = track.strip_prefix("<Track>").unwrap_or(track);
    empty.push_str(&track[..track.len() - rest.len()]);
    while let Some((name, content)) = element(rest) {
        let value = &rest[content.clone()];
        let known = TAGS.iter().find(|(known, ..)| *known == name);
        let is_number = known.is_none_or(|(.., is_number)| *is_number)
            && !value.is_empty()
            && value.bytes().all(|digit| digit.is_ascii_digit());
        empty.push_str(&rest[..content.start]);
        empty.push_str(if is_number { "0" } else { "" });
        rest = &rest[content.end..];
    }
    empty + rest
}

/// The name of the first element, and where its content is.
fn element(text: &str) -> Option<(&str, Range<usize>)> {
    let mut at = 0;
    loop {
        let open = at + text[at..].find('<')? + 1;
        let end = open + text[open..].find('>')?;
        // It can have attributes, and be closed already.
        let tag = &text[open..end];
        let name = tag.split_whitespace().next().unwrap_or_default();
        let close = text[end..].find(&format!("</{name}>"));
        if let Some(length) = close.filter(|_| !tag.ends_with('/')) {
            return Some((name, end + 1..end + length));
        }
        at = end;
    }
}

/// What the songs have that is no value of a tag here, each as a line for the user.
pub(crate) fn unknown(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for (number, track) in (1..).zip(elements(text, TRACK)) {
        let mut rest = track;
        while let Some((name, content)) = element(rest) {
            let value = plain(&rest[content.clone()]);
            let is_known = name == LENGTH || TAGS.iter().any(|(known, ..)| *known == name);
            if !is_known && !matches!(value.trim(), "" | "0") {
                lines.push(format!("{number}. {name}: {}", value.trim()));
            }
            rest = &rest[content.end..];
        }
    }
    lines
}

/// Whether the field has an element for a field of a song.
pub(crate) fn has_place(field: Field) -> bool {
    TAGS.iter().any(|(_, known, _)| *known == field)
}

/// Why the field does not hold a value of a song as it is, if so.
pub(crate) fn misfit(field: Field, value: &str) -> Option<&'static str> {
    let known = TAGS.iter().find(|(_, known, _)| *known == field);
    let Some((_, _, is_number)) = known else {
        return Some(tr_mark!(
            "This list has no place for this tag of a subtrack"
        ));
    };
    let is_whole = !value.is_empty() && value.bytes().all(|digit| digit.is_ascii_digit());
    if field == Field::RecordingDate && !(is_whole && value.len() <= 4) {
        Some(tr_mark!("This list has only the year"))
    } else if *is_number && (!is_whole || value == "0") {
        Some(tr_mark!("This list has only whole numbers, and none for 0"))
    } else {
        None
    }
}

/// A text as Helium writes it, also with an escape for each space.
fn escaped(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            ' ' | '\t' | '\n' | '\r' => {
                let _ = write!(escaped, "&#{};", u32::from(character));
            }
            _ => escaped.push(character),
        }
    }
    escaped
}

/// What is in each element with this name. Helium writes none with attributes.
fn elements<'a>(text: &'a str, name: &str) -> impl Iterator<Item = &'a str> {
    places(text, name).map(|place| &text[place])
}

/// Where the content of each element with this name is.
fn places<'a>(text: &'a str, name: &str) -> impl Iterator<Item = Range<usize>> + use<'a> {
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    let mut at = 0;
    std::iter::from_fn(move || {
        let start = at + text[at..].find(&open)? + open.len();
        let end = start + text[start..].find(&close)?;
        at = end + close.len();
        Some(start..end)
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
    fn new_songs_have_the_same_elements_and_say_nothing() {
        let text = TWO.replacen(
            "<BPM>",
            "<Mark kind=\"a\">x</Mark>\n<Gap/>\n<Note>A&amp;B</Note>\n<BPM>",
            1,
        );
        let place = |start, was| Placed {
            start: Position::millis(start),
            was,
        };
        let songs = [place(0, None), place(9_600, Some(2))];
        let now = arrange(&text, &songs, Duration::from_secs(50)).unwrap();
        let empty = "<Track>\n<Artist></Artist>\n<RecordingYear>0</RecordingYear>\n<Title></Title>\n\
            <CurrentCD>0</CurrentCD>\n<Mark kind=\"a\"></Mark>\n<Gap/>\n<Note></Note>\n<BPM>0</BPM>\n\
            <SongLength>10</SongLength>\n<Rating>0</Rating>\n</Track>";
        let (_, second) = TWO.split_once("</Track>\n").unwrap();
        let expected = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Tracks>\n{empty}\n{}",
            second.replace("61", "40")
        );
        assert_eq!(now, expected);
        assert_eq!(unknown(&text), ["1. Mark: x", "1. Note: A&B"]);
        assert_eq!(unknown(&now), [""; 0]);
    }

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
    fn only_the_elements_of_a_value_change() {
        let edit = |number, field, value: &str| {
            let values = Some(value).filter(|value| !value.is_empty());
            let values = values.map(str::to_owned).into_iter().collect();
            let edits = BTreeMap::from([(number, Fields::from([(field, values)]))]);
            edit(TWO, &edits)
        };
        for (number, field, value, from, to) in [
            (
                1,
                Field::Artist,
                "A <B>",
                "Nora&#32;Vale",
                "A&#32;&lt;B&gt;",
            ),
            (1, Field::Artist, "", "Nora&#32;Vale", ""),
            (1, Field::Bpm, "121", "<BPM>0", "<BPM>121"),
            (1, Field::Bpm, "121.5", "", ""),
            (1, Field::DiscNumber, "", "<CurrentCD>1", "<CurrentCD>0"),
            (1, Field::RecordingDate, "2011-03-04", "2009", "2011"),
            (2, Field::Artist, "Ada", "<Artist></", "<Artist>Ada</"),
            (
                2,
                Field::Genre,
                "Folk",
                "<SongLength>61</SongLength>\n",
                "<SongLength>61</SongLength>\n<Genre>Folk</Genre>\n",
            ),
            (2, Field::Genre, "", "", ""),
            (2, Field::Rating, "4", "", ""),
            (3, Field::Title, "There is none", "", ""),
        ] {
            let expected = TWO.replacen(from, to, 1);
            assert_eq!(edit(number, field, value), expected, "{field:?} {value}");
        }
        let title = "Salt & <Wire> \"one\" 'two'\n三";
        let edited = edit(2, Field::Title, title);
        assert_eq!(
            read(&edited).unwrap().songs[1].values[&Field::Title],
            [title]
        );
    }

    #[test]
    fn a_missing_start_or_a_bad_length_leaves_no_list() {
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
