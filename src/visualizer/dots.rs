//! The levels of the last moments as a landscape of dots, which moves away.

use std::collections::VecDeque;

use super::{Color, Heard, Rows, Scene, color, ease, field::distance};
use crate::player::PARTS;

/// How many rows of dots there are, and how many steps one of them stays in its place.
const DEEP: usize = 40;
const EACH: usize = 3;

/// How far a level gets higher and lower in each step.
const UP: f32 = 0.08;
const DOWN: f32 = 0.03;

/// The color of what is around the dots.
const BACK: [f32; 3] = [2.0, 6.0, 14.0];

/// The color of a dot at the lowest and at the highest level.
const LOW: [f32; 3] = [50.0, 125.0, 255.0];
const HIGH: [f32; 3] = [255.0, 225.0, 120.0];

pub(super) struct Dots {
    size: (usize, usize),
    /// The levels, from the nearest row to the farthest.
    rows: VecDeque<[f32; PARTS]>,
    /// How many steps the nearest row has been there.
    steps: usize,
    levels: [f32; PARTS],
}

impl Dots {
    pub(super) fn new() -> Self {
        Self {
            size: (0, 0),
            rows: vec![[0.0; PARTS]; DEEP].into(),
            steps: 0,
            levels: [0.0; PARTS],
        }
    }
}

impl Scene for Dots {
    fn rows(&self) -> Rows {
        Rows::AtMost(540)
    }

    fn resize(&mut self, width: usize, height: usize) {
        self.size = (width, height);
    }

    fn go_on(&mut self, heard: &Heard) {
        for (level, heard) in self.levels.iter_mut().zip(&heard.levels) {
            ease(level, *heard, UP, DOWN);
        }
        self.steps += 1;
        if self.steps == EACH {
            self.steps = 0;
            self.rows.pop_back();
            self.rows.push_front(self.levels);
        }
    }

    fn paint(&self, pixels: &mut [Color]) {
        pixels.fill(color(BACK));
        let [width, height] = [self.size.0, self.size.1].map(|size| size as f32);
        let gone = self.steps as f32 / EACH as f32;
        for (index, row) in self.rows.iter().enumerate().rev() {
            let deep = (index as f32 + gone) / DEEP as f32;
            // How much smaller things look there.
            let far = 1.15 + 2.1 * deep;
            let ground = (0.11 + 0.95 / far) * height;
            // The first row comes slowly, and the last one goes slowly.
            let seen = (deep * 20.0).min((1.0 - deep) * 5.0).clamp(0.0, 1.0);
            let light = (1.0 - 0.45 * deep) * seen;
            for (part, level) in row.iter().enumerate() {
                let side = (part as f32 + 0.5) / PARTS as f32 * 2.0 - 1.0;
                let dot = Dot {
                    x: (side * 0.6 / far + 0.5) * width,
                    y: ground - 0.6 * level.powf(1.4) * height / far,
                    size: (height / 95.0 / far).max(0.6),
                    color: std::array::from_fn(|part| LOW[part] + (HIGH[part] - LOW[part]) * level),
                    light,
                };
                dot.paint(self.size, pixels);
            }
        }
    }
}

struct Dot {
    x: f32,
    y: f32,
    size: f32,
    color: [f32; 3],
    /// How little of what is behind it can be seen through it.
    light: f32,
}

impl Dot {
    fn paint(&self, (width, height): (usize, usize), pixels: &mut [Color]) {
        let reach = self.size + 0.5;
        let places = |middle: f32, end: usize| {
            (middle - reach).ceil() as usize..((middle + reach) as usize + 1).min(end)
        };
        for y in places(self.y, height) {
            for x in places(self.x, width) {
                let away = distance([self.x, self.y], [x as f32, y as f32]);
                let light = (reach - away).clamp(0.0, 1.0) * self.light;
                let pixel = &mut pixels[y * width + x];
                *pixel = color(std::array::from_fn(|part| {
                    let behind = f32::from(pixel[part]);
                    behind + (self.color[part] - behind) * light
                }));
            }
        }
    }
}
