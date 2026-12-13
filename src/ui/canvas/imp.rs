mod bulk;
pub(in crate::ui) use bulk::BULK_ACTIONS;
mod columns;
mod input;
mod scroll;

use self::{columns::ColumnLayout, scroll::Axis};

use std::{
    cell::{Cell as Value, OnceCell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use gtk::{
    accessible::{Property, Relation},
    gdk, glib, graphene, gsk, pango,
    prelude::*,
    subclass::prelude::*,
};
use slop_media_organizer::grid::{CellId, FieldId, Grid, Position, Select, Source};

use super::{Canvas as Widget, DEFAULT_WIDTH, ROW_HEIGHT};

const HEADER_HEIGHT: i32 = 36;
const GUTTER: i32 = 64;
const MIN_WIDTH: i32 = 100;
const MAX_WIDTH: i32 = 600;

pub(in crate::ui) type PaintSample = Rc<Value<(u32, usize)>>;

struct Editor {
    cell: CellId,
    entry: gtk::Entry,
    clip: gtk::Box,
}

#[derive(Default)]
pub struct Canvas {
    grid: OnceCell<RefCell<Grid>>,
    horizontal: Axis,
    vertical: Axis,
    hpolicy: Value<Option<gtk::ScrollablePolicy>>,
    vpolicy: Value<Option<gtk::ScrollablePolicy>>,
    /// Column widths that differ from [`DEFAULT_WIDTH`], keyed by field so they follow a moved
    /// column.
    widths: RefCell<HashMap<FieldId, i32>>,
    /// The open editor and the cell it commits to, which keeps its identity if rows move.
    editor: RefCell<Option<Editor>>,
    resize: Value<Option<(FieldId, i32)>>,
    paint_sample: OnceCell<PaintSample>,
    pub(in crate::ui) grid_generation: Value<u64>,
    pub(in crate::ui) grid_revision: Value<u64>,
    pub(in crate::ui) edit_status: glib::WeakRef<gtk::Label>,
}

#[glib::object_subclass]
impl ObjectSubclass for Canvas {
    const NAME: &'static str = "SlopTagGrid";
    type Type = Widget;
    type ParentType = gtk::Widget;
    type Interfaces = (gtk::Scrollable,);

    fn class_init(class: &mut Self::Class) {
        use gdk::{Key, ModifierType as Mod};

        class.set_accessible_role(gtk::AccessibleRole::Grid);
        class.install_action("grid.edit", None, |canvas, _, _| canvas.imp().start_edit());
        class.install_action("grid.fill-down", None, |canvas, _, _| {
            canvas.imp().fill_down();
        });
        class.install_action("grid.sort-column", None, |canvas, _, _| {
            canvas.imp().sort_column();
        });
        class.install_action("grid.move-column-left", None, |canvas, _, _| {
            canvas.imp().move_column(false);
        });
        class.install_action("grid.move-column-right", None, |canvas, _, _| {
            canvas.imp().move_column(true);
        });
        bulk::install(class);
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

impl ObjectImpl for Canvas {
    fn properties() -> &'static [glib::ParamSpec] {
        static PROPERTIES: std::sync::LazyLock<Vec<glib::ParamSpec>> =
            std::sync::LazyLock::new(|| {
                [
                    "hadjustment",
                    "vadjustment",
                    "hscroll-policy",
                    "vscroll-policy",
                ]
                .into_iter()
                .map(glib::ParamSpecOverride::for_interface::<gtk::Scrollable>)
                .collect()
            });
        &PROPERTIES
    }

    fn signals() -> &'static [glib::subclass::Signal] {
        static SIGNALS: std::sync::LazyLock<Vec<glib::subclass::Signal>> =
            std::sync::LazyLock::new(|| {
                ["grid-changed", "commit-form"]
                    .map(|name| glib::subclass::Signal::builder(name).build())
                    .into()
            });
        &SIGNALS
    }

    fn set_property(&self, _id: usize, value: &glib::Value, spec: &glib::ParamSpec) {
        let obj = self.obj();
        match spec.name() {
            "hadjustment" => self.horizontal.replace(&obj, value.get().unwrap()),
            "vadjustment" => self.vertical.replace(&obj, value.get().unwrap()),
            "hscroll-policy" => self.hpolicy.set(Some(value.get().unwrap())),
            "vscroll-policy" => self.vpolicy.set(Some(value.get().unwrap())),
            _ => unreachable!(),
        }
        obj.queue_resize();
    }

    fn property(&self, _id: usize, spec: &glib::ParamSpec) -> glib::Value {
        match spec.name() {
            "hadjustment" => self.horizontal.get().to_value(),
            "vadjustment" => self.vertical.get().to_value(),
            "hscroll-policy" => self
                .hpolicy
                .get()
                .unwrap_or(gtk::ScrollablePolicy::Minimum)
                .to_value(),
            "vscroll-policy" => self
                .vpolicy
                .get()
                .unwrap_or(gtk::ScrollablePolicy::Minimum)
                .to_value(),
            _ => unreachable!(),
        }
    }

    fn constructed(&self) {
        self.parent_constructed();

        let canvas = self.obj();
        canvas.set_focusable(true);
        canvas.set_hexpand(true);
        canvas.set_vexpand(true);
        canvas.set_overflow(gtk::Overflow::Hidden);
        canvas.update_property(&[Property::Label("Tag grid"), Property::MultiSelectable(true)]);
        self.horizontal.ensure(&canvas);
        self.vertical.ensure(&canvas);
        self.install_controllers();
    }

    fn dispose(&self) {
        if let Some(editor) = self.editor.take() {
            editor.clip.unparent();
        }
    }
}

impl ScrollableImpl for Canvas {
    fn border(&self) -> Option<gtk::Border> {
        Some(
            gtk::Border::builder()
                .left(i16::try_from(GUTTER).expect("gutter fits in GtkBorder"))
                .top(i16::try_from(HEADER_HEIGHT).expect("header fits in GtkBorder"))
                .build(),
        )
    }
}

impl WidgetImpl for Canvas {
    fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
        self.configure_adjustments(width, height);

        if let Some(editor) = &*self.editor.borrow() {
            let position = self.grid().borrow().position(editor.cell);
            editor.clip.set_child_visible(position.is_some());
            if let Some(position) = position {
                let (x, y, cell_width) = self.cell_bounds(position);
                editor.clip.allocate(
                    (width - GUTTER).max(0),
                    (height - HEADER_HEIGHT).max(0),
                    -1,
                    Some(translation(GUTTER, HEADER_HEIGHT)),
                );
                editor.entry.allocate(
                    cell_width,
                    ROW_HEIGHT,
                    -1,
                    Some(translation(x - GUTTER, y - HEADER_HEIGHT)),
                );
            }
        }
    }

    fn snapshot(&self, snapshot: &gtk::Snapshot) {
        self.draw(snapshot);
    }
}

impl Canvas {
    pub(in crate::ui) fn set_grid(&self, grid: Grid) {
        self.grid_generation
            .set(self.grid_generation.get().wrapping_add(1));
        if let Some(status) = self.edit_status.upgrade() {
            status.set_text("");
        }
        if let Some(current) = self.grid.get() {
            self.finish_edit(false);
            self.resize.set(None);
            self.widths.borrow_mut().clear();
            *current.borrow_mut() = grid;
            self.horizontal.get().set_value(0.0);
            self.vertical.get().set_value(0.0);
            self.obj().queue_resize();
        } else {
            self.grid.set(RefCell::new(grid)).ok();
        }
        self.notify_grid_changed();
        let grid = self.grid().borrow();
        self.obj().update_relation(&[
            Relation::RowCount(row_number(grid.rows())),
            Relation::ColCount(i32::try_from(grid.columns()).unwrap_or(i32::MAX)),
        ]);
    }

    #[cfg(test)]
    pub(in crate::ui) fn with_grid<R>(&self, f: impl FnOnce(&mut Grid) -> R) -> R {
        f(&mut self.grid_mut())
    }

    pub(in crate::ui) fn pending_edits(&self) -> usize {
        self.grid().borrow().pending_edits()
    }

    pub(in crate::ui) fn update_source<T: Source, R>(
        &self,
        update: impl FnOnce(&mut T) -> R,
    ) -> Option<R> {
        let result = self.grid_mut().update_source(update);
        self.obj().queue_draw();
        result
    }

    #[cfg(test)]
    fn track_paint(&self) -> PaintSample {
        Rc::clone(self.paint_sample.get_or_init(Rc::default))
    }

    fn grid_mut(&self) -> std::cell::RefMut<'_, Grid> {
        let grid = self.grid().borrow_mut();
        self.notify_grid_changed();
        grid
    }

    // Listeners must defer grid access until the mutation has finished.
    fn notify_grid_changed(&self) {
        self.grid_revision
            .set(self.grid_revision.get().wrapping_add(1));
        self.obj().emit_by_name::<()>("grid-changed", &[]);
    }

    pub(in crate::ui) fn grid(&self) -> &RefCell<Grid> {
        self.grid.get().expect("Canvas::new sets the grid")
    }

    fn columns(&self, grid: &Grid) -> ColumnLayout {
        ColumnLayout::new(grid, &self.widths.borrow())
    }

    fn fill_down(&self) {
        self.finish_edit(true);
        let count = self.grid_mut().fill_down();
        self.report(bulk::changed(count));
        self.reveal_cursor();
    }

    fn sort_column(&self) {
        self.finish_edit(true);
        let mut grid = self.grid_mut();
        let Some(cursor) = grid.cursor() else {
            return;
        };
        grid.sort_by_column(cursor.column);
        drop(grid);
        self.reveal_cursor();
    }

    fn move_column(&self, right: bool) {
        self.finish_edit(true);
        let mut grid = self.grid_mut();
        let Some(Position { column, .. }) = grid.cursor() else {
            return;
        };
        let target = if right {
            (column + 1).min(grid.columns() - 1)
        } else {
            column.saturating_sub(1)
        };
        grid.move_column(column, target);
        drop(grid);
        self.reveal_cursor();
    }

    fn draw(&self, snapshot: &gtk::Snapshot) {
        let foreground = self.obj().color();
        let palette = Palette::new(foreground);
        let area = Viewport::new(&self.obj());
        let grid = self.grid().borrow();
        let layout = self.obj().create_pango_layout(None);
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
        let columns: Vec<_> = self.columns(&grid).visible(left, area.body_width).collect();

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

        let editor = self.editor.borrow();
        let editing = editor
            .as_ref()
            .and_then(|editor| grid.position(editor.cell));
        let cursor = grid.cursor();
        snapshot.push_clip(&rect(
            GUTTER,
            HEADER_HEIGHT,
            area.body_width,
            area.body_height,
        ));
        for &(column, x, width) in &columns {
            for row in rows.clone() {
                let position = Position { row, column };
                let y = row_y(row, top);
                if grid.is_selected(position) {
                    snapshot
                        .append_color(&palette.selection, &rect(x, y, width - 1, ROW_HEIGHT - 1));
                }
                if editing != Some(position) {
                    label(
                        snapshot,
                        &layout,
                        &foreground,
                        &grid.text(position),
                        (x, y, width, ROW_HEIGHT),
                    );
                }
                if cursor == Some(position) {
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
        if let Some(editor) = &*editor {
            self.obj().snapshot_child(&editor.clip, snapshot);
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
        if let Some(sample) = self.paint_sample.get() {
            sample.set((rows.start, rows.len() * columns.len()));
        }
    }

    fn configure_adjustments(&self, width: i32, height: i32) {
        let grid = self.grid().borrow();
        let scroll_width = self.columns(&grid).extent();
        let scroll_height = row_number(grid.rows()) * ROW_HEIGHT;
        drop(grid);
        configure(
            &self.horizontal.get(),
            scroll_width,
            width - GUTTER,
            DEFAULT_WIDTH,
        );
        configure(
            &self.vertical.get(),
            scroll_height,
            height - HEADER_HEIGHT,
            ROW_HEIGHT,
        );
    }

    fn reveal_cursor(&self) {
        let Some(cursor) = self.grid().borrow().cursor() else {
            self.obj().queue_draw();
            return;
        };
        let (x, y, width) = self.cell_bounds(cursor);
        let (left, top) = self.offsets();
        let start = f64::from(x - GUTTER + left);
        let horizontal_span = f64::from(width).min(self.horizontal.get().page_size());
        self.horizontal
            .get()
            .clamp_page(start, start + horizontal_span);
        let start = f64::from(y - HEADER_HEIGHT + top);
        self.vertical
            .get()
            .clamp_page(start, start + f64::from(ROW_HEIGHT));
        self.obj().queue_draw();
    }

    fn hit_column(&self, x: i32) -> Option<(usize, i32, i32)> {
        self.columns(&self.grid().borrow()).hit(x, self.offsets().0)
    }

    fn hit_row(&self, y: i32) -> Option<u32> {
        (y >= HEADER_HEIGHT)
            .then(|| {
                u32::try_from(
                    (i64::from(y - HEADER_HEIGHT) + i64::from(self.offsets().1))
                        / i64::from(ROW_HEIGHT),
                )
                .expect("nonnegative pixel coordinates fit in a row index")
            })
            .filter(|&row| row < self.grid().borrow().rows())
    }

    fn select_hit(&self, x: i32, y: i32, how: Select) -> bool {
        let column = self.hit_column(x).map(|(column, _, _)| column);
        let row = self.hit_row(y);
        let mut grid = self.grid_mut();
        let cursor = grid.cursor().unwrap_or_default();
        match (row, column) {
            (Some(row), Some(column)) => grid.select(Position { row, column }, how),
            (Some(row), None) if x < GUTTER => {
                grid.select_row_at(Position { row, ..cursor }, how);
            }
            (None, Some(column)) if y < HEADER_HEIGHT => {
                grid.select_column_at(Position { column, ..cursor }, how);
            }
            _ => return false,
        }
        self.obj().queue_draw();
        row.is_some() && column.is_some()
    }

    fn offsets(&self) -> (i32, i32) {
        (
            pixel(self.horizontal.get().value()),
            pixel(self.vertical.get().value()),
        )
    }

    fn cell_bounds(&self, position: Position) -> (i32, i32, i32) {
        let grid = self.grid().borrow();
        let (left, top) = self.offsets();
        let (x, width) = self.columns(&grid).bounds(position.column, left);
        (x, row_y(position.row, top), width)
    }
}

/// Return a column's title with an arrow for the sort direction, hollow when an edit has left
/// the sort stale.
fn column_heading(grid: &Grid, column: usize) -> std::borrow::Cow<'_, str> {
    let title = grid.title(grid.field(column));
    match grid.sort() {
        Some(sort) if sort.column == column => {
            let arrow = match (sort.descending, sort.stale) {
                (false, false) => "▲",
                (true, false) => "▼",
                (false, true) => "△",
                (true, true) => "▽",
            };
            format!("{title} {arrow}").into()
        }
        _ => title,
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
    let last =
        (i64::from(top) + i64::from(height) + i64::from(ROW_HEIGHT) - 1) / i64::from(ROW_HEIGHT);
    first..u32::try_from(last).unwrap_or_default().clamp(first, total)
}

fn row_y(row: u32, top: i32) -> i32 {
    HEADER_HEIGHT + row_number(row) * ROW_HEIGHT - top
}

fn row_number(row: u32) -> i32 {
    i32::try_from(row).expect("canvas bounds the row count")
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

fn translation(x: i32, y: i32) -> gsk::Transform {
    gsk::Transform::new().translate(&graphene::Point::new(unit(x), unit(y)))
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
