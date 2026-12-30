//! Columns that show a part of a value, of another column or their own.

use std::borrow::Cow;

use crate::{
    grid::{CellId, FieldId, Grid, Part, Position, RecordId, Select, Source},
    tags::{DatePart, replace_date, shown_date},
};

const DATE: FieldId = FieldId(0);
const MONTH: FieldId = FieldId(1);
const DAY: FieldId = FieldId(2);

/// Records with a date, and fields with its month and its day.
struct Dates(&'static [&'static str]);

impl Source for Dates {
    fn records(&self) -> u32 {
        u32::try_from(self.0.len()).unwrap()
    }

    fn fields(&self) -> usize {
        3
    }

    fn title(&self, _: FieldId) -> Cow<'_, str> {
        "".into()
    }

    fn tag_field(&self, _: FieldId) -> bool {
        true
    }

    fn text(&self, record: RecordId, field: FieldId) -> Cow<'_, str> {
        assert_eq!(field, DATE, "the parts are taken from the date");
        self.0[record.0 as usize].into()
    }

    fn part(&self, field: FieldId) -> Option<Part> {
        let part = match field {
            MONTH => DatePart::Month,
            DAY => DatePart::Day,
            _ => {
                return Some(Part {
                    whole: DATE,
                    read: |date| Some(shown_date(date)),
                    write: replace_date,
                });
            }
        };
        Some(Part {
            whole: DATE,
            read: part.read(),
            write: part.write(),
        })
    }

    /// The day is wanted only where a test shows it.
    fn shown_by_default(&self, field: FieldId) -> bool {
        field != DAY
    }

    fn invalid_reason<'a>(
        &'a self,
        cell: CellId,
        text: &'a str,
        _edits: &dyn Fn(FieldId) -> Option<&'a str>,
    ) -> Option<&'static str> {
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

/// What is to be saved for a record.
fn pending(grid: &Grid, record: u32) -> Option<&str> {
    let mut changes = grid.changes();
    let (cell, date) = changes.find(|(cell, _)| cell.record == RecordId(record))?;
    assert_eq!(cell.field, DATE, "the date has the edits of its parts");
    Some(date)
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
fn a_month_needs_a_date_with_a_place_for_it() {
    let mut grid = grid(&["2004", "2004-06", "2004-06-05", "", "May 2004"]);
    let editable = |grid: &Grid| [0, 1, 2, 3, 4].map(|record| grid.editable(cell(record, MONTH)));
    assert_eq!(editable(&grid), [true, true, true, true, false]);

    assert!(grid.edit(cell(0, MONTH), "09"));
    assert!(grid.edit(cell(1, MONTH), ""));
    for text in ["June", "07-05"] {
        let (accepted, reason) = grid.refusals(|grid| grid.edit(cell(2, MONTH), text));
        assert!(!accepted && reason.is_some(), "{text}");
    }
    assert!(grid.edit(cell(3, MONTH), "6"));
    assert!(!grid.edit(cell(4, MONTH), "6"));
    assert!(grid.no_place(cell(4, MONTH)).unwrap().contains("date"));
    assert_eq!(grid.no_place(cell(2, MONTH)), None);
    assert_eq!(grid.no_place(cell(4, DATE)), None);
    let expected = [
        ("2004-09", "09"),
        ("2004", ""),
        ("2004-06-05", "06"),
        ("", "06"),
        ("May 2004", ""),
    ];
    assert_eq!(values(&grid), pairs(&expected));
    assert_eq!(pending(&grid, 3), Some("XXXX-06"));

    // The place for a month comes and goes with the pending date.
    assert!(grid.edit(cell(4, DATE), "2004"));
    assert!(grid.edit(cell(2, DATE), "summer"));
    assert_eq!(editable(&grid), [true, true, false, true, true]);
}

#[test]
fn parts_come_and_go_in_any_order() {
    let mut grid = grid(&["", "2004-06-05"]);
    for (field, text, expected) in [
        (DAY, "5", Some("XXXX-XX-05")),
        (MONTH, "6", Some("XXXX-06-05")),
        (DAY, "", Some("XXXX-06")),
        (MONTH, "", None),
    ] {
        assert!(grid.edit(cell(0, field), text));
        assert_eq!(pending(&grid, 0), expected);
        assert_eq!(grid.value(cell(0, DATE)), "", "it has no year");
        assert!(!grid.is_pending(cell(0, DATE)));
    }
    while grid.undo() > 0 {}

    // A command for both parts, without the whole.
    grid.set_column_layout([(DAY, true), (MONTH, true), (DATE, false)]);
    grid.select_all();
    assert_eq!(grid.refusals(Grid::clear_active_range).1, None);
    assert_eq!([0, 1].map(|row| pending(&grid, row)), [None, Some("2004")]);
    grid.undo();
    assert_eq!(pending(&grid, 1), None);
    grid.select(Position { row: 0, column: 0 }, Select::Replace);
    grid.paste("7\t8\n9\t10").unwrap();
    let pasted = [0, 1].map(|row| pending(&grid, row));
    assert_eq!(pasted, [Some("XXXX-08-07"), Some("2004-10-09")]);
}

#[test]
fn a_date_shows_only_what_is_known_from_the_year_on() {
    const DATES: &[&str] = &["XXXX-05", "2004-XX-17", "2004-06", "May 2004"];
    let mut grid = grid(DATES);
    let expected = [
        ("", "05"),
        ("2004", ""),
        ("2004-06", "06"),
        ("May 2004", ""),
    ];
    assert_eq!(values(&grid), pairs(&expected));
    grid.sort_by_column(DATE.0, false);
    assert_eq!(
        grid.record_at(0),
        Some(RecordId(0)),
        "an empty date is first"
    );

    // A date that is entered takes the parts along which it did not show.
    for (text, expected) in [("2004", "2004-05"), ("2003", "2003"), ("", "")] {
        assert!(grid.edit(cell(0, DATE), text));
        assert_eq!(pending(&grid, 0), Some(expected));
    }
    assert!(grid.edit(cell(1, DATE), "2005-06"));
    assert_eq!(pending(&grid, 1), Some("2005-06-17"));
    let (accepted, reason) = grid.refusals(|grid| grid.edit(cell(2, DATE), "XXXX-06"));
    assert!(!accepted && reason.unwrap().contains("in its own column"));
    while grid.undo() > 0 {}

    assert!(grid.edit(cell(1, DATE), ""));
    assert_eq!(
        pending(&grid, 1),
        Some("XXXX-XX-17"),
        "the day is still known"
    );
    assert!(grid.is_pending(cell(1, DATE)) && !grid.is_pending(cell(1, DAY)));
}

#[test]
fn a_command_for_both_reaches_the_parts_that_a_date_does_not_show() {
    let both = |dates, columns: [FieldId; 3]| {
        let mut grid = grid(dates);
        grid.set_column_layout(columns.map(|field| (field, true)));
        grid.select_all();
        grid
    };
    for columns in [[DATE, MONTH, DAY], [DAY, MONTH, DATE]] {
        const DATES: &[&str] = &["XXXX-05", "2004-XX-17"];
        let clear: [fn(&mut Grid) -> usize; 3] = [
            |grid| grid.fill(""),
            Grid::clear_active_range,
            Grid::clear_visible_tags,
        ];
        for clear in clear {
            let mut grid = both(DATES, columns);
            assert_eq!(grid.refusals(clear), (3, None));
            assert_eq!([0, 1].map(|row| pending(&grid, row)), [Some(""); 2]);
            assert_eq!(grid.undo(), 3);
            assert_eq!(grid.pending_edits(), 0);
        }
        // Each row gets all that the first one shows, and loses what that does not have.
        let mut grid = both(&["2004-XX-17", "XXXX-05", "1999-06-05"], columns);
        assert_eq!(grid.refusals(Grid::fill_down).1, None);
        assert_eq!(
            [1, 2].map(|row| pending(&grid, row)),
            [Some("2004-XX-17"); 2]
        );
        // The month is not part of what the date shows, so it is searched as well.
        let mut grid = both(&["XXXX-06", "2004-06"], columns);
        assert_eq!(grid.replace("06", "07", false, true, false).unwrap(), 2);
        let replaced = [0, 1].map(|row| pending(&grid, row));
        assert_eq!(replaced, [Some("XXXX-07"), Some("2004-07")]);
    }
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
    assert_eq!(grid.fill("9"), 3, "one has this month");
    let expected = [
        ("2004-09-05", "09"),
        ("1999-09", "09"),
        ("", "09"),
        ("2001-09", "09"),
    ];
    assert_eq!(values(&grid), pairs(&expected));
    assert_eq!(grid.undo(), 3);
    assert_eq!(values(&grid), values(&self::grid(DATES)));

    grid.select(at(0, MONTH), Select::Replace);
    assert_eq!(grid.fill_down(), 3);
    assert_eq!(grid.value(cell(1, DATE)), "1999-06");
    assert_eq!(grid.number(7, 1), 4);
    assert_eq!(grid.value(cell(3, DATE)), "2001-10");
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
fn filling_and_clearing_treat_the_part_as_a_tag() {
    let mut grid = grid(&["2004-06 (reissue)", "2004-06"]);
    grid.select_column_at(at(0, MONTH), Select::Replace);
    assert_eq!(grid.fill("12"), 2);
    let expected = pairs(&[("2004-12 (reissue)", "12"), ("2004-12", "12")]);
    assert_eq!(values(&grid), expected);
    let (changed, reason) = grid.refusals(|grid| grid.fill(""));
    assert_eq!(changed, 1, "one has other text");
    assert!(reason.unwrap().starts_with("Other text follows"));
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
    assert!(!grid.stale);
    grid.edit(cell(2, DATE), "2001-01");
    assert!(grid.stale);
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

#[test]
fn one_date_goes_into_several_cells() {
    let mut grid = grid(&["2004-06-17", "", "May 2004", "2003"]);
    let cells: Vec<_> = (0..4).map(|row| cell(row, DATE)).collect();
    assert_eq!(grid.refusals(|grid| grid.spread(&cells, "2003")), (3, None));
    assert_eq!(grid.undo(), 3);
    let (changed, reason) = grid.refusals(|grid| grid.spread(&cells, "XXXX-06"));
    assert_eq!(changed, 0);
    assert!(reason.unwrap().contains("in its own column"));
}
