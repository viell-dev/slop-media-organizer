use super::*;

struct Songs {
    count: u32,
    branches: Vec<Branch>,
}

impl Source for Songs {
    fn records(&self) -> u32 {
        self.count
    }

    fn fields(&self) -> usize {
        2
    }

    fn title(&self, field: FieldId) -> Cow<'_, str> {
        ["Title", "Artist"][field.0].into()
    }

    fn text(&self, record: RecordId, field: FieldId) -> Cow<'_, str> {
        if field == FieldId(1) {
            return "Kim".into();
        }
        record.0.to_string().into()
    }

    fn branches(&self) -> &[Branch] {
        &self.branches
    }

    fn subdued(&self, record: RecordId, field: FieldId) -> bool {
        record == RecordId(4) && field == FieldId(1)
    }

    fn inherited(&self, record: RecordId, field: FieldId) -> Option<Cow<'_, str>> {
        let is_song = [0, 3, 4].contains(&record.0);
        (is_song && field == FieldId(1)).then(|| "Kim".into())
    }

    fn editable(&self, _cell: CellId) -> bool {
        true
    }
}

fn songs() -> Songs {
    Songs {
        count: 6,
        branches: vec![
            Branch {
                key: 900,
                parent: RecordId(5),
                children: vec![(RecordId(3), 101)],
            },
            Branch {
                key: 800,
                parent: RecordId(2),
                children: vec![(RecordId(4), 1), (RecordId(0), 4)],
            },
        ],
    }
}

fn labels(grid: &Grid) -> Vec<String> {
    (0..grid.rows()).map(|row| grid.row_label(row)).collect()
}

#[test]
fn the_sort_moves_parents_and_preserves_playback_order_and_song_numbers() {
    let mut grid = Grid::with_row_selection(Box::new(songs()));
    assert_eq!(grid.cursor_record(), Some(RecordId(1)));
    assert_eq!(column(&grid, 0), ["1", "2", "5"]);
    assert_eq!(grid.largest_child_number(), 101);
    assert_eq!(grid.visible_row(RecordId(0)), None);
    assert_eq!(grid.visible_row(RecordId(5)), Some(2));
    assert_eq!(grid.is_expanded(RecordId(1)), None);
    assert_eq!(grid.is_expanded(RecordId(2)), Some(false));
    assert!(grid.set_expanded(RecordId(2), true));
    assert!(!grid.set_expanded(RecordId(2), true));
    assert_eq!(labels(&grid), ["1", "2", "2.1", "2.4", "3"]);
    assert_eq!(column(&grid, 0), ["1", "2", "4", "0", "5"]);
    grid.select(at(3, 0), Select::Replace);
    grid.set_sorting([(FieldId(0), true)]);
    assert!(grid.set_all_expanded(true));
    assert_eq!(column(&grid, 0), ["5", "3", "2", "4", "0", "1"]);
    assert_eq!(labels(&grid), ["1", "1.101", "2", "2.1", "2.4", "3"]);
    assert_eq!(grid.cursor(), Some(at(4, 0)));
    grid.set_sorting([]);
    assert_eq!(grid.cursor(), Some(at(3, 0)));
    assert_eq!(grid.selected_records(), [RecordId(0)]);
    assert!(grid.set_all_expanded(false));
    assert_eq!(grid.selected_records(), [RecordId(2)]);
    assert_eq!(grid.cursor(), Some(at(1, 0)));
}

#[test]
fn row_gestures_never_bring_back_a_hidden_selection() {
    let mut grid = Grid::with_row_selection(Box::new(songs()));
    grid.select_all();
    assert_eq!(grid.selected_records(), [1, 2, 5].map(RecordId));
    grid.set_expanded(RecordId(2), true);
    assert_eq!(grid.touched_rows(), [0, 1, 4]);
    grid.select(at(2, 1), Select::Replace);
    grid.select(at(0, 1), Select::Add);
    grid.move_focus(Move::Down);
    grid.move_focus(Move::Down);
    grid.set_expanded(RecordId(2), false);
    assert_eq!(grid.cursor(), Some(at(1, 1)));
    assert_eq!(grid.selected_records(), [RecordId(1)]);
    grid.navigate(Move::Down, Select::Extend);
    assert_eq!(grid.selected_records(), [1, 2, 5].map(RecordId));
    grid.select_records([0, 4, 5, 6].map(RecordId), Some(RecordId(5)));
    assert_eq!(grid.selected_records(), [RecordId(5)]);
    grid.navigate(Move::Up, Select::Replace);
    assert_eq!(grid.cursor_record(), Some(RecordId(2)));
}

#[test]
fn cell_groups_keep_their_records_and_hidden_edits_still_undo() {
    let mut grid = Grid::new(Box::new(songs()));
    grid.select(at(1, 0), Select::Replace);
    grid.select(at(2, 0), Select::Extend);
    grid.set_expanded(RecordId(2), true);
    assert_eq!(grid.touched_rows(), [1, 4]);
    assert_eq!(grid.cursor(), Some(at(4, 0)));
    grid.select(at(2, 1), Select::Add);
    let song = grid.cell(at(2, 1));
    assert!(grid.subdued(song));
    assert!(grid.edit(song, "Sam"));
    assert!(!grid.subdued(song));
    grid.set_all_expanded(false);
    assert_eq!(grid.position(song), None);
    assert_eq!(grid.row_of(song.record), 1);
    assert_eq!(grid.unseen_changes().count(), 1);
    assert_eq!(grid.cursor(), Some(at(1, 1)));
    assert_eq!(grid.touched_rows(), [1, 2]);
    assert!(!grid.is_selected(at(1, 1)));
    assert_eq!(grid.undo(), 1);
    assert!(grid.subdued(song));
    grid.select_all();
    assert_eq!(grid.copy().unwrap(), "1\tKim\n2\tKim\n5\tKim\n");
    grid.set_all_expanded(true);
    grid.select_column_at(at(2, 0), Select::Replace);
    assert_eq!(grid.copy().unwrap(), "1\n2\n4\n0\n5\n3\n");
    grid.select(at(3, 1), Select::Replace);
    grid.set_all_expanded(false);
    assert_eq!(
        grid.selected_ranges().collect::<Vec<_>>(),
        [(at(1, 1), at(1, 1))]
    );
}

#[test]
fn a_song_without_a_value_shows_the_pending_one_of_its_recording() {
    let mut grid = Grid::new(Box::new(songs()));
    grid.set_all_expanded(true);
    let cell = |record, field| CellId {
        record: RecordId(record),
        field: FieldId(field),
    };
    let artist = |grid: &Grid, record| grid.value(cell(record, 1)).into_owned();
    // It has the value of the recording, so there is nothing to clear.
    assert!(grid.edit(cell(4, 1), ""));
    assert_eq!((grid.pending_edits(), grid.undo()), (0, 0));
    assert!(grid.edit(cell(2, 1), "Sam"));
    assert_eq!([4, 0].map(|song| artist(&grid, song)), ["Sam", "Kim"]);
    assert!(grid.subdued(cell(4, 1)) && !grid.is_pending(cell(4, 1)));
    // Without its own value, the other one has that as well.
    assert!(grid.edit(cell(0, 1), ""));
    assert_eq!(artist(&grid, 0), "Sam");
    assert!(grid.subdued(cell(0, 1)) && grid.is_pending(cell(0, 1)));
    assert!(grid.edit(cell(2, 1), ""));
    assert_eq!([2, 4, 0].map(|song| artist(&grid, song)), ["", "", ""]);
    assert_eq!((grid.undo(), grid.undo(), grid.undo()), (1, 1, 1));
    assert_eq!([2, 4, 0].map(|song| artist(&grid, song)), ["Kim"; 3]);
    // Other fields are never those of the recording.
    assert!(grid.edit(cell(4, 0), ""));
    assert_eq!(grid.value(cell(4, 0)), "");
    assert!(!grid.subdued(cell(4, 0)));
}

#[test]
fn moving_a_song_moves_the_recording_as_a_unit() {
    let mut grid = Grid::new(Box::new(songs()));
    grid.set_expanded(RecordId(2), true);
    grid.select(at(3, 1), Select::Replace);
    assert!(grid.move_rows(To::Later));
    assert_eq!(column(&grid, 0), ["1", "5", "2", "4", "0"]);
    assert_eq!(grid.cursor(), Some(at(4, 1)));
    grid.set_all_expanded(true);
    assert!(grid.move_rows(To::Gap(0)));
    assert_eq!(column(&grid, 0), ["2", "4", "0", "1", "5", "3"]);
    assert_eq!(grid.cursor(), Some(at(2, 1)));
}

#[test]
fn expansion_uses_stable_keys_even_through_an_empty_filter_and_growth() {
    let mut original = Grid::with_row_selection(Box::new(songs()));
    original.set_expanded(RecordId(2), true);
    let mut empty = Grid::with_row_selection(Box::new(Songs {
        count: 0,
        branches: vec![],
    }));
    empty.restore_expansion(&original);
    let mut grid = Grid::with_row_selection(Box::new(Songs {
        count: 2,
        branches: vec![Branch {
            key: 800,
            parent: RecordId(0),
            children: vec![(RecordId(1), 4)],
        }],
    }));
    grid.restore_expansion(&empty);
    assert_eq!(grid.expanded().collect::<Vec<_>>(), [RecordId(0)]);
    assert_eq!(labels(&grid), ["1", "1.4"]);
    empty.extend_source::<Songs, _>(|source| *source = songs());
    assert_eq!(empty.cursor_record(), Some(RecordId(1)));
    assert_eq!(labels(&empty), ["1", "2", "2.1", "2.4", "3"]);
    empty.update_source::<Songs, _>(|source| source.branches.clear());
    empty.refresh_branches();
    assert!(!empty.has_branches());
    assert_eq!(column(&empty, 0), ["0", "1", "2", "3", "4", "5"]);
    assert_eq!(empty.cursor(), Some(at(1, 0)));
}

#[test]
fn the_row_limit_counts_only_open_children() {
    let mut source = songs();
    source.count = MAX_ROWS + 1;
    let mut grid = Grid::new(Box::new(source));
    assert_eq!(grid.rows(), MAX_ROWS - 2);
    assert!(grid.set_expanded(RecordId(2), true));
    assert_eq!(grid.rows(), MAX_ROWS);
    assert!(!grid.set_expanded(RecordId(5), true));
    assert!(!grid.set_all_expanded(true));
    assert_eq!(grid.expanded().collect::<Vec<_>>(), [RecordId(2)]);
}
