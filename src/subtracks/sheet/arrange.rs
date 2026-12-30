//! Changing which songs a sheet has and where they start. What it says about those that stay remains,
//! also what this program does not know.

use std::fmt::Write as _;

use super::{first_word, is_song, is_track, position, split_mark};
use crate::{
    subtracks::{Placed, Position},
    tags::{Field, Fields},
    tr_mark,
};

const IN_THE_WAY: &str = tr_mark!(
    "The CUE sheet has a track that is no subtrack, such as one with data, and \
     a subtrack cannot start within that or move past it"
);

/// The lines about one track, of which the first one starts it.
pub(super) type Track = Vec<String>;

/// Have these songs in a sheet that can be read, in this order, instead of as many of its own as are
/// `listed`. Data tracks stay where they are, and so do songs after the end of the recording.
///
/// # Errors
///
/// Returns the reason if a song starts within one of those, as marks are in the order of time, or
/// moves past one, as the numbers of the songs belong to them.
pub(crate) fn arrange(text: &str, songs: &[Placed], listed: usize) -> Result<String, &'static str> {
    let (mark, text) = split_mark(text);
    let mut lines: Vec<_> = text.split_inclusive('\n').map(str::to_owned).collect();
    let ascends = |lines: &[String]| {
        let marks = lines.iter().filter_map(|line| index_of(line));
        marks.map(|(_, at)| at).is_sorted()
    };
    let ascended = ascends(&lines);
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
    if let Some(last) = lines.last_mut()
        && !last.ends_with('\n')
    {
        last.push_str(end);
    }
    let first = lines.iter().position(|line| is_song(line));
    let rest = lines.split_off(first.unwrap_or(lines.len()));
    let rest = split(rest);
    let number = |track: &Track| first_word(first_word(&track[0]).1).0.to_owned();
    let numbers: Vec<_> = rest.iter().map(number).collect();
    let (mut old, mut others) = (Vec::<Track>::new(), Vec::new());
    let mut start = Position::START;
    for track in rest {
        let marks = || track.iter().filter_map(|line| index_of(line));
        let first = marks().find(|(number, _)| *number == 1).or(marks().next());
        start = first.map_or(start, |(_, at)| at);
        if is_song(&track[0]) && old.len() < listed {
            old.push(track);
        } else {
            others.push((start, track));
        }
    }
    let indents = old.first().map_or(["  ", "    "], |track| {
        let index = track.iter().find(|line| index_of(line).is_some());
        [&track[0], index.unwrap_or(&track[0])].map(|line| indent(line))
    });
    let same = songs.len() == old.len() && (1..).zip(songs).all(|(n, song)| song.was == Some(n));
    let from = numbers.first().and_then(|number| number.parse().ok());
    let tracks = songs.iter().enumerate().map(|(place, song)| {
        let was = song.was.and_then(|was| usize::try_from(was).ok());
        let known = was.and_then(|was| old.get(was.checked_sub(1)?));
        let mut track = known.cloned().unwrap_or_else(|| {
            let [track, index] = indents;
            vec![
                format!("{track}TRACK 01 AUDIO{end}"),
                format!("{index}INDEX 01 00:00:00{end}"),
            ]
        });
        let before = place.checked_sub(1).map(|before| songs[before].start);
        let after = songs.get(place + 1).map(|after| after.start);
        set_start(&mut track, song.start, (before, after));
        (song.start, track)
    });
    let mut tracks: Vec<_> = tracks.collect();
    for (start, track) in others {
        let place = tracks.partition_point(|(before, _)| *before <= start);
        tracks.insert(place, (start, track));
    }
    let as_before = tracks.iter().map(|(_, track)| number(track)).eq(numbers);
    for (number, (_, mut track)) in (from.unwrap_or(1_u32)..).zip(tracks) {
        if !as_before {
            let (_, kind) = first_word(first_word(&track[0]).1);
            track[0] = format!("{}TRACK {number:02} {kind}", indent(&track[0]));
        }
        lines.extend(track);
    }
    if ascended && (!ascends(&lines) || same && !as_before) {
        return Err(IN_THE_WAY);
    }
    Ok(mark.to_owned() + &lines.concat())
}

/// Split lines, the first of which starts a track, into tracks.
pub(super) fn split(lines: Vec<String>) -> Vec<Track> {
    let mut tracks: Vec<Track> = Vec::new();
    for line in lines {
        match tracks.last_mut() {
            Some(track) if !is_track(&line) => track.push(line),
            _ => tracks.push(vec![line]),
        }
    }
    tracks
}

/// Write a sheet for a recording of which these values are known. See [`arrange`].
pub(crate) fn create(
    file: &str,
    shared: &Fields,
    songs: &[Placed],
) -> Result<String, &'static str> {
    let mut text = String::new();
    for (command, field) in [("PERFORMER", Field::AlbumArtist), ("TITLE", Field::Album)] {
        if let Some(value) = shared.get(&field).and_then(|values| values.first()) {
            let _ = writeln!(text, "{command} \"{}\"", super::edit::fitting(value));
        }
    }
    text.push_str(&file_line(file));
    // Older programs only know the line ends of Windows.
    arrange(&text.replace('\n', "\r\n"), songs, 0)
}

/// The line that says which file a sheet is for.
fn file_line(file: &str) -> String {
    let kind = file_kind(file);
    format!("FILE \"{}\" {kind}\n", super::edit::fitting(file))
}

/// What a sheet calls the format of a file with this name.
fn file_kind(file: &str) -> &'static str {
    match file.rsplit_once('.') {
        Some((_, extension)) if extension.eq_ignore_ascii_case("mp3") => "MP3",
        Some((_, extension)) if extension.to_ascii_lowercase().starts_with("aif") => "AIFF",
        _ => "WAVE",
    }
}

/// Have a sheet name this file as the one that it is for.
pub(crate) fn name_file(text: &str, file: &str) -> String {
    let (mark, text) = split_mark(text);
    let mut lines: Vec<_> = text.split_inclusive('\n').map(str::to_owned).collect();
    let mut has_file = false;
    for line in &mut lines {
        if let Some((start, end)) = super::file_name(line) {
            let (before, after) = (&line[..start], &line[end..]);
            let mark = if before.ends_with('"') { "" } else { "\"" };
            // It keeps what it says about the format, unless the file has another one now.
            let [old, new] = [&line[start..end], file].map(file_kind);
            let after = if old == new {
                after.to_owned()
            } else {
                after.replacen(old, new, 1)
            };
            *line = format!("{before}{mark}{}{mark}{after}", super::edit::fitting(file));
            has_file = true;
        }
    }
    if !has_file {
        // Within the tags of a file, there is no need to say which one it is for.
        let track = lines.iter().position(|line| is_track(line));
        let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
        lines.insert(track.unwrap_or(0), file_line(file).replace('\n', end));
    }
    mark.to_owned() + &lines.concat()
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
    track: &mut Track,
    start: Position,
    (before, after): (Option<Position>, Option<Position>),
) {
    let mut has_start = false;
    track.retain_mut(|line| {
        let Some((number, at)) = index_of(line) else {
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

/// The number and place of a mark.
pub(super) fn index_of(line: &str) -> Option<(u32, Position)> {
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
        assert_eq!(arrange(SHEET, &same, 3), Ok(format!("{SHEET}\r\n")));
        let milliseconds = [0, 243_987, 540_000].map(Position::millis);
        let near = (1..).zip(milliseconds);
        let near = near.map(|(was, start)| Placed {
            was: Some(was),
            start,
        });
        let near: Vec<_> = near.collect();
        assert_eq!(arrange(SHEET, &near, 3), Ok(format!("{SHEET}\r\n")));
    }

    #[test]
    fn a_mark_at_the_start_belongs_to_no_line() {
        let marked = |text: &str| format!("\u{feff}{text}");
        let sheet = "TRACK 01 AUDIO\nTITLE \"One\"\nINDEX 01 00:00:00\n\
            TRACK 02 AUDIO\nTITLE \"Two\"\nINDEX 01 04:00:00\n";
        let second = placed(&[(1, "0:0:0"), (2, "5:0:0")]);
        let expected = marked(&sheet.replace("04:00", "05:00"));
        assert_eq!(arrange(&marked(sheet), &second, 2), Ok(expected));
        let named = name_file(&marked("FILE one.wav WAVE\n"), "two.wav");
        assert_eq!(named, marked("FILE \"two.wav\" WAVE\n"));
        let other = name_file("FILE \"one.flac\" WAVE\r\n", "two.mp3");
        assert_eq!(other, "FILE \"two.mp3\" MP3\r\n");
        let same = name_file("FILE \"one.mp3\" WAVE\n", "two.mp3");
        assert_eq!(same, "FILE \"two.mp3\" WAVE\n", "nothing has changed there");
        let unnamed = name_file(&marked(sheet), "two.mp3");
        assert_eq!(unnamed, marked(&format!("FILE \"two.mp3\" MP3\n{sheet}")));
    }

    #[test]
    fn a_start_moves_with_the_marks_that_still_fit() {
        let moved = |start| {
            let songs = placed(&[(1, "0:0:0"), (2, start), (3, "9:0:0")]);
            let text = arrange(SHEET, &songs, 3).unwrap();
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
        assert_eq!(arrange(SHEET, &songs, 3).unwrap(), expected);
    }

    #[test]
    fn what_is_no_song_of_the_recording_stays() {
        const DATA: &str = "TITLE \"Files\"\nINDEX 00 00:58:00\nINDEX 01 01:00:00\n";
        let song = |number, start| format!("TRACK {number:02} AUDIO\nINDEX 01 00:{start}:00\n");
        let data = |number| format!("TRACK {number:02} MODE1/2352\n{DATA}");
        let late = "TRACK 09 AUDIO\nTITLE \"Late\"\nINDEX 01 02:00:00\n";
        let start = "FILE \"a.wav\" WAVE\n";
        let sheet = [
            start,
            &song(5, "00"),
            &song(6, "30"),
            &song(7, "40"),
            &data(8),
            late,
        ]
        .concat();
        // Data has a number too, and one of the songs starts after the end of the file.
        for (songs, expected) in [
            (
                placed(&[(1, "0:0:0"), (2, "0:30:0"), (3, "0:40:0")]),
                sheet.clone(),
            ),
            (
                placed(&[(1, "0:0:0"), (2, "0:30:0")]),
                [
                    start,
                    &song(5, "00"),
                    &song(6, "30"),
                    &data(7),
                    &late.replace("09", "08"),
                ]
                .concat(),
            ),
            (
                placed(&[(1, "0:0:0"), (2, "0:30:0"), (3, "0:40:0"), (0, "0:50:0")]),
                [
                    start,
                    &song(5, "00"),
                    &song(6, "30"),
                    &song(7, "40"),
                    &song(8, "50"),
                    &data(9),
                    &late.replace("09", "10"),
                ]
                .concat(),
            ),
        ] {
            assert_eq!(arrange(&sheet, &songs, 3), Ok(expected));
        }
        // The data has its gap from there on, and a song after it would get another number.
        for songs in [
            &[(1, "0:0:0"), (2, "0:30:0"), (3, "0:40:0"), (0, "0:59:0")][..],
            &[(1, "0:0:0"), (2, "0:30:0"), (3, "1:10:0")],
        ] {
            assert_eq!(arrange(&sheet, &placed(songs), 3), Err(IN_THE_WAY));
        }
    }

    #[test]
    fn a_new_sheet_can_be_read() {
        let values = |field| (field == Field::Artist).then(|| "The \"Quiet\" Hours".to_owned());
        let songs = placed(&[(0, "0:0:0"), (0, "2:0:5")]);
        let text = create("Low Season.mp3", &heading(values), &songs).unwrap();
        let expected = "PERFORMER \"The 'Quiet' Hours\"\nFILE \"Low Season.mp3\" MP3\n\
            \x20 TRACK 01 AUDIO\n    INDEX 01 00:00:00\n\
            \x20 TRACK 02 AUDIO\n    INDEX 01 02:00:05\n";
        assert_eq!(text, expected.replace('\n', "\r\n"));
        let sheet = Sheet::new(&text).unwrap();
        assert_eq!(sheet.songs.songs[1].start, songs[1].start);
    }
}
