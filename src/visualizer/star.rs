//! The shape of the sound as rays around a circle, which turns slowly.

use std::f32::consts::{PI, TAU};

use super::{
    Color, Heard, Rows, Scene, color, ease,
    field::{Field, Pen},
};
use crate::player::POINTS;

/// How many rays each half has. The left one is the mirror of the right one.
const RAYS: usize = POINTS / 2;

/// What is left of a ray after each step.
const LEFT: f32 = 0.86;

/// How far a ray gets longer and shorter in each step, as a part of the longest one.
const UP: f32 = 0.12;
const DOWN: f32 = 0.02;

/// Where the rays begin, how long each of them is at least, and how much longer at most, as parts
/// of the height.
const START: f32 = 0.1;
const LEAST: f32 = 0.02;
const MOST: f32 = 0.5;

/// How far it turns in each step, and its colors around it, as parts of a whole turn.
const TURN: f32 = 0.0006;
const DRIFT: f32 = 0.001;

/// The color of what is around it.
const BACK: [f32; 3] = [8.0, 4.0, 14.0];

pub(super) struct Star {
    field: Field,
    rays: [f32; RAYS],
    /// Where each pixel is around the middle, in 256 parts of a whole turn.
    around: Vec<u8>,
    colors: [[f32; 3]; 256],
    turned: f32,
    drifted: f32,
}

impl Star {
    pub(super) fn new() -> Self {
        Self {
            field: Field::default(),
            rays: [0.0; RAYS],
            around: Vec::new(),
            // From red over green and blue to violet, and back.
            colors: std::array::from_fn(|index| {
                let angle = index as f32 / 256.0 * TAU;
                [0.0, 2.1, 4.2].map(|shift: f32| 150.0 + 105.0 * (angle - shift).cos())
            }),
            turned: 0.0,
            drifted: 0.0,
        }
    }
}

impl Scene for Star {
    fn rows(&self) -> Rows {
        Rows::AtMost(540)
    }

    fn resize(&mut self, width: usize, height: usize) {
        self.field.resize(width, height);
        let (x_middle, y_middle) = (width as f32 / 2.0, height as f32 / 2.0);
        self.around = (0..width * height)
            .map(|place| {
                let (x, y) = ((place % width) as f32, (place / width) as f32);
                let angle = (y - y_middle).atan2(x - x_middle);
                ((angle / TAU).rem_euclid(1.0) * 256.0) as u8
            })
            .collect();
    }

    fn go_on(&mut self, heard: &Heard) {
        self.field.fade(LEFT);
        self.turned = (self.turned + TURN).fract();
        self.drifted = (self.drifted + DRIFT).fract();
        let height = self.field.height as f32;
        let middle = [self.field.width as f32 / 2.0, height / 2.0];
        let pen = Pen {
            bright: 1.0,
            thick: height / 400.0,
            glow: height / 120.0,
        };
        for (index, ray) in self.rays.iter_mut().enumerate() {
            let loud = heard.wave[2 * index]
                .abs()
                .max(heard.wave[2 * index + 1].abs());
            ease(ray, loud.min(1.0), UP, DOWN);
            let long = START + LEAST + MOST * *ray;
            let half = (index as f32 + 0.5) / RAYS as f32 * PI;
            for angle in [half, -half] {
                let (up, across) = (angle + self.turned * TAU - PI / 2.0).sin_cos();
                let at = |far: f32| {
                    let far = far * height;
                    [middle[0] + across * far, middle[1] + up * far]
                };
                self.field.line(at(START), at(long), pen);
            }
        }
    }

    fn paint(&self, pixels: &mut [Color]) {
        let drifted = (self.drifted * 256.0) as u8;
        let places = self.field.light.iter().zip(&self.around);
        for (pixel, (light, around)) in pixels.iter_mut().zip(places) {
            let tint = self.colors[usize::from(around.wrapping_add(drifted))];
            *pixel = color(std::array::from_fn(|part| {
                BACK[part] + (tint[part] - BACK[part]) * light
            }));
        }
    }
}
