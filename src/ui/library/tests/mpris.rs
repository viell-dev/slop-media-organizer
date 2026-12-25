//! The player as the desktop sees and controls it. Needs a session bus, but nothing on it.

use std::{cell::RefCell, collections::HashMap, fs, path::Path, rc::Rc};

use gtk::{
    gio,
    glib::{self, variant::ObjectPath},
    prelude::*,
};
use slop_media_organizer::tags::{Custom, Field, Location, NativeKey};

use super::{
    super::super::APP_ID, Library, activate, build, input, paths, play::offers, play::tag, row,
    wait_for,
};

const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

type Metadata = HashMap<String, glib::Variant>;

/// What a desktop knows of the player. It follows the announced changes.
struct Desktop(gio::DBusProxy);

impl Desktop {
    fn connect(app: &gtk::Application) -> Self {
        let bus = app.dbus_connection();
        let bus = bus.expect("a session bus, such as that of dbus-run-session");
        let proxy = Rc::new(RefCell::new(None));
        let connected = Rc::clone(&proxy);
        gio::DBusProxy::new(
            &bus,
            gio::DBusProxyFlags::DO_NOT_AUTO_START,
            None,
            Some(&format!("org.mpris.MediaPlayer2.{APP_ID}")),
            "/org/mpris/MediaPlayer2",
            PLAYER,
            gio::Cancellable::NONE,
            move |result| {
                connected.replace(Some(result.unwrap()));
            },
        );
        wait_for(|| proxy.borrow().is_some());
        Self(proxy.take().unwrap())
    }

    fn knows<T: glib::variant::FromVariant + PartialEq>(&self, name: &str, value: &T) -> bool {
        let known = self.0.cached_property(name);
        known.is_some_and(|known| known.get::<T>().as_ref() == Some(value))
    }

    fn status(&self, status: &str) -> bool {
        self.knows("PlaybackStatus", &status.to_owned())
    }

    /// Whether the previous and the next button and those to play and pause can be used.
    fn offers(&self, values: [bool; 4]) -> bool {
        let names = ["CanGoPrevious", "CanGoNext", "CanPlay", "CanPause"];
        names
            .iter()
            .zip(&values)
            .all(|(name, value)| self.knows(name, value))
    }

    fn metadata(&self) -> Metadata {
        let known = self.0.cached_property("Metadata").unwrap();
        known.get().unwrap()
    }

    fn title(&self) -> Option<String> {
        self.metadata().get("xesam:title")?.get()
    }

    /// Call a method and wait for the answer.
    fn call(&self, method: &str, parameters: Option<&glib::Variant>) -> Result<glib::Variant, ()> {
        let result = Rc::new(RefCell::new(None));
        let answered = Rc::clone(&result);
        self.0.call(
            method,
            parameters,
            gio::DBusCallFlags::NO_AUTO_START,
            1000,
            gio::Cancellable::NONE,
            move |result| {
                answered.replace(Some(result.map_err(drop)));
            },
        );
        wait_for(|| result.borrow().is_some());
        result.take().unwrap()
    }

    fn press(&self, button: &str) {
        self.call(button, None).unwrap();
    }

    fn set(&self, name: &str, value: &impl ToVariant) -> Result<(), ()> {
        let property = (PLAYER, name, value.to_variant()).to_variant();
        let method = "org.freedesktop.DBus.Properties.Set";
        self.call(method, Some(&property)).map(drop)
    }

    /// The seconds the player says it has played.
    fn position(&self) -> i64 {
        let property = (PLAYER, "Position").to_variant();
        let method = "org.freedesktop.DBus.Properties.Get";
        let (position,) = self.call(method, Some(&property)).unwrap().get().unwrap();
        glib::Variant::get::<i64>(&position).unwrap() / 1_000_000
    }
}

/// Play files with the buttons of the desktop, follow what it shows of them and of the player,
/// and change how it plays. Then close the window, which takes the player away.
pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for name in ["a", "b", "ü c"] {
        let path = music.join(name).with_extension("flac");
        fs::copy(fixtures.join("../playback/silence.flac"), &path).unwrap();
        tag(&path, name);
    }
    let bare = music.join("bare.flac");
    fs::copy(fixtures.join("../playback/silence.flac"), bare).unwrap();
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for(|| library.summary.text() == "Music · 4 files");
    wait_for(|| library.state.borrow().pending.is_empty());

    assert!(library.mpris.borrow().is_some(), "only one window is open");
    let desktop = Desktop::connect(app);
    assert!(desktop.status("Stopped"));
    assert!(desktop.offers([false; 4]));
    assert!(desktop.metadata().is_empty());
    desktop.press("PlayPause");
    desktop.press("Next");
    assert!(desktop.status("Stopped"), "there is nothing to play");

    play(&desktop, &library, &music);
    swap_keys(&desktop, &library);
    change_how(&desktop, &library);

    // A file without tags has its name.
    input::double_click_row(&library.canvas, row(&library, "bare.flac"));
    wait_for(|| desktop.title().as_deref() == Some("bare.flac"));
    assert!(!desktop.metadata().contains_key("xesam:artist"));

    assert!(desktop.0.name_owner().is_some());
    desktop.press("Next");
    desktop.press("Next");
    let place = library.player.playlist.current();
    assert!(place.is_some());
    window.close();
    wait_for(|| desktop.0.name_owner().is_none());
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| desktop.0.name_owner().is_some());
    wait_for(|| library.player.playlist.current() == place);
    desktop.press("Stop");
    let current = library.player.playlist.current();
    assert_eq!(current, place, "nothing was played that could be stopped");
    window.close();
}

fn play(desktop: &Desktop, library: &Library, music: &Path) {
    input::click_row(&library.canvas, row(library, "a.flac"));
    library.add_to_playlist(false);
    input::click_row(&library.canvas, row(library, "ü c.flac"));
    library.add_to_playlist(false);
    wait_for(|| desktop.offers([false, true, true, true]));
    desktop.press("Play");
    wait_for(|| desktop.status("Playing") && desktop.title().as_deref() == Some("a"));
    desktop.press("Play");
    assert!(offers(library, "Pause"), "it plays already");
    wait_for(|| desktop.position() == 1);
    desktop.press("Pause");
    wait_for(|| desktop.status("Paused"));
    desktop.press("Pause");
    assert!(offers(library, "Play"), "it is paused already");
    desktop.press("PlayPause");
    wait_for(|| desktop.status("Playing"));

    desktop.press("Next");
    wait_for(|| desktop.offers([true, false, true, true]));
    let shown = desktop.metadata();
    let text = |name: &str| shown[name].get::<String>().unwrap();
    assert_eq!(text("xesam:title"), "ü c");
    assert_eq!(text("xesam:album"), "Homogenic");
    let artists = shown["xesam:artist"].get::<Vec<String>>().unwrap();
    assert_eq!(artists, ["Björk"]);
    let url = text("xesam:url");
    assert!(url.starts_with("file:///") && url.ends_with("/%C3%BC%20c.flac"));
    let path = gio::File::for_uri(&url).path().unwrap();
    assert_eq!(path, music.join("ü c.flac"));
    assert_eq!(shown["mpris:length"].get::<i64>(), Some(60_000_000));
    let first = shown["mpris:trackid"].get::<ObjectPath>().unwrap();
    desktop.press("Previous");
    wait_for(|| desktop.title().as_deref() == Some("a"));
    desktop.press("Next");
    wait_for(|| desktop.title().as_deref() == Some("ü c"));
    let second = desktop.metadata()["mpris:trackid"].get::<ObjectPath>();
    assert_ne!(second, Some(first), "it was started again");

    // Moving within a file is not offered, and does nothing.
    assert!(desktop.knows("CanSeek", &false));
    desktop
        .call("Seek", Some(&(30_000_000_i64,).to_variant()))
        .unwrap();
    desktop.press("Stop");
    wait_for(|| desktop.status("Stopped"));
    assert!(offers(library, "Play"));
}

/// The desktop shows a song with the keys chosen for its tags.
fn swap_keys(desktop: &Desktop, library: &Library) {
    let mut swapped = Custom::default();
    for (field, key) in [(Field::Title, "ALBUM"), (Field::Album, "TITLE")] {
        swapped.choose(field, Some(vec![NativeKey::new(Location::Vorbis, key)]));
    }
    library.custom_tags.replace(&swapped).unwrap();
    wait_for(|| desktop.title().as_deref() == Some("Homogenic"));
    let album = desktop.metadata()["xesam:album"].get::<String>();
    assert_eq!(album.as_deref(), Some("ü c"));
    library.custom_tags.replace(&Custom::default()).unwrap();
    wait_for(|| desktop.title().as_deref() == Some("ü c"));
}

fn change_how(desktop: &Desktop, library: &Library) {
    for (status, label) in [
        ("Track", "Repeat: this song (Ctrl+L)"),
        ("Playlist", "Repeat: the playlist (Ctrl+L)"),
        ("None", "Repeat: off (Ctrl+L)"),
    ] {
        desktop.set("LoopStatus", &status).unwrap();
        assert_eq!(library.player.repeat.tooltip_text().unwrap(), label);
        wait_for(|| desktop.knows("LoopStatus", &status.to_owned()));
    }
    assert!(desktop.set("LoopStatus", &"Sometimes").is_err());

    for shuffled in [true, true, false] {
        desktop.set("Shuffle", &shuffled).unwrap();
        assert_eq!(library.player.shuffle.is_active(), shuffled);
        wait_for(|| desktop.knows("Shuffle", &shuffled));
    }

    for (volume, level) in [(0.25, "25%"), (-1.0, "0%"), (7.0, "100%")] {
        desktop.set("Volume", &volume).unwrap();
        assert_eq!(library.player.level.text(), level);
    }
    activate(library, "mute");
    wait_for(|| desktop.knows("Volume", &0.0));
    desktop.set("Volume", &1.0).unwrap();
    assert!(
        !library.player.mute.is_active(),
        "the slider was there already"
    );
    wait_for(|| desktop.knows("Volume", &1.0));
    assert!(desktop.set("Volume", &f64::NAN).is_err());
    library.player.volume.set_value(40.0);
    wait_for(|| desktop.knows("Volume", &0.4));
}
