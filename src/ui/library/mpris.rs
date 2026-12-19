//! What the desktop sees and controls of the player, such as with media keys and in its panel:
//! the [MPRIS](https://specifications.freedesktop.org/mpris-spec/latest/) D-Bus interface.
//!
//! Its commands go through the actions of the window, so that they do only what the window offers.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};

use gtk::{
    gio,
    glib::{self, variant::ObjectPath},
    prelude::*,
};
use slop_media_organizer::{
    folder::SEPARATOR,
    library::Playlist,
    tags::{Custom, Field},
};

use super::{
    super::{APP_ID, editor::APP_NAME},
    navigation::printable,
    player::{FULL, Played, PlayerBar, Repeat, State},
};

const OBJECT: &str = "/org/mpris/MediaPlayer2";
const APP: &str = "org.mpris.MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

/// The properties and methods of the specification. Those for the speed can only be read, as there
/// is only one.
const INTERFACES: &str = r#"
<node>
  <interface name="org.mpris.MediaPlayer2">
    <method name="Raise"/>
    <method name="Quit"/>
    <property name="CanQuit" type="b" access="read"/>
    <property name="CanRaise" type="b" access="read"/>
    <property name="HasTrackList" type="b" access="read"/>
    <property name="Identity" type="s" access="read"/>
    <property name="DesktopEntry" type="s" access="read"/>
    <property name="SupportedUriSchemes" type="as" access="read"/>
    <property name="SupportedMimeTypes" type="as" access="read"/>
  </interface>
  <interface name="org.mpris.MediaPlayer2.Player">
    <method name="Next"/>
    <method name="Previous"/>
    <method name="Pause"/>
    <method name="PlayPause"/>
    <method name="Stop"/>
    <method name="Play"/>
    <method name="Seek"><arg name="Offset" type="x" direction="in"/></method>
    <method name="SetPosition">
      <arg name="TrackId" type="o" direction="in"/>
      <arg name="Position" type="x" direction="in"/>
    </method>
    <method name="OpenUri"><arg name="Uri" type="s" direction="in"/></method>
    <signal name="Seeked"><arg name="Position" type="x"/></signal>
    <property name="PlaybackStatus" type="s" access="read"/>
    <property name="LoopStatus" type="s" access="readwrite"/>
    <property name="Rate" type="d" access="read"/>
    <property name="Shuffle" type="b" access="readwrite"/>
    <property name="Metadata" type="a{sv}" access="read"/>
    <property name="Volume" type="d" access="readwrite"/>
    <property name="Position" type="x" access="read">
      <annotation name="org.freedesktop.DBus.Property.EmitsChangedSignal" value="false"/>
    </property>
    <property name="MinimumRate" type="d" access="read"/>
    <property name="MaximumRate" type="d" access="read"/>
    <property name="CanGoNext" type="b" access="read"/>
    <property name="CanGoPrevious" type="b" access="read"/>
    <property name="CanPlay" type="b" access="read"/>
    <property name="CanPause" type="b" access="read"/>
    <property name="CanSeek" type="b" access="read"/>
    <property name="CanControl" type="b" access="read"/>
  </interface>
</node>"#;

/// The properties that the desktop is told about when they change.
const ANNOUNCED: [&str; 9] = [
    "PlaybackStatus",
    "LoopStatus",
    "Shuffle",
    "Metadata",
    "Volume",
    "CanGoNext",
    "CanGoPrevious",
    "CanPlay",
    "CanPause",
];

/// The player on the session bus, until this is dropped.
pub(super) struct Mpris {
    connection: gio::DBusConnection,
    objects: Vec<gio::RegistrationId>,
    name: Option<gio::OwnerId>,
    player: Rc<PlayerBar>,
    /// The values of [`ANNOUNCED`] that the desktop knows.
    known: RefCell<[glib::Variant; ANNOUNCED.len()]>,
    scheduled: Cell<bool>,
}

impl Mpris {
    /// Offer the player of a window on the session bus, if there is one.
    pub(super) fn offer(
        window: &gtk::ApplicationWindow,
        player: &Rc<PlayerBar>,
    ) -> Option<Rc<Self>> {
        let connection = window.application()?.dbus_connection()?;
        let mpris = Self::new(connection, window, player).inspect_err(|error| {
            eprintln!("The desktop cannot control the player: {error}");
        });
        let mpris = Rc::new(mpris.ok()?);
        let weak = Rc::downgrade(&mpris);
        let changed = move || {
            if let Some(mpris) = weak.upgrade() {
                mpris.changed();
            }
        };
        // Whether there is a previous and a next song depends on the playlist.
        player.playlist.canvas.connect_grid_changed(changed.clone());
        player.connect_changed(changed);
        Some(mpris)
    }

    fn new(
        connection: gio::DBusConnection,
        window: &gtk::ApplicationWindow,
        player: &Rc<PlayerBar>,
    ) -> Result<Self, glib::Error> {
        let mut mpris = Self {
            connection,
            objects: Vec::new(),
            name: None,
            player: Rc::clone(player),
            known: RefCell::new(ANNOUNCED.map(|name| property(player, name))),
            scheduled: Cell::default(),
        };
        let interfaces = gio::DBusNodeInfo::for_xml(INTERFACES)?;
        let interface = |name| {
            let found = interfaces.lookup_interface(name);
            found.expect("the interface is among those above")
        };

        let shown = window.downgrade();
        let app = mpris
            .connection
            .register_object(OBJECT, &interface(APP))
            .method_call(move |_, _, _, _, method, _, invocation| {
                if method == "Raise"
                    && let Some(window) = shown.upgrade()
                {
                    window.present();
                }
                invocation.return_value(None);
            })
            .property(|_, _, _, _, name| app_property(name))
            .build()?;
        mpris.objects.push(app);

        let controls = Controls {
            window: window.downgrade(),
            player: Rc::clone(player),
        };
        let called = controls.clone();
        let read = Rc::clone(player);
        let player = mpris
            .connection
            .register_object(OBJECT, &interface(PLAYER))
            .method_call(move |_, _, _, _, method, _, invocation| {
                called.call(method);
                invocation.return_value(None);
            })
            .property(move |_, _, _, _, name| property(&read, name))
            .set_property(move |_, _, _, _, name, value| controls.set(name, &value).is_some())
            .build()?;
        mpris.objects.push(player);

        mpris.name = Some(gio::bus_own_name_on_connection(
            &mpris.connection,
            &format!("{APP}.{APP_ID}"),
            gio::BusNameOwnerFlags::NONE,
            |_, _| (),
            |_, _| (),
        ));
        Ok(mpris)
    }

    /// Announce what is different once the player is done with the current change.
    fn changed(self: &Rc<Self>) {
        if self.scheduled.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::idle_add_local_once(move || {
            if let Some(mpris) = weak.upgrade() {
                mpris.scheduled.set(false);
                mpris.announce();
            }
        });
    }

    fn announce(&self) {
        let now = ANNOUNCED.map(|name| property(&self.player, name));
        let before = self.known.replace(now.clone());
        let values = ANNOUNCED.into_iter().zip(now).zip(before);
        let changed: BTreeMap<_, _> = values
            .filter(|((_, now), before)| now != before)
            .map(|(value, _)| value)
            .collect();
        if changed.is_empty() {
            return;
        }
        // This fails if the bus has gone away, and with it whoever listened.
        let _ = self.connection.emit_signal(
            None,
            OBJECT,
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
            Some(&(PLAYER, changed, Vec::<String>::new()).to_variant()),
        );
    }
}

impl Drop for Mpris {
    fn drop(&mut self) {
        if let Some(name) = self.name.take() {
            gio::bus_unown_name(name);
        }
        for object in self.objects.drain(..) {
            let _ = self.connection.unregister_object(object);
        }
    }
}

/// What the desktop does with the player.
#[derive(Clone)]
struct Controls {
    window: glib::WeakRef<gtk::ApplicationWindow>,
    player: Rc<PlayerBar>,
}

impl Controls {
    fn call(&self, method: &str) {
        let status = status(self.player.played.borrow().as_ref());
        let (playing, stopped) = (status == "Playing", status == "Stopped");
        match method {
            // The specification has a paused player stay paused. This one starts to play, as it
            // does with its own buttons.
            "Next" => self.activate("win.next"),
            "Previous" => self.activate("win.previous"),
            // It would have the playlist forget its place.
            "Stop" if stopped => {}
            "Stop" => self.activate("win.stop"),
            "PlayPause" => self.activate("win.play-pause"),
            "Play" if !playing => self.activate("win.play-pause"),
            "Pause" if playing => self.activate("win.play-pause"),
            // The others are for moving within a file and opening an address, which is not offered.
            _ => {}
        }
    }

    /// Set a property, if it can have the value.
    fn set(&self, name: &str, value: &glib::Variant) -> Option<()> {
        match name {
            "LoopStatus" => {
                let wanted = value.str()?;
                let wanted = Repeat::ALL
                    .into_iter()
                    .find(|r| loop_status(*r) == wanted)?;
                for _ in Repeat::ALL {
                    if self.player.repeats() != wanted {
                        self.activate("win.repeat");
                    }
                }
            }
            "Shuffle" => {
                if value.get::<bool>()? != self.player.playlist.read(Playlist::is_shuffled) {
                    self.activate("win.shuffle");
                }
            }
            "Volume" => {
                let volume = value.get::<f64>().filter(|volume| volume.is_finite())?;
                self.player.volume.set_value(volume * FULL);
            }
            _ => return None,
        }
        Some(())
    }

    fn activate(&self, action: &str) {
        if let Some(window) = self.window.upgrade() {
            WidgetExt::activate_action(&window, action, None)
                .expect("the window has the actions of the player");
        }
    }
}

fn app_property(name: &str) -> glib::Variant {
    match name {
        "CanRaise" => true.to_variant(),
        "CanQuit" | "HasTrackList" => false.to_variant(),
        "Identity" => APP_NAME.to_variant(),
        "DesktopEntry" => APP_ID.to_variant(),
        "SupportedUriSchemes" | "SupportedMimeTypes" => Vec::<String>::new().to_variant(),
        _ => unreachable!("the interface has no property {name}"),
    }
}

fn property(player: &PlayerBar, name: &str) -> glib::Variant {
    let [playable, _, previous, next] = player.offers();
    let current = player.played.borrow();
    let current = current.as_ref();
    match name {
        "PlaybackStatus" => status(current).to_variant(),
        "LoopStatus" => loop_status(player.repeats()).to_variant(),
        "Shuffle" => player.playlist.read(Playlist::is_shuffled).to_variant(),
        "Metadata" => {
            let custom = player.playlist.custom();
            current
                .map_or_default(|played| metadata(played, &custom))
                .to_variant()
        }
        "Volume" => (player.volume.value() / FULL).to_variant(),
        "Position" => microseconds(current.map_or(0, |played| played.position)).to_variant(),
        "Rate" | "MinimumRate" | "MaximumRate" => 1.0.to_variant(),
        "CanGoNext" => next.to_variant(),
        "CanGoPrevious" => previous.to_variant(),
        // Desktops may use one button for both, which can also start the playlist.
        "CanPlay" | "CanPause" => playable.to_variant(),
        "CanSeek" => false.to_variant(),
        "CanControl" => true.to_variant(),
        _ => unreachable!("the interface has no property {name}"),
    }
}

fn status(played: Option<&Played>) -> &'static str {
    match played.map(|played| &played.state) {
        Some(State::Playing) => "Playing",
        Some(State::Paused | State::PausedAtEnd) => "Paused",
        Some(State::Stopped | State::Ended | State::Failed(_)) | None => "Stopped",
    }
}

const fn loop_status(repeat: Repeat) -> &'static str {
    match repeat {
        Repeat::Nothing => "None",
        Repeat::Playlist => "Playlist",
        Repeat::Song => "Track",
    }
}

fn metadata(played: &Played, custom: &Custom) -> BTreeMap<&'static str, glib::Variant> {
    // The number tells a file apart from the same one played again.
    let id = format!(
        "/io/github/viell_dev/SlopMediaOrganizer/played/{}",
        played.number
    );
    let id = ObjectPath::try_from(id).expect("the path of an object");
    let song = &played.song;
    let values = |field| {
        let values = song.entry.values(field, custom).into_iter();
        values.map(|value| printable(&value)).collect::<Vec<_>>()
    };
    let mut metadata = BTreeMap::from([
        ("mpris:trackid", id.to_variant()),
        (
            "xesam:title",
            printable(&song.entry.title(custom)).to_variant(),
        ),
        (
            "xesam:url",
            gio::File::for_path(song.path()).uri().to_variant(),
        ),
    ]);
    if played.length > 0 {
        metadata.insert("mpris:length", microseconds(played.length).to_variant());
    }
    let artists = values(Field::Artist);
    if !artists.is_empty() {
        metadata.insert("xesam:artist", artists.to_variant());
    }
    let album = values(Field::Album);
    if !album.is_empty() {
        metadata.insert("xesam:album", album.join(SEPARATOR).to_variant());
    }
    metadata
}

fn microseconds(seconds: u64) -> i64 {
    i64::try_from(seconds.saturating_mul(1_000_000)).unwrap_or(i64::MAX)
}
