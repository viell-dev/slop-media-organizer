//! The order in which a shuffled playlist plays its songs.

use std::{collections::HashSet, ops::Range};

use crate::grid::RecordId;

/// One loop through a playlist, in which each song comes at most once.
#[derive(Debug, Default)]
pub(super) struct Loop {
    /// The songs that were played, in that order, and then those that are left.
    songs: Vec<RecordId>,
    /// How many were played.
    played: usize,
    /// How many of those left keep their places, as what comes next was asked for.
    asked: usize,
}

impl Loop {
    /// Start with a song, if one is given, and go on with others in a random order.
    pub(super) fn begin(first: Option<RecordId>, others: Range<u32>) -> Self {
        let mut order: Vec<_> = others.map(RecordId).collect();
        fastrand::shuffle(&mut order);
        let mut songs: Vec<_> = first.into_iter().collect();
        songs.append(&mut order);
        Self {
            songs,
            played: usize::from(first.is_some()),
            asked: 0,
        }
    }

    /// Go on with an order of some of a playlist's songs. Returns `None` if it cannot be one.
    pub(super) fn resume(
        songs: Vec<RecordId>,
        played: usize,
        asked: usize,
        total: u32,
    ) -> Option<Self> {
        let mut seen = HashSet::new();
        let left = songs.len().checked_sub(played)?;
        let valid = asked <= left
            && songs
                .iter()
                .all(|&song| song.0 < total && seen.insert(song));
        valid.then_some(Self {
            songs,
            played,
            asked,
        })
    }

    pub(super) fn songs(&self) -> &[RecordId] {
        &self.songs
    }

    pub(super) const fn played(&self) -> usize {
        self.played
    }

    pub(super) const fn asked(&self) -> usize {
        self.asked
    }

    pub(super) fn last_played(&self) -> Option<RecordId> {
        self.songs[..self.played].last().copied()
    }

    /// Whether every song was played.
    pub(super) fn is_over(&self) -> bool {
        self.played == self.songs.len()
    }

    /// Go to the next song, if one is left.
    pub(super) fn advance(&mut self) -> Option<RecordId> {
        let next = self.songs.get(self.played).copied()?;
        self.played += 1;
        self.asked = self.asked.saturating_sub(1);
        Some(next)
    }

    /// Go back to the song before the last one that was played, or to that one itself if it is
    /// not the current one any more. What follows stays as it is.
    pub(super) fn go_back(&mut self, current: bool) -> Option<RecordId> {
        let played = self.played.checked_sub(usize::from(current))?;
        let song = self.songs[..played].last().copied()?;
        // Going on again comes to the same songs.
        self.asked += self.played - played;
        self.played = played;
        Some(song)
    }

    /// Play a song of the playlist now, wherever it is in the loop, and go on from there.
    pub(super) fn play(&mut self, song: RecordId) {
        if let Some(index) = self.songs.iter().position(|&other| other == song) {
            self.songs.remove(index);
            if index < self.played {
                self.played -= 1;
            } else if index < self.played + self.asked {
                self.asked -= 1;
            }
        }
        self.songs.insert(self.played, song);
        self.played += 1;
    }

    /// Add a song at a random place among those that are left.
    pub(super) fn add(&mut self, song: RecordId) {
        let place = fastrand::usize(self.played + self.asked..=self.songs.len());
        self.songs.push(song);
        // The order of those left is random, so that another one can take the last place.
        let last = self.songs.len() - 1;
        self.songs.swap(place, last);
    }

    /// Add songs to be played next, in this order.
    pub(super) fn add_next(&mut self, songs: Range<u32>) {
        self.asked += songs.len();
        let next = self.played..self.played;
        self.songs.splice(next, songs.map(RecordId));
    }

    /// Go on after every song was played: with those of the playlist that were not in the loop, or
    /// else with another loop. That one keeps the last songs of this loop from coming first.
    pub(super) fn go_on(&mut self, total: u32) {
        let had: HashSet<_> = self.songs.iter().copied().collect();
        let missing = (0..total).map(RecordId).filter(|song| !had.contains(song));
        let mut missing: Vec<_> = missing.collect();
        if !missing.is_empty() {
            fastrand::shuffle(&mut missing);
            self.songs.append(&mut missing);
            return;
        }
        let apart = apart(self.songs.len());
        let last = self.songs.split_off(self.songs.len() - apart);
        fastrand::shuffle(&mut self.songs);
        let mut rest = self.songs.split_off(apart);
        rest.extend(last);
        fastrand::shuffle(&mut rest);
        self.songs.append(&mut rest);
        self.played = 0;
        self.asked = 0;
    }

    /// The loop in a playlist that has its songs elsewhere now, or not any more.
    pub(super) fn moved(&self, now: impl Fn(RecordId) -> Option<RecordId>) -> Self {
        let kept = |songs: &[RecordId]| songs.iter().filter(|&&song| now(song).is_some()).count();
        Self {
            songs: self.songs.iter().filter_map(|&song| now(song)).collect(),
            played: kept(&self.songs[..self.played]),
            asked: kept(&self.songs[self.played..self.played + self.asked]),
        }
    }
}

/// How many songs at the end of a loop are not among as many at the start of the next one. With
/// more of a short playlist, the next loop would hardly be in another order.
fn apart(songs: usize) -> usize {
    if songs < 2 {
        0
    } else {
        (songs / 3).clamp(1, 3)
    }
}
