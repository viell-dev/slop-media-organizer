//! The player as the desktop sees and controls it. Needs a session bus, but nothing on it.

use std::{
    cell::RefCell,
    collections::HashMap,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    rc::Rc,
};

use gtk::{
    gdk, gio,
    glib::{self, variant::ObjectPath},
    prelude::*,
};
use media_organizer::tags::{Custom, Field, Location, NativeKey, Use};

use super::{
    super::super::APP_ID,
    At, Library, activate, build, input, paths,
    play::{offers, picture_block, picture_png, tag},
    refresh, row, wait_for,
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

    /// The position read from the player, in microseconds.
    fn position(&self) -> i64 {
        let property = (PLAYER, "Position").to_variant();
        let method = "org.freedesktop.DBus.Properties.Get";
        let (position,) = self.call(method, Some(&property)).unwrap().get().unwrap();
        glib::Variant::get::<i64>(&position).unwrap()
    }

    fn seek(&self, offset: i64) {
        self.call("Seek", Some(&(offset,).to_variant())).unwrap();
    }

    fn set_position(&self, track: &ObjectPath, position: i64) {
        self.call("SetPosition", Some(&(track, position).to_variant()))
            .unwrap();
    }

    fn track(&self) -> ObjectPath {
        self.metadata()["mpris:trackid"].get().unwrap()
    }

    fn art(&self) -> Option<String> {
        self.metadata().get("mpris:artUrl")?.get()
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
        if name != "b" {
            let width = if name == "a" { 3 } else { 5 };
            let mut bytes = fs::read(&path).unwrap();
            bytes.splice(42..42, picture_block(width, 2));
            fs::write(&path, bytes).unwrap();
        }
    }
    let bare = music.join("bare.flac");
    fs::copy(fixtures.join("../playback/silence.flac"), bare).unwrap();
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for(|| library.summary.text() == "Music · 4 files");
    wait_for(|| library.state.borrow().is_idle());

    assert!(
        library.desktop.borrow().is_some(),
        "only one window is open"
    );
    let desktop = Desktop::connect(app);
    assert!(desktop.status("Stopped"));
    assert!(desktop.offers([false; 4]));
    assert!(desktop.metadata().is_empty());
    assert!(desktop.knows("CanSeek", &false));
    desktop.press("PlayPause");
    desktop.press("Next");
    assert!(desktop.status("Stopped"), "there is nothing to play");

    let first = play(&desktop, &library, &music);
    seek(&desktop, &library, &first);
    change_how(&desktop, &library);
    artwork(&desktop, &library, &music);
    recording(&desktop, &library, &music);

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

/// The desktop and the window follow the song, with one track and clock for the whole file.
fn recording(desktop: &Desktop, library: &Library, music: &Path) {
    let sheet = "FILE \"a.flac\" WAVE\n\
        TRACK 01 AUDIO\n TITLE \"Harbor\"\n PERFORMER \"Ada\"\n INDEX 01 00:02:00\n\
        TRACK 02 AUDIO\n TITLE \"Tide\"\n INDEX 01 00:30:00\n";
    fs::write(music.join("a.cue"), sheet).unwrap();
    fs::write(music.join("a.lrc"), "[00:00.00]Intro").unwrap();
    refresh(library);
    input::double_click_row(&library.canvas, row(library, "a.flac"));
    let player = &library.player;
    let panel = &player.now_playing;
    wait_for(|| panel.lyrics.source().is_some() && desktop.knows("CanSeek", &true));
    let track = desktop.track();
    let art = cover(desktop, 3);
    wait_for(|| desktop.title().as_deref() == Some("Harbor"));
    assert_eq!(player.text.text(), "Ada · Harbor · Homogenic");
    assert!(panel.fields().contains(&("Duration", vec!["0:28".into()])));
    assert!(panel.lyrics.text().is_none());
    assert_eq!(
        player.favorite.tooltip_text().as_deref(),
        Some("Favorite for the whole file")
    );
    assert_eq!(
        player.stars.tooltip_text().as_deref(),
        Some("Rating of the whole file · Not rated")
    );
    assert_eq!(
        desktop.metadata()["xesam:artist"]
            .get::<Vec<String>>()
            .unwrap(),
        ["Ada"]
    );
    assert_eq!(
        desktop.metadata()["mpris:length"].get::<i64>(),
        Some(60_000_000)
    );
    assert_eq!(cover(desktop, 3), art);
    desktop.press("Pause");
    desktop.set_position(&track, 30_000_000);
    wait_for(|| desktop.title().as_deref() == Some("Tide"));
    assert_eq!(player.text.text(), "Björk · Tide · Homogenic");
    assert_eq!(player.time.text(), "0:30 / 1:00");
    assert!(panel.fields().contains(&("Title", vec!["Tide".into()])));
    assert!(player.played.borrow().as_ref().unwrap().song.is_file());
    desktop.set_position(&track, 0);
    wait_for(|| desktop.title().as_deref() == Some("a") && panel.lyrics.text().is_some());
    assert_eq!(desktop.track(), track);
    assert_eq!(player.favorite.tooltip_text().as_deref(), Some("Favorite"));
    assert_eq!(player.stars.tooltip_text().as_deref(), Some("Not rated"));
    desktop.press("Stop");
}

fn play(desktop: &Desktop, library: &Library, music: &Path) -> ObjectPath {
    input::click_row(&library.canvas, row(library, "a.flac"));
    library.add_to_playlist(library.selected_songs(false), At::End);
    input::click_row(&library.canvas, row(library, "ü c.flac"));
    library.add_to_playlist(library.selected_songs(false), At::End);
    wait_for(|| desktop.offers([false, true, true, true]));
    desktop.press("Play");
    wait_for(|| desktop.status("Playing") && desktop.title().as_deref() == Some("a"));
    desktop.press("Play");
    assert!(offers(library, "Pause"), "it plays already");
    wait_for(|| desktop.position() / 1_000_000 == 1);
    let art = cover(desktop, 3);
    desktop.press("Pause");
    wait_for(|| desktop.status("Paused"));
    desktop.press("Pause");
    assert!(offers(library, "Play"), "it is paused already");
    desktop.press("PlayPause");
    wait_for(|| desktop.status("Playing"));

    desktop.press("Next");
    wait_for(|| desktop.offers([true, false, true, true]));
    let next = cover(desktop, 5);
    assert_ne!(next, art);
    wait_for(|| !art.exists());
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
    let first = desktop.track();
    desktop.press("Previous");
    wait_for(|| desktop.title().as_deref() == Some("a"));
    desktop.press("Next");
    wait_for(|| desktop.title().as_deref() == Some("ü c"));
    assert_ne!(desktop.track(), first, "it was started again");
    first
}

fn seek(desktop: &Desktop, library: &Library, old: &ObjectPath) {
    let signals = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&signals);
    let bus = desktop.0.connection();
    let owner = desktop.0.name_owner().unwrap();
    let object = desktop.0.object_path();
    let _seeked = bus.subscribe_to_signal(
        Some(&owner),
        Some(PLAYER),
        Some("Seeked"),
        Some(&object),
        None,
        gio::DBusSignalFlags::NONE,
        move |signal| {
            if let Some((position,)) = signal.parameters.get::<(i64,)>() {
                recorded.borrow_mut().push(position);
            }
        },
    );
    let signaled_position = Rc::new(std::cell::Cell::new(false));
    let signaled = Rc::clone(&signaled_position);
    let _properties = bus.subscribe_to_signal(
        Some(&owner),
        Some("org.freedesktop.DBus.Properties"),
        Some("PropertiesChanged"),
        Some(&object),
        Some(PLAYER),
        gio::DBusSignalFlags::NONE,
        move |signal| {
            if let Some((_, changed, invalidated)) =
                signal.parameters.get::<(String, Metadata, Vec<String>)>()
                && (changed.contains_key("Position")
                    || invalidated.iter().any(|key| key == "Position"))
            {
                signaled.set(true);
            }
        },
    );
    wait_for(|| desktop.knows("CanSeek", &true));
    wait_for(|| desktop.position() >= 1_000_000);
    assert!(signals.borrow().is_empty(), "ordinary playback sent Seeked");
    desktop.press("Pause");
    wait_for(|| desktop.status("Paused"));

    let jump = |position| {
        wait_for(|| !signals.borrow().is_empty());
        assert_eq!(*signals.borrow(), [position]);
        assert_eq!(desktop.position(), position);
        signals.borrow_mut().clear();
    };
    let track = desktop.track();
    desktop.set_position(&track, 12_500_000);
    jump(12_500_000);
    desktop.seek(2_250_000);
    jump(14_750_000);
    desktop.seek(i64::MIN);
    jump(0);

    let scale = &library.player.seek;
    library.player.hold();
    scale.emit_by_name::<bool>("change-value", &[&gtk::ScrollType::Jump, &30.0_f64]);
    assert_eq!(desktop.position(), 0, "a drag previews the position");
    library.player.let_go();
    jump(30_000_000);
    // This is the scale action that its arrow key bindings invoke.
    scale.emit_by_name::<()>("move-slider", &[&gtk::ScrollType::StepForward]);
    jump(35_000_000);

    desktop.set_position(old, 3_000_000);
    desktop.set_position(&track, -1);
    desktop.set_position(&track, 60_000_001);
    desktop.set_position(
        &ObjectPath::try_from("/org/mpris/MediaPlayer2/TrackList/NoTrack").unwrap(),
        0,
    );
    // A valid request also serves as a barrier behind all the ignored calls.
    desktop.seek(1_000_000);
    jump(36_000_000);
    desktop.press("Previous");
    wait_for(|| desktop.title().as_deref() == Some("a") && desktop.knows("CanSeek", &true));
    desktop.seek(i64::MAX);
    wait_for(|| desktop.title().as_deref() == Some("ü c"));
    assert!(
        signals.borrow().is_empty(),
        "Next does not signal a jump within a file"
    );
    desktop.press("Pause");
    wait_for(|| desktop.status("Paused") && desktop.knows("CanSeek", &true));
    desktop.set_position(&desktop.track(), 60_000_000);
    jump(60_000_000);
    desktop.press("Stop");
    wait_for(|| desktop.status("Stopped") && desktop.knows("CanSeek", &false));
    desktop.seek(20_000_000);
    desktop.set_position(&desktop.track(), 12_000_000);
    assert_eq!(desktop.position(), 0);
    assert!(signals.borrow().is_empty());
    assert!(offers(library, "Play"));
    assert!(
        !signaled_position.get(),
        "Position was announced as a property change"
    );
}

fn cover(desktop: &Desktop, width: i32) -> PathBuf {
    let find = || {
        let path = gio::File::for_uri(&desktop.art()?).path()?;
        let image = gdk::Texture::from_filename(&path).ok()?;
        (image.width() == width).then_some(path)
    };
    wait_for(|| find().is_some());
    let path = find().unwrap();
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
    assert_eq!(
        fs::metadata(path.parent().unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o077,
        0
    );
    path
}

fn artwork(desktop: &Desktop, library: &Library, music: &Path) {
    input::double_click_row(&library.canvas, row(library, "ü c.flac"));
    let embedded = cover(desktop, 5);
    let uri = desktop.art();
    swap_keys(desktop, library);
    assert_eq!(desktop.art(), uri, "unrelated metadata keeps the URI");
    tag(&music.join("ü c.flac"), "New title");
    refresh(library);
    wait_for(|| desktop.title().as_deref() == Some("New title"));
    assert_eq!(cover(desktop, 5), embedded);
    assert_eq!(desktop.art(), uri, "rereading the same cover keeps the URI");

    let folder_cover = music.join("Cover.PNG");
    fs::write(&folder_cover, picture_png(7, 2)).unwrap();
    input::double_click_row(&library.canvas, row(library, "bare.flac"));
    let folder = cover(desktop, 7);
    assert_ne!(folder, embedded);
    wait_for(|| !embedded.exists());
    assert!(!desktop.metadata().contains_key("xesam:artist"));
    assert_eq!(desktop.title().as_deref(), Some("bare.flac"));

    // A sidecar can change while retaining its name.
    fs::write(&folder_cover, picture_png(9, 2)).unwrap();
    input::double_click_row(&library.canvas, row(library, "bare.flac"));
    let replaced = cover(desktop, 9);
    assert_ne!(replaced, folder);
    wait_for(|| !folder.exists());
    fs::remove_file(folder_cover).unwrap();

    // Start the covered song and then call Next before GTK can consume either artwork result.
    input::double_click_row(&library.canvas, row(library, "a.flac"));
    input::click_row(&library.canvas, row(library, "b.flac"));
    library.add_to_playlist(library.selected_songs(false), At::End);
    library.player.next();
    library.player.next();
    library.player.next();
    wait_for(|| desktop.title().as_deref() == Some("b") && desktop.art().is_none());
    wait_for(|| library.player.cover.picture().is_none() && !replaced.exists());
    input::double_click_row(&library.canvas, row(library, "a.flac"));
    library.player.stop();
    wait_for(|| desktop.status("Stopped"));
    assert!(desktop.art().is_none());
    assert_eq!(desktop.title().as_deref(), Some("a"));
}

/// The desktop shows a song with the keys chosen for its tags.
fn swap_keys(desktop: &Desktop, library: &Library) {
    let mut swapped = Custom::default();
    let [title, album] = ["TITLE", "ALBUM"].map(|key| NativeKey::new(Location::Vorbis, key));
    for (field, own, other) in [
        (Field::Title, &title, &album),
        (Field::Album, &album, &title),
    ] {
        let own = own.clone().with(Use::Ignore);
        swapped.choose(field, Some(vec![other.clone(), own]));
    }
    library.custom_tags.replace(&swapped).unwrap();
    wait_for(|| desktop.title().as_deref() == Some("Homogenic"));
    let album = desktop.metadata()["xesam:album"].get::<String>();
    assert_eq!(album.as_deref(), Some("ü c"));
    library.custom_tags.replace(&Custom::default()).unwrap();
    wait_for(|| desktop.title().as_deref() == Some("ü c"));
}

fn change_how(desktop: &Desktop, library: &Library) {
    for name in ["Rate", "MinimumRate", "MaximumRate"] {
        assert!(desktop.knows(name, &1.0));
    }
    for (status, label) in [
        ("Track", "Repeat: this file (Ctrl+L)"),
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
