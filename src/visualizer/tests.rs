use std::f32::consts::TAU;

use super::*;

/// The styles that have a picture. They are tried at the same time.
fn each(test: impl Fn(Style, Picture) + Sync) {
    std::thread::scope(|scope| {
        for style in Style::ALL {
            if let Some(mut picture) = style.picture() {
                picture.resize(192, 108);
                let test = &test;
                let thread = std::thread::Builder::new().name(style.name().into());
                thread
                    .spawn_scoped(scope, move || test(style, picture))
                    .unwrap();
            }
        }
    });
}

/// The loudest noise that there can be. Each step has another one.
fn noise(step: usize) -> Moment {
    Moment {
        levels: [1.0; PARTS],
        marks: [1.0; PARTS],
        wave: std::array::from_fn(|point| {
            ((point * 7919 + step * 104_729) % 201) as f32 / 100.0 - 1.0
        }),
    }
}

/// A tone of 440 Hz as loud as in a usual song.
fn tone(step: usize) -> Moment {
    let turn = |point| (step * POINTS + point) as f32 * 440.0 / (STEPS as usize * POINTS) as f32;
    Moment {
        levels: std::array::from_fn(|part| if part.abs_diff(19) < 2 { 0.8 } else { 0.0 }),
        marks: [0.0; PARTS],
        wave: std::array::from_fn(|point| 0.35 * (turn(point) * TAU).sin()),
    }
}

/// The silence right after a sound, whose levels go down slowly.
fn silence(before: &Moment) -> Moment {
    Moment {
        wave: [0.0; POINTS],
        ..before.fallen()
    }
}

/// How bright each pixel looks, from 0 to 1. This is the relative luminance of the Web Content
/// Accessibility Guidelines.
fn brightness(picture: &Picture) -> Vec<f32> {
    let light: [f32; 256] = std::array::from_fn(|part| {
        let part = part as f32 / 255.0;
        if part <= 0.04045 {
            part / 12.92
        } else {
            ((part + 0.055) / 1.055).powf(2.4)
        }
    });
    let pixels = picture.pixels();
    let pixels = pixels.as_chunks::<4>().0.iter().map(|color| {
        let [red, green, blue, _] = color.map(|part| light[usize::from(part)]);
        0.2126 * red + 0.7152 * green + 0.0722 * blue
    });
    pixels.collect()
}

fn mean(picture: &Picture) -> f32 {
    let pixels = brightness(picture);
    pixels.iter().sum::<f32>() / pixels.len() as f32
}

/// Finds out how often a picture flashes, much as the Web Content Accessibility Guidelines count it:
/// in a ninth of the picture, a quarter of it gets brighter by a tenth or more at about the same
/// time, and then as much of it darker, or the other way round. What only moves gets brighter in some
/// places and darker in as many others.
struct Flashes {
    width: usize,
    /// The brightness that each pixel had when it turned last, whether it gets brighter since then,
    /// and how many steps ago it was a tenth brighter than before, and a tenth darker.
    pixels: Vec<(f32, bool, [u8; 2])>,
    /// For each of 25 ninths that overlap: whether it got brighter last, and when it changed.
    places: [(Option<bool>, Vec<usize>); 25],
    steps: usize,
}

impl Flashes {
    /// How much brighter or darker counts, and how many steps are the same time.
    const TENTH: f32 = 0.1;
    const TOGETHER: u8 = 6;

    fn new(picture: &Picture) -> Self {
        Self {
            width: picture.size().0,
            pixels: brightness(picture)
                .into_iter()
                .map(|light| (light, true, [u8::MAX; 2]))
                .collect(),
            places: std::array::from_fn(|_| (None, Vec::new())),
            steps: 0,
        }
    }

    fn look(&mut self, picture: &Picture) {
        self.steps += 1;
        let height = self.pixels.len() / self.width;
        // How many pixels of each 36th have changed, and how many it has.
        let mut parts = [([0; 2], 0); 36];
        let seen = brightness(picture);
        for (place, (pixel, light)) in self.pixels.iter_mut().zip(seen).enumerate() {
            let (turn, brighter, since) = pixel;
            *since = since.map(|steps| steps.saturating_add(1));
            // It goes on in the same direction, or turns.
            if *brighter == (light > *turn) {
                *turn = light;
            } else if (light - *turn).abs() >= Self::TENTH {
                *brighter = !*brighter;
                *turn = light;
                since[usize::from(!*brighter)] = 0;
            }
            let (x, y) = (
                place % self.width * 6 / self.width,
                place / self.width * 6 / height,
            );
            let (changed, count) = &mut parts[y * 6 + x];
            *count += 1;
            for (changed, since) in changed.iter_mut().zip(since) {
                *changed += usize::from(*since < Self::TOGETHER);
            }
        }
        for (place, (last, changes)) in self.places.iter_mut().enumerate() {
            let first = place / 5 * 6 + place % 5;
            let parts = [0, 1, 6, 7].map(|part| parts[first + part]);
            let all: usize = parts.iter().map(|(_, count)| count).sum();
            let [up, down] =
                [0, 1].map(|way| parts.iter().map(|(changed, _)| changed[way]).sum::<usize>());
            if up.abs_diff(down) * 4 >= all && *last != Some(up > down) {
                *last = Some(up > down);
                changes.push(self.steps);
            }
        }
    }

    /// How often it gets brighter or darker in one second at most. Two of these are a flash.
    fn most(&self) -> usize {
        let places = self.places.iter().flat_map(|(_, changes)| {
            let within = |first: usize| {
                let later = changes[first..].iter();
                later
                    .take_while(|step| **step < changes[first] + STEPS as usize)
                    .count()
            };
            (0..changes.len()).map(within)
        });
        places.max().unwrap_or(0)
    }
}

/// More than three flashes a second can cause seizures. The sound here begins four times a second.
#[test]
fn no_style_flashes_with_the_beat() {
    each(|style, _| {
        for sound in [noise, tone] {
            let mut picture = style.picture().unwrap();
            picture.resize(320, 180);
            let mut heard = sound(0);
            let mut flashes = None;
            for step in 0..110 {
                heard = if step % 14 < 6 {
                    sound(step)
                } else {
                    silence(&heard)
                };
                picture.go_on(Some(&heard), false);
                // It starts in the dark, which gets brighter once.
                if step == 30 {
                    flashes = Some(Flashes::new(&picture));
                } else if let Some(flashes) = &mut flashes {
                    flashes.look(&picture);
                }
            }
            let most = flashes.expect("there were enough steps").most();
            assert!(most <= 6, "{style:?} got brighter or darker {most} times");
        }
    });
}

#[test]
fn a_picture_waits_for_its_size() {
    for mut picture in Style::ALL.into_iter().filter_map(Style::picture) {
        assert!(!picture.go_on(Some(&noise(0)), false));
        assert!(picture.pixels().is_empty() && picture.is_at_rest());
        picture.resize(192, 108);
        assert!(picture.go_on(Some(&noise(0)), false));
    }
}

#[test]
fn the_sound_is_seen_until_it_ends() {
    each(|style, mut picture| {
        assert!(picture.is_at_rest());
        let dark = mean(&picture);
        for step in 0..60 {
            picture.go_on(Some(&noise(step)), false);
        }
        assert!(!picture.is_at_rest());
        let bright = mean(&picture);
        assert!(
            bright > dark + 0.004 && bright > 1.4 * dark,
            "{style:?}: {bright}, {dark}"
        );
        for _ in 0..REST {
            assert!(!picture.is_at_rest(), "{style:?}");
            picture.go_on(None, false);
        }
        assert!(picture.is_at_rest());
        let rest = mean(&picture);
        assert!((rest - dark).abs() < 0.01, "{style:?}: {rest}, {dark}");
    });
}

#[test]
fn a_calm_picture_moves_half_as_often() {
    each(|style, mut picture| {
        let mut last = picture.pixels();
        let mut moved = 0;
        for step in 0..60 {
            let another = picture.go_on(Some(&noise(step)), true);
            let pixels = picture.pixels();
            assert!(another || pixels == last, "{style:?}");
            moved += usize::from(pixels != last);
            last = pixels;
        }
        assert!((25..=30).contains(&moved), "{style:?}: {moved}");
        // It has as many steps as any other to come to rest.
        let mut steps = 0;
        while !picture.is_at_rest() {
            steps += u32::from(picture.go_on(None, true));
        }
        assert!(steps >= REST, "{style:?}: {steps}");
    });
}

#[test]
fn another_size_keeps_the_picture() {
    each(|style, mut picture| {
        for step in 0..60 {
            picture.go_on(Some(&noise(step)), false);
        }
        let bright = mean(&picture);
        for size in [(384, 216), (100, 100), (1, 1), (3000, 20), (192, 108)] {
            picture.resize(size.0, size.1);
            let (width, height) = picture.size();
            assert_eq!(picture.pixels().len(), width * height * 4);
        }
        let after = mean(&picture);
        assert!(after > bright / 3.0, "{style:?}: {after}, {bright}");
    });
}

#[test]
fn settings_know_each_style() {
    for style in Style::ALL {
        assert_eq!(Style::of(style.key()), Some(style));
        assert_eq!(style.picture().is_none(), style == Style::Bars);
    }
    assert_eq!(Style::of("Other"), None);
}
