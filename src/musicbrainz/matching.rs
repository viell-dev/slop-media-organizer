//! Make independent proposals, then resolve competing claims. Never shift later tracks to
//! fill a gap, or settle a tie by which file happened to come first. The order of the files only
//! counts if all of them fit all tracks one by one.

use super::Track;
use crate::tags::Field;

/// How far the lengths of a file and its track can be apart, in milliseconds, for a match by
/// nothing but a number or the order.
const FITS: u64 = 10_000;

/// The score of a match by nothing but the length.
const LENGTH: u8 = 3;

/// Evidence available locally for one selected file or subtrack.
#[derive(Clone, Debug, Default)]
pub struct Song {
    /// Existing release track ID, if any.
    pub track: String,
    /// Existing recording ID, if any.
    pub recording: String,
    /// One-based disc number.
    pub disc: Option<usize>,
    /// Numeric track position.
    pub position: Option<usize>,
    /// Title as currently edited.
    pub title: String,
    /// Length in milliseconds.
    pub length: Option<u64>,
}

fn normalized(title: &str) -> String {
    title
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn unique(mut indices: impl Iterator<Item = usize>) -> Option<usize> {
    let first = indices.next()?;
    indices.next().is_none().then_some(first)
}

impl Song {
    // IDs outrank all other evidence. For ordinary matches prefer a title to a number,
    // using proximity only within a few seconds. A number alone with a bad length is suspect.
    fn proposal(&self, tracks: &[Track], titles: &[String]) -> Option<(usize, u8)> {
        if !self.track.is_empty()
            && let Some(i) = unique(
                tracks
                    .iter()
                    .enumerate()
                    .filter_map(|(i, t)| t.id.eq_ignore_ascii_case(&self.track).then_some(i)),
            )
        {
            return Some((i, 100));
        }
        if !self.recording.is_empty()
            && let Some(i) = unique(tracks.iter().enumerate().filter_map(|(i, t)| {
                t.recording
                    .eq_ignore_ascii_case(&self.recording)
                    .then_some(i)
            }))
        {
            return Some((i, 90));
        }
        let title = normalized(&self.title);
        let mut best = 0;
        let mut choice = None;
        for (i, t) in tracks.iter().enumerate() {
            if self.disc.is_some_and(|disc| disc != t.disc) {
                continue;
            }
            let delta = self.length.zip(t.length).map(|(a, b)| a.abs_diff(b));
            let mut score = 0;
            if !title.is_empty() && title == titles[i] {
                score += 12;
            }
            if self.position == Some(t.position) && delta.is_none_or(|d| d <= FITS) {
                score += if self.disc.is_some() { 8 } else { 6 };
            }
            if delta.is_some_and(|d| d <= 2000) {
                score += LENGTH;
            }
            if score > best {
                best = score;
                choice = Some((i, score));
            } else if score == best {
                choice = None;
            }
        }
        choice
    }

    /// Whether the disc, an ID or the title is that of another track than this one. Several tracks
    /// can have the same title or recording.
    fn is_not(&self, track: usize, tracks: &[Track], titles: &[String]) -> bool {
        let is_other =
            |matches: &dyn Fn(usize) -> bool| !matches(track) && (0..tracks.len()).any(matches);
        let title = normalized(&self.title);
        self.disc.is_some_and(|disc| disc != tracks[track].disc)
            || !self.track.is_empty()
                && is_other(&|i| tracks[i].id.eq_ignore_ascii_case(&self.track))
            || !self.recording.is_empty()
                && is_other(&|i| tracks[i].recording.eq_ignore_ascii_case(&self.recording))
            || !title.is_empty() && is_other(&|i| titles[i] == title)
    }
}

/// A track index per file. Equal claims stay unassigned for the user to decide.
#[must_use]
pub fn match_tracks(songs: &[Song], tracks: &[Track]) -> Vec<Option<usize>> {
    let titles: Vec<_> = tracks
        .iter()
        .map(|t| {
            t.tags
                .get(&Field::Title)
                .and_then(|v| v.first())
                .map_or_else(String::new, |s| normalized(s))
        })
        .collect();
    let proposals = songs.iter().map(|song| song.proposal(tracks, &titles));
    let proposals: Vec<_> = proposals.collect();
    let mut claims = vec![(0, None); tracks.len()];
    for (file, proposal) in proposals.iter().enumerate() {
        if let Some((i, score)) = *proposal {
            let (best, owner) = &mut claims[i];
            if score > *best {
                *best = score;
                *owner = Some(file);
            } else if score == *best {
                *owner = None;
            }
        }
    }
    let mut matches = vec![None; songs.len()];
    for (i, (_, file)) in claims.into_iter().enumerate() {
        if let Some(file) = file {
            matches[file] = Some(i);
        }
    }
    // Whether a file can be the track at its place. A claim to another one counts against that also
    // if it was lost, unless it was by the length alone, which several tracks can have.
    let fits = |place: usize| {
        let song = &songs[place];
        let lengths = song.length.zip(tracks[place].length);
        let claims_other = proposals[place].is_some_and(|(track, score)| {
            track != place && (score > LENGTH || matches[place].is_some())
        });
        lengths.is_some_and(|(a, b)| a.abs_diff(b) <= FITS)
            && !claims_other
            && !song.is_not(place, tracks, &titles)
    };
    if songs.len() == tracks.len() && (0..tracks.len()).all(fits) {
        return (0..tracks.len()).map(Some).collect();
    }
    matches
}
