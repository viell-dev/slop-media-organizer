use gtk::{gdk, glib, prelude::*};
use slop_media_organizer::{
    grid::{FieldId, Grid, Position, Select},
    synthetic::Synthetic,
};

use gtk::subclass::prelude::ObjectSubclassIsExt;

use super::{DEFAULT_WIDTH, GUTTER, Widget, visible_rows};
use crate::ui::wait_for;

#[test]
#[ignore = "requires a GTK display"]
fn gtk_smoke() {
    gtk::init().expect("display for GTK smoke test");
    empty_grid();
    accessible_grid();
    bulk_actions();
    crate::ui::form::smoke();
    crate::ui::browser::tests::open_folder();
    let view = crate::ui::build(synthetic(50_000));
    let layout = view.layout;
    let canvas = view.canvas;
    let viewport = canvas
        .parent()
        .and_downcast::<gtk::ScrolledWindow>()
        .unwrap();
    let toolbar = layout.last_child().expect("toolbar");
    let fill = toolbar
        .first_child()
        .and_downcast::<gtk::Button>()
        .expect("Fill Down button");
    let size = if std::env::var_os("GRID_SMOKE_LARGE").is_some() {
        (1500, 1000)
    } else {
        (1180, 720)
    };
    let window = gtk::Window::builder()
        .default_width(size.0)
        .default_height(size.1)
        .child(&layout)
        .build();
    let paint = canvas.imp().track_paint();
    window.present();
    wait_for(|| paint.get().1 > 0);
    assert!(gtk::test_accessible_has_role(
        &canvas,
        gtk::AccessibleRole::Grid
    ));
    assert!(gtk::test_accessible_has_relation(
        &canvas,
        gtk::AccessibleRelation::RowCount
    ));
    assert!(gtk::test_accessible_has_relation(
        &canvas,
        gtk::AccessibleRelation::ColCount
    ));
    assert!(canvas.editor().is_none());

    edit_focus(&canvas, &window, &fill);
    click_selection(&canvas);
    keyboard_navigation(&canvas);

    let drag = controller::<gtk::GestureDrag>(&canvas);
    let edge = f64::from(GUTTER + DEFAULT_WIDTH - 2);
    drag.emit_by_name::<()>("drag-begin", &[&edge, &10.0f64]);
    drag.emit_by_name::<()>("drag-update", &[&50.0f64, &0.0f64]);
    drag.emit_by_name::<()>("drag-end", &[&50.0f64, &0.0f64]);
    assert_eq!(
        canvas.imp().widths.borrow().get(&FieldId(0)),
        Some(&(DEFAULT_WIDTH + 50))
    );

    scroll_and_clip(&viewport, &canvas);
    canvas
        .activate_action("grid.move-column-right", None)
        .unwrap();
    assert_eq!(canvas.imp().grid().borrow().field(2), FieldId(1));
    canvas.activate_action("grid.sort-column", None).unwrap();
    let sort = canvas.imp().grid().borrow().sort().expect("sorted column");
    assert_eq!((sort.column, sort.descending), (2, false));

    key(&canvas, gdk::Key::End, gdk::ModifierType::CONTROL_MASK);
    wait_for(|| paint.get().0 > 49_900);
    let body_width = (canvas.width() - GUTTER).max(0);
    let body_height = (canvas.height() - canvas.imp().row_height()).max(0);
    let max_columns =
        usize::try_from(((body_width + super::MIN_WIDTH - 1) / super::MIN_WIDTH) + 1).unwrap();
    let max_rows = usize::try_from(
        ((body_height + canvas.imp().row_height() - 1) / canvas.imp().row_height()) + 1,
    )
    .unwrap();
    assert!((1..=max_columns * max_rows).contains(&paint.get().1));
    assert_eq!(
        canvas.imp().grid().borrow().cursor(),
        Some(cell(49_999, 14))
    );
    window.close();
}

fn accessible_grid() {
    use gtk::{
        AccessibleProperty as Property, AccessibleRelation as Relation, AccessibleRole as Role,
    };
    let canvas = Widget::new(synthetic(1_000_000));
    let window = gtk::Window::builder()
        .default_width(640)
        .default_height(320)
        .child(&canvas)
        .build();
    let paint = canvas.imp().track_paint();
    window.present();
    wait_for(|| paint.get().1 > 0);
    let headers = canvas.first_accessible_child().unwrap();
    let header = headers.first_accessible_child().unwrap();
    let row = headers.next_accessible_sibling().unwrap();
    let first = row.first_accessible_child().unwrap();
    assert!(gtk::test_accessible_has_role(&header, Role::ColumnHeader));
    assert!(gtk::test_accessible_has_property(&header, Property::Label));
    assert!(gtk::test_accessible_has_role(&row, Role::Row));
    assert!(gtk::test_accessible_has_role(&first, Role::GridCell));
    assert!(gtk::test_accessible_has_relation(
        &first,
        Relation::RowIndex
    ));
    assert!(gtk::test_accessible_has_relation(
        &first,
        Relation::ColIndex
    ));
    assert!(gtk::test_accessible_has_property(&first, Property::Label));
    assert!(gtk::test_accessible_has_state(
        &first,
        gtk::AccessibleState::Selected
    ));
    assert!(gtk::test_accessible_has_property(
        &canvas,
        Property::Description
    ));
    assert!(gtk::test_accessible_has_relation(
        &canvas,
        Relation::ActiveDescendant
    ));

    let height = canvas.imp().row_height();
    let rows = || canvas.imp().accessible_rows.borrow().len();
    let bound = usize::try_from(canvas.height() / height + 3).unwrap();
    assert!(rows() <= bound);
    canvas.vadjustment().unwrap().set_value(f64::MAX);
    wait_for(|| paint.get().0 > 999_900);
    assert!(rows() <= bound);
    assert!(gtk::test_accessible_has_relation(
        &canvas,
        Relation::ActiveDescendant
    ));
    key(
        &canvas,
        gdk::Key::End,
        gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SHIFT_MASK,
    );
    let description = canvas.with_grid(|grid| super::accessibility::description(grid));
    assert_eq!(
        description,
        "1000000 rows, 15 columns. Cursor at row 1000000, column 15 (Folder), Music / 000. Selected row 1, column 1 through row 1000000, column 15."
    );
    display_settings(&canvas);
    canvas.set_grid(synthetic(0));
    wait_for(|| rows() == 1);
    assert!(!gtk::test_accessible_has_relation(
        &canvas,
        Relation::ActiveDescendant
    ));
    window.close();
}

fn display_settings(canvas: &Widget) {
    let settings = canvas.settings();
    let font = settings.gtk_font_name();
    let theme = settings.gtk_theme_name();
    let paint = canvas.imp().track_paint();
    paint.set((0, 0));
    settings.set_gtk_font_name(Some("Sans 10"));
    canvas.queue_draw();
    wait_for(|| paint.get().1 > 0);
    let small = canvas.imp().row_height();
    settings.set_gtk_font_name(Some("Sans 36"));
    wait_for(|| canvas.imp().row_height() > small);
    let tall = canvas.imp().row_height();
    assert!(tall > canvas.create_pango_layout(Some("Mg")).pixel_size().1);
    canvas.vadjustment().unwrap().set_value(0.0);
    assert_eq!(canvas.imp().hit_row(2 * tall - 1), Some(0));
    assert_eq!(canvas.imp().hit_row(2 * tall), Some(1));
    settings.set_gtk_font_name(font.as_deref());

    settings.set_gtk_theme_name(Some("HighContrast"));
    let palette = super::Palette::new(canvas);
    #[expect(deprecated, reason = "verify the GTK 4.12 named theme fallback")]
    let selected = {
        let style = canvas.style_context();
        style
            .lookup_color("accent_bg_color")
            .or_else(|| style.lookup_color("theme_selected_bg_color"))
    };
    assert_eq!(Some(palette.selection), selected);
    assert_ne!(palette.selection, palette.selected_text);
    assert_ne!(palette.background, palette.line);
    let provider = gtk::CssProvider::new();
    provider.load_from_string("@define-color accent_bg_color #123456; @define-color accent_fg_color #fedcba; @define-color borders #abcdef;");
    let display = gtk::prelude::WidgetExt::display(canvas);
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_USER + 1,
    );
    let palette = super::Palette::new(canvas);
    assert_eq!(palette.selection, gdk::RGBA::parse("#123456").unwrap());
    assert_eq!(palette.selected_text, gdk::RGBA::parse("#fedcba").unwrap());
    assert_eq!(palette.line, gdk::RGBA::parse("#abcdef").unwrap());
    gtk::style_context_remove_provider_for_display(&display, &provider);
    settings.set_gtk_theme_name(theme.as_deref());
}

fn bulk_actions() {
    fn apply(canvas: &Widget, action: &str, title: &str, value: &str) {
        canvas.activate_action(action, None).unwrap();
        let dialog = gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|widget| widget.downcast::<gtk::Window>().ok())
            .find(|window| window.title().as_deref() == Some(title))
            .expect("bulk input window");
        let content = dialog.child().and_downcast::<gtk::Box>().unwrap();
        let entry = content
            .first_child()
            .unwrap()
            .next_sibling()
            .and_downcast::<gtk::Entry>()
            .unwrap();
        entry.set_text(value);
        let button = content
            .last_child()
            .unwrap()
            .last_child()
            .and_downcast::<gtk::Button>()
            .unwrap();
        button.emit_clicked();
        assert!(!dialog.is_visible());
    }

    let view = crate::ui::build(synthetic(4));
    let canvas = view.canvas;
    let window = gtk::Window::builder().child(&view.layout).build();
    window.present();
    wait_for(|| canvas.is_drawable());
    canvas.with_grid(|grid| {
        grid.select(cell(0, 1), Select::Replace);
        grid.select(cell(1, 1), Select::Extend);
    });
    apply(&canvas, "grid.number", "Auto-number", "7");
    assert_eq!(
        canvas.with_grid(|grid| grid.text(cell(1, 1)).into_owned()),
        "8"
    );
    apply(&canvas, "grid.replace", "Find and Replace", "8");
    assert_eq!(
        canvas.with_grid(|grid| grid.text(cell(1, 1)).into_owned()),
        ""
    );
    apply(
        &canvas,
        "grid.fill",
        "Fill with Value",
        "second sentence. next",
    );
    for action in ["upper", "lower", "title", "sentence", "copy"] {
        canvas
            .activate_action(&format!("grid.{action}"), None)
            .unwrap();
    }
    canvas.with_grid(|grid| grid.select(cell(2, 1), Select::Replace));
    canvas.activate_action("grid.paste", None).unwrap();
    wait_for(|| canvas.with_grid(|grid| grid.text(cell(3, 1)) == "Second sentence. Next"));
    assert_eq!(
        canvas.imp().edit_status.upgrade().unwrap().text(),
        "2 cells changed"
    );
    canvas.activate_action("grid.undo", None).unwrap();
    assert!(canvas.with_grid(|grid| grid.text(cell(3, 1)) != "Second sentence. Next"));
    canvas.activate_action("grid.redo", None).unwrap();
    assert!(canvas.with_grid(|grid| grid.text(cell(3, 1)) == "Second sentence. Next"));
    window.close();
}

/// An empty grid draws its headings and lets keys and commands pass without a cursor.
fn empty_grid() {
    use gdk::{Key, ModifierType as Mod};

    let view = crate::ui::build(synthetic(0));
    let layout = view.layout;
    let canvas = view.canvas;
    let window = gtk::Window::builder()
        .default_width(640)
        .default_height(240)
        .child(&layout)
        .build();
    let paint = canvas.imp().track_paint();
    window.present();
    wait_for(|| canvas.is_drawable() && canvas.height() > 0);
    for (key, modifiers) in [
        (Key::Down, Mod::empty()),
        (Key::Tab, Mod::empty()),
        (Key::space, Mod::SHIFT_MASK),
        (Key::Escape, Mod::empty()),
    ] {
        assert_eq!(
            grid_key(&canvas, key, modifiers),
            glib::Propagation::Proceed
        );
    }
    for action in [
        "grid.edit",
        "grid.fill-down",
        "grid.sort-column",
        "grid.move-column-right",
    ] {
        canvas.activate_action(action, None).unwrap();
    }
    canvas.imp().press(
        1,
        10.0,
        f64::from(canvas.imp().row_height() + 10),
        Mod::empty(),
    );
    canvas
        .imp()
        .press(2, f64::from(GUTTER + 10), 10.0, Mod::empty());
    assert!(canvas.editor().is_none(), "no editor without cells");
    assert_eq!(canvas.imp().grid().borrow().cursor(), None);
    paint.set((u32::MAX, usize::MAX));
    canvas.queue_draw();
    wait_for(|| paint.get() == (0, 0));
    window.close();
}

fn synthetic(rows: u32) -> Grid {
    Grid::new(Box::new(Synthetic::new(rows)))
}

fn edit_focus(canvas: &Widget, window: &gtk::Window, fill: &gtk::Button) {
    use gdk::{Key, ModifierType as Mod};

    key(canvas, Key::Right, Mod::empty());

    let entry = edit(canvas);
    assert_eq!(entry.accessible_role(), gtk::AccessibleRole::TextBox);
    entry.set_text("Café 東京");
    entry.emit_activate();
    assert_finished(canvas, cell(0, 1), "Café 東京");

    let entry = edit(canvas);
    entry.set_text("Discarded");
    assert!(editor_key(&entry, Key::Escape, Mod::empty()));
    assert_finished(canvas, cell(0, 1), "Café 東京");

    let entry = edit(canvas);
    entry.set_text("Tab commit");
    assert!(editor_key(&entry, Key::Tab, Mod::empty()));
    assert_finished(canvas, cell(0, 1), "Tab commit");
    assert_eq!(canvas.imp().grid().borrow().cursor(), Some(cell(0, 2)));

    let entry = edit(canvas);
    entry.set_text("BackTab commit");
    assert!(editor_key(&entry, Key::ISO_Left_Tab, Mod::SHIFT_MASK));
    assert_finished(canvas, cell(0, 2), "BackTab commit");
    assert_eq!(canvas.imp().grid().borrow().cursor(), Some(cell(0, 1)));

    let entry = edit(canvas);
    entry.set_text("Focus leave commit");
    assert!(!editor_key(&entry, Key::Tab, Mod::CONTROL_MASK));
    assert!(!editor_key(
        &entry,
        Key::ISO_Left_Tab,
        Mod::CONTROL_MASK | Mod::SHIFT_MASK
    ));
    assert!(fill.grab_focus());
    wait_for(|| canvas.editor().is_none());
    assert_finished(canvas, cell(0, 1), "Focus leave commit");
    assert_eq!(
        gtk::prelude::RootExt::focus(window),
        Some(fill.clone().upcast())
    );
    assert_eq!(
        canvas.imp().grid().borrow().text(cell(1, 1)),
        "Track 000002"
    );

    key(canvas, Key::Down, Mod::SHIFT_MASK);
    fill.emit_clicked();
    assert_eq!(
        canvas.imp().grid().borrow().text(cell(1, 1)),
        "Focus leave commit"
    );
    key(canvas, Key::Up, Mod::empty());

    let entry = edit(canvas);
    entry.set_text("Click commit");
    canvas.imp().press(
        1,
        f64::from(GUTTER + DEFAULT_WIDTH + 10),
        f64::from(canvas.imp().row_height() + 10),
        Mod::empty(),
    );
    assert!(
        canvas.editor().is_some(),
        "click in editor must keep it open"
    );
    canvas.imp().press(
        1,
        f64::from(GUTTER + 2 * DEFAULT_WIDTH + 10),
        f64::from(canvas.imp().row_height() + 10),
        Mod::empty(),
    );
    assert_finished(canvas, cell(0, 1), "Click commit");
    assert_eq!(canvas.imp().grid().borrow().cursor(), Some(cell(0, 2)));

    let grid_focused = || gtk::prelude::RootExt::focus(window) == Some(canvas.clone().upcast());
    let entry = edit(canvas);
    entry.set_text("Resize commit");
    canvas
        .imp()
        .press(1, f64::from(GUTTER + DEFAULT_WIDTH - 2), 10.0, Mod::empty());
    assert_finished(canvas, cell(0, 2), "Resize commit");
    assert!(
        grid_focused(),
        "a resize press must return focus to the grid"
    );

    let entry = edit(canvas);
    entry.set_text("Action commit");
    canvas.activate_action("grid.fill-down", None).unwrap();
    assert_finished(canvas, cell(0, 2), "Action commit");
    assert!(
        grid_focused(),
        "a toolbar action must return focus to the grid"
    );

    let entry = edit(canvas);
    entry.set_text("Escape discard");
    assert!(editor_key(&entry, Key::Escape, Mod::empty()));
    assert!(grid_focused(), "Escape must return focus to the grid");
    assert!(
        !fill.gets_focus_on_click(),
        "toolbar clicks must not take focus"
    );
}

fn click_selection(canvas: &Widget) {
    let second_column = GUTTER + DEFAULT_WIDTH + 10;
    let third_row = canvas.imp().row_height() + 2 * canvas.imp().row_height() + 10;
    click(canvas, 1, second_column, third_row);
    assert_eq!(canvas.imp().grid().borrow().cursor(), Some(cell(2, 1)));

    click(canvas, 1, 10, third_row);
    assert!(canvas.imp().grid().borrow().is_selected(cell(2, 14)));
    assert!(!canvas.imp().grid().borrow().is_selected(cell(3, 14)));

    assert!(!canvas.imp().select_hit(second_column, 10, Select::Add));
    assert!(canvas.imp().grid().borrow().is_selected(cell(49_999, 1)));
    assert!(canvas.imp().grid().borrow().is_selected(cell(2, 14)));
    assert!(!canvas.imp().grid().borrow().is_selected(cell(49_999, 14)));

    assert!(!canvas.imp().select_hit(10, 10, Select::Replace));
    assert_eq!(canvas.imp().grid().borrow().cursor(), Some(cell(2, 1)));
}

fn keyboard_navigation(canvas: &Widget) {
    use gdk::{Key, ModifierType as Mod};

    assert_eq!(
        canvas.imp().handle_grid_key(Key::Tab, Mod::CONTROL_MASK),
        glib::Propagation::Proceed
    );
    assert_eq!(
        canvas
            .imp()
            .handle_grid_key(Key::ISO_Left_Tab, Mod::CONTROL_MASK | Mod::SHIFT_MASK),
        glib::Propagation::Proceed
    );
    key(canvas, Key::Down, Mod::CONTROL_MASK);
    assert_eq!(canvas.imp().grid().borrow().cursor(), Some(cell(49_999, 1)));
    assert!(!canvas.imp().grid().borrow().is_selected(cell(2, 1)));
    key(canvas, Key::Up, Mod::CONTROL_MASK | Mod::SHIFT_MASK);
    assert_eq!(canvas.imp().grid().borrow().cursor(), Some(cell(0, 1)));
    assert!(canvas.imp().grid().borrow().is_selected(cell(25_000, 1)));
    assert!(!canvas.imp().grid().borrow().is_selected(cell(25_000, 0)));
    key(canvas, Key::Right, Mod::CONTROL_MASK);
    assert_eq!(canvas.imp().grid().borrow().cursor(), Some(cell(0, 14)));
    key(canvas, Key::Left, Mod::CONTROL_MASK);
    assert_eq!(canvas.imp().grid().borrow().cursor(), Some(cell(0, 0)));

    key(canvas, Key::Down, Mod::SHIFT_MASK);
    key(canvas, Key::space, Mod::SHIFT_MASK);
    key(canvas, Key::Down, Mod::SHIFT_MASK);
    assert!(canvas.imp().grid().borrow().is_selected(cell(2, 14)));
    assert!(!canvas.imp().grid().borrow().is_selected(cell(3, 14)));
    key(canvas, Key::Right, Mod::empty());
}

fn edit(canvas: &Widget) -> gtk::Entry {
    canvas.activate_action("grid.edit", None).unwrap();
    let entry = canvas.editor().expect("native editor");
    let root = canvas.root().expect("mapped canvas root");
    wait_for(|| {
        entry.width() > 0
            && root
                .focus()
                .is_some_and(|widget| widget == entry || widget.is_ancestor(&entry))
    });
    entry
}

fn assert_finished(canvas: &Widget, cell: Position, text: &str) {
    assert!(canvas.editor().is_none(), "editor must be removed");
    assert_eq!(canvas.imp().grid().borrow().text(cell), text);
}

fn editor_key(entry: &gtk::Entry, key: gdk::Key, modifiers: gdk::ModifierType) -> bool {
    controller::<gtk::EventControllerKey>(entry)
        .emit_by_name("key-pressed", &[&key, &0u32, &modifiers])
}

fn controller<T: IsA<glib::Object>>(widget: &impl IsA<gtk::Widget>) -> T {
    let controllers = widget.observe_controllers();
    (0..controllers.n_items())
        .find_map(|index| controllers.item(index).and_downcast())
        .expect("widget controller")
}

fn grid_key(canvas: &Widget, key: gdk::Key, modifiers: gdk::ModifierType) -> glib::Propagation {
    let handled: bool = controller::<gtk::EventControllerKey>(canvas)
        .emit_by_name("key-pressed", &[&key, &0u32, &modifiers]);
    handled.into()
}

fn click(canvas: &Widget, count: i32, x: i32, y: i32) {
    controller::<gtk::GestureClick>(canvas)
        .emit_by_name::<()>("pressed", &[&count, &f64::from(x), &f64::from(y)]);
}

fn scroll_and_clip(viewport: &gtk::ScrolledWindow, canvas: &Widget) {
    let horizontal = viewport.hadjustment();
    let vertical = viewport.vadjustment();
    assert_eq!(canvas.hadjustment().as_ref(), Some(&horizontal));
    assert_eq!(canvas.vadjustment().as_ref(), Some(&vertical));
    let controllers = viewport.observe_controllers();
    let scroll = (0..controllers.n_items())
        .filter_map(|index| {
            controllers
                .item(index)
                .and_downcast::<gtk::EventControllerScroll>()
        })
        .find(|scroll| scroll.propagation_phase() == gtk::PropagationPhase::Bubble)
        .expect("scrolled window bubble-phase scroll controller");
    scroll.emit_by_name::<bool>("scroll", &[&0.0f64, &1.0f64]);
    wait_for(|| vertical.value() > 0.0);
    vertical.set_value(0.0);

    let cursor = canvas.imp().grid().borrow().cursor();
    click(canvas, 2, GUTTER + 10, canvas.imp().row_height() + 10);
    let entry = canvas.editor().expect("double-click opened editor");
    entry.set_text("Discarded after scrolling");
    horizontal.set_value(20.0);
    vertical.set_value(12.0);
    let picks_editor = |x, y| {
        canvas
            .pick(f64::from(x), f64::from(y), gtk::PickFlags::DEFAULT)
            .is_some_and(|widget| widget == entry || widget.is_ancestor(&entry))
    };
    wait_for(|| {
        picks_editor(GUTTER + 20, canvas.imp().row_height() + 8)
            && !picks_editor(GUTTER - 5, canvas.imp().row_height() + 8)
            && !picks_editor(GUTTER + 20, canvas.imp().row_height() - 5)
    });
    assert!(editor_key(
        &entry,
        gdk::Key::Escape,
        gdk::ModifierType::empty()
    ));
    assert_finished(canvas, cell(0, 0), "track-000001.flac");
    horizontal.set_value(0.0);
    vertical.set_value(0.0);
    canvas
        .imp()
        .grid()
        .borrow_mut()
        .select(cursor.unwrap(), Select::Replace);
}

fn key(canvas: &Widget, key: gdk::Key, modifiers: gdk::ModifierType) {
    assert_eq!(grid_key(canvas, key, modifiers), glib::Propagation::Stop);
}

const fn cell(row: u32, column: usize) -> Position {
    Position { row, column }
}

#[test]
fn viewport_work_is_bounded_even_near_the_end() {
    const ROW_HEIGHT: i32 = 47;
    assert_eq!(visible_rows(ROW_HEIGHT, 0, ROW_HEIGHT * 3, 500_000), 0..3);
    assert_eq!(
        visible_rows(ROW_HEIGHT, ROW_HEIGHT * 49_997 + 1, ROW_HEIGHT * 3, 50_000),
        49_997..50_000
    );
    assert_eq!(
        visible_rows(ROW_HEIGHT, ROW_HEIGHT * 50 + 1, ROW_HEIGHT * 3, 500_000),
        50..54
    );
}

#[test]
#[should_panic(expected = "grid supports up to 1000000 rows")]
fn rejects_row_count_above_widget_limit() {
    Widget::new(synthetic(crate::ui::MAX_ROWS + 1));
}
