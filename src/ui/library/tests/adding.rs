//! The first folders of an empty library, what plays the files of a row in **Navigation**, and what the
//! system opens with the app.

use super::{libraries::command, play, *};

/// The titles of the songs in the playlist, in their order there.
fn listed(library: &Library) -> Vec<String> {
    library.player.playlist.read(|playlist| {
        let songs = (0..playlist.records()).map(|record| playlist.song(RecordId(record)));
        songs.map(|song| song.title(&Custom::default())).collect()
    })
}

/// The title of the song of the playlist that is played.
fn played(library: &Library) -> Option<String> {
    let current = library.player.playlist.current()?;
    let song = library
        .player
        .playlist
        .read(|playlist| playlist.song(current).title(&Custom::default()));
    assert!(play::offers(library, "Pause"));
    Some(song)
}

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let silence = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/playback/silence.flac");
    for (folder, songs) in [
        ("First", &["a", "b"][..]),
        ("Second", &["c"]),
        ("Third", &[]),
    ] {
        let folder = dir.path().join("Music").join(folder);
        fs::create_dir_all(&folder).unwrap();
        for song in songs {
            let path = folder.join(song).with_extension("flac");
            fs::copy(&silence, &path).unwrap();
            play::tag(&path, song);
        }
    }
    let music = dir.path().join("Music");
    let sheet = "FILE \"c.flac\" WAVE\n\
        TRACK 01 AUDIO\nTITLE \"c1\"\nINDEX 01 00:00:00\n\
        TRACK 02 AUDIO\nTITLE \"c2\"\nINDEX 01 00:20:00\n";
    fs::write(music.join("Second/c.cue"), sheet).unwrap();
    let (window, library) = build(app, &paths(dir.path()), None);
    window.present();
    wait_for(|| library.welcome.is_visible());
    assert_eq!(library.summary.text(), "Entire collection");
    let button = &widgets::<gtk::Button>(&library.welcome)[0];
    assert_eq!(button.action_name().as_deref(), Some("win.add-folder"));
    assert!(button.is_sensitive());
    stay_below_the_toolbar(&window, &library);
    drop_folders(&window, &library, &music);
    start_with(&library, &music);
    play_rows(&library);
    open_files(&library, dir.path());
    window.close();
    wait_for(|| !window.is_visible());
}

/// In a small window, the buttons of the toolbar take several rows and leave little for the list.
fn stay_below_the_toolbar(window: &gtk::ApplicationWindow, library: &Library) {
    let list = library.welcome.parent().unwrap();
    let fits = || {
        let text = library.welcome.compute_bounds(&list).unwrap();
        let (top, end) = (text.y(), f64::from(text.y() + text.height()));
        let height = f64::from(list.height());
        assert!(top >= 20.0 && end <= height, "{top} {end} {height}");
    };
    wait_for(|| list.height() > 200);
    // The size of a window depends on its frame, and the height of the toolbar on the font. So this
    // takes the space away bit by bit, until there is less than the text needs.
    let content = window.child().unwrap();
    content.set_margin_end(window.width() - 980);
    while list.height() >= 110 {
        let before = list.height();
        content.set_margin_bottom(content.margin_bottom() + 20);
        wait_for(|| list.height() < before);
    }
    fits();
    let text = widgets::<gtk::Viewport>(&library.welcome)[0].child();
    assert!(
        text.unwrap().height() > library.welcome.height(),
        "it scrolls"
    );
    content.set_margin_end(0);
    content.set_margin_bottom(0);
    wait_for(|| list.height() > 200);
    fits();
}

fn drop_folders(window: &gtk::ApplicationWindow, library: &Library, music: &Path) {
    let controllers = window.observe_controllers().snapshot().into_iter();
    let mut drops = controllers.filter_map(|item| item.downcast::<gtk::DropTarget>().ok());
    let drops = drops.next().unwrap();
    let give = |names: &[&str]| {
        let files = names
            .iter()
            .map(|name| gio::File::for_path(music.join(name)));
        let files = gdk::FileList::from_array(&files.collect::<Vec<_>>());
        let files = glib::BoxedValue(files.to_value());
        drops.emit_by_name::<bool>("drop", &[&files, &0.0f64, &0.0f64])
    };
    let navigation = &library.navigation;
    // Files alone add nothing. Of the folders, the first one is shown.
    assert!(give(&["First/a.flac", "nowhere"]));
    assert!(give(&["First/a.flac", "First", "Second"]));
    wait_for_library(library, 3, 0);
    assert!(!library.welcome.is_visible());
    assert_eq!(navigation.below(&["My Library"]), ["First", "Second"]);
    wait_for(|| library.summary.text() == "First · 2 files");
    assert!(give(&["Second"]));
    wait_for(|| library.summary.text() == "Second · 1 file, 2 subtracks");

    // Those that the library cannot have do not keep it from taking others.
    assert!(give(&["", "Third"]));
    respond("_Close");
    wait_for_library(library, 3, 0);
    let folders = navigation.below(&["My Library"]);
    assert_eq!(folders, ["First", "Second", "Third"]);
    wait_for(|| library.summary.text() == "Third · 0 files");
    assert!(!enabled(library, "play-listed"));
}

/// Have the system open these with one start of the app, or with one that was started at this time.
fn give(library: &Rc<Library>, started: Option<u64>, paths: Vec<PathBuf>) -> bool {
    let started = started.map(Duration::from_millis);
    library.open(Given { paths, started })
}

/// The app can be started with a folder, and only with one.
fn start_with(library: &Rc<Library>, music: &Path) {
    let both = ["First", "Second"].map(|name| music.join(name));
    give(library, None, both.to_vec());
    respond("_Close");
    let folders = library.navigation.below(&["My Library"]);
    assert_eq!(folders, ["First", "Second", "Third"]);
    assert_eq!(library.summary.text(), "Third · 0 files");
    give(library, None, vec![music.join("First")]);
    wait_for(|| library.summary.text() == "First · 2 files");
    assert_eq!(listed(library), [""; 0]);
}

/// Files that the system opens are played, whether the library has them or not.
fn open_files(library: &Rc<Library>, dir: &Path) {
    let music = dir.join("Music");
    let outside = dir.join("Outside");
    fs::create_dir(&outside).unwrap();
    for name in ["x", "y", "z"] {
        let path = outside.join(name).with_extension("flac");
        fs::copy(music.join("First/a.flac"), &path).unwrap();
        play::tag(&path, name);
    }
    let file = |name: &str| outside.join(name).with_extension("flac");
    fs::write(outside.join("notes.txt"), "Of the user").unwrap();
    let plays = |songs: &[&str], first: &str| {
        wait_for(|| listed(library) == songs);
        wait_for(|| played(library).as_deref() == Some(first));
    };

    // Nothing is asked if the playlist is empty. What cannot be played is left out.
    library.player.playlist.clear();
    let mixed = [
        outside.join("notes.txt"),
        file("x"),
        outside.clone(),
        music.join("Second/c.flac"),
    ];
    assert!(give(library, None, mixed.into()));
    let text = "The app cannot play 1 file";
    wait_for(|| message().as_deref() == Some(text));
    respond("_Close");
    plays(&["x", "c"], "x");
    let folders = library.navigation.below(&["My Library"]);
    assert_eq!(folders, ["First", "Second", "Third"]);

    // Otherwise, there is one question.
    give(library, None, vec![file("y"), file("z")]);
    wait_for(|| message().as_deref() == Some("Replace the playlist?"));
    respond("Cancel");
    plays(&["x", "c"], "x");
    // The app takes a moment to get the answer, and what is opened until then belongs to that question.
    wait_for(|| give(library, None, vec![file("y"), file("z")]));
    respond("Keep");
    plays(&["x", "y", "z", "c"], "y");
    give(library, None, vec![music.join("First/b.flac")]);
    respond("Replace");
    plays(&["b"], "b");

    // Explorer starts the app for each file, and they do not come in that order. The window comes to
    // the front once.
    assert!(give(library, Some(5200), vec![file("y")]));
    assert!(!give(library, Some(5000), vec![file("x")]));
    wait_for(|| message().is_some());
    assert!(!give(library, Some(5600), vec![outside.join("notes.txt")]));
    respond("Keep");
    respond("_Close");
    plays(&["b", "x", "y"], "x");
    assert!(!give(library, Some(5900), vec![file("z")]));
    plays(&["b", "x", "y", "z"], "x");
    // This one was opened later.
    assert!(give(library, Some(9000), vec![file("z")]));
    respond("Replace");
    plays(&["z"], "z");

    // One that is gone by the time that the app looks is no folder, and the player says so.
    give(library, Some(20_000), vec![file("gone")]);
    give(library, Some(20_100), vec![file("x")]);
    respond("Replace");
    plays(&["gone.flac", "x"], "x");
    assert_eq!(library.navigation.below(&["My Library"]), folders);
}

/// What the open alert dialog says.
fn message() -> Option<String> {
    let windows = gtk::Window::list_toplevels().into_iter();
    let windows = windows.filter_map(|window| window.downcast::<gtk::Window>().ok());
    let mut open = windows.filter(|window| window.is_visible() && window.is_modal());
    let labels = widgets::<gtk::Label>(open.next()?.upcast_ref::<gtk::Widget>());
    labels.into_iter().find_map(|label| {
        let text = label.text();
        (!text.is_empty()).then(|| text.into())
    })
}

fn play_rows(library: &Library) {
    let navigation = &library.navigation;
    command(library, 1, "First", "Add to Playlist");
    assert_eq!(listed(library), ["a", "b"]);
    assert_eq!(played(library), None);

    // Its songs are in the list too, but play with the file.
    navigation.choose_below(&["My Library", "Second"]);
    library.canvas.with_grid(|grid| grid.set_all_expanded(true));
    assert_eq!(library.canvas.read_grid(Grid::rows), 3);
    command(library, 1, "Second", "Play");
    assert_eq!(listed(library), ["c", "a", "b"]);
    assert_eq!(played(library).as_deref(), Some("c"));

    // They come after the current one, in the order of the list.
    navigation.choose_below(&["My Library", "First"]);
    library
        .canvas
        .with_grid(|grid| grid.set_sorting([(FieldId(1), true)]));
    let titles = library.canvas.read_grid(|grid| {
        assert_eq!(grid.title(FieldId(1)), "Title");
        [0, 1].map(|row| grid.text(Position { row, column: 1 }).into_owned())
    });
    assert_eq!(titles, ["b", "a"]);
    command(library, 1, "First", "Play");
    assert_eq!(listed(library), ["c", "b", "a", "a", "b"]);
    assert_eq!(played(library).as_deref(), Some("b"));

    // Rows by tags have the same, and those above them list nothing.
    assert!(navigation.right_click(0, "Artist").is_none());
    let artist = ["Artist", "B", "Björk"];
    navigation.expand_below(&artist[..1], true);
    wait_for(|| navigation.below(&artist[..1]).contains(&"B".to_owned()));
    navigation.expand_below(&artist[..2], true);
    wait_for(|| navigation.below(&artist[..2]) == artist[2..]);
    let menu = navigation.right_click(2, "Björk").unwrap();
    let model = menu.menu_model().unwrap();
    let labels = (0..model.n_items()).map(|item| {
        let label = model.item_attribute_value(item, "label", None);
        label.unwrap().get::<String>().unwrap()
    });
    assert_eq!(labels.collect::<Vec<_>>(), ["Play", "Add to Playlist"]);
    menu.popdown();
}
