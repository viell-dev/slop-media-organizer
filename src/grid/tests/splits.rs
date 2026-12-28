//! Texts that are split into names and what is between them.

use super::*;

const SPLIT: &str = "␟Nora Vale␟ feat. ␟Tom Reed␟";
const TEXT: &str = "Nora Vale feat. Tom Reed";

/// A title, and an artist that can be split.
struct Songs(Vec<[&'static str; 2]>);

impl Source for Songs {
    fn records(&self) -> u32 {
        u32::try_from(self.0.len()).unwrap()
    }

    fn fields(&self) -> usize {
        2
    }

    fn title(&self, _: FieldId) -> Cow<'_, str> {
        "".into()
    }

    fn text(&self, record: RecordId, field: FieldId) -> Cow<'_, str> {
        self.0[record.0 as usize][field.0].into()
    }

    fn has_splits(&self, field: FieldId) -> bool {
        field == FieldId(1)
    }

    fn tag_field(&self, _: FieldId) -> bool {
        true
    }
}

/// Four songs, of which the first and the last one have a split artist.
fn songs() -> Grid {
    Grid::new(Box::new(Songs(vec![
        ["One", SPLIT],
        ["Two", "Kim"],
        ["␟A␟ & ␟B␟", ""],
        ["Four", "␟A␟ & ␟B␟"],
    ])))
}

/// What the artists are, with their splits.
fn artists(grid: &Grid) -> Vec<String> {
    let cells = (0..grid.rows()).map(|row| grid.cell(at(row, 1)));
    cells.map(|cell| grid.carried(cell).into_owned()).collect()
}

fn select(grid: &mut Grid, from: Position, to: Position) {
    grid.select(from, Select::Replace);
    grid.select(to, Select::Extend);
}

/// Why a command left out cells, after the number it changed.
fn refusal(grid: &mut Grid, command: impl FnOnce(&mut Grid) -> usize) -> (usize, String) {
    let (changed, refusal) = grid.refusals(command);
    (changed, refusal.unwrap_or_default().into_owned())
}

#[test]
fn a_split_cell_shows_its_text() {
    let mut grid = songs();
    assert_eq!(column(&grid, 1), [TEXT, "Kim", "", "A & B"]);
    let cell = grid.cell(at(0, 1));
    assert_eq!(grid.split(cell).unwrap(), SPLIT);
    assert_eq!(grid.split(grid.cell(at(1, 1))), None);
    // A title only looks like one.
    let title = grid.cell(at(2, 0));
    assert_eq!(grid.split(title), None);
    assert_eq!(grid.value(title), "␟A␟ & ␟B␟");
    grid.sort_by_column(1, false);
    assert_eq!(column(&grid, 1), ["", "A & B", "Kim", TEXT]);
}

#[test]
fn a_split_stays_until_it_is_cleared_or_another_one_comes() {
    let mut grid = songs();
    let cell = grid.cell(at(0, 1));
    assert!(!grid.edit(cell, "Someone"), "typed text is refused");
    assert_eq!(grid.entered(cell, "Someone"), None);
    assert!(!grid.edit(cell, "") && grid.entered(cell, "").is_none());
    assert!(grid.edit(cell, TEXT), "it has this text");
    assert!(grid.changes().next().is_none());

    grid.select_column_at(at(0, 1), Select::Replace);
    let filled = refusal(&mut grid, |grid| grid.fill("X"));
    assert_eq!(filled, (2, "2 split cells were skipped".into()));
    assert_eq!(artists(&grid), [SPLIT, "X", "X", "␟A␟ & ␟B␟"]);
    grid.undo();
    let one = refusal(&mut grid, |grid| {
        grid.edit_selected_rows(|_, record, values| {
            if record.0 < 2 {
                values.insert(FieldId(1), "Y".into());
            }
        })
    });
    assert_eq!(one, (1, "A split cell was skipped".into()));
    grid.undo();

    let cleared = refusal(&mut grid, Grid::clear_visible_tags);
    assert_eq!(cleared, (7, String::new()));
    assert_eq!(artists(&grid), ["", "", "", ""]);
    assert!(grid.edit(cell, "Someone"), "the split is gone");
    grid.undo();
    grid.undo();
    assert_eq!(artists(&grid), [SPLIT, "Kim", "", "␟A␟ & ␟B␟"]);
    assert_eq!(grid.pending_edits(), 0);
}

/// Empty cells are other text too, unless the user clears cells.
#[test]
fn blank_cells_do_not_take_a_split_away() {
    let mut grid = songs();
    let skipped = || "A split cell was skipped".to_owned();
    grid.select(at(0, 0), Select::Replace);
    let pasted = refusal(&mut grid, |grid| grid.paste("New\t\n").unwrap());
    assert_eq!(pasted, (1, skipped()));
    assert_eq!(artists(&grid)[0], SPLIT);
    assert_eq!(grid.text(at(0, 0)), "New");

    select(&mut grid, at(2, 1), at(3, 1));
    let filled = refusal(&mut grid, Grid::fill_down);
    assert_eq!(filled, (0, skipped()));
    assert_eq!(artists(&grid)[3], "␟A␟ & ␟B␟");
    grid.select(at(3, 1), Select::Replace);
    let filled = refusal(&mut grid, |grid| grid.fill(""));
    assert_eq!(filled, (0, skipped()));

    let clears: [fn(&mut Grid) -> usize; 2] = [Grid::clear_selected, Grid::clear_active_range];
    for clear in clears {
        assert_eq!(refusal(&mut grid, clear), (1, String::new()));
        assert_eq!(artists(&grid)[3], "");
        grid.undo();
        assert_eq!(artists(&grid)[3], "␟A␟ & ␟B␟");
    }
}

#[test]
fn a_split_goes_along_with_its_text() {
    let mut grid = songs();
    select(&mut grid, at(0, 1), at(3, 1));
    assert_eq!(grid.fill_down(), 3);
    assert_eq!(artists(&grid), [SPLIT; 4]);
    grid.undo();

    // Other programs get the text alone.
    select(&mut grid, at(0, 0), at(1, 1));
    assert_eq!(grid.copy().unwrap(), format!("One\t{TEXT}\nTwo\tKim\n"));
    let copied = grid.copy_splits().unwrap().unwrap();
    assert_eq!(copied, format!("One\t{SPLIT}\nTwo\tKim\n"));
    grid.select(at(2, 0), Select::Replace);
    let pasted = refusal(&mut grid, |grid| grid.paste(&copied).unwrap());
    assert_eq!(pasted, (3, "A split cell was skipped".into()));
    assert_eq!(artists(&grid), [SPLIT, "Kim", SPLIT, "␟A␟ & ␟B␟"]);
    grid.select(at(1, 0), Select::Replace);
    assert_eq!(grid.copy_splits().unwrap(), None, "there is none");

    // Other tags have no splits.
    grid.select(at(0, 0), Select::Replace);
    grid.paste(SPLIT).unwrap();
    assert_eq!(grid.text(at(0, 0)), TEXT);
    // The same text gets the split.
    let cell = grid.cell(at(1, 1));
    grid.resplit([(cell, TEXT.to_owned())]);
    grid.select(at(1, 1), Select::Replace);
    assert_eq!(grid.paste(SPLIT).unwrap(), 1);
    assert_eq!(artists(&grid)[1], SPLIT);
}

#[test]
fn each_name_changes_on_its_own() {
    let mut grid = songs();
    grid.select(at(0, 1), Select::Replace);
    grid.convert_case(LetterCase::Upper);
    assert_eq!(artists(&grid)[0], "␟NORA VALE␟ FEAT. ␟TOM REED␟");
    grid.undo();
    for (find, replacement, regex, expected) in [
        ("feat.", "with", false, "␟Nora Vale␟ with ␟Tom Reed␟"),
        ("o", "0", false, "␟N0ra Vale␟ feat. ␟T0m Reed␟"),
        // A match is within one part.
        ("Vale feat", "X", false, SPLIT),
        ("^", "X", true, "X␟XNora Vale␟X feat. ␟XTom Reed␟X"),
        // There is no name without a text.
        ("Tom Reed", "", false, SPLIT),
    ] {
        let replaced = refusal(&mut grid, |grid| {
            grid.replace(find, replacement, regex, true, false).unwrap()
        });
        assert_eq!(artists(&grid)[0], expected, "{find}");
        let skipped = replacement.is_empty();
        assert_eq!(!replaced.1.is_empty(), skipped, "{find}");
        if expected != SPLIT {
            grid.undo();
        }
    }
}

#[test]
fn cells_are_split_and_put_together_again() {
    let mut grid = songs();
    let cell = |grid: &Grid, row| grid.cell(at(row, 1));
    let first = cell(&grid, 0);
    assert_eq!(grid.resplit([(first, TEXT.to_owned())]), 1);
    assert_eq!(grid.text(at(0, 1)), TEXT);
    assert_eq!(grid.split(first), None);
    assert!(grid.is_pending(first), "the text is the same");
    assert!(grid.edit(first, "Someone"));
    grid.undo();
    grid.undo();
    assert_eq!(grid.split(first).unwrap(), SPLIT);

    grid.select_column_at(at(0, 1), Select::Replace);
    let changed = grid.resplit_selected(|grid, cell| {
        let text = grid.value(cell);
        (grid.split(cell).is_none() && !text.is_empty()).then(|| format!("␟{text}␟ live"))
    });
    assert_eq!(changed, 1);
    assert_eq!(artists(&grid), [SPLIT, "␟Kim␟ live", "", "␟A␟ & ␟B␟"]);
}

#[test]
fn one_text_goes_into_several_cells_and_takes_the_place_of_splits() {
    let mut grid = songs();
    let cells: Vec<_> = (0..4).map(|row| grid.cell(at(row, 1))).collect();
    assert_eq!(grid.spread(&cells, "Kim"), 3, "one of them has it already");
    assert_eq!(artists(&grid), ["Kim"; 4]);
    assert_eq!(grid.spread(&cells[1..], SPLIT), 3);
    assert_eq!(artists(&grid), ["Kim", SPLIT, SPLIT, SPLIT]);
    // The same text without the split is another one.
    assert_eq!(grid.spread(&cells[1..2], TEXT), 1);
    assert_eq!(artists(&grid)[1], TEXT);
    assert_eq!(grid.empty(&cells), 4);
    assert_eq!(artists(&grid), [""; 4]);
    // Each of them is one step.
    for _ in 0..4 {
        grid.undo();
    }
    assert_eq!(artists(&grid), [SPLIT, "Kim", "", "␟A␟ & ␟B␟"]);
}
