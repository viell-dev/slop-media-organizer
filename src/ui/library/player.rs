//! The player bar below the file list: what is played, for how long, and how loud.
//!
//! It has one file at a time, which it keeps after the end so that it can be played again.

use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

use futures_channel::mpsc;
use gtk::{accessible::Property, glib, pango, prelude::*};
use slop_media_organizer::{
    folder::clock,
    library::{Content, Entry, Root},
    player::{Event, Output, Player},
};

/// The name and group of the volume in the settings file.
const VOLUME: (&str, &str) = ("Player", "volume");

/// The files' own level, and the loudest.
const FULL: f64 = 100.0;

pub(super) struct PlayerBar {
    pub(super) widget: gtk::Box,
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
    song: RefCell<Option<Song>>,
}

/// The file played last.
struct Song {
    /// The number of its news.
    number: u64,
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
    /// The bar of a window, with the volume kept in the file `settings`.
    pub(super) fn new(settings: PathBuf, output: Output) -> Rc<Self> {
        let button = gtk::Button::builder()
            .action_name("win.play-pause")
            // Clicking it keeps keyboard focus in the list.
            .focus_on_click(false)
            .has_frame(false)
            .build();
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
        widget.append(&button);
        widget.append(&text);
        widget.append(&time);
        widget.append(&icon);
        widget.append(&volume);

        let (news, mut received) = mpsc::unbounded();
        let player = Player::new(output, move |number, event| {
            // Nothing listens any more once the window has closed.
            let _ = news.unbounded_send((number, event));
        });
        let bar = Rc::new(Self {
            widget,
            button,
            text,
            time,
            volume,
            icon,
            settings,
            player: RefCell::new(Some(player)),
            song: RefCell::default(),
        });
        bar.volume_changed();
        bar.show();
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

    /// Play a file from its start instead of the current one.
    pub(super) fn play(&self, path: PathBuf, entry: &Entry) {
        let Some(number) = self.start(&path) else {
            return;
        };
        self.song.replace(Some(Song {
            number,
            path,
            summary: entry.summary(),
            state: State::Playing,
            position: 0,
            length: seconds(entry),
        }));
        self.show();
    }

    /// Pause, continue, or play the file again if it is over.
    pub(super) fn toggle(&self) {
        if let Some(song) = self.song.borrow_mut().as_mut() {
            let pause = match song.state {
                State::Playing => Some(true),
                State::Paused => Some(false),
                State::Ended | State::Failed(_) => None,
            };
            if let Some(pause) = pause {
                if let Some(player) = &*self.player.borrow() {
                    player.pause(pause);
                }
                song.state = if pause { State::Paused } else { State::Playing };
            } else if let Some(number) = self.start(&song.path) {
                song.number = number;
                song.state = State::Playing;
                song.position = 0;
            }
        }
        self.show();
    }

    /// Whether there is a file to play or pause.
    pub(super) fn has_song(&self) -> bool {
        self.song.borrow().is_some()
    }

    /// Take the new tags of a file in the folder `root`, if it is the current one.
    pub(super) fn follow(&self, root: &Root, entry: &Entry) {
        if let Some(song) = self.song.borrow_mut().as_mut()
            && song.path.strip_prefix(&root.path) == Ok(&entry.path)
        {
            song.summary = entry.summary();
        } else {
            return;
        }
        self.show();
    }

    /// Stop playing and keep the volume, as the window closes.
    pub(super) fn close(&self) {
        self.player.take();
        let volume = self.volume.value();
        if volume.to_bits() != stored_volume(&self.settings).to_bits()
            && let Err(error) = store_volume(&self.settings, volume)
        {
            eprintln!("Could not save the volume: {error}");
        }
    }

    fn start(&self, path: &Path) -> Option<u64> {
        Some(self.player.borrow().as_ref()?.play(path.to_owned()))
    }

    fn receive(&self, number: u64, event: Event) {
        {
            let mut song = self.song.borrow_mut();
            let Some(song) = song.as_mut().filter(|song| song.number == number) else {
                return;
            };
            song.state = match event {
                Event::Length(length) => {
                    song.length = length;
                    return self.show_time(song);
                }
                Event::Position(position) => {
                    song.position = position;
                    return self.show_time(song);
                }
                Event::Ended => State::Ended,
                Event::Failed(reason) => State::Failed(reason),
            };
            song.position = 0;
        }
        self.show();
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
        let song = self.song.borrow();
        let playing = song
            .as_ref()
            .is_some_and(|song| song.state == State::Playing);
        let (label, icon) = if playing {
            ("Pause", "media-playback-pause-symbolic")
        } else {
            ("Play", "media-playback-start-symbolic")
        };
        self.button.set_icon_name(icon);
        self.button
            .set_tooltip_text(Some(&format!("{label} (Ctrl+P)")));
        self.button.update_property(&[Property::Label(label)]);
        let Some(song) = &*song else {
            return;
        };
        let text = if let State::Failed(reason) = &song.state {
            let name = song.path.file_name().unwrap_or_default();
            format!("Could not play {}: {reason}", name.display())
        } else {
            song.summary.clone()
        };
        self.text.set_text(&text);
        let path = song.path.display();
        self.text.set_tooltip_text(Some(&format!("{text}\n{path}")));
        self.show_time(song);
    }

    fn show_time(&self, song: &Song) {
        let mut time = clock(song.position);
        if song.length > 0 {
            time = format!("{time} / {}", clock(song.length));
        }
        self.time.set_text(&time);
    }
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
    let file = glib::KeyFile::new();
    let volume = file
        .load_from_file(path, glib::KeyFileFlags::NONE)
        .and_then(|()| file.double(VOLUME.0, VOLUME.1));
    match volume {
        Ok(volume) if volume.is_finite() => volume.clamp(0.0, FULL),
        _ => FULL,
    }
}

fn store_volume(path: &Path, volume: f64) -> Result<(), String> {
    let file = glib::KeyFile::new();
    file.set_double(VOLUME.0, VOLUME.1, volume);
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
