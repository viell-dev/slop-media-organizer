use super::*;

const fn cell(row: u32, column: usize) -> Cell {
    Cell { row, column }
}

#[test]
fn keyboard_wraps_and_clamps_at_edges() {
    let mut grid = Grid::new(50_000);
    grid.navigate(Move::End, Select::Replace);
    assert_eq!(grid.cursor(), cell(0, 14));
    grid.navigate(Move::Tab, Select::Replace);
    assert_eq!(grid.cursor(), cell(1, 0));
    grid.navigate(Move::BackTab, Select::Replace);
    assert_eq!(grid.cursor(), cell(0, 14));
    grid.navigate(Move::PageDown(24), Select::Replace);
    assert_eq!(grid.cursor(), cell(24, 14));
    grid.navigate(Move::PageUp(100), Select::Replace);
    assert_eq!(grid.cursor(), cell(0, 14));
    grid.navigate(Move::Last, Select::Replace);
    grid.navigate(Move::Tab, Select::Replace);
    assert_eq!(grid.cursor(), cell(49_999, 14));
    grid.navigate(Move::First, Select::Replace);
    grid.navigate(Move::BackTab, Select::Replace);
    assert_eq!(grid.cursor(), cell(0, 0));
}

#[test]
fn extending_backward_keeps_additive_ranges() {
    let mut grid = Grid::new(8);
    grid.select(cell(7, 7), Select::Replace);
    grid.select(cell(5, 5), Select::Add);
    grid.navigate(Move::Up, Select::Extend);
    grid.navigate(Move::Left, Select::Extend);
    assert_eq!(
        grid.active_range(),
        Range::between(cell(4, 4), cell(5, 5), Extent::Cells)
    );
    assert!(grid.is_selected(cell(7, 7)));
    assert!(!grid.is_selected(cell(6, 6)));
    grid.select(cell(0, 0), Select::Replace);
    assert!(!grid.is_selected(cell(7, 7)));
}

#[test]
fn entire_rows_and_columns_are_ranges() {
    let mut grid = Grid::new(50_000);
    grid.select(cell(5, 2), Select::Replace);
    grid.select_row_at(grid.cursor(), Select::Replace);
    assert!(grid.is_selected(cell(5, 14)));
    grid.select_column_at(grid.cursor(), Select::Add);
    assert!(grid.is_selected(cell(49_999, 2)));
    assert!(grid.is_selected(cell(5, 14)));
    assert!(!grid.is_selected(cell(49_999, 14)));
}

#[test]
fn fill_down_uses_each_column_and_leaves_other_ranges_alone() {
    let mut grid = Grid::new(5);
    grid.edit(cell(1, 1), "Source");
    grid.edit(cell(1, 2), "");
    grid.select(cell(4, 1), Select::Replace);
    grid.select(cell(3, 2), Select::Add);
    grid.select(cell(1, 1), Select::Extend);
    assert_eq!(grid.fill_down(), 4);
    assert_eq!(grid.text(cell(2, 1)), "Source");
    assert_eq!(grid.text(cell(3, 2)), "");
    assert_eq!(grid.text(cell(4, 1)), "Track 000005");
    assert_eq!(grid.text(cell(2, 0)), "track-000003.flac");
}

#[test]
fn sort_and_reorder_keep_edits_attached_to_record_and_field() {
    let mut grid = Grid::new(3);
    grid.edit(cell(1, 1), "AAA");
    grid.select(cell(1, 1), Select::Replace);
    grid.sort_by_column(1);
    assert_eq!(grid.cursor(), cell(0, 1));
    assert_eq!(grid.text(cell(0, 1)), "AAA");
    grid.move_column(1, 3);
    assert_eq!(grid.cursor(), cell(0, 3));
    assert_eq!(grid.sort_order(), Some((3, false)));
    grid.sort_by_column(3);
    assert_eq!(grid.sort_order(), Some((3, true)));
    assert_eq!(grid.text(cell(2, 3)), "AAA");
    assert_eq!(grid.text(cell(2, 0)), "track-000002.flac");
}

#[test]
fn restoring_original_value_releases_sparse_edit() {
    let mut grid = Grid::new(50_000);
    assert!(grid.row_order.is_none() && grid.edits.is_empty());
    grid.edit(cell(49_999, 1), "Edited");
    grid.edit(cell(49_999, 1), "Track 050000");
    assert!(grid.edits.is_empty());
}

#[test]
fn extending_rows_keeps_the_whole_width() {
    let mut grid = Grid::new(8);
    grid.select(cell(3, 5), Select::Replace);
    grid.select_row_at(grid.cursor(), Select::Extend);
    grid.navigate(Move::Down, Select::Extend);
    assert!(grid.is_selected(cell(3, 0)));
    assert!(grid.is_selected(cell(4, 14)));
    assert!(!grid.is_selected(cell(5, 5)));
}

#[test]
fn row_shortcut_expands_an_existing_multi_row_range() {
    let mut grid = Grid::new(8);
    grid.select(cell(4, 4), Select::Replace);
    grid.select(cell(2, 2), Select::Extend);
    grid.select_row_at(grid.cursor(), Select::Extend);
    assert_eq!(
        grid.active_range().bounds(grid.rows()),
        (cell(2, 0), cell(4, 14))
    );
    assert_eq!(grid.fill_down(), 30);
    assert_eq!(grid.text(cell(4, 0)), "track-000003.flac");
}

#[test]
fn extending_columns_uses_the_current_row_extent() {
    let mut grid = Grid::new(8);
    grid.select(cell(3, 5), Select::Replace);
    grid.select_column_at(grid.cursor(), Select::Extend);
    grid.navigate(Move::Left, Select::Extend);
    assert_eq!(
        grid.active_range().bounds(grid.rows()),
        (cell(0, 4), cell(7, 5))
    );
    assert_eq!(grid.active_range().bounds(20), (cell(0, 4), cell(19, 5)));
    assert!(grid.is_selected(cell(7, 4)));
    assert!(!grid.is_selected(cell(8, 4)));
    assert!(!grid.is_selected(cell(7, 3)));
}

#[test]
fn data_edge_moves_keep_the_other_axis() {
    let mut grid = Grid::new(8);
    grid.select(cell(3, 5), Select::Replace);
    grid.navigate(Move::Bottom, Select::Replace);
    assert_eq!(grid.cursor(), cell(7, 5));
    grid.navigate(Move::Top, Select::Extend);
    assert_eq!(
        grid.active_range().bounds(grid.rows()),
        (cell(0, 5), cell(7, 5))
    );
    assert!(!grid.is_selected(cell(3, 4)));
}
