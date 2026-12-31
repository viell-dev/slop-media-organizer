//! The first folders of an empty library, and what plays the files of a row in **Navigation**.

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

/// The app can be started with what Explorer gives it, such as the files that are dropped on its icon.
fn start_with(library: &Rc<Library>, music: &Path) {
    for given in [&["First/a.flac"][..], &["First", "Second"]] {
        library.open(given.iter().map(|name| music.join(name)).collect());
        respond("_Close");
    }
    let folders = library.navigation.below(&["My Library"]);
    assert_eq!(folders, ["First", "Second", "Third"]);
    assert_eq!(library.summary.text(), "Third · 0 files");
    library.open(vec![music.join("First")]);
    wait_for(|| library.summary.text() == "First · 2 files");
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
