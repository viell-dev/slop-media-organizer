//! What libmpv opens: files by their address, and discs by what they are.

use std::{ffi::CStr, fs::File, io, path::Path, time::Duration};

use libmpv2::{Error, Mpv, mpv_error};

use super::stream::{self, Stream};
use crate::{
    cd,
    disc::Disc,
    paths::for_player,
    tags::{Container, hidden_start, is_on_cd, number_on_cd},
};

/// How far the clock in the videos of a Blu-ray disc goes until it starts over, in seconds. libmpv
/// adds that to the position in a title that has parts with clocks of their own.
const ROUND: f64 = 8_589_934_592.0 / 90_000.0;

/// How close to the end of a title a jump back is a new start of it, and how far the jump goes, in
/// seconds.
const END: i64 = 3;
const BACK: i64 = 2;

/// Windows has no files with the sound of a music CD.
type CdSong = cd::Song<cd::Drive>;

impl Stream for CdSong {
    const NAME: &CStr = c"cd";

    fn open(path: &Path) -> io::Result<Self> {
        let number = number_on_cd(path).zip(path.parent());
        let (number, folder) = number.ok_or(io::ErrorKind::NotFound)?;
        Self::open(folder, number)
    }

    fn size(&self) -> u64 {
        self.size()
    }
}

/// Whether a path is that of a song that libmpv can only read through this program.
fn is_own(path: &Path) -> bool {
    cfg!(windows) && is_on_cd(path)
}

/// Let libmpv open the [addresses](address) that only this program knows.
pub(super) fn add_own(mpv: &Mpv) -> Result<(), Error> {
    if cfg!(windows) {
        stream::add::<CdSong>(mpv)?;
    }
    Ok(())
}

/// Find out why a file cannot be opened, if so.
pub(super) fn check(path: &Path) -> io::Result<()> {
    if is_own(path) {
        <CdSong as Stream>::open(path).map(drop)
    } else {
        File::open(path).map(drop)
    }
}

/// The address of a file.
pub(super) fn address(path: &Path) -> String {
    if is_own(path) {
        let name = CdSong::NAME.to_string_lossy();
        return format!("{name}://{}", path.display());
    }
    match (hidden_start(path), path.to_str()) {
        (Some(start), Some(path)) => format!("lavf://subfile,,start,{start},end,0,,:{path}"),
        _ => for_player(path),
    }
}

/// Open a file, or a Blu-ray disc at its menus, with how many bytes of a video to look at for its
/// streams. Only Blu-ray has to open again for its menus.
pub(super) fn play(
    mpv: &Mpv,
    path: &Path,
    disc: Option<&Disc>,
    title: Option<i64>,
    menu: Option<u64>,
) -> Result<(), Error> {
    let address = set(mpv, path, disc, title)?;
    if let Some(look) = menu {
        let look = format!("demuxer-lavf-probesize={look}");
        mpv.command("loadfile", &["bd://menu", "replace", "-1", &look])
    } else {
        mpv.command("loadfile", &[&address])
    }
}

/// How many bytes of a video to look at for its streams, if the menus of a Blu-ray disc with this
/// size play it, and one of its titles has this length. That is about a second.
///
/// The list of the streams comes every tenth of a second. If a menu goes on in the middle of a film,
/// a shorter look can miss it, and with it the picture. Looking too far into a short video crosses its
/// end and shows the menu again before a single picture has been shown.
pub(super) fn look(size: u64, length: Duration) -> u64 {
    // The upper limit is what FFmpeg looks at by default.
    (size / length.as_secs().max(1)).clamp(64 << 10, 5_000_000)
}

/// Have libmpv take what it opens next for this disc, with this one of its titles or the main one,
/// or for a file. Return its address.
pub(super) fn set(
    mpv: &Mpv,
    path: &Path,
    disc: Option<&Disc>,
    title: Option<i64>,
) -> Result<String, Error> {
    let (demuxer, title) = match (disc, title) {
        (None, _) => ("lavf", "auto".to_owned()),
        (Some(_), None) => ("+disc", "auto".to_owned()),
        (Some(_), Some(title)) => ("+disc", title.to_string()),
    };
    mpv.set_property("demuxer", demuxer)?;
    // The property without `options/` is about the file that is open, which can still be closing.
    mpv.set_property("options/edition", title.as_str())?;
    mpv.set_property("end", "none")?;
    let dvd = disc.is_some_and(|disc| disc.kind == Container::Dvd);
    // In a short title, a longer look goes over its end to the menu of the disc.
    let look = if dvd { 0.5 } else { 0.0 };
    mpv.set_property("demuxer-lavf-analyzeduration", look)?;
    let Some(disc) = disc else {
        return Ok(address(path));
    };
    // The libraries for discs take no address, and the bindings only take Unicode.
    let place = disc.device();
    let place = place.to_str();
    let place = place.ok_or(Error::Raw(mpv_error::LoadingFailed))?;
    let (device, address) = if dvd {
        ("dvd-device", "dvd://")
    } else {
        ("bluray-device", "bd://")
    };
    mpv.set_property(device, place)?;
    Ok(address.to_owned())
}

/// A title of a disc that is played.
///
/// libmpv does not stop at the end of a title of a DVD. Up to 0.40 it goes on with what the disc has
/// next, which can be the same title again, and later versions with the menu of the disc.
#[derive(Debug)]
pub(super) struct Title {
    dvd: bool,
    /// How long it is. Later, libmpv makes a longer one of what it has found.
    pub length: Duration,
    /// Its number, where libmpv knows several.
    number: Option<i64>,
    /// The second that was reported last, unless there was a jump since.
    last: Option<i64>,
}

impl Title {
    /// Take the title that libmpv has just opened, and have it end where it does.
    pub fn opened(mpv: &Mpv, disc: &Disc) -> Result<Self, Error> {
        let title = Self::current(mpv, disc);
        if title.dvd && !title.length.is_zero() {
            mpv.set_property("end", title.length.as_secs_f64().to_string().as_str())?;
        }
        Ok(title)
    }

    /// In interactive playback the disc decides what comes after this title.
    pub fn current(mpv: &Mpv, disc: &Disc) -> Self {
        let length = mpv.get_property("duration").unwrap_or(0.0);
        Self {
            dvd: disc.kind == Container::Dvd,
            length: Duration::try_from_secs_f64(length).unwrap_or_default(),
            number: mpv.get_property("current-edition").ok(),
            last: None,
        }
    }

    /// The position that this one of libmpv is, in seconds.
    pub fn position(&self, reported: f64) -> f64 {
        let position = if reported < ROUND {
            reported
        } else {
            reported - ROUND
        };
        position.min(self.length.as_secs_f64())
    }

    /// Where a jump to this position goes. Right before the end, it would go to the menu.
    pub fn target(&self, position: Duration) -> Duration {
        let rest = Duration::from_secs(self.dvd.into());
        position.min(self.length.saturating_sub(rest))
    }

    /// There was a jump, whose new position comes later.
    pub fn jump(&mut self) {
        self.last = None;
    }

    /// Whether libmpv has gone on to something else, as this property tells, which now has another
    /// value.
    pub fn is_over(&mut self, property: &str, value: i64) -> bool {
        if property == "current-edition" {
            return self.dvd && self.number.is_some_and(|number| number != value);
        }
        if property != "time-pos" {
            return false;
        }
        let before = self.last.replace(value).unwrap_or(value);
        let length = i64::try_from(self.length.as_secs()).unwrap_or(i64::MAX);
        self.dvd && before - value >= BACK && before + END >= length
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title(dvd: bool, seconds: u64) -> Title {
        Title {
            dvd,
            length: Duration::from_secs(seconds),
            number: Some(1),
            last: None,
        }
    }

    #[test]
    fn a_dvd_title_is_over_where_the_player_goes_on() {
        let mut main = title(true, 6000);
        for (property, value, over) in [
            ("time-pos", 2, false),
            ("time-pos", 5998, false),
            ("duration", 7, false),
            ("time-pos", 5997, false),
            ("time-pos", 0, true),
            // The clock can go back a little within a title, and nothing else is the end.
            ("time-pos", 3000, false),
            ("time-pos", 2000, false),
            ("current-edition", 1, false),
            ("current-edition", 7, true),
        ] {
            assert_eq!(main.is_over(property, value), over, "{property} {value}");
        }
        main.is_over("time-pos", 5999);
        main.jump();
        assert!(!main.is_over("time-pos", 0), "the user went there");
        assert_eq!(
            main.target(Duration::from_mins(150)),
            Duration::from_secs(5999)
        );
    }

    #[test]
    fn the_clock_of_a_blu_ray_disc_can_start_over() {
        let mut main = title(false, 7000);
        for (reported, position) in [(0.0, 0), (6999.0, 6999), (95_449.0, 5), (102_500.0, 7000)] {
            let position = Duration::from_secs(position);
            let found = Duration::from_secs_f64(main.position(reported));
            assert!(
                found.abs_diff(position) < Duration::from_secs(1),
                "{reported}"
            );
        }
        assert!(!main.is_over("time-pos", 6999));
        assert!(!main.is_over("time-pos", 0));
        assert!(!main.is_over("current-edition", 2));
    }
}
