//! Changing which songs a sheet has and where they start. What it says about those that stay remains,
//! also what this program does not know.

use std::fmt::Write as _;

use super::{first_word, position, split_mark};
use crate::{
    subtracks::{Placed, Position},
    tags::{Field, Fields},
};

/// The lines about one song, of which the first one starts it. A data track counts as a part of the
/// song before it.
type Block = Vec<String>;

/// Have these songs in a sheet that can be read, in this order.
pub(crate) fn arrange(text: &str, songs: &[Placed]) -> String {
    let (mark, text) = split_mark(text);
    let mut lines: Vec<_> = text.split_inclusive('\n').map(str::to_owned).collect();
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
    if let Some(last) = lines.last_mut()
        && !last.ends_with('\n')
    {
        last.push_str(end);
    }
    let first = lines.iter().position(|line| is_song(line));
    let rest = lines.split_off(first.unwrap_or(lines.len()));
    let mut old: Vec<Block> = Vec::new();
    for line in rest {
        match old.last_mut() {
            Some(block) if !is_song(&line) => block.push(line),
            _ => old.push(vec![line]),
        }
    }
    let indents = old.first().map_or(["  ", "    "], |block| {
        let index = block.iter().find(|line| index_of(line).is_some());
        [&block[0], index.unwrap_or(&block[0])].map(|line| indent(line))
    });
    let number = |block: &Block| first_word(first_word(&block[0]).1).0.parse().ok();
    let from: u32 = old.first().and_then(number).unwrap_or(1);
    let same = songs.len() == old.len() && (1..).zip(songs).all(|(n, song)| song.was == Some(n));

    let mut track = from;
    for (place, song) in songs.iter().enumerate() {
        let was = song.was.and_then(|was| usize::try_from(was).ok());
        let known = was.and_then(|was| old.get(was.checked_sub(1)?));
        let mut block = known.cloned().unwrap_or_else(|| {
            let [track, index] = indents;
            vec![
                format!("{track}TRACK 01 AUDIO{end}"),
                format!("{index}INDEX 01 00:00:00{end}"),
            ]
        });
        let before = place.checked_sub(1).map(|before| songs[before].start);
        let after = songs.get(place + 1).map(|after| after.start);
        set_start(&mut block, song.start, (before, after));
        if !same {
            for line in block.iter_mut().filter(|line| is_track(line)) {
                let (_, rest) = first_word(line);
                let (_, kind) = first_word(rest);
                *line = format!("{}TRACK {track:02} {kind}", indent(line));
                track += 1;
            }
        }
        lines.extend(block);
    }
    mark.to_owned() + &lines.concat()
}

/// Write a sheet for a recording of which these values are known.
pub(crate) fn create(file: &str, shared: &Fields, songs: &[Placed]) -> String {
    let mut text = String::new();
    for (command, field) in [("PERFORMER", Field::AlbumArtist), ("TITLE", Field::Album)] {
        if let Some(value) = shared.get(&field).and_then(|values| values.first()) {
            let _ = writeln!(text, "{command} \"{}\"", super::edit::fitting(value));
        }
    }
    let kind = match file.rsplit_once('.') {
        Some((_, extension)) if extension.eq_ignore_ascii_case("mp3") => "MP3",
        Some((_, extension)) if extension.to_ascii_lowercase().starts_with("aif") => "AIFF",
        _ => "WAVE",
    };
    let _ = writeln!(text, "FILE \"{}\" {kind}", super::edit::fitting(file));
    // Older programs only know the line ends of Windows.
    arrange(&text.replace('\n', "\r\n"), songs)
}

/// Have a sheet name this file as the one that it is for.
pub(crate) fn name_file(text: &str, file: &str) -> String {
    let (mark, text) = split_mark(text);
    let lines = text.split_inclusive('\n').map(|line| {
        let Some((start, end)) = super::file_name(line) else {
            return line.to_owned();
        };
        let (before, after) = (&line[..start], &line[end..]);
        let mark = if before.ends_with('"') { "" } else { "\"" };
        format!("{before}{mark}{}{mark}{after}", super::edit::fitting(file))
    });
    mark.to_owned() + &lines.collect::<String>()
}

/// The values that [`create`] writes for the whole recording, given those of its file.
pub(crate) fn heading(values: impl Fn(Field) -> Option<String>) -> Fields {
    let first = |fields: [Field; 2]| fields.into_iter().find_map(&values);
    let artist = first([Field::AlbumArtist, Field::Artist]);
    let title = first([Field::Album, Field::Title]);
    let known = [(Field::AlbumArtist, artist), (Field::Album, title)].into_iter();
    known
        .filter_map(|(field, value)| Some((field, vec![value?])))
        .collect()
}

/// Have a song start here. Its other marks stay if they still are where they can be: that of the gap
/// before it after the start of the song before, and those within it.
fn set_start(
    block: &mut Block,
    start: Position,
    (before, after): (Option<Position>, Option<Position>),
) {
    let mut has_start = false;
    let mut is_audio = false;
    block.retain_mut(|line| {
        if is_track(line) {
            is_audio = is_song(line);
        }
        let Some((number, at)) = index_of(line).filter(|_| is_audio) else {
            return true;
        };
        match number {
            0 => before.is_none_or(|before| before < at) && at <= start,
            1 => {
                has_start = true;
                if at.frame() != start.frame() {
                    let end = &line[line.trim_end().len()..];
                    *line = format!("{}INDEX 01 {}{end}", indent(line), time(start));
                }
                true
            }
            _ => start < at && after.is_none_or(|after| at < after),
        }
    });
    debug_assert!(has_start, "songs without a start cannot be read");
}

fn is_track(line: &str) -> bool {
    first_word(line).0.eq_ignore_ascii_case("TRACK")
}

fn is_song(line: &str) -> bool {
    let (_, kind) = first_word(first_word(line).1);
    is_track(line) && kind.trim().eq_ignore_ascii_case("AUDIO")
}

/// The number and place of a mark.
fn index_of(line: &str) -> Option<(u32, Position)> {
    let (command, rest) = first_word(line);
    let (number, time) = first_word(rest);
    let is_index = command.eq_ignore_ascii_case("INDEX");
    if !is_index {
        return None;
    }
    Some((number.parse().ok()?, position(time.trim())?))
}

fn indent(line: &str) -> &str {
    let text = line.trim_start_matches('\u{feff}').trim_start();
    &line[..line.len() - text.len()]
}

/// A place as sheets have it.
fn time(at: Position) -> String {
    let frame = at.frame();
    let (minutes, seconds) = (frame / 75 / 60, frame / 75 % 60);
    format!("{minutes:02}:{seconds:02}:{:02}", frame % 75)
}

#[cfg(test)]
mod tests {
    use super::{super::Sheet, *};

    const SHEET: &str = "PERFORMER \"The Quiet Hours\"\r\nFILE \"Low Season.wav\" WAVE\r\n\
        \x20 TRACK 01 AUDIO\r\n    TITLE \"Tidewater\"\r\n    FLAGS DCP\r\n    INDEX 01 00:00:00\r\n\
        \x20 TRACK 02 AUDIO\r\n    TITLE \"Slow Signal\"\r\n    INDEX 00 04:01:00\r\n\
        \x20   INDEX 01 04:03:74\r\n    INDEX 02 05:00:00\r\n\
        \x20 TRACK 03 AUDIO\r\n    TITLE \"Pier\"\r\n    INDEX 01 09:00:00";

    fn placed(songs: &[(u32, &str)]) -> Vec<Placed> {
        let songs = songs.iter().map(|(was, start)| Placed {
            was: Some(*was).filter(|was| *was > 0),
            start: position(start).unwrap(),
        });
        songs.collect()
    }

    #[test]
    fn a_sheet_with_the_same_songs_stays() {
        let same = placed(&[(1, "0:0:0"), (2, "4:3:74"), (3, "9:0:0")]);
        assert_eq!(arrange(SHEET, &same), format!("{SHEET}\r\n"));
        let milliseconds = [0, 243_987, 540_000].map(Position::millis);
        let near = (1..).zip(milliseconds);
        let near = near.map(|(was, start)| Placed {
            was: Some(was),
            start,
        });
        let near: Vec<_> = near.collect();
        assert_eq!(arrange(SHEET, &near), format!("{SHEET}\r\n"));
    }

    #[test]
    fn a_mark_at_the_start_belongs_to_no_line() {
        let marked = |text: &str| format!("\u{feff}{text}");
        let sheet = "TRACK 01 AUDIO\nTITLE \"One\"\nINDEX 01 00:00:00\n\
            TRACK 02 AUDIO\nTITLE \"Two\"\nINDEX 01 04:00:00\n";
        let second = placed(&[(1, "0:0:0"), (2, "5:0:0")]);
        let expected = marked(&sheet.replace("04:00", "05:00"));
        assert_eq!(arrange(&marked(sheet), &second), expected);
        let named = name_file(&marked("FILE one.wav WAVE\n"), "two.wav");
        assert_eq!(named, marked("FILE \"two.wav\" WAVE\n"));
    }

    #[test]
    fn a_start_moves_with_the_marks_that_still_fit() {
        let moved = |start| {
            let songs = placed(&[(1, "0:0:0"), (2, start), (3, "9:0:0")]);
            let text = arrange(SHEET, &songs);
            let song = text.split("  TRACK ").nth(2).unwrap().to_owned();
            let marks = song.lines().filter(|line| line.contains("INDEX"));
            let marks: Vec<_> = marks.map(|line| line.trim().to_owned()).collect();
            marks.join(", ")
        };
        let gap = "INDEX 00 04:01:00";
        assert_eq!(
            moved("4:30:0"),
            format!("{gap}, INDEX 01 04:30:00, INDEX 02 05:00:00")
        );
        assert_eq!(moved("4:0:0"), "INDEX 01 04:00:00, INDEX 02 05:00:00");
        assert_eq!(moved("5:0:0"), format!("{gap}, INDEX 01 05:00:00"));
    }

    #[test]
    fn songs_are_added_and_taken_out() {
        let songs = placed(&[(1, "0:0:0"), (0, "2:0:5"), (3, "9:0:0"), (0, "120:10:0")]);
        let expected = "PERFORMER \"The Quiet Hours\"\r\nFILE \"Low Season.wav\" WAVE\r\n\
            \x20 TRACK 01 AUDIO\r\n    TITLE \"Tidewater\"\r\n    FLAGS DCP\r\n\
            \x20   INDEX 01 00:00:00\r\n\
            \x20 TRACK 02 AUDIO\r\n    INDEX 01 02:00:05\r\n\
            \x20 TRACK 03 AUDIO\r\n    TITLE \"Pier\"\r\n    INDEX 01 09:00:00\r\n\
            \x20 TRACK 04 AUDIO\r\n    INDEX 01 120:10:00\r\n";
        assert_eq!(arrange(SHEET, &songs), expected);

        // A data track is no song, but has a number.
        let data = "FILE \"a.wav\" WAVE\nTRACK 05 AUDIO\nINDEX 01 00:00:00\nTRACK 06 MODE1/2352\n\
            INDEX 01 00:30:00\nTRACK 07 AUDIO\nINDEX 01 01:00:00\n";
        let expected = "FILE \"a.wav\" WAVE\nTRACK 05 AUDIO\nINDEX 01 00:00:00\n\
            TRACK 06 MODE1/2352\nINDEX 01 00:30:00\nTRACK 07 AUDIO\nINDEX 01 00:50:00\n\
            TRACK 08 AUDIO\nINDEX 01 01:00:00\n";
        let songs = placed(&[(1, "0:0:0"), (0, "0:50:0"), (2, "1:0:0")]);
        assert_eq!(arrange(data, &songs), expected);
    }

    #[test]
    fn a_new_sheet_can_be_read() {
        let values = |field| (field == Field::Artist).then(|| "The \"Quiet\" Hours".to_owned());
        let songs = placed(&[(0, "0:0:0"), (0, "2:0:5")]);
        let text = create("Low Season.mp3", &heading(values), &songs);
        let expected = "PERFORMER \"The 'Quiet' Hours\"\nFILE \"Low Season.mp3\" MP3\n\
            \x20 TRACK 01 AUDIO\n    INDEX 01 00:00:00\n\
            \x20 TRACK 02 AUDIO\n    INDEX 01 02:00:05\n";
        assert_eq!(text, expected.replace('\n', "\r\n"));
        let sheet = Sheet::new(&text).unwrap();
        assert_eq!(sheet.songs.songs[1].start, songs[1].start);
    }
}
