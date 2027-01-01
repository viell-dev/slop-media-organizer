//! Which song is heard while playing a whole recording. The player and playlist keep the file.

use std::{cell::Cell, rc::Rc, time::Duration};

use gtk::glib;
use media_organizer::{library::Song, player::Part, tags::Custom};

use super::{Played, PlayerBar, State};

pub(super) struct Recording {
    songs: Vec<(Part, Song)>,
    current: Cell<Option<usize>>,
}

impl Recording {
    pub(super) fn of(file: &Song, custom: &Custom) -> Self {
        let songs = file.entry.songs(custom).into_iter().filter_map(|entry| {
            let part = entry.within.as_ref()?.song.part;
            let song = Song {
                folder: Rc::clone(&file.folder),
                entry: Rc::new(entry),
            };
            Some((part, song))
        });
        Self {
            songs: songs.collect(),
            current: Cell::default(),
        }
    }

    fn current(&self) -> Option<&(Part, Song)> {
        self.current.get().map(|index| &self.songs[index])
    }

    pub(super) fn start(&self) -> Duration {
        self.current()
            .map_or(Duration::ZERO, |(part, _)| part.start)
    }

    pub(super) fn length(&self, whole: Duration) -> Duration {
        self.current()
            .and_then(|(part, _)| part.length(Some(whole)))
            .unwrap_or(whole)
    }
}

impl Played {
    /// What to show for the song, including on the desktop.
    pub(in crate::ui::library) fn heard(&self) -> &Song {
        self.recording
            .current()
            .map_or(&self.song, |(_, song)| song)
    }
}

/// The part at this position, and the next change, even if it is the start or end of a gap.
fn at<T>(songs: &[(Part, T)], position: Duration) -> (Option<usize>, Option<Duration>) {
    let next = songs.partition_point(|(part, _)| part.start <= position);
    if let Some(index) = next.checked_sub(1) {
        let end = songs[index].0.end;
        if end.is_none_or(|end| position < end) {
            return (Some(index), end);
        }
    }
    (None, songs.get(next).map(|(part, _)| part.start))
}

impl PlayerBar {
    /// Follow the clock between reports of the position, which only come once a second.
    pub(super) fn follow_song(&self, played: &Played) -> bool {
        if let Some(boundary) = self.boundary.take() {
            boundary.remove();
        }
        let recording = &played.recording;
        let position = played.position();
        let (current, next) = if played.in_progress() || played.state == State::PausedAtEnd {
            at(&recording.songs, position)
        } else {
            (None, None)
        };
        if let Some(next) = next
            && played.state == State::Playing
            && played.since.is_some()
        {
            let this = self.this.clone();
            let left = next.saturating_sub(position) + Duration::from_millis(1);
            let boundary = glib::timeout_add_local_once(left, move || {
                if let Some(bar) = this.upgrade() {
                    bar.boundary.take();
                    bar.show_time();
                }
            });
            self.boundary.set(Some(boundary));
        }
        recording.current.replace(current) != current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_song_starts_at_its_first_moment_and_leaves_out_the_gap_after_it() {
        let ms = Duration::from_millis;
        let first = Part {
            start: ms(20),
            end: Some(ms(501)),
        };
        let last = Part {
            start: ms(810),
            end: None,
        };
        let songs = [(first, ()), (last, ())];
        assert_eq!(at(&songs, ms(19)), (None, Some(ms(20))));
        assert_eq!(at(&songs, ms(20)), (Some(0), Some(ms(501))));
        assert_eq!(at(&songs, ms(501)), (None, Some(ms(810))));
        assert_eq!(at(&songs, ms(810)), (Some(1), None));
    }
}
