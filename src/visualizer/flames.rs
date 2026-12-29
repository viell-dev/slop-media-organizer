//! Fire and mist: the levels glow at the bottom, and their light rises, spreads and goes out.

use super::{Color, Heard, Palette, Rows, Scene, ease, field::Field, palette};
use crate::player::PARTS;

/// How many rows there are. What is hottest just gets to the top.
const ROWS: usize = 240;

/// How far a level gets higher and lower in each step.
const UP: f32 = 0.05;
const DOWN: f32 = 0.02;

/// How much hotter a level gets than it is, and how much heat it needs to be seen.
const HOT: f32 = 1.75;
const COLD: f32 = 0.2;

/// How many random numbers there are to take a row of them from.
const CHANCES: usize = 8192;

pub(super) struct Flames {
    field: Field,
    /// How many rows the light rises in each step.
    speed: usize,
    /// Whether it is blown to the sides.
    sways: bool,
    /// What it loses at most in each row.
    loss: f32,
    colors: Palette,
    levels: [f32; PARTS],
    /// Numbers from 0 to 1, and where the next ones are taken from.
    chances: Vec<f32>,
    chance: u32,
    /// What glows below the last row.
    embers: Vec<f32>,
    /// The row that is computed as it was before, and the one below it. Both have the light of their
    /// ends twice more, for what comes from beside them.
    before: Vec<f32>,
    below: Vec<f32>,
}

impl Flames {
    pub(super) fn fire() -> Self {
        let colors = [
            (0.0, [0.0, 0.0, 0.0]),
            (0.25, [90.0, 8.0, 0.0]),
            (0.5, [215.0, 60.0, 0.0]),
            (0.75, [255.0, 160.0, 20.0]),
            (1.0, [255.0, 225.0, 120.0]),
        ];
        Self::new(4, true, 0.0095, &colors)
    }

    pub(super) fn mist() -> Self {
        let colors = [
            (0.0, [2.0, 8.0, 20.0]),
            (0.3, [4.0, 50.0, 90.0]),
            (0.6, [20.0, 140.0, 170.0]),
            (0.85, [110.0, 205.0, 215.0]),
            (1.0, [200.0, 240.0, 245.0]),
        ];
        Self::new(2, false, 0.0045, &colors)
    }

    fn new(speed: usize, sways: bool, loss: f32, colors: &[(f32, [f32; 3])]) -> Self {
        let mut flames = Self {
            field: Field::default(),
            speed,
            sways,
            loss,
            colors: palette(colors),
            levels: [0.0; PARTS],
            chances: Vec::new(),
            chance: 0x9E37_79B9,
            embers: Vec::new(),
            before: Vec::new(),
            below: Vec::new(),
        };
        flames.chances = (0..CHANCES)
            .map(|_| flames.next() as f32 / u32::MAX as f32)
            .collect();
        flames
    }

    /// The next random number. This is the generator called xorshift.
    const fn next(&mut self) -> u32 {
        self.chance ^= self.chance << 13;
        self.chance ^= self.chance >> 17;
        self.chance ^= self.chance << 5;
        self.chance
    }

    /// A random number below this one.
    const fn below(&mut self, end: usize) -> usize {
        self.next() as usize % end
    }

    /// Let the levels glow, each of them unevenly.
    fn glow(&mut self) {
        let width = self.field.width;
        let start = self.below(CHANCES - width - FLICKER);
        for (x, ember) in self.embers.iter_mut().enumerate() {
            let place = x as f32 / width as f32 * (PARTS - 1) as f32;
            let part = place as usize;
            let next = self.levels[(part + 1).min(PARTS - 1)];
            let level = self.levels[part] + (next - self.levels[part]) * place.fract();
            let near = &self.chances[start + x..][..FLICKER];
            let flicker = near.iter().sum::<f32>() / FLICKER as f32;
            let heat = (level * HOT - COLD).max(0.0);
            *ember = (heat * (0.6 + 0.8 * flicker)).min(1.0);
        }
    }

    /// Let all light rise by one row.
    fn rise(&mut self) {
        let (width, height) = (self.field.width, self.field.height);
        let sway = if self.sways { self.below(3) } else { 1 };
        for y in 0..height {
            let start = self.below(CHANCES - width);
            let (above, below) = self.field.light.split_at_mut((y + 1) * width);
            let here = &mut above[y * width..];
            let below = below.get(..width).unwrap_or(&self.embers);
            for (wide, row) in [(&mut self.before, &*here), (&mut self.below, below)] {
                wide[2..width + 2].copy_from_slice(row);
                wide[..2].fill(row[0]);
                wide[width + 2..].fill(row[width - 1]);
            }
            let from = self.below[sway..].windows(3).zip(&self.before[sway + 1..]);
            let from = from.zip(&self.chances[start..start + width]);
            for (light, ((below, before), chance)) in here.iter_mut().zip(from) {
                let mean = (below[0] + 2.0 * below[1] + below[2] + before) / 5.0;
                *light = (chance * -self.loss + mean).max(0.0);
            }
        }
    }
}

/// How many random numbers next to each other make a place glow brighter or darker.
const FLICKER: usize = 7;

impl Scene for Flames {
    fn rows(&self) -> Rows {
        Rows::Always(ROWS)
    }

    fn resize(&mut self, width: usize, height: usize) {
        self.field.resize(width, height);
        self.embers = vec![0.0; width];
        self.before = vec![0.0; width + 4];
        self.below = vec![0.0; width + 4];
    }

    fn go_on(&mut self, heard: &Heard) {
        for (level, heard) in self.levels.iter_mut().zip(&heard.levels) {
            ease(level, *heard, UP, DOWN);
        }
        self.glow();
        for _ in 0..self.speed {
            self.rise();
        }
    }

    fn paint(&self, pixels: &mut [Color]) {
        self.field.paint(&self.colors, pixels);
    }
}
