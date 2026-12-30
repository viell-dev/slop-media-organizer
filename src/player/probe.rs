//! What can be known of a video without playing it.

use std::{path::Path, time::Duration};

use libmpv2::{Error, Mpv, events::Event};

use super::{
    english_reason, only_sound,
    opened::{self, News},
    source, tracks, video_tracks,
};
use crate::{
    disc::{self, Disc},
    issues::english_access_reason,
    tr_mark,
};

/// The length, the picture and the sound of a video, as far as they are known.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Video {
    pub length: Option<Duration>,
    /// The width and the height of the stored picture, in pixels.
    pub resolution: Option<(u32, u32)>,
    /// The samples per second of the first track with sound.
    pub rate: Option<u32>,
    pub channels: Option<u8>,
}

/// Look into the file at `path`, an absolute path. The error says why it cannot be played.
pub(crate) fn probe(path: &Path) -> Result<Video, String> {
    let disc = Disc::at(path).map_err(|error| english_access_reason(&error))?;
    let obstacle = || disc.as_ref()?.obstacle();
    look(path, disc.as_ref()).map_err(|reason| obstacle().map_or(reason, str::to_owned))
}

/// Whether the player can open this disc.
pub(crate) fn opens(disc: &Disc) -> bool {
    look(&disc.place, Some(disc)).is_ok()
}

fn look(path: &Path, disc: Option<&Disc>) -> Result<Video, String> {
    let mpv = Mpv::with_initializer(|options| {
        only_sound(&options)?;
        options.set_option("aid", "no")?;
        // Some MP4 files only have their resolution in the video itself, not in what describes it.
        options.set_option("demuxer-lavf-probe-info", "yes")?;
        options.set_option("ao", "null")
    });
    let failed = |error: &Error, cause| {
        disc.map_or_else(
            || english_reason(error),
            |disc| disc.failure(cause).to_owned(),
        )
    };
    let unknown = |error| failed(&error, None);
    let mpv = mpv.map_err(unknown)?;
    opened::wait(&mpv).map_err(unknown)?;
    opened::listen(&mpv, c"error").map_err(unknown)?;
    let address = source::set(&mpv, path, disc, None).map_err(unknown)?;
    mpv.command("loadfile", &[&address]).map_err(unknown)?;
    let (mut failure, mut cause) = (None, None);
    loop {
        // What it says about a failure can come after that.
        let wait = failure.as_ref().map_or(opened::FOREVER, |_| 0.0);
        match opened::next(&mpv, wait) {
            Some(News::Said(text)) => cause = cause.or_else(|| disc::cause(text)),
            Some(News::Opened(opened)) => {
                let video = read(&mpv);
                opened.go_on(&mpv);
                return Ok(video);
            }
            Some(News::Event(Err(error))) => failure = Some(error),
            Some(News::Event(Ok(Event::EndFile(_)))) => {
                return Err(tr_mark!(
                    // Translators: In “The file cannot be played: {reason}”. “It” is the file.
                    "it ended while it was opened"
                )
                .to_owned());
            }
            Some(News::Event(Ok(_))) => {}
            None => {
                if let Some(error) = &failure {
                    return Err(failed(error, cause));
                }
            }
        }
    }
}

fn read(mpv: &Mpv) -> Video {
    let number = |property: &str| {
        let number = mpv.get_property::<i64>(property).ok()?;
        u32::try_from(number).ok().filter(|number| *number > 0)
    };
    let picture = video_tracks(mpv).next();
    let sound = tracks(mpv, "audio").next();
    let of_sound = |property| number(&format!("{}/{property}", sound.as_ref()?));
    let length = mpv.get_property("duration").ok();
    Video {
        length: length.and_then(|length| Duration::try_from_secs_f64(length).ok()),
        resolution: picture.and_then(|track| {
            let width = number(&format!("{track}/demux-w"))?;
            Some((width, number(&format!("{track}/demux-h"))?))
        }),
        rate: of_sound("demux-samplerate"),
        channels: of_sound("demux-channel-count").and_then(|count| count.try_into().ok()),
    }
}
