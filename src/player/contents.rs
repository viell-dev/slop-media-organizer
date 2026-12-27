//! What there is to choose from in a file: its chapters, and the tracks of a video.

use std::{path::Path, time::Duration};

use libmpv2::Mpv;

use super::{tracks, video_tracks};

/// What a file has, as far as libmpv tells once it has opened it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Contents {
    /// Whether it is a video, with a picture to show.
    pub picture: bool,
    /// The chapters, by where they start.
    pub chapters: Vec<Chapter>,
    /// The sound tracks of a video.
    pub audio: Vec<Track>,
    /// The subtitles of a video.
    pub subtitles: Vec<Track>,
}

/// A part of a file, such as a song of a concert.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Chapter {
    /// Its name, which can be empty.
    pub title: String,
    /// Where it starts.
    pub start: Duration,
}

/// One of the tracks of a kind, of which only one is played at a time.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Track {
    /// Its number among those of its kind, from 1 on.
    pub number: i64,
    /// What it is called, which can be empty. Subtitles in a file of their own have the end of its
    /// name, such as `.en.srt`, or all of it if it does not start like that of the video.
    pub title: String,
    /// The code of its language, such as `eng`, or nothing.
    pub language: String,
    /// The short name of how its data is stored, such as `ac3`.
    pub codec: String,
    /// How many channels its sound has, if it is known to have any.
    pub channels: Option<u32>,
    /// Whether it is played.
    pub chosen: bool,
}

impl Track {
    /// Whether this is the same track, which can be played by now or no longer.
    #[must_use]
    pub fn is(&self, other: &Self) -> bool {
        let of = |track: &Self| Self {
            chosen: false,
            ..track.clone()
        };
        of(self) == of(other)
    }
}

/// The kinds of tracks with a choice.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    /// The sound of a video, in one language or another.
    Audio,
    /// The text over the picture.
    Subtitles,
}

impl Kind {
    pub(super) const ALL: [Self; 2] = [Self::Audio, Self::Subtitles];

    /// libmpv's property with the number of the track that is played.
    pub(super) const fn property(self) -> &'static str {
        match self {
            Self::Audio => "aid",
            Self::Subtitles => "sid",
        }
    }

    /// What libmpv calls such tracks.
    const fn name(self) -> &'static str {
        match self {
            Self::Audio => "audio",
            Self::Subtitles => "sub",
        }
    }
}

/// Ask for what the open file at `path` has.
pub(super) fn read(mpv: &Mpv, path: &Path) -> Contents {
    let picture = video_tracks(mpv).next().is_some();
    let of = |kind: Kind| -> Vec<_> {
        let tracks = tracks(mpv, kind.name()).filter(|_| picture);
        tracks
            .filter_map(|track| read_track(mpv, &track, path))
            .collect()
    };
    Contents {
        picture,
        chapters: chapters(mpv),
        audio: of(Kind::Audio),
        subtitles: of(Kind::Subtitles),
    }
}

fn chapters(mpv: &Mpv) -> Vec<Chapter> {
    let count = mpv.get_property("chapter-list/count").unwrap_or(0_i64);
    let chapters = (0..count).filter_map(|index| {
        let start = mpv.get_property(&format!("chapter-list/{index}/time"));
        Some(Chapter {
            title: text(mpv, &format!("chapter-list/{index}/title")),
            start: Duration::try_from_secs_f64(start.ok()?).ok()?,
        })
    });
    chapters.collect()
}

fn read_track(mpv: &Mpv, track: &str, path: &Path) -> Option<Track> {
    let channels = mpv.get_property::<i64>(&format!("{track}/demux-channel-count"));
    Some(Track {
        number: mpv.get_property(&format!("{track}/id")).ok()?,
        title: match text(mpv, &format!("{track}/external-filename")) {
            file if file.is_empty() => text(mpv, &format!("{track}/title")),
            file => name_beside(&file, path),
        },
        language: text(mpv, &format!("{track}/lang")),
        codec: text(mpv, &format!("{track}/codec")),
        channels: channels.ok().and_then(|channels| channels.try_into().ok()),
        chosen: mpv
            .get_property(&format!("{track}/selected"))
            .unwrap_or(false),
    })
}

/// The text of a property, which is empty if there is none.
fn text(mpv: &Mpv, property: &str) -> String {
    mpv.get_property(property).unwrap_or_default()
}

/// What tells this file beside a video from the others, which have the name of the video too.
fn name_beside(file: &str, video: &Path) -> String {
    let name = |path: &Path| path.file_name().unwrap_or_default().display().to_string();
    let (name, video) = (name(Path::new(file)), name(&video.with_extension("")));
    name.strip_prefix(&video).unwrap_or(&name).to_owned()
}
