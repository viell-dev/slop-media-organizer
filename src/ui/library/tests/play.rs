//! Playing files from the list, with the sound going nowhere.

use std::{fs, path::Path};

use gtk::prelude::*;
use slop_media_organizer::tags::{self, Custom, Field, Fields};

use super::{
    Library, activate, build, enabled, input, paths, refresh, row, settings::Dialog, wait_for,
};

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
    wait_for(|| library.state.borrow().pending.is_empty());
    assert!(!enabled(&library, "play-pause"), "nothing was played yet");
    assert_eq!(app.accels_for_action("win.play-pause"), ["<Control>p"]);
    let shows = |text: &str, time: &str| {
        library.player.text.text() == text && library.player.time.text() == time
    };
    assert!(shows("Double-click a file to play it", ""));

    input::double_click_row(&library.canvas, row(&library, "long.flac"));
    assert!(shows("Long · Björk · Homogenic", "0:00 / 1:00"));
    assert!(offers(&library, "Pause"));
    wait_for(|| shows("Long · Björk · Homogenic", "0:01 / 1:00"));
    activate(&library, "play-pause");
    assert!(offers(&library, "Play"));
    // A file that is played keeps playing while its tags are saved, as that replaces it.
    tag(&long, "Longer");
    refresh(&library);
    wait_for(|| shows("Longer · Björk · Homogenic", "0:01 / 1:00"));
    activate(&library, "play-pause");
    assert!(offers(&library, "Pause"));
    wait_for(|| shows("Longer · Björk · Homogenic", "0:02 / 1:00"));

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
    wait_for(|| shows("Longer · Björk · Homogenic", "0:01 / 1:00"));
    activate(&library, "stop");
    assert!(shows("Longer · Björk · Homogenic", "0:00 / 1:00"));
    assert!(offers(&library, "Play"));
    wait_for(|| !enabled(&library, "stop"));
    activate(&library, "play-pause");
    wait_for(|| shows("Longer · Björk · Homogenic", "0:01 / 1:00"));

    // The file is named, as it no longer has the tags in the list.
    fs::write(&broken, b"not audio").unwrap();
    input::double_click_row(&library.canvas, row(&library, "broken.mp3"));
    let reason = "Could not play broken.mp3: it is not a recognized audio file";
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
    wait_for(|| shows("Longer · Björk · Homogenic", "0:01 / 1:00"));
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
