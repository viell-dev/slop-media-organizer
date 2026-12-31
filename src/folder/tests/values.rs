//! Lists of tag values in the editor.

use std::borrow::Cow;

use super::{
    splits::{edits, songs, songs_with},
    *,
};
use crate::folder::{
    splitting::{self, Draft, Guess, Origin, Outcome, Rules, Splitter},
    values::{apply, available, has, is_list, same, share},
};

fn genre() -> CellId {
    first(Column::Tag(Field::Genre))
}

#[test]
fn copying_native_values_replaces_even_the_same_text_and_survives_a_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.flac");
    let custom = Custom::default();
    let one = &["Nora; Tom"][..];
    let two = &["Nora", "Tom"][..];
    for tag in [
        Field::Artist,
        Field::AlbumArtist,
        Field::Album,
        Field::Title,
    ] {
        let cell = first(Column::Tag(tag));
        for (from, to) in [(one, two), (two, one)] {
            let mut grid = songs([&[(tag, from)], &[(tag, to)]]);
            grid.set_column_visible(cell.field, true);
            let mut at = grid.position(cell).unwrap();
            grid.select(at, Select::Replace);
            let copied = grid.copy_splits().unwrap();
            assert_eq!(grid.fill_down(), 1, "{tag:?} from {from:?}");
            let changes = |grid: &Grid| {
                let mut edits = grid.source::<Records>().unwrap().edits(grid.changes());
                edits.remove(&RecordId(1)).unwrap()
            };
            assert_eq!(changes(&grid)[&tag], from);
            assert_eq!(grid.undo(), 1);
            at.row += 1;
            grid.select(at, Select::Replace);
            assert_eq!(grid.paste_cells(&copied.unwrap()).unwrap(), 1);
            let fields = changes(&grid);
            assert_eq!(fields[&tag], from);
            let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
            fs::copy(fixture, &path).unwrap();
            let original = to.iter().map(|value| (*value).to_owned()).collect();
            tags::write(&path, &Fields::from([(tag, original)]), &custom).unwrap();
            tags::write(&path, &fields, &custom).unwrap();
            assert_eq!(tags::read(&path, &custom).unwrap().fields[&tag], from);
            assert_eq!(grid.undo(), 1);
            assert!(grid.changes().next().is_none());
        }
    }
}

#[test]
fn copying_native_artists_respects_an_artist_split_with_its_joiner() {
    let split = "␟Ada␟; ␟Milo␟";
    let mut grid = songs([
        &[(Field::Artist, &["Nora", "Tom"])],
        &[
            (Field::Artist, &["Ada; Milo"]),
            (Field::ArtistSplit, &[split]),
        ],
        &[],
    ]);
    let artist = first(Column::Tag(Field::Artist));
    grid.set_column_visible(artist.field, true);
    let mut at = grid.position(artist).unwrap();
    grid.select(at, Select::Replace);
    assert_eq!(grid.fill_down(), 1);
    let edits = grid.source::<Records>().unwrap().edits(grid.changes());
    assert_eq!(edits[&RecordId(2)][&Field::Artist], ["Nora", "Tom"]);
    at.row += 1;
    grid.select(at, Select::Replace);
    assert_eq!(grid.fill_down(), 1);
    let edits = grid.source::<Records>().unwrap().edits(grid.changes());
    assert_eq!(edits[&RecordId(2)][&Field::Artist], ["Ada; Milo"]);
    assert_eq!(edits[&RecordId(2)][&Field::ArtistSplit], [split]);
}

#[test]
fn native_artists_stay_separate_when_their_text_changes() {
    let mut grid = songs([&[(Field::Artist, &["Nora; Ann", "Tom"])]]);
    let artist = first(Column::Tag(Field::Artist));
    grid.set_column_visible(artist.field, true);
    grid.select(grid.position(artist).unwrap(), Select::Replace);
    assert_eq!(grid.convert_case(crate::grid::LetterCase::Upper), 1);
    assert_eq!(edits(&grid)[&Field::Artist], ["NORA; ANN", "TOM"]);
    assert_eq!(grid.replace("^", "A ", true, true, false).unwrap(), 1);
    assert_eq!(edits(&grid)[&Field::Artist], ["A NORA; ANN", "A TOM"]);
}

#[test]
fn a_single_composer_in_id3v23_stays_one_when_copied_to_flac() {
    let column = first(Column::Tag(Field::Composer));
    let mut source = songs_with(TagKind::Id3v23, [&[(Field::Composer, &["Nora; Tom"])]]);
    source.set_column_visible(column.field, true);
    source.select(source.position(column).unwrap(), Select::Replace);
    let copied = source
        .copy_splits()
        .unwrap()
        .unwrap_or_else(|| source.copy().unwrap());
    let mut target = songs([&[]]);
    target.set_column_visible(column.field, true);
    target.select(target.position(column).unwrap(), Select::Replace);
    assert_eq!(target.paste_cells(&copied).unwrap(), 1);
    assert_eq!(edits(&target)[&Field::Composer], ["Nora; Tom"]);
}

fn select_genre(grid: &mut Grid, row: u32) {
    let cell = CellId {
        record: RecordId(row),
        ..genre()
    };
    grid.set_column_visible(cell.field, true);
    grid.select(grid.position(cell).unwrap(), Select::Replace);
}

#[test]
fn copying_a_genre_carries_its_values_even_when_the_text_is_the_same() {
    let one = &["Rock; Pop"][..];
    let two = &["Rock", "Pop"][..];
    for (from, to) in [(one, two), (two, one)] {
        let mut grid = songs([&[(Field::Genre, from)], &[(Field::Genre, to)], &[]]);
        select_genre(&mut grid, 0);
        assert_eq!(grid.fill_down(), 2);
        let check = |grid: &Grid, row| {
            let changes = grid.source::<Records>().unwrap().edits(grid.changes());
            assert_eq!(changes[&RecordId(row)][&Field::Genre], from);
        };
        check(&grid, 1);
        check(&grid, 2);
        assert_eq!(grid.fill_down(), 0);
        assert_eq!(grid.undo(), 2);
        for cut in [false, true] {
            select_genre(&mut grid, 0);
            assert_eq!(grid.copy().unwrap(), "Rock; Pop\n");
            let cells = grid.copy_splits().unwrap().unwrap();
            if cut {
                assert_eq!(grid.clear_active_range(), 1);
            }
            select_genre(&mut grid, 1);
            assert_eq!(grid.paste_cells(&cells).unwrap(), 1);
            check(&grid, 1);
            assert_eq!(grid.undo(), 1);
            if cut {
                assert_eq!(grid.undo(), 1);
            }
        }
    }
}

#[test]
fn copying_two_genres_to_other_tags_and_pasting_plain_text() {
    let mut grid = songs([&[(Field::Genre, &["Rock; Pop"])], &[]]);
    select_genre(&mut grid, 0);
    let text = grid.copy().unwrap();
    let copied = grid.copy_splits().unwrap().unwrap();
    assert_eq!(
        apply(&mut grid, &[genre()], &["Rock".into(), "Pop".into()]),
        1
    );
    let split = grid.copy_splits().unwrap().unwrap();
    assert_ne!(split, copied);
    assert_eq!(grid.copy().unwrap(), text);
    assert_eq!(grid.paste_cells(&copied).unwrap(), 1);
    assert!(edits(&grid).is_empty(), "the original one is back");
    select_genre(&mut grid, 1);
    assert_eq!(grid.paste(&copied).unwrap(), 0, "plain text takes no NULs");
    assert_eq!(grid.paste_cells("New\n\0n5").unwrap(), 0);
    assert_eq!(grid.paste_cells("New\n\0\0Rock\0").unwrap(), 0);
    assert_eq!(grid.paste(&text).unwrap(), 1);
    assert_eq!(grid.paste_cells(&copied).unwrap(), 1);
    let changes = grid.source::<Records>().unwrap().edits(grid.changes());
    assert_eq!(changes[&RecordId(1)][&Field::Genre], ["Rock; Pop"]);
    grid.undo();
    let changes = grid.source::<Records>().unwrap().edits(grid.changes());
    assert_eq!(changes[&RecordId(1)][&Field::Genre], ["Rock", "Pop"]);
    let title = first(Column::Tag(Field::Title));
    grid.set_column_visible(title.field, true);
    grid.select(grid.position(title).unwrap(), Select::Replace);
    assert_eq!(grid.paste_cells(&split).unwrap(), 1);
    assert_eq!(edits(&grid)[&Field::Title], ["Rock; Pop"]);
}

#[test]
fn copying_a_range_keeps_both_the_rows_and_the_values_in_them() {
    let mut grid = songs([
        &[(Field::Genre, &["Rock; Pop\tLive", "Jazz"])],
        &[(Field::Genre, &["Folk\nSoul; Blues"])],
        &[],
        &[],
    ]);
    select_genre(&mut grid, 0);
    let mut next = grid.cursor().unwrap();
    next.row += 1;
    grid.select(next, Select::Extend);
    let cells = grid.copy_splits().unwrap().unwrap();
    select_genre(&mut grid, 2);
    assert_eq!(grid.paste_cells(&cells).unwrap(), 2);
    let changes = grid.source::<Records>().unwrap().edits(grid.changes());
    assert_eq!(
        changes[&RecordId(2)][&Field::Genre],
        ["Rock; Pop\tLive", "Jazz"]
    );
    assert_eq!(changes[&RecordId(3)][&Field::Genre], ["Folk\nSoul; Blues"]);
    assert_eq!(grid.undo(), 2);
}

#[test]
fn case_and_replacement_work_within_each_genre() {
    use crate::grid::LetterCase;
    for original in [&["Rock; Pop"][..], &["Rock", "Pop"][..]] {
        let mut grid = songs([&[(Field::Genre, original)]]);
        select_genre(&mut grid, 0);
        for case in [LetterCase::Upper, LetterCase::Lower] {
            assert_eq!(grid.convert_case(case), 1);
            let expected: Vec<_> = original
                .iter()
                .map(|text| match case {
                    LetterCase::Upper => text.to_uppercase(),
                    _ => text.to_lowercase(),
                })
                .collect();
            assert_eq!(edits(&grid)[&Field::Genre], expected);
            assert_eq!(grid.undo(), 1);
        }
        assert_eq!(
            grid.replace("Rock", "Folk; Soul", false, true, false)
                .unwrap(),
            1
        );
        let expected: Vec<_> = original
            .iter()
            .map(|t| t.replace("Rock", "Folk; Soul"))
            .collect();
        assert_eq!(edits(&grid)[&Field::Genre], expected);
        grid.undo();
        assert_eq!(grid.replace("^", "New ", true, true, false).unwrap(), 1);
        let expected: Vec<_> = original.iter().map(|t| format!("New {t}")).collect();
        assert_eq!(edits(&grid)[&Field::Genre], expected);
        grid.undo();
        let changed = grid.replace("^Rock$", "", true, true, false).unwrap();
        assert_eq!(changed, usize::from(original.len() == 2));
        if changed != 0 {
            assert_eq!(edits(&grid)[&Field::Genre], ["Pop"]);
            grid.undo();
        }
        let changed = grid.replace("k; P", "K; P", false, true, false).unwrap();
        assert_eq!(changed, usize::from(original.len() == 1));
    }
}

/// The values that a guess has.
fn values_of(guess: &Guess) -> Vec<String> {
    Draft::of_values(&guess.parts).names()
}

/// The values of the first guess.
fn proposed(grid: &Grid, cell: CellId, rules: &Rules) -> Vec<String> {
    values_of(&splitting::guesses(grid, cell, &Splitter::new(rules))[0])
}

/// Split the selected cells, of which none have artists, and return how many have changed.
fn split_selected(grid: &mut Grid, rules: &Rules) -> usize {
    let Outcome {
        artists, others, ..
    } = splitting::split_selected(grid, &Splitter::new(rules));
    assert_eq!(artists, 0);
    others
}

#[test]
fn the_rules_apply_inside_each_value_and_keep_whole_names() {
    let grid = songs([&[(
        Field::Genre,
        &[
            "Jazz, blues;Rock / Pop|  R&B/Hip-Hop  ; Rap",
            "AC/dc; M/A/R/R/S",
            "Folk\r\nSoul\nDance",
        ],
    )]]);
    let mut rules = Rules::default();
    let guess = |rules: &Rules| proposed(&grid, genre(), rules);
    assert_eq!(
        guess(&rules),
        [
            "Jazz, blues",
            "Rock",
            "Pop",
            "R&B/Hip-Hop",
            "Rap",
            "AC/dc",
            "M/A/R/R/S",
            "Folk",
            "Soul",
            "Dance"
        ]
    );
    rules.separators.characters = ",/".into();
    rules.separators.lines = false;
    rules.whole.remove("ac/dc");
    assert_eq!(
        guess(&rules),
        [
            "Jazz",
            "blues;Rock",
            "Pop|  R&B/Hip-Hop  ; Rap",
            "AC",
            "dc; M/A/R/R/S",
            "Folk\r\nSoul\nDance"
        ]
    );
}

#[test]
fn what_is_in_parentheses_belongs_to_the_name_before_it() {
    let texts = [
        "Nora Vale (guitar/bass)/Tom Reed (drums (live; loud))",
        "Ann (organ/One",
    ];
    let grid = songs([&[(Field::Genre, &texts)]]);
    assert_eq!(
        proposed(&grid, genre(), &Rules::default()),
        [
            "Nora Vale (guitar/bass)",
            "Tom Reed (drums (live; loud))",
            "Ann (organ",
            "One"
        ]
    );
}

#[test]
fn the_same_text_can_change_from_one_value_to_two_and_back() {
    let mut grid = songs([&[(Field::Genre, &["Rock; Pop"])]]);
    let rules = Rules::default();
    grid.set_column_visible(genre().field, true);
    grid.select(grid.position(genre()).unwrap(), Select::Replace);
    assert_eq!(split_selected(&mut grid, &rules), 1);
    assert_eq!(grid.value(genre()), "Rock; Pop");
    assert_eq!(grid.copy().unwrap().trim(), "Rock; Pop");
    assert_eq!(edits(&grid)[&Field::Genre], ["Rock", "Pop"]);
    assert_eq!(split_selected(&mut grid, &rules), 0);
    assert_eq!(grid.undo(), 1);
    assert!(edits(&grid).is_empty());
    assert_eq!(grid.redo(), 1);
    assert_eq!(apply(&mut grid, &[genre()], &["Rock; Pop".into()]), 1);
    assert!(edits(&grid).is_empty());
}

#[test]
fn a_list_can_have_a_literal_separator_and_go_to_several_targets() {
    let mut grid = songs([&[(Field::Genre, &["First", "Second"])], &[]]);
    let cells = [
        genre(),
        CellId {
            record: RecordId(1),
            ..genre()
        },
    ];
    let values = ["Summer; Autumn".into(), "Hall/Room".into()];
    assert_eq!(apply(&mut grid, &cells, &values), 2);
    for cell in cells {
        assert_eq!(proposed(&grid, cell, &Rules::default()), values);
    }
    assert_eq!(edits(&grid)[&Field::Genre], values);
    assert_eq!(grid.undo(), 2);
    assert!(edits(&grid).is_empty());
    assert_eq!(grid.redo(), 2);
    assert_eq!(apply(&mut grid, &cells, &[]), 2);
    assert_eq!(grid.value(genre()), "");
    assert_eq!(edits(&grid)[&Field::Genre], [""; 0]);
}

/// A value of one song goes to the others as what it is, and not as what its text looks like.
#[test]
fn one_song_shares_its_separate_values_with_others() {
    let genre_of = |song| CellId {
        record: RecordId(song),
        ..genre()
    };
    let others = [1, 2, 3].map(genre_of);
    let mut grid = songs([
        &[(Field::Genre, &["Rock; Pop"])],
        &[(Field::Genre, &["Rock", "Pop"])],
        &[(Field::Genre, &["Jazz"])],
        &[],
    ]);
    let alike = |grid: &Grid| others.map(|other| same(grid, genre(), other));
    let values = |grid: &Grid, cell: CellId| {
        let changes = grid.source::<Records>().unwrap().edits(grid.changes());
        changes[&cell.record][&Field::Genre].clone()
    };
    assert_eq!(
        alike(&grid),
        [false; 3],
        "the text of the second is the same"
    );
    assert_eq!(share(&mut grid, genre(), &others), 3);
    assert_eq!(alike(&grid), [true; 3]);
    assert!(edits(&grid).is_empty(), "the first one has it already");
    for other in others {
        assert_eq!(values(&grid, other), ["Rock; Pop"]);
    }
    assert_eq!(grid.undo(), 3, "it is one step");
    assert_eq!(alike(&grid), [false; 3]);

    // A text becomes two values where it is typed, unless it is there already.
    let get = |grid: &Grid, at, text| {
        [genre(), others[0], others[1]].map(|other| has(grid, other, at, text))
    };
    assert_eq!(get(&grid, others[2], "Rock; Pop"), [false, true, false]);
    assert_eq!(get(&grid, genre(), "Rock; Pop"), [true, false, false]);
    assert_eq!(get(&grid, others[2], "Jazz"), [false, false, true]);

    // What the user has said about the values counts as well, and a text is enough where it says
    // the same.
    assert!(grid.edit(genre(), "Folk; Soul"));
    assert_eq!(share(&mut grid, genre(), &others), 3);
    assert!(others.iter().all(|cell| grid.values_edit(*cell).is_none()));
    assert_eq!(apply(&mut grid, &[genre()], &["Folk; Soul".into()]), 1);
    assert_eq!(alike(&grid), [false; 3]);
    assert_eq!(share(&mut grid, genre(), &others), 3);
    assert_eq!(alike(&grid), [true; 3]);
    assert_eq!(values(&grid, others[2]), ["Folk; Soul"]);
    grid.undo();
    assert_eq!(values(&grid, others[2]), ["Folk", "Soul"]);
}

/// With ID3v2.3, there is only one value, so that the text is all that can be the same.
#[test]
fn songs_with_one_value_share_the_text() {
    let mut grid = songs_with(
        TagKind::Id3v23,
        [&[(Field::Genre, &["Rock; Pop"])], &[], &[]],
    );
    let [second, third] = [1, 2].map(|song| CellId {
        record: RecordId(song),
        ..genre()
    });
    let list = ["Rock".into(), "Pop".into()];
    assert_eq!(apply(&mut grid, &[second], &list), 1);
    assert!(same(&grid, genre(), second));
    assert_eq!(share(&mut grid, second, &[genre(), third]), 1);
    assert_eq!(grid.value(third), "Rock; Pop");
    assert!(same(&grid, second, third));
}

#[test]
fn only_the_guess_that_divides_actual_nuls_can_go_in_the_window() {
    let grid = songs([&[(Field::Genre, &["Folk\0Rock", "Pop"])]]);
    let rules = Rules::default();
    let guesses = splitting::guesses(&grid, genre(), &Splitter::new(&rules));
    assert_eq!(
        guesses[0].parts,
        ["", "Folk", "; ", "Rock", "; ", "Pop", ""]
    );
    assert_eq!(guesses.len(), 1, "{guesses:?}");
    assert!(splitting::split(&grid, genre()).is_none());
}

#[test]
fn bulk_splits_real_nuls_but_never_their_visible_symbol_or_artists_or_lyrics() {
    let mut grid = songs([&[
        (Field::Genre, &["Folk\0Rock␀Pop"]),
        (Field::Label, &["One;Two"]),
        (Field::Artist, &["First/Last"]),
        (Field::Lyrics, &["a\nb"]),
    ]]);
    for field in [Field::Genre, Field::Label, Field::Artist, Field::Lyrics] {
        grid.set_column_visible(first(Column::Tag(field)).field, true);
    }
    let mut rules = Rules::default();
    rules.separators.nul = false;
    grid.select_all();
    assert!(!grid.editable(genre()));
    assert_eq!(split_selected(&mut grid, &rules), 1);
    assert_eq!(edits(&grid)[&Field::Label], ["One", "Two"]);
    assert_eq!(grid.undo(), 1);
    let guesses =
        |grid: &Grid, rules: &Rules| splitting::guesses(grid, genre(), &Splitter::new(rules));
    assert_eq!(guesses(&grid, &rules), []);
    rules.separators.nul = true;
    assert_eq!(
        guesses(&grid, &rules)[0].parts,
        ["", "Folk", "; ", "Rock␀Pop", ""]
    );
    assert_eq!(split_selected(&mut grid, &rules), 2);
    assert_eq!(edits(&grid)[&Field::Genre], ["Folk", "Rock␀Pop"]);
    assert_eq!(grid.undo(), 2);
    assert!(edits(&grid).is_empty());
}

#[test]
fn only_tags_that_often_have_several_values_take_lists() {
    let grid = songs([&[]]);
    for field in [
        Field::Genre,
        Field::Label,
        Field::Composer,
        Field::Lyricist,
        Field::Producer,
        Field::Language,
        Field::Keywords,
        Field::Mood,
        Field::ReleaseType,
    ] {
        assert!(available(&grid, first(Column::Tag(field))), "{field:?}");
    }
    for field in [
        Field::Artist,
        Field::AlbumArtist,
        Field::ArtistSort,
        Field::AlbumArtistSort,
        Field::Title,
        Field::Album,
        Field::Comment,
        Field::Lyrics,
        Field::Rating,
        Field::ReleaseDate,
    ] {
        assert!(!available(&grid, first(Column::Tag(field))), "{field:?}");
    }
    // Their columns are hidden at first.
    assert!(is_list(Field::MbArtistId));
    assert!(!is_list(Field::AcoustFingerprint));
}

#[test]
fn one_value_in_id3v23_and_info_even_if_the_text_looks_the_same() {
    let mut grid = songs_with(TagKind::Id3v23, [&[(Field::Genre, &["Rock; Pop"])]]);
    assert_eq!(
        apply(&mut grid, &[genre()], &["Rock".into(), "Pop".into()]),
        1
    );
    assert_eq!(edits(&grid)[&Field::Genre], ["Rock; Pop"]);
    assert_eq!(grid.invalid_reason(genre()), None);
    let records = grid.source::<Records>().unwrap();
    records.review(grid.changes());
    let previews = records.previews(iter::empty());
    let list = &previews[0].preview.joined[0];
    assert_eq!(list.before, ["Rock", "Pop"]);
    assert_eq!(list.after, ["Rock; Pop"]);
    // Until the save, changing case must leave the list and the notice in Info intact.
    select_genre(&mut grid, 0);
    assert_eq!(grid.convert_case(crate::grid::LetterCase::Upper), 1);
    let records = grid.source::<Records>().unwrap();
    records.review(grid.changes());
    let previews = records.previews(iter::empty());
    let list = &previews[0].preview.joined[0];
    assert_eq!(list.before, ["ROCK", "POP"]);
    assert_eq!(list.after, ["ROCK; POP"]);
    grid.undo();
    grid.undo();
    let records = grid.source::<Records>().unwrap();
    records.review(grid.changes());
    assert_eq!(records.preview_count(iter::empty()), 0);
}

#[test]
fn the_boundaries_survive_a_save_and_read_of_a_flac_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.flac");
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac"),
        &path,
    )
    .unwrap();
    let custom = Custom::default();
    let mut records = Records::new(PathBuf::new(), vec![path.clone()], custom.clone());
    tags::write(
        &path,
        &Fields::from([(Field::Genre, vec!["Rock; Pop".into()])]),
        &custom,
    )
    .unwrap();
    records.set(RecordId(0), tags::read(&path, &custom));
    let mut grid = Grid::new(Box::new(records));
    grid.set_column_visible(genre().field, true);
    grid.select(grid.position(genre()).unwrap(), Select::Replace);
    assert_eq!(split_selected(&mut grid, &Rules::default()), 1);
    tags::write(&path, &edits(&grid), &custom).unwrap();
    assert_eq!(
        tags::read(&path, &custom).unwrap().fields[&Field::Genre],
        ["Rock", "Pop"]
    );
}

#[test]
fn label_follows_the_id3_version_chosen_for_writing() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.mp3");
    let path = dir.path().join("song.mp3");
    let label = first(Column::Tag(Field::Label));
    for (version, several) in [(tags::Id3Version::V3, false), (tags::Id3Version::V4, true)] {
        fs::copy(&fixture, &path).unwrap();
        let mut custom = Custom::default();
        let mut rules = custom.rules().clone();
        rules.id3 = version;
        custom.set_rules(rules);
        let mut records = Records::new(PathBuf::new(), vec![path.clone()], custom.clone());
        records.set(RecordId(0), tags::read(&path, &custom));
        let mut grid = Grid::new(Box::new(records));
        let values = ["Pine Records".to_owned(), "Birch Music".to_owned()];
        assert_eq!(apply(&mut grid, &[label], &values), 1);
        tags::write(&path, &edits(&grid), &custom).unwrap();
        let after = tags::read(&path, &custom).unwrap();
        if several {
            assert_eq!(after.fields[&Field::Label], values);
        } else {
            assert_eq!(after.fields[&Field::Label], ["Pine Records; Birch Music"]);
        }
    }
}

#[test]
fn custom_text_tags_can_split_but_a_lyrics_mapping_cannot() {
    let mut custom = Custom::default();
    let mut tag = tags::CustomTag::named(tags::CustomId(3), "Instruments");
    let name = Field::Custom(tag.id);
    tag.keys = vec![tags::NativeKey::new(Location::Vorbis, "INSTRUMENTS")];
    custom.insert(tag);
    let mut lyrics = tags::CustomTag::named(tags::CustomId(4), "Words");
    let words = Field::Custom(lyrics.id);
    lyrics.keys = vec![tags::NativeKey::new(Location::Vorbis, "UNSYNCEDLYRICS")];
    custom.insert(lyrics);
    let mut records = Records::new(PathBuf::new(), paths(&["song.flac"]), custom);
    let record = RecordId(0);
    records.set(record, Ok(metadata(Fields::new())));
    let cell = |field| CellId {
        record,
        field: records.columns().field(Column::Tag(field)).unwrap(),
    };
    let (text, lines) = (cell(name), cell(words));
    let mut grid = Grid::new(Box::new(records));
    assert!(grid.edit(text, "Piano|Violin"));
    assert!(!available(&grid, lines));
    let values = proposed(&grid, text, &Rules::default());
    assert_eq!(apply(&mut grid, &[text], &values), 1);
    assert_eq!(edits(&grid)[&name], ["Piano", "Violin"]);
}

#[test]
fn the_library_keeps_separate_values_when_the_file_holds_one() {
    let mut records = Records::new(PathBuf::new(), paths(&["song.mp3"]), as_they_are())
        .with_library(vec![Some(Kept::default())]);
    records.set(RecordId(0), Ok(tagged(TagKind::Id3v23, Fields::new())));
    let mut grid = Grid::new(Box::new(records));
    let names = ["Pine Records".to_owned(), "Birch Music".to_owned()];
    let label = first(Column::Tag(Field::Label));
    assert_eq!(apply(&mut grid, &[label], &names), 1);
    let records = grid.source::<Records>().unwrap();
    let data = records.metadata(label.record).unwrap();
    let plan = tags::plan(data, &edits(&grid), records.kept(label.record)).unwrap();
    let kept = plan.library[&Field::Label].as_ref().unwrap();
    assert_eq!(kept.values, names);
    assert_eq!(kept.in_file, ["Pine Records; Birch Music"]);
    records.review(grid.changes());
    let previews = records.previews(iter::empty());
    assert_eq!(previews[0].preview.joined[0].after, kept.in_file);
}

/// The joiner between two values is told from the same text in one value, in the cell and in the
/// dialog.
#[test]
fn a_joiner_shows_where_the_values_of_a_cell_end() {
    let mut grid = songs([&[(Field::Genre, &["Rock; Pop"])]]);
    let split = |grid: &Grid| splitting::split(grid, genre()).map(Cow::into_owned);
    assert_eq!(split(&grid), None);
    assert!(grid.edit(genre(), "Rock; Pop; Folk"));
    assert_eq!(split(&grid).unwrap(), "␟Rock␟; ␟Pop␟; ␟Folk␟");
    let list = ["Rock; Pop".to_owned(), "Folk".to_owned()];
    assert_eq!(apply(&mut grid, &[genre()], &list), 1);
    assert_eq!(split(&grid).unwrap(), "␟Rock; Pop␟; ␟Folk␟");
    let marked = ["Rock␟Pop".to_owned(), "Folk".to_owned()];
    assert_eq!(apply(&mut grid, &[genre()], &marked), 1);
    assert_eq!(split(&grid), None);
}

#[test]
fn the_guesses_are_the_separators_and_the_values_that_there_are() {
    let mut grid = songs([&[(Field::Genre, &["Rock / Pop", "Folk"])]]);
    let guesses = |grid: &Grid| {
        let rules = Rules::default();
        let guesses = splitting::guesses(grid, genre(), &Splitter::new(&rules));
        let guesses = guesses.iter();
        guesses
            .map(|guess| (guess.origin, values_of(guess).join("|")))
            .collect::<Vec<_>>()
    };
    let (divided, own) = ("Rock|Pop|Folk", "Rock / Pop|Folk");
    let expected = [
        (Origin::Separators, divided.into()),
        (Origin::Values, own.into()),
    ];
    assert_eq!(guesses(&grid), expected);
    let list = ["Rock; Pop".to_owned()];
    assert_eq!(apply(&mut grid, &[genre()], &list), 1);
    let expected = [
        (Origin::Values, "Rock; Pop".into()),
        (Origin::Separators, "Rock|Pop".into()),
    ];
    assert_eq!(guesses(&grid), expected, "the last edit counts first");
    assert!(grid.edit(genre(), "Rock; Pop; Folk"));
    assert_eq!(guesses(&grid), [(Origin::Values, "Rock|Pop|Folk".into())]);
    assert!(grid.edit(genre(), ""));
    assert_eq!(guesses(&grid), [(Origin::Separators, String::new())]);
}

/// Two values that are joined again have the text that was between them, while each split has the
/// same joiner.
#[test]
fn a_draft_of_values_has_one_joiner_and_remembers_the_text() {
    let grid = songs([&[(Field::Genre, &["R&B / Soul|Pop"])]]);
    let rules = Rules::default();
    let guess = splitting::guesses(&grid, genre(), &Splitter::new(&rules)).remove(0);
    assert_eq!(guess.parts, ["", "R&B", " / ", "Soul", "|", "Pop", ""]);
    let mut draft = Draft::of_values(&guess.parts);
    assert_eq!(draft.finished().unwrap(), "␟R&B␟; ␟Soul␟; ␟Pop␟");
    assert!((0..3).all(|row| !draft.has_joiner(row)));
    draft.join(1);
    assert_eq!(draft.names(), ["R&B / Soul", "Pop"]);
    assert_eq!(draft.add(1), 2);
    assert_eq!(draft.missing(), Some(splitting::Missing::Name(2)));
    draft.set_name(2, "Folk");
    draft.swap(1, 2);
    draft.remove(0);
    assert_eq!(draft.finished().unwrap(), "␟Folk␟; ␟Pop␟");
    draft.remove(0);
    assert_eq!(draft.finished().unwrap(), "Pop");
}

/// The joiner that is typed separates two values in every file whose values the library or the file
/// itself can remember, and only in tags that have it as their joiner.
#[test]
fn a_typed_separator_divides_lists_alone() {
    let titles = ["Adagio; Allegro", "Allegro; Presto"];
    for (kind, in_library, several) in [
        (TagKind::Vorbis, false, true),
        (TagKind::Id3v23, true, true),
        (TagKind::Id3v23, false, false),
    ] {
        let library = in_library.then(|| vec![Some(Kept::default())]);
        let mut records = Records::new(PathBuf::new(), paths(&["song.mp3"]), as_they_are());
        if let Some(library) = library {
            records = records.with_library(library);
        }
        records.set(RecordId(0), Ok(tagged(kind, Fields::new())));
        let mut grid = Grid::new(Box::new(records));
        let title = first(Column::Tag(Field::Title));
        let artist = first(Column::Tag(Field::Artist));
        assert!(grid.edit(genre(), "Rock; Pop"));
        assert!(grid.edit(title, titles[0]));
        assert!(grid.edit(artist, "Nora; Tom"));
        let edits = edits(&grid);
        let genres: &[&str] = if several {
            &["Rock", "Pop"]
        } else {
            &["Rock; Pop"]
        };
        assert_eq!(edits[&Field::Genre], genres, "{kind:?} {in_library}");
        assert_eq!(edits[&Field::Title], [titles[0]]);
        assert_eq!(edits[&Field::Artist], ["Nora; Tom"]);
        assert_eq!(splitting::split(&grid, genre()).is_some(), several);
        // Info says so if the file only has room for the text.
        let records = grid.source::<Records>().unwrap();
        records.review(grid.changes());
        let previews = records.previews(iter::empty());
        let joined = previews.iter().map(|shown| shown.preview.joined.len());
        assert_eq!(joined.sum::<usize>(), usize::from(in_library));
    }
    // What is in parentheses belongs to the name before them.
    let performer = first(Column::Tag(Field::Performer));
    let mut grid = songs([&[]]);
    assert!(grid.edit(performer, "Tess (piano; organ); Nia"));
    assert_eq!(
        edits(&grid)[&Field::Performer],
        ["Tess (piano; organ)", "Nia"]
    );
    // A title that has two values already keeps them apart.
    let mut grid = songs([&[(Field::Title, &["Adagio", "Allegro"])]]);
    assert!(grid.edit(first(Column::Tag(Field::Title)), titles[1]));
    assert_eq!(edits(&grid)[&Field::Title], ["Allegro", "Presto"]);
}

/// An MP3 file can have the performers in a text field and in a list of musicians.
#[test]
fn a_list_of_performers_keeps_its_boundaries_in_both_places() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.mp3");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.mp3");
    let with = |version, usage| {
        let mut custom = Custom::default();
        let mut rules = custom.rules().clone();
        rules.id3 = version;
        custom.set_rules(rules);
        let (text, musicians) = usage;
        let key = |name, usage| tags::NativeKey::new(Location::Id3, name).with(usage);
        let keys = vec![key("TXXX:PERFORMER", text), key("TMCL", musicians)];
        custom.choose(Field::Performer, Some(keys));
        custom.checked(&Custom::default()).unwrap()
    };
    let list_alone = with(tags::Id3Version::V4, (tags::Use::Ignore, tags::Use::Write));
    let performer = first(Column::Tag(Field::Performer));
    let band = "Salt; Pepper (choir)";
    for (version, lists) in [
        (
            tags::Id3Version::V4,
            &[&["Nia (bass)", band, "Ann"][..], &[band]][..],
        ),
        (tags::Id3Version::V3, &[&["Nia (bass)", "Ann (organ)"]]),
    ] {
        let custom = with(version, (tags::Use::Write, tags::Use::Update));
        for names in lists {
            fs::copy(&fixture, &path).unwrap();
            let before = vec!["Tess (piano)".into(), "Nia (bass)".into()];
            let before = Fields::from([(Field::Performer, before)]);
            tags::write(&path, &before, &list_alone).unwrap();
            let mut records = Records::new(PathBuf::new(), vec![path.clone()], custom.clone());
            records.set(RecordId(0), tags::read(&path, &custom));
            let mut grid = Grid::new(Box::new(records));
            let values: Vec<_> = names.iter().map(|&name| name.to_owned()).collect();
            assert_eq!(apply(&mut grid, &[performer], &values), 1);
            tags::write(&path, &edits(&grid), &custom).unwrap();
            // The next save has no edit that tells them apart.
            for title in ["First", "Second"] {
                let performers = &tags::read(&path, &custom).unwrap().fields[&Field::Performer];
                let listed = tags::read(&path, &list_alone).unwrap();
                let listed = listed.fields.get(&Field::Performer);
                if version == tags::Id3Version::V4 {
                    assert_eq!(*performers, values, "{title}");
                    assert_eq!(listed, Some(&values), "{title}");
                } else {
                    assert_eq!(*performers, [values.join("; ")], "{title}");
                    assert_eq!(listed, None, "{title}");
                }
                let title = Fields::from([(Field::Title, vec![title.to_owned()])]);
                tags::write(&path, &title, &custom).unwrap();
            }
        }
    }
}
