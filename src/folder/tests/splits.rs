//! Cells with the artist of a file, which can be split into names.

use std::borrow::Cow;

use super::{
    super::splitting::{
        self, Guess, Origin, Outcome, Rules, Splitter, guesses, sorted_names, split_selected,
    },
    *,
};
use crate::{
    subtracks::SongEdits,
    tags::{Format, Id3Version, Items, Location, NativeKey, Split, Use},
};

const NO_FIELD: &str = "The settings give this tag no field that a save writes in such files";

pub(super) const SPLIT: &str = "␟Nora Vale␟ feat. ␟Tom Reed␟";

/// A grid with one FLAC file for each list of tags.
pub(super) fn songs<const N: usize>(songs: [&[(Field, &[&str])]; N]) -> Grid {
    songs_with(TagKind::Vorbis, songs)
}

/// Definitions with which a save adds no other tag to a file and leaves the version of its own.
pub(super) fn as_they_are() -> Custom {
    let mut custom = Custom::default();
    let mut rules = custom.rules().clone();
    rules.id3 = Id3Version::Same;
    rules.choose(Format::Wav, Location::Id3, Use::Read);
    custom.set_rules(rules);
    custom
}

pub(super) fn songs_with<const N: usize>(tag: TagKind, songs: [&[(Field, &[&str])]; N]) -> Grid {
    let names = (0..N).map(|song| PathBuf::from(format!("{song}.flac")));
    let mut records = Records::new(PathBuf::new(), names.collect(), as_they_are());
    for (song, tags) in (0..).zip(songs) {
        let tags = tags.iter().map(|(field, values)| {
            let values = values.iter().map(|&value| value.to_owned());
            (*field, values.collect())
        });
        records.set(RecordId(song), Ok(tagged(tag, tags.collect())));
    }
    Grid::new(Box::new(records))
}

fn cell(song: u32, tag: Field) -> CellId {
    CellId {
        record: RecordId(song),
        field: field(Column::Tag(tag)),
    }
}

/// What the unsaved edits of the first song write.
pub(super) fn edits(grid: &Grid) -> Fields {
    let records = grid.source::<Records>().unwrap();
    let mut edits = records.edits(grid.changes());
    edits.remove(&RecordId(0)).unwrap_or_default()
}

/// The guesses for a cell, with bars around the names.
fn guessed(grid: &Grid, cell: CellId) -> Vec<(Origin, String)> {
    let rules = Rules::default();
    let guesses = guesses(grid, cell, &Splitter::new(&rules));
    let guesses = guesses.into_iter();
    guesses
        .map(|Guess { origin, parts }| (origin, parts.join("|")))
        .collect()
}

#[test]
fn a_cell_has_the_split_only_if_it_fits() {
    let grid = songs([
        &[
            (Field::Artist, &["Nora Vale feat. Tom Reed"]),
            (Field::ArtistSplit, &[SPLIT]),
        ],
        // Another program has changed the artist.
        &[
            (Field::Artist, &["Nora Vale"]),
            (Field::ArtistSplit, &[SPLIT]),
        ],
        &[(Field::Title, &[SPLIT])],
    ]);
    let split = |song, tag| grid.split(cell(song, tag)).map(Cow::into_owned);
    assert_eq!(split(0, Field::Artist).as_deref(), Some(SPLIT));
    assert_eq!(
        grid.value(cell(0, Field::Artist)),
        "Nora Vale feat. Tom Reed"
    );
    assert_eq!(split(1, Field::Artist), None);
    assert_eq!(grid.value(cell(1, Field::Artist)), "Nora Vale");
    assert_eq!(split(2, Field::Title), None);
    assert_eq!(grid.value(cell(2, Field::Title)), SPLIT);
}

#[test]
fn an_edit_changes_the_split_with_the_text() {
    let mut grid = songs([&[(Field::Artist, &["A & B"])]]);
    let artist = cell(0, Field::Artist);
    assert!(grid.resplit([(artist, SPLIT.to_owned())]) > 0);
    let text = vec!["Nora Vale feat. Tom Reed".to_owned()];
    let expected = Fields::from([
        (Field::Artist, text.clone()),
        (Field::ArtistSplit, vec![SPLIT.to_owned()]),
    ]);
    assert_eq!(edits(&grid), expected);
    grid.undo();
    assert_eq!(edits(&grid), Fields::new());

    let mut grid = songs([&[
        (Field::Artist, &["Nora Vale feat. Tom Reed"]),
        (Field::ArtistSplit, &[SPLIT]),
    ]]);
    // Only the split goes away, and the text stays.
    assert!(grid.resplit([(artist, text[0].clone())]) > 0);
    let expected = Fields::from([(Field::Artist, text), (Field::ArtistSplit, Vec::new())]);
    assert_eq!(edits(&grid), expected);
    grid.undo();
    grid.select_all();
    grid.clear_selected();
    let expected = [Field::Artist, Field::ArtistSplit].map(|field| (field, Vec::new()));
    assert_eq!(edits(&grid), Fields::from(expected));
}

#[test]
fn a_split_that_the_file_cannot_have_is_remarked() {
    // RIFF INFO has an artist, but no place for other tags.
    let song: &[(Field, &[&str])] = &[(Field::Artist, &["A & B"])];
    let artist = cell(0, Field::Artist);
    let mut grid = songs_with(TagKind::Riff, [song]);
    grid.resplit([(artist, SPLIT.to_owned())]);
    let reason = grid.invalid_reason(artist);
    assert_eq!(reason, Some(NO_FIELD));

    let mut records = Records::new(PathBuf::new(), paths(&["a.wav"]), as_they_are())
        .with_library(vec![Some(Kept::default())]);
    let fields = Fields::from([(Field::Artist, vec!["A & B".to_owned()])]);
    records.set(RecordId(0), Ok(tagged(TagKind::Riff, fields)));
    let mut grid = Grid::new(Box::new(records));
    assert_eq!(grid.remark(artist), None);
    grid.resplit([(artist, SPLIT.to_owned())]);
    assert_eq!(grid.invalid_reason(artist), None);
    let records = grid.source::<Records>().unwrap();
    records.review(grid.changes());
    assert_eq!(records.preview_count(iter::empty()), 1);
    let previews = records.previews(iter::empty());
    assert_eq!(previews[0].preview.library[0].values, [SPLIT]);
    let remark = grid.remark(artist).unwrap();
    assert!(
        remark.starts_with("The split is only in the library: "),
        "{remark}"
    );
}

/// Only the library can keep that a tag has no value where a field that is only read has one.
#[test]
fn a_clear_that_would_show_another_value_is_refused() {
    let artist = cell(0, Field::Artist);
    let keys = [("ARTIST", Use::Write), ("CREDIT", Use::Read)];
    let keys = keys.map(|(name, usage)| NativeKey::new(Location::Vorbis, name).with(usage));
    let mut custom = Custom::default();
    custom.choose(Field::Artist, Some(keys.into()));
    for in_library in [false, true] {
        let fields = Fields::from([(Field::Artist, vec!["Edited".to_owned()])]);
        let mut data = tagged(TagKind::Vorbis, fields);
        let items = Items::from_iter([("ARTIST", "Edited"), ("CREDIT", "Original")]);
        data.tags = Tags::from_iter([(TagKind::Vorbis, items)]);
        let kept = in_library.then(Kept::default);
        let records = Records::new(PathBuf::new(), paths(&["a.flac"]), custom.clone());
        let mut records = records.with_library(vec![kept]);
        records.set(RecordId(0), Ok(data));
        let mut grid = Grid::new(Box::new(records));
        assert!(grid.edit(artist, "Another"));
        assert_eq!(grid.invalid_reason(artist), None);
        grid.select_all();
        grid.clear_selected();
        let reason = "The file still has a value in a field that a save leaves alone";
        let expected = (!in_library).then_some(reason);
        assert_eq!(grid.invalid_reason(artist), expected);
        let records = grid.source::<Records>().unwrap();
        let mut edits = records.edits(grid.changes());
        let edits = edits.remove(&RecordId(0)).unwrap();
        let planned = records.plan_all(RecordId(0), &edits, &SongEdits::new());
        assert_eq!(planned.file.unwrap().is_ok(), in_library);
    }
}

/// A value can have the separator of several in it, and the text of a cell does not say which it is.
#[test]
fn the_values_of_a_tag_stay_what_they_are() {
    const TEXT: &str = "Nora; Tom";
    const SPLIT: &str = "␟Nora␟; ␟Tom␟";
    let artist = cell(0, Field::Artist);
    let split_all = |grid: &mut Grid| {
        grid.select_all();
        let rules = Rules::default();
        split_selected(grid, &Splitter::new(&rules))
    };
    let single: &[(Field, &[&str])] = &[(Field::Artist, &[TEXT])];
    let mut grid = songs([single]);
    assert_eq!(
        split_all(&mut grid),
        Outcome {
            split: 1,
            several: 0
        }
    );
    assert_eq!(grid.split(artist).unwrap(), SPLIT);

    let mut grid = songs([&[(Field::Artist, &[TEXT]), (Field::ArtistSplit, &[SPLIT])]]);
    grid.resplit([(artist, TEXT.to_owned())]);
    let expected = [
        (Field::Artist, vec![TEXT.to_owned()]),
        (Field::ArtistSplit, Vec::new()),
    ];
    assert_eq!(edits(&grid), Fields::from(expected), "only the split goes");

    // ID3v2.3 can have several values, although this app does not write them.
    for tag in [TagKind::Id3v23, TagKind::Vorbis] {
        let several: &[(Field, &[&str])] = &[(Field::Artist, &["Nora", "Tom"])];
        let mut grid = songs_with(tag, [several]);
        assert_eq!(grid.value(artist), TEXT);
        assert_eq!(
            split_all(&mut grid),
            Outcome {
                split: 0,
                several: 1
            },
            "{tag:?}"
        );
        assert_eq!(guessed(&grid, artist)[0].0, Origin::Values);
        assert!(grid.edit(artist, "Nora; Kim"));
        let several = if tag == TagKind::Vorbis { 2 } else { 1 };
        assert_eq!(edits(&grid)[&Field::Artist].len(), several);
    }
}

#[test]
fn the_names_are_guessed_from_what_the_file_has() {
    let grid = songs([
        &[
            (Field::Artist, &["Paper & Glass feat. Tom Reed"]),
            (Field::ArtistNames, &["Paper & Glass", "Tom Reed"]),
        ],
        &[
            (Field::Artist, &["Nora Vale feat. Tom Reed"]),
            // It leaves out the guest.
            (Field::ArtistNames, &["Nora Vale"]),
        ],
        &[(Field::Artist, &["Nora Vale", "Tom & Kim"])],
        &[(Field::Artist, &["Nora Vale"])],
        &[
            (Field::Artist, &["Nora Vale feat. Tom Reed"]),
            (Field::ArtistSplit, &["␟Nora Vale feat. Tom␟ ␟Reed␟"]),
        ],
        &[],
    ]);
    let artist = |song| guessed(&grid, cell(song, Field::Artist));
    let joiners = |text: &str| (Origin::Joiners, text.to_owned());
    assert_eq!(
        artist(0),
        [
            (Origin::Names, "|Paper & Glass| feat. |Tom Reed|".to_owned()),
            joiners("|Paper| & |Glass| feat. |Tom Reed|"),
        ]
    );
    assert_eq!(artist(1), [joiners("|Nora Vale| feat. |Tom Reed|")]);
    assert_eq!(
        artist(2),
        [
            (Origin::Values, "|Nora Vale||Tom & Kim|".to_owned()),
            joiners("|Nora Vale|; |Tom| & |Kim|"),
        ]
    );
    assert_eq!(artist(3), [joiners("|Nora Vale|")]);
    assert_eq!(
        artist(4),
        [
            (Origin::Split, "|Nora Vale feat. Tom| |Reed|".to_owned()),
            joiners("|Nora Vale| feat. |Tom Reed|"),
        ]
    );
    assert_eq!(artist(5), [joiners("||")]);
    assert_eq!(guessed(&grid, cell(0, Field::Title)), []);
}

#[test]
fn a_sort_order_is_split_like_its_names() {
    let artist = (Field::Artist, &["Nora Vale & Tom Reed"][..]);
    let sort = (Field::ArtistSort, &["Vale, Nora & Reed, Tom"][..]);
    let grid = songs([
        &[artist, sort],
        &[
            (Field::Artist, &["Nora Vale & Tom Reed"]),
            (Field::ArtistSplit, &["␟Nora Vale & Tom Reed␟"]),
            sort,
        ],
        &[
            (Field::Artist, &["Nick Cave & the Bad Seeds"]),
            (Field::ArtistSort, &["Cave, Nick & the Bad Seeds"]),
        ],
        &[(Field::Artist, &["Nora Vale", "Tom Reed"]), sort],
        &[sort],
    ]);
    let sort = |song| {
        let cell = cell(song, Field::ArtistSort);
        let rules = Rules::default();
        let sorted = sorted_names(&grid, cell, &Splitter::new(&rules));
        assert_eq!(sorted.guessed, song == 0, "{song}");
        let guesses = guessed(&grid, cell);
        (guesses.last().unwrap().1.clone(), sorted.names.join("; "))
    };
    let whole = "|Vale, Nora & Reed, Tom|";
    let both = "Nora Vale; Tom Reed";
    assert_eq!(
        sort(0),
        ("|Vale, Nora| & |Reed, Tom|".into(), both.into()),
        "by the guess for the artist"
    );
    assert_eq!(sort(1), (whole.into(), "Nora Vale & Tom Reed".into()));
    let single = "|Cave, Nick & the Bad Seeds|";
    assert_eq!(
        sort(2),
        (single.into(), "Nick Cave & the Bad Seeds".into()),
        "the artist is a well-known one"
    );
    assert_eq!(sort(3), (whole.into(), both.into()));
    assert_eq!(sort(4), (whole.into(), String::new()));
    let rules = Rules::default();
    let sorted = sorted_names(&grid, cell(0, Field::Artist), &Splitter::new(&rules));
    assert_eq!(sorted.names, [""; 0]);
}

#[test]
fn many_cells_are_split_at_once() {
    let mut grid = songs([
        &[
            (Field::Title, &["One & Two"]),
            (Field::Artist, &["Nora Vale ft. Tom Reed"]),
            (Field::ArtistSort, &["Vale, Nora ft. Reed, Tom"]),
        ],
        &[(Field::Artist, &["Earth, Wind & Fire"])],
        &[(Field::Artist, &["Nora Vale", "Tom Reed"])],
        &[
            (Field::Artist, &["A & B & C"]),
            (Field::ArtistSplit, &["␟A␟ & ␟B & C␟"]),
        ],
    ]);
    grid.select_all();
    let mut rules = Rules::default();
    let outcome = split_selected(&mut grid, &Splitter::new(&rules));
    let expected = Outcome {
        split: 2,
        several: 1,
    };
    assert_eq!(outcome, expected);
    let artists = |grid: &Grid| {
        let cells = [Field::Artist, Field::ArtistSort].map(|tag| cell(0, tag));
        cells.map(|cell| grid.split(cell).map(Cow::into_owned))
    };
    let expected = ["␟Nora Vale␟ ft. ␟Tom Reed␟", "␟Vale, Nora␟ ft. ␟Reed, Tom␟"];
    assert_eq!(artists(&grid), expected.map(|text| Some(text.to_owned())));
    let kept = grid.split(cell(3, Field::Artist)).unwrap().into_owned();
    assert_eq!(kept, "␟A␟ & ␟B & C␟");
    let names = splitting::between(Split::new(&kept).unwrap());
    assert_eq!(names.collect::<Vec<_>>(), [" & "]);
    assert_eq!(grid.undo(), 2, "in a single step");
    assert_eq!(artists(&grid), [None, None]);

    rules.replace = true;
    split_selected(&mut grid, &Splitter::new(&rules));
    let expected = [
        "␟Nora Vale␟ feat. ␟Tom Reed␟",
        "␟Vale, Nora␟ feat. ␟Reed, Tom␟",
    ];
    assert_eq!(artists(&grid), expected.map(|text| Some(text.to_owned())));
}
