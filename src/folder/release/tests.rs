use super::{Choice::*, *};
use crate::{
    folder::{
        Records,
        tests::{broken, metadata},
    },
    grid::{RecordId, Select},
    tags::Custom,
};

#[test]
fn the_main_type_replaces_only_a_main_type() {
    for (before, word, after) in [
        ("", "album", Some("album")),
        ("best of", "single", Some("single; best of")),
        (
            "live; EP; first; second",
            "album",
            Some("album; live; first; second"),
        ),
        ("Live; Album; best of", "album", None),
        ("Live; Album; best of", "", Some("Live; best of")),
        ("Live; best of", "", None),
        (
            "album; single; soundtrack",
            "album",
            Some("album; soundtrack"),
        ),
    ] {
        assert_eq!(
            Main.change(before, word, true).as_deref(),
            after,
            "{before}"
        );
    }
}

#[test]
fn further_types_keep_other_words_and_order_only_changed_cells() {
    for (before, word, add, after) in [
        ("", "live", true, Some("live")),
        ("Live; EP", "live", true, None),
        ("Live; EP", "remix", false, None),
        ("Live; EP", "live", false, Some("EP")),
        (
            "remix; EP; Private; Live; first",
            "compilation",
            true,
            Some("EP; compilation; Live; remix; Private; first"),
        ),
        ("ep; best of", "Best Of", true, None),
        ("ep; best of", "Best Of", false, Some("ep")),
        ("Live; ÉTÉ", "été", false, Some("Live")),
        ("ep; demo", "best of", true, Some("ep; demo; best of")),
    ] {
        assert_eq!(
            Further.change(before, word, add).as_deref(),
            after,
            "{before}"
        );
    }
}

#[test]
fn a_status_or_medium_is_one_value() {
    for (before, word, after) in [
        ("", "CD", Some("CD")),
        ("", "", None),
        ("Official", "official", None),
        ("CD", "Digital Media", Some("Digital Media")),
        ("my format", "", Some("")),
        ("official", "my status", Some("my status")),
        ("my status", "bootleg", Some("bootleg")),
    ] {
        assert_eq!(Single.change(before, word, true).as_deref(), after);
    }
}

fn grid() -> (Grid, Position) {
    let names = ["one", "two", "three", "four", "five"].map(Into::into);
    let mut records = Records::new("music".into(), names.into(), Custom::default());
    let field = Field::ReleaseType;
    for (record, text) in (0..)
        .map(RecordId)
        .zip(["Live; Album", "ep", "best of", "demo"])
    {
        let values = text.split(SEPARATOR).map(str::to_owned).collect();
        records.set(record, Ok(metadata([(field, values)].into())));
    }
    records.set(RecordId(4), Err(broken()));
    let column = records.columns().field(Column::Tag(field)).unwrap();
    let mut grid = Grid::new(Box::new(records));
    grid.set_column_visible(column, true);
    let at = grid
        .position(CellId {
            record: RecordId(0),
            field: column,
        })
        .unwrap();
    (grid, at)
}

#[test]
fn choices_act_only_on_selected_editable_cells_of_the_column_and_undo_together() {
    let (mut grid, at) = grid();
    let row = |row| Position { row, ..at };
    grid.select(at, Select::Replace);
    grid.select(row(2), Select::Extend);
    grid.select(row(4), Select::Add);
    grid.select(Position { row: 3, column: 0 }, Select::Add);
    assert!(Words::at(&grid, row(4)).is_none());
    assert_eq!(Words::at(&grid, row(3)).unwrap().1, [grid.cell(row(3))]);
    let (_, cells) = Words::at(&grid, row(1)).unwrap();
    assert_eq!(cells.len(), 3);
    assert_eq!(Main.state(&grid, &cells, ""), None);
    assert_eq!(Main.state(&grid, &cells, "album"), None);
    assert_eq!(Further.state(&grid, &cells, "live"), None);
    assert_eq!(Further.apply(&mut grid, &cells, "live", true), 2);
    assert_eq!(Further.state(&grid, &cells, "live"), Some(true));
    assert_eq!(grid.text(at), "Live; Album");
    assert_eq!(grid.text(row(1)), "ep; live");
    assert_eq!(grid.text(row(2)), "live; best of");
    assert_eq!(Main.apply(&mut grid, &cells, "album", true), 2);
    assert_eq!(grid.text(row(3)), "demo");
    assert_eq!(grid.undo(), 2);
    assert_eq!(grid.text(row(2)), "live; best of");
    assert_eq!(grid.undo(), 2);
    assert_eq!(grid.pending_edits(), 0);
}

#[test]
fn other_words_include_edits_and_rank_by_frequency_across_spellings() {
    let (mut grid, at) = grid();
    grid.edit(grid.cell(at), "One off; Album");
    let (mut words, _) = Words::at(&grid, at).unwrap();
    words.count("Best Of; live");
    words.count("ONE OFF");
    words.count("Best of");
    for i in 0..24 {
        words.count(&format!("rare {i:02}"));
    }
    let others = words.others();
    assert_eq!(others.len(), 20);
    assert_eq!(&others[..3], ["best of", "One off", "rare 00"]);
}

#[test]
fn replacing_a_mixed_single_value_preserves_matching_spellings_and_undo_restores_the_rest() {
    let (mut grid, at) = grid();
    let column = grid
        .source::<Records>()
        .unwrap()
        .columns()
        .field(Column::Tag(Field::Medium))
        .unwrap();
    grid.set_column_visible(column, true);
    let at = grid
        .position(CellId {
            field: column,
            ..grid.cell(at)
        })
        .unwrap();
    let next = Position { row: 1, ..at };
    grid.edit(grid.cell(at), "cd");
    grid.edit(grid.cell(next), "My format");
    grid.select(at, Select::Replace);
    grid.select(Position { row: 2, ..at }, Select::Extend);
    let (words, cells) = Words::at(&grid, at).unwrap();
    assert_eq!(words.others(), ["My format"]);
    assert_eq!(Single.state(&grid, &cells, "CD"), None);
    assert_eq!(Single.state(&grid, &cells, ""), None);
    assert_eq!(Single.apply(&mut grid, &cells, "CD", true), 2);
    assert_eq!(grid.text(at), "cd");
    assert_eq!(Single.state(&grid, &cells, "CD"), Some(true));
    assert_eq!(Single.apply(&mut grid, &cells, "CD", true), 0);
    assert_eq!(grid.undo(), 2);
    assert_eq!(grid.text(next), "My format");
}

#[test]
fn conflicting_main_types_can_each_be_chosen_to_resolve_the_conflict() {
    let (mut grid, at) = grid();
    let cell = grid.cell(at);
    grid.edit(cell, "Live; Album; EP");
    assert_eq!(Main.state(&grid, &[cell], "album"), None);
    assert_eq!(Main.state(&grid, &[cell], "ep"), None);
    assert_eq!(Main.state(&grid, &[cell], "single"), Some(false));
    assert_eq!(Main.apply(&mut grid, &[cell], "ep", true), 1);
    assert_eq!(grid.value(cell), "EP; Live");
}
