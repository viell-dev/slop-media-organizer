//! What Windows sees and controls of the player, such as with media keys and in its panel: the
//! [system media transport controls](https://learn.microsoft.com/windows/apps/develop/media-playback/system-media-transport-controls).

use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
    time::Duration,
};

use futures_channel::mpsc;
use gdk4_win32::Win32Surface;
use gtk::{glib, prelude::*};
use media_organizer::{folder::SEPARATOR, library::Playlist, tags::Field};
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Media::{
        AutoRepeatModeChangeRequestedEventArgs, MediaPlaybackAutoRepeatMode as RepeatMode,
        MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
        ShuffleEnabledChangeRequestedEventArgs, SystemMediaTransportControls,
        SystemMediaTransportControlsButton as SystemButton,
        SystemMediaTransportControlsButtonPressedEventArgs,
        SystemMediaTransportControlsTimelineProperties,
    },
    Win32::{Foundation::HWND, System::WinRT::ISystemMediaTransportControlsInterop},
    core::{Error, HSTRING, Ref, Result, factory},
};

use super::{
    artwork::Export,
    player::{Played, PlayerBar, Repeat},
    printable,
    remote::{self, Button, Remote, Status, position_in_track},
};

/// How often Windows is told the position while a song plays, as it advises.
const PROGRESS: Duration = Duration::from_secs(5);

/// The player in the controls of Windows, until this is dropped.
pub(super) struct Smtc {
    remote: Remote,
    interop: ISystemMediaTransportControlsInterop,
    /// They belong to the native window, so they are only there once that is.
    controls: OnceCell<SystemMediaTransportControls>,
    shown: RefCell<Option<Shown>>,
    /// Whether the position is being told.
    progresses: Cell<bool>,
}

/// What Windows shows of a song or a video.
#[derive(PartialEq)]
struct Shown {
    video: bool,
    title: String,
    artist: String,
    album: String,
    art: Option<Export>,
}

/// What Windows asks for.
enum Request {
    Press(SystemButton),
    Jump(TimeSpan),
    Repeat(RepeatMode),
    Shuffle(bool),
}

impl Smtc {
    /// Offer the player of a window to Windows, if it has such controls.
    pub(super) fn offer(
        window: &gtk::ApplicationWindow,
        player: &Rc<PlayerBar>,
    ) -> Option<Rc<Self>> {
        let interop = factory::<SystemMediaTransportControls, _>().inspect_err(cannot_control);
        let smtc = Rc::new(Self {
            remote: Remote::new(window, player),
            interop: interop.ok()?,
            controls: OnceCell::new(),
            shown: RefCell::default(),
            progresses: Cell::default(),
        });
        let weak = Rc::downgrade(&smtc);
        window.connect_realize(move |window| {
            if let Some(smtc) = weak.upgrade()
                && let Err(error) = smtc.connect(window)
            {
                cannot_control(&error);
            }
        });
        remote::follow(player, &smtc, Self::announce);
        let weak = Rc::downgrade(&smtc);
        player.connect_jumped(move |_| {
            if let Some(smtc) = weak.upgrade() {
                smtc.announce();
            }
        });
        Some(smtc)
    }

    fn connect(self: &Rc<Self>, window: &gtk::ApplicationWindow) -> Result<()> {
        let Some(surface) = window.surface().and_downcast::<Win32Surface>() else {
            return Ok(());
        };
        #[expect(unsafe_code, reason = "the crate has no safe way to get them")]
        // SAFETY: the window belongs to this process, and is there while it is realized.
        let controls: SystemMediaTransportControls =
            unsafe { self.interop.GetForWindow(HWND(surface.handle().0))? };
        let mut requests = listen(&controls)?;
        if self.controls.set(controls).is_err() {
            return Ok(());
        }
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            while let Ok(request) = requests.recv().await
                && let Some(smtc) = weak.upgrade()
            {
                smtc.answer(&request);
            }
        });
        self.announce();
        Ok(())
    }

    fn answer(&self, request: &Request) {
        match *request {
            Request::Press(button) => {
                if let Some(button) = pressed(button) {
                    self.remote.press(button);
                }
            }
            Request::Jump(position) => {
                if let Ok(position) = position.try_into() {
                    self.remote.jump(position);
                }
            }
            Request::Repeat(mode) => {
                let mut choices = Repeat::ALL.into_iter();
                if let Some(wanted) = choices.find(|repeat| repeat_mode(*repeat) == mode) {
                    self.remote.repeat(wanted);
                }
            }
            Request::Shuffle(wanted) => self.remote.shuffle(wanted),
        }
    }

    fn announce(self: &Rc<Self>) {
        if let Some(controls) = self.controls.get()
            && let Err(error) = self.show(controls)
        {
            eprintln!("Windows does not show the player: {error}");
        }
        if self.is_playing() && !self.progresses.replace(true) {
            let weak = Rc::downgrade(self);
            glib::timeout_add_local(PROGRESS, move || {
                weak.upgrade()
                    .map_or(glib::ControlFlow::Break, |smtc| smtc.progress())
            });
        }
    }

    fn progress(&self) -> glib::ControlFlow {
        let is_playing = self.is_playing();
        self.progresses.set(is_playing);
        if is_playing && let Some(controls) = self.controls.get() {
            let _ = self.show_progress(controls);
        }
        is_playing.into()
    }

    fn is_playing(&self) -> bool {
        self.remote.status() == Status::Playing
    }

    fn show(&self, controls: &SystemMediaTransportControls) -> Result<()> {
        let player = &self.remote.player;
        let [playable, stoppable, previous, next] = player.offers();
        controls.SetIsEnabled(playable)?;
        controls.SetIsPlayEnabled(playable)?;
        controls.SetIsPauseEnabled(playable)?;
        controls.SetIsStopEnabled(stoppable)?;
        controls.SetIsPreviousEnabled(previous)?;
        controls.SetIsNextEnabled(next)?;
        controls.SetAutoRepeatMode(repeat_mode(player.repeats()))?;
        controls.SetShuffleEnabled(player.playlist.read(Playlist::is_shuffled))?;
        controls.SetPlaybackStatus(match self.remote.status() {
            Status::Playing => MediaPlaybackStatus::Playing,
            Status::Paused => MediaPlaybackStatus::Paused,
            Status::Stopped => MediaPlaybackStatus::Stopped,
        })?;
        let song = player.played.borrow();
        let song = song.as_ref().map(|played| self.describe(played));
        if *self.shown.borrow() != song {
            show_song(controls, song.as_ref())?;
            self.shown.replace(song);
        }
        self.show_progress(controls)
    }

    fn describe(&self, played: &Played) -> Shown {
        let custom = self.remote.player.playlist.custom();
        let song = played.heard();
        let entry = &song.entry;
        let values = |field| printable(&entry.values(field, &custom).join(SEPARATOR));
        Shown {
            video: self.remote.player.playable(&played.song).video,
            title: printable(&song.title(&custom)),
            artist: values(Field::Artist),
            album: values(Field::Album),
            art: self.remote.player.artwork.export(),
        }
    }

    fn show_progress(&self, controls: &SystemMediaTransportControls) -> Result<()> {
        let properties = SystemMediaTransportControlsTimelineProperties::new()?;
        if let Some(played) = &*self.remote.player.played.borrow() {
            let time = |time: Duration| TimeSpan::try_from(time).unwrap_or_default();
            let position = time(position_in_track(played.position(), played));
            let length = time(played.length);
            properties.SetEndTime(length)?;
            properties.SetPosition(position)?;
            if played.can_seek() {
                properties.SetMaxSeekTime(length)?;
            }
        }
        controls.UpdateTimelineProperties(&properties)
    }
}

impl Drop for Smtc {
    fn drop(&mut self) {
        if let Some(controls) = self.controls.get() {
            let _ = controls.SetIsEnabled(false);
        }
    }
}

fn cannot_control(error: &Error) {
    eprintln!("Windows cannot control the player: {error}");
}

/// Receive what Windows asks for, which it does on threads of its own.
fn listen(controls: &SystemMediaTransportControls) -> Result<mpsc::UnboundedReceiver<Request>> {
    let (send, requests) = mpsc::unbounded();
    // Sending fails once the player is gone.
    let pressed = send.clone();
    controls.ButtonPressed(&TypedEventHandler::new(
        move |_, event: Ref<SystemMediaTransportControlsButtonPressedEventArgs>| {
            let button = event.ok()?.Button()?;
            let _ = pressed.unbounded_send(Request::Press(button));
            Ok(())
        },
    ))?;
    let jumped = send.clone();
    controls.PlaybackPositionChangeRequested(&TypedEventHandler::new(
        move |_, event: Ref<PlaybackPositionChangeRequestedEventArgs>| {
            let position = event.ok()?.RequestedPlaybackPosition()?;
            let _ = jumped.unbounded_send(Request::Jump(position));
            Ok(())
        },
    ))?;
    let repeated = send.clone();
    controls.AutoRepeatModeChangeRequested(&TypedEventHandler::new(
        move |_, event: Ref<AutoRepeatModeChangeRequestedEventArgs>| {
            let mode = event.ok()?.RequestedAutoRepeatMode()?;
            let _ = repeated.unbounded_send(Request::Repeat(mode));
            Ok(())
        },
    ))?;
    controls.ShuffleEnabledChangeRequested(&TypedEventHandler::new(
        move |_, event: Ref<ShuffleEnabledChangeRequestedEventArgs>| {
            let wanted = event.ok()?.RequestedShuffleEnabled()?;
            let _ = send.unbounded_send(Request::Shuffle(wanted));
            Ok(())
        },
    ))?;
    Ok(requests)
}

fn show_song(controls: &SystemMediaTransportControls, song: Option<&Shown>) -> Result<()> {
    let display = controls.DisplayUpdater()?;
    display.ClearAll()?;
    if let Some(song) = song {
        let [title, artist, album] = [&song.title, &song.artist, &song.album].map(HSTRING::from);
        if song.video {
            display.SetType(MediaPlaybackType::Video)?;
            let properties = display.VideoProperties()?;
            properties.SetTitle(&title)?;
            properties.SetSubtitle(&artist)?;
        } else {
            display.SetType(MediaPlaybackType::Music)?;
            let properties = display.MusicProperties()?;
            properties.SetTitle(&title)?;
            properties.SetArtist(&artist)?;
            properties.SetAlbumTitle(&album)?;
        }
    }
    display.Update()?;
    if let Some(art) = song.and_then(|song| song.art.as_ref()) {
        // Together with the title, Windows drops it for good for one song in fifty.
        display.SetThumbnail(art)?;
        display.Update()?;
    }
    Ok(())
}

const fn pressed(button: SystemButton) -> Option<Button> {
    Some(match button {
        SystemButton::Play => Button::Play,
        SystemButton::Pause => Button::Pause,
        SystemButton::Stop => Button::Stop,
        SystemButton::Next => Button::Next,
        SystemButton::Previous => Button::Previous,
        _ => return None,
    })
}

const fn repeat_mode(repeat: Repeat) -> RepeatMode {
    match repeat {
        Repeat::Nothing => RepeatMode::None,
        Repeat::Playlist => RepeatMode::List,
        Repeat::Song => RepeatMode::Track,
    }
}
