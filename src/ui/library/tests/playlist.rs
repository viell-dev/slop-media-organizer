//! The playlist panel, with the sound going nowhere.

use std::{fs, path::Path};

use gtk::{gdk, glib, prelude::*};
use media_organizer::{
    grid::{FieldId, Grid, Position, RecordId},
    library::{Files, Playlist},
    player::Event,
};

use super::{
    super::super::{canvas::Canvas, file_manager, key_file},
    At, DEFAULT_WIDTH, Library, MAX_ROWS, Paths, activate, build, enabled, input, paths,
    play::{offers, tag},
    refresh, row, wait_for,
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
    // The player holds 100 ms of sound ready, so that shorter songs would not be seen playing. The
    // tone comes after a tag of 20 bytes.
    let tone = fs::read(fixtures.join("tone.mp3")).unwrap()[20..].repeat(6);
    for name in ["short1", "short2", "x1", "x2", "x3"] {
        let path = music.join(name).with_extension("mp3");
        fs::write(&path, &tone).unwrap();
        tag(&path, name);
    }
    let paths = paths(dir.path());
    // The names of the files come first, as they tell the songs apart.
    fs::create_dir(dir.path().join("config")).unwrap();
    let columns = "[Layout]\norder=file-name,title,artist\nshown=file-name,title,artist\n";
    fs::write(&paths.playlist_columns, columns).unwrap();
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for(|| library.summary.text() == "Music · 7 files");
    wait_for(|| library.state.borrow().is_idle());

    add_and_play(&library);
    follow_moves(&library, &music);
    interrupt(&library);
    rearrange(&library);
    pause_at_the_end(&library);
    follow_on(&library);
    repeat_and_shuffle(&library);
    show_in_the_middle(&library);
    pass_over(&library, &music);
    input::drag_column(&library.player.playlist.canvas, 2, -DEFAULT_WIDTH - 20);
    window.close();
    wait_for(|| !window.is_visible());
    // The first refresh of a version 5 index reads every file again. The playlist
    // must reopen with the same songs, position and columns through that refresh.
    crate::testing::go_back(&rusqlite::Connection::open(&paths.database).unwrap(), 5);
    start_again(app, &paths, &music);
    start_again_shuffled(app, &paths);
    start_with_a_damaged_playlist(app, &paths);
}

fn add_and_play(library: &Library) {
    let app = library.window.upgrade().unwrap().application().unwrap();
    for (action, keys) in [
        ("win.add-to-playlist", "<Control>Return"),
        ("win.previous", "<Control>b"),
        ("win.next", "<Control>n"),
        ("win.play-next", "<Shift><Control>Return"),
        ("win.stop", "<Shift><Control>p"),
        ("win.shuffle", "<Control>u"),
        ("win.repeat", "<Control>l"),
    ] {
        assert_eq!(app.accels_for_action(action)[0], keys);
    }
    let panel = &library.player.playlist;
    // Adding a song opens it.
    menu_without_songs(&panel.canvas);
    panel.widget.set_visible(false);
    assert_eq!(available(library), [false; 4]);
    add(library, &["long1.flac", "short1.mp3", "long2.flac"]);
    assert!(panel.widget.is_visible());
    wait_for(|| panel.summary.text() == "Playlist · 3 files · 2:00");
    assert_eq!(listed(library), ["long1", "short1", "long2"]);
    assert!(!panel.actions.is_action_enabled("move-up"));
    let menu = input::right_click_row(&panel.canvas, 1);
    assert!(panel.actions.is_action_enabled("move-up"));
    let shown = file_manager::target(&menu).unwrap();
    assert_eq!(shown.file_name().unwrap(), "short1.mp3");
    menu.popdown();
    // Adding plays nothing. Playing starts with the first song.
    assert!(shows(library, "Double-click a file to play it"));
    assert_eq!(available(library), [true, true, false, true]);
    press(library, "play-pause");
    assert!(shows(library, "Björk · long1 · Homogenic"));
    assert!(offers(library, "Pause"));
    assert_eq!(mark(library, 0), "current song");
    wait_for(|| available(library) == [true, true, false, true]);

    // The short song is followed by the next one, where the buttons stop at the end.
    press(library, "next");
    assert!(shows(library, "Björk · short1 · Homogenic"));
    wait_for(|| shows(library, "Björk · long2 · Homogenic"));
    assert_eq!(
        [0, 1, 2].map(|row| mark(library, row)),
        ["", "", "current song"]
    );
    wait_for(|| available(library) == [true, true, true, false]);

    // A double-click and Enter in the panel play from there.
    input::double_click_row(&panel.canvas, 1);
    assert!(shows(library, "Björk · short1 · Homogenic"));
    input::click_row(&panel.canvas, 0);
    input::enter(&panel.canvas);
    assert!(shows(library, "Björk · long1 · Homogenic"));
}

/// The keyboard reaches the commands for the columns also without a row.
fn menu_without_songs(canvas: &Canvas) {
    let none = gtk::gdk::ModifierType::empty();
    assert!(crate::ui::press_key(canvas, gtk::gdk::Key::Menu, none));
    let menus = crate::ui::widgets::<gtk::PopoverMenu>(canvas).into_iter();
    let menu = menus.into_iter().find(WidgetExt::is_visible).unwrap();
    let labels: Vec<_> = crate::ui::widgets::<gtk::Label>(&menu)
        .iter()
        .map(gtk::Label::text)
        .collect();
    for command in ["Manage Columns", "Sort by Current Column", "Reset Columns"] {
        assert!(labels.iter().any(|label| label == command), "{labels:?}");
    }
    menu.popdown();
}

/// A song stays in the playlist and goes on playing when its file moves to another folder.
fn follow_moves(library: &Library, music: &Path) {
    // The player keeps a file open, but has to find it first.
    wait_for(|| !library.player.time.text().starts_with("0:00"));
    let [here, there] = ["long1.flac", "Moved/first.flac"].map(|name| music.join(name));
    fs::create_dir(music.join("Moved")).unwrap();
    for (from, to, name) in [(&here, &there, "first"), (&there, &here, "long1")] {
        fs::rename(from, to).unwrap();
        refresh(library);
        let canvas = &library.player.playlist.canvas;
        let path = || {
            canvas.read_grid(|grid| {
                let playlist = grid.source::<Playlist>().unwrap();
                playlist.song(RecordId(0)).path()
            })
        };
        wait_for(|| path() == *to);
        assert_eq!(listed(library), [name, "short1", "long2"]);
        assert_eq!(mark(library, 0), "current song");
        assert!(shows(library, "Björk · long1 · Homogenic"));
        assert!(offers(library, "Pause"));
        let files = "Music · 1 of 7 files selected";
        assert_eq!(library.summary.text(), files, "none is new or missing");
        wait_for(|| library.state.borrow().is_idle());
    }
    fs::remove_dir(music.join("Moved")).unwrap();

    // Two songs trade names and then have their own again.
    let [one, two, held] = ["long1.flac", "long2.flac", "held"].map(|name| music.join(name));
    for names in [["long2", "short1", "long1"], ["long1", "short1", "long2"]] {
        for (from, to) in [(&one, &held), (&two, &one), (&held, &two)] {
            fs::rename(from, to).unwrap();
        }
        refresh(library);
        wait_for(|| listed(library) == names);
        assert_eq!(mark(library, 0), "current song");
        assert!(shows(library, "Björk · long1 · Homogenic"));
        wait_for(|| library.state.borrow().is_idle());
    }
}

fn interrupt(library: &Library) {
    // The playlist goes on with its next song after another file, and has not gained that file.
    input::double_click_row(&library.canvas, row(library, "short2.mp3"));
    assert!(shows(library, "Björk · short2 · Homogenic"));
    assert_eq!(
        mark(library, 0),
        "current song",
        "the playlist keeps its place"
    );
    wait_for(|| shows(library, "Björk · short1 · Homogenic"));
    wait_for(|| shows(library, "Björk · long2 · Homogenic"));
    assert_eq!(listed(library), ["long1", "short1", "long2"]);

    // Going back returns to the song that was interrupted, and going on leaves it.
    input::double_click_row(&library.canvas, row(library, "long1.flac"));
    wait_for(|| available(library) == [true, true, true, false]);
    press(library, "previous");
    assert!(shows(library, "Björk · long2 · Homogenic"));
    press(library, "previous");
    assert!(shows(library, "Björk · short1 · Homogenic"));

    // Without another song in the playlist, playing stops after the file.
    wait_for(|| shows(library, "Björk · long2 · Homogenic"));
    input::double_click_row(&library.canvas, row(library, "short2.mp3"));
    wait_for(|| offers(library, "Play"));
    assert!(shows(library, "Björk · short2 · Homogenic"));
    // That file is there to be played again, like any other one.
    press(library, "play-pause");
    assert!(shows(library, "Björk · short2 · Homogenic"));
    press(library, "previous");
    assert!(shows(library, "Björk · long2 · Homogenic"));
}

fn rearrange(library: &Library) {
    let panel = &library.player.playlist;
    let canvas = &panel.canvas;
    // Sorting only changes how it is shown. The songs keep their places.
    input::click_row(canvas, 2);
    input::click_heading(canvas, 0);
    assert_eq!(listed(library), ["long1", "long2", "short1"]);
    assert_eq!(mark(library, 1), "current song");
    let places = || canvas.read_grid(|grid| [0, 1, 2].map(|row| grid.place(row)));
    assert_eq!(places(), [0, 2, 1]);
    input::click_heading(canvas, 0);
    input::click_heading(canvas, 0);
    assert_eq!(listed(library), ["long1", "short1", "long2"]);
    wait_for(|| command(library, "move-up"));
    assert_eq!(listed(library), ["long1", "long2", "short1"]);
    canvas.read_grid(|grid| assert!(grid.is_selected(Position { row: 1, column: 0 })));
    wait_for(|| available(library) == [true, true, true, true]);
    for (name, songs) in [
        ("move-down", ["long1", "short1", "long2"]),
        ("move-up", ["long1", "long2", "short1"]),
    ] {
        assert!(command(library, name));
        assert_eq!(listed(library), songs);
    }
    // Moving a song of a sorted list gives the playlist the order that was shown.
    input::click_heading(canvas, 0);
    input::click_heading(canvas, 0);
    assert_eq!(listed(library), ["short1", "long2", "long1"]);
    let top = canvas.row_height() + 2;
    input::drag_rows(canvas, 1, top, || {
        assert_eq!(listed(library), ["short1", "long2", "long1"]);
    });
    assert_eq!(listed(library), ["long2", "short1", "long1"]);
    assert_eq!(places(), [0, 1, 2]);
    assert_eq!(mark(library, 0), "current song");
    input::drag_rows(canvas, 2, top, || {});
    assert_eq!(listed(library), ["long1", "long2", "short1"]);
    // Ctrl takes the only selected song out of the selection, so there is nothing to move.
    let bottom = canvas.row_height() * 4;
    input::drag_rows_with_ctrl(canvas, 0, bottom);
    assert_eq!(canvas.read_grid(Grid::selected_count), 0);
    assert_eq!(listed(library), ["long1", "long2", "short1"]);
    input::click_row(canvas, 0);

    // What plays is heard to its end after it was removed, and the song after it follows.
    add(library, &["short2.mp3"]);
    input::double_click_row(canvas, 2);
    assert!(shows(library, "Björk · short1 · Homogenic"));
    wait_for(|| command(library, "remove"));
    assert_eq!(listed(library), ["long1", "long2", "short2"]);
    assert!(shows(library, "Björk · short1 · Homogenic"));
    wait_for(|| shows(library, "Björk · short2 · Homogenic"));
    // Played to its end, the playlist starts over.
    wait_for(|| offers(library, "Play"));
    press(library, "play-pause");
    assert!(shows(library, "Björk · long1 · Homogenic"));

    // The same goes for an empty one, which has nothing to follow.
    assert!(command(library, "clear"));
    assert_eq!(listed(library), [""; 0]);
    assert!(shows(library, "Björk · long1 · Homogenic"));
    assert!(offers(library, "Pause"));
    let hint = "The playlist is empty. Select files and press Ctrl+Enter to add them.";
    wait_for(|| library.player.playlist.summary.text() == hint);
    wait_for(|| available(library) == [true, true, false, false]);
    assert!(!command(library, "clear"));
}

fn repeat_and_shuffle(library: &Library) {
    let panel = &library.player.playlist;
    let bar = &library.player;
    let repeats = |what: &str| {
        let tip = bar.repeat.tooltip_text().unwrap();
        assert_eq!(bar.repeat.is_active(), what != "off");
        tip == format!("Repeat: {what} (Ctrl+L)")
    };
    add(library, &["short1.mp3", "long1.flac"]);
    assert!(repeats("off"));
    // One song repeats until another one is asked for.
    bar.repeat.emit_clicked();
    assert!(repeats("the playlist"));
    press(library, "repeat");
    assert!(repeats("this file"));
    input::double_click_row(&panel.canvas, 0);
    let first = bar.number();
    wait_for(|| bar.number() >= first + 3);
    assert!(shows(library, "Björk · short1 · Homogenic"));
    press(library, "next");
    assert!(shows(library, "Björk · long1 · Homogenic"));
    wait_for(|| !enabled(library, "next"));

    // The playlist repeats from its start, and goes back to its end.
    press(library, "repeat");
    assert!(repeats("off"));
    press(library, "repeat");
    press(library, "next");
    assert!(shows(library, "Björk · short1 · Homogenic"));
    press(library, "previous");
    assert!(shows(library, "Björk · long1 · Homogenic"));

    // Shuffled, each song comes once in a loop, with the one to play next in its place.
    bar.shuffle.emit_clicked();
    assert!(bar.shuffle.is_active());
    wait_for(|| !enabled(library, "previous"));
    for name in ["long2.flac", "x1.mp3"] {
        select(library, name);
        press(library, "play-next");
    }
    assert_eq!(listed(library), ["short1", "long1", "x1", "long2"]);
    let mut seen = Vec::new();
    for _ in 0..4 {
        seen.push(bar.text.text());
        press(library, "next");
    }
    assert!(seen[1].contains(" · x1 · "), "{seen:?}");
    assert!(seen[2].contains(" · long2 · "), "{seen:?}");
    assert!(seen[3].contains(" · short1 · "), "{seen:?}");

    // Stopped, it starts with any song. In order again, it starts with the first.
    press(library, "stop");
    assert!(offers(library, "Play"));
    assert_eq!([0, 1, 2, 3].map(|row| mark(library, row)), [""; 4]);
    press(library, "shuffle");
    assert!(!bar.shuffle.is_active());
    wait_for(|| available(library) == [true, true, false, true]);
    press(library, "play-pause");
    assert!(shows(library, "Björk · short1 · Homogenic"));

    // A random order takes the place of the one they had, and is shown.
    input::click_heading(&panel.canvas, 0);
    let sorted = listed(library);
    let mut random = Vec::new();
    while random.is_empty() || random == sorted {
        assert!(command(library, "randomize"));
        random = listed(library);
        panel
            .canvas
            .read_grid(|grid| assert_eq!(grid.sorting(), []));
    }
    random.sort();
    assert_eq!(random, sorted);
    assert!(command(library, "clear"));
    press(library, "repeat");
    press(library, "repeat");
    assert!(repeats("off"));
}

/// A song can come to its end, or turn out not to be playable, just after it was paused.
fn pause_at_the_end(library: &Library) {
    let bar = &library.player;
    add(library, &["long1.flac", "long2.flac"]);
    input::double_click_row(&bar.playlist.canvas, 0);
    // After the last song, the playlist starts over.
    for (song, next) in [("long1", "long2"), ("long2", "long1")] {
        press(library, "play-pause");
        bar.receive(bar.number(), Event::Ended);
        assert!(shows(library, &format!("Björk · {song} · Homogenic")));
        assert!(offers(library, "Play"));
        press(library, "play-pause");
        assert!(shows(library, &format!("Björk · {next} · Homogenic")));
        assert!(offers(library, "Pause"));
    }
    press(library, "play-pause");
    bar.receive(bar.number(), Event::Unplayable("not found".to_owned()));
    assert!(shows(library, "Could not play long1.flac: not found"));
    assert!(offers(library, "Play"));
    wait_for(|| command(library, "clear"));
}

/// The player knows what comes next while a song plays, and the bar follows it there.
fn follow_on(library: &Library) {
    let bar = &library.player;
    let told = || bar.told().map(|(_, name)| name);
    add(library, &["long1.flac", "long2.flac"]);
    input::double_click_row(&bar.playlist.canvas, 0);
    for next in ["long2.flac", "long1.flac", "long2.flac"] {
        // The playlist repeats, then the song, then nothing.
        press(library, "repeat");
        assert_eq!(told().as_deref(), Some(next));
    }
    input::click_row(&bar.playlist.canvas, 1);
    wait_for(|| command(library, "remove"));
    wait_for(|| told().is_none());
    add(library, &["long2.flac", "x1.mp3"]);
    wait_for(|| told().as_deref() == Some("long2.flac"));

    let number = bar.told().unwrap().0;
    bar.receive(number, Event::Follows);
    assert!(shows(library, "Björk · long2 · Homogenic"));
    assert_eq!(bar.number(), number, "it was not started again");
    assert_eq!(
        [0, 1, 2].map(|row| mark(library, row)),
        ["", "current song", ""]
    );
    // So it does while paused, as the sound is still heard while it fades out.
    let (next, name) = bar.told().unwrap();
    assert_eq!(name, "x1.mp3");
    press(library, "play-pause");
    bar.receive(next, Event::Follows);
    assert!(shows(library, "Björk · x1 · Homogenic"));
    assert!(offers(library, "Play"));

    // Told of a change too late, the player has gone on with another song, which is replaced.
    press(library, "previous");
    wait_for(|| told().as_deref() == Some("x1.mp3"));
    let late = bar.told().unwrap().0;
    select(library, "long1.flac");
    press(library, "play-next");
    wait_for(|| told().as_deref() == Some("long1.flac"));
    bar.receive(late, Event::Follows);
    assert!(shows(library, "Björk · long1 · Homogenic"));
    assert!(bar.number() > late);
    // Nothing is started any more once it was stopped.
    let next = bar.told().map_or(0, |(number, _)| number);
    press(library, "stop");
    bar.receive(next, Event::Follows);
    assert!(shows(library, "Björk · long1 · Homogenic"));
    assert!(offers(library, "Play"));
    wait_for(|| command(library, "clear"));
}

/// The songs before and after the current one can be seen, as far as there are some.
fn show_in_the_middle(library: &Library) {
    let panel = &library.player.playlist;
    let canvas = &panel.canvas;
    let scroll = canvas.vadjustment().unwrap();
    let height = f64::from(canvas.row_height());
    // Ten rows would show nearly all of them at once.
    let lists = &library.panels.get().unwrap().sides[1].pair.paned();
    lists.set_position(lists.position() + 4 * canvas.row_height());
    add(library, &["long1.flac"; 12]);
    wait_for(|| scroll.upper() >= 12.0 * height);
    let middle = || (scroll.value() + scroll.page_size() / 2.0) / height;
    let is_at = |row: f64| (middle() - row).abs() * height <= 1.0;
    input::double_click_row(canvas, 1);
    assert!(scroll.value() < 1.0);
    for _ in 2..6 {
        press(library, "next");
    }
    assert_eq!(mark(library, 5), "current song");
    wait_for(|| is_at(5.5));
    assert!(
        scroll.page_size() >= 5.0 * height,
        "two are seen on each side"
    );

    // The one of several entries of the song that is played.
    let selected = || canvas.read_grid(|grid| (grid.selected_records(), grid.cursor_record()));
    let only = |record| (vec![RecordId(record)], Some(RecordId(record)));
    assert_eq!(selected(), only(5));

    // An open context menu was for the selection before it.
    input::click_row(canvas, 9);
    assert!(crate::ui::press_key(
        canvas,
        gdk::Key::Menu,
        gdk::ModifierType::empty()
    ));
    let menus = crate::ui::widgets::<gtk::PopoverMenu>(canvas);
    let open = || menus.iter().any(WidgetExt::is_visible);
    assert!(open());
    press(library, "previous");
    assert!(!open());
    assert_eq!(selected(), only(4));
    press(library, "next");
    wait_for(|| is_at(5.5));

    // Elsewhere, it stays there until the next song, whatever happens to the list.
    scroll.set_value(0.0);
    input::click_row(canvas, 0);
    let (end, row) = (scroll.upper(), height);
    wait_for(|| command(library, "remove"));
    wait_for(|| scroll.upper() < end - row / 2.0);
    assert!(scroll.value() < 1.0);
    input::click_heading(canvas, 0);
    let selection = selected();
    panel.widget.set_visible(false);
    panel.widget.set_visible(true);
    wait_for(|| canvas.is_mapped() && canvas.height() > 0);
    for _ in 0..20 {
        gtk::glib::MainContext::default().iteration(false);
    }
    assert!(scroll.value() < 1.0 && selected() == selection);
    // A panel that was hidden meanwhile has it in the middle.
    panel.widget.set_visible(false);
    for _ in 0..2 {
        press(library, "next");
    }
    panel.widget.set_visible(true);
    wait_for(|| is_at(6.5));
    assert_eq!(selected(), only(6));
    input::click_heading(canvas, 0);
    input::click_heading(canvas, 0);
    assert!(command(library, "clear"));
    wait_for(|| scroll.upper() < 2.0 * height + scroll.page_size() && scroll.value() < 1.0);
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
    wait_for(|| [0, 1].map(|row| mark(library, row)) == ["could not be played", "current song"]);
    assert!(shows(library, "Björk · long1 · Homogenic"));
    let reason = |row| {
        canvas.read_grid(|grid| {
            let cell = grid.cell(Position { row, column: 0 });
            grid.detail(cell).map(std::borrow::Cow::into_owned)
        })
    };
    let unknown = "Could not be played: it is not a recognized audio or video file";
    assert_eq!(reason(0).as_deref(), Some(unknown));
    assert_eq!(reason(1), None);

    // After three in a row it stops, with the reason in the bar.
    press(library, "next");
    wait_for(|| shows(library, "Could not play x3.mp3: not found"));
    assert!(offers(library, "Play"));
    assert_eq!(
        [2, 3, 4, 5].map(|row| mark(library, row)),
        [
            "could not be played",
            "could not be played",
            "could not be played",
            ""
        ]
    );
    // So it does after a file that is not in the playlist.
    input::double_click_row(&library.canvas, row(library, "x1.mp3"));
    let text = "Could not play x1.mp3: it is not a recognized audio or video file";
    wait_for(|| shows(library, text));
    let tip = || library.player.text.tooltip_text();
    assert_eq!(
        tip().as_deref(),
        Some(text),
        "the bar can be too small for it"
    );
    assert!(offers(library, "Play"));
    press(library, "next");
    assert!(shows(library, "Björk · long2 · Homogenic"));
    assert_eq!(tip(), None);

    let song =
        canvas.read_grid(|grid| grid.source::<Playlist>().unwrap().song(RecordId(0)).clone());
    let panel = &library.player.playlist;
    assert!(
        !panel.add(vec![song; MAX_ROWS as usize], At::End),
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
    let songs = ["x1", "long1", "x1", "x2", "x3", "outside"];
    wait_for(|| listed(&library) == songs);
    assert_eq!(mark(&library, 5), "current song");
    let columns = panel
        .canvas
        .read_grid(|grid| [0, 1, 2].map(|column| grid.field(column)));
    assert_eq!(columns, [0, 2, 1].map(FieldId));
    wait_for(|| panel.summary.text() == "Playlist · 6 files · 2:00");
    // Nothing plays until it is asked to, and then the song the playlist was at.
    assert!(shows(&library, "Double-click a file to play it"));
    wait_for(|| available(&library) == [false, true, true, false]);
    press(&library, "play-pause");
    assert!(shows(&library, "Björk · outside · Homogenic"));

    // A new song is stored after the others, however they are sorted.
    let stored = |row: usize, name: &str| {
        let stored = fs::read_to_string(&paths.playlist).unwrap();
        stored.lines().nth(row) == Some(address(&music.join(name)).as_str())
    };
    input::click_heading(&panel.canvas, 0);
    add(&library, &["long1.flac"]);
    assert_eq!(listed(&library)[6], "long1");
    wait_for(|| stored(7, "long1.flac"));
    for songs in [
        // It takes its place among the sorted ones.
        ["long1", "long1", "outside", "x1", "x1", "x2", "x3"],
        ["x3", "x2", "x1", "x1", "outside", "long1", "long1"],
        ["x1", "long1", "x1", "x2", "x3", "outside", "long1"],
    ] {
        input::click_heading(&panel.canvas, 0);
        assert_eq!(listed(&library), songs);
    }
    assert!(stored(2, "long1.flac"));

    // Changes are stored soon after they are made.
    input::double_click_row(shown(&library, 1), 1);
    input::click_row(shown(&library, 0), 0);
    wait_for(|| command(&library, "remove"));
    wait_for(|| stored(1, "long1.flac") && !stored(2, "long1.flac"));
    let row = || key_file::read(&paths.player).uint64("Playlist", "row");
    wait_for(|| row() == Ok(0));

    // What cannot be stored is reported, and tried again with the next change.
    let before = fs::read_to_string(&paths.playlist).unwrap();
    fs::remove_file(&paths.playlist).unwrap();
    fs::create_dir(&paths.playlist).unwrap();
    add(&library, &["long1.flac"]);
    input::double_click_row(shown(&library, 6), 6);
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
    input::double_click_row(shown(&library, 0), 0);
    wait_for(|| panel.problem.is_visible());
    let problem = "Could not save the place in the playlist:";
    assert!(panel.problem.text().starts_with(problem));
    fs::remove_dir(&paths.player).unwrap();
    input::double_click_row(shown(&library, 4), 4);
    assert!(shows(&library, "Björk · outside · Homogenic"));
    wait_for(|| !panel.problem.is_visible());
    assert_eq!(row(), Ok(4));
    window.close();
    wait_for(|| !window.is_visible());
}

/// A shuffled playlist goes on in the same order, and what is repeated is kept too.
fn start_again_shuffled(app: &gtk::Application, paths: &Paths) {
    let (window, library) = build(app, paths, None);
    window.present();
    wait_for(|| enabled(&library, "play-pause"));
    press(&library, "shuffle");
    press(&library, "repeat");
    press(&library, "next");
    let order = |library: &Library| {
        let read = |playlist: &Playlist| {
            let order = playlist.shuffled_order().unwrap().to_vec();
            (order, playlist.progress())
        };
        library.player.playlist.read(read)
    };
    let before = order(&library);
    assert_eq!((before.0.len(), before.1.played), (4, 2));
    library.player.playlist.widget.set_visible(false);
    window.close();
    wait_for(|| !window.is_visible());
    let (window, library) = build(app, paths, None);
    window.present();
    wait_for(|| library.player.shuffle.is_active());
    assert!(library.player.repeat.is_active());
    assert_eq!(order(&library), before);
    assert!(!library.player.playlist.widget.is_visible());
    window.close();
}

fn start_with_a_damaged_playlist(app: &gtk::Application, paths: &Paths) {
    let damaged = "#EXTM3U\nfile:///a.mp3\0\n";
    fs::write(&paths.playlist, damaged).unwrap();
    let (window, library) = build(app, paths, None);
    window.present();
    let panel = &library.player.playlist;
    wait_for(|| panel.problem.is_visible());
    let problem = "Changes to this playlist are not saved. Could not read ";
    assert!(panel.problem.text().starts_with(problem));
    // It can still be used, but does not take the place of what is stored.
    add(&library, &["long1.flac"]);
    assert_eq!(listed(&library), ["long1"]);
    window.close();
    wait_for(|| !window.is_visible());
    assert_eq!(fs::read_to_string(&paths.playlist).unwrap(), damaged);
}

/// Add files of the list to the end of the playlist.
pub(super) fn add(library: &Library, names: &[&str]) {
    for name in names {
        select(library, name);
        press(library, "add-to-playlist");
    }
}

fn select(library: &Library, name: &str) {
    let record = library.canvas.read_grid(|grid| {
        let files = grid.source::<Files>().unwrap();
        let mut records = (0..grid.rows()).map(RecordId);
        records.find(|&record| files.path(record).ends_with(name))
    });
    library
        .canvas
        .with_grid(|grid| grid.select_records(record, record));
}

/// The list of songs, scrolled to a row.
fn shown(library: &Library, row: u32) -> &Canvas {
    let canvas = &library.player.playlist.canvas;
    let scroll = canvas.vadjustment().unwrap();
    scroll.set_value(f64::from(row) * f64::from(canvas.row_height()));
    canvas
}

/// Use a command of the window once it is enabled, which follows a change when there is time.
fn press(library: &Library, name: &str) {
    wait_for(|| enabled(library, name));
    activate(library, name);
}

/// Run a command of the panel, if it is enabled, and return whether it is.
pub(super) fn command(library: &Library, name: &str) -> bool {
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

/// Whether the player has this text, after the place in the playlist if there is one.
fn shows(library: &Library, text: &str) -> bool {
    let shown = library.player.text.text();
    let place =
        |(first, _): &(&str, &str)| first.split('/').all(|part| part.parse::<u32>().is_ok());
    let rest = shown.split_once(" · ").filter(place);
    rest.map_or(&*shown, |(_, rest)| rest) == text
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
        grid.mark(row).map_or("", |mark| mark.meaning)
    })
}
