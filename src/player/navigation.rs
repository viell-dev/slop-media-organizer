//! Interactive playback of discs. Menu and title changes take place inside a single file.
//! Until the user asks for a menu, a title still has a definite end.

use std::{
    cell::Cell,
    fs,
    time::{Duration, Instant},
};

use libmpv2::{Error, Format, Mpv};

use super::{Container, Engine, Event, Stage, Title, contents, source};
use crate::{disc, tr};

pub(super) fn no_menu() -> &'static str {
    tr!("Could not open the disc menu. You can still play titles directly.")
}

/// What the player can do with the menu of a disc.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DiscMenu {
    /// An ordinary file, or a player without disc navigation.
    #[default]
    Unavailable,
    /// The player can ask the disc for its menu.
    Available,
    /// Waiting for the disc to open in menu mode. A title can still be chosen.
    Opening,
    /// The disc controls playback, but no menu is on screen.
    Playing,
    /// The disc accepts input, also for a pop-up over a playing video.
    Shown,
}

/// Commands for the disc in the player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DiscAction {
    /// Move to the button above.
    Up,
    /// Move to the button below.
    Down,
    /// Move to the left.
    Left,
    /// Move to the right.
    Right,
    /// Activate the selected button.
    Select,
    /// Return to the video or the previous menu.
    Back,
    /// Point within the whole drawing area, from zero to one on either axis.
    Point(f64, f64),
    /// Click at a position given as for [`Point`](Self::Point).
    Click(f64, f64),
}

pub(super) fn supported(mpv: &Mpv) -> bool {
    mpv.get_property::<bool>("options/disc-menu").is_ok()
}

pub(super) fn observe(mpv: &Mpv) -> Result<(), Error> {
    if supported(mpv) {
        mpv.observe_property("disc-menu-active", Format::Flag, 0)?;
        for name in ["chapter-list/count", "track-list/count"] {
            mpv.observe_property(name, Format::Int64, 0)?;
        }
        for name in ["aid", "sid"] {
            mpv.observe_property(name, Format::String, 0)?;
        }
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Navigation {
    fallback: Cell<Option<&'static str>>,
    active: bool,
    edition: Option<i64>,
    pending: Option<Pending>,
    /// Whether the menu that the user asked for has yet to come after the introductions of the disc.
    awaited: bool,
    /// How many bytes of a video on a Blu-ray disc to [look at](source::look).
    pub(super) look: u64,
}

#[derive(Clone, Copy)]
enum Request {
    Popup,
    Top,
}

/// A request that has no answer yet.
#[derive(Clone, Copy)]
struct Pending {
    until: Instant,
    /// What to ask for if this one brings nothing.
    then: Option<Request>,
}

impl Navigation {
    // mpv 0.42 gives no property or event for these two fallbacks to the main title.
    pub(super) fn warning(&self, text: &str) {
        if text.contains("This disc uses BD-J menus") {
            self.fallback.set(Some(tr!(
                "This disc needs Java and BD-J support in libbluray for its menus. Playing the \
                 main title."
            )));
        } else if text.contains("playing without menus") {
            self.fallback.set(Some(no_menu()));
        }
    }

    pub(super) fn fallback(&self) -> Option<&'static str> {
        self.fallback.get()
    }

    // mpv can accept a command even if there is no such menu. Give Blu-ray time to
    // show it before trying the other one, without blocking the player thread.
    fn request(&mut self, mpv: &Mpv, request: Request, then: Option<Request>) -> Duration {
        let (name, seconds) = match request {
            Request::Popup => ("popup", 1),
            // Unlike a pop-up, the Blu-ray top menu can start a different video.
            // Even from a local folder that can take more than a second.
            Request::Top => ("menu", 5),
        };
        let _ = mpv.command("discnav", &[name]);
        let wait = Duration::from_secs(seconds);
        let until = Instant::now() + wait;
        self.pending = Some(Pending { until, then });
        wait
    }
}

impl Engine {
    pub(super) fn menu(&self) -> DiscMenu {
        match &self.navigation {
            None => DiscMenu::Available,
            Some(nav) if nav.active => DiscMenu::Shown,
            Some(_) => DiscMenu::Playing,
        }
    }

    pub(super) fn in_menu(&self) -> bool {
        self.menu() == DiscMenu::Shown
    }

    pub(super) fn open_menu(&mut self, send: &impl Fn(u64, Event)) -> Result<(), Error> {
        let Some(disc) = &self.disc else {
            return Ok(());
        };
        if self.running.is_none() || !supported(&self.mpv) {
            return Ok(());
        }
        if disc.kind == Container::Dvd {
            if !dvd_menu(&self.mpv)? {
                send(self.number, Event::NoMenu(no_menu()));
                return Ok(());
            }
            self.mpv.set_property("end", "none")?;
            self.navigation.get_or_insert_default();
            self.seeking = None;
            return self.refresh_disc(false, send);
        }
        if let Some(nav) = &mut self.navigation {
            // Wait until mpv reports the menu. The property already has it now, but if it is
            // closed again before mpv looks, no change is ever reported.
            if nav.active {
                nav.request(&self.mpv, Request::Top, None);
            } else {
                nav.request(&self.mpv, Request::Popup, Some(Request::Top));
            }
            self.seeking = None;
            return Ok(());
        }
        // Blu-ray only accepts navigation if it was opened in that mode. Let the
        // disc start with its introductions, which can come before the first menu.
        let menu = contents::menu(&self.mpv, DiscMenu::Opening);
        let path = &self.file.path;
        let size = disc::size(path, fs::metadata(path).map_or(0, |stat| stat.len()));
        let navigation = Navigation {
            awaited: true,
            look: source::look(size, self.whole_length().unwrap_or_default()),
            ..Navigation::default()
        };
        self.close_file()?;
        self.file.from = Duration::ZERO;
        self.navigation = Some(navigation);
        send(self.number, Event::Opened(menu));
        send(self.number, Event::Sought(Duration::ZERO));
        self.start_file(None)
    }

    pub(super) fn await_menu(
        &mut self,
        send: &impl Fn(u64, Event),
    ) -> Result<Option<Duration>, Error> {
        let Some(nav) = self
            .navigation
            .as_mut()
            .filter(|_| self.stage == Stage::Playing)
        else {
            return Ok(None);
        };
        let Some(pending) = nav.pending else {
            return Ok(None);
        };
        if let Some(left) = pending.until.checked_duration_since(Instant::now()) {
            return Ok(Some(left));
        }
        nav.pending = None;
        if self.mpv.get_property("disc-menu-active").unwrap_or(false) {
            self.refresh_disc(false, send)?;
            return Ok(None);
        }
        if let Some(request) = pending.then {
            return Ok(Some(nav.request(&self.mpv, request, None)));
        }
        // Many discs do not let anybody skip an introduction. The menu comes after it.
        if !nav.awaited {
            send(self.number, Event::NoMenu(no_menu()));
        }
        Ok(None)
    }

    // Edition, duration, chapters and tracks can arrive in separate events in any order.
    // Read what is current once per batch, including after a change of sound format.
    pub(super) fn refresh_disc(
        &mut self,
        restarted: bool,
        send: &impl Fn(u64, Event),
    ) -> Result<(), Error> {
        let (Some(nav), Some(disc)) = (&mut self.navigation, &self.disc) else {
            return Ok(());
        };
        let active = self.mpv.get_property("disc-menu-active").unwrap_or(false);
        let dvd = disc.kind == Container::Dvd;
        if dvd && nav.active && !active && !restarted {
            return Ok(());
        }
        let edition = if active {
            nav.pending = None;
            None
        } else {
            self.mpv.get_property("current-edition").ok()
        };
        // On DVD the edition can change while the clock is still on the menu clip.
        // A quick Back can even give two restarts, first the menu and then the film.
        // A Blu-ray pop-up can close without restarting playback at all.
        let jumped = if !active && (dvd || self.seeking.is_some()) {
            restarted
        } else {
            nav.active != active || nav.edition != edition
        };
        nav.active = active;
        nav.edition = edition;
        // After the introductions, a disc can go on to its video instead of its menu.
        if nav.awaited && (active || contents::is_main_title(&self.mpv)) {
            nav.awaited = false;
            if !active {
                nav.request(&self.mpv, Request::Top, Some(Request::Popup));
            }
        }
        self.title = (!active).then(|| Title::current(&self.mpv, disc));
        self.changed_track()?;
        // Desktop controls limit the position to the length they were told last.
        self.introduce(send);
        if jumped {
            let position = match (active, self.seeking.take()) {
                (true, _) => Duration::ZERO,
                (false, Some(to)) => to,
                (false, None) => Duration::try_from_secs_f64(self.position()).unwrap_or_default(),
            };
            send(self.number, Event::Sought(position));
        }
        Ok(())
    }
}

/// On DVD, mpv knows whether it entered a menu as soon as the command returns.
fn dvd_menu(mpv: &Mpv) -> Result<bool, Error> {
    // The highlight of the chosen button is a subtitle, even after Subtitles > Off.
    let before = mpv.get_property::<String>("sid")?;
    mpv.set_property("sid", "auto")?;
    for menu in ["menu", "title-menu"] {
        let _ = mpv.command("discnav", &[menu]);
        if mpv.get_property("disc-menu-active").unwrap_or(false) {
            return Ok(true);
        }
    }
    mpv.set_property("sid", before.as_str())?;
    Ok(false)
}

impl DiscAction {
    pub(super) fn send(self, mpv: &Mpv) {
        if !mpv.get_property("disc-menu-active").unwrap_or(false) {
            return;
        }
        let key = match self {
            Self::Up => "up",
            Self::Down => "down",
            Self::Left => "left",
            Self::Right => "right",
            Self::Select => "select",
            Self::Back => "prev",
            Self::Point(x, y) | Self::Click(x, y) => {
                // Use the actual margins mpv drew, including the display aspect of anamorphic
                // DVDs. Ratios work across GTK's logical units and framebuffer pixels.
                let at = |value, size, before, after| {
                    let get = |name| {
                        mpv.get_property::<i64>(name)
                            .ok()
                            .and_then(|n| i32::try_from(n).ok())
                    };
                    relative(value, get(size)?, get(before)?, get(after)?)
                };
                if let Some(x) = at(
                    x,
                    "osd-dimensions/w",
                    "osd-dimensions/ml",
                    "osd-dimensions/mr",
                ) && let Some(y) = at(
                    y,
                    "osd-dimensions/h",
                    "osd-dimensions/mt",
                    "osd-dimensions/mb",
                ) {
                    let action = if matches!(self, Self::Click(..)) {
                        "mouse-click"
                    } else {
                        "mouse-move"
                    };
                    let _ = mpv.command("discnav", &[action, &x.to_string(), &y.to_string()]);
                }
                return;
            }
        };
        let _ = mpv.command("discnav", &[key]);
    }
}

fn relative(value: f64, size: i32, before: i32, after: i32) -> Option<f64> {
    let width = f64::from(size) - f64::from(before) - f64::from(after);
    let at = (value * f64::from(size) - f64::from(before)) / width;
    (width > 0.0 && (0.0..1.0).contains(&at)).then_some(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_drawn_picture_takes_input() {
        let point = |at| relative(at, 1200, 100, 300);
        assert_eq!(point(0.0), None);
        assert_eq!(point(0.25), Some(0.25));
        assert_eq!(point(0.5), Some(0.625));
        assert_eq!(point(0.75), None);
        assert_eq!(relative(0.5, 0, 0, 0), None);
        assert_eq!(point(f64::NAN), None);
    }

    #[test]
    fn the_look_at_a_video_depends_on_its_bit_rate() {
        // In a film, 400 KB between two lists of the streams have been seen.
        let film = source::look(45_000_000_000, Duration::from_hours(2));
        assert_eq!(film, 5_000_000);
        let concert = source::look(6_000_000_000, Duration::from_mins(90));
        assert!(concert > 1_000_000);
        // A look of 500 KB would go over the end of one that is as short as in the tests.
        assert_eq!(source::look(1_500_000, Duration::from_secs(24)), 65_536);
        assert_eq!(source::look(0, Duration::ZERO), 65_536);
    }

    #[test]
    fn the_main_title_can_open_even_when_the_menu_cannot() {
        let nav = Navigation::default();
        nav.warning("Some other warning.");
        assert_eq!(nav.fallback(), None);
        nav.warning("This disc's index is missing or unreadable, playing without menus.");
        assert_eq!(nav.fallback(), Some(no_menu()));
        nav.warning("This disc uses BD-J menus, but no Java VM was found. Playing without menus.");
        assert!(nav.fallback().unwrap().contains("Java"));
    }
}
