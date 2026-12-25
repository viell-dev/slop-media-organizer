use std::path::PathBuf;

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
fn texts(grid: &Grid, calculation: Calculation, record: u32) -> [String; 4] {
    let record = RecordId(record);
    let columns = grid.source::<Records>().unwrap().columns();
    calculation.tags().map(|tag| {
        let field = columns.field(Column::Tag(tag)).unwrap();
        grid.value(CellId { record, field }).into_owned()
    })
}

/// Apply what is measured of tones with these levels in the files of these records. One without a
/// level cannot be measured.
fn apply(calculation: Calculation, grid: &mut Grid, files: &[(u32, Option<f32>)]) -> Calculated {
    let mut measured = Measured::new(calculation);
    for &(record, level) in files {
        let result = level.map(Loudness::of_tone).ok_or("not found".to_owned());
        measured.add(RecordId(record), result);
    }
    measured.apply(grid)
}

fn reasons(grid: &Grid) -> Vec<(RecordId, String)> {
    let records = grid.source::<Records>().unwrap();
    let issues = records.issues().into_iter();
    let skipped = issues.filter(|(issue, _)| issue.title().starts_with("Skipped: "));
    skipped
        .map(|(issue, record)| (record, issue.reason().into_owned()))
        .collect()
}

#[test]
fn each_kind_of_calculation_has_its_own_tags() {
    let mut grid = grid(&vec![Fields::new(); 2]);
    let levels = [(0, Some(0.5)), (1, Some(0.125))];
    let done = Calculated {
        files: 2,
        ..Calculated::default()
    };
    assert_eq!(apply(Calculation::EachTrack, &mut grid, &levels), done);
    // Each one is 12 dB apart from the other.
    assert_eq!(
        texts(&grid, Calculation::EachTrack, 0),
        ["-11.99 dB", "0.500000", "", ""]
    );
    assert_eq!(
        texts(&grid, Calculation::EachTrack, 1),
        ["0.06 dB", "0.125000", "", ""]
    );
    assert_eq!(texts(&grid, Calculation::OneAlbum, 0), [""; 4]);

    assert_eq!(apply(Calculation::OneAlbum, &mut grid, &levels), done);
    let album = texts(&grid, Calculation::OneAlbum, 0);
    assert_eq!(album[1], "0.500000");
    assert_eq!(texts(&grid, Calculation::OneAlbum, 1), album);
    assert_eq!(texts(&grid, Calculation::EachTrack, 1)[0], "0.06 dB");

    assert_eq!(apply(Calculation::OneTrack, &mut grid, &levels), done);
    assert_eq!(texts(&grid, Calculation::OneTrack, 0), album);
    assert_eq!(texts(&grid, Calculation::OneTrack, 1), album);
    // Every command is one step.
    assert_eq!(grid.undo(), 3);
    assert_eq!(texts(&grid, Calculation::EachTrack, 1)[0], "0.06 dB");
    assert_eq!(texts(&grid, Calculation::OneAlbum, 1), album);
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
    let [first, second] = [0, 1].map(|record| texts(&grid, Calculation::OneTrack, record));
    assert_eq!(first, second);
    apply(Calculation::OneTrack, &mut grid, &files[1..]);
    let [one, two, three] = [0, 1, 2].map(|record| texts(&grid, Calculation::OneTrack, record));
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
        Calculation::EachTrack,
        &mut grid,
        &[(0, Some(0.5)), (1, Some(0.5)), (2, Some(0.5))],
    );
    let [_, _, range, reference] = texts(&grid, Calculation::EachTrack, 0);
    assert_eq!([&*range, &*reference], ["0.00 dB", "89.0 dB"]);
    assert_eq!(texts(&grid, Calculation::OneAlbum, 0)[2], "83.0 dB");
    let [_, _, range, reference] = texts(&grid, Calculation::EachTrack, 2);
    assert_eq!([&*range, &*reference], ["", "-18.00 LUFS"]);
    let [_, _, range, reference] = texts(&grid, Calculation::EachTrack, 1);
    assert_eq!([&*range, &*reference], ["", ""]);
}

#[test]
fn files_without_a_value_have_a_reason() {
    let mut grid = grid(&vec![Fields::new(); 3]);
    // The last one can be played, but its tags cannot be read.
    let files = [(0, Some(0.5)), (1, Some(0.0)), (2, None), (3, Some(0.5))];
    let each = apply(Calculation::EachTrack, &mut grid, &files);
    let expected = Calculated {
        files: 1,
        library: 0,
        skipped: 2,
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
    let own = texts(&grid, Calculation::OneTrack, 1);
    assert_eq!(own, texts(&grid, Calculation::OneTrack, 0));
    let silent = apply(Calculation::OneTrack, &mut grid, &files[1..2]);
    assert_eq!((silent.files, silent.skipped), (0, 1));
}

#[test]
fn files_without_a_place_for_the_tags_are_told_apart() {
    let mut custom = Custom::default();
    for tag in Calculation::EachTrack.filled() {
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
                skipped: 0,
            },
        ),
    ] {
        let files = vec!["a.flac".into()];
        let records = Records::new("/music".into(), files, custom.clone());
        let mut records = records.with_library(vec![kept]);
        records.set(RecordId(0), Ok(metadata(Fields::new())));
        let mut grid = Grid::new(Box::new(records));
        let result = apply(Calculation::EachTrack, &mut grid, &[(0, Some(0.5))]);
        assert_eq!(result, expected);
    }
}
