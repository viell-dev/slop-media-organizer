mod parts;
mod splits;
mod tree;

use super::*;
use crate::synthetic::Synthetic;

const fn at(row: u32, column: usize) -> Position {
    Position { row, column }
}

fn synthetic(records: u32) -> Grid {
    Grid::new(Box::new(Synthetic::new(records)))
}

/// A small source with one field per column of literal text.
struct Table {
    rows: Vec<Vec<&'static str>>,
    editable: fn(CellId) -> bool,
}

impl Table {
    fn new(rows: &[&[&'static str]]) -> Self {
        Self {
            rows: rows.iter().map(|row| row.to_vec()).collect(),
            editable: |_| true,
        }
    }
}

impl Source for Table {
    fn records(&self) -> u32 {
        u32::try_from(self.rows.len()).unwrap()
    }

    fn fields(&self) -> usize {
        self.rows.first().map_or(0, Vec::len)
    }

    fn title(&self, field: FieldId) -> Cow<'_, str> {
        format!("Field {}", field.0).into()
    }

    fn text(&self, record: RecordId, field: FieldId) -> Cow<'_, str> {
        self.rows[record.0 as usize][field.0].into()
    }

    fn editable(&self, cell: CellId) -> bool {
        (self.editable)(cell)
    }
}

fn table(rows: &[&[&'static str]]) -> Grid {
    Grid::new(Box::new(Table::new(rows)))
}

/// The first column holds read-only data.
fn locked(rows: &[&[&'static str]]) -> Grid {
    Grid::new(Box::new(Table {
        editable: |cell| cell.field != FieldId(0),
        ..Table::new(rows)
    }))
}

fn column(grid: &Grid, column: usize) -> Vec<String> {
    (0..grid.rows())
        .map(|row| grid.text(at(row, column)).into_owned())
        .collect()
}

#[test]
fn keyboard_wraps_and_clamps_at_edges() {
    let mut grid = synthetic(50_000);
    grid.navigate(Move::End, Select::Replace);
    assert_eq!(grid.cursor(), Some(at(0, 14)));
    grid.navigate(Move::Tab, Select::Replace);
    assert_eq!(grid.cursor(), Some(at(1, 0)));
    grid.navigate(Move::BackTab, Select::Replace);
    assert_eq!(grid.cursor(), Some(at(0, 14)));
    grid.navigate(Move::PageDown(24), Select::Replace);
    assert_eq!(grid.cursor(), Some(at(24, 14)));
    grid.navigate(Move::PageUp(100), Select::Replace);
    assert_eq!(grid.cursor(), Some(at(0, 14)));
    grid.navigate(Move::Last, Select::Replace);
    grid.navigate(Move::Tab, Select::Replace);
    assert_eq!(grid.cursor(), Some(at(49_999, 14)));
    grid.navigate(Move::PageDown(u32::MAX), Select::Replace);
    assert_eq!(grid.cursor(), Some(at(49_999, 14)));
    grid.navigate(Move::First, Select::Replace);
    grid.navigate(Move::BackTab, Select::Replace);
    assert_eq!(grid.cursor(), Some(at(0, 0)));
}

#[test]
fn extending_backward_keeps_additive_ranges() {
    let mut grid = synthetic(8);
    grid.select(at(7, 7), Select::Replace);
    grid.select(at(5, 5), Select::Add);
    grid.navigate(Move::Up, Select::Extend);
    grid.navigate(Move::Left, Select::Extend);
    let (first, last) = grid.active_range().unwrap().bounds(grid.size());
    assert_eq!((first, last), (at(4, 4), at(5, 5)));
    assert!(grid.is_selected(at(7, 7)));
    assert!(!grid.is_selected(at(6, 6)));
    grid.select(at(0, 0), Select::Replace);
    assert!(!grid.is_selected(at(7, 7)));
}

#[test]
fn entire_rows_and_columns_are_ranges() {
    let mut grid = synthetic(50_000);
    grid.select(at(5, 2), Select::Replace);
    grid.select_row_at(at(5, 2), Select::Replace);
    assert!(grid.is_selected(at(5, 14)));
    grid.select_column_at(at(5, 2), Select::Add);
    assert!(grid.is_selected(at(49_999, 2)));
    assert!(grid.is_selected(at(5, 14)));
    assert!(!grid.is_selected(at(49_999, 14)));
}

#[test]
fn fill_down_uses_each_column_and_leaves_other_ranges_alone() {
    let mut grid = synthetic(5);
    grid.edit(grid.cell(at(1, 1)), "Source");
    grid.edit(grid.cell(at(1, 2)), "");
    grid.select(at(4, 1), Select::Replace);
    grid.select(at(3, 2), Select::Add);
    grid.select(at(1, 1), Select::Extend);
    assert_eq!(grid.fill_down(), 4);
    assert_eq!(grid.text(at(2, 1)), "Source");
    assert_eq!(grid.text(at(3, 2)), "");
    assert_eq!(grid.text(at(4, 1)), "Track 000005");
    assert_eq!(grid.text(at(2, 0)), "track-000003.flac");
}

#[test]
fn sort_and_reorder_keep_edits_attached_to_record_and_field() {
    let mut grid = synthetic(3);
    let edited = grid.cell(at(1, 1));
    grid.edit(edited, "AAA");
    grid.select(at(1, 1), Select::Replace);
    grid.sort_by_column(1, false);
    assert_eq!(grid.cursor(), Some(at(0, 1)));
    assert_eq!(grid.position(edited), Some(at(0, 1)));
    assert_eq!(grid.text(at(0, 1)), "AAA");
    grid.move_column(1, 3);
    assert_eq!(grid.cursor(), Some(at(0, 3)));
    assert_eq!(grid.position(edited), Some(at(0, 3)));
    assert!(grid.sort(1).is_none() && grid.sort(3).is_some());
    grid.sort_by_column(3, false);
    assert!(grid.sort(3).unwrap().descending);
    assert_eq!(grid.position(edited), Some(at(2, 3)));
    assert_eq!(grid.value(edited), "AAA");
    assert_eq!(grid.text(at(2, 0)), "track-000002.flac");
}

#[test]
fn cell_identity_survives_column_moves_without_a_sort() {
    let mut grid = synthetic(4);
    let cell = grid.cell(at(2, 5));
    assert_eq!(
        cell,
        CellId {
            record: RecordId(2),
            field: FieldId(5),
        }
    );
    grid.move_column(5, 0);
    assert_eq!(grid.position(cell), Some(at(2, 0)));
    assert_eq!(grid.cell(at(2, 0)), cell);
    assert_eq!(
        grid.position(CellId {
            record: RecordId(4),
            ..cell
        }),
        None
    );
}

#[test]
fn restoring_original_value_releases_sparse_edit() {
    let mut grid = synthetic(50_000);
    let cell = grid.cell(at(49_999, 1));
    grid.edit(cell, "Edited");
    assert_eq!(grid.pending_edits(), 1);
    grid.edit(cell, "Track 050000");
    assert_eq!(grid.pending_edits(), 0);
}

#[test]
fn extending_rows_keeps_the_whole_width() {
    let mut grid = synthetic(8);
    grid.select(at(3, 5), Select::Replace);
    grid.select_row_at(at(3, 5), Select::Extend);
    grid.navigate(Move::Down, Select::Extend);
    assert!(grid.is_selected(at(3, 0)));
    assert!(grid.is_selected(at(4, 14)));
    assert!(!grid.is_selected(at(5, 5)));
}

#[test]
fn row_shortcut_expands_an_existing_multi_row_range() {
    let mut grid = synthetic(8);
    grid.select(at(4, 4), Select::Replace);
    grid.select(at(2, 2), Select::Extend);
    grid.select_row_at(at(2, 2), Select::Extend);
    assert_eq!(
        grid.active_range().unwrap().bounds(grid.size()),
        (at(2, 0), at(4, 14))
    );
    assert_eq!(
        grid.fill_down(),
        22,
        "eight cells already match the top row"
    );
    assert_eq!(grid.text(at(4, 0)), "track-000003.flac");
}

#[test]
fn extending_columns_uses_the_current_row_extent() {
    let mut grid = synthetic(8);
    grid.select(at(3, 5), Select::Replace);
    grid.select_column_at(at(3, 5), Select::Extend);
    grid.navigate(Move::Left, Select::Extend);
    let range = grid.active_range().unwrap();
    assert_eq!(range.bounds(grid.size()), (at(0, 4), at(7, 5)));
    let taller = Size {
        rows: 20,
        columns: 15,
    };
    assert_eq!(range.bounds(taller), (at(0, 4), at(19, 5)));
    assert!(grid.is_selected(at(7, 4)));
    assert!(!grid.is_selected(at(8, 4)));
    assert!(!grid.is_selected(at(7, 3)));
}

#[test]
fn data_edge_moves_keep_the_other_axis() {
    let mut grid = synthetic(8);
    grid.select(at(3, 5), Select::Replace);
    grid.navigate(Move::Bottom, Select::Replace);
    assert_eq!(grid.cursor(), Some(at(7, 5)));
    grid.navigate(Move::Top, Select::Extend);
    assert_eq!(
        grid.active_range().unwrap().bounds(grid.size()),
        (at(0, 5), at(7, 5))
    );
    assert!(!grid.is_selected(at(3, 4)));
}

#[test]
fn an_empty_grid_has_no_cursor_and_ignores_commands() {
    for mut grid in [synthetic(0), table(&[])] {
        assert_eq!(grid.cursor(), None);
        assert_eq!(grid.active_range(), None);
        grid.select(at(0, 0), Select::Replace);
        grid.select_row_at(at(0, 0), Select::Add);
        grid.select_column_at(at(0, 0), Select::Extend);
        for movement in [
            Move::Down,
            Move::Tab,
            Move::BackTab,
            Move::Last,
            Move::PageDown(5),
        ] {
            grid.navigate(movement, Select::Extend);
        }
        assert_eq!(grid.cursor(), None);
        assert!(!grid.is_selected(at(0, 0)));
        assert_eq!(grid.fill_down(), 0);
        if grid.columns() > 0 {
            grid.sort_by_column(0, false);
            grid.move_column(0, grid.columns() - 1);
        }
        assert_eq!(grid.cursor(), None);
        assert_eq!(grid.pending_edits(), 0);
    }
    assert_eq!(synthetic(0).columns(), 15);
    assert_eq!(table(&[]).columns(), 0);
}

#[test]
fn sorting_uses_natural_order_and_keeps_ties_in_record_order() {
    let mut grid = table(&[
        &["10", "a"],
        &["9", "b"],
        &["1", "c"],
        &["9", "d"],
        &["02", "e"],
    ]);
    grid.sort_by_column(0, false);
    assert_eq!(column(&grid, 0), ["1", "02", "9", "9", "10"]);
    assert_eq!(column(&grid, 1), ["c", "e", "b", "d", "a"]);
    grid.sort_by_column(0, false);
    assert_eq!(column(&grid, 0), ["10", "9", "9", "02", "1"]);
    assert_eq!(column(&grid, 1), ["a", "b", "d", "e", "c"]);

    let mut grid = synthetic(200);
    grid.sort_by_column(13, false);
    assert_eq!(grid.text(at(0, 13)), "850 kbit/s");
    assert_eq!(grid.text(at(199, 13)), "1000 kbit/s");
}

#[test]
fn sorting_again_after_an_edit_resorts_in_the_same_direction() {
    let mut grid = table(&[&["b"], &["a"], &["c"]]);
    grid.sort_by_column(0, false);
    assert_eq!(column(&grid, 0), ["a", "b", "c"]);
    let unchanged = grid.cell(at(0, 0));
    grid.edit(unchanged, "a");
    assert!(!grid.sort(0).unwrap().stale);

    grid.edit(grid.cell(at(0, 0)), "d");
    assert_eq!(column(&grid, 0), ["d", "b", "c"], "rows stay in place");
    let sort = grid.sort(0).unwrap();
    assert!(sort.stale && !sort.descending);
    grid.sort_by_column(0, false);
    assert_eq!(column(&grid, 0), ["b", "c", "d"]);
    assert!(!grid.sort(0).unwrap().stale);
    grid.sort_by_column(0, false);
    assert_eq!(column(&grid, 0), ["d", "c", "b"]);

    // A change that keeps the order does not use up a click.
    grid.edit(grid.cell(at(0, 0)), "e");
    assert!(grid.sort(0).unwrap().stale);
    grid.sort_by_column(0, false);
    assert_eq!(column(&grid, 0), ["b", "e", "c"], "back to source order");
}

#[test]
fn sorting_a_column_steps_back_to_the_source_order() {
    let mut grid = table(&[&["b", "1"], &["a", "2"], &["c", "3"]]);
    for expected in [["a", "b", "c"], ["c", "b", "a"], ["b", "a", "c"]] {
        grid.sort_by_column(0, false);
        assert_eq!(column(&grid, 0), expected);
    }
    assert!(grid.sort(0).is_none());
    grid.sort_by_column(0, false);
    grid.sort_by_column(1, false);
    assert!(grid.sort(0).is_none());
    assert_eq!(column(&grid, 1), ["1", "2", "3"]);
}

#[test]
fn added_sort_columns_order_equal_values() {
    let mut grid = table(&[
        &["b", "2", "v"],
        &["a", "1", "w"],
        &["b", "1", "x"],
        &["a", "2", "y"],
        &["b", "1", "z"],
    ]);
    let rank = |grid: &Grid, column| grid.sort(column).map(|sort| (sort.rank, sort.descending));
    grid.sort_by_column(0, true);
    assert_eq!(rank(&grid, 0), Some((None, false)));
    grid.sort_by_column(1, true);
    assert_eq!(rank(&grid, 0), Some((Some(1), false)));
    assert_eq!(rank(&grid, 1), Some((Some(2), false)));
    assert_eq!(column(&grid, 2), ["w", "y", "x", "z", "v"]);
    grid.sort_by_column(1, true);
    assert_eq!(column(&grid, 2), ["y", "w", "v", "x", "z"]);
    grid.sort_by_column(0, true);
    assert_eq!(rank(&grid, 0), Some((Some(1), true)));
    assert_eq!(column(&grid, 2), ["v", "x", "z", "y", "w"]);

    // An edit to any sort column makes the whole sort stale.
    let cell = grid.cell(at(0, 1));
    grid.edit(cell, "0");
    assert!(grid.sort(0).unwrap().stale);
    grid.sort_by_column(0, true);
    assert_eq!(column(&grid, 2), ["x", "z", "v", "y", "w"]);
    assert_eq!(rank(&grid, 0), Some((Some(1), true)));

    grid.sort_by_column(0, true);
    assert_eq!(rank(&grid, 0), None);
    assert_eq!(rank(&grid, 1), Some((None, true)));
    grid.sort_by_column(0, true);
    // A plain click on one of several starts over with that column.
    grid.sort_by_column(0, false);
    assert_eq!(
        (rank(&grid, 0), rank(&grid, 1)),
        (Some((None, false)), None)
    );
}

#[test]
fn only_changes_to_the_sorted_field_make_the_sort_stale() {
    let mut grid = table(&[&["b", "x"], &["a", "y"]]);
    grid.sort_by_column(0, false);
    grid.edit(grid.cell(at(0, 1)), "changed");
    assert!(!grid.sort(0).unwrap().stale);
    grid.select(at(0, 0), Select::Replace);
    grid.select(at(1, 1), Select::Extend);
    assert_eq!(grid.fill_down(), 2);
    assert!(
        grid.sort(0).unwrap().stale,
        "fill down changed the sorted field"
    );
}

#[test]
fn read_only_cells_ignore_edits_and_fill_down() {
    let mut grid = locked(&[&["a", "x"], &["b", "y"], &["c", "z"]]);
    assert!(!grid.editable(grid.cell(at(0, 0))));
    assert!(!grid.edit(grid.cell(at(1, 0)), "changed"));
    assert!(grid.edit(grid.cell(at(1, 1)), "changed"));
    grid.select(at(0, 0), Select::Replace);
    grid.select(at(2, 1), Select::Extend);
    assert_eq!(grid.fill_down(), 2, "only the editable column is written");
    assert_eq!(column(&grid, 0), ["a", "b", "c"]);
    assert_eq!(column(&grid, 1), ["x", "x", "x"]);
}

#[test]
fn cut_clears_only_the_editable_cells_it_copies() {
    let mut grid = locked(&[&["a", "x", "1"], &["b", "y", "2"], &["c", "z", "3"]]);
    grid.select(at(2, 2), Select::Replace);
    grid.select(at(0, 0), Select::Add);
    grid.select(at(1, 1), Select::Extend);
    assert_eq!(grid.copy().unwrap(), "a\tx\nb\ty\n");
    assert_eq!(grid.clear_active_range(), 2, "the read-only column stays");
    assert_eq!(column(&grid, 0), ["a", "b", "c"]);
    assert_eq!(column(&grid, 1), ["", "", "z"]);
    assert_eq!(column(&grid, 2), ["1", "2", "3"], "the other range stays");
    assert_eq!(grid.undo(), 2);
    assert_eq!(column(&grid, 1), ["x", "y", "z"]);
}

#[test]
fn a_replacement_grid_can_take_over_the_sort() {
    let rows: &[&[&str]] = &[&["b", "2"], &["a", "3"], &["c", "1"]];
    let mut grid = table(rows);
    grid.sort_by_column(1, false);
    grid.sort_by_column(1, false);
    let mut next = table(rows);
    next.set_sorting(grid.sorting());
    assert_eq!(next.sorting(), [(FieldId(1), true)]);
    assert_eq!(column(&next, 0), ["a", "b", "c"]);
    next.set_sorting([(FieldId(9), false)]);
    assert_eq!(next.sorting(), [], "unknown fields are ignored");
    assert_eq!(column(&next, 0), ["b", "a", "c"]);
}

#[test]
fn resorting_moves_changed_rows_into_place() {
    let mut grid = table(&[&["b"], &["c"], &["d"]]);
    grid.sort_by_column(0, false);
    grid.update_source(|table: &mut Table| table.rows[0][0] = "z");
    assert_eq!(column(&grid, 0), ["z", "c", "d"], "rows stay until asked");
    grid.resort();
    assert_eq!(column(&grid, 0), ["c", "d", "z"]);
}

#[test]
fn fill_down_ignores_a_read_only_top_cell_above_editable_cells() {
    // Only the top cell of the first column is read-only, like a file that failed to load above
    // files that did.
    let mut grid = Grid::new(Box::new(Table {
        editable: |cell| cell.record != RecordId(0) || cell.field != FieldId(0),
        ..Table::new(&[&["", ""], &["b", "y"], &["c", "z"]])
    }));
    grid.select(at(0, 0), Select::Replace);
    grid.select(at(2, 1), Select::Extend);
    assert_eq!(
        grid.fill_down(),
        2,
        "an editable empty top cell still clears"
    );
    assert_eq!(column(&grid, 0), ["", "b", "c"]);
    assert_eq!(column(&grid, 1), ["", "", ""]);
}

#[test]
fn updating_the_source_in_place_marks_the_sort_stale() {
    let mut grid = table(&[&["b"], &["a"]]);
    assert_eq!(grid.update_source(|_: &mut Synthetic| ()), None);
    assert_eq!(grid.update_source(|_: &mut Table| 1), Some(1));
    assert!(grid.sort(0).is_none());

    grid.sort_by_column(0, false);
    assert_eq!(column(&grid, 0), ["a", "b"]);
    grid.update_marks(|_: &mut Table| ());
    assert!(!grid.sort(0).unwrap().stale, "marks decide no order");
    grid.update_source(|table: &mut Table| table.rows[1][0] = "c");
    assert_eq!(column(&grid, 0), ["c", "b"], "rows stay in place");
    assert!(grid.sort(0).unwrap().stale);
    grid.sort_by_column(0, false);
    assert_eq!(column(&grid, 0), ["b", "c"]);
}

#[test]
#[should_panic(expected = "a source update keeps its shape")]
fn updating_the_source_must_keep_its_shape() {
    let mut grid = table(&[&["a"]]);
    grid.update_source(|table: &mut Table| table.rows.push(vec!["b"]));
}

#[test]
fn bulk_commands_follow_display_order_and_undo_by_cell_identity() {
    let mut grid = locked(&[&["c", "one"], &["a", "two"], &["b", "three"]]);
    grid.sort_by_column(0, false);
    grid.select(at(0, 0), Select::Replace);
    grid.select(at(2, 1), Select::Extend);
    assert_eq!(grid.number(8, 3), 3);
    assert_eq!(column(&grid, 1), ["008", "009", "010"]);
    assert_eq!(grid.fill(""), 3);
    assert_eq!(column(&grid, 0), ["a", "b", "c"]);
    grid.move_column(1, 0);
    assert_eq!(grid.undo(), 3);
    assert_eq!(column(&grid, 0), ["008", "009", "010"]);
    assert_eq!(grid.undo(), 3);
    assert_eq!(column(&grid, 0), ["two", "three", "one"]);
    assert_eq!(grid.pending_edits(), 0);
    assert_eq!(grid.redo(), 3);
    assert_eq!(grid.fill("010"), 0);
    assert_eq!(grid.redo(), 3);
    assert_eq!(grid.fill("branch"), 1);
    assert_eq!(grid.undo(), 1);
    assert_eq!(grid.undo(), 3);
    assert_eq!(grid.fill("another branch"), 1);
    assert_eq!(grid.redo(), 0);
}

#[test]
fn replace_and_case_conversion_use_the_union_of_selected_ranges() {
    use super::LetterCase;

    let mut grid = table(&[&["Track 10", "TRACK 20"], &["track 30", "track 40"]]);
    grid.select(at(0, 0), Select::Replace);
    grid.select(at(1, 1), Select::Add);
    assert_eq!(
        grid.replace(r"track (\d+)", "#$1", true, false, false)
            .unwrap(),
        2
    );
    assert_eq!(grid.text(at(0, 0)), "#10");
    assert_eq!(grid.text(at(1, 1)), "#40");
    assert_eq!(grid.replace("track", "$1", false, true, true).unwrap(), 1);
    assert_eq!(grid.text(at(1, 0)), "$1 30");
    assert_eq!(grid.text(at(0, 1)), "TRACK 20");
    assert!(grid.replace("[", "", true, true, true).is_err());
    grid.select(at(0, 0), Select::Replace);
    grid.select(at(0, 1), Select::Extend);
    grid.select(at(0, 1), Select::Add);
    grid.select(at(1, 1), Select::Extend);
    assert_eq!(grid.fill("éLAN world! next"), 3);
    for (case, expected) in [
        (LetterCase::Upper, "ÉLAN WORLD! NEXT"),
        (LetterCase::Lower, "élan world! next"),
        (LetterCase::Title, "Élan World! Next"),
        (LetterCase::Sentence, "Élan world! Next"),
    ] {
        assert_eq!(grid.convert_case(case), 3);
        assert_eq!(grid.text(at(0, 1)), expected);
    }
    assert_eq!(grid.undo(), 3);
    assert_eq!(grid.text(at(0, 1)), "Élan World! Next");

    assert_eq!(grid.fill("DON'T stop ’til it's 2ND"), 3);
    assert_eq!(grid.convert_case(LetterCase::Title), 3);
    assert_eq!(grid.text(at(0, 1)), "Don't Stop ’Til It's 2nd");
    assert_eq!(grid.convert_case(LetterCase::Sentence), 3);
    assert_eq!(grid.text(at(0, 1)), "Don't stop ’til it's 2nd");
}

#[test]
fn clipboard_round_trip_preserves_delimiters_and_clips_at_grid_edges() {
    let mut source = table(&[&["a\tb", "quote \""], &["line\nnext", ""]]);
    source.select(at(1, 1), Select::Extend);
    let text = source.copy().unwrap();
    let mut target = locked(&[&["locked", "old"]]);
    assert_eq!(target.paste(&text).unwrap(), 1);
    assert_eq!(target.text(at(0, 0)), "locked");
    assert_eq!(target.text(at(0, 1)), "quote \"");
    assert_eq!(target.undo(), 1);
    assert_eq!(target.text(at(0, 1)), "old");
    let mut target = table(&[&["", ""], &["", "x"]]);
    assert_eq!(target.paste(&text).unwrap(), 4);
    assert_eq!(target.text(at(0, 0)), "a\tb");
    assert_eq!(target.text(at(1, 0)), "line\nnext");
    assert_eq!(target.text(at(1, 1)), "");
    target.select(at(1, 1), Select::Add);
    assert_eq!(target.paste("same\r\n").unwrap(), 2);
    assert_eq!(target.paste("").unwrap(), 0, "empty text changes nothing");
    assert_eq!(target.text(at(0, 1)), "quote \"");
}

#[test]
fn fill_down_from_one_row_fills_every_row_below_it() {
    let mut grid = table(&[&["a", "1"], &["b", "2"], &["c", "3"], &["d", "4"]]);
    grid.sort_by_column(0, false);
    grid.sort_by_column(0, false);
    grid.select(at(1, 0), Select::Replace);
    assert_eq!(grid.fill_down(), 2);
    assert_eq!(column(&grid, 0), ["d", "c", "c", "c"]);
    assert_eq!(column(&grid, 1), ["4", "3", "2", "1"]);
    grid.select(at(1, 1), Select::Extend);
    assert_eq!(
        grid.fill_down(),
        2,
        "one row of a wider range fills down too"
    );
    assert_eq!(column(&grid, 1), ["4", "3", "3", "3"]);
    grid.select(at(3, 0), Select::Replace);
    assert_eq!(grid.fill_down(), 0, "nothing is below the last row");
}

#[test]
fn select_all_keeps_the_cursor_and_shrinks_again_on_extend() {
    let mut grid = synthetic(6);
    grid.select(at(5, 5), Select::Replace);
    grid.select(at(2, 3), Select::Add);
    grid.select_all();
    assert_eq!(grid.cursor(), Some(at(2, 3)));
    assert_eq!(
        grid.selected_ranges().collect::<Vec<_>>(),
        [(at(0, 0), at(5, 14))]
    );
    grid.navigate(Move::Down, Select::Extend);
    assert_eq!(
        grid.selected_ranges().collect::<Vec<_>>(),
        [(at(0, 0), at(3, 3))]
    );

    let mut empty = synthetic(0);
    empty.select_all();
    assert_eq!(empty.cursor(), None);
}

#[test]
fn clearing_visible_tags_keeps_hidden_fields_and_other_rows() {
    let mut grid = synthetic(4);
    let hidden = CellId {
        record: RecordId(1),
        field: FieldId(2),
    };
    let artist = grid.value(hidden).into_owned();
    assert_ne!(artist, "");
    grid.set_column_layout([(FieldId(2), false)]);
    grid.select(at(1, 0), Select::Replace);
    grid.select(at(3, 5), Select::Add);
    assert!(!grid.is_pending(grid.cell(at(1, 1))));
    let changed = grid.clear_visible_tags();
    assert_eq!(changed, grid.pending_edits());
    for (cell, value) in grid.changes() {
        assert!([1, 3].contains(&cell.record.0) && (1..=10).contains(&cell.field.0));
        assert_eq!(value, "");
    }
    assert!(grid.is_pending(grid.cell(at(1, 1))));
    assert_eq!(grid.value(hidden), artist);
    assert_eq!(grid.text(at(1, 0)), "track-000002.flac");
    assert_eq!(grid.undo(), changed, "one command");
    assert_eq!(grid.pending_edits(), 0);
}

#[test]
fn fill_down_and_typing_are_separate_undo_steps() {
    let mut grid = table(&[&["a"], &["b"], &["c"]]);
    grid.edit(grid.cell(at(0, 0)), "typed");
    grid.select(at(2, 0), Select::Extend);
    assert_eq!(grid.fill_down(), 2);
    assert_eq!(grid.fill_down(), 0);
    assert_eq!(grid.undo(), 2);
    assert_eq!(column(&grid, 0), ["typed", "b", "c"]);
    assert_eq!(grid.undo(), 1);
    assert_eq!(column(&grid, 0), ["a", "b", "c"]);
    assert_eq!(grid.redo(), 1);
    assert_eq!(grid.redo(), 2);
}

#[test]
fn numbering_runs_down_from_a_single_cell_but_respects_explicit_selections() {
    let mut grid = table(&[&["a", "u"], &["b", "v"], &["c", "w"], &["d", "x"]]);
    assert_eq!(grid.number(1, 0), 4);
    assert_eq!(column(&grid, 0), ["1", "2", "3", "4"]);
    assert_eq!(grid.undo(), 4);
    grid.select(at(1, 0), Select::Replace);
    assert_eq!(grid.number(7, 2), 3);
    assert_eq!(column(&grid, 0), ["a", "07", "08", "09"]);
    assert_eq!(grid.undo(), 3);
    grid.select(at(2, 0), Select::Extend);
    assert_eq!(grid.number(5, 0), 2);
    assert_eq!(column(&grid, 0), ["a", "5", "6", "d"]);
    grid.select(at(0, 1), Select::Replace);
    grid.select(at(1, 0), Select::Add);
    grid.select(at(2, 1), Select::Add);
    assert_eq!(grid.number(9, 0), 2);
    assert_eq!(column(&grid, 1), ["9", "v", "10", "x"]);
}

#[test]
fn a_single_cell_chooses_no_rows() {
    let mut grid = table(&[&["a", "u"], &["b", "v"], &["c", "w"]]);
    let chosen = |grid: &Grid| -> Vec<_> {
        let records = grid.chosen_records().into_iter();
        records.map(|record| record.0).collect()
    };
    grid.select(at(1, 0), Select::Replace);
    assert_eq!(chosen(&grid), [0, 1, 2]);
    grid.select(at(1, 1), Select::Extend);
    assert_eq!(chosen(&grid), [1], "two cells of a row");
    grid.select_row_at(at(2, 0), Select::Replace);
    assert_eq!(chosen(&grid), [2]);
    grid.select(at(0, 0), Select::Replace);
    grid.select(at(2, 1), Select::Add);
    assert_eq!(chosen(&grid), [0, 2]);

    // Also where a row has no other cell.
    let mut grid = table(&[&["a"], &["b"]]);
    grid.select(at(1, 0), Select::Replace);
    assert_eq!(chosen(&grid), [0, 1]);
    grid.select_row_at(at(1, 0), Select::Replace);
    assert_eq!(chosen(&grid), [1]);
}

#[test]
fn save_prunes_reverted_cells_from_both_stacks_and_keeps_unsaved_changes() {
    let mut grid = table(&[&["a"], &["b"]]);
    assert_eq!(grid.paste("temp\nfailed").unwrap(), 2);
    assert!(grid.edit(grid.cell(at(0, 0)), "a"));
    assert_eq!(grid.paste("again\nretry").unwrap(), 2);
    assert_eq!(grid.undo(), 2);
    grid.finish_save();
    assert_eq!(grid.redo(), 1);
    assert_eq!(column(&grid, 0), ["a", "retry"]);
    assert_eq!(grid.undo(), 1);
    assert_eq!(grid.undo(), 1);
    assert_eq!(column(&grid, 0), ["a", "b"]);
    assert_eq!(grid.undo(), 0);
    grid.finish_save();
    assert_eq!(grid.redo(), 0);
}

#[test]
fn dropping_edits_is_one_reversible_command() {
    let mut grid = table(&[&["Title", "Album"], &["Song", "Record"]]);
    let [clear, pictures, other, list] =
        [at(0, 0), at(0, 1), at(1, 0), at(1, 1)].map(|p| grid.cell(p));
    grid.edit(clear, "");
    grid.set_numbered([(pictures, Some((7, "Cover".to_owned())))]);
    grid.edit(other, "Keep");
    grid.set_lists(vec![(list, Some(vec!["A".to_owned(), "B".to_owned()]))]);
    assert_eq!(grid.discard_edits([clear, list, pictures, clear]), 3);
    assert_eq!(grid.pending_edits(), 1);
    assert_eq!(grid.value(other), "Keep");
    assert_eq!(grid.value(clear), "Title");
    assert_eq!(grid.undo(), 3);
    assert_eq!(grid.value(clear), "");
    assert_eq!(grid.numbered_edit(pictures), Some(7));
    assert_eq!(grid.values_edit(list).unwrap(), ["A", "B"]);
    assert_eq!(grid.redo(), 3);
    assert_eq!(grid.value(list), "Record");
    assert_eq!(grid.pending_edits(), 1);
}

#[test]
fn saved_edits_leave_the_undo_history() {
    let mut grid = table(&[&["a", "x"], &["b", "y"]]);
    grid.select(at(0, 0), Select::Replace);
    assert_eq!(grid.paste("saved\nkept").unwrap(), 2);
    assert!(grid.edit(grid.cell(at(0, 1)), "alone"));
    grid.update_source(|table: &mut Table| table.rows[0] = vec!["Saved", "alone"]);
    grid.mark_saved(RecordId(0));
    assert_eq!(grid.pending_edits(), 1);

    assert!(grid.edit(grid.cell(at(0, 0)), "again"));
    assert_eq!(grid.undo(), 1);
    assert_eq!(column(&grid, 0), ["Saved", "kept"]);
    assert_eq!(grid.undo(), 1, "only the unsaved cell of the paste remains");
    assert_eq!(column(&grid, 0), ["Saved", "b"]);
    assert_eq!(grid.undo(), 0, "the fully saved edit left the history");
    assert_eq!(column(&grid, 1), ["alone", "y"]);
    assert_eq!(grid.redo(), 1);
    assert_eq!(column(&grid, 0), ["Saved", "kept"]);
}

#[test]
fn pasting_blank_spreadsheet_rows_preserves_row_alignment() {
    for newline in ["\n", "\r\n", "\r"] {
        let mut grid = table(&[&["old"], &["old"], &["old"], &["old"]]);
        let text = ["first", "", "third", "", ""].join(newline);
        assert_eq!(grid.paste(&text).unwrap(), 4);
        assert_eq!(column(&grid, 0), ["first", "", "third", ""]);
    }
}

#[test]
fn hiding_columns_preserves_edits_and_restricts_grid_commands() {
    let mut grid = table(&[&["a", "hidden", "c"], &["d", "hidden", "f"]]);
    grid.select(at(0, 1), Select::Replace);
    assert_eq!(grid.fill("hidden pending"), 1);
    grid.select(at(1, 2), Select::Extend);

    assert!(grid.set_column_visible(FieldId(1), false));
    assert_eq!(grid.cursor().unwrap().column, 1);
    assert_eq!(grid.field(1), FieldId(2));
    grid.navigate(Move::Home, Select::Replace);
    assert_eq!(grid.cursor().unwrap().column, 0);
    grid.select(at(0, 0), Select::Replace);
    assert_eq!(grid.paste("x\ty\tz\n").unwrap(), 2);
    grid.select(at(0, 1), Select::Extend);
    assert_eq!(grid.copy().unwrap().trim_end(), "x\ty");
    grid.select(at(1, 1), Select::Extend);
    assert_eq!(grid.fill_down(), 2);
    assert_eq!(
        grid.replace("hidden", "changed", false, true, true)
            .unwrap(),
        0
    );
    let hidden = CellId {
        record: RecordId(0),
        field: FieldId(1),
    };
    assert_eq!(grid.value(hidden), "hidden pending");
    assert!(grid.changes().any(|(cell, _)| cell == hidden));

    assert!(grid.set_column_visible(FieldId(1), true));
    assert_eq!(grid.field(1), FieldId(1));
    assert_eq!(grid.cursor().unwrap().column, 2);
}

#[test]
fn a_column_that_is_added_leaves_the_same_cells_selected() {
    let mut grid = table(&[&["a", "b", "c"][..]; 4]);
    assert!(grid.set_column_visible(FieldId(1), false));
    grid.select(at(3, 1), Select::Replace);
    grid.select_row_at(at(1, 1), Select::Add);
    grid.select(at(0, 0), Select::Add);
    grid.select(at(1, 0), Select::Extend);
    assert!(grid.set_column_visible(FieldId(1), true));
    let selected = |row, column| grid.is_selected(at(row, column));
    let cells = [0, 1, 2, 3].map(|row| [0, 1, 2].map(|column| selected(row, column)));
    let expected = [
        [true, false, false],
        [true; 3],
        [false; 3],
        [false, false, true],
    ];
    assert_eq!(cells, expected);
    assert_eq!(grid.cursor(), Some(at(1, 0)));
    grid.select(at(2, 0), Select::Extend);
    assert!(grid.is_selected(at(0, 0)) && grid.is_selected(at(2, 0)));
    // Neither is it selected between others that are, but in a whole row.
    assert!(grid.set_column_visible(FieldId(1), false));
    grid.select(at(0, 1), Select::Replace);
    grid.select(at(1, 0), Select::Extend);
    grid.select_row_at(at(3, 0), Select::Add);
    grid.select(at(2, 0), Select::Add);
    grid.select(at(2, 1), Select::Extend);
    assert!(grid.set_column_visible(FieldId(1), true));
    let selected = |row, column| grid.is_selected(at(row, column));
    let cells = [0, 1, 2, 3].map(|row| [0, 1, 2].map(|column| selected(row, column)));
    let part = [true, false, true];
    assert_eq!(cells, [part, part, part, [true; 3]]);
    assert_eq!(grid.cursor(), Some(at(2, 2)));
    // One that is gone cannot be selected.
    assert!(grid.set_column_visible(FieldId(2), false));
    assert!(!grid.is_selected(at(0, 0)) && !grid.is_selected(at(3, 1)));
}

#[test]
fn hiding_sorted_column_keeps_the_sort_and_last_visible_column() {
    let mut grid = table(&[&["first", "z", "a"], &["second", "a", "z"]]);
    grid.sort_by_column(1, false);
    grid.select(at(0, 1), Select::Replace);
    assert!(grid.set_column_visible(FieldId(1), false));
    assert!(grid.sort(0).is_none() && grid.sort(1).is_none());
    assert_eq!(column(&grid, 0), ["second", "first"]);
    assert_eq!(grid.cursor(), Some(at(0, 1)));
    grid.move_column(1, 0);
    assert!(grid.set_column_visible(FieldId(1), true));
    assert!(grid.sort(1).is_some());
    assert_eq!(
        (grid.field(0), grid.field(1), grid.field(2)),
        (FieldId(2), FieldId(1), FieldId(0))
    );
    assert!(grid.set_column_visible(FieldId(1), false));
    assert!(grid.set_column_visible(FieldId(0), false));
    assert!(!grid.set_column_visible(FieldId(2), false));
    assert_eq!(grid.cursor(), Some(at(0, 0)));
}

fn row_table(rows: &[&[&'static str]]) -> Grid {
    Grid::with_row_selection(Box::new(Table::new(rows)))
}

fn selected(grid: &Grid) -> Vec<u32> {
    grid.selected_records()
        .into_iter()
        .map(|record| record.0)
        .collect()
}

#[test]
fn row_selection_starts_empty_and_selects_whole_rows() {
    let mut grid = row_table(&[&["c", "1"], &["a", "2"], &["b", "3"], &["d", "4"]]);
    assert!(grid.selects_rows());
    assert_eq!(grid.cursor(), Some(at(0, 0)));
    assert_eq!(grid.selected_count(), 0);
    assert_eq!(
        grid.active_range(),
        None,
        "no cell range in a row selection"
    );

    grid.select(at(1, 1), Select::Replace);
    assert_eq!(selected(&grid), [1]);
    assert!(grid.is_selected(at(1, 0)) && grid.is_selected(at(1, 1)));
    grid.select(at(3, 0), Select::Add);
    assert_eq!(selected(&grid), [1, 3]);
    grid.select(at(3, 1), Select::Add);
    assert_eq!(
        selected(&grid),
        [1],
        "a second Ctrl+click on any column toggles the row"
    );
    grid.select(at(2, 0), Select::Extend);
    assert_eq!(
        selected(&grid),
        [1, 2, 3],
        "extends from the toggled row, keeping the first"
    );
    grid.select(at(0, 0), Select::Replace);
    grid.select(at(2, 0), Select::Extend);
    assert_eq!(selected(&grid), [0, 1, 2]);
    grid.select(at(1, 0), Select::Extend);
    assert_eq!(selected(&grid), [0, 1], "extending back shrinks the range");

    grid.select_all();
    assert_eq!(grid.selected_count(), 4);
    grid.select_none();
    assert_eq!(grid.selected_count(), 0);
    assert_eq!(grid.cursor(), Some(at(1, 0)), "clearing keeps the focus");
    grid.select_column_at(at(0, 0), Select::Replace);
    assert_eq!(grid.selected_count(), 0, "rows have no column selection");
}

#[test]
fn row_selection_follows_records_through_sorting_and_columns() {
    let mut grid = row_table(&[&["c", "1"], &["a", "2"], &["b", "3"], &["d", "4"]]);
    // Two nonadjacent rows with an unselected one between them.
    grid.select(at(0, 0), Select::Replace);
    grid.select(at(2, 1), Select::Add);
    grid.sort_by_column(0, false);
    assert_eq!(column(&grid, 0), ["a", "b", "c", "d"]);
    assert_eq!(selected(&grid), [2, 0], "display order after sorting");
    assert!(grid.is_selected(at(1, 0)) && grid.is_selected(at(2, 0)));
    assert!(!grid.is_selected(at(0, 0)));
    assert_eq!(
        grid.cursor(),
        Some(at(1, 1)),
        "the focus follows its record"
    );

    grid.move_column(1, 0);
    grid.set_column_visible(FieldId(1), false);
    grid.set_column_visible(FieldId(1), true);
    assert_eq!(selected(&grid), [2, 0]);
    assert_eq!(grid.cursor().map(|cursor| cursor.row), Some(1));

    // Extending works in the current display order.
    grid.select(at(3, 0), Select::Extend);
    assert_eq!(selected(&grid), [2, 0, 3]);
}

#[test]
fn row_keyboard_moves_rows_and_keeps_the_selection_sideways() {
    let mut grid = row_table(&[&["a", "1"], &["b", "2"], &["c", "3"], &["d", "4"]]);
    grid.navigate(Move::Down, Select::Replace);
    assert_eq!(selected(&grid), [1]);
    grid.navigate(Move::Down, Select::Extend);
    assert_eq!(selected(&grid), [1, 2]);
    let revision = grid.selection_revision();
    grid.navigate(Move::Right, Select::Replace);
    assert_eq!(grid.cursor(), Some(at(2, 1)));
    assert_eq!(
        selected(&grid),
        [1, 2],
        "moving within the row keeps the selection"
    );
    assert_eq!(grid.selection_revision(), revision);
    grid.navigate(Move::Bottom, Select::Replace);
    grid.navigate(Move::Down, Select::Replace);
    assert_eq!(
        selected(&grid),
        [3],
        "the last row stays selected at the edge"
    );

    let revision = grid.selection_revision();
    grid.move_focus(Move::Top);
    assert_eq!(grid.cursor(), Some(at(0, 1)));
    assert_eq!(
        selected(&grid),
        [3],
        "moving the focus leaves the selection"
    );
    assert_eq!(
        grid.selection_revision(),
        revision,
        "screen readers hear only the new focus"
    );
    grid.select(grid.cursor().unwrap(), Select::Add);
    assert_eq!(selected(&grid), [0, 3]);
}

#[test]
fn growing_a_source_keeps_rows_and_selection_in_place() {
    struct Growing(Vec<&'static str>);
    impl Source for Growing {
        fn records(&self) -> u32 {
            u32::try_from(self.0.len()).unwrap()
        }
        fn fields(&self) -> usize {
            1
        }
        fn title(&self, _: FieldId) -> Cow<'_, str> {
            "Name".into()
        }
        fn text(&self, record: RecordId, _: FieldId) -> Cow<'_, str> {
            self.0[record.0 as usize].into()
        }
    }
    let mut grid = Grid::with_row_selection(Box::new(Growing(vec!["b", "c", "a"])));
    grid.sort_by_column(0, false);
    grid.select(at(1, 0), Select::Replace);
    assert_eq!(selected(&grid), [0]);
    grid.extend_source(|source: &mut Growing| source.0.extend(["0", "z"]));
    assert_eq!(column(&grid, 0), ["a", "b", "c", "0", "z"]);
    assert_eq!(grid.sort(0).map(|sort| sort.stale), Some(true));
    assert_eq!(selected(&grid), [0]);
    grid.sort_by_column(0, false);
    assert_eq!(column(&grid, 0), ["0", "a", "b", "c", "z"]);
    assert_eq!(selected(&grid), [0]);
    assert_eq!(grid.cursor(), Some(at(2, 0)));

    let mut empty = Grid::with_row_selection(Box::new(Growing(Vec::new())));
    assert_eq!(empty.cursor(), None);
    empty.navigate(Move::Down, Select::Replace);
    empty.extend_source(|source: &mut Growing| source.0.push("x"));
    assert_eq!(empty.cursor(), Some(at(0, 0)));
    empty.select_records([RecordId(0), RecordId(7)], Some(RecordId(0)));
    assert_eq!(
        selected(&empty),
        [0],
        "records outside the source are ignored"
    );
}

/// A source whose fields can change. A cell shows its field's title and record.
struct Shaped(Vec<&'static str>);

impl Source for Shaped {
    fn records(&self) -> u32 {
        2
    }

    fn fields(&self) -> usize {
        self.0.len()
    }

    fn title(&self, field: FieldId) -> Cow<'_, str> {
        self.0[field.0].into()
    }

    fn text(&self, record: RecordId, field: FieldId) -> Cow<'_, str> {
        format!("{}{}", self.0[field.0], record.0).into()
    }

    fn shown_by_default(&self, field: FieldId) -> bool {
        !self.0[field.0].starts_with("hidden")
    }
}

#[test]
fn fields_that_start_hidden_wait_in_the_column_order() {
    let mut grid = Grid::new(Box::new(Shaped(vec!["a", "hidden", "c"])));
    let layout = |grid: &Grid| grid.column_layout().collect::<Vec<_>>();
    let initial = [(FieldId(0), true), (FieldId(1), false), (FieldId(2), true)];
    assert_eq!(layout(&grid), initial);
    assert_eq!((grid.columns(), grid.field(1)), (2, FieldId(2)));
    // A saved layout that predates a field leaves it to its default, after the saved ones.
    grid.set_column_layout([(FieldId(2), true)]);
    assert_eq!(
        layout(&grid),
        [(FieldId(2), true), (FieldId(0), true), (FieldId(1), false)]
    );
    grid.set_column_layout([]);
    assert_eq!(layout(&grid), initial, "a reset returns to the defaults");
    assert!(grid.set_column_visible(FieldId(1), true));
    assert_eq!(grid.field(1), FieldId(1), "shown in its place");

    // A layout can also leave out the others altogether.
    let only = grid.complete_layout([(FieldId(2), true)], false);
    let rest = [(FieldId(2), true), (FieldId(0), false), (FieldId(1), false)];
    assert_eq!(only, rest);
}

#[test]
fn an_unused_grid_starts_on_the_first_column_of_its_layout() {
    let layout = [(FieldId(2), true), (FieldId(0), true)];
    let grid = || Grid::new(Box::new(Shaped(vec!["a", "b", "c"])));
    let mut used = grid();
    used.set_column_layout(layout);
    assert_eq!(used.field(used.cursor().unwrap().column), FieldId(0));
    let mut unused = grid();
    unused.start_with_layout(layout);
    assert_eq!(unused.field(unused.cursor().unwrap().column), FieldId(2));
}

#[test]
fn reshaping_a_source_moves_what_belongs_to_its_fields() {
    let mut grid = Grid::new(Box::new(Shaped(vec!["a", "b", "c"])));
    let cell = |record, field| CellId {
        record: RecordId(record),
        field: FieldId(field),
    };
    grid.move_column(0, 2);
    assert!(grid.set_column_visible(FieldId(1), false));
    assert!(grid.edit(cell(0, 0), "x"));
    assert!(grid.edit(cell(1, 1), "gone"));
    assert!(grid.edit(cell(1, 2), "y"));
    grid.sort_by_column(0, false);
    assert_eq!(grid.sorting(), [(FieldId(2), false)]);
    let focused = grid.position(cell(0, 0)).unwrap();
    grid.select(focused, Select::Replace);

    // Another type of source is left alone.
    assert_eq!(grid.reshape_source(|_: &mut Table| Vec::new()), None);
    // Field b goes, one comes between a and c, and one that starts hidden comes last.
    let mapping = [Some(FieldId(0)), None, Some(FieldId(2))];
    let result = grid.reshape_source(|source: &mut Shaped| {
        source.0 = vec!["a", "new", "c", "hidden"];
        mapping.to_vec()
    });
    assert_eq!(result, Some(mapping.to_vec()));
    assert_eq!(
        grid.column_layout().collect::<Vec<_>>(),
        [
            (FieldId(2), true),
            (FieldId(0), true),
            (FieldId(1), true),
            (FieldId(3), false)
        ],
        "kept columns keep their order and new ones follow"
    );
    assert_eq!(grid.value(cell(0, 0)), "x");
    assert_eq!(grid.value(cell(1, 2)), "y");
    assert_eq!(
        grid.value(cell(1, 1)),
        "new1",
        "the removed field's edit is gone"
    );
    assert_eq!(grid.pending_edits(), 2);
    assert_eq!(grid.sorting(), [(FieldId(2), false)]);
    assert_eq!(grid.cursor(), grid.position(cell(0, 0)));
    assert!(grid.cursor().is_some());

    // The undo steps follow their cells, and the removed field's step is dropped.
    assert_eq!(grid.undo(), 1);
    assert_eq!(grid.value(cell(1, 2)), "c1");
    assert_eq!(grid.undo(), 1);
    assert_eq!(grid.value(cell(0, 0)), "a0");
    assert_eq!(grid.undo(), 0);
    assert_eq!(grid.redo(), 1);
    assert_eq!(grid.value(cell(0, 0)), "x");

    // Removing the focused field moves the focus to a neighbour. The last field stays shown.
    grid.reshape_source(|source: &mut Shaped| {
        source.0 = vec!["hidden"];
        vec![None, None, None, Some(FieldId(0))]
    });
    assert_eq!(
        grid.column_layout().collect::<Vec<_>>(),
        [(FieldId(0), true)]
    );
    assert_eq!(grid.cursor().map(|cursor| cursor.column), Some(0));
    assert_eq!(grid.pending_edits(), 0);
}

#[test]
fn forgetting_a_field_drops_its_edits_and_history() {
    let mut grid = table(&[&["a0", "b0"], &["a1", "b1"]]);
    let cell = |record, field| CellId {
        record: RecordId(record),
        field: FieldId(field),
    };
    assert!(grid.edit(cell(0, 0), "kept"));
    assert!(grid.edit(cell(0, 1), "pending"));
    assert!(grid.edit(cell(1, 1), "undone"));
    assert_eq!(grid.undo(), 1);

    grid.forget_field(FieldId(1));
    assert_eq!(grid.value(cell(0, 1)), "b0");
    assert_eq!(grid.pending_edits(), 1);
    assert_eq!(grid.redo(), 0, "the undone edit cannot return");
    assert_eq!(grid.value(cell(1, 1)), "b1");
    // The other field keeps its edit and its step.
    assert_eq!(grid.value(cell(0, 0)), "kept");
    assert_eq!(grid.undo(), 1);
    assert_eq!(grid.value(cell(0, 0)), "a0");
    assert_eq!(grid.undo(), 0);
    assert_eq!(grid.redo(), 1);
    assert_eq!(grid.redo(), 0);
}

/// The values in the first column, from the top.
fn first_column(grid: &Grid) -> String {
    (0..grid.rows())
        .map(|row| grid.text(Position { row, column: 0 }).into_owned())
        .collect()
}

#[test]
fn moved_rows_make_the_order_without_a_sort() {
    let mut grid = table(&[&["b", "1"], &["d", "1"], &["a", "2"], &["c", "2"]]);
    assert!(!table(&[&["a"]]).move_rows(To::Later), "there is one");

    // Both rows with a selected cell move, and stay selected.
    grid.select(at(0, 1), Select::Replace);
    grid.select(at(2, 0), Select::Add);
    assert!(grid.move_rows(To::Later));
    assert_eq!(first_column(&grid), "dbca");
    let selected: Vec<_> = grid.selected_ranges().collect();
    assert_eq!(selected, [(at(3, 0), at(3, 0)), (at(1, 1), at(1, 1))]);
    assert_eq!(grid.cursor(), Some(at(3, 0)));

    // A sort starts from that order and returns to it.
    grid.sort_by_column(1, false);
    assert_eq!(first_column(&grid), "dbca");
    grid.sort_by_column(0, false);
    assert_eq!(first_column(&grid), "abcd");
    grid.sort_by_column(0, false);
    grid.sort_by_column(0, false);
    assert_eq!(first_column(&grid), "dbca");

    // A move of sorted rows ends the sort and keeps its order.
    grid.sort_by_column(0, false);
    grid.select(at(3, 1), Select::Replace);
    assert!(grid.move_rows(To::Gap(1)));
    assert_eq!(grid.sorting(), []);
    assert_eq!(first_column(&grid), "adbc");
    grid.sort_by_column(1, false);
    assert_eq!(first_column(&grid), "dbac");
    grid.set_sorting([]);
    assert_eq!(first_column(&grid), "adbc");

    // All rows have nowhere to go.
    grid.select_all();
    assert!(!grid.move_rows(To::Later));
}

#[test]
fn a_heading_selects_columns_from_the_first_one() {
    let mut grid = table(&[&["a", "b", "c", "d"], &["e", "f", "g", "h"]]);
    let columns = |first, last| vec![(at(0, first), at(1, last))];
    let mut select = |column| {
        grid.select_columns_to(column);
        grid.selected_ranges().collect::<Vec<_>>()
    };
    assert_eq!(select(1), columns(1, 1));
    assert_eq!(select(3), columns(1, 3));
    assert_eq!(select(0), columns(0, 1));
    grid.select(at(1, 2), Select::Replace);
    grid.select_columns_to(3);
    assert_eq!(grid.selected_ranges().collect::<Vec<_>>(), columns(3, 3));
}
