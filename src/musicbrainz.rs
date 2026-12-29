//! Look up one release at a time. Only the search terms, a table of contents or a release ID
//! cross the network. Matching and choosing edits are entirely local.

mod client;
mod matching;
mod read;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use crate::tags::Field;
pub use client::{Client, Request};
pub use matching::{Song, match_tracks};

/// Tags as distinct values, including the stored form of a split under its own key.
pub type Values = BTreeMap<Field, Vec<String>>;

/// One edition in the list of results.
#[derive(Clone, Debug, Default)]
pub struct Edition {
    /// The release ID, also used to open the website.
    pub id: String,
    /// Values common to every track on the release.
    pub tags: Values,
    /// The disambiguation note.
    pub note: String,
    /// Media in disc order, with their track counts.
    pub media: Vec<(String, usize)>,
    /// Total tracks, including those absent from an incomplete answer.
    pub count: usize,
    /// Relevance according to the search service.
    pub score: usize,
}

impl Edition {
    /// The public page for this edition.
    #[must_use]
    pub fn website(&self) -> String {
        format!("https://musicbrainz.org/release/{}", self.id)
    }
}

/// A track on a particular edition. Recording IDs alone need not be unique.
#[derive(Clone, Debug, Default)]
pub struct Track {
    /// Release track ID.
    pub id: String,
    /// Recording ID.
    pub recording: String,
    /// One-based medium number.
    pub disc: usize,
    /// Position on that medium, zero for a hidden track.
    pub position: usize,
    /// Printed number, for example A1.
    pub number: String,
    /// Duration in milliseconds.
    pub length: Option<u64>,
    /// Tags specific to this track or disc.
    pub tags: Values,
}

/// The selected edition and all its tracks.
#[derive(Clone, Debug)]
pub struct Release {
    /// The heading and shared tags.
    pub edition: Edition,
    /// The available tracks, in disc and track order.
    pub tracks: Vec<Track>,
    /// Whether a medium has fewer regular tracks than advertised.
    pub incomplete: bool,
}

/// Answer to a search or a lookup by ID.
#[derive(Debug)]
pub enum Answer {
    /// A page of results and how to ask for the next one.
    Page(Vec<Edition>, Option<Request>),
    /// A complete lookup.
    Release(Release),
}
