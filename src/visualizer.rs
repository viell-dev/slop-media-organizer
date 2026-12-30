//! Pictures that move with the sound, for the visualizer. Each style makes one after the other from
//! the levels and the wave of the sound, in a small size that is enlarged to that of the window.
//!
//! Some people get seizures from pictures that flash more than three times a second. What a beat
//! changes here gets brighter and darker slowly, and a test checks that for each style.

#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "these are places and colors of a small picture"
)]

mod dots;
mod field;
mod flames;
mod star;
mod wave;
mod whirl;

use std::fmt;

use crate::{
    player::{Moment, PARTS, POINTS},
    tr_mark_in,
};

/// How many steps a picture goes on in a second.
pub const STEPS: u32 = 60;

/// For how many steps a picture goes on in silence until it is at rest. Nothing is left to be seen of
/// the sound before by then.
pub const REST: u32 = 3 * STEPS;

/// What the pictures take over of a moment in each step while they are to be calm.
const CALM: f32 = 0.1;

/// A point is as loud as nothing below this.
const SILENT: f32 = 0.002;

/// How the visualizer shows the sound.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Style {
    /// A bar for each part of the sound.
    #[default]
    Bars,
    /// A glowing line that has the shape of the sound.
    Wave,
    /// Flames that grow from the levels.
    Fire,
    /// The same as slow and cold as mist.
    Mist,
    /// The shape of the sound as rays around a circle.
    Star,
    /// The levels of the last moments as a landscape of dots.
    Dots,
    /// The shape of the sound around a circle, which leaves traces that turn.
    Whirl,
}

impl Style {
    /// In the order of the list that they are chosen from.
    pub const ALL: [Self; 7] = [
        Self::Bars,
        Self::Wave,
        Self::Fire,
        Self::Mist,
        Self::Star,
        Self::Dots,
        Self::Whirl,
    ];

    /// What the user knows it by, in English. Look it up to show it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Bars => tr_mark_in!("visualizer", "Bars"),
            Self::Wave => tr_mark_in!("visualizer", "Wave"),
            Self::Fire => tr_mark_in!("visualizer", "Fire"),
            Self::Mist => tr_mark_in!("visualizer", "Mist"),
            Self::Star => tr_mark_in!("visualizer", "Star"),
            Self::Dots => tr_mark_in!("visualizer", "Dots"),
            Self::Whirl => tr_mark_in!("visualizer", "Whirl"),
        }
    }

    /// What settings know it by.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Bars => "bars",
            Self::Wave => "wave",
            Self::Fire => "fire",
            Self::Mist => "mist",
            Self::Star => "star",
            Self::Dots => "dots",
            Self::Whirl => "whirl",
        }
    }

    /// The one with this key.
    #[must_use]
    pub fn of(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|style| style.key() == key)
    }

    /// The picture of this style, which is dark and has no size yet. There is none for the bars, as
    /// they are drawn in the colors of the window.
    #[must_use]
    pub fn picture(self) -> Option<Picture> {
        let scene: Box<dyn Scene> = match self {
            Self::Bars => return None,
            Self::Wave => Box::new(wave::Wave::new()),
            Self::Fire => Box::new(flames::Flames::fire()),
            Self::Mist => Box::new(flames::Flames::mist()),
            Self::Star => Box::new(star::Star::new()),
            Self::Dots => Box::new(dots::Dots::new()),
            Self::Whirl => Box::new(whirl::Whirl::new()),
        };
        Some(Picture {
            scene,
            size: (0, 0),
            heard: Heard {
                levels: [0.0; PARTS],
                wave: [0.0; POINTS],
            },
            silent: REST,
            waits: false,
        })
    }
}

/// How many rows a picture has.
#[derive(Clone, Copy)]
enum Rows {
    /// Always as many, as what is in it is as large as so many of them.
    Always(usize),
    /// As many as the widget has pixels, but not more than this.
    AtMost(usize),
}

/// What the pictures show of the sound.
struct Heard {
    levels: [f32; PARTS],
    wave: [f32; POINTS],
}

impl Heard {
    /// Take over this part of a moment, or of silence.
    fn follow(&mut self, moment: Option<&Moment>, part: f32) {
        let to = |now: &mut [f32], new: Option<&[f32]>| {
            for (index, now) in now.iter_mut().enumerate() {
                *now += (new.map_or(0.0, |new| new[index]) - *now) * part;
            }
        };
        to(&mut self.levels, moment.map(|moment| &moment.levels[..]));
        to(&mut self.wave, moment.map(|moment| &moment.wave[..]));
    }

    fn is_silent(&self) -> bool {
        let mut all = self.levels.iter().chain(&self.wave);
        all.all(|point| point.abs() < SILENT)
    }
}

/// What a style shows.
trait Scene: Send {
    fn rows(&self) -> Rows;

    /// Have this size from now on, and keep what there is to see.
    fn resize(&mut self, width: usize, height: usize);

    /// Go on by one step.
    fn go_on(&mut self, heard: &Heard);

    /// Give each pixel its color.
    fn paint(&self, pixels: &mut [Color]);
}

/// Red, green, blue and opacity.
type Color = [u8; 4];

/// A picture that moves with the sound.
pub struct Picture {
    scene: Box<dyn Scene>,
    size: (usize, usize),
    heard: Heard,
    /// How many steps it has made in silence.
    silent: u32,
    /// Whether the next step is left out for the picture to be calm.
    waits: bool,
}

impl fmt::Debug for Picture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut picture = f.debug_struct("Picture");
        picture.field("size", &self.size).finish_non_exhaustive()
    }
}

impl Picture {
    /// Fit a widget with so many pixels.
    pub fn resize(&mut self, width: usize, height: usize) {
        let height = height.max(2);
        let rows = match self.scene.rows() {
            Rows::Always(rows) => rows,
            Rows::AtMost(rows) => rows.min(height),
        };
        // Something very wide is stretched.
        let size = ((width * rows / height).clamp(2, 4 * rows), rows);
        if self.size != size {
            self.size = size;
            self.scene.resize(size.0, size.1);
            // Lines are drawn as sharp as they can be now, also in silence.
            self.scene.go_on(&self.heard);
        }
    }

    /// The number of its columns and rows.
    #[must_use]
    pub const fn size(&self) -> (usize, usize) {
        self.size
    }

    /// Go on by one step with what is heard, or with silence, and return whether it looks different
    /// now. It does not before it has a size. To be `calm`, it moves at half the speed and with less
    /// detail.
    pub fn go_on(&mut self, moment: Option<&Moment>, calm: bool) -> bool {
        if self.size.0 == 0 {
            return false;
        }
        self.heard.follow(moment, if calm { CALM } else { 1.0 });
        self.waits = calm && !self.waits;
        if self.waits {
            return false;
        }
        self.silent = if self.heard.is_silent() {
            (self.silent + 1).min(REST)
        } else {
            0
        };
        self.scene.go_on(&self.heard);
        true
    }

    /// Whether nothing is left to be seen of the sound that there was.
    #[must_use]
    pub const fn is_at_rest(&self) -> bool {
        self.silent == REST
    }

    /// The red, green, blue and opacity of each pixel, one row after the other.
    #[must_use]
    pub fn pixels(&self) -> Vec<u8> {
        let (width, height) = self.size;
        let mut pixels = vec![[0, 0, 0, u8::MAX]; width * height];
        self.scene.paint(&mut pixels);
        pixels.into_flattened()
    }
}

/// Have this level follow another one, up and down by no more than these.
fn ease(level: &mut f32, to: f32, up: f32, down: f32) {
    *level += (to - *level).clamp(-down, up);
}

/// Colors that go over into each other, from dark to bright.
type Palette = [Color; 256];

/// The palette that has these colors at these places.
fn palette(stops: &[(f32, [f32; 3])]) -> Palette {
    std::array::from_fn(|index| {
        let place = index as f32 / 255.0;
        let next = stops.partition_point(|(stop, _)| *stop < place);
        let (last, next) = (next.saturating_sub(1), next.min(stops.len() - 1));
        let ((start, from), (end, to)) = (stops[last], stops[next]);
        let part = if end > start {
            ((place - start) / (end - start)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        color(std::array::from_fn(|part_| {
            from[part_] + (to[part_] - from[part_]) * part
        }))
    })
}

const fn color([red, green, blue]: [f32; 3]) -> Color {
    [red as u8, green as u8, blue as u8, u8::MAX]
}

#[cfg(test)]
mod tests;
