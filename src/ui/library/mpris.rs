//! What the desktop sees and controls of the player, such as with media keys and in its panel:
//! the [MPRIS](https://specifications.freedesktop.org/mpris-spec/latest/) D-Bus interface.

use std::{cell::RefCell, collections::BTreeMap, rc::Rc, time::Duration};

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
    player::{FULL, Played, PlayerBar, Repeat},
    printable,
    remote::{self, Button, Remote, Status, position_in_track},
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
const ANNOUNCED: [&str; 10] = [
    "PlaybackStatus",
    "LoopStatus",
    "Shuffle",
    "Metadata",
    "Volume",
    "CanGoNext",
    "CanGoPrevious",
    "CanPlay",
    "CanPause",
    "CanSeek",
];

/// The name of the player on the session bus.
fn name() -> String {
    format!("{APP}.{APP_ID}")
}

/// The player on the session bus, until this is dropped.
pub(super) struct Mpris {
    connection: gio::DBusConnection,
    objects: Vec<gio::RegistrationId>,
    player: Rc<PlayerBar>,
    session: Rc<str>,
    /// The values of [`ANNOUNCED`] that the desktop knows.
    known: RefCell<[glib::Variant; ANNOUNCED.len()]>,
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
        remote::follow(player, &mpris, |mpris| mpris.announce());
        let weak = Rc::downgrade(&mpris);
        player.connect_jumped(move |position| {
            if let Some(mpris) = weak.upgrade() {
                mpris.seeked(position);
            }
        });
        Some(mpris)
    }

    fn new(
        connection: gio::DBusConnection,
        window: &gtk::ApplicationWindow,
        player: &Rc<PlayerBar>,
    ) -> Result<Self, glib::Error> {
        let session: Rc<str> = glib::uuid_string_random().replace('-', "_").into();
        let mut mpris = Self {
            connection,
            objects: Vec::new(),
            player: Rc::clone(player),
            known: RefCell::new(ANNOUNCED.map(|name| property(player, &session, name))),
            session,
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
            remote: Remote::new(window, player),
            session: Rc::clone(&mpris.session),
        };
        let called = controls.clone();
        let read = controls.clone();
        let player = mpris
            .connection
            .register_object(OBJECT, &interface(PLAYER))
            .method_call(move |_, _, _, _, method, parameters, invocation| {
                called.call(method, &parameters);
                invocation.return_value(None);
            })
            .property(move |_, _, _, _, name| property(&read.remote.player, &read.session, name))
            .set_property(move |_, _, _, _, name, value| controls.set(name, &value).is_some())
            .build()?;
        mpris.objects.push(player);

        // Without a flag, it waits for its turn while another program has the name.
        mpris.ask_for_name("RequestName", &(name(), 0_u32).to_variant());
        Ok(mpris)
    }

    /// Ask the bus for something about [`name()`]. What `gio` has for it would end the app with an
    /// error when the session bus ends first.
    fn ask_for_name(&self, method: &str, parameters: &glib::Variant) {
        self.connection.call(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            method,
            Some(parameters),
            None,
            gio::DBusCallFlags::NONE,
            -1,
            gio::Cancellable::NONE,
            |_| (),
        );
    }

    fn announce(&self) {
        let now = ANNOUNCED.map(|name| property(&self.player, &self.session, name));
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

    fn seeked(&self, position: Duration) {
        // Clients need the track metadata before a position for that track.
        self.announce();
        let current = self.player.played.borrow();
        let position = current.as_ref().map_or(0, |played| {
            microseconds(position_in_track(position, played))
        });
        let _ = self.connection.emit_signal(
            None,
            OBJECT,
            PLAYER,
            "Seeked",
            Some(&(position,).to_variant()),
        );
    }
}

impl Drop for Mpris {
    fn drop(&mut self) {
        self.ask_for_name("ReleaseName", &(name(),).to_variant());
        for object in self.objects.drain(..) {
            let _ = self.connection.unregister_object(object);
        }
    }
}

/// What the desktop does with the player.
#[derive(Clone)]
struct Controls {
    remote: Remote,
    session: Rc<str>,
}

impl Controls {
    fn call(&self, method: &str, parameters: &glib::Variant) {
        match method {
            // The specification has a paused player stay paused, but this one starts to play.
            "Next" => self.remote.press(Button::Next),
            "Previous" => self.remote.press(Button::Previous),
            "Stop" => self.remote.press(Button::Stop),
            "PlayPause" if self.remote.status() == Status::Playing => {
                self.remote.press(Button::Pause);
            }
            "PlayPause" | "Play" => self.remote.press(Button::Play),
            "Pause" => self.remote.press(Button::Pause),
            "Seek" => {
                if let Some((offset,)) = parameters.get::<(i64,)>() {
                    self.seek(offset);
                }
            }
            "SetPosition" => {
                if let Some((track, position)) = parameters.get::<(ObjectPath, i64)>() {
                    self.set_position(&track, position);
                }
            }
            _ => {}
        }
    }

    fn seek(&self, offset: i64) {
        let current = self.remote.player.played.borrow();
        let Some(played) = current.as_ref().filter(|played| played.can_seek()) else {
            return;
        };
        let position = microseconds(position_in_track(played.position(), played));
        let target = position.saturating_add(offset).max(0);
        let ended = target > microseconds(played.length);
        drop(current);
        if ended {
            self.remote.press(Button::Next);
        } else {
            self.jump(target);
        }
    }

    fn set_position(&self, track: &ObjectPath, position: i64) {
        if *track == track_id(&self.session, self.remote.player.number()) {
            self.jump(position);
        }
    }

    fn jump(&self, position: i64) {
        if let Ok(position) = u64::try_from(position) {
            self.remote.jump(Duration::from_micros(position));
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
                self.remote.repeat(wanted);
            }
            "Shuffle" => self.remote.shuffle(value.get()?),
            "Volume" => {
                let volume = value.get::<f64>().filter(|volume| volume.is_finite())?;
                self.remote.player.set_volume(volume * FULL);
            }
            _ => return None,
        }
        Some(())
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

fn property(player: &PlayerBar, session: &str, name: &str) -> glib::Variant {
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
                .map_or_default(|played| {
                    metadata(played, session, &custom, player.artwork.export())
                })
                .to_variant()
        }
        "Volume" => (player.heard() / FULL).to_variant(),
        "Position" => current
            .map_or(0, |played| {
                microseconds(position_in_track(played.position(), played))
            })
            .to_variant(),
        "Rate" | "MinimumRate" | "MaximumRate" => 1.0.to_variant(),
        "CanGoNext" => next.to_variant(),
        "CanGoPrevious" => previous.to_variant(),
        // Desktops may use one button for both, which can also start the playlist.
        "CanPlay" | "CanPause" => playable.to_variant(),
        "CanSeek" => current.is_some_and(Played::can_seek).to_variant(),
        "CanControl" => true.to_variant(),
        _ => unreachable!("the interface has no property {name}"),
    }
}

fn status(played: Option<&Played>) -> &'static str {
    match Status::of(played) {
        Status::Playing => "Playing",
        Status::Paused => "Paused",
        Status::Stopped => "Stopped",
    }
}

const fn loop_status(repeat: Repeat) -> &'static str {
    match repeat {
        Repeat::Nothing => "None",
        Repeat::Playlist => "Playlist",
        Repeat::Song => "Track",
    }
}

fn track_id(session: &str, number: u64) -> ObjectPath {
    let path = format!("/io/github/viell_dev/SlopMediaOrganizer/played/{session}/{number}");
    ObjectPath::try_from(path).expect("the path of an object")
}

fn metadata(
    played: &Played,
    session: &str,
    custom: &Custom,
    art: Option<glib::GString>,
) -> BTreeMap<&'static str, glib::Variant> {
    let song = &played.song;
    let values = |field| {
        let values = song.entry.values(field, custom).into_iter();
        values.map(|value| printable(&value)).collect::<Vec<_>>()
    };
    let mut metadata = BTreeMap::from([
        (
            "mpris:trackid",
            track_id(session, played.number).to_variant(),
        ),
        (
            "xesam:title",
            printable(&song.entry.title(custom)).to_variant(),
        ),
        (
            "xesam:url",
            gio::File::for_path(song.path()).uri().to_variant(),
        ),
    ]);
    if !played.length.is_zero() {
        metadata.insert("mpris:length", microseconds(played.length).to_variant());
    }
    if let Some(art) = art {
        metadata.insert("mpris:artUrl", art.to_variant());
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

fn microseconds(time: Duration) -> i64 {
    i64::try_from(time.as_micros()).unwrap_or(i64::MAX)
}
