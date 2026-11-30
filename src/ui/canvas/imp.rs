mod input;

use std::{
    cell::{Cell as Value, OnceCell, RefCell},
    rc::Rc,
};

use gtk::{
    accessible::{Property, Relation},
    gdk, glib, graphene, gsk, pango,
    prelude::*,
    subclass::prelude::*,
};
use slop_media_player::grid::{Cell, FIELDS, Grid, Select};

use super::{Canvas as Widget, DEFAULT_WIDTH, ROW_HEIGHT};

const HEADER_HEIGHT: i32 = 36;
const GUTTER: i32 = 64;
const MIN_WIDTH: i32 = 100;
const MAX_WIDTH: i32 = 600;

type PaintSample = Rc<Value<(u32, usize)>>;

#[derive(glib::Properties)]
#[properties(wrapper_type = Widget)]
pub struct Canvas {
    #[property(get, default_value = 50_000, construct_only)]
    rows: OnceCell<u32>,
    grid: OnceCell<RefCell<Grid>>,
    horizontal: gtk::Adjustment,
    vertical: gtk::Adjustment,
    widths: RefCell<[i32; FIELDS.len()]>,
    editor: RefCell<Option<(Cell, gtk::Entry)>>,
    resize: Value<Option<(usize, i32)>>,
    paint_sample: OnceCell<PaintSample>,
}

impl Default for Canvas {
    fn default() -> Self {
        Self {
            rows: OnceCell::new(),
            grid: OnceCell::new(),
            horizontal: gtk::Adjustment::default(),
            vertical: gtk::Adjustment::default(),
            widths: RefCell::new([DEFAULT_WIDTH; FIELDS.len()]),
            editor: RefCell::default(),
            resize: Value::default(),
            paint_sample: OnceCell::new(),
        }
    }
}

#[glib::object_subclass]
impl ObjectSubclass for Canvas {
    const NAME: &'static str = "SlopTagGrid";
    type Type = Widget;
    type ParentType = gtk::Widget;

    fn class_init(class: &mut Self::Class) {
        use gdk::{Key, ModifierType as Mod};

        class.set_accessible_role(gtk::AccessibleRole::Grid);
        class.install_action("grid.edit", None, |canvas, _, _| canvas.start_edit());
        class.install_action("grid.fill-down", None, |canvas, _, _| canvas.fill_down());
        class.install_action("grid.sort-column", None, |canvas, _, _| {
            canvas.sort_column();
        });
        class.install_action("grid.move-column-left", None, |canvas, _, _| {
            canvas.move_column(false);
        });
        class.install_action("grid.move-column-right", None, |canvas, _, _| {
            canvas.move_column(true);
        });
        for key in [Key::F2, Key::Return, Key::KP_Enter] {
            class.add_binding_action(key, Mod::empty(), "grid.edit");
        }
        class.add_binding(Key::d, Mod::CONTROL_MASK, |canvas| {
            if canvas.has_focus() {
                canvas
                    .activate_action("grid.fill-down", None)
                    .expect("fill-down class action is installed");
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
    }
}

#[glib::derived_properties]
impl ObjectImpl for Canvas {
    fn constructed(&self) {
        self.parent_constructed();

        let canvas = self.obj();
        let grid = self
            .grid
            .get_or_init(|| RefCell::new(Grid::new(canvas.rows())));
        canvas.set_focusable(true);
        canvas.set_hexpand(true);
        canvas.set_vexpand(true);
        canvas.set_overflow(gtk::Overflow::Hidden);
        canvas.update_property(&[Property::Label("Tag grid"), Property::MultiSelectable(true)]);
        canvas.update_relation(&[
            Relation::RowCount(row_number(grid.borrow().rows())),
            Relation::ColCount(i32::try_from(FIELDS.len()).expect("field count fits i32")),
        ]);
        for adjustment in [&self.vertical, &self.horizontal] {
            adjustment.connect_value_changed(glib::clone!(
                #[weak]
                canvas,
                move |_| {
                    if canvas.imp().editor.borrow().is_some() {
                        canvas.queue_allocate();
                    }
                    canvas.queue_draw();
                }
            ));
        }
        canvas.install_controllers();
    }

    fn dispose(&self) {
        if let Some((_, entry)) = self.editor.take() {
            entry.unparent();
        }
    }
}

impl WidgetImpl for Canvas {
    fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
        let obj = self.obj();
        obj.configure_adjustments(width, height);

        if let Some((cell, entry)) = &*self.editor.borrow() {
            let (x, y, width) = obj.cell_bounds(*cell);
            let transform =
                gsk::Transform::new().translate(&graphene::Point::new(unit(x), unit(y)));
            entry.allocate(width, ROW_HEIGHT, -1, Some(transform));
        }
    }

    fn snapshot(&self, snapshot: &gtk::Snapshot) {
        self.obj().draw(snapshot);
    }
}

impl Widget {
    pub(in crate::ui) fn horizontal_adjustment(&self) -> &gtk::Adjustment {
        &self.imp().horizontal
    }

    pub(in crate::ui) fn vertical_adjustment(&self) -> &gtk::Adjustment {
        &self.imp().vertical
    }

    pub(in crate::ui) fn track_paint(&self) -> PaintSample {
        Rc::clone(self.imp().paint_sample.get_or_init(Rc::default))
    }

    fn grid(&self) -> &RefCell<Grid> {
        self.imp()
            .grid
            .get()
            .expect("constructed initializes the grid")
    }

    fn fill_down(&self) {
        self.finish_edit(true);
        self.grid().borrow_mut().fill_down();
        self.reveal_cursor();
    }

    fn sort_column(&self) {
        self.finish_edit(true);
        let mut grid = self.grid().borrow_mut();
        let column = grid.cursor().column;
        grid.sort_by_column(column);
        drop(grid);
        self.reveal_cursor();
    }

    fn move_column(&self, right: bool) {
        self.finish_edit(true);
        let mut grid = self.grid().borrow_mut();
        let column = grid.cursor().column;
        let target = if right {
            (column + 1).min(FIELDS.len() - 1)
        } else {
            column.saturating_sub(1)
        };
        grid.move_column(column, target);
        drop(grid);
        self.reveal_cursor();
    }

    fn draw(&self, snapshot: &gtk::Snapshot) {
        let foreground = self.color();
        let palette = Palette::new(foreground);
        let area = Viewport::new(self);
        let grid = self.grid().borrow();
        let layout = self.create_pango_layout(None);
        layout.set_single_paragraph_mode(true);
        layout.set_ellipsize(pango::EllipsizeMode::End);

        snapshot.append_color(&palette.background, &rect(0, 0, area.width, area.height));
        snapshot.append_color(&palette.header, &rect(0, 0, area.width, HEADER_HEIGHT));
        snapshot.append_color(
            &palette.header,
            &rect(0, HEADER_HEIGHT, GUTTER, area.body_height),
        );
        let (left, top) = self.offsets();
        let rows = visible_rows(top, area.body_height, grid.rows());
        let widths = self.imp().widths.borrow();
        let columns: Vec<_> = (0..FIELDS.len())
            .scan(GUTTER - left, |x, column| {
                let width = widths[grid.field(column)];
                let cell = (column, *x, width);
                *x += width;
                Some(cell)
            })
            .filter(|&(_, x, width)| x + width > GUTTER && x < area.width)
            .collect();

        snapshot.push_clip(&rect(GUTTER, 0, area.body_width, HEADER_HEIGHT));
        for &(column, x, width) in &columns {
            let heading = column_heading(&grid, column);
            label(
                snapshot,
                &layout,
                &foreground,
                &heading,
                (x, 0, width, HEADER_HEIGHT),
            );
            snapshot.append_color(&palette.line, &rect(x + width - 1, 0, 1, HEADER_HEIGHT));
        }
        snapshot.pop();

        let editor = self.imp().editor.borrow();
        let editing = editor.as_ref().map(|(cell, _)| *cell);
        snapshot.push_clip(&rect(
            GUTTER,
            HEADER_HEIGHT,
            area.body_width,
            area.body_height,
        ));
        for &(column, x, width) in &columns {
            for row in rows.clone() {
                let cell = Cell { row, column };
                let y = row_y(row, top);
                if grid.is_selected(cell) {
                    snapshot
                        .append_color(&palette.selection, &rect(x, y, width - 1, ROW_HEIGHT - 1));
                }
                if editing != Some(cell) {
                    label(
                        snapshot,
                        &layout,
                        &foreground,
                        &grid.text(cell),
                        (x, y, width, ROW_HEIGHT),
                    );
                }
                if grid.cursor() == cell {
                    snapshot.append_border(
                        &gsk::RoundedRect::from_rect(rect(x, y, width, ROW_HEIGHT), 0.0),
                        &[2.0; 4],
                        &[palette.focus; 4],
                    );
                }
            }
            snapshot.append_color(
                &palette.line,
                &rect(x + width - 1, HEADER_HEIGHT, 1, area.body_height),
            );
        }
        if let Some((_, entry)) = &*editor {
            self.snapshot_child(entry, snapshot);
        }
        snapshot.pop();

        snapshot.push_clip(&rect(0, HEADER_HEIGHT, area.width, area.body_height));
        for row in rows.clone() {
            let y = row_y(row, top);
            label(
                snapshot,
                &layout,
                &foreground,
                &(row + 1).to_string(),
                (0, y, GUTTER, ROW_HEIGHT),
            );
            snapshot.append_color(&palette.line, &rect(0, y + ROW_HEIGHT - 1, area.width, 1));
        }
        snapshot.pop();
        snapshot.append_color(&palette.line, &rect(0, HEADER_HEIGHT - 1, area.width, 1));
        snapshot.append_color(&palette.line, &rect(GUTTER - 1, 0, 1, area.height));
        if let Some(sample) = self.imp().paint_sample.get() {
            sample.set((rows.start, rows.len() * columns.len()));
        }
    }

    fn configure_adjustments(&self, width: i32, height: i32) {
        let imp = self.imp();
        let scroll_width = imp.widths.borrow().iter().sum::<i32>();
        let scroll_height = row_number(self.grid().borrow().rows()) * ROW_HEIGHT;
        configure(&imp.horizontal, scroll_width, width - GUTTER, DEFAULT_WIDTH);
        configure(
            &imp.vertical,
            scroll_height,
            height - HEADER_HEIGHT,
            ROW_HEIGHT,
        );
    }

    fn reveal_cursor(&self) {
        let imp = self.imp();
        let (x, y, width) = self.cell_bounds(self.grid().borrow().cursor());
        let (left, top) = self.offsets();
        let start = f64::from(x - GUTTER + left);
        let horizontal_span = f64::from(width).min(imp.horizontal.page_size());
        imp.horizontal.clamp_page(start, start + horizontal_span);
        let start = f64::from(y - HEADER_HEIGHT + top);
        imp.vertical
            .clamp_page(start, start + f64::from(ROW_HEIGHT));
        self.queue_draw();
    }

    fn hit_column(&self, x: i32) -> Option<(usize, i32, i32)> {
        if x < GUTTER {
            return None;
        }
        let mut start = GUTTER - self.offsets().0;
        let grid = self.grid().borrow();
        let widths = self.imp().widths.borrow();
        for column in 0..FIELDS.len() {
            let width = widths[grid.field(column)];
            if x < start + width {
                return Some((column, start, width));
            }
            start += width;
        }
        None
    }

    fn hit_row(&self, y: i32) -> Option<u32> {
        (y >= HEADER_HEIGHT)
            .then(|| {
                u32::try_from((y - HEADER_HEIGHT + self.offsets().1) / ROW_HEIGHT)
                    .unwrap_or_default()
            })
            .filter(|&row| row < self.grid().borrow().rows())
    }

    fn select_hit(&self, x: i32, y: i32, how: Select) -> bool {
        let column = self.hit_column(x).map(|(column, _, _)| column);
        let row = self.hit_row(y);
        let mut grid = self.grid().borrow_mut();
        let cursor = grid.cursor();
        match (row, column) {
            (Some(row), Some(column)) => grid.select(Cell { row, column }, how),
            (Some(row), None) if x < GUTTER => grid.select_row_at(Cell { row, ..cursor }, how),
            (None, Some(column)) if y < HEADER_HEIGHT => {
                grid.select_column_at(Cell { column, ..cursor }, how);
            }
            _ => return false,
        }
        self.queue_draw();
        row.is_some() && column.is_some()
    }

    fn offsets(&self) -> (i32, i32) {
        (
            pixel(self.imp().horizontal.value()),
            pixel(self.imp().vertical.value()),
        )
    }

    fn cell_bounds(&self, cell: Cell) -> (i32, i32, i32) {
        let grid = self.grid().borrow();
        let widths = self.imp().widths.borrow();
        let (left, top) = self.offsets();
        let x = GUTTER - left + (0..cell.column).map(|c| widths[grid.field(c)]).sum::<i32>();
        (x, row_y(cell.row, top), widths[grid.field(cell.column)])
    }
}

fn column_heading(grid: &Grid, column: usize) -> std::borrow::Cow<'static, str> {
    let title = FIELDS[grid.field(column)];
    if let Some((sorted, descending)) = grid.sort_order()
        && sorted == column
    {
        let arrow = if descending { "▼" } else { "▲" };
        format!("{title} {arrow}").into()
    } else {
        title.into()
    }
}

struct Viewport {
    width: i32,
    height: i32,
    body_width: i32,
    body_height: i32,
}

impl Viewport {
    fn new(widget: &Widget) -> Self {
        let (width, height) = (widget.width(), widget.height());
        Self {
            width,
            height,
            body_width: (width - GUTTER).max(0),
            body_height: (height - HEADER_HEIGHT).max(0),
        }
    }
}

fn configure(adjustment: &gtk::Adjustment, extent: i32, viewport: i32, step: i32) {
    let page = f64::from(viewport.max(1));
    let step = f64::from(step);
    adjustment.configure(
        adjustment.value(),
        0.0,
        f64::from(extent).max(page),
        step,
        (page - step).max(step),
        page,
    );
}

fn visible_rows(top: i32, height: i32, total: u32) -> std::ops::Range<u32> {
    let first = u32::try_from(top / ROW_HEIGHT)
        .unwrap_or_default()
        .min(total);
    let last = (top + height + ROW_HEIGHT - 1) / ROW_HEIGHT;
    first..u32::try_from(last).unwrap_or_default().clamp(first, total)
}

fn row_y(row: u32, top: i32) -> i32 {
    HEADER_HEIGHT + row_number(row) * ROW_HEIGHT - top
}

fn row_number(row: u32) -> i32 {
    // The launcher bounds the row count so logical coordinates fit in i32.
    i32::try_from(row).unwrap_or_default()
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "GTK adjustments use f64 within the bounded grid extent"
)]
fn pixel(value: f64) -> i32 {
    value.round() as i32
}

#[expect(
    clippy::cast_precision_loss,
    reason = "GSK uses f32 viewport-relative logical coordinates"
)]
fn unit(value: i32) -> f32 {
    value as f32
}

fn rect(x: i32, y: i32, width: i32, height: i32) -> graphene::Rect {
    graphene::Rect::new(unit(x), unit(y), unit(width), unit(height))
}

fn label(
    snapshot: &gtk::Snapshot,
    layout: &pango::Layout,
    color: &gdk::RGBA,
    text: &str,
    (x, y, width, height): (i32, i32, i32, i32),
) {
    layout.set_width((width - 16) * pango::SCALE);
    layout.set_text(text);
    let (_, text_height) = layout.pixel_size();
    snapshot.save();
    snapshot.translate(&graphene::Point::new(
        unit(x + 8),
        unit(y + (height - text_height) / 2),
    ));
    snapshot.append_layout(layout, color);
    snapshot.restore();
}

struct Palette {
    background: gdk::RGBA,
    header: gdk::RGBA,
    line: gdk::RGBA,
    selection: gdk::RGBA,
    focus: gdk::RGBA,
}

impl Palette {
    fn new(text: gdk::RGBA) -> Self {
        if text.red() + text.green() + text.blue() > 1.5 {
            Self {
                background: gdk::RGBA::new(0.10, 0.11, 0.13, 1.0),
                header: gdk::RGBA::new(0.17, 0.18, 0.21, 1.0),
                line: gdk::RGBA::new(0.26, 0.27, 0.30, 1.0),
                selection: gdk::RGBA::new(0.16, 0.27, 0.41, 1.0),
                focus: gdk::RGBA::new(0.45, 0.68, 0.98, 1.0),
            }
        } else {
            Self {
                background: gdk::RGBA::WHITE,
                header: gdk::RGBA::new(0.93, 0.94, 0.96, 1.0),
                line: gdk::RGBA::new(0.84, 0.86, 0.89, 1.0),
                selection: gdk::RGBA::new(0.85, 0.92, 1.0, 1.0),
                focus: gdk::RGBA::new(0.16, 0.37, 0.70, 1.0),
            }
        }
    }
}

#[cfg(test)]
mod tests;
