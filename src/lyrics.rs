//! Lyrics whose lines have times, as in `[00:12.34]First line`, for a view that moves with the song.
//!
//! The times are those of LRC files. Most programs also store them that way in a field for plain
//! lyrics.

use std::{
    borrow::Cow,
    fs::File,
    io::{self, Read},
    ops::Range,
    path::{Path, PathBuf},
    time::Duration,
};

use crate::{encoding::decode, tr};

/// The largest file that is read, in bytes. Real ones have a few kilobytes.
const LARGEST: usize = 1 << 20;

/// How many bytes and lines of lyrics are shown at most, which is enough for a talk of an hour. The
/// time for the layout of a text grows with the one times the other.
const MOST_SHOWN: usize = 1 << 16;
const MOST_LINES: usize = 3000;

/// What a line at the start of an LRC file can say about it, other than its offset.
const ABOUT: [&str; 12] = [
    "ti", "ar", "al", "au", "lr", "by", "re", "tool", "ve", "length", "la", "id",
];

/// The text of a song, without the times of its lines.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Lyrics {
    text: String,
    /// The lines with times, in the order of both the times and the text.
    lines: Vec<Line>,
}

/// A line with a time, together with the lines without one that follow it.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Line {
    start: Duration,
    /// Its bytes in the text, without the break at its end.
    place: Range<usize>,
}

impl Lyrics {
    /// Take these lyrics apart. A text without times stays as it is, and so does one whose lines come
    /// again so often that it would be larger than any lyrics are.
    #[must_use]
    pub fn new(text: &str) -> Self {
        let text = in_lines(text);
        let mut before = Vec::new();
        // Each line with a time, and what follows it without one.
        let mut timed: Vec<(Vec<Duration>, String)> = Vec::new();
        let mut offset = 0;
        for line in text.lines() {
            let (starts, rest) = starts(line);
            if !starts.is_empty() {
                timed.push((starts, without_words(rest)));
            } else if let Some((name, value)) = said(line) {
                if name.eq_ignore_ascii_case("offset") {
                    offset = value.parse().unwrap_or(offset);
                }
            } else if let Some((_, text)) = timed.last_mut() {
                text.push('\n');
                text.push_str(line.trim());
            } else {
                before.push(line.trim());
            }
        }
        let lengths = timed.iter();
        let lengths = lengths.map(|(starts, text)| starts.len() * (text.len() + 1));
        if timed.is_empty() || lengths.sum::<usize>() > LARGEST {
            return Self {
                text: text.into_owned(),
                lines: Vec::new(),
            };
        }
        // A chorus can have the times of all its places.
        let mut lines: Vec<_> = timed
            .iter()
            .flat_map(|(starts, text)| starts.iter().map(move |start| (*start, &text[..])))
            .collect();
        lines.sort_by_key(|(start, _)| *start);

        let mut lyrics = Self::default();
        let before = before.join("\n");
        if !before.trim().is_empty() {
            lyrics.text = format!("{}\n", before.trim_matches('\n'));
        }
        let mut last = "";
        for (index, (start, text)) in lines.into_iter().enumerate() {
            let line = text.trim_end();
            if index > 0 {
                lyrics.text.push('\n');
            }
            // An empty line goes between verses, whether it has a time or not.
            let had_words = !last.trim_end().is_empty();
            if had_words && last.ends_with('\n') && !line.is_empty() {
                lyrics.text.push('\n');
            }
            last = text;
            let from = lyrics.text.len();
            lyrics.text.push_str(line);
            lyrics.lines.push(Line {
                start: earlier(start, offset),
                place: from..lyrics.text.len(),
            });
        }
        lyrics
    }

    /// Keep only the start of a text that is so long that the window would stand still for its layout.
    /// Says whether there was more.
    pub fn shorten(&mut self) -> bool {
        let mut breaks = self.text.match_indices('\n').map(|(at, _)| at);
        let last = breaks.nth(MOST_LINES - 1).unwrap_or(self.text.len());
        let end = self.text.floor_char_boundary(MOST_SHOWN).min(last);
        let has_more = end < self.text.len();
        if has_more {
            self.text.truncate(end);
            self.text.push('…');
            self.lines.retain(|line| line.place.end <= end);
        }
        has_more
    }

    /// What there is to read.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether its lines have times.
    #[must_use]
    pub fn is_timed(&self) -> bool {
        !self.lines.is_empty()
    }

    /// Where the line that is heard at this time is in the text. It is empty where the singer is
    /// silent. Lines that start together, such as a translation, are taken as one.
    #[must_use]
    pub fn at(&self, time: Duration) -> Option<Range<usize>> {
        let end = self.lines.partition_point(|line| line.start <= time);
        let last = self.lines[..end].last()?;
        let first = self.lines.partition_point(|line| line.start < last.start);
        Some(self.lines[first].place.start..last.place.end)
    }

    /// Where the first line with a time is in the text.
    #[must_use]
    pub fn first(&self) -> Option<Range<usize>> {
        self.lines.first().map(|line| line.place.clone())
    }

    /// When the line after this time starts.
    #[must_use]
    pub fn next(&self, time: Duration) -> Option<Duration> {
        let next = self.lines.partition_point(|line| line.start <= time);
        self.lines.get(next).map(|line| line.start)
    }

    /// When the line with this byte of the text starts.
    #[must_use]
    pub fn start(&self, byte: usize) -> Option<Duration> {
        let line = self.lines.partition_point(|line| line.place.end < byte);
        let line = self.lines.get(line)?;
        (line.place.start <= byte).then_some(line.start)
    }
}

/// A text whose lines all end in the same way, as those do that are typed. Some old programs end
/// them with a carriage return alone, and some leave the mark of an encoding at the start.
#[must_use]
pub fn in_lines(text: &str) -> Cow<'_, str> {
    let text = text.trim_start_matches('\u{feff}');
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n").into()
    } else {
        text.into()
    }
}

/// The first line of lyrics, with its time if it has one, and a sign that there are more.
#[must_use]
pub fn preview(text: &str) -> String {
    let text = in_lines(text);
    let lines = text.lines().map(str::trim);
    let mut lines = lines.filter(|line| !line.is_empty() && said(line).is_none());
    let first = lines.next().unwrap_or_default();
    let more = if lines.next().is_some() { " …" } else { "" };
    format!("{first}{more}")
}

/// The LRC file that belongs to a song. It has the same name.
#[must_use]
pub fn beside(song: &Path) -> Option<PathBuf> {
    let mut paths = ["lrc", "LRC"].map(|extension| song.with_extension(extension));
    let found = paths.iter_mut().find(|path| path.is_file());
    found.map(std::mem::take)
}

/// Read the text of a file with lyrics, whose encoding is guessed.
///
/// # Errors
///
/// Returns why it cannot be read, or that it is no text.
pub fn read(path: &Path) -> io::Result<String> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(LARGEST as u64 + 1)
        .read_to_end(&mut bytes)?;
    let (_, text) = decode(&bytes);
    if bytes.len() <= LARGEST && !text.contains('\0') {
        Ok(in_lines(&text).into_owned())
    } else {
        Err(io::Error::other(tr!(
            // Translators: In “Could not read the file: {error}”. “It” is the chosen file.
            "It has no lyrics"
        )))
    }
}

/// The times at the start of a line, and what is after them.
fn starts(line: &str) -> (Vec<Duration>, &str) {
    let mut starts = Vec::new();
    let mut rest = line.trim_start();
    while let Some((inside, after)) = rest.strip_prefix('[').and_then(|rest| rest.split_once(']'))
        && let Some(start) = time(inside)
    {
        starts.push(start);
        rest = after.trim_start();
    }
    (starts, rest)
}

/// Minutes, seconds and a part of a second, such as `01:23.45`.
fn time(text: &str) -> Option<Duration> {
    let digits = |text: &str, most: usize| {
        let right = (1..=most).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
        right.then(|| text.parse::<u64>().ok()).flatten()
    };
    let (minutes, rest) = text.trim().split_once(':')?;
    let (seconds, part) = rest.split_once(['.', ':', ',']).unwrap_or((rest, "0"));
    let seconds = digits(seconds, 2).filter(|seconds| *seconds < 60)?;
    let part = digits(part, 3)? * [100, 10, 1][part.len() - 1];
    let whole = digits(minutes, 4)? * 60 + seconds;
    Some(Duration::from_millis(whole * 1000 + part))
}

/// What a line such as `[ar:Name]` says about the lyrics.
fn said(line: &str) -> Option<(&str, &str)> {
    let inside = line.trim().strip_prefix('[')?.strip_suffix(']')?;
    let (name, value) = inside.split_once(':')?;
    let name = name.trim();
    let known = ABOUT.iter().chain(&["offset"]);
    let known = known
        .into_iter()
        .any(|known| name.eq_ignore_ascii_case(known));
    known.then_some((name, value.trim()))
}

/// Leave out the times that single words can have, such as `<01:23.45>`.
fn without_words(line: &str) -> String {
    let mut words = String::new();
    let mut rest = line;
    let mut found = false;
    while let Some((before, after)) = rest.split_once('<') {
        words.push_str(before);
        rest = after;
        // A time has no other one in it, so there is no need to look further than that.
        let end = after.find(['<', '>']).unwrap_or_default();
        match after[end..].strip_prefix('>') {
            Some(after_time) if time(&after[..end]).is_some() => {
                found = true;
                rest = after_time;
            }
            _ => words.push('<'),
        }
    }
    words.push_str(rest);
    if found {
        words.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        words.trim().to_owned()
    }
}

/// A time that comes this many milliseconds earlier.
fn earlier(time: Duration, offset: i64) -> Duration {
    let by = Duration::from_millis(offset.unsigned_abs());
    if offset < 0 {
        time.saturating_add(by)
    } else {
        time.saturating_sub(by)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(milliseconds: u64) -> Duration {
        Duration::from_millis(milliseconds)
    }

    /// The text of the line that is heard then.
    fn line(lyrics: &Lyrics, milliseconds: u64) -> Option<&str> {
        lyrics
            .at(at(milliseconds))
            .map(|place| &lyrics.text()[place])
    }

    #[test]
    fn a_text_without_times_stays_as_it_is() {
        let text = "[Verse 1: Ada]\n  La la [12:30]\n\n[Chorus]\nLa <3 la\n";
        let lyrics = Lyrics::new(text);
        assert_eq!(lyrics.text(), text);
        assert!(!lyrics.is_timed());
        assert_eq!(lyrics.at(at(5000)), None);
        assert_eq!((lyrics.next(at(0)), lyrics.start(3)), (None, None));
    }

    #[test]
    fn each_line_is_found_by_its_time_and_its_place() {
        let text = "\u{feff}[ar:Ada Fern]\r\n[ti: Slow Tide]\r\n\r\n[00:01.00]Low water\r\n\
                    [00:02.5] Stones and salt\r\n[00:04.250]\r\n[00:05]Come back\r\n";
        let lyrics = Lyrics::new(text);
        assert_eq!(lyrics.text(), "Low water\nStones and salt\n\nCome back");
        for (time, expected) in [
            (0, None),
            (999, None),
            (1000, Some("Low water")),
            (2499, Some("Low water")),
            (2500, Some("Stones and salt")),
            (4250, Some("")),
            (5000, Some("Come back")),
            (600_000, Some("Come back")),
        ] {
            assert_eq!(line(&lyrics, time), expected, "at {time}");
        }
        assert_eq!(lyrics.next(at(1000)), Some(at(2500)));
        assert_eq!(lyrics.next(at(5000)), None);
        let starts = ["Low", "salt", "Come", "back"].map(|word| {
            let place = lyrics.text().find(word).unwrap();
            lyrics.start(place).unwrap().as_millis()
        });
        assert_eq!(starts, [1000, 2500, 5000, 5000]);
        assert_eq!(lyrics.start(lyrics.text().len() + 1), None);
        assert_eq!(lyrics.first(), Some(0..9));
    }

    #[test]
    fn a_text_that_would_be_far_longer_stays_as_it_is() {
        let long = "la ".repeat(1000);
        let times = |number| "[00:01.00]".repeat(number);
        let song = format!("{}{long}", times(300));
        assert!(Lyrics::new(&song).is_timed());
        let song = format!("{}{long}", times(400));
        let lyrics = Lyrics::new(&song);
        assert_eq!((lyrics.text(), lyrics.is_timed()), (&song[..], false));
    }

    #[test]
    fn only_the_start_of_a_very_long_text_is_shown() {
        for (line, lines, most) in [("la", 5000, 3000), (&"ø".repeat(50), 1000, 648)] {
            let song = |lines| {
                let lines = (0..lines).map(|at| format!("[{}:{}]{line}\n", at / 60, at % 60));
                Lyrics::new(&lines.collect::<String>())
            };
            let (mut short, mut start, whole) = (song(most), song(lines), song(lines));
            assert_eq!((short.shorten(), start.shorten()), (false, true));
            assert_eq!(short, song(most));
            let shown = start.text().strip_suffix('…').unwrap();
            assert!(whole.text().starts_with(shown) && shown.lines().count() <= most + 1);
            let end = u64::try_from(most).unwrap() * 1000;
            assert_eq!(start.at(at(end - 1000)), whole.at(at(end - 1000)));
            assert_eq!(start.next(at(end - 1000)), None);
        }
    }

    #[test]
    fn a_line_can_have_many_signs() {
        // Looking for the end of a time from each of them to the end of the line would take an hour.
        let signs = "<".repeat(4_000_000);
        let words = without_words(&format!("{signs}<00:02.00>la"));
        assert_eq!(words.len(), signs.len() + 2);
        assert!(words.ends_with("<la"));
    }

    #[test]
    fn lines_can_end_in_several_ways() {
        for end in ["\n", "\r\n", "\r"] {
            let lyrics = Lyrics::new(&format!("[00:01.00]Low{end}[00:02.00]water{end}"));
            assert_eq!(lyrics.text(), "Low\nwater");
            assert_eq!(lyrics.next(at(1000)), Some(at(2000)));
        }
    }

    #[test]
    fn the_same_line_can_come_again_and_others_belong_together() {
        let text = "Slow Tide\n[00:10.00][01:10.00]Chorus\nas always\n[00:40.00]Verse\n\
                    [00:40.00]Strophe\n\n[Bridge]\n[120:00.00]End";
        let lyrics = Lyrics::new(text);
        let expected = "Slow Tide\nChorus\nas always\nVerse\nStrophe\n\n[Bridge]\nChorus\n\
                        as always\nEnd";
        assert_eq!(lyrics.text(), expected);
        assert_eq!(line(&lyrics, 9999), None);
        assert_eq!(line(&lyrics, 10_000), Some("Chorus\nas always"));
        assert_eq!(line(&lyrics, 40_000), Some("Verse\nStrophe\n\n[Bridge]"));
        assert_eq!(line(&lyrics, 70_000), Some("Chorus\nas always"));
        assert_eq!(line(&lyrics, 7_200_000), Some("End"));
        assert_eq!(
            lyrics.start(0),
            None,
            "what is before the first time has none"
        );
    }

    #[test]
    fn verses_stay_apart() {
        for between in [
            "\n",
            "\n\n",
            "[00:02.00]\n",
            "\n[00:02.00]\n",
            "[00:02.00]\n\n",
        ] {
            let lyrics = Lyrics::new(&format!("[00:01.00]One\n{between}[00:03.00]Two\n\n"));
            assert_eq!(lyrics.text(), "One\n\nTwo", "{between:?}");
            assert_eq!(line(&lyrics, 1000), Some("One"));
            assert_eq!(line(&lyrics, 3000), Some("Two"));
        }
    }

    #[test]
    fn an_offset_moves_all_lines_and_words_lose_their_times() {
        for (offset, first) in [
            ("+500", 500),
            ("500", 500),
            ("-250", 1250),
            ("9999", 0),
            ("x", 1000),
        ] {
            let text = format!("[offset: {offset}]\n[00:01.00] <00:01.00> Low <00:01.50> water");
            let lyrics = Lyrics::new(&text);
            assert_eq!(lyrics.text(), "Low water");
            assert_eq!(lyrics.start(0), Some(at(first)), "{offset}");
        }
        assert_eq!(
            Lyrics::new("[00:01.00]I <3  you <b>").text(),
            "I <3  you <b>"
        );
    }

    #[test]
    fn a_preview_has_the_first_line_to_sing() {
        for (text, expected) in [
            ("", ""),
            ("La la\r\n\r\n", "La la"),
            ("\u{feff}[ar:Ada]\rLa la\rLa", "La la …"),
            ("\n [Chorus]\nLa", "[Chorus] …"),
            ("[ti:Low]\n[00:01.00]Low\n[00:02.00]", "[00:01.00]Low …"),
        ] {
            assert_eq!(preview(text), expected);
        }
    }

    #[test]
    fn only_times_are_taken_for_times() {
        for (text, expected) in [
            ("1:2.3", Some(62_300)),
            ("01:02:03", Some(62_030)),
            ("01:02,345", Some(62_345)),
            (" 00:59 ", Some(59_000)),
            ("00:60", None),
            ("00:1x", None),
            ("00:01.", None),
            ("00:01.2345", None),
            (":10", None),
            ("ar:10", None),
            ("00010:00", None),
            ("1000", None),
        ] {
            assert_eq!(time(text), expected.map(at), "{text}");
        }
    }

    #[test]
    fn the_file_beside_a_song_has_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let song = dir.path().join("01. Slow Tide.flac");
        assert_eq!(beside(&song), None);
        let file = dir.path().join("01. Slow Tide.lrc");
        std::fs::write(&file, b"[00:01.00]Caf\xe9").unwrap();
        assert_eq!(beside(&song).as_ref(), Some(&file));
        assert_eq!(read(&file).unwrap(), "[00:01.00]Café");
        for other in [vec![b'a'; 2 << 20], b"\x89PNG\0\0".to_vec()] {
            std::fs::write(&file, other).unwrap();
            assert!(read(&file).is_err());
        }
    }
}
