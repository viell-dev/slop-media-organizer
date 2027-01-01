use std::path::{Path, PathBuf};

use super::{
    super::tests::{broken, metadata},
    *,
};
use crate::tags::{Custom, Fields, Kept};

/// A grid with files that have these tags. The last file cannot be read.
fn grid(tags: &[Fields]) -> Grid {
    let files = (0..=tags.len()).map(|index| PathBuf::from(format!("{index}.flac")));
    let mut records = Records::new("/music".into(), files.collect(), Custom::default());
    for (record, fields) in (0..).map(RecordId).zip(tags) {
        records.set(record, Ok(metadata(fields.clone())));
    }
    records.set(RecordId(tags.len().try_into().unwrap()), Err(broken()));
    Grid::new(Box::new(records))
}

/// The texts of a record for the gain, the peak, the range and the reference loudness.
fn texts(grid: &Grid, kind: Kind, record: u32) -> [String; 4] {
    kind.tags().map(|tag| {
        let cell = cell(grid, RecordId(record), tag).unwrap();
        grid.value(cell).into_owned()
    })
}

/// Apply what is measured of tones with these levels in the files of these records. One without a
/// level cannot be measured.
fn apply(calculation: Calculation, grid: &mut Grid, files: &[(u32, Option<f32>)]) -> Calculated {
    let records: Vec<_> = files.iter().map(|&(record, _)| RecordId(record)).collect();
    let mut measured = Measured::new(calculation, grid, &records);
    for &(record, level) in files {
        let result = level.map(Loudness::of_tone).ok_or("not found".to_owned());
        measured.add(RecordId(record), result);
    }
    measured.apply(grid);
    measured.result()
}

fn reasons(grid: &Grid) -> Vec<(RecordId, String)> {
    let records = grid.source::<Records>().unwrap();
    let issues = records.issues().into_iter();
    let skipped = issues.filter(|(issue, _)| issue.title().starts_with("Skipped: "));
    skipped
        .map(|(issue, record)| (record, issue.reason().into_owned()))
        .collect()
}

/// One recording and both songs in it, which have the album of their file.
fn recording() -> Grid {
    use crate::{
        folder::Opened,
        subtracks::{self, Beside},
    };

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("live.flac");
    let cue = "FILE \"live.flac\" WAVE\n\
        TRACK 01 AUDIO\n TITLE \"One\"\n INDEX 01 00:01:00\n\
        TRACK 02 AUDIO\n TITLE \"Two\"\n INDEX 01 03:00:00\n";
    std::fs::write(path.with_extension("cue"), cue).unwrap();
    let beside = Beside::read(&path).unwrap().unwrap();
    let data = metadata(Fields::from([(Field::Album, vec!["Live".into()])]));
    let songs = subtracks::list(data.in_file(), Some(&beside), data.properties.duration());
    let opened = Opened {
        file: true,
        songs,
        expanded: false,
    };
    let mut records = Records::new(PathBuf::new(), vec![path], Custom::default())
        .with_library(vec![Some(Kept::default())])
        .with_songs(vec![opened]);
    records.set_sheet(RecordId(0), Some(beside));
    records.set(RecordId(0), Ok(data));
    Grid::new(Box::new(records))
}

#[test]
fn each_selected_song_is_a_track_but_sound_counts_only_once_towards_an_album() {
    let mut grid = recording();
    let levels = [(2, Some(0.125)), (0, Some(0.5)), (1, Some(0.25))];
    let result = apply(Calculation::TracksAndAlbums, &mut grid, &levels);
    assert_eq!(result.files, 3);
    assert_eq!(
        result.library, 2,
        "the sheet only has track values for a song"
    );
    for (row, peak) in ["0.500000", "0.250000", "0.125000"].into_iter().enumerate() {
        let row = u32::try_from(row).unwrap();
        assert_eq!(texts(&grid, Kind::Track, row)[1], peak);
        assert_eq!(texts(&grid, Kind::Album, row)[0], "-11.99 dB");
    }

    // Without the recording, both songs contribute. They also work as one track.
    for (calculation, kind) in [
        (Calculation::Albums, Kind::Album),
        (Calculation::OneTrack, Kind::Track),
    ] {
        let mut grid = recording();
        let result = apply(calculation, &mut grid, &[levels[0], levels[2]]);
        assert_eq!(result.files, 2);
        assert_eq!(texts(&grid, kind, 0), [""; 4]);
        let songs = [0.125, 0.25].map(Loudness::of_tone);
        let expected = Values::of(&songs).unwrap();
        for row in [1, 2] {
            assert_eq!(texts(&grid, kind, row)[0], expected.gain);
            assert_eq!(texts(&grid, kind, row)[1], expected.peak);
        }
    }
}

#[test]
fn a_song_that_disappeared_is_not_measured_as_its_file() {
    let mut grid = recording();
    grid.update_source(|records: &mut Records| records.set_sheet(RecordId(0), None));
    let result = apply(Calculation::Tracks, &mut grid, &[(1, Some(0.5))]);
    assert_eq!(result.skipped, 1);
    assert_eq!(grid.pending_edits(), 0);
    assert!(reasons(&grid)[0].1.contains("no longer"));
    let rows = [0, 1].map(RecordId);
    for calculation in [Calculation::OneTrack, Calculation::OneAlbum] {
        let measured = Measured::new(calculation, &grid, &rows);
        assert_eq!(measured.files(), []);
    }
}

#[test]
fn each_kind_of_calculation_has_its_own_tags() {
    let mut grid = grid(&vec![Fields::new(); 2]);
    let levels = [(0, Some(0.5)), (1, Some(0.125))];
    let done = Calculated {
        files: 2,
        ..Calculated::default()
    };
    assert_eq!(apply(Calculation::Tracks, &mut grid, &levels), done);
    // Each one is 12 dB apart from the other.
    assert_eq!(
        texts(&grid, Kind::Track, 0),
        ["-11.99 dB", "0.500000", "", ""]
    );
    assert_eq!(
        texts(&grid, Kind::Track, 1),
        ["0.06 dB", "0.125000", "", ""]
    );
    assert_eq!(texts(&grid, Kind::Album, 0), [""; 4]);

    assert_eq!(apply(Calculation::OneAlbum, &mut grid, &levels), done);
    let album = texts(&grid, Kind::Album, 0);
    assert_eq!(album[1], "0.500000");
    assert_eq!(texts(&grid, Kind::Album, 1), album);
    assert_eq!(texts(&grid, Kind::Track, 1)[0], "0.06 dB");

    assert_eq!(apply(Calculation::OneTrack, &mut grid, &levels), done);
    assert_eq!(texts(&grid, Kind::Track, 0), album);
    assert_eq!(texts(&grid, Kind::Track, 1), album);
    // Every command is one step.
    assert_eq!(grid.undo(), 3);
    assert_eq!(texts(&grid, Kind::Track, 1)[0], "0.06 dB");
    assert_eq!(texts(&grid, Kind::Album, 1), album);
    assert_eq!(grid.undo(), 4);
    assert_eq!(grid.undo(), 4);
    assert_eq!(grid.pending_edits(), 0);
}

/// The known limit: a file belongs to the files that it was measured with last.
#[test]
fn a_file_that_is_measured_with_others_leaves_those_from_before() {
    let mut grid = grid(&vec![Fields::new(); 3]);
    let files = [(0, Some(0.5)), (1, Some(0.25)), (2, Some(0.125))];
    apply(Calculation::OneTrack, &mut grid, &files[..2]);
    let [first, second] = [0, 1].map(|record| texts(&grid, Kind::Track, record));
    assert_eq!(first, second);
    apply(Calculation::OneTrack, &mut grid, &files[1..]);
    let [one, two, three] = [0, 1, 2].map(|record| texts(&grid, Kind::Track, record));
    assert_eq!(one, first);
    assert_ne!(two, second);
    assert_eq!(two, three);
}

#[test]
fn a_range_and_a_reference_only_change_where_they_are() {
    let old = |tags: &[Field]| {
        let values = tags.iter().map(|&tag| (tag, vec!["83.0 dB".to_owned()]));
        values.collect::<Fields>()
    };
    let loudness =
        |value: &str| Fields::from([(Field::ReplayGainReferenceLoudness, vec![value.to_owned()])]);
    let mut grid = grid(&[
        old(&[
            Field::ReplayGainTrackRange,
            Field::ReplayGainAlbumRange,
            Field::ReplayGainReferenceLoudness,
        ]),
        Fields::new(),
        loudness("-23.00 LUFS"),
    ]);
    apply(
        Calculation::Tracks,
        &mut grid,
        &[(0, Some(0.5)), (1, Some(0.5)), (2, Some(0.5))],
    );
    let [_, _, range, reference] = texts(&grid, Kind::Track, 0);
    assert_eq!([&*range, &*reference], ["0.00 dB", "89.0 dB"]);
    assert_eq!(texts(&grid, Kind::Album, 0)[2], "83.0 dB");
    let [_, _, range, reference] = texts(&grid, Kind::Track, 2);
    assert_eq!([&*range, &*reference], ["", "-18.00 LUFS"]);
    let [_, _, range, reference] = texts(&grid, Kind::Track, 1);
    assert_eq!([&*range, &*reference], ["", ""]);
}

#[test]
fn files_without_a_value_have_a_reason() {
    let mut grid = grid(&vec![Fields::new(); 3]);
    // The last one can be played, but its tags cannot be read.
    let files = [(0, Some(0.5)), (1, Some(0.0)), (2, None), (3, Some(0.5))];
    let each = apply(Calculation::Tracks, &mut grid, &files);
    let expected = Calculated {
        files: 1,
        skipped: 2,
        ..Calculated::default()
    };
    assert_eq!(each, expected);
    let missing = (RecordId(2), "Not measured: not found".to_owned());
    assert_eq!(reasons(&grid), [(RecordId(1), SILENT.to_owned()), missing]);
    // What counts as one needs all of its files.
    grid.undo();
    let one = apply(Calculation::OneAlbum, &mut grid, &files);
    let expected = Calculated {
        skipped: 1,
        ..Calculated::default()
    };
    assert_eq!(one, expected);
    assert_eq!(grid.pending_edits(), 0);
    let missing = "Not measured, so the files that count as one with it have no values: not found";
    assert_eq!(reasons(&grid), [(RecordId(2), missing.to_owned())]);
    // A silent file has the values of the others that it belongs to.
    let one = apply(Calculation::OneTrack, &mut grid, &files[..2]);
    assert_eq!((one.files, one.skipped), (2, 0));
    let own = texts(&grid, Kind::Track, 1);
    assert_eq!(own, texts(&grid, Kind::Track, 0));
    let silent = apply(Calculation::OneTrack, &mut grid, &files[1..2]);
    assert_eq!((silent.files, silent.skipped), (0, 1));
}

#[test]
fn files_without_a_place_for_the_tags_are_told_apart() {
    let mut custom = Custom::default();
    for tag in Calculation::Tracks.filled() {
        custom.choose(tag, Some(Vec::new()));
    }
    for (kept, expected) in [
        (
            None,
            Calculated {
                skipped: 1,
                ..Calculated::default()
            },
        ),
        (
            Some(Kept::default()),
            Calculated {
                files: 1,
                library: 1,
                ..Calculated::default()
            },
        ),
    ] {
        let files = vec!["a.flac".into()];
        let records = Records::new("/music".into(), files, custom.clone());
        let mut records = records.with_library(vec![kept]);
        records.set(RecordId(0), Ok(metadata(Fields::new())));
        let mut grid = Grid::new(Box::new(records));
        let result = apply(Calculation::Tracks, &mut grid, &[(0, Some(0.5))]);
        assert_eq!(result, expected);
    }
}

/// Measuring takes long, so it is not done for nothing.
#[test]
fn only_files_with_a_place_for_values_are_measured() {
    let mut custom = Custom::default();
    for tag in Calculation::TracksAndAlbums.filled() {
        custom.choose(tag, Some(Vec::new()));
    }
    let files = ["0.flac", "1.flac"].map(PathBuf::from).to_vec();
    let records = Records::new("/music".into(), files, custom);
    // Only the library has a place, and only for the first file.
    let mut records = records.with_library(vec![Some(Kept::default()), None]);
    let album = |name: &str| Fields::from([(Field::Album, vec![name.to_owned()])]);
    records.set(RecordId(0), Ok(metadata(album("High"))));
    records.set(RecordId(1), Ok(metadata(album("Low"))));
    let grid = Grid::new(Box::new(records));
    for (calculation, files, albums) in [
        (Calculation::TracksAndAlbums, 1, 1),
        (Calculation::Tracks, 1, 0),
        // The second file is a part of what the first one gets.
        (Calculation::OneAlbum, 2, 1),
    ] {
        let measured = Measured::new(calculation, &grid, &[0, 1].map(RecordId));
        assert_eq!(measured.files().len(), files, "{calculation:?}");
        assert_eq!(measured.albums(), albums, "{calculation:?}");
        assert_eq!(measured.result().skipped, 2 - files, "{calculation:?}");
    }
}

/// Only the values that a file gets count, and one without an album gets none for it.
#[test]
fn values_without_a_place_are_counted_before() {
    let mut custom = Custom::default();
    custom.choose(Field::ReplayGainAlbumPeak, Some(Vec::new()));
    let files = ["0.flac", "1.flac"].map(PathBuf::from).to_vec();
    let records = Records::new("/music".into(), files, custom);
    let mut records = records.with_library(vec![Some(Kept::default()); 2]);
    let low = Fields::from([(Field::Album, vec!["Low".to_owned()])]);
    records.set(RecordId(0), Ok(metadata(low)));
    records.set(RecordId(1), Ok(metadata(Fields::new())));
    let grid = Grid::new(Box::new(records));
    for (calculation, count) in [
        (Calculation::TracksAndAlbums, 1),
        (Calculation::Tracks, 0),
        (Calculation::Albums, 1),
        (Calculation::OneAlbum, 2),
    ] {
        let measured = Measured::new(calculation, &grid, &[0, 1].map(RecordId));
        assert_eq!(measured.only_in_library(&grid), count, "{calculation:?}");
    }
}

/// Files of two albums, of which one has no album artist and is in two folders, and one file that is
/// of no album.
#[test]
fn files_are_measured_with_the_others_of_their_album() {
    let tags = |album: &str, artist: &str| {
        let texts = [(Field::Album, album), (Field::AlbumArtist, artist)];
        let texts = texts.into_iter().filter(|(_, text)| !text.is_empty());
        texts
            .map(|(field, text)| (field, vec![text.to_owned()]))
            .collect::<Fields>()
    };
    let songs = [
        ("a/1.flac", tags("Low", "Ada")),
        ("a/2.flac", tags("Hits", "")),
        ("b/1.flac", tags("Low", "Ada")),
        ("b/2.flac", tags("Hits", "")),
        ("b/3.flac", tags("", "Ada")),
    ];
    let new = || {
        let files = songs.iter().map(|(path, _)| PathBuf::from(path));
        let mut records = Records::new("/music".into(), files.collect(), Custom::default());
        for (record, (_, fields)) in (0..).map(RecordId).zip(&songs) {
            records.set(record, Ok(metadata(fields.clone())));
        }
        Grid::new(Box::new(records))
    };
    let peaks = |grid: &Grid, kind| [0, 1, 2, 3, 4].map(|row| texts(grid, kind, row)[1].clone());
    let levels = [0.5, 0.25, 0.125, 0.75, 1.0];
    let files: Vec<_> = (0..).zip(levels.map(Some)).collect();
    let own = levels.map(|level| format!("{level:.6}"));
    let common = ["0.500000", "0.250000", "0.500000", "0.750000", ""];

    let mut grid = new();
    let result = apply(Calculation::TracksAndAlbums, &mut grid, &files);
    let all = Calculated {
        files: 5,
        without_album: 1,
        ..Calculated::default()
    };
    assert_eq!(result, all);
    assert_eq!(peaks(&grid, Kind::Track), own);
    assert_eq!(peaks(&grid, Kind::Album), common);
    assert_eq!(grid.undo(), 18, "both are one step");

    let result = apply(Calculation::Albums, &mut grid, &files);
    assert_eq!(result, Calculated { files: 4, ..all });
    assert_eq!(peaks(&grid, Kind::Track), [""; 5]);
    assert_eq!(peaks(&grid, Kind::Album), common);

    // What the user has typed counts, whether it is saved or not.
    let mut grid = new();
    let album = cell(&grid, RecordId(4), Field::Album).unwrap();
    grid.edit(album, "Low");
    apply(Calculation::Albums, &mut grid, &files);
    assert_eq!(texts(&grid, Kind::Album, 4)[1], "1.000000");
    assert_eq!(texts(&grid, Kind::Album, 0)[1], "1.000000");
}

/// An album has its values once all of its files are measured, and the others do not wait for it.
#[test]
fn values_are_there_as_soon_as_they_are_known() {
    let album = |name: &str| {
        let fields = [(Field::Album, name), (Field::AlbumArtist, "Ada")];
        fields.map(|(field, text)| (field, vec![text.to_owned()]))
    };
    let tags = ["Low", "Low", "High", "High"].map(|name| Fields::from(album(name)));
    let mut grid = grid(&tags);
    let records = [0, 1, 2, 3].map(RecordId);
    let mut measured = Measured::new(Calculation::TracksAndAlbums, &grid, &records);
    assert_eq!(measured.files(), records);
    let sound = |level| Ok(Loudness::of_tone(level));
    measured.add(RecordId(0), sound(0.5));
    measured.add(RecordId(2), sound(0.5));
    measured.apply(&mut grid);
    assert_eq!(measured.result(), Calculated::default());
    assert_eq!(grid.pending_edits(), 0);
    measured.add(RecordId(1), sound(0.25));
    measured.apply(&mut grid);
    assert_eq!(measured.result().files, 2);
    assert_eq!(grid.pending_edits(), 8);

    // The album of a file that cannot be measured has no values, but its other files have theirs.
    measured.add(RecordId(3), Err("not found".into()));
    measured.apply(&mut grid);
    let result = measured.result();
    assert_eq!((result.files, result.partly, result.skipped), (2, 1, 1));
    assert_eq!(measured.applied(), 4);
    assert_eq!(texts(&grid, Kind::Track, 2)[1], "0.500000");
    assert_eq!(texts(&grid, Kind::Album, 2)[1], "");
    let reason = "Not measured, so its album has no new values: not found";
    assert_eq!(reasons(&grid), [(RecordId(3), reason.to_owned())]);
}

/// Files are saved one after another, but an album at once.
#[test]
fn values_are_applied_in_parts() {
    let low = Fields::from([(Field::Album, vec!["Low".to_owned()])]);
    let mut grid = grid(&[low.clone(), low, Fields::new(), Fields::new()]);
    let records = [0, 1, 2, 3].map(RecordId);
    let mut measured = Measured::new(Calculation::TracksAndAlbums, &grid, &records);
    for record in records {
        measured.add(record, Ok(Loudness::of_tone(0.5)));
    }
    for files in [2, 3, 4] {
        assert!(measured.is_waiting());
        measured.apply_next(&mut grid);
        assert_eq!(
            (measured.result().files, measured.applied()),
            (files, files)
        );
    }
    assert!(!measured.is_waiting());
    assert_eq!(texts(&grid, Kind::Track, 3)[1], "0.500000");
    // One that could not be saved, also of those from before.
    measured.not_saved(RecordId(0));
    measured.not_saved(RecordId(3));
    assert_eq!(measured.result().files, 2);
}

/// Without one of its files, the album would get other values. The library knows that the file is of
/// it. The others still have values as tracks.
#[test]
fn an_album_with_a_file_that_cannot_be_read_keeps_its_values() {
    let tags = ["Low", "Low", "High"].map(|name| (Field::Album, vec![name.to_owned()]));
    let files = ["0.flac", "1.flac", "2.flac", "3.flac"].map(PathBuf::from);
    let low = Album::of(|_| "Low".to_owned(), Path::new("/music/3.flac"));
    for (calculation, measures, files_done) in [
        (Calculation::TracksAndAlbums, 3, 1),
        (Calculation::Albums, 1, 1),
        (Calculation::Tracks, 3, 3),
    ] {
        let records = Records::new("/music".into(), files.to_vec(), Custom::default());
        let mut records = records.with_albums(vec![None, None, None, low.clone()]);
        for (record, tag) in (0..).map(RecordId).zip(&tags) {
            // Only the name of the album counts here, as the library has an album artist too.
            let artist = (Field::AlbumArtist, vec!["Low".to_owned()]);
            records.set(record, Ok(metadata(Fields::from([tag.clone(), artist]))));
        }
        records.set(RecordId(3), Err(broken()));
        let mut grid = Grid::new(Box::new(records));
        let all = [0, 1, 2, 3].map(RecordId);
        let mut measured = Measured::new(calculation, &grid, &all);
        assert_eq!(measured.files().len(), measures);
        assert_eq!(measured.albums(), usize::from(calculation.by_album()));
        for &file in &measured.files().to_vec() {
            measured.add(file, Ok(Loudness::of_tone(0.5)));
        }
        measured.apply(&mut grid);
        let result = measured.result();
        assert_eq!(result.files, files_done, "{calculation:?}");
        let partly = calculation == Calculation::TracksAndAlbums;
        assert_eq!(result.partly, if partly { 2 } else { 0 });
        assert_eq!(texts(&grid, Kind::Album, 0)[1], "");
        let track = if calculation == Calculation::Albums {
            ""
        } else {
            "0.500000"
        };
        assert_eq!(texts(&grid, Kind::Track, 0)[1], track);
        let reasons = reasons(&grid);
        assert_eq!(reasons.is_empty(), !calculation.by_album(), "{reasons:?}");
    }
}

/// A silent track still gets the values of its album.
#[test]
fn a_silent_track_is_part_of_its_album() {
    let tags = vec![Fields::from([(Field::Album, vec!["Low".to_owned()])]); 2];
    let mut grid = grid(&tags);
    let files = [(0, Some(0.5)), (1, Some(0.0))];
    let result = apply(Calculation::TracksAndAlbums, &mut grid, &files);
    assert_eq!((result.files, result.partly, result.skipped), (1, 1, 1));
    assert_eq!(texts(&grid, Kind::Track, 1), [""; 4]);
    assert_eq!(texts(&grid, Kind::Album, 1), texts(&grid, Kind::Album, 0));
    assert_eq!(reasons(&grid), [(RecordId(1), SILENT.to_owned())]);
}
