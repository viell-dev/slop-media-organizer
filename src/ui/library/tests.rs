use std::{fs, path::Path};

use gtk::gdk;
use media_organizer::{
    folder::Column,
    grid::{CellId, FieldId, Position, RecordId},
    library::{Content, Song, Store},
    tags::{self, Custom, Field, Fields},
};

use super::{refresh::tests::Opened, *};
use crate::ui::{
    View,
    canvas::{DEFAULT_WIDTH, assert_label, input},
    frame::Frame,
    opened,
    testing::{button, field, respond},
    wait_for, wait_or_tell, widgets,
};

mod about;
mod adding;
mod advanced;
mod appearance;
mod artists;
mod browse;
mod busy;
mod computed;
mod converting;
mod custom;
mod date_parts;
mod deleting;
mod editor_playback;
mod equalizer;
mod file_layouts;
mod file_names;
mod forgetting;
mod languages;
mod libraries;
mod locations;
mod long_list;
mod lookup;
mod lyrics;
mod marks;
mod menu_entry;
mod metadata;
#[cfg(not(windows))]
mod mpris;
mod new_files;
mod only_in_library;
mod play;
mod playlist;
mod renaming;
mod replaygain;
mod ripping;
mod same_name;
mod screenshots;
mod search;
mod session;
mod settings;
#[cfg(windows)]
pub(in crate::ui) mod smtc;
mod subtracks;
mod tag_dialog;
mod tag_settings;
mod translations;
mod updates;
mod video;
mod visualizer;
mod window;
mod wizard;

pub(in crate::ui) use translations::translate;

/// The window of the library, which shows a folder as soon as its index is open.
fn build(
    app: &gtk::Application,
    paths: &Paths,
    folder: Option<PathBuf>,
) -> (gtk::ApplicationWindow, Rc<Library>) {
    let (window, library) = super::build(app, paths);
    library.state.borrow_mut().deferred = folder;
    (window, library)
}

/// Data, settings and the places of **This device** inside a test's own folder, so that no test lists
/// a real one, and no sound.
fn paths(dir: &Path) -> Paths {
    Paths {
        database: dir.join("data/library.sqlite3"),
        unusable: None,
        columns: dir.join("config/library-columns.ini"),
        editor_columns: dir.join("config/columns.ini"),
        computed_columns: dir.join("config/computed-columns.ini"),
        settings: dir.join("config/settings.ini"),
        templates: dir.join("config/rename.ini"),
        converting: dir.join("config/converting.ini"),
        programs: dir.join("data/programs"),
        wizard: dir.join("config/wizard.ini"),
        player: dir.join("config/player.ini"),
        panels: dir.join("config/panels.ini"),
        playlist: dir.join("data/playlist.m3u8"),
        playlist_columns: dir.join("config/playlist-columns.ini"),
        output: Output::Silent,
        portal: "io.github.viell_dev.TestPortal",
        places: Places {
            home: dir.join("home"),
            file_system: Some(dir.join("root")),
            drives: Some(Vec::new()),
        },
        copy: None,
        menu_entry: None,
    }
}

/// Index a folder, select files with the pointer and keyboard, sort and rearrange columns, edit
/// the selection in the editor and return, find missing files, restart on a new folder, start
/// again, add a folder under an open editor and remove the music folder. On the way, see the
/// library row above the folders, and reach an unreadable file through the list of issues.
pub(in crate::ui) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    for folder in ["Album", "Other"] {
        fs::create_dir_all(music.join(folder)).unwrap();
    }
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    for (name, title) in [
        ("Album/a.flac", "Charlie"),
        ("Album/b.flac", "Alpha"),
        ("Album/c.flac", "Bravo"),
        ("Other/d.flac", "Delta"),
    ] {
        let path = music.join(name);
        fs::copy(&fixture, &path).unwrap();
        let mut fields = Fields::from([(Field::Title, vec![title.to_owned()])]);
        if title == "Delta" {
            fields.insert(Field::ReleaseType, vec!["best of".to_owned()]);
        }
        tags::write(&path, &fields, &Custom::default()).unwrap();
    }
    fs::write(music.join("broken.mp3"), b"not audio").unwrap();
    let paths = paths(dir.path());
    assert_eq!(
        app.accels_for_action("win.edit-tags"),
        Vec::<glib::GString>::new()
    );

    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for_library(&library, 5, 1);
    wait_for(|| library.summary.text() == "Music · 5 files");
    assert_eq!(app.accels_for_action("win.edit-tags"), ["<Control>e"]);
    assert_eq!(app.accels_for_action("batch.save"), ["<Control>s"]);
    let can_convert = || enabled(&library, "convert-files");
    assert!(!can_convert(), "nothing is selected yet");

    crate::ui::canvas::assert_column_states(&library.canvas, "Files", true);
    select_while_drawing(&library.canvas, can_convert);
    select_with_input(&library);
    sort_and_move_columns(&library);
    edit_round_trip(&library, &music, &paths.database);
    context_menu(&library, &music);
    navigation(&library);
    nothing_selected(&library);
    library_rows(&library);
    row_limit(&library);
    missing_files(&library, &music);
    refresh::tests::libraries_switch_their_folders(window.upcast_ref());
    refresh_dialogs(&library, &music);
    issue_list(&library, &music);
    window.close();
    wait_for(|| !window.is_visible());

    // The reopened library shows a folder created since, once its refresh finds it.
    let new = music.join("New/e.flac");
    fs::create_dir(music.join("New")).unwrap();
    fs::copy(&fixture, &new).unwrap();
    let instance = Instance::default();
    instance.present(app, || Some(paths.clone()), vec![music.join("New")]);
    let library = instance.library.borrow().upgrade().unwrap();
    wait_for(|| library.summary.text() == "New · 1 file");
    wait_for_library(&library, 6, 1);
    // Starting again presents the same window, showing the folder asked for.
    instance.present(app, || Some(paths.clone()), vec![music.join("Album")]);
    wait_for(|| library.summary.text() == "Album · 3 files");
    assert_eq!(title_of(&library, "a.flac"), "Zulu");
    let window = library.window.upgrade().unwrap();
    assert_eq!(app.windows(), [window.clone().upcast::<gtk::Window>()]);

    queued_addition(
        &library,
        &dir.path().join("Extra"),
        &music.join("New"),
        |folder| instance.present(app, || Some(paths.clone()), vec![folder]),
    );
    remove_folder(&library, &music, &paths.database);
    window.close();
    wait_for(|| !window.is_visible());
}

/// Show a long list of issues, define, use and remove a custom tag, search, and browse by artist
/// and album, each in a library of its own. Add folders while others are refreshed,
/// and with the same name.
pub(in crate::ui) fn find_files(app: &gtk::Application) {
    long_list::show_far_file(app);
    custom::round_trip(app);
    custom::chosen_keys(app);
    search::round_trip(app);
    browse::round_trip(app);
    new_files::round_trip(app);
    busy::round_trip(app);
    same_name::round_trip(app);
}

/// Browse This device, arrange the Navigation panel in Settings, and make columns.
pub(in crate::ui) fn arrange(app: &gtk::Application) {
    libraries::round_trip(app);
    locations::round_trip(app);
    settings::round_trip(app);
    file_layouts::round_trip(app);
    computed::round_trip(app);
}

/// Define tags in Settings.
pub(in crate::ui) fn define_tags(app: &gtk::Application) {
    tag_settings::round_trip(app);
}

/// Choose how tags are written, and where from.
pub(in crate::ui) fn write_tags(app: &gtk::Application) {
    metadata::round_trip(app);
    session::round_trip(app);
    date_parts::round_trip(app);
    replaygain::round_trip(app);
    only_in_library::round_trip(app);
    file_names::round_trip(app);
    lookup::table(app);
    artists::round_trip(app);
}

/// Edit files one after the other.
pub(in crate::ui) fn fill_in_tags(app: &gtk::Application) {
    wizard::round_trip(app);
}

/// Choose how the app looks, and have it follow the desktop.
pub(in crate::ui) fn look(app: &gtk::Application) {
    appearance::round_trip(app);
    window::round_trip(app);
}

/// Update the app, and start it again in another language.
pub(in crate::ui) fn update(app: &gtk::Application) {
    updates::round_trip(app);
    updates::by_hand(app);
    updates::channels(app);
    languages::round_trip(app);
    menu_entry::round_trip(app);
    about::round_trip(app);
}

pub(in crate::ui) fn play_files(app: &gtk::Application) {
    play::before_closing(app);
    editor_playback::round_trip(app);
    play::round_trip(app);
    play::bar(app);
    #[cfg(unix)]
    play::slow(app);
    play::crossfade(app);
    lyrics::round_trip(app);
    #[cfg(not(windows))]
    mpris::round_trip(app);
    #[cfg(windows)]
    smtc::round_trip(app);
}

pub(in crate::ui) fn equalize(app: &gtk::Application) {
    equalizer::round_trip(app);
}

pub(in crate::ui) fn visualize(app: &gtk::Application) {
    visualizer::round_trip(app);
}

pub(in crate::ui) fn play_videos(app: &gtk::Application) {
    video::round_trip(app);
}

/// Make songs favorites and rate them.
pub(in crate::ui) fn rate_songs(app: &gtk::Application) {
    marks::round_trip(app);
}

/// Give files other names and folders after their tags.
pub(in crate::ui) fn rename_files(app: &gtk::Application) {
    renaming::round_trip(app);
    renaming::outside(app);
    renaming::disc(app);
    renaming::interrupted(app);
}

/// Make copies of files in another format.
pub(in crate::ui) fn convert_files(app: &gtk::Application) {
    converting::before_closing(app);
    converting::round_trip(app);
}

/// Make files of the songs on a CD.
pub(in crate::ui) fn rip_songs(app: &gtk::Application) {
    ripping::round_trip(app);
}

/// Delete files and folders.
pub(in crate::ui) fn delete_files(app: &gtk::Application) {
    deleting::round_trip(app);
    forgetting::round_trip(app);
}

/// Divide recordings into songs.
pub(in crate::ui) fn divide_recordings(app: &gtk::Application) {
    subtracks::round_trip(app);
}

pub(in crate::ui) fn play_a_playlist(app: &gtk::Application) {
    playlist::round_trip(app);
    adding::round_trip(app);
}

/// Take the pictures of the documentation site.
pub(in crate::ui) fn take_pictures(app: &gtk::Application) {
    screenshots::take_all(app);
}

/// A slow computer can draw without a pause while a song plays. The commands follow the selection
/// anyway.
fn select_while_drawing(canvas: &Canvas, can_convert: impl Fn() -> bool) {
    let drawing = canvas.add_tick_callback(|canvas, _| {
        canvas.queue_draw();
        std::thread::sleep(Duration::from_millis(40));
        glib::ControlFlow::Continue
    });
    input::click_row(canvas, 0);
    wait_for(&can_convert);
    drawing.remove();
    canvas.with_grid(Grid::select_none);
    wait_for(|| !can_convert());
}

/// Select a file with a click, move past a control row with Ctrl+Down and add another file
/// with Ctrl+Space.
fn select_with_input(library: &Library) {
    let canvas = &library.canvas;
    let first = row(library, "a.flac");
    assert_eq!(row(library, "b.flac"), first + 1);
    assert_eq!(row(library, "c.flac"), first + 2);
    input::click_row(canvas, first);
    assert_eq!(selected(library), ["a.flac"]);
    for _ in 0..2 {
        assert!(input::press(
            canvas,
            gdk::Key::Down,
            gdk::ModifierType::CONTROL_MASK
        ));
    }
    assert_eq!(
        selected(library),
        ["a.flac"],
        "Ctrl+Down only moves the focus"
    );
    assert!(input::press(
        canvas,
        gdk::Key::space,
        gdk::ModifierType::CONTROL_MASK
    ));
    assert_eq!(selected(library), ["a.flac", "c.flac"]);
    wait_for(|| library.summary.text() == "Music · 2 of 5 files selected");
    assert!(enabled(library, "edit-tags"));
    // Typing never starts an edit in the library.
    assert!(!input::press(
        canvas,
        gdk::Key::x,
        gdk::ModifierType::empty()
    ));
    assert!(canvas.editor().is_none());
}

fn sort_and_move_columns(library: &Library) {
    let canvas = &library.canvas;
    let title = column(library, Column::Tag(Field::Title));
    input::click_heading(canvas, title);
    assert_eq!(
        &names(library)[1..],
        ["b.flac", "c.flac", "a.flac", "d.flac"],
        "sorted by title, the file without one first"
    );
    assert_eq!(selected(library), ["c.flac", "a.flac"]);
    input::drag_column(canvas, title, -DEFAULT_WIDTH - 20);
    assert_eq!(column(library, Column::Tag(Field::Title)), title - 1);
    canvas.with_grid(|grid| assert!(grid.set_column_visible(field(Column::Folder), false)));
    assert_eq!(selected(library), ["c.flac", "a.flac"]);
    wait_for(|| library.summary.text() == "Music · 2 of 5 files selected");
}

/// A type from a file outside the editor is available to the selected files.
fn choose_from_library(view: &View) {
    let cell = CellId {
        field: field(Column::Tag(Field::ReleaseType)),
        record: RecordId(0),
    };
    view.canvas.with_grid(|grid| {
        grid.set_column_visible(cell.field, true);
        grid.select(
            grid.position(cell).unwrap(),
            media_organizer::grid::Select::Replace,
        );
    });
    assert!(crate::ui::press_key(
        &view.canvas,
        gtk::gdk::Key::F4,
        gtk::gdk::ModifierType::empty()
    ));
    let popup = crate::ui::widgets::<gtk::Popover>(&view.canvas)
        .into_iter()
        .find(WidgetExt::is_visible)
        .unwrap();
    let word = crate::ui::widgets::<gtk::Label>(&popup)
        .into_iter()
        .find(|label| label.text() == "best of")
        .unwrap();
    word.parent()
        .and_downcast::<gtk::CheckButton>()
        .unwrap()
        .emit_activate();
    popup.popdown();
    view.canvas
        .read_grid(|grid| assert_eq!(grid.value(cell), "best of"));
}

/// Edit both selected files, save one and discard the other, and see the library take the
/// saved value only.
fn edit_round_trip(library: &Library, music: &Path, database: &Path) {
    let indexed = |name: &str| {
        Store::open(database)
            .unwrap()
            .entries()
            .unwrap()
            .into_iter()
            .find(|entry| entry.path.file_name() == Some(name.as_ref()))
            .unwrap()
    };
    let control = music.join("Album/b.flac");
    let control_bytes = fs::read(&control).unwrap();
    let control_entry = indexed("b.flac");
    activate(library, "edit-tags");
    let (dialog, view) = editor_dialog("Edit Tags of 2 Files");
    wait_for(|| view.frame.status.text().is_empty());
    assert!(!enabled(library, "edit-tags"), "one editor at a time");
    let file_name = FieldId(0);
    let title = field(Column::Tag(Field::Title));
    let edited = |row| CellId {
        record: RecordId(row),
        field: title,
    };
    view.canvas.with_grid(|grid| {
        assert_eq!(grid.value(edited(0)), "Bravo");
        assert_eq!(
            grid.value(CellId {
                record: RecordId(1),
                field: file_name
            }),
            "a.flac",
            "the editor lists the files in the library's order"
        );
        assert!(grid.edit(edited(1), "Zulu"));
    });
    dialog.activate_action("batch.save", None).unwrap();
    wait_for(|| !dialog.is_visible());
    wait_for(|| title_of(library, "a.flac") == "Zulu");
    assert_eq!(selected(library), ["c.flac", "a.flac"]);

    activate(library, "edit-tags");
    let (dialog, view) = editor_dialog("Edit Tags of 2 Files");
    wait_for(|| view.frame.status.text().is_empty());
    choose_from_library(&view);
    view.canvas
        .with_grid(|grid| assert!(grid.edit(edited(0), "Discarded")));
    dialog.close();
    respond("Discard Edits");
    wait_for(|| !dialog.is_visible());
    wait_for(|| enabled(library, "refresh") && library.state.borrow().is_idle());
    assert_eq!(
        fs::read(&control).unwrap(),
        control_bytes,
        "the control stays"
    );
    assert_eq!(indexed("b.flac"), control_entry);
    assert_eq!(title_of(library, "c.flac"), "Bravo");
    assert_eq!(title_of(library, "b.flac"), "Alpha");
    assert_eq!(selected(library), ["c.flac", "a.flac"]);
    assert!(
        row(library, "a.flac") > row(library, "d.flac"),
        "the saved title sorts into place"
    );
    let disk = |name| {
        tags::read(&music.join("Album").join(name), &Custom::default())
            .unwrap()
            .fields[&Field::Title]
            .clone()
    };
    assert_eq!(
        (disk("a.flac"), disk("c.flac")),
        (vec!["Zulu".into()], vec!["Bravo".into()])
    );
    let titles: Vec<_> = Store::open(database)
        .unwrap()
        .entries()
        .unwrap()
        .into_iter()
        .filter_map(|entry| match entry.content {
            Content::Readable(info) => Some((
                entry.path.file_name()?.to_string_lossy().into_owned(),
                info.in_file(&Custom::default())
                    .values(Field::Title)
                    .join("; "),
            )),
            _ => None,
        })
        .collect();
    assert!(titles.contains(&("a.flac".into(), "Zulu".into())));
    assert!(titles.contains(&("c.flac".into(), "Bravo".into())));
}

fn context_menu(library: &Library, music: &Path) {
    let canvas = &library.canvas;
    let path = |name: &str| Some(crate::testing::native(&music.join("Album").join(name)));
    let attribute = |menu: &gtk::PopoverMenu, item, name| {
        let model = menu.menu_model().unwrap();
        // What is about the rows comes first, and what is about the columns after it.
        let rows = model.item_link(0, "section").unwrap_or(model);
        rows.item_attribute_value(item, name, None)
            .and_then(|value| value.get::<String>())
            .unwrap()
    };
    let label = |menu: &gtk::PopoverMenu, item| attribute(menu, item, "label");
    canvas.with_grid(Grid::select_none);
    wait_for(|| !enabled(library, "convert-files"));
    let menu = input::right_click_row(canvas, row(library, "b.flac"));
    assert!(
        enabled(library, "convert-files"),
        "the first entry can take the focus"
    );
    assert_eq!(
        selected(library),
        ["b.flac"],
        "right-click selects an unselected row"
    );
    assert_eq!(label(&menu, 0), "Edit Tags of 1 File");
    assert_eq!(attribute(&menu, 0, "action"), "win.edit-tags");
    assert_eq!(label(&menu, 1), "Edit Tags (wizard)");
    assert_eq!(attribute(&menu, 1, "action"), "win.edit-in-wizard");
    assert_eq!(label(&menu, 2), "Edit Subtracks");
    assert_eq!(attribute(&menu, 2, "action"), "win.edit-subtracks");
    assert_eq!(label(&menu, 3), "Rename 1 File");
    assert_eq!(attribute(&menu, 3, "action"), "win.rename-files");
    assert_eq!(label(&menu, 4), "Convert 1 File");
    assert_eq!(attribute(&menu, 4, "action"), "win.convert-files");
    assert_eq!(label(&menu, 5), "Calculate ReplayGain");
    assert_eq!(label(&menu, 6), "Add 1 File to Playlist");
    assert_eq!(attribute(&menu, 6, "action"), "win.add-to-playlist");
    assert_eq!(label(&menu, 7), "Play 1 File Next");
    assert_eq!(attribute(&menu, 7, "action"), "win.play-next");
    assert_eq!(file_manager::target(&menu), path("b.flac"));
    assert_eq!(label(&menu, 9), "Select All");
    assert_eq!(label(&menu, 10), "Delete 1 File");
    // The menu's own action names reach the window and the grid from where the menu sits.
    menu.activate_action(&attribute(&menu, 9, "action"), None)
        .unwrap();
    menu.popdown();
    let menu = input::right_click_heading(canvas);
    assert_eq!(label(&menu, 0), "Manage Columns");
    assert_eq!(attribute(&menu, 1, "action"), "grid.reset-columns");
    menu.popdown();
    let menu = input::right_click_row(canvas, row(library, "c.flac"));
    assert_eq!(
        selected(library).len(),
        5,
        "right-click inside the selection keeps it"
    );
    assert_eq!(label(&menu, 0), "Edit Tags of 5 Files");
    assert_eq!(
        file_manager::target(&menu),
        path("c.flac"),
        "the file that was clicked"
    );
    menu.popdown();
    assert!(input::press(
        canvas,
        gdk::Key::Menu,
        gdk::ModifierType::empty()
    ));
    assert!(menu.is_visible(), "the Menu key opens the menu");
    assert_eq!(
        file_manager::target(&menu),
        path("b.flac"),
        "the file with the focus"
    );
    // What is gone since is not shown, and the app says so.
    for action in ["file-manager.select", "file-manager.open"] {
        let gone = music.join("gone").to_variant();
        menu.activate_action(action, Some(&gone)).unwrap();
        respond("_Close");
    }
    menu.popdown();
}

/// Changing folders keeps the selected files that remain listed and drops the others, so no
/// selection hides outside the list.
fn navigation(library: &Library) {
    let Some(Target::Folder { root, .. }) = library.navigation.target() else {
        panic!("the added folder is shown");
    };
    let folder = |path: &str| Target::Folder {
        root,
        path: path.into(),
    };
    assert!(library.navigation.select(&folder("Album")));
    wait_for(|| library.summary.text() == "Album · 3 of 3 files selected");
    assert!(library.navigation.select(&folder("")));
    wait_for(|| library.summary.text() == "Music · 3 of 5 files selected");
    assert_eq!(
        selected(library),
        ["b.flac", "c.flac", "a.flac"],
        "the file outside Album was dropped"
    );
    set_library_subfolders(library, false);
    wait_for(|| library.summary.text() == "Music · 1 file");
    assert_eq!(selected(library), Vec::<String>::new());
    set_library_subfolders(library, true);
    wait_for(|| library.summary.text() == "Music · 5 files");
    assert!(library.navigation.select(&my_library(library)));
    wait_for(|| library.summary.text() == "My Library · 5 files");
}

/// The buttons above the list then take all files that it shows, and select none of them.
fn nothing_selected(library: &Library) {
    let root = library.state.borrow().roots[0].id;
    let path = "Album".into();
    assert!(library.navigation.select(&Target::Folder { root, path }));
    for (search, found, title) in [
        ("", "Album · 3 files", "Edit Tags of 3 Files"),
        ("Zulu", "Album · 1 of 3 files found", "Edit Tags of 1 File"),
    ] {
        library.search.set_text(search);
        wait_for(|| library.summary.text() == found);
        for (command, title) in [
            ("edit-tags", title),
            ("edit-in-wizard", "Edit Tags (wizard)"),
        ] {
            wait_for(|| enabled(library, command));
            activate(library, command);
            let dialog = opened(title);
            dialog.close();
            wait_for(|| !dialog.is_visible());
        }
        assert_eq!(selected(library), Vec::<String>::new());
        assert!(!enabled(library, "convert-files"));
    }
    // The command comes before the list has followed the search.
    library.search.set_text("");
    wait_for(|| library.summary.text() == "Album · 3 files");
    wait_for(|| enabled(library, "edit-tags"));
    library.search.set_text("Zulu");
    assert_eq!(library.summary.text(), "Album · 3 files");
    activate(library, "edit-tags");
    let dialog = opened("Edit Tags of 1 File");
    dialog.close();
    wait_for(|| !dialog.is_visible());
    library.search.set_text("");
    assert!(library.navigation.select(&my_library(library)));
    wait_for(|| library.summary.text() == "My Library · 5 files");
}

/// Apply the setting for library folders, including those under Unavailable files.
fn set_library_subfolders(library: &Library, include: bool) {
    let old = library.settings.borrow().clone();
    let mut new = old.clone();
    new.subfolders.library = include;
    library.apply_settings(&old, &new).unwrap();
}

/// The library every index starts with, as a navigation item.
fn my_library(library: &Library) -> Target {
    let state = library.state.borrow();
    assert_eq!(state.libraries.len(), 1);
    assert_eq!(state.libraries[0].name, "My Library");
    Target::Library(state.libraries[0].id)
}

/// The rows of the navigation tree in order, given those below the library and those for
/// unavailable files.
fn tree(folders: &[(u32, &str)], unavailable: &[(u32, &str)]) -> Vec<(u32, String)> {
    let tags = [
        "Artist",
        "Album artist",
        "Album",
        "Title",
        "Genre",
        "Release year",
        "Recording year",
        "Release type",
        "Label",
        "Favorite",
        "Rating",
    ];
    let rows = [(0, "Entire collection"), (0, "My Library")].into_iter();
    let rows = rows.chain(folders.iter().copied());
    let rows = rows.chain([(0, "This device")]);
    let rows = rows.chain(unavailable.iter().copied());
    let rows = rows.chain(tags.map(|name| (0, name)));
    rows.map(|(depth, name)| (depth, name.to_owned())).collect()
}

/// A library has its library folders below it. Bringing the tree up to date keeps the selected
/// row, or moves to the nearest row above one that has gone.
fn library_rows(library: &Library) {
    let navigation = &library.navigation;
    let my_library = my_library(library);
    let (libraries, roots, entries) = {
        let state = library.state.borrow();
        (
            state.libraries.clone(),
            state.roots.clone(),
            state.entries.clone(),
        )
    };
    assert!(
        roots
            .iter()
            .all(|root| Target::Library(root.library) == my_library)
    );
    let folder = |path: &str| Target::Folder {
        root: roots[0].id,
        path: path.into(),
    };
    let expanded = tree(&[(1, "Music"), (2, "Album"), (2, "Other")], &[]);
    assert_eq!(navigation.rows(), expanded);
    let album = ["My Library", "Music", "Album"];
    assert!(!navigation.is_expandable(&["Entire collection"]));
    assert!(navigation.is_expandable(&album[..2]));
    assert!(!navigation.is_expandable(&album), "it has no subfolders");
    assert!(navigation.select(&folder("Album")));
    wait_for(|| library.summary.text() == "Album · 3 files");
    assert_eq!(
        navigation.library().map(Target::Library),
        Some(my_library.clone())
    );
    assert!(!library.show_folders(), "the selected folder stays");
    assert_eq!(navigation.target(), Some(folder("Album")));

    // The tree without the files of Album, then without any library folder.
    let rest: Vec<_> = entries
        .iter()
        .filter(|entry| !entry.path.starts_with("Album"))
        .map(AsRef::as_ref)
        .collect();
    let shown = |roots: &[Root], folders| Shown {
        libraries: libraries.clone(),
        roots: roots.to_vec(),
        folders,
        unavailable: Vec::new(),
    };
    assert!(navigation.show(shown(&roots, folders(&roots, rest))));
    assert_eq!(navigation.target(), Some(folder("")), "the folder above");
    assert_eq!(navigation.rows(), tree(&[(1, "Music"), (2, "Other")], &[]));
    assert!(navigation.show(shown(&[], Vec::new())));
    assert_eq!(navigation.target(), Some(my_library.clone()), "its library");
    assert_eq!(navigation.rows(), tree(&[], &[]));
    assert!(!library.show_folders());
    assert_eq!(
        navigation.rows(),
        tree(&[(1, "Music")], &[]),
        "new folders are collapsed"
    );

    // Another folder with the same name gives this one a longer name, which keeps what is expanded.
    assert!(navigation.select(&folder("Album")));
    let above = roots[0].path.parent().unwrap();
    let mut twins = roots.clone();
    twins.push(Root {
        id: RootId(roots[0].id.0 + 100),
        path: above.join("New/Music"),
        ..roots[0].clone()
    });
    let rows = folders(&twins, entries.iter().map(AsRef::as_ref));
    let longer = format!("Music ({})", above.file_name().unwrap().display());
    let both = [
        (1, &*longer),
        (2, "Album"),
        (2, "Other"),
        (1, "Music (New)"),
    ];
    assert!(!navigation.show(shown(&twins, rows)));
    assert_eq!(navigation.rows(), tree(&both, &[]));
    assert_eq!(navigation.target(), Some(folder("Album")));
    assert!(navigation.select(&my_library));
    assert!(!library.show_folders());
    assert_eq!(
        navigation.rows(),
        expanded,
        "also with nothing chosen there"
    );
    navigation.expand_below(&album[..2], false);
    assert!(!library.show_folders());

    // A collapsed library stays collapsed, and its rows return below it once expanded, with the
    // expanded ones among them.
    assert!(navigation.select(&folder("Other")));
    wait_for(|| library.summary.text() == "Other · 1 file");
    assert!(navigation.select(&my_library));
    wait_for(|| library.summary.text() == "My Library · 5 files");
    assert_eq!(navigation.rows(), expanded);
    navigation.expand_below(&["My Library"], false);
    assert!(!library.show_folders());
    assert_eq!(navigation.rows(), tree(&[], &[]));
    navigation.expand_below(&["My Library"], true);
    assert_eq!(navigation.rows(), tree(&[(1, "Music")], &[]));
    navigation.expand_below(&["My Library", "Music"], true);
    assert_eq!(navigation.rows(), expanded);
    assert!(!library.show_folders());
    assert_eq!(navigation.rows(), expanded, "where nothing is selected");
}

/// A scope with more files than the list can show lists none of them and says why, so no command
/// acts on files out of sight.
fn row_limit(library: &Library) {
    library.state.borrow_mut().max_rows = 4;
    library.show_scope();
    assert_eq!(
        library.summary.text(),
        "My Library has 5 files, more than the 4 a list can show. Choose a row with fewer."
    );
    assert_eq!(library.canvas.read_grid(Grid::rows), 0);
    assert!(!enabled(library, "edit-tags"));
    let root = library.state.borrow().roots[0].id;
    assert!(library.navigation.select(&Target::Folder {
        root,
        path: "Album".into(),
    }));
    wait_for(|| library.summary.text() == "Album · 3 files");
    library.state.borrow_mut().max_rows = usize::try_from(MAX_ROWS).unwrap();
    assert!(library.navigation.select(&my_library(library)));
    wait_for(|| library.summary.text() == "My Library · 5 files");
}

/// A folder added just before the editor opens joins My Library without moving the list, and a
/// folder asked for while the editor is open, as by starting the app again, is shown once the
/// editor closes.
fn queued_addition(library: &Rc<Library>, extra: &Path, new: &Path, present: impl Fn(PathBuf)) {
    let my_library = my_library(library);
    assert!(library.navigation.select(&my_library));
    wait_for(|| library.summary.text() == "My Library · 6 files");
    input::click_row(&library.canvas, row(library, "e.flac"));
    wait_for(|| library.summary.text() == "My Library · 1 of 6 files selected");
    fs::create_dir(extra).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    fs::copy(fixture, extra.join("f.flac")).unwrap();
    library.show_folder(extra.to_owned());
    activate(library, "edit-tags");
    let (dialog, view) = editor_dialog("Edit Tags of 1 File");
    wait_for(|| view.frame.status.text().is_empty());
    present(new.to_owned());
    wait_for(|| library.state.borrow().deferred.is_some());
    wait_for(|| library.state.borrow().is_idle());
    assert_eq!(
        library.state.borrow().roots.len(),
        2,
        "the folder was added"
    );
    assert!(
        library
            .state
            .borrow()
            .roots
            .iter()
            .all(|root| Target::Library(root.library) == my_library),
        "to the selected library"
    );
    wait_for(|| library.summary.text() == "My Library · 1 of 7 files selected");

    let title = CellId {
        record: RecordId(0),
        field: field(Column::Tag(Field::Title)),
    };
    view.canvas
        .with_grid(|grid| assert!(grid.edit(title, "Echo")));
    dialog.activate_action("batch.save", None).unwrap();
    wait_for(|| !dialog.is_visible());
    wait_for(|| library.summary.text() == "New · 1 of 1 file selected");
    wait_for(|| title_of(library, "e.flac") == "Echo");
}

/// A file that disappears stays listed with its last values, is no issue, and returns. So does
/// every file of a library folder that cannot be read, which is an issue itself.
fn missing_files(library: &Library, music: &Path) {
    let path = music.join("Other/d.flac");
    let held = music.with_file_name("held.flac");
    let absent = |presence| {
        let state = library.state.borrow();
        let entries = state.entries.iter();
        entries.filter(|entry| entry.presence == presence).count()
    };
    let missing = || absent(Presence::Missing);
    fs::rename(&path, &held).unwrap();
    refresh(library);
    wait_for(|| settled(library, 5, 1) && missing() == 1);
    assert_eq!(title_of(library, "d.flac"), "Delta");
    let navigation = &library.navigation;
    let folders = [(1, "Music"), (2, "Album"), (2, "Other")];
    let files = (0, "Unavailable files");
    assert_eq!(navigation.rows(), tree(&folders, &[files]));
    // Only a file that is there can be shown.
    let song = |name| {
        let row = row(library, name);
        library.canvas.read_grid(|grid| {
            let record = grid.record_at(row).unwrap();
            grid.source::<Files>().unwrap().song(record)
        })
    };
    let offered = |song: &Song| {
        let item = file_manager::song_item(Some(song));
        item.attribute_value("target", None).is_some()
    };
    let mut on_cd = song("broken.mp3");
    assert!(offered(&on_cd) && !offered(&song("d.flac")));
    if cfg!(unix) {
        on_cd.folder = Path::new("/run/user/1000/gvfs/cdda:host=sr0").into();
        assert!(!offered(&on_cd));
    }
    let note = |name| detail(library, name, Column::FileName);
    let gone = note("d.flac").unwrap();
    assert!(gone.starts_with("Missing: the last refresh"), "{gone}");
    assert_eq!(note("broken.mp3").as_deref(), Some(UNRECOGNIZED));
    assert_eq!(note("a.flac"), None);
    fs::rename(&held, &path).unwrap();
    refresh(library);
    wait_for(|| settled(library, 5, 1) && missing() == 0);
    assert_eq!(note("d.flac"), None);
    assert_eq!(navigation.rows(), tree(&folders, &[]));

    let away = music.with_file_name("Away");
    fs::rename(music, &away).unwrap();
    refresh(library);
    wait_for(|| settled(library, 5, 1) && absent(Presence::Unreachable) == 5);
    for name in ["a.flac", "broken.mp3"] {
        let lost = note(name).unwrap();
        assert!(
            lost.starts_with("Not reachable: the last refresh"),
            "{lost}"
        );
    }
    assert_eq!(title_of(library, "d.flac"), "Delta");
    {
        let state = library.state.borrow();
        assert_eq!(state.issues()[0].0.path(), music);
    }
    unavailable_files(library, || {
        fs::rename(&away, music).unwrap();
        refresh(library);
    });
    wait_for(|| settled(library, 5, 1) && absent(Presence::Found) == 5);
}

/// **Unavailable files** has the folders that files are missing from, and goes away with the
/// last of them, which leaves every file in view.
fn unavailable_files(library: &Library, find_again: impl Fn()) {
    let navigation = &library.navigation;
    let choose = |names: &[&str], summary: &str| {
        navigation.choose_below(names);
        wait_for(|| library.summary.text() == summary);
    };
    choose(&["Unavailable files"], "Unavailable files · 5 files");
    navigation.expand_below(&["Unavailable files"], true);
    let music = ["Unavailable files", "Music"];
    choose(&music, "Music · 5 files");
    navigation.expand_below(&music, true);
    assert_eq!(navigation.below(&music), ["Album", "Other"]);
    set_library_subfolders(library, false);
    wait_for(|| library.summary.text() == "Music · 1 file");
    set_library_subfolders(library, true);
    let other = ["Unavailable files", "Music", "Other"];
    choose(&other, "Other · 1 file");
    let menu = navigation.right_click(2, "Other").expect("a menu opens");
    assert_eq!(
        menu_items(&menu.menu_model().unwrap()).len(),
        2,
        "a refresh and the file manager, but nothing that deletes the files that are left"
    );
    menu.popdown();

    find_again();
    wait_for(|| library.summary.text() == "Entire collection · 5 files");
    assert_eq!(navigation.target(), Some(Target::All));
    let folders = [(1, "Music"), (2, "Album"), (2, "Other")];
    assert_eq!(navigation.rows(), tree(&folders, &[]));
    assert!(navigation.select(&my_library(library)));
    wait_for(|| library.summary.text() == "My Library · 5 files");
}

/// Refresh asks which library folders to look at and how, and Enter starts it as it is. The
/// context menu of a folder asks the same for that folder, where a missing file is forgotten.
fn refresh_dialogs(library: &Library, music: &Path) {
    let open = |action: &str| {
        activate(library, action);
        refresh::tests::opened("Refresh")
    };
    let active = |opened: &Opened| -> Vec<bool> {
        let checks = opened.checks.iter();
        checks.map(CheckButtonExt::is_active).collect()
    };
    let path = music.join("Other/d.flac");
    let held = music.with_file_name("held.flac");
    fs::rename(&path, &held).unwrap();
    let opened = open("refresh");
    assert!(opened.dialog.is_modal());
    assert_eq!(active(&opened), [true, true, true, false]);
    let focus = gtk::prelude::GtkWindowExt::focus(&opened.dialog);
    assert_eq!(focus, opened.dialog.default_widget(), "Enter starts it");
    let [_, folder, remove, _] = &opened.checks[..] else {
        unreachable!();
    };
    assert_eq!(opened.labels[1..3], ["My Library", "Music"]);
    assert_eq!(folder.tooltip_text().unwrap(), music.display().to_string());
    folder.set_active(false);
    assert!(!opened.refresh.is_sensitive(), "nothing to refresh");
    folder.set_active(true);
    assert!(opened.refresh.is_sensitive());
    // Without removing, the file is only marked.
    remove.set_active(false);
    opened.refresh.emit_clicked();
    wait_for(|| !opened.dialog.is_visible() && settled(library, 5, 1));
    assert!(detail(library, "d.flac", Column::FileName).is_some());

    // F5 asks too, and closing the question does nothing.
    let opened = open("refresh");
    assert_eq!(
        active(&opened),
        [true, true, true, false],
        "the choices start over"
    );
    opened.dialog.close();
    wait_for(|| !opened.dialog.is_visible());
    assert!(settled(library, 5, 1));

    let navigation = &library.navigation;
    let labels = |depth, name| {
        let menu = navigation.right_click(depth, name).expect("a menu opens");
        let model = menu.menu_model().unwrap();
        (menu, menu_items(&model))
    };
    let (menu, items) = labels(1, "Music");
    let names: Vec<_> = items.iter().map(|item| item.0.as_str()).collect();
    let [_, show, ..] = names[..] else {
        panic!("a library folder has four commands, not {names:?}");
    };
    let remove = "Remove Folder from Library";
    assert_eq!(names, ["Refresh", show, remove, "Delete Folder"]);
    assert_eq!(file_manager::target(&menu).unwrap(), music);
    let (menu, items) = labels(2, "Other");
    assert_eq!(file_manager::target(&menu).unwrap(), music.join("Other"));
    let [(label, action, target), _, (last, ..)] = &items[..] else {
        panic!("a subfolder can only be refreshed, shown and deleted, not {items:?}");
    };
    assert_eq!(last, "Delete Folder");
    assert_eq!(label, "Refresh");
    menu.activate_action(action, Some(target)).unwrap();
    let opened = refresh::tests::opened("Refresh Folder");
    let other = music.join("Other");
    assert_eq!(opened.labels[1], other.display().to_string());
    assert_eq!(active(&opened), [true, false]);
    opened.refresh.emit_clicked();
    wait_for_library(library, 4, 1);
    assert_eq!(navigation.name(), "Music", "the folder has no files left");
    wait_for(|| library.summary.text() == "Music · 4 files");

    // The file is as good as new when it returns.
    fs::rename(&held, &path).unwrap();
    let opened = open("refresh");
    opened.refresh.emit_clicked();
    wait_for_library(library, 5, 1);
    assert_eq!(title_of(library, "d.flac"), "Delta");
    assert!(navigation.select(&my_library(library)));
    wait_for(|| library.summary.text() == "My Library · 5 files");
}

/// The label, action and target of each command in a menu that is given a folder.
fn menu_items(menu: &gio::MenuModel) -> Vec<(String, String, glib::Variant)> {
    let items = (0..menu.n_items()).filter_map(|index| {
        let attribute = |name| menu.item_attribute_value(index, name, None);
        let text = |name| attribute(name).unwrap().get().unwrap();
        Some((text("label"), text("action"), attribute("target")?))
    });
    items.collect()
}

const UNRECOGNIZED: &str = "Not a recognized audio file";
const UNKNOWN_FORMAT: &str =
    "Cannot read audio metadata: no format could be determined from the provided file";

/// The button in the corner lights up for a file that cannot be read and a folder that cannot
/// be listed, and opens a window that names both. Closing that changes nothing.
fn issue_list(library: &Library, music: &Path) {
    // A link to nowhere cannot be listed, whoever runs the test.
    let link = music.join("Album/nowhere.flac");
    crate::testing::symlink("nowhere", &link).unwrap();
    refresh(library);
    wait_for_library(library, 5, 2);
    let root = library.state.borrow().roots[0].id;
    assert!(library.navigation.select(&Target::Folder {
        root,
        path: "Album".into(),
    }));
    wait_for(|| library.summary.text() == "Album · 3 files");
    input::click_row(&library.canvas, row(library, "c.flac"));
    wait_for(|| library.summary.text() == "Album · 1 of 3 files selected");

    let button = &library.issues.widget;
    assert!(button.is_visible() && button.is_sensitive() && button.is_focusable());
    assert_eq!(button.tooltip_text().unwrap(), "2 issues");
    button.emit_clicked();
    let opened = issues::Opened::library();
    assert!(opened.window.is_modal());
    crate::ui::testing::assert_colored(&opened.window, crate::ui::appearance::Panel::Files);
    assert_label(&opened.list, "Library issues");
    let folder = music.parent().unwrap().file_name().unwrap();
    let slash = std::path::MAIN_SEPARATOR;
    let above = format!("…{slash}{}{slash}Music{slash}", folder.display());
    let album = format!("…{slash}Music{slash}Album{slash}");
    let unlisted = "Cannot access it: not found".to_owned();
    assert_eq!(
        opened.issues(),
        [
            ["Failed to list: nowhere.flac".to_owned(), album, unlisted],
            [
                "Failed to read: broken.mp3".to_owned(),
                above.clone(),
                UNRECOGNIZED.to_owned()
            ],
        ]
    );
    wait_for(|| issue_lines(&opened.list).len() == 2);
    let lines = &issue_lines(&opened.list)[1];
    let texts: Vec<_> = lines.iter().map(gtk::Label::text).collect();
    let path = format!("Path: {above}");
    assert_eq!(
        texts,
        [
            "Failed to read: broken.mp3",
            &path,
            UNRECOGNIZED,
            UNKNOWN_FORMAT
        ]
    );
    assert_eq!(
        lines[1].tooltip_text().unwrap(),
        format!("{}{slash}", music.display()),
        "the full path shows on hover"
    );
    assert!(!opened.show.is_sensitive(), "no list has the unlisted file");
    // The copied text says where the files are.
    let copied = ["Album/nowhere.flac", "broken.mp3"]
        .into_iter()
        .zip(issue_lines(&opened.list));
    let copied = copied.map(|(name, lines)| {
        let mut lines: Vec<_> = lines.iter().map(|line| line.text().to_string()).collect();
        let path = crate::testing::native(&music.join(name));
        lines[1] = format!("Path: {}", path.display());
        lines.join("\n")
    });
    let copied: Vec<_> = copied.collect();
    let model = opened.list.model().unwrap();
    opened.select(1);
    assert_eq!(opened.copy(), copied[1]);
    model.select_all();
    assert_eq!(opened.copy(), copied.join("\n\n"));
    model.unselect_all();
    assert_eq!(
        opened.window.default_widget().as_ref(),
        Some(opened.show.upcast_ref::<gtk::Widget>())
    );
    wait_for(|| opened.list.focus_child().is_some());
    opened.list.emit_by_name::<()>("activate", &[&0u32]);
    assert!(opened.window.is_visible(), "it has nothing to show either");

    // Escape closes the list and the library is as it was.
    input::escape(&opened.window);
    wait_for(|| !opened.window.is_visible());
    assert_eq!(library.summary.text(), "Album · 1 of 3 files selected");
    assert_eq!(selected(library), ["c.flac"]);

    show_in_list(library, music);
    // The next refresh of the folder finds the issue settled.
    fs::remove_file(&link).unwrap();
    refresh(library);
    wait_for_library(library, 5, 1);
}

/// The lines in view of each issue, from the top.
fn issue_lines(list: &gtk::ListView) -> Vec<Vec<gtk::Label>> {
    let children = |widget: &gtk::Widget| {
        let first = widget.first_child();
        std::iter::successors(first, WidgetExt::next_sibling)
    };
    // The context menu is a child of the list as well.
    let rows = children(list.upcast_ref()).filter(|child| !child.is::<gtk::Popover>());
    let blocks = rows.filter_map(|row| row.first_child());
    let lines = blocks.map(|block| {
        let lines = children(&block).filter_map(|line| line.downcast::<gtk::Label>().ok());
        lines.filter(WidgetExt::is_visible).collect()
    });
    lines.collect()
}

/// Show in List selects the files of the chosen issues, moving to all files when the folder in
/// view lacks them.
fn show_in_list(library: &Library, music: &Path) {
    library.issues.widget.emit_clicked();
    let opened = issues::Opened::library();
    opened.list.model().unwrap().select_all();
    assert!(opened.show.is_sensitive());
    let clicked = file_manager::target(&opened.right_click()).unwrap();
    assert_eq!(clicked, music.join("Album/nowhere.flac"));
    opened.show.emit_clicked();
    wait_for(|| !opened.window.is_visible());
    wait_for(|| library.summary.text() == "Entire collection · 1 of 5 files selected");
    assert_eq!(library.navigation.target(), Some(Target::All));
    assert_eq!(selected(library), ["broken.mp3"]);
    let focused = library.canvas.read_grid(|grid| grid.cursor().unwrap().row);
    assert_eq!(
        focused,
        row(library, "broken.mp3"),
        "the shown file has the focus, which is scrolled into view"
    );
    let name = column(library, Column::FileName);
    wait_for(|| input::row_in_view(&library.canvas, focused));
    assert_eq!(
        input::tip(&library.canvas, focused, name).as_deref(),
        Some(UNRECOGNIZED),
        "the list has the reason on hover"
    );

    // Enter and a double-click show the file too, here in the list already in view.
    input::click_row(&library.canvas, row(library, "c.flac"));
    library.issues.widget.emit_clicked();
    let opened = issues::Opened::library();
    opened.select(1);
    opened.list.emit_by_name::<()>("activate", &[&1u32]);
    wait_for(|| !opened.window.is_visible());
    wait_for(|| library.summary.text() == "Entire collection · 1 of 5 files selected");
    assert_eq!(selected(library), ["broken.mp3"]);
    // Without a window manager, as in CI, nothing activates the library's window again.
    assert!(library.canvas.is_focus());
}

/// Removing a folder forgets its files in every scope, including one chosen meanwhile.
fn remove_folder(library: &Library, music: &Path, database: &Path) {
    let roots = Store::open(database).unwrap().roots().unwrap();
    let root = roots.iter().find(|root| root.path == music).unwrap().id;
    assert!(library.navigation.select(&Target::Folder {
        root,
        path: PathBuf::new(),
    }));
    assert!(enabled(library, "remove-from-library"));
    let menu = library.navigation.right_click(1, "Music").unwrap();
    let (label, action, target) = menu_items(&menu.menu_model().unwrap()).remove(2);
    assert_eq!(label, "Remove Folder from Library");
    menu.activate_action(&action, Some(&target)).unwrap();
    respond("Remove from Library");
    assert!(library.navigation.select(&my_library(library)));
    wait_for(|| library.state.borrow().roots.len() == 1);
    assert_eq!(library.summary.text(), "My Library · 1 file");
    assert_eq!(names(library), ["f.flac"]);
    let left = Store::open(database).unwrap().roots().unwrap();
    assert_eq!(left.len(), roots.len() - 1);
    assert!(left.iter().all(|known| known.id != root));
    assert!(music.join("Album/a.flac").exists(), "files stay on disk");
}

fn editor_dialog(title: &str) -> (gtk::Window, View) {
    let dialog = opened(title);
    let layout = dialog.child().and_downcast::<gtk::Box>().unwrap();
    let work = layout.first_child().unwrap();
    let canvas = widgets::<Canvas>(&work).remove(0);
    let path_row = work.last_child().and_downcast::<gtk::Box>().unwrap();
    let path = path_row.last_child().and_downcast().unwrap();
    let footer = layout.last_child().and_downcast::<gtk::Box>().unwrap();
    let issues = widgets::<gtk::Button>(&footer)
        .into_iter()
        .find(|button| button.has_css_class("issues"))
        .unwrap();
    let info = issues.prev_sibling().and_downcast::<gtk::Button>().unwrap();
    let lists = issues.parent().unwrap();
    let changes = lists.prev_sibling().and_downcast::<gtk::Label>().unwrap();
    let status = changes.prev_sibling().and_downcast().unwrap();
    (
        dialog,
        View {
            frame: Frame {
                cells: canvas.cells().clone(),
                layout,
                path_row,
                path,
                more: gio::Menu::new(),
                footer,
                parts: Vec::new(),
                status,
                changes,
                info: ListButton::of(info),
                issues: ListButton::of(issues),
            },
            canvas,
        },
    )
}

/// Refresh every library folder without asking, as at the start.
fn refresh(library: &Library) {
    let library = library.this.upgrade().unwrap();
    library.send(Job::Refresh(Refresh::default()));
}

/// Run a window action, as its button, menu item or shortcut would.
fn activate(library: &Library, name: &str) {
    assert!(enabled(library, name), "{name} is enabled");
    library.action(name).unwrap().activate(None);
}

fn enabled(library: &Library, name: &str) -> bool {
    library.action(name).unwrap().is_enabled()
}

/// The display column showing `column`.
fn column(library: &Library, column: Column) -> usize {
    library.canvas.read_grid(|grid| {
        (0..grid.columns())
            .find(|&index| grid.field(index) == field(column))
            .unwrap()
    })
}

/// File names in display order, even if the file name column is hidden or moved.
fn names(library: &Library) -> Vec<String> {
    library.canvas.read_grid(|grid| {
        let records = (0..grid.rows()).map(|row| grid.record_at(row).unwrap());
        file_names(grid, records)
    })
}

fn file_names(grid: &Grid, records: impl IntoIterator<Item = RecordId>) -> Vec<String> {
    let field = field(Column::FileName);
    records
        .into_iter()
        .map(|record| grid.value(CellId { record, field }).into_owned())
        .collect()
}

fn row(library: &Library, name: &str) -> u32 {
    let row = names(library)
        .iter()
        .position(|known| known == name)
        .unwrap();
    u32::try_from(row).unwrap()
}

/// The selected file names in display order.
/// Select the files with these names.
fn select(library: &Library, files: &[&str]) {
    let rows = names(library);
    let mut rows = (0..).zip(rows).filter(|(_, name)| files.contains(&&**name));
    let (first, _) = rows.next().unwrap();
    input::click_row(&library.canvas, first);
    let mut at = first;
    for (row, _) in rows {
        for _ in at..row {
            let control = gdk::ModifierType::CONTROL_MASK;
            assert!(input::press(&library.canvas, gdk::Key::Down, control));
        }
        let control = gdk::ModifierType::CONTROL_MASK;
        assert!(input::press(&library.canvas, gdk::Key::space, control));
        at = row;
    }
    assert_eq!(selected(library).len(), files.len());
}

fn selected(library: &Library) -> Vec<String> {
    library
        .canvas
        .read_grid(|grid| file_names(grid, grid.selected_records()))
}

fn text(library: &Library, name: &str, column: Column) -> String {
    let row = row(library, name);
    library.canvas.read_grid(|grid| {
        let record = grid.cell(Position { row, column: 0 }).record;
        grid.value(CellId {
            record,
            field: field(column),
        })
        .into_owned()
    })
}

/// The longer explanation behind a cell, which the list shows on hover.
fn detail(library: &Library, name: &str, column: Column) -> Option<String> {
    let row = row(library, name);
    library.canvas.read_grid(|grid| {
        let record = grid.cell(Position { row, column: 0 }).record;
        let field = field(column);
        grid.detail(CellId { record, field })
            .map(std::borrow::Cow::into_owned)
    })
}

/// Whether the index thread is done, the status line says nothing, and the library has this
/// number of `files` and the window this number of `issues`.
fn settled(library: &Library, files: usize, issues: usize) -> bool {
    let state = library.state.borrow();
    state.is_idle()
        && library.status.text().is_empty()
        && state.entries.len() == files
        && library.issues.count() == issues
}

/// Wait until the library is [`settled`], or tell what is missing.
#[track_caller]
fn wait_for_library(library: &Library, files: usize, issues: usize) {
    wait_or_tell(
        || settled(library, files, issues),
        || {
            let state = library.state.borrow();
            format!(
                "The library did not settle with {files} files and {issues} issues: it has {} \
                 files and {} issues, the status line says {:?}, {} changes are being made and \
                 these jobs are left: {:?}",
                state.entries.len(),
                library.issues.count(),
                library.status.text(),
                state.changing,
                state.pending,
            )
        },
    );
}

fn title_of(library: &Library, name: &str) -> String {
    text(library, name, Column::Tag(Field::Title))
}
