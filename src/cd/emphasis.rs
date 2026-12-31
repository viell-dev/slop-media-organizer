//! Songs whose treble is louder on the disc than it should sound.
//!
//! Some CDs were made like that, mostly in the 1980s, as turning the treble down again takes noise away
//! as well. This is called pre-emphasis. The disc has a mark for it with each track, and nothing but
//! that mark tells such a song from a bright one.

use super::{Contents, FRAMES, Frame, Source};

/// A filter that turns the treble down by as much as it was turned up, which is 10 dB for the highest.
/// This is the high shelf of the “Audio EQ Cookbook” by R. Bristow-Johnson at 5283 Hz, with -9.477 dB and
/// a slope of 0.4845. Up to 20 kHz, it is within 0.07 dB of the curve for CDs, that of 50 and 15 µs.
const IN: [f64; 3] = [0.460_350_78, -0.284_408_21, 0.033_888_77];
const OUT: [f64; 2] = [-1.054_291_46, 0.264_122_8];

/// Turns the treble of sound down, one piece after another.
#[derive(Clone, Debug, Default)]
pub(super) struct Treble {
    /// The last two samples that went in and came out, for each side.
    sides: Option<[[[f64; 2]; 2]; 2]>,
}

impl Treble {
    /// Start at a sector of a song with pre-emphasis. If the sound goes on from another such sector, this
    /// begins with that one, which is enough for the same sound as if it had begun long before. A song that
    /// goes on from the one before it would click otherwise.
    pub(super) fn at<S: Source + ?Sized>(sector: u32, source: &S, contents: &Contents) -> Self {
        let mut treble = Self::default();
        let before = sector.checked_sub(1);
        if let Some(before) = before.filter(|&before| contents.has_emphasis(before)) {
            let mut sound = [Frame::default(); FRAMES as usize];
            // Without it, the start is as good as that of a song that nothing is before.
            if source.read(before, &mut sound).is_ok() {
                treble.turn_down(&mut sound);
            }
        }
        treble
    }

    /// Turn down the treble of sound that follows what this has had before.
    pub(super) fn turn_down(&mut self, sound: &mut [Frame]) {
        let Some(first) = sound.first() else { return };
        // As if the first sample had been there forever. Silence would make a click of the start of
        // a song that goes on from the one before.
        let start = samples(*first).map(|sample| [[f64::from(sample); 2]; 2]);
        let sides = self.sides.get_or_insert(start);
        for frame in sound {
            let mut new = samples(*frame);
            for (sample, [before, after]) in new.iter_mut().zip(sides.iter_mut()) {
                let now = f64::from(*sample);
                let out = IN[0] * now + IN[1] * before[0] + IN[2] * before[1]
                    - OUT[0] * after[0]
                    - OUT[1] * after[1];
                *before = [now, before[0]];
                *after = [out, after[0]];
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "it is rounded, and kept to what a sample can be"
                )]
                let rounded = out.round() as i16;
                *sample = rounded;
            }
            let [[a, b], [c, d]] = new.map(i16::to_le_bytes);
            *frame = [a, b, c, d];
        }
    }
}

/// The samples for the left and the right side.
fn samples([a, b, c, d]: Frame) -> [i16; 2] {
    [i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d])]
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use super::*;

    const RATE: f64 = 44_100.0;

    /// A tone on the left side and the opposite of it on the right one.
    fn tone(pitch: f64, frames: u32) -> Vec<Frame> {
        let sample = |frame: u32| (TAU * pitch * f64::from(frame) / RATE).sin() * 20_000.0;
        let frames = (0..frames).map(|frame| {
            #[expect(clippy::cast_possible_truncation, reason = "it is not that loud")]
            let sample = sample(frame).round() as i16;
            let ([a, b], [c, d]) = (sample.to_le_bytes(), (-sample).to_le_bytes());
            [a, b, c, d]
        });
        frames.collect()
    }

    fn loudness(sound: &[Frame], side: usize) -> f64 {
        let squares = sound.iter().map(|frame| f64::from(samples(*frame)[side]));
        squares.map(|sample| sample * sample).sum::<f64>().sqrt()
    }

    #[test]
    fn the_treble_follows_the_curve_for_cds() {
        for pitch in [50.0, 1000.0, 3183.0, 5000.0, 10_000.0, 16_000.0, 20_000.0] {
            let sound = tone(pitch, 44_100);
            let mut new = sound.clone();
            Treble::default().turn_down(&mut new);
            let part = |time: f64| 1.0 + (TAU * pitch * time).powi(2);
            let wanted = 10.0 * (part(15e-6) / part(50e-6)).log10();
            for side in 0..2 {
                let change = 20.0 * (loudness(&new, side) / loudness(&sound, side)).log10();
                assert!((change - wanted).abs() < 0.07, "{pitch}: {change} {wanted}");
            }
        }
    }

    #[test]
    fn pieces_come_out_like_the_whole() {
        let sound = tone(7000.0, 5000);
        let mut whole = sound.clone();
        Treble::default().turn_down(&mut whole);
        let mut pieces = sound;
        let mut treble = Treble::default();
        for piece in pieces.chunks_mut(588) {
            treble.turn_down(piece);
        }
        treble.turn_down(&mut []);
        assert_eq!(pieces, whole);
    }

    #[test]
    fn a_start_in_the_middle_makes_no_click() {
        let loud = [i16::MIN.to_le_bytes(), i16::MAX.to_le_bytes()].concat();
        let loud: Frame = loud.try_into().unwrap();
        let mut sound = vec![loud; 100];
        Treble::default().turn_down(&mut sound);
        assert!(sound.iter().all(|frame| *frame == loud));
    }
}
