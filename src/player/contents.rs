//! What there is to choose from in a file: its chapters, and the tracks of a video.

use std::{path::Path, time::Duration};

use libmpv2::Mpv;

use super::{DiscMenu, Part, Playable, tracks, video_tracks};

/// What a file has, as far as libmpv tells once it has opened it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Contents {
    /// Whether it is a video, with a picture to show.
    pub picture: bool,
    /// Whether the disc can be navigated, and what the picture shows now.
    pub menu: DiscMenu,
    /// The titles of a disc, which are videos of their own, such as a concert and an interview. Older
    /// versions of libmpv do not tell.
    pub titles: Vec<DiscTitle>,
    /// Its chapters, in the order of their starts.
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

/// A video on a disc.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DiscTitle {
    /// Its number, from 0 on.
    pub number: i64,
    /// How long it is.
    pub length: Duration,
    /// Whether it is played.
    pub chosen: bool,
}

/// Ask for what this file has, which is open.
pub(super) fn read(mpv: &Mpv, file: &Playable) -> Contents {
    let picture = video_tracks(mpv).next().is_some();
    let of = |kind: Kind| -> Vec<_> {
        let tracks = tracks(mpv, kind.name()).filter(|_| picture);
        tracks
            .filter_map(|track| read_track(mpv, &track, &file.path))
            .collect()
    };
    Contents {
        picture,
        menu: DiscMenu::Unavailable,
        titles: titles(mpv),
        chapters: within(chapters(mpv), file.part),
        audio: of(Kind::Audio),
        subtitles: of(Kind::Subtitles),
    }
}

/// Keep the direct way to each title, even while the disc is opening its menu.
pub(super) fn menu(mpv: &Mpv, menu: DiscMenu) -> Contents {
    let mut titles = titles(mpv);
    for title in &mut titles {
        title.chosen = false;
    }
    Contents {
        picture: true,
        menu,
        titles,
        ..Contents::default()
    }
}

/// The titles that somebody would choose. The menu of the disc has no length.
fn titles(mpv: &Mpv) -> Vec<DiscTitle> {
    if !is_disc(mpv) {
        return Vec::new();
    }
    let count = mpv.get_property("edition-list/count").unwrap_or(0_i64);
    let chosen: Option<i64> = mpv.get_property("current-edition").ok();
    let titles = (0..count).filter_map(|number| {
        let length = title_length(&text(mpv, &format!("edition-list/{number}/title")))?;
        Some(DiscTitle {
            number,
            length,
            chosen: Some(number) == chosen,
        })
    });
    without_short(titles.collect())
}

/// Whether a disc plays one of its long videos, and not an introduction or a trailer.
pub(super) fn is_main_title(mpv: &Mpv) -> bool {
    is_long(&titles(mpv))
}

fn is_long(titles: &[DiscTitle]) -> bool {
    let longest = titles.iter().map(|title| title.length).max();
    titles
        .iter()
        .any(|title| title.chosen && Some(title.length * 2) >= longest)
}

/// Leave out short titles, unless there are no others. Discs have many that are empty, or a logo or a
/// warning.
fn without_short(mut titles: Vec<DiscTitle>) -> Vec<DiscTitle> {
    const SHORT: Duration = Duration::from_secs(10);
    let long = titles.iter().any(|title| title.length >= SHORT);
    titles.retain(|title| !long || title.chosen || title.length >= SHORT);
    titles
}

fn is_disc(mpv: &Mpv) -> bool {
    text(mpv, "current-demuxer").starts_with("disc")
}

/// The length in what libmpv calls a title of a disc, such as `title: 2 (01:02:03.000)`.
fn title_length(title: &str) -> Option<Duration> {
    let (_, rest) = title.split_once('(')?;
    let (length, _) = rest.split_once(')')?;
    let mut seconds = 0.0;
    for part in length.split(':') {
        seconds = seconds * 60.0 + part.parse::<f64>().ok()?;
    }
    let length = Duration::try_from_secs_f64(seconds).ok()?;
    (!length.is_zero()).then_some(length)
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

/// The chapters of a part. A single one is the part itself.
fn within(chapters: Vec<Chapter>, part: Option<Part>) -> Vec<Chapter> {
    let Some(part) = part else {
        return chapters;
    };
    let chapters = chapters.into_iter().filter_map(|chapter| {
        let start = part.place(chapter.start)?;
        Some(Chapter { start, ..chapter })
    });
    let chapters: Vec<_> = chapters.collect();
    if chapters.len() < 2 {
        Vec::new()
    } else {
        chapters
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_titles_are_left_out_if_there_are_others() {
        let titles = |lengths: &[u64], chosen| -> Vec<_> {
            let lengths = (0..).zip(lengths);
            let titles = lengths.map(|(number, length)| DiscTitle {
                number,
                length: Duration::from_millis(*length),
                chosen: number == chosen,
            });
            titles.collect()
        };
        let left = |lengths, chosen| -> Vec<_> {
            let titles = without_short(titles(lengths, chosen));
            titles.iter().map(|title| title.number).collect()
        };
        let lengths = [40, 9999, 7_200_000, 5000, 10_000, 95_000];
        assert_eq!(left(&lengths, 2), [2, 4, 5]);
        assert_eq!(left(&lengths, 1), [1, 2, 4, 5]);
        assert_eq!(left(&[40, 5000], 1), [0, 1]);
    }

    #[test]
    fn an_introduction_is_much_shorter_than_the_longest_title() {
        let long = |minutes: &[u64], chosen| {
            let titles = (0..).zip(minutes).map(|(number, minutes)| DiscTitle {
                number,
                length: Duration::from_mins(*minutes),
                chosen: Some(number) == chosen,
            });
            is_long(&titles.collect::<Vec<_>>())
        };
        // Such as a warning, a trailer, two copies of a concert, and an episode of an hour.
        let titles = [1, 4, 120, 120, 60];
        assert!([2, 3, 4].iter().all(|number| long(&titles, Some(*number))));
        assert!([0, 1].iter().all(|number| !long(&titles, Some(*number))));
        assert!(!long(&titles, None) && !long(&[], None));
    }
}
