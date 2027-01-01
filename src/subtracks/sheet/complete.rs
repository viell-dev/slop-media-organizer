//! Bringing what one sheet says about the songs of a recording into another one.

use super::{
    VALUES,
    arrange::{Track, index_of, split},
    first_word, is_song, is_track, split_mark, value,
};

/// Give a sheet everything that `seen` has for the first `songs`, which start at the same places in
/// both. What only this one has stays, and so does what the app does not know where both have it.
///
/// If it `counts` from now on, it gets what is there for all songs too. No song then has a value of
/// its own where that was the one to be seen.
pub(crate) fn complete(text: &str, seen: &str, songs: usize, counts: bool) -> String {
    let (mark, text) = split_mark(text);
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let (mut all, mut tracks) = parts(text);
    let (seen_all, seen) = parts(split_mark(seen).1);
    let seen = seen.iter().filter(|track| is_song(&track[0])).take(songs);
    let own = tracks.iter_mut().filter(|track| is_song(&track[0]));
    for (own, seen) in own.zip(seen) {
        own.retain(|line| {
            let name = name(line).filter(|name| counts && is_inherited(name));
            name.is_none_or(|name| has(seen, &name) || !has(&seen_all, &name))
        });
        add(own, seen, end, |known| VALUES[known].1.is_some());
        // Marks within a song belong together, and only the start is the same in both.
        let is_mark = |line: &String| index_of(line).is_some();
        let start = own.iter().position(is_mark);
        if let Some(start) = start.filter(|_| own.iter().filter(|line| is_mark(line)).count() == 1)
        {
            let marks = seen.iter().filter(|line| is_mark(line));
            own.splice(start..=start, marks.map(|line| ended(line, end)));
        }
    }
    if counts {
        add(&mut all, &seen_all, end, |known| VALUES[known].2.is_some());
    }
    mark.to_owned() + &all.concat() + &tracks.concat().concat()
}

/// Give a song, or what is there for all of them, the lines that are `seen`. Where both have one,
/// that only goes for the values that the app knows.
fn add(own: &mut Vec<String>, seen: &[String], end: &str, is_known: impl Fn(usize) -> bool) {
    for line in seen {
        let Some(wanted) = name(line) else {
            continue;
        };
        let same = |line: &String| name(line).as_ref() == Some(&wanted);
        // The last one counts if there are several.
        if seen.iter().rfind(|line| same(line)) != Some(line) {
            continue;
        }
        let there = own.iter().rfind(|line| same(line));
        let stays = there.is_some_and(|there| {
            let known = known(there).filter(|(known, _)| is_known(*known));
            known.is_none() || known == self::known(line)
        });
        if stays {
            continue;
        }
        let place = own.iter().position(same);
        own.retain(|line| !same(line));
        let place = place.or_else(|| own.iter().position(|line| is_end(line)));
        own.insert(place.unwrap_or(own.len()), ended(line, end));
    }
}

/// The lines before the first track, and the tracks.
fn parts(text: &str) -> (Vec<String>, Vec<Track>) {
    let mut all: Vec<_> = text.split_inclusive('\n').map(str::to_owned).collect();
    let first = all.iter().position(|line| is_track(line));
    let tracks = all.split_off(first.unwrap_or(all.len()));
    (all, split(tracks))
}

/// Whether what is there for a song or for all of them ends here.
fn is_end(line: &str) -> bool {
    let (command, _) = first_word(line);
    ["INDEX", "FILE"]
        .iter()
        .any(|end| end.eq_ignore_ascii_case(command))
}

/// What tells a line from the others of a song, unless it says which file, song or place this is.
/// Some programs write a line for each value, also if there is none.
fn name(line: &str) -> Option<String> {
    let (command, rest) = first_word(line);
    let is_empty = known(line).is_some_and(|(_, value)| value.is_empty());
    if command.is_empty() || is_empty || is_end(line) || is_track(line) {
        return None;
    }
    let mut name = command.to_ascii_uppercase();
    if name == "REM" {
        name = format!("REM {}", first_word(rest).0.to_ascii_uppercase());
    }
    Some(name)
}

/// Which of the [`VALUES`] a line has, and which value.
fn known(line: &str) -> Option<(usize, &str)> {
    let (command, rest) = first_word(line);
    value(command, rest)
}

/// The lines that are no value of a tag here, for a song or for all of them.
pub(crate) fn unknown(text: &str) -> Vec<String> {
    let mut of_song = false;
    let lines = split_mark(text).1.lines();
    let unknown = lines.filter(|line| {
        of_song |= is_track(line);
        let field = known(line).and_then(|(known, _)| {
            let (_, song, all) = VALUES[known];
            if of_song { song } else { all }
        });
        name(line).is_some() && field.is_none()
    });
    unknown.map(|line| line.trim().to_owned()).collect()
}

fn has(lines: &[String], wanted: &str) -> bool {
    lines
        .iter()
        .any(|line| name(line).as_deref() == Some(wanted))
}

/// Whether a song without this has that of all songs.
fn is_inherited(name: &str) -> bool {
    let mut values = VALUES.iter();
    let value = values.find(|(command, ..)| *command == name);
    value.is_some_and(|(command, song, all)| song.is_some() && all.is_some() && *command != "TITLE")
}

fn ended(line: &str, end: &str) -> String {
    line.trim_end_matches(['\n', '\r']).to_owned() + end
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: &str = "PERFORMER \"Someone Else\"\nREM DISCID 860B640B\nREM COMMENT \"EAC\"\n\
        FILE \"a.wav\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"One\"\n    PERFORMER \"Ada Fern\"\n\
        \x20   FLAGS PRE\n    ISRC SEAAA2600001\n    INDEX 01 00:00:00\n\
        \x20 TRACK 02 AUDIO\n    INDEX 01 01:00:00\n";
    const SEEN: &str = "\u{feff}PERFORMER \"Nora Vale\"\r\nrem genre Folk\r\nREM COMMENT \"XLD\"\r\n\
        TITLE \"Harbor\"\r\nFILE \"b.wav\" WAVE\r\n  TRACK 01 AUDIO\r\n    TITLE \"First\"\r\n\
        \x20   FLAGS DCP\r\n    INDEX 01 00:00:00\r\n  TRACK 02 AUDIO\r\n    TITLE \"Two\"\r\n\
        \x20   FLAGS PRE\r\n    INDEX 00 00:58:00\r\n    INDEX 01 01:00:00\r\n    INDEX 02 01:30:00\r\n";

    #[test]
    fn lines_that_the_app_does_not_know_are_listed() {
        assert_eq!(unknown(OWN), ["REM COMMENT \"EAC\"", "FLAGS PRE"]);
    }

    #[test]
    fn a_sheet_gets_what_only_the_other_one_has() {
        let second = "    TITLE \"Two\"\n    FLAGS PRE\n    INDEX 00 00:58:00\n\
            \x20   INDEX 01 01:00:00\n    INDEX 02 01:30:00\n";
        let expected = OWN
            .replace("One", "First")
            .replace("    INDEX 01 01:00:00\n", second);
        assert_eq!(complete(OWN, SEEN, 2, false), expected);
        let expected = expected
            .replace("Someone Else", "Nora Vale")
            .replace("    PERFORMER \"Ada Fern\"\n", "")
            .replace("FILE", "rem genre Folk\nTITLE \"Harbor\"\nFILE");
        assert_eq!(complete(OWN, SEEN, 2, true), expected);
        assert_eq!(complete(&expected, SEEN, 2, true), expected);
        let nothing = SEEN.replace("Nora Vale", "").replace("Harbor", "");
        let expected = OWN
            .replace("One", "First")
            .replace("    INDEX 01 01:00:00\n", second)
            .replace("FILE", "rem genre Folk\nFILE");
        assert_eq!(complete(OWN, &nothing, 2, true), expected);
        let marked = OWN.replace("01:00:00\n", "01:00:00\n    INDEX 02 01:45:00\n");
        let both = complete(&marked, SEEN, 2, false);
        assert!(both.ends_with("FLAGS PRE\n    INDEX 01 01:00:00\n    INDEX 02 01:45:00\n"));
        // The others start after the end of the recording.
        assert_eq!(complete(OWN, SEEN, 0, false), OWN);
    }
}
