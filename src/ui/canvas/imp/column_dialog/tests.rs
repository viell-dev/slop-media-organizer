//! Arrange columns in the dialogs, and see the grid and the settings file follow.

use std::{fs, path::Path};

use gtk::{gdk, prelude::*, subclass::prelude::*};
use media_organizer::grid::FieldId;

use super::super::tests::{
    column_list, folder_grid, grid_of, input, manage_columns_dialog, synthetic,
};
use crate::ui::{
    canvas::{Canvas, DEFAULT_WIDTH},
    check_list,
    column_settings::{Layout, Table},
    opened, press_key,
    testing::button,
    wait_for, widgets,
};

/// The title of a row's column. The rows of columns that cannot be edited say that too.
fn title(row: &gtk::ListBoxRow) -> String {
    let label = check_list::label_of(row).unwrap().text();
    label.trim_end_matches(" (read-only)").to_owned()
}

/// The titles of the columns in the order of the rows, only the ones with a check if `shown`.
fn titles(list: &gtk::ListBox, shown: bool) -> Vec<String> {
    widgets::<gtk::ListBoxRow>(list)
        .iter()
        .filter(|row| !shown || check_list::check_of(row).unwrap().is_active())
        .map(title)
        .collect()
}

fn row(list: &gtk::ListBox, title: &str) -> gtk::ListBoxRow {
    let mut rows = widgets::<gtk::ListBoxRow>(list).into_iter();
    rows.find(|row| self::title(row) == title).unwrap()
}

fn selected(list: &gtk::ListBox) -> Vec<String> {
    let rows = list.selected_rows().into_iter();
    rows.map(|row| title(&row)).collect()
}

/// The titles of the columns in the grid.
fn columns(canvas: &Canvas) -> Vec<String> {
    canvas.read_grid(|grid| {
        let fields = (0..grid.columns()).map(|column| grid.field(column));
        fields.map(|field| grid.title(field).into_owned()).collect()
    })
}

/// What the closed choice of presets shows, and whether there is **Delete** beside it.
fn preset(dialog: &gtk::Window) -> (String, bool) {
    let choice = widgets::<gtk::MenuButton>(dialog).remove(0);
    let label = widgets::<gtk::Label>(&choice).remove(0);
    let delete = button(dialog.upcast_ref(), "_Delete").unwrap();
    (label.text().into(), delete.is_visible())
}

/// Open the choice and press one of its rows.
pub(in crate::ui) fn choose(dialog: &gtk::Window, name: &str) {
    let choice = widgets::<gtk::MenuButton>(dialog).remove(0);
    choice.popup();
    let popover = choice.popover().unwrap();
    wait_for(|| popover.is_mapped());
    let mut labels = widgets::<gtk::Label>(&popover).into_iter();
    let label = labels.find(|label| label.text() == name).unwrap();
    let item = label.parent().unwrap();
    assert!(item.activate());
    wait_for(|| !popover.is_mapped());
}

/// Press the pointer on a row and move it by `distance` before `check` and the release.
///
/// The pointer moves a bit further after `check`.
fn drag(list: &gtk::ListBox, title: &str, distance: f64, check: impl Fn()) {
    let label = check_list::label_of(&row(list, title)).unwrap();
    drag_from(list, &label, distance, check);
}

/// Drag a row by the middle of a widget in it.
fn drag_from(list: &gtk::ListBox, part: &impl IsA<gtk::Widget>, distance: f64, check: impl Fn()) {
    // Rows that were just moved get their places with the next frame.
    let top = |row: &gtk::ListBoxRow| row.compute_bounds(list).unwrap().y();
    wait_for(|| widgets(list).is_sorted_by(|row, next| top(row) < top(next)));
    let center = part.compute_bounds(list).unwrap().center();
    let (x, y) = (f64::from(center.x()), f64::from(center.y()));
    let controllers = list.observe_controllers().snapshot().into_iter();
    let mut drags = controllers.filter_map(|item| item.downcast::<gtk::GestureDrag>().ok());
    let drag = drags.next().unwrap();
    drag.emit_by_name::<()>("drag-begin", &[&x, &y]);
    drag.emit_by_name::<()>("drag-update", &[&0.0f64, &distance]);
    check();
    drag.emit_by_name::<()>("drag-update", &[&1.0f64, &distance]);
    drag.emit_by_name::<()>("drag-end", &[&0.0f64, &distance]);
}

pub(in crate::ui) fn arrange_columns() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("columns.ini");
    let view = crate::ui::build(folder_grid());
    let canvas = view.canvas;
    canvas.configure_column_settings(Table::Files, path.clone());
    let status = canvas.imp().column_controls.status.upgrade().unwrap();
    assert!(
        !status.is_visible(),
        "a missing settings file is the normal first run"
    );
    let window = gtk::Window::builder()
        .default_width(1180)
        .default_height(720)
        .child(&view.frame.layout)
        .build();
    window.present();
    wait_for(|| window.is_active() && canvas.is_drawable());

    first_widths(&canvas);
    show_and_hide(&canvas, &path);
    move_together(&canvas);
    save_and_delete(&canvas, &path);
    put_back(&canvas);
    window.close();
    empty_table();
    stay_in_view();
}

/// The table stays where the user has scrolled it while columns come and go, wherever the cell with
/// the focus is.
fn stay_in_view() {
    let view = crate::ui::build(synthetic(200));
    let canvas = view.canvas;
    let window = gtk::Window::builder()
        .default_width(900)
        .default_height(500)
        .child(&view.frame.layout)
        .build();
    window.present();
    wait_for(|| window.is_active() && canvas.is_drawable());
    let [aside, down] = [canvas.hadjustment(), canvas.vadjustment()].map(Option::unwrap);
    let imp = canvas.imp();
    let field = |column| imp.grid().field(column);
    // Where a column starts in the view.
    let place = |field| {
        let grid = imp.grid();
        let mut columns = 0..grid.columns();
        let column = columns.find(|&column| grid.field(column) == field).unwrap();
        imp.columns(&grid).start(column) - super::super::pixel(aside.value())
    };
    let change = |field, shown| {
        assert_eq!(imp.set_column_visible(field, shown), shown);
        // The size of the table is known once it is laid out.
        for _ in 0..20 {
            gtk::glib::MainContext::default().iteration(false);
        }
    };
    let [first, before, start, middle] = [0, 2, 5, 7].map(field);

    // At the start, a new first column is not left out of view.
    change(first, false);
    change(first, true);
    assert!(aside.value() < 1.0);

    let scrolled = f64::from(place(start) + 20);
    aside.set_value(scrolled);
    down.set_value(1000.0);
    for (field, shown) in [
        (before, false),
        (before, true),
        (middle, false),
        (middle, true),
    ] {
        change(field, shown);
        assert_eq!(place(start), -20, "{field:?} {shown}");
    }
    assert!((aside.value() - scrolled).abs() < 1.0);
    // Without the first one in view, the others stay.
    let next = place(field(6));
    change(start, false);
    assert_eq!(place(field(5)), next);
    change(start, true);
    assert!((down.value() - 1000.0).abs() < 1.0);
    window.close();
}

/// Without a cell that has the focus, the first column is selected.
fn empty_table() {
    let view = crate::ui::build(grid_of(Vec::new()));
    let window = gtk::Window::builder().child(&view.frame.layout).build();
    window.present();
    let dialog = manage_columns_dialog(&view.canvas);
    let list = column_list(&dialog);
    assert_eq!(selected(&list), titles(&list, false)[..1]);
    dialog.close();
    window.close();
}

/// Columns are as wide as their longest usual text with the space beside it, or have a fixed width.
fn first_widths(canvas: &Canvas) {
    let width = |title: &str| {
        let column = columns(canvas).iter().position(|t| t == title).unwrap();
        let imp = canvas.imp();
        imp.columns(&imp.grid()).bounds(column, 0).1
    };
    let text = |text| canvas.create_pango_layout(Some(text)).pixel_size().0 + 16;
    assert_eq!(width("Artist"), DEFAULT_WIDTH);
    assert_eq!(width("Folder"), DEFAULT_WIDTH);
    for (title, sample) in [
        ("Duration", "999:99"),
        ("Track", "999"),
        ("Disc", "99"),
        ("Release year", "0000"),
    ] {
        assert_eq!(width(title), text(sample), "{title}");
    }
}

fn show_and_hide(canvas: &Canvas, path: &Path) {
    let dialog = manage_columns_dialog(canvas);
    assert_eq!(dialog.title().as_deref(), Some("Manage Columns · Files"));
    let list = column_list(&dialog);
    assert_eq!(preset(&dialog), ("Files Simple".into(), false));
    assert_eq!(titles(&list, true).len(), 13);
    assert_eq!(selected(&list), ["Artist"]);
    // The columns that are not shown follow in their usual order.
    let hidden = [
        "Total tracks",
        "Total discs",
        "Release date",
        "Release month",
        "Release day",
    ];
    assert_eq!(titles(&list, false)[13..18], hidden);

    let toggle = |title: &str| {
        let row = row(&list, title);
        list.emit_by_name::<()>("row-activated", &[&row]);
        check_list::check_of(&row).unwrap().is_active()
    };
    assert!(!toggle("Title"));
    assert_eq!(preset(&dialog).0, "Custom");
    assert!(toggle("Composer"));
    assert_eq!(columns(canvas).last().unwrap(), "Composer");
    assert!(!toggle("Composer"));
    assert!(toggle("Title"));
    assert_eq!(preset(&dialog).0, "Files Simple", "all is as it was");
    for title in &titles(&list, true)[1..] {
        assert!(!toggle(title));
    }
    assert!(toggle("Artist"), "the last visible column stays");
    assert_eq!(columns(canvas), ["Artist"]);
    let headings = |headings: gtk::Widget| headings.observe_children().n_items();
    wait_for(|| canvas.first_child().is_some_and(|row| headings(row) == 1));
    canvas.flush_column_settings();
    let grid = folder_grid();
    let saved = Layout::load(path, Table::Files, &grid).unwrap();
    let shown = saved.order.iter().filter(|(_, shown)| *shown);
    assert_eq!(shown.count(), 1);

    // Choosing the preset again undoes the changes.
    choose(&dialog, "Files Simple");
    assert_eq!(preset(&dialog).0, "Files Simple");
    assert_eq!(titles(&list, true), columns(canvas));
    assert_eq!(columns(canvas).len(), 13);

    // The presets of the other tables are there too.
    choose(&dialog, "Tag Editor Simple");
    assert_eq!(preset(&dialog), ("Tag Editor Simple".into(), false));
    assert_eq!(columns(canvas)[..3], ["Track", "Disc", "Artist"]);
    assert_eq!(titles(&list, true), columns(canvas));
    choose(&dialog, "Files Simple");
    dialog.close();
}

fn move_together(canvas: &Canvas) {
    let dialog = manage_columns_dialog(canvas);
    let list = column_list(&dialog);
    let view = list.adjustment().unwrap();
    wait_for(|| view.page_size() > 0.0 && row(&list, "Artist").height() > 0);
    let bounds = row(&list, "Artist").compute_bounds(&list).unwrap();
    let height = f64::from(bounds.height());
    let [up, down] =
        ["Move Up", "Move Down"].map(|name| button(dialog.upcast_ref(), name).unwrap());
    assert!(!up.is_sensitive() && down.is_sensitive());

    // Shift with an arrow key extends the selection.
    row(&list, "Artist").grab_focus();
    let extend: [&dyn ToValue; 4] = [&gtk::MovementStep::DisplayLines, &1i32, &true, &false];
    list.emit_by_name::<()>("move-cursor", &extend);
    assert_eq!(selected(&list), ["Artist", "Title"]);
    assert!(
        widgets::<gtk::Label>(&dialog)
            .iter()
            .any(|label| label.text() == "2 selected")
    );
    assert!(press_key(
        &dialog,
        gdk::Key::Down,
        gdk::ModifierType::ALT_MASK
    ));
    assert_eq!(columns(canvas)[..3], ["Duration", "Artist", "Title"]);
    assert_eq!(titles(&list, true), columns(canvas));
    assert_eq!(selected(&list), ["Artist", "Title"]);
    assert_eq!(preset(&dialog).0, "Custom");
    up.emit_clicked();
    assert_eq!(columns(canvas)[..3], ["Artist", "Title", "Duration"]);
    assert_eq!(preset(&dialog).0, "Files Simple");

    // The list follows a row only as far as it would leave the view.
    list.unselect_all();
    list.select_row(Some(&row(&list, "Title")));
    let steps = (view.page_size() / height).ceil();
    let mut taken = 0.0;
    while taken < steps {
        assert!(view.value() < f64::EPSILON || taken + 3.0 > steps);
        down.emit_clicked();
        taken += 1.0;
    }
    wait_for(|| view.value() > 0.0);
    choose(&dialog, "Files Simple");

    // Two columns apart come together where they are dropped, and the list stays in place.
    list.unselect_all();
    list.select_row(Some(&row(&list, "Artist")));
    list.select_row(Some(&row(&list, "Duration")));
    view.set_value(5.0);
    drag(&list, "Duration", 3.3 * height, || {
        assert!(row(&list, "Release year").has_css_class("insert-before"));
    });
    assert_eq!(
        columns(canvas)[..6],
        ["Title", "Track", "Disc", "Album", "Artist", "Duration"]
    );
    assert_eq!(selected(&list), ["Artist", "Duration"]);
    assert!((view.value() - 5.0).abs() < f64::EPSILON);
    assert!(!row(&list, "Release year").has_css_class("insert-before"));

    // A row that is not selected is dragged alone, and Escape leaves it where it was.
    let before = columns(canvas);
    drag(&list, "Release year", -2.3 * height, || {
        assert_eq!(selected(&list), ["Release year"]);
        assert!(press_key(
            &dialog,
            gdk::Key::Escape,
            gdk::ModifierType::empty()
        ));
    });
    assert!(dialog.is_visible());
    assert_eq!(columns(canvas), before);
    let check = check_list::check_of(&row(&list, "Release year")).unwrap();
    drag_from(&list, &check, -10.0 * height, || {});
    assert_eq!(columns(canvas), before, "that was a click that slipped");
    drag(&list, "Release year", -10.0 * height, || {});
    assert_eq!(columns(canvas)[..2], ["Release year", "Title"]);

    // Near the end of the list, a drag scrolls it.
    drag(&list, "Title", view.page_size() - 2.0 * height, || {
        wait_for(|| view.value() > 100.0);
    });
    let place = titles(&list, false)
        .iter()
        .position(|t| t == "Title")
        .unwrap();
    assert!(place > 15, "{place}");
    assert!(
        view.value() > 100.0,
        "the list stays where it was scrolled to"
    );
    choose(&dialog, "Files Simple");
    dialog.close();
}

fn save_and_delete(canvas: &Canvas, path: &Path) {
    let dialog = manage_columns_dialog(canvas);
    let list = column_list(&dialog);
    let check = |title| check_list::check_of(&row(&list, title)).unwrap();
    let name_it = || {
        button(dialog.upcast_ref(), "_Save").unwrap().emit_clicked();
        let window = opened("Save Preset");
        let name = widgets::<gtk::Entry>(&window).remove(0);
        let action = window
            .default_widget()
            .and_downcast::<gtk::Button>()
            .unwrap();
        (window, name, action)
    };
    let warning = |window: &gtk::Window| {
        let mut labels = widgets::<gtk::Label>(window).into_iter();
        labels.any(|label| label.is_mapped() && label.text().starts_with("Saving will overwrite"))
    };
    check("Composer").set_active(true);
    let (window, name, action) = name_it();
    assert_eq!(name.text(), "");
    assert!(!action.is_sensitive() && !warning(&window));
    name.set_text(" ");
    assert!(!action.is_sensitive(), "a name is needed");
    for reserved in ["Files Simple", "files simple", "custom"] {
        name.set_text(reserved);
        assert!(!action.is_sensitive(), "{reserved} means something else");
    }
    name.set_text(" Mine_1 ");
    assert_eq!(action.label().as_deref(), Some("Save"));
    // What Enter does in the entry.
    widgets::<gtk::Text>(&name).remove(0).emit_activate();
    wait_for(|| !window.is_visible());
    assert_eq!(preset(&dialog), ("Mine_1".into(), true));

    check("Title").set_active(false);
    assert_eq!(preset(&dialog), ("Mine_1 (changed)".into(), true));
    let (window, name, action) = name_it();
    assert_eq!(name.text(), "Mine_1");
    wait_for(|| warning(&window));
    assert_eq!(action.label().as_deref(), Some("Overwrite"));
    name.set_text("Copy");
    assert!(!warning(&window));
    action.emit_clicked();
    wait_for(|| !window.is_visible());
    assert_eq!(preset(&dialog), ("Copy".into(), true));
    choose(&dialog, "Mine_1");
    assert!(check("Title").is_active(), "saving a copy left it alone");
    check("Title").set_active(false);
    let (window, _, action) = name_it();
    action.emit_clicked();
    wait_for(|| !window.is_visible());
    assert_eq!(preset(&dialog).0, "Mine_1");
    choose(&dialog, "Files Simple");
    choose(&dialog, "Mine_1");
    assert!(!check("Title").is_active() && check("Composer").is_active());

    // Presets outlast the grid.
    canvas.flush_column_settings();
    let saved = Layout::load(path, Table::Files, &folder_grid()).unwrap();
    assert_eq!(saved.presets.own_name(), Some("Mine_1"));

    let shown = columns(canvas);
    let delete = || {
        button(dialog.upcast_ref(), "_Delete")
            .unwrap()
            .emit_clicked();
        opened("Delete Preset")
    };
    let window = delete();
    let mut labels = widgets::<gtk::Label>(&window).into_iter();
    assert!(labels.any(|label| label.text() == "Are you sure you want to delete “Mine_1”?"));
    let cancel = window
        .default_widget()
        .and_downcast::<gtk::Button>()
        .unwrap();
    assert_eq!(cancel.label().as_deref(), Some("Cancel"));
    assert_eq!(
        gtk::prelude::RootExt::focus(&window),
        Some(cancel.clone().upcast())
    );
    cancel.emit_clicked();
    wait_for(|| !window.is_visible());
    assert_eq!(preset(&dialog), ("Mine_1".into(), true));
    let window = delete();
    button(window.upcast_ref(), "Delete")
        .unwrap()
        .emit_clicked();
    wait_for(|| !window.is_visible());
    assert_eq!(preset(&dialog), ("Custom".into(), false));
    assert_eq!(columns(canvas), shown, "the columns stay");

    // It says so if a preset cannot be saved.
    canvas.flush_column_settings();
    let presets = path.with_file_name("column-presets.ini");
    fs::remove_file(&presets).unwrap();
    fs::create_dir(&presets).unwrap();
    let (window, name, action) = name_it();
    name.set_text("Lost");
    action.emit_clicked();
    wait_for(|| !window.is_visible());
    canvas.flush_column_settings();
    let status = canvas.imp().column_controls.status.upgrade().unwrap();
    assert!(status.is_visible() && status.text().starts_with("Could not save column presets"));
    fs::remove_dir(&presets).unwrap();
    dialog.close();
    assert_eq!(columns(canvas), shown);
}

fn put_back(canvas: &Canvas) {
    let reset = |choice: Option<&str>, action: &str| {
        let menu = input::right_click_heading(canvas);
        menu.activate_action("grid.reset-columns", None).unwrap();
        menu.popdown();
        let dialog = opened("Reset Columns · Files");
        let mut labels = widgets::<gtk::Label>(&dialog).into_iter();
        assert!(labels.any(|label| label.text() == "Default preset: Files Simple"));
        let choices = widgets::<gtk::CheckButton>(&dialog);
        assert!(choices[0].is_active(), "the preset alone is the default");
        if let Some(choice) = choice {
            let mut choices = choices.iter();
            let choice = choices.find(|other| other.label().as_deref() == Some(choice));
            choice.unwrap().set_active(true);
        }
        button(dialog.upcast_ref(), action).unwrap().emit_clicked();
        wait_for(|| !dialog.is_visible());
    };
    let imp = canvas.imp();
    let change = || {
        // A hidden column keeps its width too.
        imp.set_column_width(FieldId(0), 90);
        imp.set_column_visible(FieldId(0), false);
        assert!(imp.differs_from_preset());
    };
    let state = || (imp.differs_from_preset(), imp.widths.borrow().len());
    change();
    let sizes = imp.widths.borrow().len();
    reset(None, "Cancel");
    assert_eq!(state(), (true, sizes));
    reset(None, "_Reset");
    assert_eq!(state(), (false, sizes));
    change();
    reset(Some("Column _sizes only"), "_Reset");
    assert_eq!(state(), (true, 0));
    change();
    reset(Some("_Both preset and sizes"), "_Reset");
    assert_eq!(state(), (false, 0));
}
