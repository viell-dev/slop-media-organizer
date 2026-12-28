//! Changing what a sheet has for single songs. Everything else in it stays as it is.

use std::{collections::BTreeMap, ops::Range};

use super::{VALUES, first_word, is_song, is_track, split_mark, value};
use crate::tags::{Field, Fields, SEPARATOR};

/// Give songs these values, by their number. A sheet has no place for every field. What cannot be
/// written stays as it was.
///
/// `text` is a sheet that can be read.
pub(crate) fn edit(text: &str, edits: &BTreeMap<u32, Fields>) -> String {
    let (mark, sheet) = split_mark(text);
    let mut lines: Vec<_> = sheet.split_inclusive('\n').map(str::to_owned).collect();
    for (number, fields) in edits {
        for (field, values) in fields {
            let mut known = VALUES.iter();
            let Some(known) = known.position(|(_, of_song, _)| *of_song == Some(*field)) else {
                continue;
            };
            let value = fitting(&values.join(SEPARATOR));
            if let Some(track) = track(&lines, *number) {
                set(&mut lines, track.start + 1..track.end, known, &value);
            }
        }
    }
    mark.to_owned() + &lines.concat()
}

/// Have these values for all songs of a sheet together. Others stay, and so do those of single songs.
pub(crate) fn share(text: &str, values: &Fields) -> String {
    let (mark, sheet) = split_mark(text);
    let mut lines: Vec<_> = sheet.split_inclusive('\n').map(str::to_owned).collect();
    for (known, (.., of_all)) in VALUES.iter().enumerate() {
        let Some(values) = of_all.and_then(|field| values.get(&field)) else {
            continue;
        };
        let first = lines.iter().position(|line| is_track(line));
        let all = 0..first.unwrap_or(lines.len());
        set(&mut lines, all, known, &fitting(&values.join(SEPARATOR)));
    }
    mark.to_owned() + &lines.concat()
}

/// Whether a sheet has a line for a field of a song.
pub(crate) fn has_place(field: Field) -> bool {
    let mut known = VALUES.iter();
    known.any(|(_, of_song, _)| *of_song == Some(field))
}

/// Why a sheet does not hold a value of a song as it is, if so.
pub(crate) fn misfit(field: Field, value: &str) -> Option<&'static str> {
    if !has_place(field) {
        return Some("The CUE sheet has no place for this tag of a subtrack");
    }
    let differs = fitting(value) != value;
    differs.then_some("The CUE sheet has it in one line, without quotation marks in it")
}

/// A value as a sheet can have it, in which it ends with its line or the next quotation mark.
pub(super) fn fitting(value: &str) -> String {
    let words = value.split(['\n', '\r']).map(str::trim);
    let words: Vec<_> = words.filter(|words| !words.is_empty()).collect();
    words.join(" ").replace('"', "'")
}

/// The lines of a song, of which the first one starts it.
fn track(lines: &[String], number: u32) -> Option<Range<usize>> {
    let mut songs = (0..lines.len()).filter(|&line| is_song(&lines[line]));
    let start = songs.nth(usize::try_from(number).ok()?.checked_sub(1)?)?;
    let mut others = lines.iter().skip(start + 1);
    let length = others.position(|line| is_track(line));
    Some(start..length.map_or(lines.len(), |length| start + 1 + length))
}

/// Which of the [`VALUES`] a line has.
fn known(line: &str) -> Option<usize> {
    let (command, rest) = first_word(line);
    value(command, rest).map(|(known, _)| known)
}

/// Have one line for this value among those after the start of a song or of the sheet, or none if it
/// is empty.
fn set(lines: &mut Vec<String>, within: Range<usize>, wanted: usize, value: &str) {
    let mut same = within
        .clone()
        .filter(|&line| known(&lines[line]) == Some(wanted));
    // The last one counts if there are several.
    let old = same.next_back();
    if value.is_empty() {
        let mut line = 0;
        lines.retain(|text| {
            line += 1;
            !(within.contains(&(line - 1)) && known(text) == Some(wanted))
        });
        return;
    }
    // The marks of a song come after its values, and the file after those of all songs.
    let is_end = |line: &usize| {
        let (command, _) = first_word(&lines[*line]);
        command.eq_ignore_ascii_case("INDEX") || command.eq_ignore_ascii_case("FILE")
    };
    let first = within.clone().find(is_end).unwrap_or(within.end);
    let new = |like: &str, end: &str| {
        let indent = &like[..like.len() - like.trim_start().len()];
        let (command, ..) = VALUES[wanted];
        // Programs write codes and remarks without the marks where they can, and gains always.
        let bare = match command.strip_prefix("REM ") {
            Some(name) if name.starts_with("REPLAYGAIN") => true,
            Some(_) => !value.contains([' ', '\t']),
            None => matches!(command, "ISRC" | "CATALOG"),
        };
        let mark = if bare { "" } else { "\"" };
        format!("{indent}{command} {mark}{value}{mark}{end}")
    };
    if let Some(old) = old {
        let text = &lines[old];
        let end = &text[text.trim_end_matches(['\n', '\r']).len()..];
        lines[old] = new(text, end);
        return;
    }
    let before = (within.start..first).rev();
    let mut before = before.filter(|&line| known(&lines[line]).is_some_and(|known| known < wanted));
    let place = before.next().map_or(within.start, |line| line + 1);
    let start = &lines[within.start.saturating_sub(1)];
    let end = &start[start.trim_end_matches(['\n', '\r']).len()..];
    let like = lines.get(first).unwrap_or(start);
    let added = new(like, end);
    lines.insert(place, added);
}

#[cfg(test)]
mod tests {
    use super::{super::Sheet, *};

    const SHEET: &str = "\u{feff}REM DATE 2019\r\nTITLE \"Low Season\"\r\n\
        FILE \"Low Season.wav\" WAVE\r\n  TRACK 01 MODE1/2352\r\n    INDEX 01 00:00:00\r\n\
        \x20 TRACK 02 AUDIO\r\n    REM SOMETHING else\r\n    FLAGS DCP\r\n    TITLE \"Harbor\"\r\n\
        \x20   title \"Harbor Lights\"\r\n    REM GENRE Jazz\r\n    INDEX 01 00:00:33\r\n\
        \tTRACK 03 AUDIO\n\t\tINDEX 00 04:01:00\n\t\tINDEX 01 04:03:74\n\
        \t\tREM REPLAYGAIN_TRACK_GAIN -7.03 dB";

    fn edits(edits: &[(u32, Field, &str)]) -> BTreeMap<u32, Fields> {
        let mut all = BTreeMap::<_, Fields>::new();
        for (number, field, value) in edits {
            let values = value.split("; ").filter(|value| !value.is_empty());
            let values = values.map(str::to_owned).collect();
            all.entry(*number).or_default().insert(*field, values);
        }
        all
    }

    /// The first line is not always about the whole sheet.
    #[test]
    fn a_mark_at_the_start_belongs_to_no_line() {
        let sheet = "\u{feff}TRACK 01 AUDIO\r\nTITLE \"One\"\r\nINDEX 01 00:00:00\r\n\
            TRACK 02 AUDIO\r\nTITLE \"Two\"\r\nINDEX 01 00:00:33\r\n";
        assert_eq!(Sheet::new(sheet).unwrap().songs.songs.len(), 2);
        let edited = edit(sheet, &edits(&[(1, Field::Title, "First")]));
        assert_eq!(edited, sheet.replace("One", "First"));
    }

    #[test]
    fn values_of_all_songs_come_before_the_file() {
        let values = [
            (Field::ReleaseDate, "2020"),
            (Field::AlbumArtist, "Nora Vale"),
            (Field::Barcode, "4006381333931"),
            // It belongs to the program that made the sheet.
            (Field::Comment, "Live"),
        ];
        let values = values.map(|(field, value)| (field, vec![value.to_owned()]));
        let shared = share(SHEET, &values.into());
        let added = "TITLE \"Low Season\"\r\nPERFORMER \"Nora Vale\"\r\nCATALOG 4006381333931\r\n";
        let expected = SHEET.replacen("2019", "2020", 1);
        assert_eq!(
            shared,
            expected.replacen("TITLE \"Low Season\"\r\n", added, 1)
        );

        // Those in the tags of a file do not always name one.
        let songs = "TRACK 01 AUDIO\nPERFORMER \"Ada Fern\"\nINDEX 01 00:00:00\n";
        let artist = Fields::from([(Field::AlbumArtist, vec!["Nora Vale".to_owned()])]);
        assert_eq!(
            share(songs, &artist),
            format!("PERFORMER \"Nora Vale\"\n{songs}")
        );
    }

    #[test]
    fn only_the_lines_of_a_value_change() {
        for (field, value, from, to) in [
            (
                Field::Title,
                "Night Harbor",
                "title \"Harbor Lights\"",
                "TITLE \"Night Harbor\"",
            ),
            (
                Field::Genre,
                "Acid Jazz",
                "GENRE Jazz",
                "GENRE \"Acid Jazz\"",
            ),
            (
                Field::Artist,
                "Nora Vale; Ada Fern",
                "\"Harbor Lights\"\r\n",
                "\"Harbor Lights\"\r\n    PERFORMER \"Nora Vale; Ada Fern\"\r\n",
            ),
            (
                Field::Comment,
                "one \"two\"\nthree",
                "GENRE Jazz\r\n",
                "GENRE Jazz\r\n    REM COMMENT \"one 'two' three\"\r\n",
            ),
            (Field::Genre, "", "    REM GENRE Jazz\r\n", ""),
            (
                Field::Title,
                "",
                "    TITLE \"Harbor\"\r\n    title \"Harbor Lights\"\r\n",
                "",
            ),
            // There is no place for these, or nothing to remove.
            (Field::Rating, "4", "", ""),
            (Field::TrackNumber, "9", "", ""),
            (Field::Isrc, "", "", ""),
        ] {
            let edited = edit(SHEET, &edits(&[(1, field, value)]));
            assert_eq!(edited, SHEET.replacen(from, to, 1), "{field:?} {value}");
        }
        let second = edits(&[
            (2, Field::Isrc, "USABC1900002"),
            (2, Field::Title, "Pier"),
            (2, Field::ReplayGainTrackGain, "-6.00 dB"),
            (3, Field::Title, "There is none"),
        ]);
        let edited = edit(SHEET, &second);
        let (start, _) = SHEET.split_once("\t\tINDEX 00").unwrap();
        let expected = "\t\tTITLE \"Pier\"\n\t\tISRC USABC1900002\n\t\tINDEX 00 04:01:00\n\
            \t\tINDEX 01 04:03:74\n\t\tREM REPLAYGAIN_TRACK_GAIN -6.00 dB";
        assert_eq!(edited, start.to_owned() + expected);
        let songs = Sheet::new(&edited).unwrap().songs.songs;
        for (field, values) in &second[&2] {
            assert_eq!(songs[1].values[field], *values);
        }
    }
}
