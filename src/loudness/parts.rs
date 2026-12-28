//! Measure several songs and possibly their whole recording in one pass. Each song starts with a
//! fresh meter, as it would in a file of its own.

use std::{ops::Range, path::Path, sync::atomic::AtomicBool, time::Duration};

use super::{Format, Loudness, Purpose, decode};
use crate::player::Part;

impl Loudness {
    /// Measure these parts of one file in the given order. They may overlap. The default part is
    /// the whole file. As in [`measure`](Self::measure), stopping leaves the measurements so far.
    ///
    /// # Errors
    ///
    /// Returns why the file cannot be played.
    pub fn measure_parts(
        path: &Path,
        parts: &[Part],
        stop: &AtomicBool,
    ) -> Result<Vec<Self>, String> {
        if parts.is_empty() {
            return Ok(Vec::new());
        }
        if parts == [Part::default()] {
            return Self::measure(path, stop).map(|one| vec![one]);
        }
        let start = |format| Meters::new(format, parts);
        let meters = decode(path, stop, Purpose::Measure, start, Meters::add)?;
        Ok(meters.finish())
    }
}

/// Like playback, take the frame at or just before the border. A CUE time can be rounded down by
/// half a nanosecond even when it falls exactly on a sample.
fn frame(time: Duration, rate: u32) -> u64 {
    let frames = (time.as_nanos() + 1) * u128::from(rate) / 1_000_000_000;
    u64::try_from(frames).unwrap_or(u64::MAX)
}

struct Meters {
    format: Format,
    position: u64,
    /// In reverse order of start, with their places in the result.
    waiting: Vec<(usize, Range<u64>)>,
    active: Vec<(usize, Range<u64>)>,
    /// Only the active meters need room for several seconds of samples.
    results: Vec<Option<Loudness>>,
}

impl Meters {
    fn new(format: Format, parts: &[Part]) -> Option<Self> {
        let border = |time| frame(time, format.rate);
        let ranges = parts
            .iter()
            .map(|part| border(part.start)..part.end.map_or(u64::MAX, border));
        let mut waiting: Vec<_> = ranges.enumerate().collect();
        waiting.sort_unstable_by_key(|(_, range)| std::cmp::Reverse(range.start));
        // Check the format before decoding, as for a single file.
        let mut results: Vec<_> = parts.iter().map(|_| None).collect();
        results[waiting.last()?.0] = Some(Loudness::start(format)?);
        Some(Self {
            format,
            position: 0,
            waiting,
            active: Vec::new(),
            results,
        })
    }

    fn add(&mut self, samples: &[f32]) {
        let channels = usize::from(self.format.channels);
        let next = self.position + (samples.len() / channels) as u64;
        while let Some(part) = self.waiting.pop_if(|(_, range)| range.start < next) {
            self.active.push(part);
        }
        let offset = |frame: u64| {
            let frames = frame.min(next).saturating_sub(self.position);
            usize::try_from(frames).expect("within this block") * channels
        };
        self.active.retain(|(index, range)| {
            let meter = self.results[*index].get_or_insert_with(|| {
                Loudness::start(self.format).expect("the format was checked")
            });
            if !range.is_empty() {
                meter.add(&samples[offset(range.start)..offset(range.end)]);
            }
            if range.end <= next {
                meter.finish();
                return false;
            }
            true
        });
        self.position = next;
    }

    fn finish(mut self) -> Vec<Loudness> {
        for (index, _) in self.active.into_iter().chain(self.waiting) {
            // A song that starts beyond the end has no sound.
            let meter = self.results[index].get_or_insert_with(|| {
                Loudness::start(self.format).expect("the format was checked")
            });
            meter.finish();
        }
        self.results.into_iter().flatten().collect()
    }
}
