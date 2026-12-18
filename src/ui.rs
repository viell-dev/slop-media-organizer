mod browser;
mod canvas;
mod column_settings;
mod form;

pub(crate) use canvas::MAX_ROWS;

use std::{path::PathBuf, rc::Rc};

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::{grid::Grid, synthetic::Synthetic};

use self::{
    browser::{APP_NAME, Browser},
    canvas::Canvas,
};

/// What the window shows when it opens.
#[derive(Clone, Debug)]
pub(crate) enum Start {
    /// No folder yet.
    Empty,
    /// The audio files in a folder.
    Folder(PathBuf),
    /// Generated rows for trying out the grid.
    Synthetic(u32),
}

/// The grid, its toolbar, and the status line.
pub(crate) struct View {
    pub(crate) layout: gtk::Box,
    pub(crate) canvas: Canvas,
    pub(crate) status: gtk::Label,
}

/// Build the main window.
pub(crate) fn window(app: &gtk::Application, start: Start) -> gtk::ApplicationWindow {
    let grid = match &start {
        Start::Synthetic(rows) => Grid::new(Box::new(Synthetic::new(*rows))),
        Start::Empty | Start::Folder(_) => Browser::empty_grid(PathBuf::new()),
    };
    let view = build(grid);
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title(APP_NAME)
        .default_width(1180)
        .default_height(720)
        .child(&view.layout)
        .build();
    view.canvas.configure_column_settings(
        glib::user_config_dir().join("slop-media-organizer/columns.ini"),
    );
    window.connect_close_request(glib::clone!(
        #[weak(rename_to = canvas)]
        view.canvas,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_| {
            canvas.flush_column_settings();
            glib::Propagation::Proceed
        }
    ));
    let browser = Browser::new(
        window.upcast_ref(),
        view.canvas.clone(),
        view.status.clone(),
    );

    let open = gio::SimpleAction::new("open-folder", None);
    open.connect_activate(glib::clone!(
        #[strong]
        browser,
        move |_, _| browser.choose()
    ));
    window.add_action(&open);
    app.set_accels_for_action("win.open-folder", &["<Control>o"]);

    let subfolders = gio::SimpleAction::new_stateful(
        "include-subfolders",
        None,
        &browser.subfolders().to_variant(),
    );
    subfolders.connect_change_state(glib::clone!(
        #[strong]
        browser,
        move |action, requested| {
            let Some(requested) = requested.and_then(glib::Variant::get::<bool>) else {
                return;
            };
            let (browser, action) = (Rc::clone(&browser), action.clone());
            glib::spawn_future_local(async move {
                if browser.set_subfolders(requested).await {
                    action.set_state(&requested.to_variant());
                }
            });
        }
    ));
    window.add_action(&subfolders);

    let header = gtk::HeaderBar::new();
    header.pack_start(
        &gtk::Button::builder()
            .label("Open Folder…")
            .action_name("win.open-folder")
            .tooltip_text("Open a folder of audio files (Ctrl+O)")
            .build(),
    );
    header.pack_start(
        &gtk::CheckButton::builder()
            .label("Include Subfolders")
            .action_name("win.include-subfolders")
            .build(),
    );
    browser.install_save_actions(window.upcast_ref(), &header);
    app.set_accels_for_action("batch.save", &["<Control>s"]);
    window.set_titlebar(Some(&header));

    match start {
        Start::Empty => view
            .status
            .set_text("Open a folder to list its audio files."),
        Start::Folder(folder) => {
            glib::spawn_future_local(async move { browser.open(folder).await });
        }
        Start::Synthetic(rows) => view
            .status
            .set_text(&format!("Synthetic demo with {rows} rows")),
    }
    window
}

/// Build the grid with its toolbar and status line.
pub(crate) fn build(grid: Grid) -> View {
    let (body, canvas) = viewport(grid);
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    controls.set_margin_top(6);
    controls.set_margin_bottom(6);
    controls.set_margin_start(6);
    controls.set_margin_end(6);
    let actions = gio::SimpleActionGroup::new();
    // The toolbar is a sibling of the canvas, so forward its actions to the widget.
    let forward = |name: &str| {
        let action_name = format!("grid.{name}");
        let action = gio::SimpleAction::new(name, None);
        action.connect_activate(glib::clone!(
            #[weak]
            canvas,
            #[strong]
            action_name,
            move |_, _| {
                // Menu buttons take focus on click. Give shortcuts back to the grid
                // before running the command, even when it opens a dialog.
                canvas.grab_focus();
                canvas
                    .activate_action(&action_name, None)
                    .expect("toolbar action is installed on the canvas");
            }
        ));
        actions.add_action(&action);
        action_name
    };
    controls.append(
        &gtk::Button::builder()
            .label("Fill Down")
            .action_name(forward("fill-down"))
            // Clicking a toolbar button keeps keyboard focus in the grid.
            .focus_on_click(false)
            .build(),
    );
    for (label, groups) in canvas::MENUS {
        let menu = gio::Menu::new();
        for group in groups {
            let section = gio::Menu::new();
            for command in *group {
                let item = gio::MenuItem::new(Some(command.label), Some(&forward(command.name)));
                if let Some(key) = command.keys.first() {
                    item.set_attribute_value("accel", Some(&key.to_variant()));
                }
                section.append_item(&item);
            }
            menu.append_section(None, &section);
        }
        controls.append(
            &gtk::MenuButton::builder()
                .label(label)
                .menu_model(&menu)
                .build(),
        );
    }
    controls.insert_action_group("grid", Some(&actions));

    let toggle = gtk::ToggleButton::builder()
        .label("Tag Form")
        .tooltip_text("Show or hide the tag form (Ctrl+Shift+E)")
        .build();
    controls.append(&toggle);

    let status = gtk::Label::builder()
        .hexpand(true)
        .xalign(1.0)
        .ellipsize(gtk::pango::EllipsizeMode::Start)
        .margin_start(12)
        .build();
    controls.append(&status);

    let layout = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let workspace = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    body.set_hexpand(true);
    body.set_vexpand(true);
    workspace.append(&body);
    workspace.append(&form::panel(&canvas, &toggle, &layout));
    layout.append(&workspace);
    layout.append(&controls);
    let edit_status = gtk::Label::builder().xalign(0.0).margin_start(6).build();
    canvas.set_edit_status(&edit_status);
    layout.insert_child_after(&edit_status, Some(&workspace));
    layout.insert_child_after(&canvas.column_status(), Some(&edit_status));
    canvas.connect_map(|canvas| {
        canvas.grab_focus();
    });
    View {
        layout,
        canvas,
        status,
    }
}

fn viewport(grid: Grid) -> (gtk::ScrolledWindow, Canvas) {
    let canvas = Canvas::new(grid);
    let body = gtk::ScrolledWindow::builder()
        .kinetic_scrolling(true)
        .overlay_scrolling(true)
        .child(&canvas)
        .build();
    (body, canvas)
}

/// Run the main loop until `condition` holds, failing after five seconds.
#[cfg(test)]
fn wait_for(condition: impl Fn() -> bool) {
    use std::time::{Duration, Instant};

    let context = glib::MainContext::default();
    let start = Instant::now();
    while !condition() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "GTK did not update"
        );
        context.iteration(false);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(test)]
fn apply_dialog(canvas: &Canvas, action: &str, title: &str, value: &str) {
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
