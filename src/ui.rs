//! The GTK interface: the library window, the tag editor it opens, and the grid they share.

mod appearance;
mod canvas;
mod cells;
mod check_list;
mod column_settings;
mod context_menu;
mod custom_tags;
mod dialog;
mod editor;
mod file_manager;
mod icons;
mod issues;
mod key_file;
mod library;
mod markdown;
mod picture;
mod presets;
mod rename;
mod reorder;
mod replaygain;
mod session;
mod settings;
mod spaces;
#[cfg(test)]
mod testing;
mod toolbar;

pub(crate) use canvas::MAX_ROWS;

use std::{path::PathBuf, rc::Rc, sync::OnceLock};

use gtk::{gdk, gio, glib, prelude::*};
use media_organizer::{APP_ID, PROGRAM, grid::Grid, player, synthetic::Synthetic};

#[cfg(test)]
use self::testing::{opened, press_key, wait_for, widgets};
use self::{canvas::Canvas, editor::APP_NAME, issues::ListButton};

/// Free space after the end of what scrolls, as wide as a scrollbar that the pointer is near. The
/// bars lie over the edges, so this lets everything be scrolled clear of them.
const TRAILING: i32 = 16;

/// What the window shows when it opens.
#[derive(Clone, Debug)]
pub(crate) enum Start {
    /// The library.
    Empty,
    /// The library, showing this folder. It is added to the library if necessary.
    Folder(PathBuf),
    /// Generated rows for trying out the grid.
    Synthetic(u32),
}

/// The grid with what is below it.
struct View {
    layout: gtk::Box,
    canvas: Canvas,
    /// The row with the path of the file that the cursor is on. It is hidden without files.
    path_row: gtk::Box,
    path: gtk::Entry,
    /// What the button **More** offers.
    more: gio::Menu,
    /// The row at the bottom, with space for more at its end.
    footer: gtk::Box,
    /// What a save or a calculation makes insensitive.
    parts: Vec<gtk::Widget>,
    status: gtk::Label,
    /// How many files a save changes.
    changes: gtk::Label,
    info: ListButton,
    issues: ListButton,
}

/// The arguments are parsed before GTK starts, so it only sees the program name.
const ARGS: [&str; 1] = [PROGRAM];

/// Set the locale in place of GTK, which would set one that the player cannot work with. To be
/// called before anything else starts a thread.
fn set_locale() {
    player::set_locale();
    gtk::disable_setlocale();
}

/// Have libdvdread only get the key of a DVD's title that is played. It would get those of all titles
/// first, for which a drive can take half a minute. To be called before anything else starts a thread.
#[expect(unsafe_code, reason = "this is the only way to tell the library")]
fn prepare_dvds() {
    // SAFETY: No other thread uses the environment meanwhile.
    let set = unsafe { glib::setenv("DVDREAD_NOKEYS", "1", false) };
    if let Err(error) = set {
        eprintln!("Protected DVDs can take longer to start: {error}");
    }
}

/// Run the application until its windows close.
pub(crate) fn run(start: Start) -> glib::ExitCode {
    prepare_dvds();
    set_locale();
    let folder = match start {
        Start::Synthetic(rows) => {
            let app = gtk::Application::builder()
                .application_id(APP_ID)
                .flags(gio::ApplicationFlags::NON_UNIQUE)
                .build();
            app.connect_startup(|_| keep_inspector_closed());
            app.connect_activate(move |app| synthetic(app, rows).present());
            return app.run_with_args(&ARGS);
        }
        Start::Empty => None,
        Start::Folder(folder) => Some(folder),
    };
    // One process per session owns the library. Starting another passes its folder to it.
    let app = gtk::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();
    let instance = Rc::new(library::Instance::default());
    let next = instance.next();
    app.connect_startup(|_| keep_inspector_closed());
    app.connect_activate({
        let instance = Rc::clone(&instance);
        move |app| instance.present(app, library::Paths::user, None)
    });
    app.connect_open(move |app, files, _| {
        let folder = files.first().and_then(gio::prelude::FileExt::path);
        instance.present(app, library::Paths::user, folder);
    });
    if let Err(error) = app.register(gio::Cancellable::NONE) {
        eprintln!("Could not start: {error}");
        return glib::ExitCode::FAILURE;
    }
    if let Some(folder) = folder {
        // Handled here or, when the library already runs, in that process.
        app.open(&[gio::File::for_path(folder)], "");
    }
    let code = app.run_with_args(&ARGS);
    picture::clear();
    // Without the application, the next one does not take this one for a running one.
    drop(app);
    if let Some(next) = next.take()
        && let Err(error) = next.start()
    {
        eprintln!("Could not start the new version: {error}");
        return glib::ExitCode::FAILURE;
    }
    code
}

/// Keep Ctrl+Shift+D and Ctrl+Shift+I from opening GTK's inspector, in every window from now on. The
/// first is too close to **Fill Down**. `GTK_DEBUG=interactive` still opens the inspector.
fn keep_inspector_closed() {
    gtk::Window::toplevels().connect_items_changed(|windows, first, _, added| {
        let added = (first..first + added).filter_map(|index| windows.item(index));
        for window in added.filter_map(|window| window.downcast::<gtk::Window>().ok()) {
            window.connect_enable_debugging(|window, _| {
                // GTK would open it whatever this returns.
                window.stop_signal_emission_by_name("enable-debugging");
                true
            });
        }
    });
}

/// The grid editor on generated rows, without files.
fn synthetic(app: &gtk::Application, rows: u32) -> gtk::ApplicationWindow {
    let view = build(Grid::new(Box::new(Synthetic::new(rows))));
    view.status
        .set_text(&format!("Synthetic demo with {rows} rows"));
    gtk::ApplicationWindow::builder()
        .application(app)
        .title(APP_NAME)
        .default_width(1180)
        .default_height(720)
        .child(&view.layout)
        .build()
}

/// Add an action to `actions` that runs the canvas action `grid.<name>`, and return its full
/// name. Toolbars and menus outside the canvas use it to reach the grid's commands.
fn forward(canvas: &Canvas, actions: &gio::SimpleActionGroup, name: &str) -> String {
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
                .expect("forwarded action is installed on the canvas");
        }
    ));
    actions.add_action(&action);
    action_name
}

/// Forward groups of canvas commands to the menus of the editor.
fn append_commands(
    menu: &gio::Menu,
    groups: impl IntoIterator<Item = &'static [canvas::MenuCommand]>,
    forward: impl Fn(&str) -> String,
) {
    for group in groups {
        let section = gio::Menu::new();
        for command in group {
            section.append_item(&command.item(&forward(command.name)));
        }
        menu.append_section(None, &section);
    }
}

/// Remove the rows of a list. `remove_all` would also take the text for an empty list out.
fn remove_rows(list: &gtk::ListBox) {
    while let Some(row) = list.row_at_index(0) {
        list.remove(&row);
    }
}

/// Have a screen reader say `text`, which is about `widget`.
///
/// Where the desktop has no accessibility service, GTK uses the backend for its own tests. That one
/// lacks the function for this, and GTK would call it all the same.
fn announce(widget: &impl IsA<gtk::Widget>, text: &str) {
    static POSSIBLE: OnceLock<bool> = OnceLock::new();
    let widget = widget.as_ref();
    let possible = POSSIBLE.get_or_init(|| {
        let context = gtk::ATContext::create(widget.accessible_role(), widget, &widget.display());
        context.is_some_and(|context| context.type_().name() != "GtkTestATContext")
    });
    if *possible {
        widget.announce(text, gtk::AccessibleAnnouncementPriority::Medium);
    }
}

/// Have the pointer look like a hand over `widget`, for as long as a click on it does something.
fn show_hand(widget: &impl IsA<gtk::Widget>) {
    let update = |widget: &gtk::Widget| {
        widget.set_cursor_from_name(widget.get_sensitive().then_some("pointer"));
    };
    update(widget.as_ref());
    widget.as_ref().connect_sensitive_notify(update);
}

/// Run something once GTK is done with what it does now, but before it lays out and draws the window
/// again. A slow computer can draw without a pause, and would never get to a usual idle function.
fn soon(run: impl FnOnce() + 'static) {
    let mut run = Some(run);
    glib::idle_add_local_full(glib::Priority::HIGH_IDLE, move || {
        if let Some(run) = run.take() {
            run();
        }
        glib::ControlFlow::Break
    });
}

/// Close `dialog` when Escape is pressed and nothing in it uses the key.
fn close_on_escape(dialog: &gtk::Window) {
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(glib::clone!(
        #[weak]
        dialog,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, _| {
            if key == gdk::Key::Escape {
                dialog.close();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        }
    ));
    dialog.add_controller(keys);
}

/// Build the grid with the file path, the commands and the status line below it.
fn build(grid: Grid) -> View {
    let canvas = Canvas::new(grid);
    let (commands, more) = command_buttons(&canvas);
    let edit_status = gtk::Label::builder()
        .hexpand(true)
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    canvas.cells().set_status(&edit_status);
    let status = gtk::Label::builder()
        .ellipsize(gtk::pango::EllipsizeMode::Start)
        .build();
    let changes = gtk::Label::builder()
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .visible(false)
        .build();
    let info = ListButton::info();
    let issues = ListButton::issues();
    let lists = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    lists.append(&info.widget);
    lists.append(&issues.widget);
    let footer = gtk::Box::builder()
        .spacing(6)
        .css_classes(["editor-footer"])
        .build();
    footer.append(&commands);
    footer.append(&edit_status);
    footer.append(&status);
    footer.append(&changes);
    footer.append(&lists);

    let (path_row, path) = path_row();
    let body = canvas.scrolled();
    body.add_css_class("editor-table");
    let work = gtk::Box::new(gtk::Orientation::Vertical, 0);
    work.append(&body);
    work.append(&canvas.column_status());
    work.append(&path_row);
    let layout = gtk::Box::new(gtk::Orientation::Vertical, 0);
    layout.append(&work);
    layout.append(&footer);
    canvas.connect_map(|canvas| {
        canvas.grab_focus();
    });
    View {
        layout,
        canvas,
        path_row,
        path,
        more,
        footer,
        parts: vec![work.upcast(), commands.upcast(), lists.upcast()],
        status,
        changes,
        info,
        issues,
    }
}

/// The buttons for the commands of the grid, and the menu with those that are used less.
fn command_buttons(canvas: &Canvas) -> (gtk::Box, gio::Menu) {
    let commands = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let actions = gio::SimpleActionGroup::new();
    // The buttons are not in the canvas, so forward their actions to it.
    let forward = |name: &str| forward(canvas, &actions, name);
    for command in &canvas::BUTTONS {
        commands.append(
            &gtk::Button::builder()
                .label(command.label)
                .action_name(forward(command.name))
                // Clicking a button keeps keyboard focus in the grid.
                .focus_on_click(false)
                .build(),
        );
    }
    let menu = gio::Menu::new();
    append_commands(&menu, canvas::MORE_MENU, forward);
    let more = gtk::MenuButton::builder()
        .label("More")
        .menu_model(&menu)
        .build();
    commands.append(&more);
    commands.insert_action_group("grid", Some(&actions));
    (commands, menu)
}

/// A field with a path that can be selected and copied, but not changed.
fn path_row() -> (gtk::Box, gtk::Entry) {
    let path = gtk::Entry::builder().editable(false).hexpand(true).build();
    let label = gtk::Label::new(Some("Filepath:"));
    path.update_relation(&[gtk::accessible::Relation::LabelledBy(&[label.upcast_ref()])]);
    let row = gtk::Box::builder()
        .spacing(8)
        .css_classes(["editor-path"])
        .visible(false)
        .build();
    row.append(&label);
    row.append(&path);
    (row, path)
}

#[cfg(test)]
fn apply_dialog(canvas: &Canvas, action: &str, title: &str, value: &str) {
    canvas.activate_action(action, None).unwrap();
    let dialog = opened(title);
    widgets::<gtk::Entry>(&dialog)[0].set_text(value);
    let content = dialog.child().and_downcast::<gtk::Box>().unwrap();
    let button = content
        .last_child()
        .unwrap()
        .last_child()
        .and_downcast::<gtk::Button>()
        .unwrap();
    button.emit_clicked();
    assert!(!dialog.is_visible());
}
