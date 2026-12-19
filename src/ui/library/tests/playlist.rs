//! The playlist panel, with the sound going nowhere.

use std::{fs, path::Path};

use gtk::{glib, prelude::*};
use slop_media_organizer::{
    grid::{FieldId, Grid, Position, RecordId},
    library::{Files, Playlist},
};

use super::{
    super::player::settings,
    DEFAULT_WIDTH, Library, MAX_ROWS, Paths, activate, build, enabled, input, paths,
    play::{offers, tag},
    row, wait_for,
};

/// Add files to the playlist, go through it by itself and with the buttons, interrupt it with
/// other files, pass over songs that cannot be played, and rearrange and empty it. Then find it
/// as it was after starting again.
pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for name in ["long1", "long2"] {
        let path = music.join(name).with_extension("flac");
        fs::copy(fixtures.join("../playback/silence.flac"), &path).unwrap();
        tag(&path, name);
    }
    for name in ["short1", "short2", "x1", "x2", "x3"] {
        let path = music.join(name).with_extension("mp3");
        fs::copy(fixtures.join("tone.mp3"), &path).unwrap();
        tag(&path, name);
    }
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for(|| library.summary.text() == "Music · 7 files");
    wait_for(|| library.state.borrow().pending.is_empty());

    add_and_play(&library);
    interrupt(&library);
    rearrange(&library);
    pass_over(&library, &music);
    input::drag_column(&library.player.playlist.canvas, 2, -DEFAULT_WIDTH - 20);
    window.close();
    wait_for(|| !window.is_visible());
    start_again(app, &paths, &music);
    start_with_a_damaged_playlist(app, &paths);
}

fn add_and_play(library: &Library) {
    let app = library.window.upgrade().unwrap().application().unwrap();
    for (action, keys) in [
        ("win.add-to-playlist", "<Control>Return"),
        ("win.previous", "<Control>b"),
        ("win.next", "<Control>n"),
    ] {
        assert_eq!(app.accels_for_action(action)[0], keys);
    }
    let panel = &library.player.playlist;
    assert!(!panel.widget.is_visible(), "an empty playlist is hidden");
    assert_eq!(available(library), [false; 4]);
    add(library, &["long1.flac", "short1.mp3", "long2.flac"]);
    assert!(panel.widget.is_visible());
    wait_for(|| panel.summary.text() == "Playlist · 3 songs · 2:00");
    assert_eq!(listed(library), ["long1", "short1", "long2"]);
    // Adding plays nothing. Playing starts with the first song.
    assert!(shows(library, "Double-click a file to play it"));
    assert_eq!(available(library), [true, true, false, true]);
    press(library, "play-pause");
    assert!(shows(library, "long1 · Björk · Homogenic"));
    assert!(offers(library, "Pause"));
    assert_eq!(mark(library, 0), "▶");
    wait_for(|| available(library) == [true, true, false, true]);

    // The short song is followed by the next one, where the buttons stop at the end.
    press(library, "next");
    assert!(shows(library, "short1 · Björk · Homogenic"));
    wait_for(|| shows(library, "long2 · Björk · Homogenic"));
    assert_eq!([0, 1, 2].map(|row| mark(library, row)), ["", "", "▶"]);
    wait_for(|| available(library) == [true, true, true, false]);

    // A double-click and Enter in the panel play from there.
    input::double_click_row(&panel.canvas, 1);
    assert!(shows(library, "short1 · Björk · Homogenic"));
    input::click_row(&panel.canvas, 0);
    input::enter(&panel.canvas);
    assert!(shows(library, "long1 · Björk · Homogenic"));
}

fn interrupt(library: &Library) {
    // The playlist goes on with its next song after another file, and has not gained that file.
    input::double_click_row(&library.canvas, row(library, "short2.mp3"));
    assert!(shows(library, "short2 · Björk · Homogenic"));
    assert_eq!(mark(library, 0), "▶", "the playlist keeps its place");
    wait_for(|| shows(library, "short1 · Björk · Homogenic"));
    wait_for(|| shows(library, "long2 · Björk · Homogenic"));
    assert_eq!(listed(library), ["long1", "short1", "long2"]);

    // Going back returns to the song that was interrupted, and going on leaves it.
    input::double_click_row(&library.canvas, row(library, "long1.flac"));
    wait_for(|| available(library) == [true, true, true, false]);
    press(library, "previous");
    assert!(shows(library, "long2 · Björk · Homogenic"));
    press(library, "previous");
    assert!(shows(library, "short1 · Björk · Homogenic"));

    // Without another song in the playlist, playing stops after the file.
    wait_for(|| shows(library, "long2 · Björk · Homogenic"));
    input::double_click_row(&library.canvas, row(library, "short2.mp3"));
    wait_for(|| offers(library, "Play"));
    assert!(shows(library, "short2 · Björk · Homogenic"));
    // That file is there to be played again, like any other one.
    press(library, "play-pause");
    assert!(shows(library, "short2 · Björk · Homogenic"));
    press(library, "previous");
    assert!(shows(library, "long2 · Björk · Homogenic"));
}

fn rearrange(library: &Library) {
    let canvas = &library.player.playlist.canvas;
    // Sorted by file name, then changed by hand from that order.
    input::click_heading(canvas, 0);
    assert_eq!(listed(library), ["long1", "long2", "short1"]);
    assert_eq!(mark(library, 1), "▶");
    wait_for(|| available(library) == [true, true, true, true]);
    input::click_row(canvas, 2);
    wait_for(|| command(library, "move-up"));
    assert_eq!(listed(library), ["long1", "short1", "long2"]);
    canvas.read_grid(|grid| {
        assert_eq!(grid.sorting(), []);
        assert!(grid.is_selected(Position { row: 1, column: 0 }));
    });
    wait_for(|| available(library) == [true, true, true, false]);
    assert!(command(library, "move-down"));

    // What plays is heard to its end after it was removed, and the song after it follows.
    add(library, &["short2.mp3"]);
    input::double_click_row(canvas, 2);
    assert!(shows(library, "short1 · Björk · Homogenic"));
    wait_for(|| command(library, "remove"));
    assert_eq!(listed(library), ["long1", "long2", "short2"]);
    assert!(shows(library, "short1 · Björk · Homogenic"));
    wait_for(|| shows(library, "short2 · Björk · Homogenic"));
    // Played to its end, the playlist starts over.
    wait_for(|| offers(library, "Play"));
    press(library, "play-pause");
    assert!(shows(library, "long1 · Björk · Homogenic"));

    // The same goes for an empty one, which has nothing to follow.
    assert!(command(library, "clear"));
    assert_eq!(listed(library), [""; 0]);
    assert!(shows(library, "long1 · Björk · Homogenic"));
    assert!(offers(library, "Pause"));
    let hint = "The playlist is empty. Select files and press Ctrl+Enter to add them.";
    wait_for(|| library.player.playlist.summary.text() == hint);
    wait_for(|| available(library) == [true, true, false, false]);
    assert!(!command(library, "clear"));
}

fn pass_over(library: &Library, music: &Path) {
    let canvas = &library.player.playlist.canvas;
    add(
        library,
        &["x1.mp3", "long1.flac", "x1.mp3", "x2.mp3", "x3.mp3"],
    );
    add(library, &["long2.flac"]);
    fs::write(music.join("x1.mp3"), "not audio").unwrap();
    for name in ["x2.mp3", "x3.mp3"] {
        fs::remove_file(music.join(name)).unwrap();
    }
    input::double_click_row(canvas, 0);
    wait_for(|| shows(library, "long1 · Björk · Homogenic"));
    assert_eq!([0, 1].map(|row| mark(library, row)), ["⚠", "▶"]);
    let reason = |row| {
        canvas.read_grid(|grid| {
            let cell = grid.cell(Position { row, column: 0 });
            grid.detail(cell).map(std::borrow::Cow::into_owned)
        })
    };
    let unknown = "Could not be played: it is not a recognized audio file";
    assert_eq!(reason(0).as_deref(), Some(unknown));
    assert_eq!(reason(1), None);

    // After three in a row it stops, with the reason in the bar.
    press(library, "next");
    wait_for(|| shows(library, "Could not play x3.mp3: not found"));
    assert!(offers(library, "Play"));
    assert_eq!(
        [2, 3, 4, 5].map(|row| mark(library, row)),
        ["⚠", "⚠", "⚠", ""]
    );
    // So it does after a file that is not in the playlist.
    input::double_click_row(&library.canvas, row(library, "x1.mp3"));
    let text = "Could not play x1.mp3: it is not a recognized audio file";
    wait_for(|| shows(library, text));
    assert!(offers(library, "Play"));
    press(library, "next");
    assert!(shows(library, "long2 · Björk · Homogenic"));

    let song =
        canvas.read_grid(|grid| grid.source::<Playlist>().unwrap().song(RecordId(0)).clone());
    let panel = &library.player.playlist;
    assert!(
        !panel.add(vec![song; MAX_ROWS as usize]),
        "there is no room"
    );
    assert_eq!(canvas.read_grid(Grid::rows), 6);
}

fn start_again(app: &gtk::Application, paths: &Paths, music: &Path) {
    // Songs can come from outside the library, and be changed while the program is closed.
    let outside = paths.database.with_file_name("outside.flac");
    fs::rename(music.join("long2.flac"), &outside).unwrap();
    tag(&outside, "outside");
    let stored = fs::read_to_string(&paths.playlist).unwrap();
    let address = |path: &Path| glib::filename_to_uri(path, None).unwrap();
    assert_eq!(stored.lines().count(), 7);
    let long2 = address(&music.join("long2.flac"));
    let stored = stored.replace(long2.as_str(), address(&outside).as_str());
    fs::write(&paths.playlist, &stored).unwrap();

    let (window, library) = build(app, paths, None);
    window.present();
    let panel = &library.player.playlist;
    wait_for(|| panel.widget.is_visible());
    let songs = ["x1", "long1", "x1", "x2", "x3", "outside"];
    assert_eq!(listed(&library), songs);
    assert_eq!(mark(&library, 5), "▶");
    let columns = panel
        .canvas
        .read_grid(|grid| [0, 1, 2].map(|column| grid.field(column)));
    assert_eq!(columns, [0, 2, 1].map(FieldId));
    wait_for(|| panel.summary.text() == "Playlist · 6 songs · 2:00");
    // Nothing plays until it is asked to, and then the song the playlist was at.
    assert!(shows(&library, "Double-click a file to play it"));
    wait_for(|| available(&library) == [false, true, true, false]);
    press(&library, "play-pause");
    assert!(shows(&library, "outside · Björk · Homogenic"));

    // Sorted again after a song was added, the playlist is stored in its new order.
    let stored = |row: usize, name: &str| {
        let stored = fs::read_to_string(&paths.playlist).unwrap();
        stored.lines().nth(row) == Some(address(&music.join(name)).as_str())
    };
    input::click_heading(&panel.canvas, 0);
    add(&library, &["long1.flac"]);
    assert_eq!(listed(&library)[6], "long1");
    wait_for(|| stored(7, "long1.flac"));
    input::click_heading(&panel.canvas, 0);
    let songs = ["long1", "long1", "outside", "x1", "x1", "x2", "x3"];
    assert_eq!(listed(&library), songs);
    wait_for(|| stored(2, "long1.flac"));

    // Changes are stored soon after they are made.
    input::double_click_row(&panel.canvas, 1);
    input::click_row(&panel.canvas, 0);
    wait_for(|| command(&library, "remove"));
    wait_for(|| stored(1, "long1.flac") && !stored(2, "long1.flac"));
    let row = || settings(&paths.player).uint64("Playlist", "row");
    wait_for(|| row() == Ok(0));

    // What cannot be stored is reported, and tried again with the next change.
    let before = fs::read_to_string(&paths.playlist).unwrap();
    fs::remove_file(&paths.playlist).unwrap();
    fs::create_dir(&paths.playlist).unwrap();
    add(&library, &["long1.flac"]);
    input::double_click_row(&panel.canvas, 6);
    wait_for(|| panel.problem.is_visible());
    assert!(
        panel
            .problem
            .text()
            .starts_with("Could not save the playlist:")
    );
    assert_eq!(row(), Ok(0), "the place is one in the stored songs");
    fs::remove_dir(&paths.playlist).unwrap();
    add(&library, &["long1.flac"]);
    wait_for(|| row() == Ok(6));
    assert!(!panel.problem.is_visible());
    let after = fs::read_to_string(&paths.playlist).unwrap();
    assert_eq!(after.lines().count(), before.lines().count() + 2);
    fs::remove_file(&paths.player).unwrap();
    fs::create_dir(&paths.player).unwrap();
    input::double_click_row(&panel.canvas, 0);
    wait_for(|| panel.problem.is_visible());
    let problem = "Could not save the place in the playlist:";
    assert!(panel.problem.text().starts_with(problem));
    fs::remove_dir(&paths.player).unwrap();
    input::double_click_row(&panel.canvas, 1);
    wait_for(|| !panel.problem.is_visible());
    assert_eq!(row(), Ok(1));
    window.close();
}

fn start_with_a_damaged_playlist(app: &gtk::Application, paths: &Paths) {
    let damaged = "#EXTM3U\nfile:///a.mp3\0\n";
    fs::write(&paths.playlist, damaged).unwrap();
    let (window, library) = build(app, paths, None);
    window.present();
    let panel = &library.player.playlist;
    wait_for(|| panel.widget.is_visible());
    assert!(panel.problem.is_visible());
    let problem = "Changes to this playlist are not saved. Could not read ";
    assert!(panel.problem.text().starts_with(problem));
    // It can still be used, but does not take the place of what is stored.
    add(&library, &["long1.flac"]);
    assert_eq!(listed(&library), ["long1"]);
    window.close();
    wait_for(|| !window.is_visible());
    assert_eq!(fs::read_to_string(&paths.playlist).unwrap(), damaged);
}

/// Select files in the list, the first of them last, and add them to the playlist.
fn add(library: &Library, names: &[&str]) {
    for name in names {
        let record = library.canvas.read_grid(|grid| {
            let files = grid.source::<Files>().unwrap();
            let mut records = (0..grid.rows()).map(RecordId);
            records.find(|&record| files.path(record).ends_with(name))
        });
        library
            .canvas
            .with_grid(|grid| grid.select_records(record, record));
        press(library, "add-to-playlist");
    }
}

/// Use a command of the window once it is enabled, which follows a change when there is time.
fn press(library: &Library, name: &str) {
    wait_for(|| enabled(library, name));
    activate(library, name);
}

/// Run a command of the panel, if it is enabled, and return whether it is.
fn command(library: &Library, name: &str) -> bool {
    let panel = &library.player.playlist;
    let enabled = panel.actions.is_action_enabled(name);
    if enabled {
        let action = format!("playlist.{name}");
        panel.canvas.activate_action(&action, None).unwrap();
    }
    enabled
}

/// Whether files can be added, and whether playing, going back and going on are possible.
fn available(library: &Library) -> [bool; 4] {
    ["add-to-playlist", "play-pause", "previous", "next"].map(|name| enabled(library, name))
}

fn shows(library: &Library, text: &str) -> bool {
    library.player.text.text() == text
}

/// The names of the songs in the playlist without their extensions, in the order shown.
fn listed(library: &Library) -> Vec<String> {
    library.player.playlist.canvas.read_grid(|grid| {
        let names = (0..grid.rows()).map(|row| grid.text(Position { row, column: 0 }));
        names
            .map(|name| name.split('.').next().unwrap().to_owned())
            .collect()
    })
}

fn mark(library: &Library, row: u32) -> &'static str {
    let canvas = &library.player.playlist.canvas;
    canvas.read_grid(|grid| {
        assert_eq!(grid.title(FieldId(0)), "File name");
        grid.mark(row).map_or("", |mark| mark.symbol)
    })
}
