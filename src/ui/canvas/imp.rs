mod accessibility;
mod bulk;
mod button;
mod clipboard;
mod column_dialog;
mod column_menu;
mod columns;
mod context;
mod heading;
mod input;
mod picture;
mod row_drag;
mod scroll;
mod style;
mod symbols;
mod tree;

pub(in crate::ui) use self::bulk::{BUTTONS, MORE_MENU, MenuCommand};
use self::{
    columns::ColumnLayout,
    scroll::Axis,
    style::{Palette, Rules},
};

use std::{
    borrow::Cow,
    cell::{Cell as Value, OnceCell, Ref, RefCell, RefMut},
    collections::HashMap,
    rc::Rc,
};

use gtk::{
    accessible::{Property, Relation},
    gdk, gio, glib, graphene, gsk, pango,
    prelude::*,
    subclass::prelude::*,
};
use media_organizer::{
    folder::{Records, bpm, pictures, values::available},
    grid::{CellId, FieldId, Grid, MarkKind, Position, RecordId, Select},
    library::LibraryId,
    reorder::To,
    tags::Split,
    tempo::Level,
    tr, tr_count,
};

use super::{Canvas as Widget, DEFAULT_WIDTH};
use crate::ui::{
    TRAILING,
    appearance::Panel,
    cells::{Asked, Cells, Choices, edit_lyrics, joiners, split_cell, values},
    column_settings::{FileView, MAX_WIDTH, MIN_WIDTH},
    icons::{Icon, SIZE},
};

/// The width of the row numbers before the first layout, and the least beside cells.
const GUTTER: i32 = 64;

/// The width of the mark beside a row number, such as that of the song that plays.
const MARK: i32 = 12;

/// How much higher a row is than its text or the icon in it.
const ROW_PADDING: i32 = 6;

/// The space on either side of a cell's text.
const PADDING: i32 = 8;

/// How much of the color of a text is left for what stands in for one, as in a dimmed label.
const SUBDUED: f32 = 0.55;

/// The least width of the cell editor, which extends over the neighbours of a narrower cell.
const EDITOR_WIDTH: i32 = 150;

/// The width of the bar that marks a cell with an unsaved edit.
const PENDING_BAR: i32 = 3;

pub(in crate::ui) type PaintSample = Rc<Value<(u32, usize)>>;

struct Editor {
    cell: CellId,
    /// Whether the text was touched. Closing an untouched editor leaves the cell alone, even
    /// when typing opened it empty.
    changed: Rc<Value<bool>>,
    /// Whether the end of the text may be missing.
    cut: Rc<Value<bool>>,
    entry: gtk::Entry,
    clip: gtk::Box,
}

/// Builds a menu for the record it was opened on.
type OwnMenu = Box<dyn Fn(Option<RecordId>) -> gio::MenuModel>;

/// Takes the record of a row that is opened.
type RowActivated = Box<dyn Fn(RecordId)>;

/// Moves the selected rows to where they were dropped.
type RowsDropped = Box<dyn Fn(To)>;
/// Undoes a change, or redoes one if it is `false`.
type History = Box<dyn Fn(bool)>;

#[derive(Default)]
pub struct Canvas {
    row_height: Value<i32>,
    gutter: Value<i32>,
    /// The part of the window whose colors the grid has.
    pub(in crate::ui) panel: Value<Panel>,
    accessible_rows: RefCell<Vec<accessibility::Row>>,
    navigation: RefCell<accessibility::Navigation>,
    /// The serial of the font, the height of a row and the width of the widest digit.
    metrics: Value<Option<(u32, i32, i32)>>,
    /// The serial of the font, and how wide columns for short texts are with it.
    samples: RefCell<(u32, HashMap<&'static str, i32>)>,
    settings_handler: RefCell<Option<(gtk::Settings, glib::SignalHandlerId)>>,
    scale_handler: RefCell<Option<(gdk::Surface, glib::SignalHandlerId)>>,
    pub(in crate::ui) cells: Cells,
    horizontal: Axis,
    vertical: Axis,
    hpolicy: Value<Option<gtk::ScrollablePolicy>>,
    vpolicy: Value<Option<gtk::ScrollablePolicy>>,
    /// Whether to scroll the cursor into view at the next allocation.
    pub(in crate::ui) reveal: Value<bool>,
    /// The record to scroll to the middle at the next allocation.
    pub(in crate::ui) centered: Value<Option<RecordId>>,
    /// The widths that the user chose, keyed by field so they follow a moved or hidden column. The
    /// other columns have their first ones.
    widths: RefCell<HashMap<FieldId, i32>>,
    column_controls: column_menu::Controls,
    /// The open editor and the cell it commits to, which keeps its identity if rows move.
    editor: RefCell<Option<Editor>>,
    heading_drag: Value<Option<heading::Drag>>,
    /// The rows or cells being selected, or the rows being moved, by dragging.
    row_drag: Value<Option<row_drag::Drag>>,
    /// Where a selected row was pressed that is to be the only one unless it is dragged.
    kept_press: Value<Option<(i32, i32)>>,
    paint_sample: OnceCell<PaintSample>,
    /// Shared by clipboard reads that are still allowed to apply their text.
    paste_reads: RefCell<Rc<gio::Cancellable>>,
    /// The revision at which text that lost the focus was refused.
    refused: Value<Option<u64>>,
    /// Where the pointer is.
    pointer: Value<Option<(i32, i32)>>,
    /// The release choices, reused so that closing does not dispose the active button.
    chooser: OnceCell<gtk::Popover>,
    /// The context menu, created on first use.
    context_menu: OnceCell<gtk::PopoverMenu>,
    /// The picture that the menu opens.
    menu_picture: RefCell<Option<pictures::Source>>,
    /// Builds what the context menu has for the commands of the canvas's owner.
    pub(in crate::ui) own_menu: RefCell<Option<OwnMenu>>,
    /// What opening a row does, which is up to the canvas's owner.
    pub(in crate::ui) row_activated: RefCell<Option<RowActivated>>,
    /// Undoes a change, or redoes one, if the canvas's owner has a history of its own.
    pub(in crate::ui) history: RefCell<Option<History>>,
    /// What dropping whole rows does, if the user can move them.
    pub(in crate::ui) rows_dropped: RefCell<Option<RowsDropped>>,
}

#[glib::object_subclass]
impl ObjectSubclass for Canvas {
    const NAME: &'static str = "MediaOrganizerTagGrid";
    type Type = Widget;
    type ParentType = gtk::Widget;
    type Interfaces = (gtk::Scrollable,);

    fn class_init(class: &mut Self::Class) {
        use gdk::{Key, ModifierType as Mod};

        class.set_accessible_role(gtk::AccessibleRole::Grid);
        class.install_action("grid.edit", None, |canvas, _, _| canvas.imp().start_edit());
        class.install_action("grid.open", None, |canvas, _, _| canvas.imp().open());
        class.install_action("grid.expand-all", None, |canvas, _, _| {
            canvas.imp().expand(None, true);
        });
        class.install_action("grid.collapse-all", None, |canvas, _, _| {
            canvas.imp().expand(None, false);
        });
        class.install_action("grid.picture", None, |canvas, _, _| {
            let source = canvas.imp().menu_picture.take();
            if let Some(source) = source {
                canvas.imp().open_picture(source);
            }
        });
        bulk::install(class);
        class.add_binding_action(Key::F2, Mod::empty(), "grid.edit");
        for key in [Key::Return, Key::KP_Enter] {
            class.add_binding_action(key, Mod::empty(), "grid.open");
        }
        style::install_css();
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
        static INIT_INPUT: std::sync::Once = std::sync::Once::new();

        self.parent_constructed();

        let canvas = self.obj();
        // GTK 4.24.2 on Wayland (#73) can retain a freed input context if the first
        // edit ends before the text-input registry reply. Request it without taking
        // focus and finish the round trip before any grid or dialog accepts input.
        INIT_INPUT.call_once(|| {
            let display = canvas.display();
            if display.backend().is_wayland() {
                let context = gtk::IMMulticontext::new();
                context.set_client_widget(Some(&*canvas));
                context.reset();
                context.set_client_widget(gtk::Widget::NONE);
                display.sync();
            }
        });
        canvas.set_focusable(true);
        canvas.set_has_tooltip(true);
        canvas.set_hexpand(true);
        canvas.set_vexpand(true);
        canvas.set_overflow(gtk::Overflow::Hidden);
        canvas.update_property(&[
            Property::Label(tr!("Tag grid")),
            Property::MultiSelectable(true),
        ]);
        self.horizontal.ensure(&canvas);
        self.vertical.ensure(&canvas);
        self.install_controllers();
        // Every change needs allocation for accessibility sync as well as a redraw.
        self.cells.connect_changing(glib::clone!(
            #[weak]
            canvas,
            move || canvas.refresh()
        ));
    }

    fn dispose(&self) {
        self.accessible_rows.borrow_mut().clear();
        if let Some(editor) = self.editor.take() {
            editor.clip.unparent();
        }
        if let Some(menu) = self.context_menu.get() {
            menu.unparent();
        }
        if let Some(chooser) = self.chooser.get() {
            chooser.unparent();
        }
    }
}

impl ScrollableImpl for Canvas {
    fn border(&self) -> Option<gtk::Border> {
        Some(
            gtk::Border::builder()
                .left(i16::try_from(self.gutter()).expect("gutter fits in GtkBorder"))
                .top(i16::try_from(self.row_height()).expect("header fits in GtkBorder"))
                .build(),
        )
    }
}

impl WidgetImpl for Canvas {
    fn realize(&self) {
        self.parent_realize();
        let canvas = self.obj();
        // A theme swap can change only named colors, leaving the widget's
        // computed CSS unchanged and therefore its cached snapshot intact.
        let settings = canvas.settings();
        let handler = settings.connect_notify_local(
            None,
            glib::clone!(
                #[weak]
                canvas,
                move |_, property| {
                    if matches!(
                        property.name(),
                        "gtk-theme-name" | "gtk-application-prefer-dark-theme"
                    ) {
                        canvas.queue_draw();
                    }
                }
            ),
        );
        self.settings_handler.replace(Some((settings, handler)));
        if let Some(surface) = canvas.native().and_then(|native| native.surface()) {
            let handler = surface.connect_scale_notify(glib::clone!(
                #[weak]
                canvas,
                move |_| canvas.queue_draw()
            ));
            self.scale_handler.replace(Some((surface, handler)));
        }
    }

    fn unrealize(&self) {
        if let Some((settings, handler)) = self.settings_handler.take() {
            settings.disconnect(handler);
        }
        if let Some((surface, handler)) = self.scale_handler.take() {
            surface.disconnect(handler);
        }
        self.parent_unrealize();
    }

    fn system_setting_changed(&self, setting: &gtk::SystemSetting) {
        self.parent_system_setting_changed(setting);
        if matches!(
            setting,
            gtk::SystemSetting::FontName
                | gtk::SystemSetting::Dpi
                | gtk::SystemSetting::FontConfig
                | gtk::SystemSetting::Display
        ) {
            self.metrics.set(None);
            self.obj().queue_resize();
        }
    }

    fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
        let previous = self.row_height.get();
        let height_px = self.measure_row();
        self.row_height.set(height_px);
        self.gutter.set(self.measure_gutter());
        let top = self.vertical.get().value();
        self.configure_adjustments(width, height);
        if self.reveal.take() {
            self.reveal_cursor();
        }
        if let Some(record) = self.centered.take() {
            self.center(record);
        }
        if previous > 0 && previous != height_px {
            // Keep the same fractional row at the top after a font change.
            self.vertical
                .get()
                .set_value(top * f64::from(height_px) / f64::from(previous));
        }
        self.sync_accessibility();
        if let Some(menu) = self.context_menu.get() {
            menu.present();
        }
        if let Some(chooser) = self.chooser.get() {
            chooser.present();
        }

        if let Some(editor) = &*self.editor.borrow() {
            let position = self.grid().position(editor.cell);
            editor.clip.set_child_visible(position.is_some());
            if let Some(position) = position {
                let (x, y, editor_width) = self.editor_bounds(position, width);
                editor.clip.allocate(
                    (width - self.gutter()).max(0),
                    (height - self.row_height()).max(0),
                    -1,
                    Some(translation(self.gutter(), self.row_height())),
                );
                // GTK reads the font metrics that centre the text while measuring.
                editor
                    .entry
                    .measure(gtk::Orientation::Vertical, editor_width);
                editor.entry.allocate(
                    editor_width,
                    self.row_height(),
                    -1,
                    Some(translation(x - self.gutter(), y - self.row_height())),
                );
            }
        }
    }

    fn query_tooltip(&self, x: i32, y: i32, keyboard: bool, tooltip: &gtk::Tooltip) -> bool {
        let Some((text, bounds)) = self.tip_at(x, y, keyboard) else {
            return false;
        };
        tooltip.set_text(Some(&text));
        tooltip.set_tip_area(&bounds);
        true
    }

    fn state_flags_changed(&self, before: &gtk::StateFlags) {
        self.parent_state_flags_changed(before);
        // The outline of a row depends on it.
        let changed = *before ^ self.obj().state_flags();
        if changed.contains(gtk::StateFlags::FOCUS_VISIBLE) {
            self.obj().queue_draw();
        }
    }

    fn snapshot(&self, snapshot: &gtk::Snapshot) {
        self.draw(snapshot);
    }
}

impl Canvas {
    pub(in crate::ui) fn set_grid(&self, mut grid: Grid, files: Option<(FileView, &[LibraryId])>) {
        if self.cells.has_grid() {
            self.finish_edit(false);
            self.heading_drag.set(None);
            self.kept_press.set(None);
            self.stop_row_drag();
            self.prepare_column_layout(&mut grid, &self.grid(), files);
            self.horizontal.get().set_value(0.0);
            self.vertical.get().set_value(0.0);
            self.obj().queue_resize();
        }
        self.cells.replace(grid);
        self.navigation
            .replace(accessibility::Navigation::new(&self.grid()));
        self.apply_selection_mode();
        self.update_grid_accessibility();
    }

    /// Whether the grid selects whole rows, as the library does, rather than cells to edit.
    pub(in crate::ui) fn selects_rows(&self) -> bool {
        self.grid().selects_rows()
    }

    /// Enable the commands that apply to the grid's kind of selection.
    fn apply_selection_mode(&self) {
        let rows = self.selects_rows();
        let obj = self.obj();
        obj.action_set_enabled("grid.edit", !rows);
        for command in bulk::commands() {
            let name = command.name;
            obj.action_set_enabled(&format!("grid.{name}"), bulk::available(name, rows));
        }
        obj.update_property(&[Property::Label(if rows {
            tr!("File list")
        } else {
            tr!("Tag grid")
        })]);
    }

    fn update_grid_accessibility(&self) {
        let grid = self.grid();
        let help = if grid.selects_rows() {
            tr!(
                "Use arrow keys to move between rows, Shift to extend the selection, Ctrl to move \
                 without selecting and Ctrl+Space to select or deselect a row."
            )
        } else {
            tr!(
                "Use arrow keys to move and Shift with arrows to extend the selection. Type or \
                 press F2 to edit, F4 to split names or choose a release type, status or medium, \
                 and Alt+Up and Alt+Down to move rows."
            )
        };
        let mut description = tr!(
            // Translators: Both values include the noun: “12 rows, 5 columns.”
            "{rows}, {columns}.",
            rows = tr_count!("{rows} row", "{rows} rows", rows = grid.rows()),
            columns = tr_count!(
                "{columns} column",
                "{columns} columns",
                columns = grid.columns()
            )
        );
        description.extend([" ", help]);
        if grid.has_branches() {
            let branches = if grid.selects_rows() {
                tr!("Use Left and Right to expand or collapse a row.")
            } else {
                tr!("Use Alt+Left and Alt+Right to expand or collapse a row.")
            };
            description.extend([" ", branches]);
        }
        self.obj()
            .update_property(&[Property::Description(&description)]);
        self.obj().update_relation(&[
            Relation::RowCount(row_number(grid.rows())),
            Relation::ColCount(
                i32::try_from(grid.columns()).expect("column count fits GTK relations"),
            ),
        ]);
    }

    pub(in crate::ui) fn with_grid<R>(&self, f: impl FnOnce(&mut Grid) -> R) -> R {
        let shape = || {
            let grid = self.grid();
            (grid.rows(), grid.has_branches())
        };
        let previous = shape();
        let result = f(&mut self.grid_mut());
        // A growing source changes the totals that assistive technologies announce.
        if shape() != previous {
            self.update_grid_accessibility();
        }
        result
    }

    #[cfg(test)]
    pub(in crate::ui) fn editor(&self) -> Option<gtk::Entry> {
        self.editor
            .borrow()
            .as_ref()
            .map(|editor| editor.entry.clone())
    }

    #[cfg(test)]
    fn track_paint(&self) -> PaintSample {
        Rc::clone(self.paint_sample.get_or_init(Rc::default))
    }

    pub(in crate::ui) fn grid(&self) -> Ref<'_, Grid> {
        self.cells.grid()
    }

    fn grid_mut(&self) -> RefMut<'_, Grid> {
        self.cells.grid_mut()
    }

    fn report(&self, message: impl AsRef<str>) {
        self.cells.report(message);
    }

    /// The window that has the table.
    fn window(&self) -> Option<gtk::Window> {
        self.obj().root().and_downcast()
    }

    /// Open the choices for the cell at `at`.
    fn choose_at(&self, at: Position) {
        let popup = self.chooser.get_or_init(|| {
            let popup = gtk::Popover::new();
            self.attach_popup(&popup);
            popup
        });
        let (x, y, width) = self.cell_bounds(at);
        popup.set_pointing_to(Some(&gdk::Rectangle::new(x, y, width, self.row_height())));
        if !Choices::show(&self.cells, popup, at, self.obj().height()) {
            self.obj().error_bell();
            self.report(tr!(
                "Choose an editable cell in Release type, Release status or Medium"
            ));
        }
    }

    /// Open the dialog that splits the cell at the cursor, into names or into values.
    fn split_cell(&self) {
        let grid = self.grid();
        let cell = grid.cursor().map(|cursor| grid.cell(cursor));
        let has_names = cell.is_some_and(|cell| grid.has_splits(cell.field));
        let can_split = cell.is_some_and(|cell| grid.can_split(cell) || available(&grid, cell));
        drop(grid);
        if let (Some(cell), Some(window)) = (cell, self.window()) {
            if can_split {
                self.reveal_cursor();
            }
            if has_names {
                split_cell(&self.cells, &window, cell, Vec::new());
            } else {
                values::open(&self.cells, &window, cell);
            }
        }
    }

    /// Whether the cell at the cursor has lyrics, which are edited in a window.
    fn cursor_has_lines(&self) -> bool {
        let grid = self.grid();
        let field = grid.cursor().map(|cursor| grid.field(cursor.column));
        field.is_some_and(|field| grid.has_lines(field))
    }

    /// Open the window for the lyrics in this cell, and for those that are selected with it.
    fn edit_lyrics(&self, at: Position) {
        // The text that is on its way would come to the cells behind the window.
        self.discard_pastes(None);
        let asked = Asked::at(&self.grid(), at);
        let (Some(asked), Some(window)) = (asked, self.window()) else {
            self.obj().error_bell();
            return self.report(tr!("This cell is read-only"));
        };
        self.reveal_cursor();
        edit_lyrics(&self.cells, &window, asked);
    }

    /// Both cell choices and context menus hand focus back to the grid when they close.
    fn attach_popup(&self, popup: &gtk::Popover) {
        let canvas = self.obj();
        popup.set_parent(&*canvas);
        popup.connect_closed(glib::clone!(
            #[weak]
            canvas,
            move |_| {
                canvas.grab_focus();
            }
        ));
    }

    fn columns(&self, grid: &Grid) -> ColumnLayout {
        let widths = self.widths.borrow();
        let width = |field| {
            let chosen = widths.get(&field).copied();
            chosen.unwrap_or_else(|| self.first_width(grid, field))
        };
        ColumnLayout::new(grid, width, self.gutter())
    }

    /// How wide a column is until the user chooses otherwise: enough for its longest usual text if
    /// all are short.
    fn first_width(&self, grid: &Grid, field: FieldId) -> i32 {
        // The same sample can move into or out of the first column. Only its
        // text width belongs in the cache, never the space for the indent.
        let indent = if grid.has_branches() && grid.field(0) == field {
            tree::INDENT
        } else {
            0
        };
        if let Some(symbols) = grid.symbols(field) {
            return symbols::width(symbols).max(MIN_WIDTH) + indent;
        }
        let Some(sample) = grid.width_sample(field) else {
            return DEFAULT_WIDTH;
        };
        let serial = self.obj().pango_context().serial();
        let mut samples = self.samples.borrow_mut();
        if samples.0 != serial {
            *samples = (serial, HashMap::new());
        }
        let width = *samples.1.entry(sample).or_insert_with(|| {
            let text = self.text_layout();
            text.set_text(sample);
            (text.pixel_size().0 + 2 * PADDING).clamp(MIN_WIDTH, MAX_WIDTH)
        });
        (width + indent).min(MAX_WIDTH)
    }

    fn sort_column(&self) {
        let mut grid = self.grid_mut();
        let Some(cursor) = grid.cursor() else {
            return;
        };
        grid.sort_by_column(cursor.column, false);
        drop(grid);
        self.sort_changed();
        self.reveal_cursor();
    }

    pub(in crate::ui) fn measure_row(&self) -> i32 {
        self.measure().0
    }

    /// The height of a row and the width of the widest digit.
    fn measure(&self) -> (i32, i32) {
        // Pango reports logical pixels, already adjusted for font DPI. Leave space
        // for padding and the entry. Bound the million-row adjustment to i32.
        // GTK updates the Pango context when CSS changes the font.
        let serial = self.obj().pango_context().serial();
        if let Some((cached, height, digit)) = self.metrics.get()
            && cached == serial
        {
            return (height, digit);
        }
        let layout = self.obj().create_pango_layout(Some("Mg"));
        let line = layout.pixel_size().1;
        let height = (line.max(SIZE) + ROW_PADDING).min(2000);
        let digits = ('0'..='9').map(|digit| {
            layout.set_text(digit.encode_utf8(&mut [0; 4]));
            layout.pixel_size().0
        });
        let digit = digits.max().unwrap_or_default();
        self.metrics.set(Some((serial, height, digit)));
        (height, digit)
    }

    /// The width for the largest row number and a mark beside it.
    fn measure_gutter(&self) -> i32 {
        let grid = self.grid();
        let mut digits = grid.top_level_rows().max(100).ilog10() + 1;
        if grid.source::<Records>().is_some_and(Records::has_tempos) {
            // Room for an unsure tempo beside the number, even in a long list.
            digits += 2;
        }
        if let Some(extra) = grid.largest_child_number().checked_ilog10() {
            // Reserve the dot and the longest suffix even when closed, so nothing shifts.
            digits += 2 + extra;
        }
        let digits = i32::try_from(digits).expect("row numbers have few digits");
        let numbers = digits * self.measure().1 + 2 * PADDING + tree::arrow_space(&grid);
        let width = numbers + mark_space(&grid);
        if grid.selects_rows() {
            width
        } else {
            width.max(GUTTER)
        }
    }

    fn gutter(&self) -> i32 {
        match self.gutter.get() {
            0 => GUTTER,
            width => width,
        }
    }

    fn row_height(&self) -> i32 {
        match self.row_height.get() {
            0 => self.measure_row(),
            height => height,
        }
    }

    /// A layout for the text of a cell or heading.
    fn text_layout(&self) -> pango::Layout {
        let layout = self.obj().create_pango_layout(None);
        layout.set_single_paragraph_mode(true);
        layout.set_ellipsize(pango::EllipsizeMode::End);
        layout
    }

    fn draw(&self, snapshot: &gtk::Snapshot) {
        let height = self.row_height();
        let foreground = self.obj().color();
        let palette = Palette::new(&self.obj(), self.panel.get());
        let rules = Rules::for_widget(&self.obj());
        let area = Viewport::new(&self.obj());
        let grid = self.grid();
        let layout = self.text_layout();

        snapshot.append_color(&palette.background, &rect(0, 0, area.width, area.height));
        snapshot.append_color(&palette.header, &rect(0, 0, area.width, height));
        let gutter = self.gutter();
        snapshot.append_color(&palette.header, &rect(0, height, gutter, area.body_height));
        let (left, top) = self.offsets();
        let rows = visible_rows(height, top, area.body_height, grid.rows());
        if mark_space(&grid) > 0 {
            self.draw_rows(snapshot, &grid, &palette, &area, rows.clone(), top);
        }
        let column_layout = self.columns(&grid);
        let columns: Vec<_> = column_layout.visible(left, area.body_width).collect();

        let italic = pango::AttrList::new();
        italic.insert(pango::AttrInt::new_style(pango::Style::Italic));
        snapshot.push_clip(&rect(gutter, 0, area.body_width, height));
        for &(column, x, width) in &columns {
            let heading = column_heading(&grid, column);
            layout.set_attributes(grid.read_only_field(grid.field(column)).then_some(&italic));
            label(
                snapshot,
                &layout,
                &foreground,
                &heading,
                (x, 0, width, height),
            );
            snapshot.append_color(&palette.line, &rules.vertical(x + width, 0, height));
        }
        snapshot.pop();
        layout.set_attributes(None);

        snapshot.push_clip(&rect(gutter, height, area.body_width, area.body_height));
        let buttons = [grid.cursor(), self.pointed_cell()];
        for &(column, x, width) in &columns {
            for row in rows.clone() {
                let position = Position { row, column };
                let bounds = (x, row_y(height, row, top), width, height);
                let button = buttons.contains(&Some(position))
                    && button::has_button(
                        &grid,
                        grid.cell(position),
                        width - tree::indent(&grid, position),
                    );
                self.draw_cell(
                    snapshot,
                    (&layout, &palette),
                    &grid,
                    position,
                    bounds,
                    button,
                );
            }
            if !grid.selects_rows() {
                snapshot.append_color(
                    &palette.line,
                    &rules.vertical(x + width, height, area.body_height),
                );
            }
        }
        snapshot.pop();

        self.draw_numbers(
            snapshot,
            (&layout, &palette, &rules),
            &grid,
            rows.clone(),
            top,
        );
        snapshot.append_color(&palette.line, &rules.horizontal(height, area.width));
        // Beside whole rows, only the headings are apart from the numbers.
        let line = if grid.selects_rows() {
            height
        } else {
            area.height
        };
        snapshot.append_color(&palette.line, &rules.vertical(gutter, 0, line));

        self.draw_cursor(snapshot, &grid, &palette, &area);
        self.draw_moved_column(snapshot, &palette, &area, &column_layout);
        self.draw_gap(snapshot, &palette, &area);
        if let Some(sample) = self.paint_sample.get() {
            sample.set((rows.start, rows.len() * columns.len()));
        }
    }

    /// Draw the backgrounds of whole rows across the grid, with every other one tinted.
    fn draw_rows(
        &self,
        snapshot: &gtk::Snapshot,
        grid: &Grid,
        palette: &Palette,
        area: &Viewport,
        rows: std::ops::Range<u32>,
        top: i32,
    ) {
        let height = self.row_height();
        snapshot.push_clip(&rect(0, height, area.width, area.body_height));
        for row in rows {
            let y = row_y(height, row, top);
            let whole = rect(0, y, area.width, height);
            if grid.selects_rows() && grid.is_selected(Position { row, column: 0 }) {
                palette.selection.draw(snapshot, &whole);
                continue;
            }
            let highlighted = grid.mark(row).is_some_and(|mark| mark.highlighted);
            if grid.selects_rows() && row % 2 == 1 && !(highlighted && palette.fills_highlight()) {
                let stripe = rect(self.gutter(), y, area.body_width, height);
                snapshot.append_color(&palette.stripe, &stripe);
            }
            if highlighted {
                palette.draw_highlight(snapshot, &whole);
            }
        }
        snapshot.pop();
    }

    /// Draw the row numbers with the marks beside them, and the lines between rows of cells.
    fn draw_numbers(
        &self,
        snapshot: &gtk::Snapshot,
        (layout, palette, rules): (&pango::Layout, &Palette, &Rules),
        grid: &Grid,
        rows: std::ops::Range<u32>,
        top: i32,
    ) {
        let height = self.row_height();
        let gutter = self.gutter();
        let foreground = self.obj().color();
        let area = Viewport::new(&self.obj());
        snapshot.push_clip(&rect(0, height, area.width, area.body_height));
        for row in rows {
            let y = row_y(height, row, top);
            let number = grid.row_label(row);
            let edge = gutter - tree::arrow_space(grid);
            if grid.has_branches()
                && let Some(open) = grid
                    .record_at(row)
                    .and_then(|record| grid.is_expanded(record))
            {
                self.draw_arrow(snapshot, &foreground, y, open);
            }
            let bounds = (0, y, edge - mark_space(grid), height);
            if grid.record_at(row).is_some_and(|id| bpm::unsure(grid, id)) {
                label(
                    snapshot,
                    layout,
                    &foreground,
                    &format!("{number} ?"),
                    bounds,
                );
            } else {
                label(snapshot, layout, &foreground, &number, bounds);
            }
            if let Some(mark) = grid.mark(row) {
                let x = edge - MARK - PADDING;
                match mark.kind {
                    MarkKind::Current => triangle(snapshot, &foreground, (x, y, height)),
                    MarkKind::Failed => {
                        snapshot.save();
                        let above = (height - MARK) / 2;
                        snapshot.translate(&graphene::Point::new(unit(x), unit(y + above)));
                        let scale = unit(MARK) / unit(SIZE);
                        snapshot.scale(scale, scale);
                        Icon::Warning.draw(snapshot.upcast_ref(), &foreground);
                        snapshot.restore();
                    }
                }
            }
            if !grid.selects_rows() {
                snapshot.append_color(&palette.line, &rules.horizontal(y + height, area.width));
            }
        }
        snapshot.pop();
    }

    fn draw_cell(
        &self,
        snapshot: &gtk::Snapshot,
        (layout, palette): (&pango::Layout, &Palette),
        grid: &Grid,
        position: Position,
        bounds: (i32, i32, i32, i32),
        button: bool,
    ) {
        let (x, y, width, height) = bounds;
        if !grid.selects_rows() && grid.is_selected(position) {
            palette.selection.draw(snapshot, &rect(x, y, width, height));
        }
        let cell = grid.cell(position);
        if grid.is_pending(cell) {
            palette.draw_edit(snapshot, bounds, grid.invalid_reason(cell).is_some());
        }
        let room = if button {
            self.draw_cell_button(snapshot, palette, position, bounds)
        } else {
            width
        };
        let (text, foreground) = (grid.preview(cell), self.obj().color());
        let (start, room) = self.content_bounds(grid, position, x, room);
        let bounds = (start, y, room, height);
        let inherited = grid.subdued(cell);
        if inherited {
            snapshot.push_opacity(0.72);
        }
        let drawn = grid.symbols(cell.field).is_some_and(|symbols| {
            if symbols == media_organizer::grid::Symbols::Picture {
                picture::draw(snapshot, layout, &palette.cursor, &text, bounds);
                return true;
            }
            let colors = (&foreground, &palette.favorite);
            symbols::draw(snapshot, symbols, &text, colors, bounds)
        });
        if !drawn {
            let split = grid.split(cell);
            let joiners = split.as_deref().and_then(Split::new).map(joiners);
            layout.set_attributes(joiners.as_ref());
            if let Some(stand_in) = grid.stand_in(cell) {
                // In a list of files it is the name of one, which would look as if it could not be
                // played. In an editor it is no value.
                let color = if inherited || grid.selects_rows() {
                    foreground
                } else {
                    foreground.with_alpha(foreground.alpha() * SUBDUED)
                };
                label(snapshot, layout, &color, &stand_in, bounds);
            } else if bpm::level(grid, cell) == Some(Level::Unsure) {
                label(snapshot, layout, &foreground, &format!("{text} ?"), bounds);
            } else {
                label(snapshot, layout, &foreground, &text, bounds);
            }
            layout.set_attributes(None);
        }
        if inherited {
            snapshot.pop();
        }
        if grid.remark(cell).is_some() {
            palette.draw_remark(snapshot, x + width, y);
        }
    }

    fn draw_cursor(
        &self,
        snapshot: &gtk::Snapshot,
        grid: &Grid,
        palette: &Palette,
        area: &Viewport,
    ) {
        let height = self.row_height();
        // The cursor covers the lines around its cell, including those beside the headings.
        snapshot.push_clip(&rect(
            self.gutter() - 1,
            height - 1,
            area.body_width + 1,
            area.body_height + 1,
        ));
        let mut cursor = grid.cursor().and_then(|cursor| {
            if !grid.selects_rows() {
                return Some(self.cell_bounds(cursor));
            }
            // The focus belongs to the whole file, so it outlines the row. Only those who use the
            // keyboard need to see it beside the selection.
            let shown = self
                .obj()
                .state_flags()
                .contains(gtk::StateFlags::FOCUS_VISIBLE);
            let (_, y, _) = self.cell_bounds(cursor);
            shown.then_some((self.gutter(), y, area.body_width))
        });
        if let Some(editor) = &*self.editor.borrow()
            && let Some(position) = grid.position(editor.cell)
        {
            let (x, y, width) = self.editor_bounds(position, area.width);
            snapshot.append_color(&palette.background, &rect(x, y, width, height));
            self.obj().snapshot_child(&editor.clip, snapshot);
            cursor = Some((x, y, width));
        }
        if let Some((x, y, width)) = cursor {
            snapshot.append_border(
                &gsk::RoundedRect::from_rect(rect(x - 1, y - 1, width + 1, height + 1), 0.0),
                &[2.0; 4],
                &[palette.cursor; 4],
            );
        }
        snapshot.pop();
    }

    fn configure_adjustments(&self, width: i32, height: i32) {
        let grid = self.grid();
        let scroll_width = self.columns(&grid).extent() + TRAILING;
        let scroll_height = row_number(grid.rows()) * self.row_height() + TRAILING;
        drop(grid);
        configure(
            &self.horizontal.get(),
            scroll_width,
            width - self.gutter(),
            DEFAULT_WIDTH,
        );
        configure(
            &self.vertical.get(),
            scroll_height,
            height - self.row_height(),
            self.row_height(),
        );
    }

    fn reveal_cursor(&self) {
        let grid = self.grid();
        let Some(cursor) = grid.cursor() else {
            return;
        };
        let last = cursor.row + 1 == grid.rows();
        drop(grid);
        self.reveal_column(cursor.column);
        let height = self.row_height();
        let top = f64::from(cursor.row) * f64::from(height);
        reveal(&self.vertical.get(), top, height, last);
    }

    /// Scroll a valid column into view.
    fn reveal_column(&self, column: usize) {
        let grid = self.grid();
        let (x, width) = self.columns(&grid).bounds(column, 0);
        let last = column + 1 == grid.columns();
        drop(grid);
        let left = f64::from(x - self.gutter());
        reveal(&self.horizontal.get(), left, width, last);
    }

    /// Scroll a record's row to the middle, or as far as the rows reach.
    fn center(&self, record: RecordId) {
        let grid = self.grid();
        let row = grid.visible_row(record);
        drop(grid);
        if let Some(row) = row {
            let vertical = self.vertical.get();
            let middle = (f64::from(row) + 0.5) * f64::from(self.row_height());
            vertical.set_value((middle - vertical.page_size() / 2.0).round());
        }
    }

    fn hit_column(&self, x: i32) -> Option<(usize, i32, i32)> {
        self.columns(&self.grid()).hit(x, self.offsets().0)
    }

    fn hit_row(&self, y: i32) -> Option<u32> {
        (y >= self.row_height())
            .then(|| {
                u32::try_from(
                    (i64::from(y - self.row_height()) + i64::from(self.offsets().1))
                        / i64::from(self.row_height()),
                )
                .expect("nonnegative pixel coordinates fit in a row index")
            })
            .filter(|&row| row < self.grid().rows())
    }

    fn select_hit(&self, x: i32, y: i32, how: Select) -> bool {
        let column = self.hit_column(x).map(|(column, _, _)| column);
        let row = self.hit_row(y);
        if self.selects_rows() {
            return self.select_row_hit(row, column, y, how);
        }
        let mut grid = self.grid_mut();
        let cursor = grid.cursor().unwrap_or_default();
        match (row, column) {
            (Some(row), Some(column)) => grid.select(Position { row, column }, how),
            (Some(row), None) if x < self.gutter() => {
                grid.select_row_at(Position { row, ..cursor }, how);
            }
            _ => return false,
        }
        row.is_some() && column.is_some()
    }

    /// Select the file at a press anywhere in its row, including the row number and the space
    /// after the last column. A plain press below the last row clears the selection.
    fn select_row_hit(&self, row: Option<u32>, column: Option<usize>, y: i32, how: Select) -> bool {
        if y < self.row_height() {
            return false;
        }
        let mut grid = self.grid_mut();
        let Some(cursor) = grid.cursor() else {
            return false;
        };
        if let Some(row) = row {
            let column = column.unwrap_or(cursor.column);
            grid.select(Position { row, column }, how);
            true
        } else {
            if matches!(how, Select::Replace) {
                grid.select_none();
            }
            false
        }
    }

    fn offsets(&self) -> (i32, i32) {
        (
            pixel(self.horizontal.get().value()),
            pixel(self.vertical.get().value()),
        )
    }

    fn cell_bounds(&self, position: Position) -> (i32, i32, i32) {
        let grid = self.grid();
        let (left, top) = self.offsets();
        let (x, width) = self.columns(&grid).bounds(position.column, left);
        (x, row_y(self.row_height(), position.row, top), width)
    }

    /// Return the bounds of an editor at `position` in a canvas `canvas_width` pixels wide.
    ///
    /// A narrow cell's editor is wider than the cell, and shifts left to stay in view.
    fn editor_bounds(&self, position: Position, canvas_width: i32) -> (i32, i32, i32) {
        let (x, y, width) = self.cell_bounds(position);
        let (x, width) = self.content_bounds(&self.grid(), position, x, width);
        if width >= EDITOR_WIDTH || x >= canvas_width {
            return (x, y, width.max(EDITOR_WIDTH));
        }
        let rightmost = (canvas_width - EDITOR_WIDTH).max(self.gutter());
        (x.min(rightmost), y, EDITOR_WIDTH)
    }
}

/// Return a column's title with a mark if it is computed, and an arrow for the sort direction, hollow
/// when an edit has left the sort stale. With several sort columns, a number gives their priority.
fn column_heading(grid: &Grid, column: usize) -> Cow<'_, str> {
    heading_with(grid, column, marked_title)
}

/// The title of a field, with a mark if it is computed.
fn marked_title(grid: &Grid, field: FieldId) -> Cow<'_, str> {
    let mut title = grid.title(field);
    if grid.formula(field).is_some() {
        title.to_mut().push_str(" ƒ");
    }
    title
}

/// The title of a field for a screen reader, which says it if it is computed.
fn spoken_title(grid: &Grid, field: FieldId) -> Cow<'_, str> {
    let title = grid.title(field);
    if grid.formula(field).is_some() {
        tr!(
            // Translators: {title} is a column whose values follow from a template.
            "{title}, computed",
            title
        )
        .into()
    } else {
        title
    }
}

/// The heading of a column with what `title` says about its field.
fn heading_with(
    grid: &Grid,
    column: usize,
    title: impl Fn(&Grid, FieldId) -> Cow<'_, str>,
) -> Cow<'_, str> {
    let title = title(grid, grid.field(column));
    match grid.sort(column) {
        Some(sort) => {
            let arrow = match (sort.descending, sort.stale) {
                (false, false) => "▲",
                (true, false) => "▼",
                (false, true) => "△",
                (true, true) => "▽",
            };
            let rank = sort.rank.map_or_default(|rank| rank.to_string());
            format!("{title} {arrow}{rank}").into()
        }
        None => title,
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
            body_width: (width - widget.imp().gutter()).max(0),
            body_height: (height - widget.imp().row_height()).max(0),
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

/// Scroll to a column or a row. The last one comes with the free space after it.
fn reveal(adjustment: &gtk::Adjustment, start: f64, length: i32, last: bool) {
    let after = if last { TRAILING } else { 0 };
    let length = f64::from(length + after).min(adjustment.page_size());
    adjustment.clamp_page(start, start + length);
}

fn visible_rows(row_height: i32, top: i32, height: i32, total: u32) -> std::ops::Range<u32> {
    let first = u32::try_from(top / row_height)
        .unwrap_or_default()
        .min(total);
    let last =
        (i64::from(top) + i64::from(height) + i64::from(row_height) - 1) / i64::from(row_height);
    first..u32::try_from(last).unwrap_or_default().clamp(first, total)
}

fn row_y(row_height: i32, row: u32, top: i32) -> i32 {
    row_height + row_number(row) * row_height - top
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

fn mark_space(grid: &Grid) -> i32 {
    if grid.selects_rows() || grid.source::<Records>().is_some() {
        MARK + PADDING
    } else {
        0
    }
}

fn rect(x: i32, y: i32, width: i32, height: i32) -> graphene::Rect {
    graphene::Rect::new(unit(x), unit(y), unit(width), unit(height))
}

/// Draw the mark of the song that plays, in the middle of a row.
fn triangle(snapshot: &gtk::Snapshot, color: &gdk::RGBA, (x, y, height): (i32, i32, i32)) {
    let (left, middle) = (unit(x), unit(y) + unit(height) / 2.0);
    let shape = gsk::PathBuilder::new();
    shape.move_to(left, middle - 7.0);
    shape.line_to(left + unit(MARK), middle);
    shape.line_to(left, middle + 7.0);
    shape.close();
    snapshot.append_fill(&shape.to_path(), gsk::FillRule::Winding, color);
}

fn label(
    snapshot: &gtk::Snapshot,
    layout: &pango::Layout,
    color: &gdk::RGBA,
    text: &str,
    (x, y, width, height): (i32, i32, i32, i32),
) {
    layout.set_width((width - 2 * PADDING) * pango::SCALE);
    layout.set_text(text);
    let (_, text_height) = layout.pixel_size();
    snapshot.save();
    snapshot.translate(&graphene::Point::new(
        unit(x + PADDING),
        unit(y + (height - text_height) / 2),
    ));
    snapshot.append_layout(layout, color);
    snapshot.restore();
}

#[cfg(test)]
pub(super) mod tests;
