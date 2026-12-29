//! The light of a picture with one color for each brightness.

use super::{Color, Palette};

/// Light that is lower than this has gone out.
const OUT: f32 = 0.004;

/// How bright each place of a picture is, from 0 to 1.
#[derive(Default)]
pub(super) struct Field {
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) light: Vec<f32>,
}

/// How bright a line is in its middle, and how far from there it ends and what glows around it, in
/// pixels.
#[derive(Clone, Copy)]
pub(super) struct Pen {
    pub(super) bright: f32,
    pub(super) thick: f32,
    pub(super) glow: f32,
}

/// How bright the glow is right beside the line.
const GLOW: f32 = 0.42;

/// The least part of its light that a beam has.
const DARKEST: f32 = 0.3;

impl Pen {
    /// How bright it makes a place this far away.
    fn at(self, away: f32) -> f32 {
        let line = (self.thick + 0.5 - away).clamp(0.0, 1.0);
        let glow = (1.0 - away / self.glow).max(0.0);
        self.bright * line.max(GLOW * glow * glow)
    }
}

impl Field {
    /// Have this size, with what there was in the same places of it.
    pub(super) fn resize(&mut self, width: usize, height: usize) {
        let mut light = vec![0.0; width * height];
        if !self.light.is_empty() {
            for (y, row) in light.chunks_exact_mut(width).enumerate() {
                let from = &self.light[y * self.height / height * self.width..][..self.width];
                for (x, place) in row.iter_mut().enumerate() {
                    *place = from[x * self.width / width];
                }
            }
        }
        *self = Self {
            width,
            height,
            light,
        };
    }

    /// Leave this part of the light.
    pub(super) fn fade(&mut self, part: f32) {
        for light in &mut self.light {
            *light = if *light < OUT { 0.0 } else { *light * part };
        }
    }

    /// Draw a line through these points as a beam does: where it moves far from one to the next, it
    /// gets darker. So the light of the whole is about the same, however loud and high the sound is.
    pub(super) fn beam(&mut self, points: impl IntoIterator<Item = [f32; 2]>, far: f32, pen: Pen) {
        let mut last = None;
        for to in points {
            if let Some(from) = last.replace(to) {
                let bright = pen.bright * (far / distance(from, to).max(far)).max(DARKEST);
                self.line(from, to, Pen { bright, ..pen });
            }
        }
    }

    /// Draw a straight line. What is brighter already stays.
    pub(super) fn line(&mut self, from: [f32; 2], to: [f32; 2], pen: Pen) {
        let reach = pen.glow.max(pen.thick + 0.5);
        let [along_x, along_y] = [to[0] - from[0], to[1] - from[1]];
        let square = (along_x * along_x + along_y * along_y).max(f32::MIN_POSITIVE);
        // Whole numbers below zero become zero here.
        let first = (from[1].min(to[1]) - reach) as usize;
        let last = ((from[1].max(to[1]) + reach).ceil() as usize).min(self.height);
        for y in first..last {
            let below = y as f32 - from[1];
            // The part of the line that comes near this row, so that long ones cost little.
            let (start, end) = if along_y.abs() > 0.01 {
                let [a, b] = [-reach, reach].map(|to| ((below + to) / along_y).clamp(0.0, 1.0));
                (a.min(b) * along_x, a.max(b) * along_x)
            } else {
                (0.0, along_x)
            };
            let first = (from[0] + start.min(end) - reach) as usize;
            let last = ((from[0] + start.max(end) + reach).ceil() as usize).min(self.width);
            if first >= last {
                continue;
            }
            let row = &mut self.light[y * self.width..][first..last];
            for (x, place) in (first..).zip(row) {
                let beside = x as f32 - from[0];
                let part = ((beside * along_x + below * along_y) / square).clamp(0.0, 1.0);
                let away = distance([beside, below], [part * along_x, part * along_y]);
                *place = place.max(pen.at(away));
            }
        }
    }

    /// Give each pixel the color of its light.
    pub(super) fn paint(&self, palette: &Palette, pixels: &mut [Color]) {
        for (pixel, light) in pixels.iter_mut().zip(&self.light) {
            *pixel = palette[usize::from(index(*light))];
        }
    }
}

/// How far one point is from another one.
pub(super) fn distance(from: [f32; 2], to: [f32; 2]) -> f32 {
    let [x, y] = [to[0] - from[0], to[1] - from[1]];
    (x * x + y * y).sqrt()
}

/// The number of the color that light has.
pub(super) const fn index(light: f32) -> u8 {
    (light * 255.0) as u8
}
