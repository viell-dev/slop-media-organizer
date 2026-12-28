//! Playing a part of a file, such as one song of an album that is a single file.
//!
//! libmpv starts and ends where it is told. If the next song is the part right after the current
//! one, it just plays on, so that nothing can be heard of the border between them.

use std::time::Duration;

use libmpv2::{Error, Mpv};

use super::Playable;

/// How long before the end of a part libmpv can have dealt with that end. What follows is opened
/// as another file from then on.
pub(super) const DECIDED: Duration = Duration::from_millis(500);

/// How far a chapter can start before a part and still be the start of it. Its time can come from
/// somewhere else in the file.
const NEAR: Duration = Duration::from_millis(100);

/// From where to where a file is played.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Part {
    /// Its first moment in the file.
    pub start: Duration,
    /// The first moment after it, or nothing if it goes to the end of the file.
    pub end: Option<Duration>,
}

impl Part {
    /// How long it is in a file of this length, if either is known.
    #[must_use]
    pub fn length(self, whole: Option<Duration>) -> Option<Duration> {
        let end = self.end.into_iter().chain(whole).min()?;
        Some(end.saturating_sub(self.start))
    }

    /// Where something at this position of the file is within the part, if it is.
    pub(super) fn place(self, position: Duration) -> Option<Duration> {
        let position = position + NEAR;
        let inside = position >= self.start && self.end.is_none_or(|end| position < end);
        inside.then(|| position.saturating_sub(self.start + NEAR))
    }
}

impl Playable {
    /// Whether another one is the part of the same file that starts where this one ends.
    pub(super) fn goes_on_in(&self, next: &Self) -> bool {
        let end = self.part.and_then(|part| part.end);
        let start = next.part.map(|part| part.start);
        end.is_some() && end == start && self.path == next.path
    }
}

/// A moment as libmpv reads it. It takes the sample before a moment that is between two of them, and
/// a moment that is that of a sample can be rounded down.
fn seconds(moment: Duration) -> String {
    let shift = Duration::from_micros(1);
    (moment + shift).as_secs_f64().to_string()
}

/// Have libmpv play what is wanted of the file that it has just opened, which can be all of it.
pub(super) fn choose(mpv: &Mpv, file: &Playable) -> Result<(), Error> {
    let start = file.part.map_or(Duration::ZERO, |part| part.start) + file.from;
    if file.part.is_some() || !start.is_zero() {
        mpv.set_property("file-local-options/start", seconds(start).as_str())?;
    }
    if file.part.is_none() {
        return Ok(());
    }
    set_end(mpv, file.part)
}

/// Have libmpv play the open file to the end of this part.
pub(super) fn set_end(mpv: &Mpv, part: Option<Part>) -> Result<(), Error> {
    let end = part.and_then(|part| part.end);
    let end = end.map_or_else(|| "none".to_owned(), seconds);
    mpv.set_property("file-local-options/end", end.as_str())
}

#[cfg(test)]
mod tests;
