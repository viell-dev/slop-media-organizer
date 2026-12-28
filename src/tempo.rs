//! The tempo of a file or song, and how far the estimates agree.

use std::{
    collections::VecDeque,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use crate::player::{Part, Purpose, decode};

pub(crate) const RATE: u32 = 44_100;
const SECOND: usize = RATE as usize;
const SECTION: usize = 30 * SECOND;
/// The detector keeps a spectrogram as well as a copy of the sound. Bound both for long recordings.
const LIMIT: usize = 10 * 60 * SECOND;

/// Whether the two detectors and three sections of a song agree.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Level {
    /// All five estimates agree. The music can still be counted at another rate.
    Consistent,
    /// They disagree, or some could not be made.
    Unsure,
}

/// A calculated tempo. Only the number goes into the tag.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Tempo {
    /// Beats per minute, rounded after comparing the estimates.
    pub bpm: u32,
    /// Agreement of the estimates.
    pub level: Level,
}

/// Measure songs in one pass over the file, including the whole recording if asked for.
/// The results are in the order of `parts`. A song without a measurable tempo gets `None`.
///
/// # Errors
///
/// Returns why the file could not be read, or that measurement was stopped.
pub fn measure_parts(
    path: &Path,
    parts: &[Part],
    stop: &AtomicBool,
) -> Result<Vec<Option<Tempo>>, String> {
    let start = |format: crate::player::Format| {
        (format.rate == RATE && format.channels == 1).then(|| Songs::new(parts))
    };
    let mut songs = decode(path, stop, Purpose::Tempo, start, |songs, samples| {
        songs.add(samples, stop);
    })?;
    songs.finish(true, stop);
    if stop.load(Ordering::Relaxed) {
        return Err("Stopped".into());
    }
    Ok(songs.results)
}

/// Only the last ten minutes can still be needed. Songs, even overlapping ones, share the buffer.
struct Songs {
    sound: VecDeque<f32>,
    position: u64,
    /// Sorted by the last sample needed, latest first.
    waiting: Vec<(usize, u64, u64)>,
    results: Vec<Option<Tempo>>,
}

impl Songs {
    fn new(parts: &[Part]) -> Self {
        let frame = |time: Duration| {
            let frame = (time.as_nanos() + 1) * u128::from(RATE) / 1_000_000_000;
            u64::try_from(frame).unwrap_or(u64::MAX)
        };
        let mut waiting: Vec<_> = parts
            .iter()
            .enumerate()
            .map(|(index, part)| {
                let start = frame(part.start);
                let end = part.end.map_or(u64::MAX, frame);
                (
                    index,
                    start,
                    end.min(start.saturating_add(LIMIT as u64 + 1)),
                )
            })
            .collect();
        waiting.sort_unstable_by_key(|&(_, _, end)| std::cmp::Reverse(end));
        Self {
            sound: VecDeque::new(),
            position: 0,
            waiting,
            results: vec![None; parts.len()],
        }
    }

    fn add(&mut self, samples: &[f32], stop: &AtomicBool) {
        if self.waiting.is_empty() {
            return;
        }
        self.sound.extend(samples);
        self.position += samples.len() as u64;
        self.finish(false, stop);
        let discard = self.sound.len().saturating_sub(LIMIT + 1);
        self.sound.drain(..discard);
    }

    fn finish(&mut self, eof: bool, stop: &AtomicBool) {
        let first = self.position - self.sound.len() as u64;
        while !stop.load(Ordering::Relaxed) {
            let Some((index, start, end)) = self
                .waiting
                .pop_if(|&mut (_, _, end)| eof || end <= self.position)
            else {
                break;
            };
            let end = end.min(self.position);
            if start < end {
                let offset = |at| usize::try_from(at - first).expect("in the buffer");
                let samples = &self.sound.make_contiguous()[offset(start)..offset(end)];
                self.results[index] = estimate(samples, stop);
            }
        }
    }
}

fn estimate(samples: &[f32], stop: &AtomicBool) -> Option<Tempo> {
    let whole = samples.len() <= LIMIT;
    let samples = &samples[..samples.len().min(LIMIT)];
    let main = rate(samples, stop)?;
    let consistent = whole
        && samples.len() >= 3 * SECTION
        && agrees(main, second_estimate(samples, stop), |index| {
            let start = (2 * index + 1) * samples.len() / 6 - SECTION / 2;
            rate(&samples[start..start + SECTION], stop)
        });
    let level = if consistent {
        Level::Consistent
    } else {
        Level::Unsure
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a positive, rounded tempo"
    )]
    let bpm = main.round() as u32;
    Some(Tempo { bpm, level })
}

/// Skip the remaining sections as soon as one check fails.
fn agrees(main: f64, second: Option<f64>, section: impl Fn(usize) -> Option<f64>) -> bool {
    let close = |other: Option<f64>, tolerance| {
        other.is_some_and(|other| (main - other).abs() <= main * tolerance)
    };
    close(second, 0.02) && (0..3).all(|index| close(section(index), 0.04))
}

fn rate(samples: &[f32], stop: &AtomicBool) -> Option<f64> {
    if samples.len() < SECOND * 3 || stop.load(Ordering::Relaxed) {
        return None;
    }
    let analysis =
        stratum_dsp::analyze_bpm(samples, RATE, &stratum_dsp::AnalysisConfig::default()).ok()?;
    let bpm = f64::from(analysis.bpm);
    (bpm.is_finite() && bpm >= 1.0).then_some(bpm)
}

/// The median rate between consecutive beats, following aubio's tempo example.
fn second_estimate(samples: &[f32], stop: &AtomicBool) -> Option<f64> {
    const HOP: usize = 512;
    let mut detector = aubio::Tempo::new(aubio::OnsetMode::SpecDiff, 1024, HOP, RATE).ok()?;
    let mut rates = Vec::new();
    let mut previous = None;
    for block in samples.chunks(HOP) {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let mut buffer = [0.0; HOP];
        buffer[..block.len()].copy_from_slice(block);
        if detector.do_result(&buffer[..]).ok()? != 0.0 {
            let now = f64::from(detector.get_last_s());
            if let Some(last) = previous.replace(now)
                && now > last
            {
                rates.push(60.0 / (now - last));
            }
        }
    }
    let n = rates.len();
    if n == 0 {
        return None;
    }
    rates.sort_unstable_by(f64::total_cmp);
    Some(f64::midpoint(rates[(n - 1) / 2], rates[n / 2]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_checks_need_an_estimate_in_range() {
        let sections = |i| Some([96.0, 100.0, 104.0][i]);
        assert!(agrees(100.0, Some(98.0), sections));
        assert!(!agrees(100.0, Some(102.01), sections));
        assert!(!agrees(100.0, None, sections));
        for different in 0..3 {
            for other in [None, Some(95.99), Some(200.0)] {
                assert!(!agrees(100.0, Some(100.0), |i| {
                    if i == different { other } else { sections(i) }
                }));
            }
        }
    }

    #[test]
    fn silence_short_clips_and_stopping_give_no_number() {
        let silence = vec![0.0; 4 * SECOND];
        let stop = AtomicBool::new(false);
        assert!(estimate(&silence, &stop).is_none());
        assert!(estimate(&[0.5; 64], &stop).is_none());
        stop.store(true, Ordering::Relaxed);
        assert!(estimate(&silence, &stop).is_none());
        let silence = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/playback/silence.flac");
        assert!(measure_parts(&silence, &[Part::default()], &stop).is_err());
    }

    #[test]
    fn songs_keep_their_own_sound_and_requested_order() {
        let stop = AtomicBool::new(false);
        let border = Duration::from_secs(8);
        let parts = [
            Part {
                start: border,
                end: None,
            },
            Part {
                start: Duration::ZERO,
                end: Some(border),
            },
            Part {
                start: border * 3,
                end: None,
            },
        ];
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("two songs.wav");
        let mut samples = vec![0; 12 * SECOND];
        for beat in samples[..8 * SECOND].chunks_mut(SECOND / 2) {
            beat[..800].fill(16_384);
        }
        crate::testing::write_samples(&path, &samples);
        let songs = measure_parts(&path, &parts, &stop).unwrap();
        let [None, Some(tempo), None] = songs[..] else {
            panic!("{songs:?}")
        };
        assert!(tempo.bpm.abs_diff(120) <= 4, "{tempo:?}");
        assert_eq!(tempo.level, Level::Unsure);
        // Short songs do not reach the cross-check. Exercise the other detector here too.
        let sound: Vec<_> = samples[..8 * SECOND]
            .iter()
            .map(|&s| f32::from(s) / 32768.0)
            .collect();
        let second = second_estimate(&sound, &stop).unwrap();
        assert!((second - 120.0).abs() < 4.0, "{second}");
    }
}
