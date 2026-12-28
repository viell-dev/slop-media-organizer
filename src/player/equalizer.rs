//! Making parts of the sound louder or softer, by how high they are.

use std::fmt::Write;

/// The middle of each band in hertz, an octave apart.
pub const BANDS: [f64; 10] = [
    31.25, 62.5, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

/// How much a band or the preamp can be raised or lowered, in decibels.
pub const MOST: i8 = 12;

/// How far above its middle a band is raised. The filter leaves a band out that is higher than the
/// sound of a file can be, but makes silence of a file that ends exactly there, such as one with
/// 32,000 samples a second for the highest band.
const ABOVE: f64 = 1.0001;

/// How much louder each of the [`BANDS`] is, in decibels.
pub(super) type Bands = [i8; BANDS.len()];

/// How much louder the sound is to be, in whole decibels up to [`MOST`]. The default changes
/// nothing.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Equalizer {
    /// All of it. Lowered, this makes room for the bands that are raised.
    pub preamp: i8,
    /// Each of the [`BANDS`].
    pub bands: [i8; BANDS.len()],
}

impl Equalizer {
    /// How many times as loud all of the sound is to be.
    pub(super) fn factor(self) -> f64 {
        10_f64.powf(f64::from(self.preamp) / 20.0)
    }
}

/// The filters for the bands, each with a comma after it.
///
/// Those of the bands that stay as they are let the sound through untouched. They are there for a
/// change while a file plays, as adding one would interrupt it. They calculate with double
/// precision, as a single one is not enough for the lowest bands.
pub(super) fn filters(bands: Bands) -> String {
    let mut filters = String::new();
    for (index, (middle, gain)) in BANDS.iter().zip(bands).enumerate() {
        let used = u8::from(gain != 0);
        let middle = middle * ABOVE;
        let _ = write!(
            filters,
            "equalizer@{index}=frequency={middle}:width_type=o:width=1:gain={gain}:\
             precision=f64:enable={used},"
        );
    }
    filters
}

/// Which option of which filter gets which value to go from one to the other bands, in a file with
/// this many samples a second. The filter of a band that is too high for it takes no command.
///
/// A filter that was in use stays so without a gain. What it has added fades away then, while the
/// sound would jump if the filter was left out.
pub(super) fn changes(
    before: Bands,
    after: Bands,
    rate: f64,
) -> impl Iterator<Item = (String, &'static str, String)> {
    let bands = before.into_iter().zip(after).enumerate();
    let changed = bands.filter(move |(index, (before, after))| {
        before != after && BANDS[*index] * ABOVE < rate / 2.0
    });
    changed.flat_map(|(index, (_, gain))| {
        [("gain", gain.to_string()), ("enable", "1".to_owned())]
            .map(|(option, value)| (format!("equalizer@{index}"), option, value))
    })
}
