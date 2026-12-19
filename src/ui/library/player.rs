//! The player bar at the bottom: what is played, for how long, and how loud.
//!
//! It has one file at a time, which it keeps after the end so that it can be played again. After
//! each file comes the next song of the playlist, whether that file was one of its songs or not.

use std::{
    cell::{Cell, RefCell},
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

use futures_channel::mpsc;
use gtk::{accessible::Property, glib, pango, prelude::*};
use slop_media_organizer::{
    folder::clock,
    grid::RecordId,
    library::{Content, Entry, Song},
    player::{Event, Output, Player},
};

use super::playlist::PlaylistPanel;

/// The name and group of the volume in the settings file.
const VOLUME: (&str, &str) = ("Player", "volume");

/// The files' own level, and the loudest.
const FULL: f64 = 100.0;

/// After how many songs in a row that cannot be played the playlist stops. Their drive may not
/// be connected, and going through all of them would lose the place in the playlist.
const MAX_FAILURES: u32 = 3;

pub(super) struct PlayerBar {
    pub(super) widget: gtk::Box,
    pub(super) playlist: Rc<PlaylistPanel>,
    /// Play and pause.
    pub(super) button: gtk::Button,
    /// What is played, or why it cannot be.
    pub(super) text: gtk::Label,
    pub(super) time: gtk::Label,
    pub(super) volume: gtk::Scale,
    icon: gtk::Image,
    /// The file that keeps the volume.
    settings: PathBuf,
    /// Plays the files until the window closes.
    player: RefCell<Option<Player>>,
    played: RefCell<Option<Played>>,
    /// How many songs in a row could not be played.
    failures: Cell<u32>,
}

/// The file played last.
struct Played {
    /// The number of its news.
    number: u64,
    /// Whether it was played as a song of the playlist.
    listed: bool,
    path: PathBuf,
    /// Its title, artists and album, or its name.
    summary: String,
    state: State,
    /// In seconds.
    position: u64,
    length: u64,
}

#[derive(Debug, Eq, PartialEq)]
enum State {
    Playing,
    Paused,
    /// It was played to its end.
    Ended,
    /// It could not be played, for this reason.
    Failed(String),
}

impl PlayerBar {
    /// The bar of a window and its playlist, with the volume kept in the file `settings`.
    pub(super) fn new(settings: PathBuf, output: Output, playlist: Rc<PlaylistPanel>) -> Rc<Self> {
        let button = control("win.play-pause", "Play", "media-playback-start-symbolic");
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        for button in [
            &control(
                "win.previous",
                "Previous (Ctrl+B)",
                "media-skip-backward-symbolic",
            ),
            &button,
            &control("win.next", "Next (Ctrl+N)", "media-skip-forward-symbolic"),
        ] {
            buttons.append(button);
        }
        let text = gtk::Label::builder()
            .hexpand(true)
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .label("Double-click a file to play it")
            .build();
        let digits = pango::AttrList::new();
        // Keeps the time from moving as it counts.
        digits.insert(pango::AttrFontFeatures::new("tnum=1"));
        let time = gtk::Label::builder().attributes(&digits).build();
        let volume = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, FULL, 5.0);
        volume.set_width_request(120);
        volume.set_round_digits(0);
        volume.set_value(stored_volume(&settings));
        volume.update_property(&[Property::Label("Volume")]);
        let icon = gtk::Image::new();
        let widget = gtk::Box::builder()
            .spacing(8)
            .margin_start(8)
            .margin_end(8)
            .margin_top(4)
            .margin_bottom(4)
            .build();
        widget.append(&buttons);
        widget.append(&text);
        widget.append(&time);
        widget.append(&icon);
        widget.append(&volume);
        widget.append(&playlist_button(&playlist.widget));

        let (news, mut received) = mpsc::unbounded();
        let player = Player::new(output, move |number, event| {
            // Nothing listens any more once the window has closed.
            let _ = news.unbounded_send((number, event));
        });
        let bar = Rc::new(Self {
            widget,
            playlist,
            button,
            text,
            time,
            volume,
            icon,
            settings,
            player: RefCell::new(Some(player)),
            played: RefCell::default(),
            failures: Cell::default(),
        });
        bar.volume_changed();
        bar.show();
        let weak = Rc::downgrade(&bar);
        bar.playlist.canvas.connect_row_activated(move |record| {
            if let Some(bar) = weak.upgrade() {
                bar.play_listed(record);
            }
        });
        let weak = Rc::downgrade(&bar);
        bar.volume.connect_value_changed(move |_| {
            if let Some(bar) = weak.upgrade() {
                bar.volume_changed();
            }
        });
        let weak = Rc::downgrade(&bar);
        glib::spawn_future_local(async move {
            while let Ok((number, event)) = received.recv().await
                && let Some(bar) = weak.upgrade()
            {
                bar.receive(number, event);
            }
        });
        bar
    }

    /// Play a file from its start instead of the current one. The playlist stays where it is.
    pub(super) fn play(&self, song: &Song) {
        self.failures.set(0);
        self.start(song, false);
    }

    /// Play a song of the playlist, which goes on from there.
    fn play_listed(&self, record: RecordId) {
        self.failures.set(0);
        self.start_listed(record);
    }

    /// Pause or continue. If nothing is being played, play the file again, or the playlist: from
    /// where it is, or from its start if it is over.
    pub(super) fn toggle(&self) {
        let pause = match self.played.borrow().as_ref().map(|played| &played.state) {
            Some(State::Playing) => Some(true),
            Some(State::Paused) => Some(false),
            Some(State::Ended | State::Failed(_)) | None => None,
        };
        if let Some(pause) = pause {
            if let Some(player) = &*self.player.borrow() {
                player.pause(pause);
            }
            if let Some(played) = self.played.borrow_mut().as_mut() {
                played.state = if pause { State::Paused } else { State::Playing };
            }
            self.show();
        } else if let Some(record) = self.resumed() {
            self.play_listed(record);
        } else if let Some(played) = self.played.take() {
            self.failures.set(0);
            self.restart(played);
        }
    }

    /// The song of the playlist to play when nothing is being played, unless the file played
    /// last was not one of its songs.
    fn resumed(&self) -> Option<RecordId> {
        let played = self.played.borrow();
        let over = played
            .as_ref()
            .is_some_and(|played| played.state == State::Ended);
        if played.as_ref().is_some_and(|played| !played.listed) {
            return None;
        }
        let current = self.playlist.current().filter(|_| !over);
        let next = || self.playlist.next();
        current.or_else(next).or_else(|| self.playlist.first())
    }

    /// Play the next song of the playlist.
    pub(super) fn next(&self) {
        if let Some(record) = self.playlist.next() {
            self.play_listed(record);
        }
    }

    /// Play the song before the current one, or the one that another file interrupted.
    pub(super) fn previous(&self) {
        if let Some(record) = self.before() {
            self.play_listed(record);
        }
    }

    fn before(&self) -> Option<RecordId> {
        let played = self.played.borrow();
        let interrupted = played.as_ref().is_some_and(|played| !played.listed);
        let current = self.playlist.current().filter(|_| interrupted);
        current.or_else(|| self.playlist.previous())
    }

    /// Whether there is something to play or pause, and a song to play before and after it.
    pub(super) fn offers(&self) -> [bool; 3] {
        let played = self.played.borrow().is_some();
        [
            played || self.playlist.first().is_some(),
            self.before().is_some(),
            self.playlist.next().is_some(),
        ]
    }

    /// Take the new tags of a file, if it is the current one or in the playlist.
    pub(super) fn follow(&self, song: &Song) {
        self.playlist.follow(song);
        if let Some(played) = self.played.borrow_mut().as_mut()
            && played.path.strip_prefix(&song.folder) == Ok(&song.entry.path)
        {
            played.summary = song.entry.summary();
        } else {
            return;
        }
        self.show();
    }

    /// Stop playing and keep the playlist and the volume, as the window closes.
    pub(super) fn close(&self) {
        self.player.take();
        self.playlist.close();
        let volume = self.volume.value();
        if volume.to_bits() != stored_volume(&self.settings).to_bits()
            && let Err(error) = store_volume(&self.settings, volume)
        {
            eprintln!("Could not save the volume: {error}");
        }
    }

    fn start_listed(&self, record: RecordId) {
        if let Some(song) = self.playlist.start(record) {
            self.start(&song, true);
        }
    }

    fn start(&self, song: &Song, listed: bool) {
        self.restart(Played {
            number: 0,
            listed,
            path: song.path(),
            summary: song.entry.summary(),
            state: State::Playing,
            position: 0,
            length: seconds(&song.entry),
        });
    }

    /// Play a file from its start.
    fn restart(&self, played: Played) {
        if let Some(player) = &*self.player.borrow() {
            self.played.replace(Some(Played {
                number: player.play(played.path.clone()),
                state: State::Playing,
                position: 0,
                ..played
            }));
        }
        self.show();
    }

    fn receive(&self, number: u64, event: Event) {
        let mut current = self.played.borrow_mut();
        let Some(played) = current.as_mut().filter(|played| played.number == number) else {
            return;
        };
        let mut goes_on = false;
        played.state = match event {
            Event::Length(length) => {
                played.length = length;
                return self.show_time(played);
            }
            Event::Position(position) => {
                played.position = position;
                return self.show_time(played);
            }
            Event::Ended => {
                self.failures.set(0);
                goes_on = true;
                State::Ended
            }
            Event::Unplayable(reason) => {
                // Any other file stays, so that the reason can be read.
                if played.listed {
                    self.playlist.fail(&reason);
                    self.failures.update(|failures| failures + 1);
                    goes_on = self.failures.get() < MAX_FAILURES;
                }
                State::Failed(reason)
            }
            Event::Failed(reason) => State::Failed(reason),
        };
        played.position = 0;
        drop(current);
        if goes_on && let Some(next) = self.playlist.next() {
            self.start_listed(next);
        } else {
            self.show();
        }
    }

    fn volume_changed(&self) {
        let volume = self.volume.value();
        if let Some(player) = &*self.player.borrow() {
            player.set_volume(volume);
        }
        self.icon.set_icon_name(Some(match volume {
            ..1.0 => "audio-volume-muted-symbolic",
            ..34.0 => "audio-volume-low-symbolic",
            ..67.0 => "audio-volume-medium-symbolic",
            _ => "audio-volume-high-symbolic",
        }));
        let tip = format!("Volume: {volume:.0}%");
        self.volume.set_tooltip_text(Some(&tip));
    }

    fn show(&self) {
        let played = self.played.borrow();
        let playing = played
            .as_ref()
            .is_some_and(|played| played.state == State::Playing);
        let (label, icon) = if playing {
            ("Pause", "media-playback-pause-symbolic")
        } else {
            ("Play", "media-playback-start-symbolic")
        };
        self.button.set_icon_name(icon);
        self.button
            .set_tooltip_text(Some(&format!("{label} (Ctrl+P)")));
        self.button.update_property(&[Property::Label(label)]);
        let Some(played) = &*played else {
            return;
        };
        let text = if let State::Failed(reason) = &played.state {
            let name = played.path.file_name().unwrap_or_default();
            format!("Could not play {}: {reason}", name.display())
        } else {
            played.summary.clone()
        };
        self.text.set_text(&text);
        let path = played.path.display();
        self.text.set_tooltip_text(Some(&format!("{text}\n{path}")));
        self.show_time(played);
    }

    fn show_time(&self, played: &Played) {
        let mut time = clock(played.position);
        if played.length > 0 {
            time = format!("{time} / {}", clock(played.length));
        }
        self.time.set_text(&time);
    }
}

/// A button of the player for an action of the window.
fn control(action: &str, label: &str, icon: &str) -> gtk::Button {
    let button = gtk::Button::builder()
        .action_name(action)
        .icon_name(icon)
        .tooltip_text(label)
        // Clicking it keeps keyboard focus in the list.
        .focus_on_click(false)
        .has_frame(false)
        .build();
    button.update_property(&[Property::Label(label)]);
    button
}

/// The button that shows and hides the playlist.
fn playlist_button(playlist: &gtk::Box) -> gtk::ToggleButton {
    let button = gtk::ToggleButton::builder()
        .icon_name("view-list-symbolic")
        .tooltip_text("Show the playlist")
        .focus_on_click(false)
        .has_frame(false)
        .build();
    button.update_property(&[Property::Label("Playlist")]);
    playlist
        .bind_property("visible", &button, "active")
        .bidirectional()
        .sync_create()
        .build();
    button
}

/// The length of a file in seconds, from its last read.
fn seconds(entry: &Entry) -> u64 {
    match &entry.content {
        Content::Readable(info) => info.duration_ms / 1000,
        Content::Unread | Content::Unreadable { .. } => 0,
    }
}

/// The volume the settings file has, or the files' own level.
fn stored_volume(path: &Path) -> f64 {
    match settings(path).double(VOLUME.0, VOLUME.1) {
        Ok(volume) if volume.is_finite() => volume.clamp(0.0, FULL),
        _ => FULL,
    }
}

fn store_volume(path: &Path, volume: f64) -> Result<(), String> {
    change_settings(path, |file| file.set_double(VOLUME.0, VOLUME.1, volume))
}

/// The settings in the file at `path`, none if it cannot be read.
pub(super) fn settings(path: &Path) -> glib::KeyFile {
    let file = glib::KeyFile::new();
    let _ = file.load_from_file(path, glib::KeyFileFlags::NONE);
    file
}

/// Change some of the settings in the file at `path`. The others stay.
pub(super) fn change_settings(
    path: &Path,
    change: impl FnOnce(&glib::KeyFile),
) -> Result<(), String> {
    let file = settings(path);
    change(&file);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    file.save_to_file(path).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_volume_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config/player.ini");
        let stored = || format!("{:.1}", stored_volume(&path));
        assert_eq!(stored(), "100.0", "without a file");
        store_volume(&path, 35.0).unwrap();
        assert_eq!(stored(), "35.0");
        for (text, volume) in [
            ("[Player]\nvolume=250\n", "100.0"),
            ("[Player]\nvolume=-1\n", "0.0"),
            ("[Player]\nvolume=nan\n", "100.0"),
            ("loud", "100.0"),
        ] {
            fs::write(&path, text).unwrap();
            assert_eq!(stored(), volume, "{text}");
        }
    }
}
