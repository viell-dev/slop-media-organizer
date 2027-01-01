//! Playing files from the list, with the sound going nowhere.

use std::{cell::RefCell, fs, path::Path, time::Duration};

use gtk::{
    gdk::{Key, ModifierType},
    prelude::*,
};
use lofty::{config::WriteOptions, ogg::tag::VorbisComments, tag::TagExt};
use media_organizer::{
    grid::MarkKind,
    player::Event,
    tags::{self, Custom, Field, Fields},
};

use crate::ui::{
    canvas::assert_label,
    testing::{press_key, widgets},
};

use super::{
    super::now_playing::NowPlaying,
    Files, Library, activate, build, enabled, input, paths,
    playlist::{add, command},
    refresh, row, selected,
    settings::Dialog,
    wait_for,
};

/// Signing out may leave no time to close the window. Keep a run of changes together.
pub(super) fn before_closing(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| library.state.borrow().is_idle());
    let bar = &library.player;
    let read = || crate::ui::key_file::read(&paths.player);
    let volume = || read().double("Player", "volume").ok();
    let before = volume();
    for level in 40..=60 {
        bar.volume.set_value(f64::from(level));
        assert_eq!(volume(), before);
    }
    activate(&library, "repeat");
    activate(&library, "crossfade");
    activate(&library, "picture");
    wait_for(|| volume() == Some(60.0));
    let file = read();
    assert_eq!(file.string("Player", "repeat").unwrap(), "playlist");
    assert!(file.boolean("Player", "crossfade").unwrap());
    assert!(file.boolean("Player", "visualizer").unwrap());
    // Closing before the delay ends must keep the last change too.
    bar.volume.set_value(35.0);
    window.close();
    wait_for(|| !window.is_visible());
    assert_eq!(volume(), Some(35.0));
}

/// Play files with the pointer and the keyboard, pause and repeat them, follow an edit of the
/// file that plays, say why one cannot be played, and keep the volume and the choice
/// of the stored gain.
pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let long = music.join("long.flac");
    fs::copy(fixtures.join("../playback/silence.flac"), &long).unwrap();
    tag(&long, "Long");
    fs::copy(fixtures.join("tone.opus"), music.join("short.opus")).unwrap();
    let broken = music.join("broken.mp3");
    fs::copy(fixtures.join("tone.mp3"), &broken).unwrap();
    tag(&broken, "Broken");
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music));
    window.present();
    wait_for(|| library.summary.text() == "Music · 3 files");
    wait_for(|| library.state.borrow().is_idle());
    assert!(!enabled(&library, "play-pause"), "nothing was played yet");
    assert_eq!(app.accels_for_action("win.play-pause"), ["<Control>p"]);
    let shows = |text: &str, time: &str| {
        library.player.text.text() == text && library.player.time.text() == time
    };
    assert!(shows("Double-click a file to play it", ""));

    input::double_click_row(&library.canvas, row(&library, "long.flac"));
    assert!(shows("Björk · Long · Homogenic", "0:00 / 1:00"));
    assert!(offers(&library, "Pause"));
    wait_for(|| shows("Björk · Long · Homogenic", "0:01 / 1:00"));
    activate(&library, "play-pause");
    assert!(offers(&library, "Play"));
    // A file that is played keeps playing while its tags are saved, as that replaces it.
    tag(&long, "Longer");
    refresh(&library);
    wait_for(|| shows("Björk · Longer · Homogenic", "0:01 / 1:00"));
    activate(&library, "play-pause");
    assert!(offers(&library, "Pause"));
    wait_for(|| shows("Björk · Longer · Homogenic", "0:02 / 1:00"));

    // A file that ends stays there to be played again.
    input::click_row(&library.canvas, row(&library, "short.opus"));
    assert!(offers(&library, "Pause"), "a click alone plays nothing");
    input::enter(&library.canvas);
    for _ in 0..2 {
        assert!(shows("short.opus", "0:00"));
        assert!(offers(&library, "Pause"));
        wait_for(|| offers(&library, "Play"));
        activate(&library, "play-pause");
    }

    // Stopped, it starts over, and nothing more is heard of it.
    input::double_click_row(&library.canvas, row(&library, "long.flac"));
    wait_for(|| shows("Björk · Longer · Homogenic", "0:01 / 1:00"));
    activate(&library, "stop");
    assert!(shows("Björk · Longer · Homogenic", "0:00 / 1:00"));
    assert!(offers(&library, "Play"));
    wait_for(|| !enabled(&library, "stop"));
    activate(&library, "play-pause");
    wait_for(|| shows("Björk · Longer · Homogenic", "0:01 / 1:00"));

    // The file is named, as it no longer has the tags in the list.
    fs::write(&broken, b"not audio").unwrap();
    input::double_click_row(&library.canvas, row(&library, "broken.mp3"));
    let reason = "Could not play broken.mp3: it is not a recognized audio or video file";
    wait_for(|| shows(reason, "0:00"));
    assert!(offers(&library, "Play"));

    let by_album = "By album: the songs of an album keep their differences";
    input::double_click_row(&library.canvas, row(&library, "long.flac"));
    let dialog = Dialog::open(&library);
    dialog.choose("Audio");
    assert!(
        dialog
            .check("Off: every file plays at its own level")
            .is_active()
    );
    dialog.check(by_album).set_active(true);
    dialog.finish();
    assert!(offers(&library, "Pause"), "it plays on");
    // The first second can be over by the time the settings close.
    wait_for(|| {
        let time = library.player.time.text();
        library.player.text.text() == "Björk · Longer · Homogenic"
            && time.ends_with(" / 1:00")
            && time != "0:00 / 1:00"
    });
    library.player.volume.set_value(40.0);
    window.close();
    wait_for(|| !window.is_visible());
    let (window, library) = build(app, &paths, None);
    // A window that was never shown does not close either.
    window.present();
    assert_eq!(library.player.level.text(), "40%");
    wait_for(|| enabled(&library, "settings"));
    let dialog = Dialog::open(&library);
    assert!(dialog.check(by_album).is_active());
    dialog.window.close();
    window.close();
}

/// Say that a file is being opened if that takes a while, and only then. Nothing ever comes from the
/// pipe in its place.
#[cfg(unix)]
pub(super) fn slow(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let tone = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.opus");
    let [slow, other] = ["slow.opus", "other.opus"].map(|name| music.join(name));
    for song in [&slow, &other] {
        fs::copy(&tone, song).unwrap();
        fs::write(song.with_extension("lrc"), "[00:00.00]One\n[00:00.05]Two").unwrap();
    }
    let (window, library) = build(app, &paths(dir.path()), Some(music));
    window.present();
    wait_for(|| library.summary.text() == "Music · 2 files");
    wait_for(|| library.state.borrow().is_idle());
    fs::remove_file(&slow).unwrap();
    let made = std::process::Command::new("mkfifo").arg(&slow).status();
    assert!(made.unwrap().success());
    input::double_click_row(&library.canvas, row(&library, "slow.opus"));
    let about = || library.player.about.text();
    let usual = about();
    assert!(usual.ends_with("Opus"), "{usual}");
    wait_for(|| about() == "Opening…");
    assert!(offers(&library, "Pause"));
    let lyrics = &library.player.now_playing.lyrics;
    assert_eq!(
        lyrics.current().as_deref(),
        Some("One"),
        "it is not heard yet"
    );
    // The next one plays all the same.
    input::double_click_row(&library.canvas, row(&library, "other.opus"));
    assert_eq!(about(), usual);
    wait_for(|| offers(&library, "Play"));
    assert_eq!(library.player.text.text(), "other.opus");
    assert_eq!(about(), usual);
    // Let go of what still waits for the pipe.
    drop(fs::OpenOptions::new().write(true).open(slow).unwrap());
    window.close();
}

/// Turn the crossfade on, which it is not at first, and choose for how long it is and whether it is
/// also between the songs of an album. Then hear one song go over into the next.
pub(super) fn crossfade(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let silence = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/playback/silence.flac");
    for name in ["one", "two"] {
        let path = music.join(name).with_extension("flac");
        fs::copy(&silence, &path).unwrap();
        tag(&path, name);
    }
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for(|| library.summary.text() == "Music · 2 files");
    wait_for(|| library.state.borrow().is_idle());
    let bar = &library.player;
    let tip = || bar.crossfade.tooltip_text().unwrap();
    assert!(!bar.crossfade.is_active());
    assert_eq!(tip(), "Crossfade: 5 seconds");
    add(&library, &["one.flac", "two.flac"]);
    input::double_click_row(&bar.playlist.canvas, 0);
    assert_eq!(bar.crosses(), None);
    bar.crossfade.emit_clicked();
    assert!(bar.crossfade.is_active());
    assert_eq!(bar.crosses(), None, "they are on the same album");
    let two = music.join("two.flac");
    let album = Fields::from([(Field::Album, vec!["Post".to_owned()])]);
    tags::write(&two, &album, &Custom::default()).unwrap();
    refresh(&library);
    let seconds = |seconds| Some(Duration::from_secs(seconds));
    wait_for(|| bar.crosses() == seconds(5));
    tag(&two, "two");
    refresh(&library);
    wait_for(|| bar.crosses().is_none());

    let dialog = Dialog::open(&library);
    dialog.choose("Audio");
    let length = dialog.page::<gtk::SpinButton>().remove(0);
    assert_eq!((length.value_as_int(), length.range()), (5, (1.0, 15.0)));
    length.set_value(2.0);
    let albums = "Also between songs that follow each other on an album";
    dialog.check(albums).set_active(true);
    dialog.finish();
    assert_eq!(bar.crosses(), seconds(2));
    assert_eq!(tip(), "Crossfade: 2 seconds");
    // A song that repeats starts over without one.
    activate(&library, "repeat");
    activate(&library, "repeat");
    assert_eq!(bar.crosses(), None);
    activate(&library, "repeat");
    assert_eq!(bar.crosses(), seconds(2));
    activate(&library, "crossfade");
    assert_eq!(bar.crosses(), None);
    activate(&library, "crossfade");

    bar.seek
        .emit_by_name::<bool>("change-value", &[&gtk::ScrollType::Jump, &56.0]);
    let shown = RefCell::new(Vec::new());
    wait_for(|| {
        let time = bar.time.text();
        if shown.borrow().last() != Some(&time) {
            shown.borrow_mut().push(time);
        }
        bar.text.text() == "2/2 · Björk · two · Homogenic"
    });
    let shown = shown.into_inner();
    assert!(shown.contains(&"0:57 / 1:00".into()), "{shown:?}");
    assert!(!shown.contains(&"0:59 / 1:00".into()), "{shown:?}");
    wait_for(|| bar.time.text() == "0:01 / 1:00");
    window.close();
    wait_for(|| !window.is_visible());
    let (window, library) = build(app, &paths, None);
    window.present();
    assert!(library.player.crossfade.is_active());
    window.close();
}

/// Move to another place in a file while it plays and while it is paused, mute the sound, and show
/// the cover, the other fields and the place in the playlist.
pub(super) fn bar(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/playback");
    let plain = music.join("plain.flac");
    fs::copy(fixtures.join("silence.flac"), &plain).unwrap();
    // The app itself does not write lyrics.
    let long = music.join("long.flac");
    fs::copy(&plain, &long).unwrap();
    let mut lyrics = VorbisComments::default();
    lyrics.push("LYRICS".into(), "La la".into());
    lyrics.save_to_path(&long, WriteOptions::new()).unwrap();
    // The pictures come after the first block, which always has the same size.
    let mut bytes = fs::read(&long).unwrap();
    bytes.splice(42..42, picture_block(2, 6));
    fs::write(&long, bytes).unwrap();
    let values = [
        (Field::Title, "Long"),
        (Field::Subtitle, "Part One"),
        (Field::Version, "Demo"),
        (Field::Artist, "Björk"),
        (Field::Album, "Homogenic"),
        (Field::AlbumVersion, "Deluxe"),
        (Field::AlbumArtist, "Björk feat. Kim & Lou"),
        (Field::AlbumArtistSplit, "␟Björk␟ feat. ␟Kim & Lou␟"),
        (Field::ReleaseDate, "1997-09-22"),
        (Field::Genre, "Electronic"),
    ];
    let mut fields = Fields::from(values.map(|(field, value)| (field, vec![value.to_owned()])));
    fields.insert(Field::ReleaseType, vec!["live".into(), "album".into()]);
    tags::write(&long, &fields, &Custom::default()).unwrap();
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music));
    window.present();
    wait_for(|| library.state.borrow().is_idle());
    wait_for(|| library.summary.text() == "Music · 2 files");
    let player = &library.player;
    assert!(!player.seek.is_sensitive() && player.cover.picture().is_none());

    input::double_click_row(&library.canvas, row(&library, "long.flac"));
    assert_eq!(player.text.text(), "Björk · Long · Homogenic (1997)");
    let about = player.about.text();
    assert!(about.starts_with("Electronic · "), "{about}");
    assert!(about.ends_with(" kbit/s · FLAC"), "{about}");
    let size = || {
        player
            .cover
            .picture()
            .map(|picture| (picture.width(), picture.height()))
    };
    wait_for(|| size() == Some((2, 6)));

    now_playing(&library);
    let seek = |to: f64| {
        let step = gtk::ScrollType::Jump;
        player
            .seek
            .emit_by_name::<bool>("change-value", &[&step, &to]);
    };
    let time = |text: &str| player.time.text() == text;
    // On a busy computer, the first second is over by now.
    wait_for(|| player.time.text().ends_with(" / 1:00") && !time("0:00 / 1:00"));
    seek(40.4);
    assert!(time("0:40 / 1:00"));
    wait_for(|| time("0:41 / 1:00"));
    assert!((41.0..42.0).contains(&player.seek.value()));
    activate(&library, "play-pause");
    seek(20.0);
    assert!(time("0:20 / 1:00") && offers(&library, "Play"));
    activate(&library, "play-pause");
    wait_for(|| time("0:21 / 1:00"));

    player.volume.set_value(40.0);
    activate(&library, "mute");
    assert!(player.mute.is_active() && player.heard() == 0.0);
    assert_eq!(player.level.text(), "40%");
    player.volume.set_value(45.0);
    assert!(!player.mute.is_active(), "moving the slider is heard");
    assert!((player.heard() - 45.0).abs() < 0.1);

    drag_the_track(&library);
    listed(&library);

    // A file without a picture takes the one of the file before it away.
    input::click_row(&library.canvas, row(&library, "long.flac"));
    activate(&library, "add-to-playlist");
    input::click_row(&library.canvas, row(&library, "plain.flac"));
    activate(&library, "add-to-playlist");
    let songs = &player.playlist.canvas;
    keys(&window, &library);
    input::double_click_row(songs, 1);
    assert_eq!(player.text.text(), "2/2 · plain.flac");
    wait_for(|| size().is_none());
    let panel = &player.now_playing;
    let fields = panel.fields().into_iter();
    let filled: Vec<_> = fields.filter(|(_, values)| !values.is_empty()).collect();
    assert_eq!(filled, [("Duration", vec!["1:00".to_owned()])]);
    let labels = widgets::<gtk::Label>(&panel.widget).into_iter();
    let empty = labels.filter(|label| label.text() == "(empty)");
    assert_eq!(empty.count(), 7, "the other fields keep their labels");
    assert!(!panel.cover.is_visible() && panel.lyrics.text().is_none());
    input::click_row(songs, 0);
    wait_for(|| command(&library, "remove"));
    wait_for(|| player.text.text() == "1/1 · plain.flac");
    wait_for(|| command(&library, "clear"));
    wait_for(|| player.text.text() == "plain.flac");
    window.close();
    wait_for(|| !window.is_visible());
}

/// The keys without Ctrl, with a playlist of two songs. They are pressed in the window, where those
/// come that the widget with the focus has no use for.
fn keys(window: &gtk::ApplicationWindow, library: &Library) {
    let player = &library.player;
    let none = ModifierType::empty();
    let hold = |key| assert!(press_key(window, key, none));
    let release = |key: Key| {
        for item in window.observe_controllers().snapshot() {
            if let Ok(keys) = item.downcast::<gtk::EventControllerKey>() {
                keys.emit_by_name::<()>("key-released", &[&key, &0u32, &none]);
            }
        }
    };
    let press = |key| {
        hold(key);
        release(key);
    };
    let time = |text: &str| wait_for(|| player.time.text() == text);
    let plays = |text: &str| wait_for(|| player.text.text() == text);
    let (first, second) = ("1/2 · Björk · Long · Homogenic (1997)", "2/2 · plain.flac");
    // The player only goes to another place once it has opened the file.
    let opened = || {
        wait_for(|| player.time.text().ends_with(" / 1:00") && player.time.text() != "0:00 / 1:00");
    };

    input::double_click_row(&player.playlist.canvas, 1);
    opened();
    assert!(offers(library, "Pause"));
    hold(Key::space);
    hold(Key::space);
    assert!(offers(library, "Play"), "holding it does not go on");
    release(Key::space);

    // Quick presses add up, and Caps Lock makes no difference.
    player.seek_to(Duration::from_secs(20));
    press(Key::l);
    press(Key::L);
    time("0:40 / 1:00");
    press(Key::j);
    time("0:30 / 1:00");
    assert!(!press_key(window, Key::l, ModifierType::CONTROL_MASK));
    release(Key::l);

    // A key that is held stays in the song. Pressing it again leads to the next one, if there is one.
    for _ in 0..9 {
        hold(Key::l);
    }
    time("0:50 / 1:00");
    release(Key::l);
    press(Key::l);
    time("0:50 / 1:00");
    assert_eq!(player.text.text(), second);
    // The way back leads to the start first, and then to the song before.
    for _ in 0..9 {
        hold(Key::j);
    }
    release(Key::j);
    time("0:00 / 1:00");
    assert_eq!(player.text.text(), second);
    press(Key::j);
    plays(first);
    opened();
    press(Key::j);
    time("0:00 / 1:00");
    assert_eq!(player.text.text(), first, "nothing comes before it");
    player.seek_to(Duration::from_secs(55));
    press(Key::l);
    plays(second);

    player.volume.set_value(90.0);
    for _ in 0..3 {
        press(Key::i);
    }
    assert_eq!(player.level.text(), "100%");
    activate(library, "mute");
    press(Key::i);
    assert!(!player.mute.is_active() && player.heard() > 99.0);
    press(Key::k);
    assert_eq!(player.level.text(), "95%");
    player.volume.set_value(45.0);
}

/// What a drag of the track that began before does after another song, or at the end.
fn drag_the_track(library: &Library) {
    let player = &library.player;
    let seek = |to: f64| {
        let step = gtk::ScrollType::Jump;
        player
            .seek
            .emit_by_name::<bool>("change-value", &[&step, &to]);
    };
    let time = |text: &str| player.time.text() == text;
    // Another file takes the track from a drag that began before it. Here it is the same one again.
    player.hold();
    seek(50.0);
    assert!(time("0:50 / 1:00"));
    input::double_click_row(&library.canvas, row(library, "long.flac"));
    seek(40.0);
    player.let_go();
    assert!(time("0:00 / 1:00") && player.seek.value() < 1.0);
    seek(30.0);
    assert!(time("0:30 / 1:00"));
    // At its end there is no way back while it is paused.
    activate(library, "play-pause");
    player.receive(player.number(), Event::Ended);
    let place = player.seek.value();
    seek(10.0);
    assert!(!player.seek.is_sensitive() && (player.seek.value() - place).abs() < 0.1);
    input::double_click_row(&library.canvas, row(library, "long.flac"));
    assert!(player.seek.is_sensitive());
    // It goes back to the start if it is stopped in the middle of a drag.
    player.hold();
    seek(24.0);
    assert!(time("0:24 / 1:00"));
    activate(library, "stop");
    assert!(time("0:00 / 1:00") && player.seek.value() < 1.0);
    player.let_go();
    input::double_click_row(&library.canvas, row(library, "long.flac"));
}

/// The mark of the file that is played in the list of files, whose selection is the user's.
fn listed(library: &Library) {
    let canvas = &library.canvas;
    let songs = &library.player.playlist.canvas;
    let mark = |name| {
        let row = row(library, name);
        let mark = canvas.read_grid(|grid| grid.mark(row));
        mark.map(|mark| (mark.kind, mark.highlighted))
    };
    let current = |highlighted| Some((MarkKind::Current, highlighted));
    wait_for(|| mark("long.flac") == current(false));
    assert_eq!(mark("plain.flac"), None);
    input::click_row(canvas, row(library, "long.flac"));
    activate(library, "add-to-playlist");
    input::click_row(canvas, row(library, "plain.flac"));
    wait_for(|| mark("long.flac") == current(true));
    input::double_click_row(songs, 0);
    activate(library, "play-pause");
    assert_eq!(mark("long.flac"), current(true), "it is paused there");
    assert_eq!(selected(library), ["plain.flac"]);
    assert!(input::fills_highlight(canvas));
    // Another list of files has the mark too.
    library.navigation.choose_below(&["My Library"]);
    wait_for(|| library.summary.text().starts_with("My Library"));
    assert_eq!(mark("long.flac"), current(true));
    library.navigation.choose_below(&["My Library", "Music"]);
    wait_for(|| library.summary.text().starts_with("Music"));
    wait_for(|| command(library, "clear"));
    wait_for(|| mark("long.flac") == current(false));
    activate(library, "play-pause");
}

/// The panel about the song, and its links to the files with the same values.
fn now_playing(library: &Library) {
    let panel = &library.player.now_playing;
    let fields = [
        ("Artist", "Björk"),
        ("Title", "Long"),
        ("Album", "Homogenic"),
        ("Album Artist", "Björk feat. Kim & Lou"),
        ("Release Year", "1997"),
        ("Duration", "1:00"),
        ("Genre", "Electronic"),
        ("Release Type", "Album"),
    ];
    let fields = fields.map(|(label, value)| (label, vec![value.to_owned()]));
    assert_eq!(panel.fields(), fields);
    assert_eq!(panel.lyrics.text().unwrap(), "La la");
    assert!(panel.cover.is_visible());
    assert_label(&panel.cover, "Cover of Homogenic");
    let height = panel.cover.measure(gtk::Orientation::Vertical, 300).0;
    assert_eq!(height, 300, "it is higher than wide, and leaves room below");
    // In a wide panel, the cover ends before the middle, so that what is below it stays in view.
    let shown = widgets::<gtk::ScrolledWindow>(&panel.widget)[0].height();
    let height = panel.cover.measure(gtk::Orientation::Vertical, 5000).0;
    assert!(
        height > shown * 2 / 5 && height < shown / 2,
        "{height} of {shown}"
    );
    assert_eq!(tip(panel, "Long").unwrap(), "Long - Part One (Demo)");
    assert_eq!(tip(panel, "Homogenic").unwrap(), "Homogenic (Deluxe)");
    assert_eq!(tip(panel, "Electronic"), None);
    let labels = widgets::<gtk::Label>(&panel.widget);
    let is_link = |label: &gtk::Label| label.label().contains("<a ");
    // The text of a value, and which of its links to follow.
    let link = |value: &str, number: usize| {
        // The name of a field can be the value of another.
        let mut links = labels.iter().filter(|label| is_link(label));
        let label = links.find(|label| label.text() == value).unwrap();
        label.emit_by_name::<bool>("activate-link", &[&format!("navigation:{number}")]);
    };
    let split = labels.iter().find(|label| label.text().contains("feat."));
    let split = split.unwrap().label();
    let names =
        "<a href=\"navigation:0\">Björk</a> feat. <a href=\"navigation:1\">Kim &amp; Lou</a>";
    assert_eq!(split, names, "each name is a link of its own");
    hidden_tags(library);
    library.search.set_text("nothing has this");
    let navigation = &library.panels.get().unwrap().sides[0].pair.paned();
    let navigation = navigation.start_child().unwrap();
    navigation.set_visible(false);
    for (text, number, value) in [
        ("Björk", 0, "Björk"),
        ("Long", 0, "Long"),
        ("Homogenic", 0, "Homogenic"),
        ("Björk feat. Kim & Lou", 1, "Kim & Lou"),
        ("1997", 0, "1997"),
        ("Electronic", 0, "Electronic"),
        ("Album", 0, "Album"),
    ] {
        link(text, number);
        wait_for(|| library.summary.text() == format!("{value} · 1 of 1 file selected"));
        assert_eq!(library.navigation.name(), value);
    }
    assert_eq!(library.search.text(), "", "all files are listed");
    assert!(navigation.is_visible(), "it shows where the value is");
    let clock = labels.iter().find(|label| label.text() == "1:00").unwrap();
    assert!(!is_link(clock), "a length leads nowhere");
    library.navigation.choose_below(&["My Library", "Music"]);
    wait_for(|| library.summary.text() == "Music · 1 of 2 files selected");
}

/// What a value says while the pointer is over it.
fn tip(panel: &NowPlaying, value: &str) -> Option<gtk::glib::GString> {
    let labels = widgets::<gtk::Label>(&panel.widget);
    let label = labels.iter().find(|label| label.text() == value);
    label.unwrap().tooltip_text()
}

/// Tags that are hidden everywhere are hidden here too.
fn hidden_tags(library: &Library) {
    let panel = &library.player.now_playing;
    let song = library.canvas.read_grid(|grid| {
        let files = grid.source::<Files>().unwrap();
        files.song(grid.cursor_record().unwrap())
    });
    let shown = library.custom_tags.current();
    let mut custom = shown.clone();
    let hidden = [
        Field::Genre,
        Field::ReleaseDate,
        Field::Lyrics,
        Field::Subtitle,
    ];
    for field in hidden {
        custom.set_hidden(field, true);
    }
    panel.show(0, &song, &custom, Some(60));
    let fields = panel.fields().into_iter().map(|(label, _)| label);
    let left = [
        "Artist",
        "Title",
        "Album",
        "Album Artist",
        "Duration",
        "Release Type",
    ];
    assert_eq!(fields.collect::<Vec<_>>(), left);
    assert_eq!(panel.lyrics.text(), None);
    assert_eq!(tip(panel, "Long").unwrap(), "Long (Demo)");
    same_rows(panel);
    custom.set_hidden(Field::Album, true);
    panel.show(0, &song, &custom, Some(60));
    assert_label(&panel.cover, "Cover");
    panel.show(0, &song, &shown, Some(0));
    let duration = ("Duration", vec!["0:00".to_owned()]);
    assert!(panel.fields().contains(&duration), "it is very short");
    panel.show(0, &song, &shown, None);
    assert!(!panel.fields().iter().any(|(label, _)| *label == "Duration"));
    panel.show(0, &song, &shown, Some(60));
}

/// Fields beside each other stay on the same line below a value that takes several. The main loop
/// does not run here, as the player would show the song again.
fn same_rows(panel: &NowPlaying) {
    let labels = widgets::<gtk::Label>(&panel.widget);
    let find = |text: &str| labels.iter().find(|label| label.text() == text).unwrap();
    let details = find("Title").parent().unwrap().parent().unwrap();
    let tops = || {
        let height = details.measure(gtk::Orientation::Vertical, 300).0;
        details.size_allocate(&gtk::Allocation::new(0, 0, 300, height), -1);
        ["Title", "Release Type"].map(|text| find(text).compute_bounds(&details).unwrap().y())
    };
    let before = tops();
    find("Björk").set_text("Björk\nBjörk");
    let [title, release_type] = tops();
    assert!(title > before[0]);
    assert!((title - release_type).abs() < 1.0);
}

/// A block of a FLAC file with a front cover of this size.
pub(super) fn picture_block(width: i32, height: i32) -> Vec<u8> {
    let png = picture_png(width, height);
    let number = |number: usize| u32::try_from(number).unwrap().to_be_bytes();
    let mut body = number(3).to_vec();
    body.extend(number(9));
    body.extend(b"image/png");
    // No description, and the size and the colors of the picture, which nothing reads.
    body.extend([0; 20]);
    body.extend(number(png.len()));
    body.extend_from_slice(&png);
    let mut block = number(body.len()).to_vec();
    block[0] = 6;
    block.extend(body);
    block
}

pub(super) fn picture_png(width: i32, height: i32) -> gtk::glib::Bytes {
    let pixels =
        gtk::glib::Bytes::from_owned(vec![200; usize::try_from(width * height * 4).unwrap()]);
    let format = gtk::gdk::MemoryFormat::R8g8b8a8;
    let stride = usize::try_from(width * 4).unwrap();
    let picture = gtk::gdk::MemoryTexture::new(width, height, format, &pixels, stride);
    picture.save_to_png_bytes()
}

/// Give a file a title, and the same artist and album as the others.
pub(super) fn tag(path: &Path, title: &str) {
    let values = [
        (Field::Title, title),
        (Field::Artist, "Björk"),
        (Field::Album, "Homogenic"),
    ];
    let fields = values.map(|(field, value)| (field, vec![value.to_owned()]));
    tags::write(path, &Fields::from(fields), &Custom::default()).unwrap();
}

/// Whether the button of the player offers this.
pub(super) fn offers(library: &Library, what: &str) -> bool {
    let tip = library.player.button.tooltip_text().unwrap();
    tip == format!("{what} (Ctrl+P)")
}
