use std::{path::Path, rc::Rc};

use gtk::{gdk, gio, glib, prelude::*};
use slop_media_organizer::{
    grid::{FieldId, Grid, Position, Select},
    library::{Content, Entry, FileId, Playlist, Presence, RootId, Song},
    synthetic::Synthetic,
    tags::{Custom, Kept},
};

use gtk::subclass::prelude::ObjectSubclassIsExt;

use super::{DEFAULT_WIDTH, GUTTER, Widget, visible_rows};
use crate::ui::{opened, press_key, wait_for};

/// A part of the smoke test, with the application of its windows.
type Part = fn(&gtk::Application);

#[test]
#[ignore = "requires a GTK display"]
fn gtk_smoke() {
    crate::ui::set_locale();
    gtk::init().expect("display for GTK smoke test");
    // The tests try read-only cells on purpose. Keep the error bell off the host's speakers.
    gtk::Settings::default()
        .expect("GTK settings")
        .set_gtk_error_bell(false);
    // GTK takes one thread of a process. To run the parts at the same time, start the test several
    // times, each with the name of one part in this variable.
    let only = std::env::var("GTK_SMOKE_PART").ok();
    let app = gtk::Application::builder()
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(None::<&gio::Cancellable>).unwrap();
    let parts: [(&str, Part); 8] = [
        ("grid", |_| edit_a_grid()),
        ("library", crate::ui::library::tests::round_trip),
        ("finding", crate::ui::library::tests::find_files),
        ("arranging", crate::ui::library::tests::arrange),
        ("tagging", crate::ui::library::tests::write_tags),
        ("looking", crate::ui::library::tests::look),
        ("playing", crate::ui::library::tests::play_files),
        ("playlist", crate::ui::library::tests::play_a_playlist),
    ];
    let mut ran = false;
    for (name, part) in parts {
        if only.as_ref().is_none_or(|only| only == name) {
            part(&app);
            ran = true;
        }
    }
    assert!(ran, "no part is called {only:?}");
}

fn edit_a_grid() {
    cancel_first_edit();
    empty_grid();
    accessible_grid();
    first_fit();
    column_dialog();
    fill_while_typing();
    bulk_actions();
    super::split::tests::split_cells();
    super::choose::tests::release_cells();
    crate::ui::editor::tests::open_files();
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

    scroll_and_clip(&viewport, &canvas);
    headings(&canvas);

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

/// F2 and Escape can arrive together, before GTK dispatches Wayland's text-input setup.
fn cancel_first_edit() {
    let canvas = Widget::new(synthetic(1));
    let window = gtk::Window::builder().child(&canvas).build();
    window.present();
    wait_for(|| window.is_active() && canvas.is_drawable());
    canvas.with_grid(|grid| grid.select(cell(0, 1), Select::Replace));
    canvas.activate_action("grid.edit", None).unwrap();
    let entry = canvas.editor().unwrap();
    assert!(editor_key(
        &entry,
        gdk::Key::Escape,
        gdk::ModifierType::empty()
    ));
    drop(entry);
    assert!(canvas.editor().is_none());
    assert!(canvas.has_focus());
    window.close();
}

/// Sort, move, resize and fit columns with the pointer on their headings.
fn headings(canvas: &Widget) {
    let edge = |column: i32| GUTTER + column * DEFAULT_WIDTH;
    let sort = |column| canvas.imp().grid().borrow().sort(column);
    let before = canvas.imp().grid().borrow().cursor();

    drag_heading(canvas, edge(1) - 2, 50);
    let width = || canvas.imp().widths.borrow()[&FieldId(0)];
    assert_eq!(width(), DEFAULT_WIDTH + 50);
    assert!(sort(0).is_none(), "resizing does not sort");
    click(canvas, 2, edge(1) + 50, 10);
    assert!((super::MIN_WIDTH..DEFAULT_WIDTH + 50).contains(&width()));
    let layout = canvas.create_pango_layout(Some("track-050000.flac"));
    assert!(width() >= layout.pixel_size().0 + 2 * super::PADDING);
    canvas.imp().widths.borrow_mut().clear();

    for descending in [Some(false), Some(true), None] {
        drag_heading(canvas, edge(1) + 20, 2);
        assert_eq!(sort(1).map(|sort| sort.descending), descending);
    }
    assert_eq!(canvas.imp().grid().borrow().cursor(), before);

    drag_heading(canvas, edge(1) + 20, 2 * DEFAULT_WIDTH + 100);
    let fields = || {
        let grid = canvas.imp().grid().borrow();
        [0, 1, 2, 3].map(|column| grid.field(column).0)
    };
    assert_eq!(fields(), [0, 2, 3, 1]);
    assert!(sort(3).is_none(), "moving does not sort");
    let drag = controller::<gtk::GestureDrag>(canvas);
    drag.emit_by_name::<()>("drag-begin", &[&f64::from(edge(3) + 20), &10.0f64]);
    drag.emit_by_name::<()>("drag-update", &[&f64::from(-DEFAULT_WIDTH), &0.0f64]);
    key(canvas, gdk::Key::Escape, gdk::ModifierType::empty());
    drag.emit_by_name::<()>("drag-end", &[&f64::from(-DEFAULT_WIDTH), &0.0f64]);
    assert_eq!(fields(), [0, 2, 3, 1], "Escape cancels a move");
    drag_heading(canvas, edge(3) + 20, -2 * DEFAULT_WIDTH);
    assert_eq!(fields(), [0, 1, 2, 3]);

    canvas.activate_action("grid.sort-column", None).unwrap();
    let column = canvas.imp().grid().borrow().cursor().unwrap().column;
    assert!(sort(column).is_some());
}

fn drag_heading(canvas: &Widget, x: i32, distance: i32) {
    let drag = controller::<gtk::GestureDrag>(canvas);
    let distance = f64::from(distance);
    drag.emit_by_name::<()>("drag-begin", &[&f64::from(x), &10.0f64]);
    drag.emit_by_name::<()>("drag-update", &[&distance, &0.0f64]);
    drag.emit_by_name::<()>("drag-end", &[&distance, &0.0f64]);
}

pub(in crate::ui) fn manage_columns_dialog(canvas: &Widget) -> gtk::Window {
    canvas.activate_action("grid.manage-columns", None).unwrap();
    opened("Manage Columns")
}

pub(in crate::ui) fn assert_column_states(canvas: &Widget, note: &str, title_read_only: bool) {
    use slop_media_organizer::{
        folder::{COLUMNS, Column},
        tags::Field,
    };

    wait_for(|| canvas.first_accessible_child().is_some());
    let dialog = manage_columns_dialog(canvas);
    let label = dialog
        .child()
        .and_then(|content| content.first_child()?.next_sibling())
        .and_downcast::<gtk::Label>()
        .unwrap();
    assert_eq!(label.text(), note);
    dialog.close();

    let header = canvas.first_accessible_child().unwrap();
    for (field, expected) in [
        (Column::FileName, true),
        (Column::Tag(Field::Title), title_read_only),
    ] {
        let column = canvas.read_grid(|grid| {
            (0..grid.columns())
                .find(|&column| COLUMNS[grid.field(column).0] == field)
                .unwrap()
        });
        let mut cell = header.first_accessible_child().unwrap();
        for _ in 0..column {
            cell = cell.next_accessible_sibling().unwrap();
        }
        assert_header_read_only(&cell, expected);
    }
}

#[expect(
    unsafe_code,
    reason = "GTK's property value test is only exposed through its C API"
)]
fn assert_header_read_only(header: &gtk::Accessible, expected: bool) {
    use glib::translate::{IntoGlib, ToGlibPtr, from_glib_full};

    assert!(gtk::test_accessible_has_role(
        header,
        gtk::AccessibleRole::ColumnHeader
    ));
    // SAFETY: The live header supplies a valid GtkAccessible pointer. ReadOnly takes a
    // gboolean (a C int), and GTK returns an owned GLib string on mismatch, or NULL.
    let mismatch: Option<glib::GString> = unsafe {
        from_glib_full(gtk::ffi::gtk_test_accessible_check_property(
            header.to_glib_none().0,
            gtk::AccessibleProperty::ReadOnly.into_glib(),
            expected.into_glib(),
        ))
    };
    assert!(
        mismatch.is_none(),
        "expected read-only={expected}: {mismatch:?}"
    );
}

/// Check the name that assistive technology gives the canvas.
#[expect(
    unsafe_code,
    reason = "GTK's property value test is only exposed through its C API"
)]
pub(in crate::ui) fn assert_label(widget: &impl IsA<gtk::Accessible>, expected: &str) {
    use glib::translate::{IntoGlib, ToGlibPtr, from_glib_full};

    let accessible = widget.as_ref();
    let label = std::ffi::CString::new(expected).unwrap();
    // SAFETY: The live widget supplies a valid GtkAccessible pointer. Label takes a C string,
    // which outlives the call, and GTK returns an owned GLib string on mismatch, or NULL.
    let mismatch: Option<glib::GString> = unsafe {
        from_glib_full(gtk::ffi::gtk_test_accessible_check_property(
            accessible.to_glib_none().0,
            gtk::AccessibleProperty::Label.into_glib(),
            label.as_ptr(),
        ))
    };
    assert!(
        mismatch.is_none(),
        "expected the label {expected}: {mismatch:?}"
    );
}

/// The list of columns in the **Manage Columns** dialog.
pub(in crate::ui) fn column_list(dialog: &gtk::Window) -> gtk::ListBox {
    dialog
        .child()
        .and_then(|content| content.first_child())
        .and_downcast::<gtk::ScrolledWindow>()
        .and_then(|scroller| scroller.child()?.first_child())
        .and_downcast::<gtk::ListBox>()
        .unwrap()
}

/// Change the columns in the dialog, and see the grid and the settings file follow.
fn column_dialog() {
    use crate::ui::column_settings::Layout;

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("columns.ini");
    let view = crate::ui::build(folder_grid());
    let canvas = view.canvas;
    canvas.configure_column_settings(path.clone());
    let status = canvas.imp().column_controls.status.upgrade().unwrap();
    assert!(
        !status.is_visible(),
        "a missing settings file is the normal first run"
    );
    let paint = canvas.imp().track_paint();
    let window = gtk::Window::builder()
        .default_width(1180)
        .default_height(720)
        .child(&view.layout)
        .build();
    window.present();
    // All shown columns do not fit in the window, but more than the two that stay do.
    wait_for(|| paint.get().1 > 2);

    let dialog = manage_columns_dialog(&canvas);
    let list = column_list(&dialog);
    let toggle = |row| {
        let row = list.row_at_index(row).unwrap();
        list.emit_by_name::<()>("row-activated", &[&row]);
        let check = row.child().unwrap().first_child();
        check
            .and_downcast::<gtk::CheckButton>()
            .unwrap()
            .is_active()
    };
    let columns = || canvas.imp().grid().borrow().columns();
    let count = i32::try_from(columns()).unwrap();
    // Hide every column but the first two. The fields that start hidden have rows too.
    let shown: Vec<_> = canvas
        .imp()
        .grid()
        .borrow()
        .column_layout()
        .filter(|(field, _)| canvas.imp().grid().borrow().available(*field))
        .map(|(_, shown)| shown)
        .collect();
    for (row, _) in (0..).zip(shown).skip(2).filter(|&(_, shown)| shown) {
        assert!(!toggle(row));
    }
    wait_for(|| paint.get().1 == 2);
    let headers = canvas.first_child().unwrap();
    let row = headers.next_sibling().unwrap();
    assert_eq!(row.observe_children().n_items(), 2);

    assert!(!toggle(0));
    wait_for(|| {
        paint.get().1 == 1
            && Layout::load(&path, &canvas.imp().grid().borrow())
                .is_ok_and(|layout| layout.order.first() == Some(&(FieldId(0), false)))
    });
    assert!(row.parent().is_none());
    let rebuilt_row = canvas.first_child().unwrap().next_sibling().unwrap();
    assert_eq!(rebuilt_row.observe_children().n_items(), 1);
    let grid = canvas.imp().grid().borrow();
    assert_eq!(grid.cursor(), Some(cell(0, 0)));
    assert_eq!(grid.field(0), FieldId(1));
    drop(grid);
    let saved = Layout::load(&path, &canvas.imp().grid().borrow()).unwrap();
    assert_eq!(
        &saved.order[..2],
        &[(FieldId(0), false), (FieldId(1), true)]
    );
    assert!(toggle(1), "the last visible column stays");
    assert_eq!(columns(), 1);

    let order = || -> Vec<_> {
        let grid = canvas.imp().grid().borrow();
        grid.column_layout()
            .map(|(field, _)| field.0)
            .take(3)
            .collect()
    };
    assert!(toggle(0));
    list.select_row(list.row_at_index(0).as_ref());
    let alt = |key| {
        assert!(press_key(&dialog, key, gdk::ModifierType::ALT_MASK));
    };
    alt(gdk::Key::Up);
    assert_eq!(order(), [0, 1, 2]);
    alt(gdk::Key::Down);
    alt(gdk::Key::Down);
    assert_eq!(order(), [1, 2, 0]);
    assert_eq!(list.selected_row().unwrap().index(), 2);
    assert_eq!(canvas.imp().grid().borrow().field(1), FieldId(0));
    dialog.close();

    canvas.set_grid(folder_grid());
    assert_eq!(canvas.imp().grid().borrow().field(0), FieldId(1));
    canvas.activate_action("grid.reset-columns", None).unwrap();
    canvas.flush_column_settings();
    assert_eq!(i32::try_from(columns()), Ok(count));
    let layout = Layout::load(&path, &canvas.imp().grid().borrow()).unwrap();
    assert_eq!(
        layout.order,
        folder_grid().column_layout().collect::<Vec<_>>(),
        "a reset shows the columns that start shown, in their first order"
    );
    assert_eq!(layout.order[0].0, FieldId(0));
    window.close();
}

fn accessible_grid() {
    use gtk::{
        AccessibleProperty as Property, AccessibleRelation as Relation, AccessibleRole as Role,
    };
    let canvas = Widget::new(synthetic(1_000_000));
    canvas.set_margin_start(7);
    canvas.set_margin_top(15);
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
    assert!(gtk::test_accessible_has_relation(&row, Relation::RowIndex));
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

    super::style::tests::widget_origin(&canvas);
    scroll_accessibility(&canvas);
    let original_height = canvas.imp().row_height();
    display_settings(&canvas);
    wait_for(|| canvas.imp().row_height() == original_height);
    let records = folder_grid();
    let count = records.columns();
    assert_ne!(count, 15);
    let old_header = canvas.first_child().unwrap();
    paint.set((0, 0));
    canvas.set_grid(records);
    wait_for(|| paint.get().1 > 0);
    assert!(old_header.parent().is_none());
    assert_eq!(
        canvas.first_child().unwrap().observe_children().n_items() as usize,
        count
    );
    canvas.set_grid(synthetic(0));
    wait_for(|| !gtk::test_accessible_has_relation(&canvas, Relation::ActiveDescendant));
    assert!(
        canvas
            .imp()
            .accessible_rows
            .borrow()
            .iter()
            .skip(1)
            .all(|row| !row.widget.is_visible())
    );
    window.close();
    assert!(canvas.imp().settings_handler.borrow().is_none());
    assert!(canvas.imp().scale_handler.borrow().is_none());
}

fn folder_grid() -> Grid {
    Grid::new(Box::new(slop_media_organizer::folder::Records::new(
        "music".into(),
        vec!["music/a.flac".into()],
        slop_media_organizer::tags::Custom::default(),
    )))
}

#[test]
fn accessible_values() {
    use super::accessibility::{CellData, cell_data};
    assert_eq!(
        cell_data(&folder_grid(), cell(0, 0)),
        CellData {
            label: "File name, row 1, a.flac".into(),
            row: 1,
            selected: true,
            read_only: true,
        }
    );
    assert_eq!(
        cell_data(&synthetic(3), cell(1, 1)),
        CellData {
            label: "Title, row 2, Track 000002".into(),
            row: 2,
            selected: false,
            read_only: false,
        }
    );

    // A sorted playlist shows the numbers of its songs, which are not those of the rows.
    let mut playlist = Playlist::new(Custom::default());
    playlist.add(["b", "a"].map(|name| Song {
        folder: Path::new("/music").into(),
        entry: Rc::new(Entry {
            id: FileId(0),
            root: RootId(0),
            path: name.into(),
            stamp: None,
            content: Content::Unread,
            kept: Kept::default(),
            presence: Presence::Found,
        }),
    }));
    let mut grid = Grid::with_row_selection(Box::new(playlist));
    let label = |grid: &Grid| cell_data(grid, cell(0, 0)).label;
    assert_eq!(label(&grid), "File name, row 1, b");
    grid.sort_by_column(0, false);
    assert_eq!(label(&grid), "File name, row 1, a, number 2");
}

#[test]
fn navigation_reports_changes_once() {
    let mut grid = synthetic(1_000_000);
    let mut navigation = super::accessibility::Navigation::new(&grid);
    assert_eq!(navigation.update(&grid), None);
    grid.select(cell(999_999, 14), Select::Extend);
    assert_eq!(
        navigation.update(&grid).as_deref(),
        Some(
            "Folder, row 1000000, Music / 000. Selected row 1, column 1 through row 1000000, column 15."
        )
    );
    assert_eq!(navigation.update(&grid), None);
    grid.select(cell(999_999, 14), Select::Replace);
    assert_eq!(
        navigation.update(&grid).as_deref(),
        Some("Folder, row 1000000, Music / 000. Selected row 1000000, column 15.")
    );
    assert_eq!(navigation.update(&grid), None);
}

fn scroll_accessibility(canvas: &Widget) {
    let height = canvas.imp().row_height();
    let paint = canvas.imp().track_paint();
    let rows = || {
        let pool = canvas.imp().accessible_rows.borrow();
        assert_eq!(
            pool.len(),
            usize::try_from(canvas.height() / height + 3).unwrap()
        );
        let mut active = pool
            .iter()
            .skip(1)
            .filter(|r| r.widget.is_visible())
            .map(|r| (r.index.unwrap(), r.widget.clone()))
            .collect::<Vec<_>>();
        active.sort_by_key(|r| r.0);
        active
    };
    let original = rows()[1].clone();
    // In-place changes must reach the accessible rows even without a scroll.
    let synced = || {
        canvas.imp().accessible_rows.borrow()[1].revision == Some(canvas.imp().grid_revision.get())
    };
    canvas.with_grid(|grid| grid.select(cell(0, 1), Select::Replace));
    wait_for(synced);
    canvas.update_source::<Synthetic, _>(|source| *source = Synthetic::new(1_000_000));
    wait_for(synced);
    canvas.imp().run_bulk(|grid| {
        grid.select(cell(0, 0), Select::Replace);
        0
    });
    wait_for(synced);
    let adjustment = canvas.vadjustment().unwrap();
    adjustment.set_value(f64::from(height));
    wait_for(|| paint.get().0 == 1);
    assert_eq!(rows().into_iter().find(|r| r.0 == 1), Some(original));
    adjustment.set_value(f64::MAX);
    wait_for(|| paint.get().0 > 999_900);
    let actual = rows().into_iter().map(|r| r.0).collect::<Vec<_>>();
    let expected = std::iter::once(0)
        .chain(paint.get().0..1_000_000)
        .collect::<Vec<_>>();
    assert_eq!(actual, expected);
    assert!(gtk::test_accessible_has_relation(
        canvas,
        gtk::AccessibleRelation::ActiveDescendant
    ));
}

fn display_settings(canvas: &Widget) {
    let settings = canvas.settings();
    assert!(canvas.imp().settings_handler.borrow().is_some());
    let surface = canvas.native().unwrap().surface().unwrap();
    assert_eq!(
        canvas.imp().scale_handler.borrow().as_ref().unwrap().0,
        surface
    );
    let font = settings.gtk_font_name();
    let theme = settings.gtk_theme_name();
    let paint = canvas.imp().track_paint();
    paint.set((0, 0));
    settings.set_gtk_font_name(Some("Sans 10"));
    canvas.queue_draw();
    wait_for(|| paint.get().1 > 0);
    let small = canvas.imp().row_height();
    let adjustment = canvas.vadjustment().unwrap();
    adjustment.set_value(123.25 * f64::from(small));
    wait_for(|| paint.get().0 == 123);
    let before = adjustment.value() / f64::from(small);
    settings.set_gtk_font_name(Some("Sans 36"));
    wait_for(|| canvas.imp().row_height() > small);
    let tall = canvas.imp().row_height();
    assert!((adjustment.value() / f64::from(tall) - before).abs() < 0.0001);
    assert!(tall > canvas.create_pango_layout(Some("Mg")).pixel_size().1);
    canvas.vadjustment().unwrap().set_value(0.0);
    assert_eq!(canvas.imp().hit_row(2 * tall - 1), Some(0));
    assert_eq!(canvas.imp().hit_row(2 * tall), Some(1));
    settings.set_gtk_font_name(font.as_deref());

    settings.set_gtk_theme_name(Some("HighContrast"));
    let palette = super::Palette::new(canvas, crate::ui::appearance::Panel::Files);
    #[expect(deprecated, reason = "verify the GTK 4.14 named theme fallback")]
    let accent = {
        let style = canvas.style_context();
        style
            .lookup_color("accent_color")
            .or_else(|| style.lookup_color("accent_bg_color"))
            .or_else(|| style.lookup_color("theme_selected_bg_color"))
    };
    assert_eq!(
        Some(palette.selection),
        accent.map(|accent| accent.with_alpha(0.25))
    );
    assert_ne!(palette.cursor, palette.background);
    assert_ne!(palette.background, palette.line);
    let provider = gtk::CssProvider::new();
    provider.load_from_string("@define-color accent_color #123456; @define-color warning_color #fedcba; @define-color borders #abcdef;");
    let display = gtk::prelude::WidgetExt::display(canvas);
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_USER + 1,
    );
    let palette = super::Palette::new(canvas, crate::ui::appearance::Panel::Files);
    let accent = gdk::RGBA::parse("#123456").unwrap();
    assert_eq!(palette.selection, accent.with_alpha(0.25));
    assert_eq!(palette.pending, gdk::RGBA::parse("#fedcba").unwrap());
    assert_eq!(palette.line, gdk::RGBA::parse("#abcdef").unwrap());
    gtk::style_context_remove_provider_for_display(&display, &provider);
    settings.set_gtk_theme_name(theme.as_deref());
}

fn first_fit() {
    let view = crate::ui::build(folder_grid());
    let canvas = view.canvas;
    let window = gtk::Window::builder()
        .default_width(1180)
        .child(&view.layout)
        .build();
    window.present();
    wait_for(|| canvas.width() > GUTTER + 7 * DEFAULT_WIDTH);
    click(&canvas, 2, GUTTER + 7 * DEFAULT_WIDTH, 10);
    let imp = canvas.imp();
    assert_eq!(imp.widths.borrow()[&FieldId(6)], super::MIN_WIDTH);
    assert_eq!(
        imp.tip_at(GUTTER + 6 * DEFAULT_WIDTH + 5, 10, false)
            .unwrap()
            .0,
        "Total tracks"
    );
    assert_eq!(
        imp.tip_at(GUTTER + 5, 10, false).unwrap().0,
        "File name (read-only)"
    );
    window.close();
}

fn fill_while_typing() {
    let view = crate::ui::build(synthetic(4));
    let canvas = view.canvas;
    let window = gtk::Window::builder().child(&view.layout).build();
    window.present();
    wait_for(|| window.is_active() && canvas.is_drawable());
    canvas.with_grid(|grid| grid.select(cell(0, 1), Select::Replace));
    let entry = edit(&canvas);
    entry.set_text("Typed");
    assert!(editor_key(
        &entry,
        gdk::Key::d,
        gdk::ModifierType::CONTROL_MASK
    ));
    assert_finished(&canvas, cell(0, 1), "Typed");
    canvas.with_grid(|grid| {
        assert_eq!(grid.text(cell(3, 1)), "Typed");
        assert_eq!(grid.undo(), 3);
        assert_eq!(grid.text(cell(0, 1)), "Typed");
        assert_eq!(grid.undo(), 1);
    });
    let toolbar = view.layout.last_child().unwrap();
    toolbar.first_child().unwrap().grab_focus();
    toolbar
        .activate_action("grid.clear-visible-tags", None)
        .unwrap();
    assert!(canvas.has_focus());
    window.close();
}

fn bulk_actions() {
    use crate::ui::apply_dialog as apply;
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

    let status = || canvas.imp().edit_status.upgrade().unwrap().text();
    let selected =
        |canvas: &Widget| canvas.with_grid(|grid| grid.selected_ranges().collect::<Vec<_>>());
    canvas.activate_action("grid.select-all", None).unwrap();
    assert_eq!(selected(&canvas), [(cell(0, 0), cell(3, 14))]);
    canvas.with_grid(|grid| grid.select(cell(0, 1), Select::Replace));
    canvas.activate_action("grid.clear", None).unwrap();
    assert!(canvas.with_grid(|grid| grid.text(cell(0, 1)).is_empty()));
    canvas
        .activate_action("grid.clear-visible-tags", None)
        .unwrap();
    assert!(canvas.with_grid(|grid| grid.text(cell(0, 2)).is_empty()));
    assert!(canvas.with_grid(|grid| !grid.text(cell(1, 2)).is_empty()));
    while canvas.with_grid(Grid::undo) > 0 {}
    canvas.activate_action("grid.undo", None).unwrap();
    assert_eq!(status(), "No unsaved change to undo.");
    cell_menu(&canvas);
    window.close();
}

/// A right-click outside the selection selects the cell. Cut copies the active range and clears
/// exactly those cells.
fn cell_menu(canvas: &Widget) {
    canvas.with_grid(|grid| grid.select(cell(0, 1), Select::Replace));
    let (x, y, width) = canvas.imp().cell_bounds(cell(2, 2));
    button(canvas, gdk::BUTTON_SECONDARY).emit_by_name::<()>(
        "pressed",
        &[&1i32, &f64::from(x + width / 2), &f64::from(y + 4)],
    );
    let selected = canvas.with_grid(|grid| grid.selected_ranges().collect::<Vec<_>>());
    assert_eq!(selected, [(cell(2, 2), cell(2, 2))]);
    let menu = canvas.imp().context_menu.get().cloned().expect("cell menu");
    let model = menu.menu_model().unwrap();
    let attribute = |item, name| {
        model
            .item_attribute_value(item, name, None)
            .and_then(|value| value.get::<String>())
            .unwrap()
    };
    let items: Vec<_> = (0..model.n_items())
        .map(|item| (attribute(item, "label"), attribute(item, "action")))
        .collect();
    assert_eq!(
        items,
        [
            ("Cut".into(), "grid.cut".into()),
            ("Copy".into(), "grid.copy".into()),
            ("Paste".into(), "grid.paste".into())
        ]
    );

    let before = canvas.with_grid(|grid| grid.text(cell(2, 2)).into_owned());
    assert_ne!(before, "");
    // The menu's own action name reaches the grid from where the menu sits.
    menu.activate_action(&attribute(0, "action"), None).unwrap();
    menu.popdown();
    assert!(canvas.with_grid(|grid| grid.text(cell(2, 2)).is_empty()));
    assert_eq!(
        canvas.imp().edit_status.upgrade().unwrap().text(),
        "Cut active range · 1 cell changed"
    );
    canvas.with_grid(|grid| grid.select(cell(3, 2), Select::Replace));
    canvas.activate_action("grid.paste", None).unwrap();
    wait_for(|| canvas.with_grid(|grid| grid.text(cell(3, 2)) == before));
    while canvas.with_grid(Grid::undo) > 0 {}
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
        "grid.manage-columns",
        "grid.reset-columns",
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

    typing(canvas);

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

/// Typing opens an empty editor over the cell, which keeps its value until text is entered.
fn typing(canvas: &Widget) {
    use gdk::{Key, ModifierType as Mod};

    let before = canvas.imp().grid().borrow().text(cell(0, 1)).into_owned();
    for start in [Key::x, Key::dead_acute] {
        key(canvas, start, Mod::empty());
        let entry = canvas.editor().expect("typing opens the editor");
        assert_eq!(entry.text(), "");
        assert!(editor_key(&entry, Key::Down, Mod::empty()));
        assert_finished(canvas, cell(0, 1), &before);
        assert_eq!(canvas.imp().grid().borrow().cursor(), Some(cell(1, 1)));
        key(canvas, Key::Up, Mod::empty());
    }
    assert_eq!(
        grid_key(canvas, Key::x, Mod::CONTROL_MASK),
        glib::Propagation::Proceed
    );

    key(canvas, Key::x, Mod::empty());
    let entry = canvas.editor().unwrap();
    entry.set_text("x");
    entry.set_text("");
    entry.emit_activate();
    assert_finished(canvas, cell(0, 1), "");
    canvas.activate_action("grid.undo", None).unwrap();
    assert_finished(canvas, cell(0, 1), &before);
}

fn click_selection(canvas: &Widget) {
    let second_column = GUTTER + DEFAULT_WIDTH + 10;
    let third_row = canvas.imp().row_height() + 2 * canvas.imp().row_height() + 10;
    click(canvas, 1, second_column, third_row);
    assert_eq!(canvas.imp().grid().borrow().cursor(), Some(cell(2, 1)));

    click(canvas, 1, 10, third_row);
    assert!(canvas.imp().grid().borrow().is_selected(cell(2, 14)));
    assert!(!canvas.imp().grid().borrow().is_selected(cell(3, 14)));

    // Headings sort, so a click on one leaves the selection alone.
    for x in [second_column, 10] {
        click(canvas, 1, x, 10);
        assert!(canvas.imp().grid().borrow().is_selected(cell(2, 14)));
        assert_eq!(canvas.imp().grid().borrow().cursor(), Some(cell(2, 1)));
    }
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

pub(super) fn click(canvas: &Widget, count: i32, x: i32, y: i32) {
    button(canvas, gdk::BUTTON_PRIMARY)
        .emit_by_name::<()>("pressed", &[&count, &f64::from(x), &f64::from(y)]);
}

/// The click gesture for a mouse button.
fn button(canvas: &Widget, button: u32) -> gtk::GestureClick {
    let controllers = canvas.observe_controllers();
    (0..controllers.n_items())
        .filter_map(|index| controllers.item(index).and_downcast::<gtk::GestureClick>())
        .find(|gesture| gesture.button() == button)
        .expect("click gesture")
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

/// Pointer and key input for tests of windows that contain a canvas.
pub(in crate::ui) mod input {
    use gtk::{gdk, prelude::*, subclass::prelude::*};
    use slop_media_organizer::grid::Position;

    use super::{super::PADDING, Widget, button, click, drag_heading, grid_key};

    /// The middle of a cell, in widget coordinates.
    fn point(canvas: &Widget, row: u32, column: usize) -> (i32, i32) {
        let imp = canvas.imp();
        let (x, y, width) = imp.cell_bounds(Position { row, column });
        (x + width / 2, y + imp.row_height() / 2)
    }

    /// Whether a display row is entirely between the headings and the end of the canvas.
    pub(in crate::ui) fn row_in_view(canvas: &Widget, row: u32) -> bool {
        let imp = canvas.imp();
        let (_, y, _) = imp.cell_bounds(Position { row, column: 0 });
        y >= imp.row_height() && y + imp.row_height() <= canvas.height()
    }

    /// Whether the column is wide enough for the whole text of a cell and in view.
    pub(in crate::ui) fn text_in_view(canvas: &Widget, row: u32, column: usize) -> bool {
        let position = Position { row, column };
        let text = canvas.read_grid(|grid| grid.text(position).into_owned());
        let text = canvas.create_pango_layout(Some(&text)).pixel_size().0;
        let (x, _, width) = canvas.imp().cell_bounds(position);
        text + 2 * PADDING <= width && x + width <= canvas.width()
    }

    /// Click a display row with the primary button.
    pub(in crate::ui) fn click_row(canvas: &Widget, row: u32) {
        let (x, y) = point(canvas, row, 0);
        click(canvas, 1, x, y);
    }

    /// Press the primary button twice over a display row, opening it.
    pub(in crate::ui) fn double_click_row(canvas: &Widget, row: u32) {
        let (x, y) = point(canvas, row, 0);
        click(canvas, 1, x, y);
        click(canvas, 2, x, y);
    }

    /// Do what Enter does in the canvas.
    pub(in crate::ui) fn enter(canvas: &Widget) {
        canvas.activate_action("grid.open", None).unwrap();
    }

    /// Press the secondary button over a display row, opening the context menu.
    pub(in crate::ui) fn right_click_row(canvas: &Widget, row: u32) -> gtk::PopoverMenu {
        right_click(canvas, point(canvas, row, 0))
    }

    /// Press the secondary button over the first heading.
    pub(in crate::ui) fn right_click_heading(canvas: &Widget) -> gtk::PopoverMenu {
        right_click(canvas, (canvas.imp().row_height() / 2, 2))
    }

    fn right_click(canvas: &Widget, (x, y): (i32, i32)) -> gtk::PopoverMenu {
        button(canvas, gdk::BUTTON_SECONDARY)
            .emit_by_name::<()>("pressed", &[&1i32, &f64::from(x), &f64::from(y)]);
        canvas
            .imp()
            .context_menu
            .get()
            .cloned()
            .expect("context menu")
    }

    /// The tip shown when the pointer rests on a cell, if it has one.
    pub(in crate::ui) fn tip(canvas: &Widget, row: u32, column: usize) -> Option<String> {
        let (x, y) = point(canvas, row, column);
        canvas.imp().tip_at(x, y, false).map(|(text, _)| text)
    }

    /// Press a key in the canvas and return whether the canvas handled it.
    pub(in crate::ui) fn press(
        canvas: &Widget,
        key: gdk::Key,
        modifiers: gdk::ModifierType,
    ) -> bool {
        grid_key(canvas, key, modifiers) == gtk::glib::Propagation::Stop
    }

    /// Press Escape in a window, where the focused widget leaves it to the window.
    pub(in crate::ui) fn escape(window: &gtk::Window) {
        let controllers = window.observe_controllers();
        let mut keys = (0..controllers.n_items()).filter_map(|index| {
            let controller = controllers.item(index);
            controller.and_downcast::<gtk::EventControllerKey>()
        });
        let key: [&dyn ToValue; 3] = [&gdk::Key::Escape, &0u32, &gdk::ModifierType::empty()];
        assert!(keys.any(|keys| keys.emit_by_name("key-pressed", &key)));
    }

    /// Click the heading of a display column, which sorts by it.
    pub(in crate::ui) fn click_heading(canvas: &Widget, column: usize) {
        let (x, _) = point(canvas, 0, column);
        drag_heading(canvas, x, 2);
    }

    /// Drag the heading of a display column sideways by `distance` pixels, moving it.
    pub(in crate::ui) fn drag_column(canvas: &Widget, column: usize, distance: i32) {
        let (x, _) = point(canvas, 0, column);
        drag_heading(canvas, x, distance);
    }
}
