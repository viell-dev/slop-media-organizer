use std::borrow::Cow;

use gtk::{
    gdk::{Key, ModifierType as Mod},
    prelude::*,
    subclass::prelude::*,
};
use media_organizer::grid::{Branch, FieldId, Grid, RecordId, Source};

use super::{
    super::accessibility::{Navigation, cell_data},
    Widget, cell, click, input, key, wait_for,
};

struct Recordings(Vec<Branch>);

fn recordings() -> Box<dyn Source> {
    Box::new(Recordings(vec![
        Branch {
            parent: RecordId(2),
            key: 12,
            children: vec![(RecordId(3), 1), (RecordId(4), 4)],
        },
        Branch {
            parent: RecordId(6),
            key: 16,
            children: vec![(RecordId(7), 1), (RecordId(8), 2)],
        },
    ]))
}

impl Source for Recordings {
    fn records(&self) -> u32 {
        40
    }

    fn branches(&self) -> &[Branch] {
        &self.0
    }

    fn fields(&self) -> usize {
        5
    }

    fn width_sample(&self, field: FieldId) -> Option<&'static str> {
        (field == FieldId(4)).then_some("999")
    }

    fn title(&self, field: FieldId) -> Cow<'_, str> {
        ["Artist", "Title", "Album", "Length", "Track"][field.0].into()
    }

    fn text(&self, record: RecordId, field: FieldId) -> Cow<'_, str> {
        if field == FieldId(4) {
            return "999".into();
        }
        let rows = [
            ["Ada Fern", "Low Sun", "Offshore", "3:13"],
            ["Milo Reyes", "Crossing", "Lines", "4:09"],
            [
                "Various Artists",
                "Harbor Sessions",
                "Harbor Sessions",
                "16:12",
            ],
            [
                "Nora Vale and the Strings",
                "Tidewater",
                "Harbor Sessions",
                "4:11",
            ],
            ["Nora Vale", "Last Ferry", "Harbor Sessions", "3:51"],
            ["Ada Fern", "Aurora", "Offshore", "2:55"],
            ["Noor Day", "Live at the Mill", "Live at the Mill", "7:35"],
            ["Noor Day", "Riverbed", "Live at the Mill", "3:38"],
            ["Noor Day", "The Bridge", "Live at the Mill", "3:57"],
            ["Milo Reyes", "Night Walk", "Lines", "2:20"],
        ];
        rows.get(record.0 as usize)
            .map_or("…", |row| row[field.0])
            .into()
    }

    fn subdued(&self, record: RecordId, field: FieldId) -> bool {
        matches!(record.0, 3 | 4 | 7 | 8) && field == FieldId(2)
    }
}

pub(super) fn round_trip() {
    let canvas = Widget::new(Grid::with_row_selection(recordings()));
    let imp = canvas.imp();
    let scroll = canvas.scrolled();
    let window = gtk::Window::builder()
        .default_width(620)
        .default_height(218)
        .child(&scroll)
        .build();
    let paint = imp.track_paint();
    window.present();
    wait_for(|| paint.get().1 > 0);
    let gutter = imp.gutter();
    let h = imp.row_height();
    let y = h * 3 + h / 2;
    let arrow = gutter - 12;
    let closed = canvas.read_grid(Grid::rows);
    let parent = RecordId(2);
    assert_eq!(imp.tip_at(arrow, y, false).unwrap().0, "Expand (Right)");
    assert!(imp.arrow_at(gutter, y).is_none());
    assert!(imp.arrow_at(arrow, y - h).is_none());
    click(&canvas, 1, arrow, y);
    click(&canvas, 2, arrow, y);
    assert_eq!(canvas.read_grid(Grid::selected_count), 0);
    assert_eq!(canvas.read_grid(Grid::rows), closed + 2);
    assert_eq!(imp.measure_gutter(), gutter);
    assert!(canvas.editor().is_none());
    canvas.read_grid(|grid| {
        assert!(
            cell_data(grid, cell(2, 0))
                .label
                .contains("level 1, expanded")
        );
        assert!(
            cell_data(grid, cell(4, 2))
                .label
                .contains("row 3.4, Harbor Sessions, level 2, inherited")
        );
    });
    let row = imp.accessible_rows.borrow()[3].widget.clone();
    assert!(gtk::test_accessible_has_property(
        &row,
        gtk::AccessibleProperty::Level
    ));
    assert!(gtk::test_accessible_has_state(
        &row,
        gtk::AccessibleState::Expanded
    ));
    click(&canvas, 1, 10, y + h);
    assert_eq!(canvas.read_grid(Grid::selected_records), [RecordId(3)]);
    key(&canvas, Key::Left, Mod::empty());
    assert_eq!(canvas.read_grid(Grid::selected_records), [parent]);
    key(&canvas, Key::Left, Mod::empty());
    assert_eq!(canvas.read_grid(Grid::rows), closed);
    key(&canvas, Key::Right, Mod::empty());
    key(&canvas, Key::Down, Mod::empty());
    assert_eq!(canvas.read_grid(Grid::cursor_record), Some(RecordId(3)));
    canvas.activate_action("grid.collapse-all", None).unwrap();
    assert_eq!(canvas.read_grid(Grid::selected_records), [parent]);
    canvas.activate_action("grid.expand-all", None).unwrap();
    assert_eq!(canvas.read_grid(Grid::rows), closed + 4);
    let popup = input::right_click_row(&canvas, 2);
    popup.popdown();
    scrolling(&canvas, &scroll);
    canvas.set_grid(Grid::new(recordings()));
    cells(&canvas);
    canvas.set_grid(Grid::new(Box::new(Recordings(vec![]))));
    imp.sync_accessibility();
    assert!(!gtk::test_accessible_has_property(
        &row,
        gtk::AccessibleProperty::Level
    ));
    assert!(!gtk::test_accessible_has_state(
        &row,
        gtk::AccessibleState::Expanded
    ));
    window.close();
}

fn scrolling(canvas: &Widget, scroll: &gtk::ScrolledWindow) {
    let imp = canvas.imp();
    let h = imp.row_height();
    let horizontal = scroll.hadjustment();
    let vertical = scroll.vadjustment();
    wait_for(|| vertical.upper() >= f64::from(40 * h));
    horizontal.set_value(120.0);
    vertical.set_value(f64::from(h));
    let before = imp.offsets();
    assert_eq!(before, (120, h));
    let upper = vertical.upper();
    let y = 2 * h + h / 2;
    click(canvas, 1, imp.gutter() - 12, y);
    wait_for(|| vertical.upper() < upper);
    assert_eq!(canvas.read_grid(Grid::rows), 38);
    click(canvas, 1, imp.gutter() - 12, y);
    wait_for(|| vertical.upper() >= upper);
    assert_eq!(imp.offsets(), before);
}

fn cells(canvas: &Widget) {
    let imp = canvas.imp();
    input::click_row(canvas, 2);
    key(canvas, Key::Right, Mod::empty());
    assert_eq!(canvas.read_grid(Grid::cursor), Some(cell(2, 1)));
    let mut navigation = canvas.read_grid(Navigation::new);
    key(canvas, Key::Right, Mod::ALT_MASK);
    let announcement = canvas.read_grid(|grid| navigation.update(grid)).unwrap();
    assert!(announcement.contains("level 1, expanded"));
    canvas.read_grid(|grid| {
        assert_eq!(imp.content_bounds(grid, cell(3, 0), 0, 200), (18, 182));
        assert_eq!(imp.content_bounds(grid, cell(3, 1), 0, 200), (0, 200));
    });
    imp.fit_column(0);
    let width = imp.widths.borrow()[&FieldId(0)];
    let text = canvas.create_pango_layout(Some("Nora Vale and the Strings"));
    assert!(width >= text.pixel_size().0 + 2 * super::super::PADDING + 18);
    key(canvas, Key::Down, Mod::empty());
    key(canvas, Key::Left, Mod::ALT_MASK);
    assert_eq!(canvas.read_grid(Grid::cursor), Some(cell(2, 1)));
    key(canvas, Key::Left, Mod::ALT_MASK);
    assert_eq!(canvas.read_grid(Grid::rows), 36);
    canvas.set_direction(gtk::TextDirection::Rtl);
    key(canvas, Key::Left, Mod::ALT_MASK);
    assert_eq!(canvas.read_grid(Grid::rows), 38);
    canvas.read_grid(|grid| assert_eq!(imp.content_bounds(grid, cell(3, 0), 0, 200), (0, 182)));
    canvas.set_direction(gtk::TextDirection::Ltr);

    // The sample has already been measured at the end of the row. At the start
    // it must still fit beside the indent, until the user chooses a width.
    let width = |column| imp.columns(&imp.grid()).bounds(column, 0).1;
    let digits = width(4);
    imp.grid_mut().move_column(4, 0);
    let first = width(0);
    let (_, room) = imp.content_bounds(&imp.grid(), cell(3, 0), 0, first);
    assert_eq!(room, digits);
    imp.widths.borrow_mut().insert(FieldId(4), 35);
    assert_eq!(width(0), 35);
}
