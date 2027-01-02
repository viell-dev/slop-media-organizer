//! **Rename Files**: the window, its templates, and how the library, the playlist and the lists
//! follow the files.

use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use gtk::{gdk, gio, glib, prelude::*};
use media_organizer::{
    grid::RecordId,
    library::{Playlist, Renamed, RenamedFiles},
    rename::{Part, Template, Value, text},
    tags::{self, Custom, Field, Fields, Kept},
    tr,
};

use super::{
    Library, Paths, activate, build, enabled, input, names, paths, playlist, refresh, select,
    selected, settled, title_of, wait_for, wait_for_library,
};
use crate::{
    testing::{Locked, native, slashes},
    ui::{
        library::renaming::new_paths, opened, press_key, session, spaces, testing::button, widgets,
    },
};

const MIXED: [&str; 3] = ["Ada Fern - One.flac", "Ada Fern - Two.flac", "three.flac"];
const RENAMED: [&str; 3] = [
    "Ada Fern - One.flac",
    "Ada Fern - Three.flac",
    "Ada Fern - Two.flac",
];

/// Rename files after a built-in template and back, look at names that clash, make a template and
/// use it, and undo that after starting again. Then change the template and delete it.
pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    // Two of them have the name of each other.
    write_song(&music.join("Mixed").join(MIXED[0]), "Two", "2");
    write_song(&music.join("Mixed").join(MIXED[1]), "One", "1");
    write_song(&music.join("Mixed").join(MIXED[2]), "Three", "3");
    fs::write(music.join("Mixed/cover.jpg"), "picture").unwrap();
    write_song(&music.join("Clash/a.flac"), "Same", "1");
    write_song(&music.join("Clash/b.flac"), "Same", "2");
    let paths = paths(dir.path());

    let (window, library) = start(app, &paths, &music, 5);
    assert_eq!(app.accels_for_action("win.rename-files"), ["F2"]);
    take_all(&library);
    playlist::add(&library, &["three.flac", MIXED[0]]);
    wait_for_the_names(&library);
    trade_names(&library, &music);
    clash(&library, &music);
    make_a_template(&library);
    move_and_close(&library, &music);
    window.close();
    wait_for(|| !window.is_visible());

    let (window, library) = start(app, &paths, &music, 5);
    undo_after_a_start(&library, &music);
    change_and_delete(&library, &paths);
    let mut songs = songs_of_the_playlist(&library);
    window.close();
    wait_for(|| !window.is_visible());

    // The app crashes once two songs have each other's names, and before anything else has followed.
    // The playlist does so at the next start, and only once.
    let [first, second] = &songs[..] else {
        panic!("{songs:?}");
    };
    crash_after_a_trade(dir.path(), &music, first, second);
    songs.reverse();
    for _ in 0..2 {
        let (window, library) = start(app, &paths, &music, 5);
        assert_eq!(songs_of_the_playlist(&library), songs);
        window.close();
        wait_for(|| !window.is_visible());
    }
}

/// Leave the notes and the files as a crash does that comes right after this rename.
fn crash_after_a_trade(dir: &Path, music: &Path, first: &Path, second: &Path) {
    std::thread::sleep(Duration::from_millis(50));
    let between = music.join("between");
    for (from, to) in [(first, &*between), (second, first), (&*between, second)] {
        fs::rename(from, to).unwrap();
    }
    let [music, first, second] = [music, first, second].map(Path::display);
    let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let notes = format!(
        "renames\t1\nact\tmove\nfile\t1\t{first}\t{second}\t{music}\t0\t0\n\
         file\t1\t{second}\t{first}\t{music}\t0\t0\nready\nparking\nplacing\ncommitted\t{}\n",
        time.as_nanos()
    );
    fs::write(dir.join("data/rename-pending.txt"), notes).unwrap();
}

/// Move files out of the library and back, and rename some that were never in it, in a folder under
/// **This device**. Then leave a rename that has stopped halfway as it is.
pub(super) fn outside(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    write_song(&music.join("Album/a.flac"), "One", "1");
    write_song(&music.join("Album/b.flac"), "Two", "2");
    write_song(&dir.path().join("home/Loose/1.flac"), "Uno", "1");
    write_song(&dir.path().join("home/Loose/2.flac"), "Dos", "2");
    let paths = paths(dir.path());
    for folder in ["config", "data"] {
        fs::create_dir(dir.path().join(folder)).unwrap();
    }
    let place = gio::File::for_path(dir.path().join("Away")).uri();
    let name = text::write(&Template::built_in()[0].file);
    let settings = format!(
        "[Rename Files]\nlast=Away\n[Template 1]\nname=Away\naction=move\nplace={place}\n\
         file={name}\n"
    );
    fs::write(&paths.templates, settings.replace('\\', "\\\\")).unwrap();

    let (window, library) = start(app, &paths, &music, 2);
    leave_the_library(&library, dir.path());
    files_of_a_folder(&library, dir.path());
    window.close();
    wait_for(|| !window.is_visible());

    // A drive is missing that this one needs.
    let notes = "renames\t1\nact\tmove\nmount\t/nowhere\nready\n";
    let pending = dir.path().join("data/rename-pending.txt");
    fs::write(&pending, notes).unwrap();
    let (window, library) = build(app, &paths, Some(music));
    window.present();
    wait_for_library(&library, 2, 1);
    halfway(&library, &pending);
    window.close();
    wait_for(|| !window.is_visible());
}

/// Rename a disc that is a folder, with what else is in it, and undo that. The library and the
/// playlist follow it as they follow a file.
pub(super) fn disc(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/discs/bluray");
    let mut folders = vec![PathBuf::new()];
    while let Some(folder) = folders.pop() {
        fs::create_dir_all(music.join("live").join(&folder)).unwrap();
        for entry in fs::read_dir(fixture.join(&folder)).unwrap() {
            let path = folder.join(entry.unwrap().file_name());
            if fixture.join(&path).is_dir() {
                folders.push(path);
            } else {
                fs::copy(fixture.join(&path), music.join("live").join(&path)).unwrap();
            }
        }
    }
    fs::write(music.join("live/cover.jpg"), "picture").unwrap();
    let before = files(&music);
    let paths = paths(dir.path());
    for folder in ["config", "data"] {
        fs::create_dir(dir.path().join(folder)).unwrap();
    }
    // The disc has no tags, so its new name is made of the old one.
    let name = text::write(&[Part::text("The "), Part::value(Value::FileName)]);
    let settings = format!(
        "[Rename Files]\nlast=Named\n[Template 1]\nname=Named\naction=rename\nfile={name}\n"
    );
    fs::write(&paths.templates, settings).unwrap();

    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for_library(&library, 1, 0);
    let index = |folder: &str| music.join(folder).join("BDMV/index.bdmv");
    playlist::add(&library, &["index.bdmv"]);
    wait_for(|| songs_of_the_playlist(&library) == [index("live")]);
    let listed = names(&library).remove(0);
    let renaming = open(&library, &[&listed]);
    assert_tree(&renaming, &[(0, "Music", ""), (1, "The live", "")]);
    finish(&library, &renaming, "Rename 1 File");
    let renamed = before.iter().map(|path| format!("The {path}"));
    assert_eq!(files(&music), renamed.collect::<Vec<_>>());
    assert!(!music.join("live").exists());
    assert_eq!(songs_of_the_playlist(&library), [index("The live")]);
    assert!(
        settled(&library, 1, 0),
        "it is the same file for the library"
    );

    let listed = names(&library).remove(0);
    let renaming = open(&library, &[&listed]);
    finish(&library, &renaming, "_Undo Last Rename");
    assert_eq!(files(&music), before);
    assert_eq!(songs_of_the_playlist(&library), [index("live")]);
    assert!(settled(&library, 1, 0));
    window.close();
    wait_for(|| !window.is_visible());
}

/// Start without the drive of a rename that was interrupted. Once the drive is there, the files get
/// their old names back when **Rename Files** opens. Another rename is finished by a refresh.
pub(super) fn interrupted(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    write_song(&music.join("a.flac"), "One", "1");
    write_song(&music.join("b.flac"), "Two", "2");
    let paths = paths(dir.path());
    let (window, library) = start(app, &paths, &music, 2);
    playlist::add(&library, &["a.flac"]);
    wait_for(|| songs_of_the_playlist(&library).len() == 1);
    let close = |window: gtk::ApplicationWindow| {
        window.close();
        wait_for(|| !window.is_visible());
    };
    close(window);

    let pending = dir.path().join("data/rename-pending.txt");
    let [old, new] = ["a.flac", "c.flac"].map(|name| music.join(name));
    let interrupt = |drive: &str, end: &str| {
        let [old, new, music] = [&old, &new, &music].map(|path| path.display());
        let notes = format!(
            "renames\t1\nact\tmove\n{drive}file\t1\t{old}\t{new}\t{music}\t0\t0\nready\n\
             rename\t{old}\t{new}\nparking\nplacing\n{end}"
        );
        fs::write(&pending, notes).unwrap();
    };
    let is_halfway = |library: &Library| library.state.borrow().renames.halfway.is_some();
    let away = "mount\t/nowhere\n";
    let start = || {
        let (window, library) = build(app, &paths, None);
        window.present();
        wait_for(|| library.state.borrow().is_idle() && is_halfway(&library));
        (window, library)
    };

    fs::rename(&old, &new).unwrap();
    interrupt(away, "");
    let (window, library) = start();
    look(&library, "b.flac", |renaming| {
        wait_for(|| says(renaming, "An earlier rename is still halfway"));
    });
    interrupt("", "");
    look(&library, "b.flac", |renaming| {
        wait_for(|| is_offered(renaming, "Rename 1 File"));
        assert!(!says(renaming, "halfway"));
        assert!(!is_halfway(&library) && !pending.exists());
        assert_eq!(files(&music), ["a.flac", "b.flac"]);
    });
    refresh(&library);
    wait_for_library(&library, 2, 0);
    assert_eq!(names(&library), ["a.flac", "b.flac"]);
    close(window);

    // This one only has to be noted, and its files are not there before the refresh.
    fs::rename(&old, &new).unwrap();
    let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let committed = format!("committed\t{}\n", time.as_nanos());
    interrupt(away, &committed);
    let drive = dir.path().join("drive");
    fs::rename(&music, &drive).unwrap();
    let (window, library) = start();
    refresh(&library);
    wait_for(|| library.state.borrow().is_idle());
    assert!(is_halfway(&library) && pending.exists());
    assert_eq!(songs_of_the_playlist(&library), [&*old]);
    fs::rename(&drive, &music).unwrap();
    interrupt("", &committed);
    refresh(&library);
    wait_for_library(&library, 2, 0);
    assert!(!is_halfway(&library) && !pending.exists());
    assert_eq!(names(&library), ["b.flac", "c.flac"]);
    assert_eq!(songs_of_the_playlist(&library), [&*new]);
    finish(&library, &open(&library, &["c.flac"]), "_Undo Last Rename");
    assert_eq!(files(&music), ["a.flac", "b.flac"]);
    close(window);
}

fn start(
    app: &gtk::Application,
    paths: &Paths,
    music: &Path,
    files: usize,
) -> (gtk::ApplicationWindow, std::rc::Rc<Library>) {
    let (window, library) = build(app, paths, Some(music.to_owned()));
    window.present();
    wait_for_library(&library, files, 0);
    wait_for(|| library.summary.text() == format!("Music · {files} files"));
    (window, library)
}

pub(super) fn write_song(path: &Path, title: &str, track: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    fs::copy(fixture, path).unwrap();
    let fields = [
        (Field::Title, title),
        (Field::Artist, "Ada Fern"),
        (Field::AlbumArtist, "Ada Fern"),
        (Field::Album, "Paper Lanterns"),
        (Field::TrackNumber, track),
    ];
    let fields = fields.map(|(field, value)| (field, vec![value.to_owned()]));
    tags::write(path, &Fields::from(fields), &Custom::default()).unwrap();
}

/// Select these files, and open the window on them with the shortcut's action.
pub(super) fn open(library: &Library, files: &[&str]) -> gtk::Window {
    wait_for(|| library.state.borrow().is_idle());
    select(library, files);
    wait_for(|| enabled(library, "rename-files"));
    activate(library, "rename-files");
    let window = opened(tr!("Rename Files"));
    assert!(!enabled(library, "rename-files"), "it is open already");
    window
}

/// Open the window on a file, look at it, and close it.
fn look(library: &Library, file: &str, check: impl FnOnce(&gtk::Window)) {
    let window = open(library, &[file]);
    check(&window);
    press(&window, "Cancel");
    wait_for(|| !window.is_visible());
}

/// The rows of the tree: how deep each is, its text, and the class for its color.
fn tree(window: &gtk::Window) -> Vec<(u32, String, String)> {
    let mut rows: Vec<_> = widgets::<gtk::TreeExpander>(window)
        .into_iter()
        .filter(WidgetExt::is_mapped)
        .filter_map(|expander| {
            let row = expander.list_row()?;
            let content = expander.child()?;
            let label = content.last_child().and_downcast::<gtk::Label>()?;
            let state = content.css_classes().join(" ");
            let shown = (row.depth(), label.text().to_string(), state);
            Some((row.position(), shown))
        })
        .collect();
    rows.sort();
    rows.into_iter().map(|(_, row)| row).collect()
}

#[track_caller]
fn assert_tree(window: &gtk::Window, rows: &[(u32, &str, &str)]) {
    let rows: Vec<_> = rows
        .iter()
        .map(|(depth, name, state)| (*depth, (*name).to_owned(), (*state).to_owned()))
        .collect();
    let start = std::time::Instant::now();
    wait_for(|| tree(window) == rows || start.elapsed().as_secs() >= 4);
    assert_eq!(tree(window), rows);
}

/// Press the button with this text once that is possible.
#[track_caller]
fn press(window: &gtk::Window, label: &str) {
    let find = || button(window.upcast_ref(), label).filter(WidgetExt::is_sensitive);
    wait_for(|| find().is_some());
    find().unwrap().emit_clicked();
}

fn is_offered(window: &gtk::Window, label: &str) -> bool {
    button(window.upcast_ref(), label).is_some_and(|button| button.is_sensitive())
}

/// Press a button that closes the window once the files have their new names.
#[track_caller]
pub(super) fn finish(library: &Library, window: &gtk::Window, label: &str) {
    press(window, label);
    assert_eq!(session::held(), ["Files are being renamed"]);
    wait_for(|| !window.is_visible());
    assert_eq!(session::held(), [""; 0]);
    wait_for(|| library.state.borrow().is_idle());
}

fn says(window: &gtk::Window, text: &str) -> bool {
    let mut labels = widgets::<gtk::Label>(window).into_iter();
    labels.any(|label| label.is_mapped() && label.text().contains(text))
}

fn songs_of_the_playlist(library: &Library) -> Vec<PathBuf> {
    library.player.playlist.canvas.read_grid(|grid| {
        let playlist = grid.source::<Playlist>().unwrap();
        let songs = (0..grid.rows()).map(|row| playlist.song(RecordId(row)).path());
        songs.collect()
    })
}

pub(super) fn files(folder: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(at) = folders.pop() {
        for entry in fs::read_dir(at).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                found.push(slashes(path.strip_prefix(folder).unwrap()));
            }
        }
    }
    found.sort();
    found
}

/// While a slow drive keeps the names from being worked out, the window says so.
fn wait_for_the_names(library: &Library) {
    let working = "Working out the new names…";
    let slow = Arc::new(Mutex::new(()));
    let held = slow.lock().unwrap();
    // GLib only adds more threads one after the other.
    for _ in 0..100 {
        let slow = Arc::clone(&slow);
        gio::spawn_blocking(move || drop(slow.lock()));
    }
    let window = open(library, &MIXED[2..]);
    wait_for(|| says(&window, working));
    assert_eq!(tree(&window), []);
    assert!(!is_offered(&window, "Rename"));
    drop(held);
    assert_tree(
        &window,
        &[(0, "Music", ""), (1, "Mixed", ""), (2, RENAMED[1], "")],
    );
    assert!(!says(&window, working));
    window.close();
    wait_for(|| !window.is_visible());
}

/// Nothing is selected, so the window takes all files of the list.
fn take_all(library: &Library) {
    wait_for(|| enabled(library, "rename-files"));
    activate(library, "rename-files");
    let window = opened("Rename Files");
    let is_song = |name: &str| Path::new(name).extension() == Some("flac".as_ref());
    wait_for(|| {
        let rows = tree(&window).into_iter();
        rows.filter(|(_, name, _)| is_song(name)).count() == 5
    });
    press(&window, "Cancel");
    wait_for(|| !window.is_visible());
    assert_eq!(selected(library), Vec::<String>::new());
}

/// Two songs get the name of each other. The playlist and the selection stay with the songs.
fn trade_names(library: &Library, music: &Path) {
    let mixed = music.join("Mixed");
    let order = mixed.join("order.m3u");
    let bad = mixed.join("bad.m3u8");
    let before = format!("{}\n{}\n", MIXED[0], MIXED[2]);
    fs::write(&order, &before).unwrap();
    fs::write(&bad, b"# Caf\xe9\nthree.flac").unwrap();
    let songs = |names: [&str; 2]| names.map(|name| mixed.join(name));
    assert_eq!(songs_of_the_playlist(library), songs([MIXED[2], MIXED[0]]));
    let window = open(library, &MIXED);
    assert_tree(
        &window,
        &[
            (0, "Music", "warning"),
            (1, "Mixed", "warning"),
            (2, RENAMED[0], ""),
            (2, RENAMED[1], ""),
            (2, RENAMED[2], ""),
            (2, "bad.m3u8", "warning"),
            (2, "order.m3u", "dim-label"),
        ],
    );
    press(&window, "1 file with warnings");
    wait_for(|| {
        says(
            &window,
            "bad.m3u8 keeps its old names because it is not UTF-8.",
        )
    });
    assert!(!is_offered(&window, "_Undo Last Rename"));
    assert!(!is_offered(&window, "_Delete"), "it comes with the app");
    finish(library, &window, "Rename 3 Files");
    assert_eq!(
        fs::read_to_string(&order).unwrap(),
        format!("{}\n{}\n", RENAMED[2], RENAMED[1])
    );
    assert_eq!(fs::read(&bad).unwrap(), b"# Caf\xe9\nthree.flac");
    assert_eq!(names(library)[2..], RENAMED);
    assert_eq!(selected(library), RENAMED);
    assert_eq!(title_of(library, RENAMED[0]), "One");
    assert_eq!(title_of(library, RENAMED[2]), "Two");
    let now = songs([RENAMED[1], RENAMED[2]]);
    assert_eq!(songs_of_the_playlist(library), now);
    let kept = Path::new("Mixed/cover.jpg");
    assert!(music.join(kept).exists(), "only songs are renamed");
    assert!(settled(library, 5, 0), "no file is new or missing");

    let window = open(library, &RENAMED);
    wait_for(|| says(&window, "All files have these names already."));
    assert!(!is_offered(&window, "Rename 3 Files"));
    finish(library, &window, "_Undo Last Rename");
    assert_eq!(fs::read_to_string(&order).unwrap(), before);
    fs::remove_file(order).unwrap();
    fs::remove_file(bad).unwrap();
    assert_eq!(names(library)[2..], MIXED);
    assert_eq!(title_of(library, MIXED[0]), "Two");
    assert_eq!(songs_of_the_playlist(library), songs([MIXED[2], MIXED[0]]));
}

/// Files that would get the same name are red, and nothing can be renamed.
fn clash(library: &Library, music: &Path) {
    let window = open(library, &["a.flac", "b.flac", "three.flac"]);
    assert_tree(
        &window,
        &[
            (0, "Music", "error"),
            (1, "Clash", "error"),
            (2, "Ada Fern - Same.flac", "error"),
            (2, "Ada Fern - Same.flac", "error"),
            (1, "Mixed", ""),
            (2, "Ada Fern - Three.flac", ""),
        ],
    );
    let commit = button(window.upcast_ref(), "Rename").unwrap();
    assert!(!commit.is_sensitive());
    assert!(says(&window, "Correct the errors first."));
    assert!(!is_offered(&window, "_Undo Last Rename"), "it was undone");
    // The first one is selected, and the number leads from one to the next.
    for (index, (now, other)) in [
        ("a.flac", "b.flac"),
        ("b.flac", "a.flac"),
        ("a.flac", "b.flac"),
    ]
    .into_iter()
    .enumerate()
    {
        if index > 0 {
            press(&window, "2 files with errors");
        }
        let path = music.join("Clash").join(now);
        wait_for(|| says(&window, path.to_str().unwrap()));
        let other = native(&Path::new("Clash").join(other));
        let error = format!("Error: {} would get the same name.", other.display());
        assert!(says(&window, &error));
        let tooltip = format!("Now: {}\n{error}", path.display());
        let mut rows = widgets::<gtk::Box>(&window).into_iter();
        assert!(rows.any(|row| row.tooltip_text().is_some_and(|text| text == tooltip)));
    }
    input::escape(&window);
    wait_for(|| !window.is_visible());
    assert_eq!(files(&music.join("Clash")), ["a.flac", "b.flac"]);
}

/// The rows with the folders and the file of a template.
fn steps(editor: &gtk::Window) -> (gtk::ListBox, Vec<String>) {
    let mut lists = widgets::<gtk::ListBox>(editor).into_iter();
    let list = lists.find(|list| list.has_css_class("steps")).unwrap();
    let rows = (0..).map_while(|index| list.row_at_index(index));
    let texts = rows.map(|row| {
        let label = widgets::<gtk::Label>(&row).into_iter().next().unwrap();
        label.text().to_string()
    });
    let texts = texts.collect();
    (list, texts)
}

/// Wait until the last row, which is the file, shows completely.
fn wait_for_the_file(editor: &gtk::Window) {
    let (list, texts) = steps(editor);
    let scrolled = list.ancestor(gtk::ScrolledWindow::static_type()).unwrap();
    let file = list.row_at_index(i32::try_from(texts.len()).unwrap() - 1);
    let file = file.unwrap();
    wait_for(|| {
        let place = file.compute_bounds(&scrolled).unwrap();
        file.height() > 0
            && scrolled
                .compute_bounds(&scrolled)
                .unwrap()
                .contains_rect(&place)
    });
}

/// The parts of the step that is selected.
fn parts(editor: &gtk::Window) -> Vec<gtk::ToggleButton> {
    let mut parts = widgets::<gtk::ToggleButton>(editor);
    parts.retain(|part| part.has_css_class("name-part"));
    parts
}

fn texts(parts: &[gtk::ToggleButton]) -> Vec<String> {
    let texts = parts.iter().map(|part| part.label().unwrap().to_string());
    texts.collect()
}

/// Search the list of tags for one, and take it with Enter. Returns the window for the new part.
pub(super) fn add_tag(editor: &gtk::Window, search: &str, title: &str) -> gtk::Window {
    let mut menus = widgets::<gtk::MenuButton>(editor).into_iter();
    let menu = menus.next().unwrap();
    let (least, whole, ..) = menu.measure(gtk::Orientation::Horizontal, -1);
    assert_eq!(least, whole, "the name of the button has no fixed room");
    menu.popup();
    let popover = menu.popover().unwrap();
    wait_for(|| popover.is_mapped());
    let field = widgets::<gtk::SearchEntry>(&popover).remove(0);
    field.set_text(search);
    let list = widgets::<gtk::ListBox>(&popover).remove(0);
    let shown = || {
        let rows = (0..).map_while(|index| list.row_at_index(index));
        rows.filter(WidgetExt::is_child_visible).count()
    };
    let all = (0..).map_while(|index| list.row_at_index(index)).count();
    wait_for(|| (1..all).contains(&shown()));
    field.emit_by_name::<()>("activate", &[]);
    opened(title)
}

/// Make a template with two folders. An empty one between them is gone once it is saved.
fn make_a_template(library: &Library) {
    let window = open(library, &MIXED);
    press(&window, "_New");
    let editor = opened("New Template");
    let name = widgets::<gtk::Entry>(&editor).remove(0);
    assert_eq!(name.text(), "Loose Tracks 2");
    assert!(is_offered(&editor, "Save"));
    name.set_text(" loose tracks ");
    assert!(!is_offered(&editor, "Save"), "the name is taken");
    assert!(says(&editor, "There is another template with this name."));
    name.set_text("");
    assert!(!is_offered(&editor, "Save"));
    name.set_text("My Albums");
    assert_eq!(steps(&editor).1, ["+ Add Folder", "{Artist} - {Title}"]);
    assert_eq!(texts(&parts(&editor)), ["{Artist} -␣", "{Title}"]);

    // A new folder is right above the file, and the files are moved then.
    let action = widgets::<gtk::DropDown>(&editor).remove(0);
    assert_eq!(action.selected(), 0);
    let add = |at| steps(&editor).0.row_at_index(at).unwrap().activate();
    assert!(add(0));
    assert_eq!(action.selected(), 1, "Move and rename");
    wait_for_the_file(&editor);
    let title = add_tag(&editor, "ALBUM art", "Album artist");
    press(&title, "OK");
    wait_for(|| !title.is_visible());
    assert!(add(1));
    assert!(add(2));
    let album = add_tag(&editor, "album", "Album");
    press(&album, "OK");
    wait_for(|| !album.is_visible());
    let rows = |folders: [&'static str; 3]| {
        let rest = ["+ Add Folder", "{Artist} - {Title}"];
        folders.into_iter().chain(rest).collect::<Vec<_>>()
    };
    let now = rows(["{Album artist}", "(empty)", "{Album}"]);
    assert_eq!(steps(&editor).1, now);

    // Alt and the arrows move the selected folder.
    let list = steps(&editor).0;
    let alt = gdk::ModifierType::ALT_MASK;
    assert!(press_key(&list, gdk::Key::Up, alt));
    let now = rows(["{Album artist}", "{Album}", "(empty)"]);
    assert_eq!(steps(&editor).1, now);
    assert!(press_key(&list, gdk::Key::Up, alt));
    assert!(press_key(&list, gdk::Key::Down, alt));
    assert_eq!(steps(&editor).1, now);

    // A selected part stays so with another action, but not once another row is selected.
    let go_to = |row| list.select_row(list.row_at_index(row).as_ref());
    go_to(4);
    parts(&editor)[0].set_active(true);
    for other in [2, 1] {
        action.set_selected(other);
        assert!(is_offered(&editor, "Edit"));
    }
    go_to(1);
    assert!(!is_offered(&editor, "Edit"));
    go_to(4);

    // Without a file name there is nothing to save.
    for left in [1, 0] {
        parts(&editor)[0].set_active(true);
        press(&editor, "Remove");
        assert_eq!(parts(&editor).len(), left);
    }
    assert!(!is_offered(&editor, "Save"));
    let track = add_tag(&editor, "track", "Track");
    resize_a_part(&track);
    set_two_conditions(&track);
    press(&track, "OK");
    wait_for(|| !track.is_visible());
    assert_eq!(texts(&parts(&editor)), ["{Track}"]);
    // The rows for the conditions show from the start now, and go away with the first change.
    press(&editor, "Edit");
    let track = opened("Track");
    // A desktop confirms the size of a new window after its first frame.
    draw(&track);
    let height = track.height();
    choose(&track, "Always");
    wait_for(|| track.height() < height);
    press(&track, "Cancel");
    wait_for(|| !track.is_visible());
    press(&editor, "Add Text");
    let text = opened("Text");
    let field = &widgets::<gtk::Entry>(&text)[0];
    field.set_text(" ~ ");
    spaces::assert_shown(field);
    press(&text, "OK");
    wait_for(|| !text.is_visible());
    let title = add_tag(&editor, "title", "Title");
    press(&title, "OK");
    wait_for(|| !title.is_visible());
    assert_eq!(texts(&parts(&editor)), ["{Track}", "␣~␣", "{Title}"]);
    press(&editor, "Save");
    wait_for(|| !editor.is_visible());
}

/// Take one of the choices in the window of a part.
fn choose(window: &gtk::Window, label: &str) {
    let mut choices = widgets::<gtk::CheckButton>(window).into_iter();
    let choice = choices.find(|choice| choice.label().as_deref() == Some(label));
    choice.unwrap().set_active(true);
}

const OTHER_TAG: &str = "Use another tag";
const LEAVE_OUT: &str = "Leave it out, with the text before and after it";

/// The window of a part is as high as the rows that show, and its fields use its width.
fn resize_a_part(window: &gtk::Window) {
    assert!(window.is_resizable());
    wait_for(|| window.height() > 0);
    let height = window.height();
    choose(window, OTHER_TAG);
    wait_for(|| window.height() > height);
    let mut fields = widgets::<gtk::Entry>(window);
    fields.retain(WidgetExt::is_mapped);
    // The one in case that the other tag is missing too.
    let last = fields.pop().unwrap();
    wait_for(|| last.width() > 200);
    choose(window, LEAVE_OUT);
    wait_for(|| window.height() == height);
    // Only the user can give an open window another size on Windows.
    if !cfg!(windows) {
        keep_the_size_of_the_user(window, &last);
    }
}

/// The window stays as wide and as high as the user makes it. `last` shows with another tag.
fn keep_the_size_of_the_user(window: &gtk::Window, last: &gtk::Entry) {
    let height = window.height();
    choose(window, OTHER_TAG);
    wait_for(|| window.height() > height);
    let (before, field) = (window.width(), last.width());
    window.set_default_size(before + 200, window.height());
    // The frame of the window can be part of its default size.
    wait_for(|| window.width() > before + 150);
    let wide = window.width();
    wait_for(|| last.width() - field == wide - before);
    choose(window, LEAVE_OUT);
    wait_for(|| window.height() == height);
    assert_eq!(window.width(), wide);

    window.set_default_height(height + 150);
    wait_for(|| window.height() > height + 100);
    let high = window.height();
    choose(window, OTHER_TAG);
    choose(window, LEAVE_OUT);
    draw(window);
    assert_eq!(window.height(), high);
}

/// Wait until the window has drawn a few frames.
fn draw(window: &gtk::Window) {
    let frames = Rc::new(Cell::new(0));
    let drawn = frames.clone();
    window.add_tick_callback(move |_, _| {
        drawn.set(drawn.get() + 1);
        glib::ControlFlow::Continue
    });
    wait_for(|| frames.get() > 3);
}

/// Use a part for more than one disc or if there is an album. Only the second is true here.
fn set_two_conditions(window: &gtk::Window) {
    choose(window, "Only if");
    // The tests, and how they go together.
    let lists = || {
        let mut lists = widgets::<gtk::DropDown>(window);
        lists.retain(WidgetExt::is_mapped);
        lists
    };
    wait_for(|| lists().len() == 1);
    press(window, "Add Condition");
    press(window, "Add Condition");
    wait_for(|| lists().len() == 4);
    let mut remove = widgets::<gtk::Button>(window);
    remove.retain(|button| button.tooltip_text().as_deref() == Some("Remove this condition"));
    assert_eq!(remove.len(), 3);
    remove[2].emit_clicked();
    wait_for(|| lists().len() == 3);
    let together = &lists()[1];
    assert_eq!(together.selected(), 0, "and");
    together.set_selected(1);
}

const MOVED: [&str; 4] = [
    "Ada Fern/Paper Lanterns/01 ~ One.flac",
    "Ada Fern/Paper Lanterns/02 ~ Two.flac",
    "Ada Fern/Paper Lanterns/03 ~ Three.flac",
    "Ada Fern/Paper Lanterns/cover.jpg",
];

/// Use the new template. The picture goes along, and the folder that is empty now is removed.
fn move_and_close(library: &Library, music: &Path) {
    let window = opened("Rename Files");
    assert_tree(
        &window,
        &[
            (0, "Music", ""),
            (1, "Ada Fern", ""),
            (2, "Paper Lanterns", ""),
            (3, "01 ~ One.flac", ""),
            (3, "02 ~ Two.flac", ""),
            (3, "03 ~ Three.flac", ""),
            (3, "cover.jpg", "dim-label"),
        ],
    );
    assert!(is_offered(&window, "_Delete"));
    finish(library, &window, "Move 3 Files");
    let now = [&MOVED[..], &["Clash/a.flac", "Clash/b.flac"]].concat();
    assert_eq!(files(music), now);
    assert!(!music.join("Mixed").exists());
    let songs = [MOVED[2], MOVED[1]].map(|name| music.join(name));
    assert_eq!(songs_of_the_playlist(library), songs);
    assert!(settled(library, 5, 0));
}

/// The playlist and the way back are still there after starting again.
fn undo_after_a_start(library: &Library, music: &Path) {
    let songs = [MOVED[2], MOVED[1]].map(|name| music.join(name));
    wait_for(|| songs_of_the_playlist(library) == songs);
    let window = open(library, &["a.flac"]);
    finish(library, &window, "_Undo Last Rename");
    let mixed = |name| format!("Mixed/{name}");
    let [one, two, three] = MIXED.map(mixed);
    let cover = mixed("cover.jpg");
    let all = ["Clash/a.flac", "Clash/b.flac", &one, &two, &cover, &three];
    assert_eq!(files(music), all);
    assert!(!music.join("Ada Fern").exists());
    let songs = [&three, &one].map(|name| music.join(name));
    assert_eq!(songs_of_the_playlist(library), songs);
}

/// Change a part with a double-click, and then delete the template.
fn change_and_delete(library: &Library, paths: &Paths) {
    let window = open(library, &["three.flac"]);
    wait_for(|| says(&window, "03 ~ Three.flac"));
    press(&window, "_Edit");
    let editor = opened("Edit Template");
    let name = widgets::<gtk::Entry>(&editor).remove(0);
    assert_eq!(name.text(), "My Albums");
    assert!(is_offered(&editor, "Save"), "it can keep its name");
    let now = [
        "{Album artist}",
        "{Album}",
        "+ Add Folder",
        "{Track} ~ {Title}",
    ];
    assert_eq!(steps(&editor).1, now);

    let title = parts(&editor).remove(2);
    let controllers = title.observe_controllers().snapshot().into_iter();
    let clicks: Vec<_> = controllers
        .filter_map(|item| item.downcast::<gtk::GestureClick>().ok())
        .collect();
    for count in 1..=2 {
        let clicked = clicks.iter();
        clicked.for_each(|clicks| clicks.emit_by_name("pressed", &[&count, &5.0, &5.0]));
    }
    let part = opened("Title");
    let fields = widgets::<gtk::Entry>(&part);
    let limit = fields
        .iter()
        .find(|field| field.placeholder_text().as_deref() == Some("No limit"))
        .unwrap();
    limit.grab_focus();
    limit.set_text("2");
    // Enter does what OK does.
    widgets::<gtk::Text>(limit)[0].emit_activate();
    wait_for(|| !part.is_visible());
    let held = |window| widgets::<gtk::Button>(window).into_iter();
    let held = held(&part).chain(held(&editor));
    let held: Vec<_> = held.map(|button| button.downgrade()).collect();
    drop((fields, part));
    // Nothing is lost if the template cannot be kept.
    let kept = fs::read(&paths.templates).unwrap();
    fs::remove_file(&paths.templates).unwrap();
    fs::create_dir(&paths.templates).unwrap();
    press(&editor, "Save");
    let reason = if cfg!(windows) {
        "Permission denied"
    } else {
        "regular file"
    };
    wait_for(|| says(&editor, reason));
    fs::remove_dir(&paths.templates).unwrap();
    fs::write(&paths.templates, kept).unwrap();
    press(&editor, "Save");
    wait_for(|| !editor.is_visible());
    drop((name, title, clicks, editor));
    wait_for(|| held.iter().all(|button| button.upgrade().is_none()));
    wait_for(|| says(&window, "03 ~ Th.flac"));
    let kept = || fs::read_to_string(&paths.templates).unwrap();
    assert!(kept().contains("name=My Albums"));

    press(&window, "_Delete");
    wait_for(|| says(&window, "Ada Fern - Three.flac"));
    assert!(!kept().contains("My Albums"));
    assert!(!is_offered(&window, "_Delete"));

    // A built-in template comes back as an editable copy, with the same preview.
    let path = paths.templates.with_extension("json");
    let edit = button(window.upcast_ref(), "_Edit").unwrap();
    crate::ui::template_file::choose_next(&path);
    edit.activate_action("template.export", None).unwrap();
    wait_for(|| path.exists());
    crate::ui::template_file::choose_next(&path);
    edit.activate_action("template.import", None).unwrap();
    wait_for(|| is_offered(&window, "_Delete") && says(&window, "Ada Fern - Three.flac"));
    assert!(kept().contains("name=Loose Tracks 2"));
    press(&window, "Cancel");
    wait_for(|| !window.is_visible());
    let mixed = names(library);
    assert!(mixed.contains(&"three.flac".to_owned()));
}

/// Files that are moved out of all library folders are not in the library any more, but they stay
/// in the playlist.
fn leave_the_library(library: &Library, dir: &Path) {
    playlist::add(library, &["b.flac", "a.flac"]);
    // The folder could be on a drive that is not connected.
    let away = dir.join("Away");
    let window = open(library, &["b.flac"]);
    wait_for(|| says(&window, "This template cannot be used now"));
    assert!(says(
        &window,
        &format!("The folder {} is not there.", away.display())
    ));
    assert!(!is_offered(&window, "Move 1 File"));
    press(&window, "Cancel");
    wait_for(|| !window.is_visible());
    fs::create_dir(&away).unwrap();
    let window = open(library, &["b.flac"]);
    wait_for(|| says(&window, "The files leave the library."));
    finish(library, &window, "Move 1 File");
    assert!(dir.join("Away/Ada Fern - Two.flac").exists());
    assert_eq!(names(library), ["a.flac"]);
    assert!(settled(library, 1, 0));
    let songs = |there: &str| [dir.join(there), dir.join("Music/Album/a.flac")];
    let now = songs("Away/Ada Fern - Two.flac");
    assert_eq!(songs_of_the_playlist(library), now);

    let window = open(library, &["a.flac"]);
    finish(library, &window, "_Undo Last Rename");
    assert_eq!(names(library), ["a.flac", "b.flac"]);
    assert_eq!(title_of(library, "b.flac"), "Two");
    assert_eq!(songs_of_the_playlist(library), songs("Music/Album/b.flac"));
    assert!(away.exists(), "the place of a template stays");
    copy_from_a_read_only_place(library, dir);
}

/// The same template copies files that it cannot move, and says so.
fn copy_from_a_read_only_place(library: &Library, dir: &Path) {
    let album = dir.join("Music/Album");
    let locked = Locked::unchanged(&album);
    if fs::write(album.join("c.flac"), "").is_ok() {
        // The tests run as root.
        drop(locked);
        fs::remove_file(album.join("c.flac")).unwrap();
        return;
    }
    let window = open(library, &["b.flac"]);
    wait_for(|| says(&window, "as these files cannot be moved."));
    assert!(says(&window, "Copies and renames"));
    finish(library, &window, "Copy 1 File");
    let copy = dir.join("Away/Ada Fern - Two.flac");
    assert!(copy.exists() && album.join("b.flac").exists());
    assert_eq!(names(library), ["a.flac", "b.flac"]);

    let window = open(library, &["b.flac"]);
    finish(library, &window, "_Undo Last Rename");
    assert!(!copy.exists() && album.join("b.flac").exists());
    drop(locked);
}

/// The list of a folder that is not in the library has the new names, with the same files selected.
fn files_of_a_folder(library: &Library, dir: &Path) {
    let navigation = &library.navigation;
    navigation.expand(0, "This device", true);
    navigation.expand(1, "Home", true);
    wait_for(|| navigation.rows().contains(&(2, "Loose".to_owned())));
    navigation.choose(2, "Loose");
    wait_for(|| library.summary.text() == "Loose · 2 files");
    wait_for(|| title_of(library, "2.flac") == "Dos");
    let window = open(library, &["2.flac"]);
    let choice = widgets::<gtk::DropDown>(&window).remove(0);
    choice.set_selected(0);
    wait_for(|| says(&window, "Ada Fern - Dos.flac"));
    finish(library, &window, "Rename 1 File");
    wait_for(|| names(library) == ["1.flac", "Ada Fern - Dos.flac"]);
    assert_eq!(selected(library), ["Ada Fern - Dos.flac"]);
    assert!(dir.join("home/Loose/Ada Fern - Dos.flac").exists());
    assert!(settled(library, 2, 0), "the library has nothing new");
}

/// Nothing can be renamed while an earlier rename is halfway, until the user leaves it so.
fn halfway(library: &Library, pending: &Path) {
    let window = open(library, &["a.flac"]);
    wait_for(|| says(&window, "An earlier rename is still halfway"));
    assert!(says(&window, "the drive at /nowhere is not connected"));
    assert!(pending.exists());
    press(&window, "Leave the Files as They Are");
    wait_for(|| !pending.exists());
    wait_for(|| !says(&window, "halfway"));
    wait_for(|| library.issues.count() == 0);
    finish(library, &window, "Rename 1 File");
    assert_eq!(names(library), ["Ada Fern - One.flac", "b.flac"]);
    // It cannot be undone if something else has the old name by now.
    let folder = library.state.borrow().roots[0].path.join("Album");
    fs::write(folder.join("a.flac"), "other").unwrap();
    let window = open(library, &["b.flac"]);
    press(&window, "_Undo Last Rename");
    wait_for(|| says(&window, "The last rename cannot be undone"));
    assert!(says(&window, "There is another file at"));
    press(&window, "Cancel");
    wait_for(|| !window.is_visible());
}

#[test]
fn a_stored_playlist_follows_a_rename_once() {
    let when = UNIX_EPOCH + Duration::from_secs(1_000);
    let renamed = |copies| RenamedFiles {
        files: vec![Renamed {
            from: "/old".into(),
            to: "/new".into(),
            kept: Kept::default(),
        }],
        copies,
        when: Some(when),
        ..RenamedFiles::default()
    };
    let follows = |copies, stored| !new_paths(renamed(copies), stored).is_empty();
    let second = Duration::from_secs(1);
    assert!(follows(false, Some(when - second)));
    assert!(follows(false, None));
    // It has the new paths already. The time of a file can be a little behind the clock.
    assert!(!follows(false, Some(when + second)));
    assert!(!follows(false, Some(when - Duration::from_millis(4))));
    // Copies leave the songs where they are.
    assert!(!follows(true, Some(when - second)));
}
