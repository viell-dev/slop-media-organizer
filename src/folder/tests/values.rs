//! Lists of tag values in the editor.

use super::{
    splits::{edits, songs, songs_with},
    *,
};
use crate::folder::values::{
    Rules, apply, available, has, is_list, multiple, proposed, same, share, split_selected,
};

fn genre() -> CellId {
    first(Column::Tag(Field::Genre))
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
    let guess = |rules: &Rules| proposed(&grid, genre(), rules).unwrap();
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
    rules.separators = ",/".into();
    rules.lines = false;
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
        proposed(&grid, genre(), &Rules::default()).unwrap(),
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
        assert_eq!(proposed(&grid, cell, &Rules::default()).unwrap(), values);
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
    let mut rules = Rules {
        nul: false,
        ..Rules::default()
    };
    grid.select_all();
    assert!(!grid.editable(genre()));
    assert_eq!(split_selected(&mut grid, &rules), 1);
    assert_eq!(edits(&grid)[&Field::Label], ["One", "Two"]);
    assert_eq!(grid.undo(), 1);
    rules.nul = true;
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
    assert!(!multiple(&grid, genre()));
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
        assert_eq!(multiple(&grid, label), several);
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
    let values = proposed(&grid, text, &Rules::default()).unwrap();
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
