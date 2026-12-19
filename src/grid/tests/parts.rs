//! A column that shows a part of another one's value.

use std::borrow::Cow;

use crate::{
    grid::{CellId, FieldId, Grid, Part, Position, RecordId, Select, Source},
    tags::date,
};

const DATE: FieldId = FieldId(0);
const MONTH: FieldId = FieldId(1);

/// Records with a date, and a field with its month.
struct Dates(&'static [&'static str]);

impl Source for Dates {
    fn records(&self) -> u32 {
        u32::try_from(self.0.len()).unwrap()
    }

    fn fields(&self) -> usize {
        2
    }

    fn title(&self, _: FieldId) -> Cow<'_, str> {
        "".into()
    }

    fn tag_field(&self, _: FieldId) -> bool {
        true
    }

    fn text(&self, record: RecordId, field: FieldId) -> Cow<'_, str> {
        let date = self.0[record.0 as usize];
        match field {
            DATE => date,
            _ => date::month(date).unwrap_or_default(),
        }
        .into()
    }

    fn part(&self, field: FieldId) -> Option<Part> {
        (field == MONTH).then_some(Part {
            whole: DATE,
            read: date::month,
            write: date::with_month,
        })
    }

    fn invalid_reason(&self, cell: CellId, text: &str) -> Option<&'static str> {
        assert_eq!(cell.field, DATE, "the whole value decides");
        text.contains("-02-31").then_some("No such day")
    }
}

const fn cell(record: u32, field: FieldId) -> CellId {
    CellId {
        record: RecordId(record),
        field,
    }
}

const fn at(row: u32, field: FieldId) -> Position {
    Position {
        row,
        column: field.0,
    }
}

fn grid(dates: &'static [&'static str]) -> Grid {
    Grid::new(Box::new(Dates(dates)))
}

/// The date and the month of each record.
fn values(grid: &Grid) -> Vec<(String, String)> {
    let records = 0..grid.rows();
    let value = |record, field| grid.value(cell(record, field)).into_owned();
    records
        .map(|record| (value(record, DATE), value(record, MONTH)))
        .collect()
}

fn pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    let pairs = pairs.iter();
    pairs
        .map(|&(date, month)| (date.to_owned(), month.to_owned()))
        .collect()
}

#[test]
fn a_part_and_its_whole_share_one_edit() {
    let mut grid = grid(&["2004-06-05"]);
    assert!(grid.edit(cell(0, MONTH), "9"));
    assert_eq!(values(&grid), pairs(&[("2004-09-05", "09")]));
    let changes: Vec<_> = grid.changes().collect();
    assert_eq!(changes, [(cell(0, DATE), "2004-09-05")]);
    assert!(grid.is_pending(cell(0, DATE)) && grid.is_pending(cell(0, MONTH)));

    assert!(grid.edit(cell(0, DATE), "2005-06-07"));
    assert_eq!(values(&grid), pairs(&[("2005-06-07", "06")]));
    assert!(!grid.is_pending(cell(0, MONTH)), "the month is as stored");

    assert_eq!(grid.undo(), 1);
    assert_eq!(values(&grid), pairs(&[("2004-09-05", "09")]));
    assert_eq!(grid.undo(), 1);
    assert_eq!(values(&grid), pairs(&[("2004-06-05", "06")]));
    assert_eq!(grid.pending_edits(), 0);
    assert_eq!((grid.redo(), grid.redo()), (1, 1));
    assert_eq!(values(&grid), pairs(&[("2005-06-07", "06")]));
}

#[test]
fn a_month_needs_a_year_and_stays_below_a_day() {
    let mut grid = grid(&["2004", "2004-06", "2004-06-05", "", "May 2004"]);
    let editable = |grid: &Grid| [0, 1, 2, 3, 4].map(|record| grid.editable(cell(record, MONTH)));
    assert_eq!(editable(&grid), [true, true, true, false, false]);

    assert!(grid.edit(cell(0, MONTH), "09"));
    assert!(grid.edit(cell(1, MONTH), ""));
    for text in ["", "June", "07-05"] {
        let (accepted, reason) = grid.refusals(|grid| grid.edit(cell(2, MONTH), text));
        assert!(!accepted && reason.is_some(), "{text}");
    }
    assert!(!grid.edit(cell(3, MONTH), "6") && !grid.edit(cell(4, MONTH), "6"));
    assert!(grid.no_place(cell(3, MONTH)).unwrap().contains("year"));
    assert_eq!(grid.no_place(cell(2, MONTH)), None);
    assert_eq!(grid.no_place(cell(3, DATE)), None);
    let expected = [
        ("2004-09", "09"),
        ("2004", ""),
        ("2004-06-05", "06"),
        ("", ""),
        ("May 2004", ""),
    ];
    assert_eq!(values(&grid), pairs(&expected));

    // The place for a month comes and goes with the pending date.
    assert!(grid.edit(cell(3, DATE), "2004"));
    assert!(grid.edit(cell(2, DATE), "summer"));
    assert_eq!(editable(&grid), [true, true, false, true, false]);
}

#[test]
fn an_impossible_day_is_shown_in_both_until_corrected() {
    let mut grid = grid(&["2004-01-31", "2004-02-31"]);
    assert!(grid.edit(cell(0, MONTH), "2"));
    assert_eq!(values(&grid)[0], pairs(&[("2004-02-31", "02")])[0]);
    for field in [DATE, MONTH] {
        assert_eq!(grid.invalid_reason(cell(0, field)), Some("No such day"));
        assert_eq!(grid.invalid_reason(cell(1, field)), None, "as stored");
    }
    assert!(grid.edit(cell(0, MONTH), "3"));
    for field in [DATE, MONTH] {
        assert_eq!(grid.invalid_reason(cell(0, field)), None);
    }
}

#[test]
fn filling_months_keeps_years_and_days() {
    const DATES: &[&str] = &["2004-06-05", "1999", "", "2001-09"];
    let mut grid = grid(DATES);
    grid.select_column_at(at(0, MONTH), Select::Replace);
    assert_eq!(grid.fill("9"), 2, "one has this month and one no year");
    let expected = [
        ("2004-09-05", "09"),
        ("1999-09", "09"),
        ("", ""),
        ("2001-09", "09"),
    ];
    assert_eq!(values(&grid), pairs(&expected));
    assert_eq!(grid.undo(), 2);
    assert_eq!(values(&grid), values(&self::grid(DATES)));

    grid.select(at(0, MONTH), Select::Replace);
    assert_eq!(grid.fill_down(), 2);
    assert_eq!(grid.value(cell(1, DATE)), "1999-06");
    assert_eq!(grid.number(7, 1), 3);
    assert_eq!(grid.value(cell(3, DATE)), "2001-09");
    assert_eq!(grid.value(cell(0, DATE)), "2004-07-05");
}

#[test]
fn one_command_can_change_both() {
    const DATES: &[&str] = &["2004-06-05", "1999"];
    let mut grid = grid(DATES);
    grid.select(at(0, DATE), Select::Replace);
    assert_eq!(grid.paste("2001-02-03\t04\n2002\t05").unwrap(), 4);
    let pasted = pairs(&[("2001-04-03", "04"), ("2002-05", "05")]);
    assert_eq!(values(&grid), pasted);
    assert_eq!(grid.pending_edits(), 2);

    grid.undo();
    assert_eq!(grid.pending_edits(), 0);
    assert_eq!(values(&grid), values(&self::grid(DATES)));
    grid.redo();
    assert_eq!(values(&grid), pasted);
    grid.undo();
    assert_eq!(grid.pending_edits(), 0);

    // With both in scope, a replacement applies to the whole value once.
    assert_eq!(grid.replace("6", "16", false, true, true).unwrap(), 1);
    assert_eq!(values(&grid)[0], pairs(&[("2004-016-05", "")])[0]);
    grid.undo();
    grid.select(at(0, MONTH), Select::Replace);
    assert_eq!(grid.replace("06", "11", false, true, false).unwrap(), 1);
    assert_eq!(values(&grid)[0], pairs(&[("2004-11-05", "11")])[0]);
}

#[test]
fn clearing_and_the_form_treat_the_part_as_a_tag() {
    let mut grid = grid(&["2004-06-05", "2004-06"]);
    grid.select_column_at(at(0, MONTH), Select::Replace);
    assert_eq!(grid.apply_form_field(MONTH, "12"), 2);
    let expected = pairs(&[("2004-12-05", "12"), ("2004-12", "12")]);
    assert_eq!(values(&grid), expected);
    let (changed, reason) = grid.refusals(|grid| grid.apply_form_field(MONTH, ""));
    assert_eq!(changed, 1, "one has a day");
    assert!(reason.unwrap().contains("day"));
    assert_eq!(grid.refusals(Grid::undo), (1, None));
    assert_eq!(grid.refusals(Grid::redo), (1, None));
    assert_eq!(values(&grid)[1], pairs(&[("2004", "")])[0]);

    assert_eq!(grid.clear_visible_tags(), 2);
    assert_eq!(values(&grid), pairs(&[("", ""), ("", "")]));
}

#[test]
fn a_command_for_both_sets_the_whole_in_any_order() {
    for columns in [[DATE, MONTH], [MONTH, DATE]] {
        let order = || columns.map(|field| (field, true));
        let mut grid = grid(&["2004-06-05", "2005-07"]);
        grid.set_column_layout(order());
        grid.select_all();
        // Each text would be refused as a month, or would end up in the date as one.
        for text in ["", "2003", "11"] {
            assert_eq!(grid.refusals(|grid| grid.fill(text)), (2, None), "{text}");
            assert_eq!(values(&grid), pairs(&[(text, ""), (text, "")]));
        }
        while grid.undo() > 0 {}
        assert_eq!(grid.refusals(Grid::clear_active_range), (2, None));
        assert_eq!(values(&grid), pairs(&[("", ""), ("", "")]));
        while grid.undo() > 0 {}
        assert_eq!(grid.refusals(Grid::fill_down), (1, None));
        assert_eq!(values(&grid), pairs(&[("2004-06-05", "06"); 2]));
        while grid.undo() > 0 {}

        // A sheet can have the year and the month apart.
        let sheet = if columns[0] == DATE {
            "2001\t2\n2002\t3"
        } else {
            "2\t2001\n3\t2002"
        };
        grid.select(Position { row: 0, column: 0 }, Select::Replace);
        assert_eq!(grid.paste(sheet).unwrap(), 4);
        assert_eq!(
            values(&grid),
            pairs(&[("2001-02", "02"), ("2002-03", "03")])
        );
    }
}

#[test]
fn a_sort_by_months_follows_edits_of_dates() {
    let mut grid = grid(&["2004-06", "1999-02", "2001-11"]);
    grid.sort_by_column(MONTH.0, false);
    let order = |grid: &Grid| [0, 1, 2].map(|row| grid.record_at(row).unwrap().0);
    assert_eq!(order(&grid), [1, 0, 2]);
    assert!(!grid.is_stale());
    grid.edit(cell(2, DATE), "2001-01");
    assert!(grid.is_stale());
    grid.resort();
    assert_eq!(order(&grid), [2, 1, 0]);
}

#[test]
fn saving_settles_both() {
    let mut grid = grid(&["2004-06"]);
    grid.edit(cell(0, MONTH), "7");
    grid.update_source(|dates: &mut Dates| dates.0 = &["2004-07"]);
    grid.mark_saved(RecordId(0));
    assert_eq!(grid.pending_edits(), 0);
    assert!(!grid.is_pending(cell(0, MONTH)));
    assert_eq!(values(&grid), pairs(&[("2004-07", "07")]));
    assert_eq!(grid.undo(), 0);
}
