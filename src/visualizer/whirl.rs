//! The shape of the sound around a circle. Each picture is the last one, turned, enlarged and a
//! little darker, with the circle in it again.

use std::f32::consts::TAU;

use super::{
    Color, Heard, Palette, Rows, Scene, ease,
    field::{Field, Pen, distance},
    palette,
};

/// How many rows there are.
const ROWS: usize = 240;

/// What is left of the light after each step.
const LEFT: f32 = 0.972;

/// How wide the circle is at least, how much wider the bass makes it, and how far the sound goes
/// out from there, as parts of the height.
const WIDE: f32 = 0.13;
const WIDER: f32 = 0.11;
const OUT: f32 = 0.16;

/// How many of the lowest parts of the sound are the bass, and how far the circle follows them in
/// each step.
const BASS: usize = 8;
const UP: f32 = 0.06;
const DOWN: f32 = 0.02;

/// How many steps some colors stay until the next ones have taken their place.
const STAY: u32 = 1500;

/// How many corners the circle has, and how far it goes from one to the next without getting darker,
/// as a part of the height.
const CORNERS: usize = 200;
const BRIGHT: f32 = 0.02;

pub(super) struct Whirl {
    field: Field,
    /// Where the light of the next picture comes from is computed in here.
    next: Vec<f32>,
    /// How far each pixel is from the middle.
    away: Vec<u16>,
    colors: [Palette; 3],
    bass: f32,
    steps: u32,
}

impl Whirl {
    pub(super) fn new() -> Self {
        let neon = [
            (0.0, [5.0, 0.0, 20.0]),
            (0.2, [60.0, 0.0, 110.0]),
            (0.42, [190.0, 20.0, 140.0]),
            (0.62, [255.0, 110.0, 60.0]),
            (0.82, [90.0, 220.0, 190.0]),
            (1.0, [220.0, 255.0, 235.0]),
        ];
        let water = [
            (0.0, [2.0, 6.0, 24.0]),
            (0.25, [10.0, 45.0, 110.0]),
            (0.5, [15.0, 120.0, 165.0]),
            (0.75, [70.0, 200.0, 180.0]),
            (1.0, [215.0, 250.0, 235.0]),
        ];
        let forest = [
            (0.0, [4.0, 10.0, 6.0]),
            (0.25, [20.0, 70.0, 35.0]),
            (0.5, [120.0, 140.0, 20.0]),
            (0.75, [240.0, 170.0, 60.0]),
            (1.0, [255.0, 240.0, 200.0]),
        ];
        Self {
            field: Field::default(),
            next: Vec::new(),
            away: Vec::new(),
            colors: [palette(&neon), palette(&water), palette(&forest)],
            bass: 0.0,
            steps: 0,
        }
    }

    /// Turn and enlarge the picture, in some places more than in others.
    fn turn(&mut self) {
        let Field { width, height, .. } = self.field;
        let time = self.steps as f32;
        let far = self.away.iter().copied().max().unwrap_or_default();
        // Where the light comes from, seen from the middle, is the same all around a circle.
        let turns: Vec<_> = (0..=far)
            .map(|away| {
                let away = f32::from(away) * 270.0 / ROWS as f32;
                let turn = 0.022 + 0.03 * (time / 60.0).sin() + 0.05 * (-away / 70.0).exp();
                let closer = 0.972 - 0.012 * (away / 34.0 - time / 14.0).sin();
                let (sin, cos) = turn.sin_cos();
                (sin * closer, cos * closer)
            })
            .collect();
        let (x_middle, y_middle) = (width as f32 / 2.0, height as f32 / 2.0);
        let light = &self.field.light;
        for (y, row) in self.next.chunks_exact_mut(width).enumerate() {
            let below = y as f32 - y_middle;
            let away = &self.away[y * width..];
            for (x, (place, away)) in row.iter_mut().zip(away).enumerate() {
                let beside = x as f32 - x_middle;
                let (sin, cos) = turns[usize::from(*away)];
                let from_x = beside * cos - below * sin + x_middle;
                let from_y = beside * sin + below * cos + y_middle;
                let from_x = from_x.clamp(0.0, (width - 2) as f32);
                let from_y = from_y.clamp(0.0, (height - 2) as f32);
                let start = from_y as usize * width + from_x as usize;
                let (right, down) = (from_x.fract(), from_y.fract());
                let across =
                    |start: usize| light[start] + (light[start + 1] - light[start]) * right;
                let (upper, lower) = (across(start), across(start + width));
                *place = upper + (lower - upper) * down;
            }
        }
        std::mem::swap(&mut self.field.light, &mut self.next);
    }
}

impl Scene for Whirl {
    fn rows(&self) -> Rows {
        Rows::Always(ROWS)
    }

    fn resize(&mut self, width: usize, height: usize) {
        self.field.resize(width, height);
        self.next = vec![0.0; width * height];
        let (x_middle, y_middle) = (width as f32 / 2.0, height as f32 / 2.0);
        self.away = (0..width * height)
            .map(|place| {
                let (x, y) = ((place % width) as f32, (place / width) as f32);
                distance([x, y], [x_middle, y_middle]) as u16
            })
            .collect();
    }

    fn go_on(&mut self, heard: &Heard) {
        self.steps = self.steps.wrapping_add(1);
        let bass = heard.levels[..BASS].iter().sum::<f32>() / BASS as f32;
        ease(&mut self.bass, bass, UP, DOWN);
        self.turn();
        self.field.fade(LEFT);
        if heard.is_silent() {
            return;
        }
        let height = self.field.height as f32;
        let middle = [self.field.width as f32 / 2.0, height / 2.0];
        let pen = Pen {
            bright: 0.9,
            thick: height / 200.0,
            glow: height / 60.0,
        };
        let corner = |index: usize| {
            // The ends of the wave meet at the bottom.
            let near = index.min(CORNERS - index) * 2;
            let point = heard.wave[near.min(heard.wave.len() - 1)];
            let far = WIDE + WIDER * self.bass + OUT * point.clamp(-1.0, 1.0);
            let (across, up) = (index as f32 / CORNERS as f32 * TAU).sin_cos();
            let far = far * height;
            [middle[0] + across * far, middle[1] + up * far]
        };
        self.field
            .beam((0..=CORNERS).map(corner), height * BRIGHT, pen);
    }

    fn paint(&self, pixels: &mut [Color]) {
        let count = self.colors.len() as u32;
        let now = (self.steps / STAY % count) as usize;
        let next = (now + 1) % self.colors.len();
        // They change in the last third of their time.
        let part = (self.steps % STAY) as f32 / STAY as f32;
        let part = (3.0 * part - 2.0).max(0.0);
        let colors = std::array::from_fn(|index| {
            let [now, next] = [now, next].map(|colors| self.colors[colors][index]);
            super::color(std::array::from_fn(|channel| {
                let [now, next] = [now, next].map(|color| f32::from(color[channel]));
                now + (next - now) * part
            }))
        });
        self.field.paint(&colors, pixels);
    }
}
