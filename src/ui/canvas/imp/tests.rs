mod choose;
mod credits;
mod lyrics;
mod split;
mod tree;

use std::{path::Path, rc::Rc};

use gtk::{gdk, gio, glib, prelude::*};
use media_organizer::{
    folder::Column,
    grid::{FieldId, Grid, Position, Select},
    library::{Content, Entry, FileId, Playlist, Presence, RootId, Song},
    synthetic::Synthetic,
    tags::{Custom, Field, Kept},
};

use gtk::subclass::prelude::ObjectSubclassIsExt;

pub(in crate::ui) use super::column_dialog::tests::choose as choose_preset;
use super::{DEFAULT_WIDTH, GUTTER, Widget, input::starts_text, visible_rows};
use crate::ui::{opened, testing::field, wait_for};

/// A part of the smoke test, with the application of its windows.
type Part = fn(&gtk::Application);

#[test]
#[ignore = "requires a GTK display"]
fn gtk_smoke() {
    #[cfg(windows)]
    crate::ui::library::tests::smtc::identify();
    crate::ui::set_locale();
    let numbers = std::env::var("LC_NUMERIC");
    assert_eq!(numbers.as_deref(), Ok("C"), "Java looks there");
    gtk::init().expect("display for GTK smoke test");
    crate::ui::keep_inspector_closed();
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
    let parts: &[(&str, Part)] = &[
        ("grid", |_| edit_a_grid()),
        ("library", crate::ui::library::tests::round_trip),
        ("finding", crate::ui::library::tests::find_files),
        ("arranging", crate::ui::library::tests::arrange),
        ("defining", crate::ui::library::tests::define_tags),
        ("tagging", crate::ui::library::tests::write_tags),
        ("filling", crate::ui::library::tests::fill_in_tags),
        ("looking", crate::ui::library::tests::look),
        ("playing", crate::ui::library::tests::play_files),
        ("equalizing", crate::ui::library::tests::equalize),
        ("watching", crate::ui::library::tests::play_videos),
        ("visualizing", crate::ui::library::tests::visualize),
        ("rating", crate::ui::library::tests::rate_songs),
        ("playlist", crate::ui::library::tests::play_a_playlist),
        ("renaming", crate::ui::library::tests::rename_files),
        ("converting", crate::ui::library::tests::convert_files),
        ("ripping", crate::ui::library::tests::rip_songs),
        ("deleting", crate::ui::library::tests::delete_files),
        ("dividing", crate::ui::library::tests::divide_recordings),
        ("updating", crate::ui::library::tests::update),
        ("picturing", crate::ui::library::tests::take_pictures),
        // Last when run in one process. It changes the language for the rest of the process.
        ("translating", crate::ui::library::tests::translate),
    ];
    let mut ran = false;
    for &(name, part) in parts {
        if only.as_ref().is_none_or(|only| only == name) {
            part(&app);
            ran = true;
        }
    }
    assert!(ran, "no part is called {only:?}");
}

/// The keys for GTK's inspector open nothing.
fn press_inspector_keys() {
    let window = gtk::Window::new();
    let before = gtk::Window::list_toplevels();
    for show in [false, true] {
        assert!(window.emit_enable_debugging(show));
        assert_eq!(gtk::Window::list_toplevels(), before);
    }
    window.destroy();
}

fn edit_a_grid() {
    press_inspector_keys();
    cancel_first_edit();
    empty_grid();
    accessible_grid();
    tree::round_trip();
    first_fit();
    picture_links();
    super::column_dialog::tests::arrange_columns();
    fill_while_typing();
    bulk_actions();
    split::split_cells();
    credits::edit_credits();
    crate::ui::cells::pictures::tests::edit_pictures();
    lyrics::edit_lyrics();
    choose::release_cells();
    super::row_drag::tests::drag_cells_and_rows();
    long_texts();
    crate::ui::editor::tests::open_files();
    let view = crate::ui::build(synthetic(50_000));
    let layout = view.frame.layout;
    let canvas = view.canvas;
    let viewport = canvas
        .parent()
        .and_downcast::<gtk::ScrolledWindow>()
        .unwrap();
    let toolbar = layout.last_child().expect("toolbar");
    let undo = crate::ui::widgets::<gtk::Button>(&toolbar).remove(0);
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

    edit_focus(&canvas, &window, &undo);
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
    assert_eq!(canvas.imp().grid().cursor(), Some(cell(49_999, 14)));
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
    let sort = |column| canvas.imp().grid().sort(column);
    let before = canvas.imp().grid().cursor();

    let width = || {
        let widths = canvas.imp().widths.borrow();
        widths.get(&FieldId(0)).copied().unwrap_or(DEFAULT_WIDTH)
    };
    // The pointer often moves a little during a double-click. That is no drag yet.
    for distance in [0, 1] {
        drag_heading(canvas, edge(1) - 2, distance);
        assert_eq!(width(), DEFAULT_WIDTH);
    }
    drag_heading(canvas, edge(1) - 2, 50);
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
    assert_eq!(canvas.imp().grid().cursor(), before);

    // Ctrl adds a column to the sort. Shift selects all from the first one.
    let release = |column, modifiers| {
        emit_drag(canvas, "drag-begin", edge(column) + 20, 10);
        canvas.imp().release_heading(modifiers);
    };
    release(1, gdk::ModifierType::empty());
    release(2, gdk::ModifierType::CONTROL_MASK);
    assert!(sort(1).is_some() && sort(2).is_some());
    canvas.with_grid(|grid| grid.set_sorting([]));
    let rows = canvas.with_grid(|grid| grid.rows());
    for (column, first, last) in [(1, 1, 1), (3, 1, 3), (0, 0, 1)] {
        release(column, gdk::ModifierType::SHIFT_MASK);
        let selected = canvas.with_grid(|grid| grid.selected_ranges().collect::<Vec<_>>());
        assert_eq!(selected, [(cell(0, first), cell(rows - 1, last))]);
    }
    assert!((0..4).all(|column| sort(column).is_none()));

    // Past the middle of the last column.
    drag_heading(canvas, edge(1) + 20, 11 * DEFAULT_WIDTH / 4);
    let fields = || {
        let grid = canvas.imp().grid();
        [0, 1, 2, 3].map(|column| grid.field(column).0)
    };
    assert_eq!(fields(), [0, 2, 3, 1]);
    assert!(sort(3).is_none(), "moving does not sort");
    emit_drag(canvas, "drag-begin", edge(3) + 20, 10);
    emit_drag(canvas, "drag-update", -DEFAULT_WIDTH, 0);
    key(canvas, gdk::Key::Escape, gdk::ModifierType::empty());
    emit_drag(canvas, "drag-end", -DEFAULT_WIDTH, 0);
    assert_eq!(fields(), [0, 2, 3, 1], "Escape cancels a move");
    drag_heading(canvas, edge(3) + 20, -2 * DEFAULT_WIDTH);
    assert_eq!(fields(), [0, 1, 2, 3]);

    canvas.activate_action("grid.sort-column", None).unwrap();
    let column = canvas.imp().grid().cursor().unwrap().column;
    assert!(sort(column).is_some());
}

fn drag_heading(canvas: &Widget, x: i32, distance: i32) {
    emit_drag(canvas, "drag-begin", x, 10);
    emit_drag(canvas, "drag-update", distance, 0);
    emit_drag(canvas, "drag-end", distance, 0);
}

/// Tell everything that follows a drag of the canvas about it, as a pointer does.
pub(super) fn emit_drag(canvas: &Widget, name: &str, x: i32, y: i32) {
    let controllers = canvas.observe_controllers();
    let drags = (0..controllers.n_items())
        .filter_map(|index| controllers.item(index).and_downcast::<gtk::GestureDrag>());
    for drag in drags.collect::<Vec<_>>() {
        drag.emit_by_name::<()>(name, &[&f64::from(x), &f64::from(y)]);
    }
}

pub(in crate::ui) fn manage_columns_dialog(canvas: &Widget) -> gtk::Window {
    canvas.activate_action("grid.manage-columns", None).unwrap();
    opened(&format!("Manage Columns · {}", canvas.imp().table().name()))
}

pub(in crate::ui) fn assert_column_states(canvas: &Widget, table: &str, title_read_only: bool) {
    use media_organizer::{
        folder::{COLUMNS, Column},
        tags::Field,
    };

    wait_for(|| canvas.first_accessible_child().is_some());
    let dialog = manage_columns_dialog(canvas);
    let title = format!("Manage Columns · {table}");
    assert_eq!(dialog.title().as_deref(), Some(&*title));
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
    crate::ui::widgets(dialog).remove(0)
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

pub(super) fn folder_grid() -> Grid {
    grid_of(vec!["music/a.flac".into()])
}

pub(super) fn grid_of(files: Vec<std::path::PathBuf>) -> Grid {
    Grid::new(Box::new(media_organizer::folder::Records::new(
        "music".into(),
        files,
        media_organizer::tags::Custom::default(),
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
            within: None,
        }),
    }));
    let mut grid = Grid::with_row_selection(Box::new(playlist));
    let label = |grid: &Grid| cell_data(grid, cell(0, 0)).label;
    assert_eq!(label(&grid), "File name, row 1, b");
    grid.sort_by_column(0, false);
    assert_eq!(label(&grid), "File name, row 1, a, number 2");
    // A song without a title shows its file name there.
    let title = field(Column::Tag(Field::Title)).0;
    let title = cell_data(&grid, cell(0, title)).label;
    assert_eq!(title, "Title, row 1, empty, a, number 2");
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
    let synced =
        || canvas.imp().accessible_rows.borrow()[1].revision == Some(canvas.cells().revision());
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
        Some(palette.selection.color),
        accent.map(|accent| accent.with_alpha(0.25))
    );
    assert_ne!(palette.cursor, palette.background);
    assert!(!palette.fills_highlight(), "it would seem to be selected");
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
    assert_eq!(palette.selection.color, accent.with_alpha(0.25));
    assert_eq!(palette.pending, gdk::RGBA::parse("#fedcba").unwrap());
    assert_eq!(palette.line, gdk::RGBA::parse("#abcdef").unwrap());
    gtk::style_context_remove_provider_for_display(&display, &provider);
    settings.set_gtk_theme_name(theme.as_deref());
}

fn picture_links() {
    use lofty::{config::WriteOptions, id3::v2::Id3v2Tag, picture::Picture, tag::TagExt};
    use media_organizer::{
        folder::{Records, pictures::Source},
        grid::RecordId,
        tags,
    };

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.mp3");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.mp3");
    std::fs::copy(fixture, &path).unwrap();
    let mut tag = Id3v2Tag::new();
    tag.insert_picture(
        Picture::unchecked(vec![1; 16])
            .description("Front".to_owned())
            .build(),
    );
    tag.save_to_path(&path, WriteOptions::new()).unwrap();
    let custom = Custom::default();
    let mut files = Records::new(dir.path().into(), vec!["song.mp3".into()], custom.clone())
        .with_library(vec![Some(Kept::default())]);
    files.set(RecordId(0), tags::read(&path, &custom));
    let mut grid = Grid::new(Box::new(files));
    let pictures = field(Column::Tag(Field::Pictures));
    assert!(grid.available(pictures));
    assert!(
        grid.column_layout()
            .any(|(f, shown)| f == pictures && !shown)
    );
    grid.set_column_layout([(pictures, true)]);
    let at = cell(0, 0);
    assert_eq!(grid.text(at), "Front");
    assert!(!grid.read_only_field(pictures));
    assert!(!grid.editable(grid.cell(at)));
    let canvas = Widget::new(grid);
    let window = gtk::Window::builder()
        .child(&canvas)
        .default_width(500)
        .build();
    window.present();
    wait_for(|| canvas.is_drawable());
    let imp = canvas.imp();
    let (x, y, w) = imp.cell_bounds(at);
    let middle = y + imp.row_height() / 2;
    assert_eq!(imp.picture_at(x + 12, middle), Some(at));
    assert_eq!(imp.picture_at(x + 38, middle), Some(at));
    assert_eq!(imp.picture_at(x + w - 12, middle), None);
    let source = imp.picture_of(at).unwrap();
    assert!(matches!(&source, Source::First(first) if *first == path));
    assert_eq!(&*source.read().unwrap(), &[1; 16]);
    canvas.with_grid(|grid| grid.select(at, Select::Replace));
    imp.popup_menu_at_cursor();
    let model = imp.context_menu.get().unwrap().menu_model().unwrap();
    let labels = (0..model.n_items()).filter_map(|item| {
        let label = model.item_attribute_value(item, gio::MENU_ATTRIBUTE_LABEL, None);
        label?.get::<String>()
    });
    let labels: Vec<_> = labels.collect();
    assert_eq!(labels, ["Open Picture", "Edit Pictures"]);
    imp.close_menu();
    let tip = imp.tip_at(0, 0, true).unwrap().0;
    assert_eq!(tip, "Front\nPress Enter to edit the pictures");
    window.close();
}

fn first_fit() {
    let view = crate::ui::build(folder_grid());
    let canvas = view.canvas;
    let window = gtk::Window::builder()
        .default_width(1180)
        .child(&view.frame.layout)
        .build();
    window.present();
    wait_for(|| canvas.is_drawable());
    let imp = canvas.imp();
    let total = FieldId(6);
    let bounds = || imp.columns(&imp.grid()).bounds(6, 0);
    let (x, width) = bounds();
    assert!(width < DEFAULT_WIDTH, "a number needs little room");
    click(&canvas, 2, x + width, 10);
    assert_eq!(imp.widths.borrow()[&total], super::MIN_WIDTH);
    assert_eq!(
        imp.tip_at(bounds().0 + 5, 10, false).unwrap().0,
        "Total tracks"
    );
    assert_eq!(
        imp.tip_at(GUTTER + 5, 10, false).unwrap().0,
        "File name (read-only)"
    );
    let menu = input::right_click_heading(&canvas);
    let tip = || imp.tip_at(GUTTER + 5, 10, false);
    assert_eq!(tip(), None, "it could cover the menu");
    menu.popdown();
    wait_for(|| tip().is_some());
    window.close();
}

fn fill_while_typing() {
    let view = crate::ui::build(synthetic(4));
    let canvas = view.canvas;
    let window = gtk::Window::builder().child(&view.frame.layout).build();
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
    let toolbar = view.frame.layout.last_child().unwrap();
    let undo = crate::ui::widgets::<gtk::Button>(&toolbar).remove(0);
    undo.grab_focus();
    undo.activate_action("grid.clear-visible-tags", None)
        .unwrap();
    assert!(canvas.has_focus());
    window.close();
}

fn bulk_actions() {
    use crate::ui::apply_dialog as apply;
    let view = crate::ui::build(synthetic(4));
    let canvas = view.canvas;
    let window = gtk::Window::builder().child(&view.frame.layout).build();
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
    assert_eq!(canvas.cells().status().text(), "2 cells changed");
    canvas.activate_action("grid.undo", None).unwrap();
    assert!(canvas.with_grid(|grid| grid.text(cell(3, 1)) != "Second sentence. Next"));
    canvas.activate_action("grid.redo", None).unwrap();
    assert!(canvas.with_grid(|grid| grid.text(cell(3, 1)) == "Second sentence. Next"));

    let status = || canvas.cells().status().text();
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
    menu_height(&canvas);
    window.close();
}

/// Texts that are too long for a text field are not cut off without a word.
fn long_texts() {
    let view = crate::ui::build(synthetic(1));
    let canvas = view.canvas;
    let window = gtk::Window::builder().child(&view.frame.layout).build();
    window.present();
    wait_for(|| window.is_active() && canvas.is_drawable());
    let status = || canvas.cells().status().text();
    let value = || canvas.with_grid(|grid| grid.text(cell(0, 1)).into_owned());
    let set = |text: &str| {
        canvas.with_grid(|grid| {
            grid.select(cell(0, 1), Select::Replace);
            grid.fill(text);
        });
    };
    let edit = || {
        canvas.activate_action("grid.edit", None).unwrap();
        canvas.editor()
    };
    let refused = "The cell was not changed, as the text is too long";

    // The longest one that can be edited, with a character of three bytes at its end.
    let fits = format!("{}愛", "a".repeat(65_527));
    set(&fits);
    let entry = edit().unwrap();
    entry.delete_text(0, 1);
    assert!(canvas.imp().finish_edit(true));
    assert_eq!(value(), fits[1..]);

    let long = format!("{}!", "愛".repeat(23_000));
    set(&long);
    assert!(edit().is_none());
    assert!(status().starts_with("This text is too long to edit in its cell."));

    // A long text that is pasted, also if some of it is deleted then.
    set("short");
    let entry = edit().unwrap();
    entry.set_text(&long);
    entry.delete_text(0, 10_000);
    assert!(!canvas.imp().finish_edit(true));
    assert!(status().starts_with(refused), "{}", status());
    assert_eq!(value(), "short");
    let entry = edit().unwrap();
    entry.set_text(&long);
    entry.set_text("");
    entry.set_text("other");
    assert!(canvas.imp().finish_edit(true));
    assert_eq!(value(), "other");

    canvas.activate_action("grid.fill", None).unwrap();
    let dialog = opened("Fill with Value");
    crate::ui::widgets::<gtk::Entry>(&dialog)[0].set_text(&long);
    crate::ui::testing::button(dialog.upcast_ref(), "Apply")
        .unwrap()
        .emit_clicked();
    let error = "This text is too long, so its end may be missing.";
    assert!(
        crate::ui::widgets::<gtk::Label>(&dialog)
            .iter()
            .any(|label| label.text() == error)
    );
    assert_eq!(value(), "other");
    dialog.close();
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
    let sections = menu.menu_model().unwrap();
    assert!(sections.n_items() > 1, "the columns follow");
    let model = sections.item_link(0, "section").unwrap();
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
            ("Paste".into(), "grid.paste".into()),
            ("Select All".into(), "grid.select-all".into())
        ]
    );

    let before = canvas.with_grid(|grid| grid.text(cell(2, 2)).into_owned());
    assert_ne!(before, "");
    // The menu's own action name reaches the grid from where the menu sits.
    menu.activate_action(&attribute(0, "action"), None).unwrap();
    menu.popdown();
    assert!(canvas.with_grid(|grid| grid.text(cell(2, 2)).is_empty()));
    assert_eq!(
        canvas.cells().status().text(),
        "Cut active range · 1 cell changed"
    );
    canvas.with_grid(|grid| grid.select(cell(3, 2), Select::Replace));
    canvas.activate_action("grid.paste", None).unwrap();
    wait_for(|| canvas.with_grid(|grid| grid.text(cell(3, 2)) == before));
    while canvas.with_grid(Grid::undo) > 0 {}
}

/// A menu has room for all its entries, also when it opens again. GTK adds the lines between its
/// sections later than it opens it.
fn menu_height(canvas: &Widget) {
    for _ in 0..3 {
        let menu = input::right_click_row(canvas, 1);
        wait_for(|| {
            let lines = crate::ui::widgets::<gtk::Separator>(&menu);
            let (_, needed, ..) = menu.measure(gtk::Orientation::Vertical, -1);
            !lines.is_empty() && menu.surface().unwrap().height() == needed
        });
        menu.popdown();
        wait_for(|| !menu.is_visible());
    }
}

/// An empty grid draws its headings and lets keys and commands pass without a cursor.
fn empty_grid() {
    use gdk::{Key, ModifierType as Mod};

    let view = crate::ui::build(synthetic(0));
    let layout = view.frame.layout;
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
    assert_eq!(canvas.imp().grid().cursor(), None);
    paint.set((u32::MAX, usize::MAX));
    canvas.queue_draw();
    wait_for(|| paint.get() == (0, 0));
    window.close();
}

pub(super) fn synthetic(rows: u32) -> Grid {
    Grid::new(Box::new(Synthetic::new(rows)))
}

fn edit_focus(canvas: &Widget, window: &gtk::Window, undo: &gtk::Button) {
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
    assert_eq!(canvas.imp().grid().cursor(), Some(cell(0, 2)));

    let entry = edit(canvas);
    entry.set_text("BackTab commit");
    assert!(editor_key(&entry, Key::ISO_Left_Tab, Mod::SHIFT_MASK));
    assert_finished(canvas, cell(0, 2), "BackTab commit");
    assert_eq!(canvas.imp().grid().cursor(), Some(cell(0, 1)));

    typing(canvas);

    let entry = edit(canvas);
    entry.set_text("Focus leave commit");
    assert!(!editor_key(&entry, Key::Tab, Mod::CONTROL_MASK));
    assert!(!editor_key(
        &entry,
        Key::ISO_Left_Tab,
        Mod::CONTROL_MASK | Mod::SHIFT_MASK
    ));
    assert!(undo.grab_focus());
    wait_for(|| canvas.editor().is_none());
    assert_finished(canvas, cell(0, 1), "Focus leave commit");
    assert_eq!(
        gtk::prelude::RootExt::focus(window),
        Some(undo.clone().upcast())
    );
    assert_eq!(canvas.imp().grid().text(cell(1, 1)), "Track 000002");

    key(canvas, Key::Down, Mod::SHIFT_MASK);
    canvas.activate_action("grid.fill-down", None).unwrap();
    assert_eq!(canvas.imp().grid().text(cell(1, 1)), "Focus leave commit");
    undo.emit_clicked();
    assert_eq!(canvas.imp().grid().text(cell(1, 1)), "Track 000002");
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
    assert_eq!(canvas.imp().grid().cursor(), Some(cell(0, 2)));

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
    assert!(grid_focused(), "a command must return focus to the grid");

    let entry = edit(canvas);
    entry.set_text("Escape discard");
    assert!(editor_key(&entry, Key::Escape, Mod::empty()));
    assert!(grid_focused(), "Escape must return focus to the grid");
    assert!(
        !undo.gets_focus_on_click(),
        "clicks below the table must not take focus"
    );
}

/// Typing opens an empty editor over the cell, which keeps its value until text is entered.
fn typing(canvas: &Widget) {
    use gdk::{Key, ModifierType as Mod};

    let before = canvas.imp().grid().text(cell(0, 1)).into_owned();
    for start in [Key::x, Key::dead_acute] {
        key(canvas, start, Mod::empty());
        let entry = canvas.editor().expect("typing opens the editor");
        assert_eq!(entry.text(), "");
        assert!(editor_key(&entry, Key::Down, Mod::empty()));
        assert_finished(canvas, cell(0, 1), &before);
        assert_eq!(canvas.imp().grid().cursor(), Some(cell(1, 1)));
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
    assert_eq!(canvas.imp().grid().cursor(), Some(cell(2, 1)));

    click(canvas, 1, 10, third_row);
    assert!(canvas.imp().grid().is_selected(cell(2, 14)));
    assert!(!canvas.imp().grid().is_selected(cell(3, 14)));

    // Headings sort, so a click on one leaves the selection alone.
    for x in [second_column, 10] {
        click(canvas, 1, x, 10);
        assert!(canvas.imp().grid().is_selected(cell(2, 14)));
        assert_eq!(canvas.imp().grid().cursor(), Some(cell(2, 1)));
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
    assert_eq!(canvas.imp().grid().cursor(), Some(cell(49_999, 1)));
    assert!(!canvas.imp().grid().is_selected(cell(2, 1)));
    key(canvas, Key::Up, Mod::CONTROL_MASK | Mod::SHIFT_MASK);
    assert_eq!(canvas.imp().grid().cursor(), Some(cell(0, 1)));
    assert!(canvas.imp().grid().is_selected(cell(25_000, 1)));
    assert!(!canvas.imp().grid().is_selected(cell(25_000, 0)));
    key(canvas, Key::Right, Mod::CONTROL_MASK);
    assert_eq!(canvas.imp().grid().cursor(), Some(cell(0, 14)));
    key(canvas, Key::Left, Mod::CONTROL_MASK);
    assert_eq!(canvas.imp().grid().cursor(), Some(cell(0, 0)));

    key(canvas, Key::Down, Mod::SHIFT_MASK);
    key(canvas, Key::space, Mod::SHIFT_MASK);
    key(canvas, Key::Down, Mod::SHIFT_MASK);
    assert!(canvas.imp().grid().is_selected(cell(2, 14)));
    assert!(!canvas.imp().grid().is_selected(cell(3, 14)));
    key(canvas, Key::Right, Mod::empty());

    // Escape ends a selection first. The window has the key after that.
    key(canvas, Key::Down, Mod::SHIFT_MASK);
    let cursor = canvas.imp().grid().cursor().unwrap();
    key(canvas, Key::Escape, Mod::empty());
    assert!(canvas.imp().grid().selects_one_cell());
    assert_eq!(canvas.imp().grid().cursor(), Some(cursor));
    let handled = grid_key(canvas, Key::Escape, Mod::empty());
    assert_eq!(handled, glib::Propagation::Proceed);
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
    assert_eq!(canvas.imp().grid().text(cell), text);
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

    let cursor = canvas.imp().grid().cursor();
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
        .grid_mut()
        .select(cursor.unwrap(), Select::Replace);
}

fn key(canvas: &Widget, key: gdk::Key, modifiers: gdk::ModifierType) {
    assert_eq!(grid_key(canvas, key, modifiers), glib::Propagation::Stop);
}

const fn cell(row: u32, column: usize) -> Position {
    Position { row, column }
}

#[test]
fn letters_with_alt_gr_start_text() {
    use gdk::{Key, ModifierType as Mod};

    let alt_gr = Mod::CONTROL_MASK | Mod::ALT_MASK;
    assert!(starts_text(Key::l, Mod::empty(), Mod::empty()));
    assert!(starts_text(Key::L, Mod::SHIFT_MASK, Mod::SHIFT_MASK));
    // Only Windows reports AltGr like this. A dead key begins a letter such as "ã".
    for key in [Key::lstroke, Key::at, Key::dead_tilde] {
        assert_eq!(starts_text(key, alt_gr, alt_gr), cfg!(windows));
    }
    // These are shortcuts, as the modifiers are not needed for the letter.
    assert!(!starts_text(Key::l, alt_gr, Mod::empty()));
    assert!(!starts_text(Key::l, Mod::CONTROL_MASK, Mod::empty()));
    assert!(!starts_text(Key::at, alt_gr | Mod::SUPER_MASK, alt_gr));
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
    use media_organizer::grid::Position;

    use super::{
        super::{accessibility::cell_data, style::Palette},
        Widget, button, click, drag_heading, emit_drag, grid_key,
    };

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

    /// Click a display row with the primary button.
    pub(in crate::ui) fn click_row(canvas: &Widget, row: u32) {
        let (x, y) = point(canvas, row, 0);
        click(canvas, 1, x, y);
    }

    /// Press the primary button on a display row and drag to `y`, holding it there while `held`
    /// runs.
    pub(in crate::ui) fn drag_rows(canvas: &Widget, from: u32, to: i32, held: impl FnOnce()) {
        let (x, y) = point(canvas, from, 0);
        click(canvas, 1, x, y);
        drag_from((x, y), canvas, to, held);
    }

    /// Like [`drag_rows`], with Ctrl held, which takes a selected row out of the selection.
    pub(in crate::ui) fn drag_rows_with_ctrl(canvas: &Widget, from: u32, to: i32) {
        let (x, y) = point(canvas, from, 0);
        let modifiers = gdk::ModifierType::CONTROL_MASK;
        canvas.imp().press(1, f64::from(x), f64::from(y), modifiers);
        drag_from((x, y), canvas, to, || {});
    }

    fn drag_from((x, y): (i32, i32), canvas: &Widget, to: i32, held: impl FnOnce()) {
        emit_drag(canvas, "drag-begin", x, y);
        emit_drag(canvas, "drag-update", 1, 1);
        emit_drag(canvas, "drag-update", 0, to - y);
        held();
        emit_drag(canvas, "drag-end", 0, to - y);
    }

    /// Whether the background of a highlighted row differs from that of a selected one.
    pub(in crate::ui) fn fills_highlight(canvas: &Widget) -> bool {
        Palette::new(canvas, canvas.imp().panel.get()).fills_highlight()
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

    /// The tip of the heading of a display column.
    pub(in crate::ui) fn heading_tip(canvas: &Widget, column: usize) -> Option<String> {
        let (x, _) = point(canvas, 0, column);
        canvas.imp().tip_at(x, 2, false).map(|(text, _)| text)
    }

    /// What a screen reader says for a cell.
    pub(in crate::ui) fn spoken(canvas: &Widget, row: u32, column: usize) -> String {
        cell_data(&canvas.imp().grid(), Position { row, column }).label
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
