//! A glowing line that has the shape of the sound, as on the screen of an oscilloscope.

use super::{
    Color, Heard, Palette, Rows, Scene,
    field::{Field, Pen},
    palette,
};

/// What is left of the line after each step.
const LEFT: f32 = 0.8;

/// How far the line goes up and down, as a part of the height.
const HIGH: f32 = 0.44;

/// How far it goes from one point to the next without getting darker, as a part of the height.
const BRIGHT: f32 = 0.05;

/// Into how many parts the lines behind it divide the width and the height, and how bright they
/// are.
const GRID: [usize; 2] = [8, 4];
const GRID_LIGHT: f32 = 0.13;

pub(super) struct Wave {
    field: Field,
    colors: Palette,
}

impl Wave {
    pub(super) fn new() -> Self {
        Self {
            field: Field::default(),
            colors: palette(&[
                (0.0, [3.0, 10.0, 8.0]),
                (0.13, [10.0, 40.0, 32.0]),
                (0.5, [14.0, 140.0, 95.0]),
                (0.8, [70.0, 240.0, 170.0]),
                (1.0, [205.0, 255.0, 235.0]),
            ]),
        }
    }
}

impl Scene for Wave {
    fn rows(&self) -> Rows {
        Rows::AtMost(540)
    }

    fn resize(&mut self, width: usize, height: usize) {
        self.field.resize(width, height);
    }

    fn go_on(&mut self, heard: &Heard) {
        self.field.fade(LEFT);
        let (width, height) = (self.field.width as f32, self.field.height as f32);
        let pen = Pen {
            bright: 1.0,
            thick: height / 300.0,
            glow: height / 36.0,
        };
        let last = (heard.wave.len() - 1) as f32;
        let points = heard.wave.iter().enumerate().map(|(index, point)| {
            let up = point.clamp(-1.0, 1.0) * HIGH;
            [index as f32 / last * width, (0.5 - up) * height]
        });
        self.field.beam(points, height * BRIGHT, pen);
    }

    fn paint(&self, pixels: &mut [Color]) {
        self.field.paint(&self.colors, pixels);
        let (width, height) = (self.field.width, self.field.height);
        let grid = usize::from(super::field::index(GRID_LIGHT));
        let mut mark = |place: usize| {
            if self.field.light[place] < GRID_LIGHT {
                pixels[place] = self.colors[grid];
            }
        };
        for line in 1..GRID[0] {
            let x = width * line / GRID[0];
            (0..height).for_each(|y| mark(y * width + x));
        }
        for line in 1..GRID[1] {
            let y = height * line / GRID[1];
            (0..width).for_each(|x| mark(y * width + x));
        }
    }
}
