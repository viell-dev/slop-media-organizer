//! The order in which a shuffled playlist plays its songs.

use std::{cell::OnceCell, collections::HashSet, ops::Range};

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
    /// What comes after the end of this loop, once that was looked at.
    following: OnceCell<Box<Self>>,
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
            ..Self::default()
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
            following: OnceCell::new(),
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

    /// The next song, if one is left. In a playlist that repeats, with this many songs in
    /// `total`, one comes after the end too.
    pub(super) fn next(&self, total: Option<u32>) -> Option<RecordId> {
        let order = match total {
            Some(total) if self.is_over() => self
                .following
                .get_or_init(|| Box::new(self.after_end(total))),
            _ => self,
        };
        order.songs.get(order.played).copied()
    }

    /// Go to the song that [`next`](Self::next) last returned. Returns whether what comes after
    /// the end of this loop has begun.
    pub(super) fn advance(&mut self) -> bool {
        let following = self.following.take().filter(|_| self.is_over());
        let over = following.is_some();
        if let Some(following) = following {
            *self = *following;
        }
        self.played += 1;
        self.asked = self.asked.saturating_sub(1);
        over
    }

    /// Go back to the song before the last one that was played, or to that one itself if it is
    /// not the current one any more. What follows stays as it is.
    pub(super) fn go_back(&mut self, current: bool) -> Option<RecordId> {
        let played = self.played.checked_sub(usize::from(current))?;
        let song = self.songs[..played].last().copied()?;
        // Going on again comes to the same songs.
        self.asked += self.played - played;
        self.played = played;
        self.following.take();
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
        self.following.take();
    }

    /// Add a song at a random place among those that are left.
    pub(super) fn add(&mut self, song: RecordId) {
        let place = fastrand::usize(self.played + self.asked..=self.songs.len());
        self.songs.push(song);
        // The order of those left is random, so that another one can take the last place.
        let last = self.songs.len() - 1;
        self.songs.swap(place, last);
        self.following.take();
    }

    /// Add songs to be played next, in this order, or right behind one of those that were asked for.
    pub(super) fn add_next(&mut self, songs: Range<u32>, behind: Option<RecordId>) {
        let mut asked = self.songs[self.played..self.played + self.asked].iter();
        let before = asked.position(|&song| Some(song) == behind);
        let next = self.played + before.map_or(0, |place| place + 1);
        self.asked += songs.len();
        self.songs.splice(next..next, songs.map(RecordId));
        self.following.take();
    }

    /// What comes after every song was played: those of the playlist that were not in the loop, or
    /// else another loop. That one keeps the last songs of this loop from coming first.
    fn after_end(&self, total: u32) -> Self {
        let mut songs = self.songs.clone();
        let had: HashSet<_> = songs.iter().copied().collect();
        let missing = (0..total).map(RecordId).filter(|song| !had.contains(song));
        let mut missing: Vec<_> = missing.collect();
        if !missing.is_empty() {
            fastrand::shuffle(&mut missing);
            songs.append(&mut missing);
            return Self {
                songs,
                played: self.played,
                ..Self::default()
            };
        }
        let apart = apart(songs.len());
        let last = songs.split_off(songs.len() - apart);
        fastrand::shuffle(&mut songs);
        let mut rest = songs.split_off(apart);
        rest.extend(last);
        fastrand::shuffle(&mut rest);
        songs.append(&mut rest);
        Self {
            songs,
            ..Self::default()
        }
    }

    /// The loop in a playlist that has its songs elsewhere now, or not any more.
    pub(super) fn moved(&self, now: impl Fn(RecordId) -> Option<RecordId>) -> Self {
        let kept = |songs: &[RecordId]| songs.iter().filter(|&&song| now(song).is_some()).count();
        Self {
            songs: self.songs.iter().filter_map(|&song| now(song)).collect(),
            played: kept(&self.songs[..self.played]),
            asked: kept(&self.songs[self.played..self.played + self.asked]),
            following: OnceCell::new(),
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
