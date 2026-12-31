//! The player as Windows sees and controls it, through the same service as its own panel.

use std::{fs, path::Path, time::Duration};

use gtk::{gdk, glib, prelude::*};
use media_organizer::library::Playlist;
use windows::{
    Foundation::{AsyncStatus, IAsyncOperation, TimeSpan},
    Media::{
        Control::{
            GlobalSystemMediaTransportControlsSession as Session,
            GlobalSystemMediaTransportControlsSessionManager as Manager,
            GlobalSystemMediaTransportControlsSessionMediaProperties as Song,
            GlobalSystemMediaTransportControlsSessionPlaybackInfo as Playback,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
        },
        MediaPlaybackAutoRepeatMode as RepeatMode, MediaPlaybackType,
    },
    Storage::Streams::DataReader,
    Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID,
    core::{HSTRING, Result, RuntimeType},
};

use super::{
    super::{live::unread_song, player::Repeat},
    At, Library, build, input, paths,
    play::{offers, picture_block, tag},
    row, wait_for,
};

/// What Windows knows of the player.
struct Desktop {
    manager: Manager,
}

/// Tells this process from the others that run the same tests.
fn id() -> HSTRING {
    HSTRING::from(format!("MediaOrganizer.Test.{}", std::process::id()))
}

/// Give this process its name. Windows asks for that before anything else is shown.
pub(in crate::ui) fn identify() {
    #[expect(unsafe_code, reason = "the crate has no safe way to set this")]
    // SAFETY: The text is valid during the call.
    unsafe { SetCurrentProcessExplicitAppUserModelID(&id()) }.unwrap();
}

impl Desktop {
    fn connect() -> Self {
        let manager = done(Manager::RequestAsync());
        Self { manager }
    }

    fn session(&self) -> Option<Session> {
        let mut sessions = self.manager.GetSessions().unwrap().into_iter();
        sessions.find(|session| session.SourceAppUserModelId().unwrap() == id())
    }

    fn playback(&self) -> Playback {
        self.session().unwrap().GetPlaybackInfo().unwrap()
    }

    fn has_status(&self, status: Status) -> bool {
        self.playback().PlaybackStatus().unwrap() == status
    }

    /// Whether the previous and the next button and those to play and pause can be used. Windows
    /// offers only one of the last two.
    fn offers(&self, [previous, next]: [bool; 2]) -> bool {
        let controls = self.playback().Controls().unwrap();
        controls.IsPreviousEnabled().unwrap() == previous
            && controls.IsNextEnabled().unwrap() == next
            && (controls.IsPlayEnabled().unwrap() || controls.IsPauseEnabled().unwrap())
    }

    fn song(&self) -> Song {
        done(self.session().unwrap().TryGetMediaPropertiesAsync())
    }

    fn shows(&self, title: &str) -> bool {
        self.song().Title().unwrap() == title
    }

    fn has_type(&self, kind: MediaPlaybackType) -> bool {
        let found = self.song().PlaybackType();
        found.and_then(|found| found.Value()) == Ok(kind)
    }

    /// The width of the picture, if there is one.
    fn art(&self) -> Option<i32> {
        let stream = done(self.song().Thumbnail().ok()?.OpenReadAsync());
        let size = u32::try_from(stream.Size().unwrap()).unwrap();
        let reader = DataReader::CreateDataReader(&stream).unwrap();
        let read = reader.LoadAsync(size).unwrap();
        wait_for(|| read.Status().unwrap() != AsyncStatus::Started);
        let mut bytes = vec![0; usize::try_from(size).unwrap()];
        reader.ReadBytes(&mut bytes).unwrap();
        let picture = gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes));
        Some(picture.unwrap().width())
    }

    fn position(&self) -> Duration {
        let timeline = self.session().unwrap().GetTimelineProperties().unwrap();
        timeline.Position().unwrap().try_into().unwrap()
    }

    /// Do something with the controls, which Windows confirms once the app was told.
    fn press(&self, button: impl FnOnce(&Session) -> Result<IAsyncOperation<bool>>) {
        assert!(done(button(&self.session().unwrap())));
    }
}

fn done<T: RuntimeType>(operation: Result<IAsyncOperation<T>>) -> T {
    let operation = operation.unwrap();
    wait_for(|| operation.Status().unwrap() != AsyncStatus::Started);
    operation.GetResults().unwrap()
}

/// Play files with the buttons of Windows, follow what it shows of them, and change how it plays.
/// Then close the window, which takes the player away.
pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let silence = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/playback/silence.flac");
    for (name, width) in [("a", 3), ("ü c", 5)] {
        let path = music.join(name).with_extension("flac");
        fs::copy(&silence, &path).unwrap();
        tag(&path, name);
        let mut bytes = fs::read(&path).unwrap();
        bytes.splice(42..42, picture_block(width, 2));
        fs::write(&path, bytes).unwrap();
    }
    let desktop = Desktop::connect();
    let (window, library) = build(app, &paths(dir.path()), Some(music));
    window.present();
    wait_for(|| library.summary.text() == "Music · 2 files");
    wait_for(|| library.state.borrow().is_idle());
    assert!(desktop.session().is_none(), "there is nothing to play");

    for name in ["a.flac", "ü c.flac"] {
        input::click_row(&library.canvas, row(&library, name));
        library.add_to_playlist(library.selected_songs(false), At::End);
    }
    wait_for(|| desktop.session().is_some());
    wait_for(|| desktop.offers([false, true]));
    play(&desktop, &library);
    seek(&desktop, &library);
    change_how(&desktop, &library);
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let video = unread_song(&tests.join("playback/video.mp4"));
    library.player.play(&video);
    wait_for(|| desktop.has_type(MediaPlaybackType::Video));
    window.close();
    wait_for(|| desktop.session().is_none());
}

fn play(desktop: &Desktop, library: &Library) {
    desktop.press(Session::TryPlayAsync);
    wait_for(|| desktop.has_status(Status::Playing) && desktop.shows("a"));
    wait_for(|| desktop.art() == Some(3));
    let song = desktop.song();
    assert_eq!(song.Artist().unwrap(), "Björk");
    assert_eq!(song.AlbumTitle().unwrap(), "Homogenic");
    assert!(desktop.has_type(MediaPlaybackType::Music));
    desktop.press(Session::TryPauseAsync);
    wait_for(|| desktop.has_status(Status::Paused) && offers(library, "Play"));
    desktop.press(Session::TryTogglePlayPauseAsync);
    wait_for(|| desktop.has_status(Status::Playing) && offers(library, "Pause"));
    desktop.press(Session::TrySkipNextAsync);
    wait_for(|| desktop.shows("ü c") && desktop.offers([true, false]));
    wait_for(|| desktop.art() == Some(5));
    desktop.press(Session::TrySkipPreviousAsync);
    wait_for(|| desktop.shows("a"));
}

fn seek(desktop: &Desktop, library: &Library) {
    let length = Duration::from_mins(1);
    let session = desktop.session().unwrap();
    let timeline = || session.GetTimelineProperties().unwrap();
    let is = |time: TimeSpan| Duration::try_from(time).unwrap() == length;
    let can_seek = || library.player.played.borrow().as_ref().unwrap().can_seek();
    // There is no going to a place in a file before it is open.
    wait_for(|| can_seek() && is(timeline().MaxSeekTime().unwrap()));
    assert!(is(timeline().EndTime().unwrap()));
    desktop.press(Session::TryPauseAsync);
    wait_for(|| desktop.has_status(Status::Paused));
    let jump = |ticks| desktop.press(|session| session.TryChangePlaybackPositionAsync(ticks));
    jump(125_000_000);
    let there = Duration::from_millis(12_500);
    wait_for(|| desktop.position() == there);
    let at = || library.player.played.borrow().as_ref().unwrap().position();
    assert_eq!(at(), there);
    desktop.press(Session::TryStopAsync);
    wait_for(|| desktop.has_status(Status::Stopped));
    assert_eq!(desktop.position(), Duration::ZERO);
}

fn change_how(desktop: &Desktop, library: &Library) {
    for (mode, repeat) in [
        (RepeatMode::Track, Repeat::Song),
        (RepeatMode::List, Repeat::Playlist),
        (RepeatMode::None, Repeat::Nothing),
    ] {
        desktop.press(|session| session.TryChangeAutoRepeatModeAsync(mode));
        wait_for(|| {
            desktop
                .playback()
                .AutoRepeatMode()
                .unwrap()
                .Value()
                .unwrap()
                == mode
        });
        assert_eq!(library.player.repeats(), repeat);
    }
    for shuffled in [true, false] {
        desktop.press(|session| session.TryChangeShuffleActiveAsync(shuffled));
        wait_for(|| {
            desktop
                .playback()
                .IsShuffleActive()
                .unwrap()
                .Value()
                .unwrap()
                == shuffled
        });
        assert_eq!(
            library.player.playlist.read(Playlist::is_shuffled),
            shuffled
        );
    }
}
