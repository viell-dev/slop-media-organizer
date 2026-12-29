//! How loud the low, middle and high tones of a file are at each moment, and the wave that they make
//! together, for a picture that moves with its sound.
//!
//! libmpv does not hand out the sound that it plays. The file is decoded a second time for this,
//! a few seconds ahead of what is heard, so that nothing here can disturb the playing.

use std::{
    array,
    collections::VecDeque,
    f64::consts::TAU,
    fmt, mem,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use super::{
    CLOSE_TIME, Closed,
    decode::{Purpose, RATE, decode},
};

/// How many parts the sound is divided into, from the lowest to the highest tones.
pub const PARTS: usize = 48;

/// The middle of the lowest and of the highest part, in Hz. The ones between them are at equal
/// distances to the ear.
const LOWEST: f64 = 40.0;
const HIGHEST: f64 = 16_000.0;

/// How wide each of them is, as a part of its middle.
const WIDTH: f64 = 0.2;

/// How many samples a moment has, and how many moments a second.
const SAMPLES: usize = 800;
const MOMENTS: f32 = 60.0;

/// How many points the wave of a moment has.
pub const POINTS: usize = 200;

/// What is as low as a level can be and as high, in decibels.
const SILENT: f32 = -50.0;
const LOUD: f32 = -8.0;

/// How long a level takes from the top to the bottom, and its mark, which waits before that, in
/// seconds.
const FALL: f32 = 0.7;
const MARK_FALL: f32 = 2.5;
const MARK_WAIT: f32 = 0.5;

/// What is left of the wave after one more moment, once there is no sound any more.
const WAVE_LEFT: f32 = 0.85;

/// How far ahead of what is heard the file is decoded, and how much of what was heard is kept.
const AHEAD: Duration = Duration::from_secs(3);
const KEPT: Duration = Duration::from_secs(1);

/// How far forward a jump can go without that the file is opened again.
const NEAR: Duration = Duration::from_secs(10);

/// The sound at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    /// How loud each part is, from the lowest tones to the highest, and from 0 to 1.
    pub levels: [f32; PARTS],
    /// The highest levels of late.
    pub marks: [f32; PARTS],
    /// The sound itself, from −1 to 1. That of the next moment goes on where it ends.
    pub wave: [f32; POINTS],
}

impl Moment {
    /// What becomes of it in one more moment of silence.
    #[must_use]
    pub fn fallen(mut self) -> Self {
        for (level, step) in [(&mut self.levels, FALL), (&mut self.marks, MARK_FALL)] {
            for level in level {
                *level = (*level - 1.0 / (step * MOMENTS)).max(0.0);
            }
        }
        self.wave = self.wave.map(|point| point * WAVE_LEFT);
        self
    }

    /// Whether nothing is left of it.
    #[must_use]
    pub fn is_silent(&self) -> bool {
        self.levels
            .iter()
            .chain(&self.marks)
            .all(|level| *level <= 0.0)
    }
}

/// Lets a part of the sound through, and little of what is beside it.
#[derive(Clone, Copy, Default)]
struct Filter {
    /// What it multiplies the sound with, and what came out of it before.
    factors: [f64; 3],
    came_in: [f64; 2],
    came_out: [f64; 2],
}

impl Filter {
    /// One around this frequency, as wide as this part of it. This is the band-pass filter of the
    /// usual collection by Robert Bristow-Johnson.
    fn new(middle: f64, width: f64) -> Self {
        let angle = TAU * middle / f64::from(RATE);
        let wide = angle.sin() * width / 2.0;
        let whole = 1.0 + wide;
        Self {
            factors: [
                wide / whole,
                -2.0 * angle.cos() / whole,
                (1.0 - wide) / whole,
            ],
            ..Self::default()
        }
    }

    fn pass(&mut self, sample: f64) -> f64 {
        let [now, last, before] = self.factors;
        let out =
            now * (sample - self.came_in[1]) - last * self.came_out[0] - before * self.came_out[1];
        self.came_in = [sample, self.came_in[0]];
        self.came_out = [out, self.came_out[0]];
        out
    }
}

/// Makes moments of samples.
struct Meter {
    filters: [[Filter; 2]; PARTS],
    /// The power of each part in the moment so far, its wave, and how many samples of it there were.
    power: [f64; PARTS],
    wave: [f32; POINTS],
    samples: usize,
    last: Moment,
    /// How many moments ago each mark was set.
    since: [f32; PARTS],
}

impl Meter {
    fn new() -> Self {
        let last = f64::from(u8::try_from(PARTS - 1).expect("there are fewer than 256"));
        let step = (HIGHEST / LOWEST).powf(last.recip());
        let mut middle = LOWEST;
        let filters = array::from_fn(|_| {
            let filter = Filter::new(middle, WIDTH);
            middle *= step;
            [filter; 2]
        });
        Self {
            filters,
            power: [0.0; PARTS],
            wave: [0.0; POINTS],
            samples: 0,
            last: Moment {
                levels: [0.0; PARTS],
                marks: [0.0; PARTS],
                wave: [0.0; POINTS],
            },
            since: [0.0; PARTS],
        }
    }

    /// Take these samples, and give each moment that they complete to `done`.
    fn add(&mut self, samples: &[f32], mut done: impl FnMut(Moment)) {
        for &sample in samples {
            for (filters, power) in self.filters.iter_mut().zip(&mut self.power) {
                let [first, second] = filters;
                let part = second.pass(first.pass(sample.into()));
                *power += part * part;
            }
            self.wave[self.samples * POINTS / SAMPLES] += sample;
            self.samples += 1;
            if self.samples == SAMPLES {
                done(self.finish());
            }
        }
    }

    fn finish(&mut self) -> Moment {
        #[expect(clippy::cast_precision_loss, reason = "they are few")]
        let (samples, each) = (SAMPLES as f64, (SAMPLES / POINTS) as f32);
        self.last.wave = mem::replace(&mut self.wave, [0.0; POINTS]).map(|sum| sum / each);
        for (part, power) in self.power.iter_mut().enumerate() {
            #[expect(clippy::cast_possible_truncation, reason = "this is exact enough")]
            let mean = (*power / samples) as f32;
            *power = 0.0;
            let level = 10.0 * mean.max(f32::MIN_POSITIVE).log10();
            let level = ((level - SILENT) / (LOUD - SILENT)).clamp(0.0, 1.0);
            let fallen = self.last.levels[part] - 1.0 / (FALL * MOMENTS);
            self.last.levels[part] = level.max(fallen).max(0.0);
            self.since[part] += 1.0 / MOMENTS;
            let mark = &mut self.last.marks[part];
            if self.last.levels[part] >= *mark {
                *mark = self.last.levels[part];
                self.since[part] = 0.0;
            } else if self.since[part] > MARK_WAIT {
                *mark -= 1.0 / (MARK_FALL * MOMENTS);
            }
        }
        self.samples = 0;
        self.last
    }
}

/// What is known of the file so far.
struct Known {
    /// The moments, of which the first one is the one with this number.
    moments: VecDeque<Moment>,
    first: usize,
    /// The one that is heard.
    heard: usize,
    /// Whether nothing is to be decoded any more.
    stop: bool,
    /// Whether the file is closed.
    closed: bool,
}

/// One file that is decoded from one position on.
struct Run {
    path: PathBuf,
    from: Duration,
    stop: AtomicBool,
    known: Mutex<Known>,
    /// Told after each change of what is `heard`, and of the two after it.
    changed: Condvar,
}

/// The number of the moment at this time.
fn moment(time: Duration) -> usize {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "no file is that long"
    )]
    let number = (time.as_secs_f64() * f64::from(MOMENTS)) as usize;
    number
}

impl Run {
    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn decode(&self) {
        let purpose = Purpose::Show(self.from);
        let take = |meter: &mut Meter, samples: &[f32]| {
            // This is less than half a second.
            meter.add(samples, |moment| self.known().moments.push_back(moment));
            self.wait();
        };
        // Whatever is wrong with the file, the player says it.
        let _ = decode(
            &self.path,
            &self.stop,
            purpose,
            |_| Some(Meter::new()),
            take,
        );
        self.known().closed = true;
        self.changed.notify_all();
    }

    /// Wait until more is needed, and forget what is not.
    fn wait(&self) {
        let mut known = self.known();
        loop {
            let old = known.heard.saturating_sub(moment(KEPT) + known.first);
            let old = old.min(known.moments.len());
            known.moments.drain(..old);
            known.first += old;
            let end = known.first + known.moments.len();
            if known.stop || end < known.heard + moment(AHEAD) {
                return;
            }
            known = self
                .changed
                .wait(known)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        self.known().stop = true;
        self.changed.notify_all();
    }

    /// Wait until the file is closed, but not past this time.
    fn wait_closed(&self, end: Instant) {
        let left = end.saturating_duration_since(Instant::now());
        let open = |known: &mut Known| !known.closed;
        drop(self.changed.wait_timeout_while(self.known(), left, open));
    }
}

/// The levels of the file that is played, as long as someone looks at them.
#[derive(Default)]
pub struct Spectrum {
    run: Option<Arc<Run>>,
}

/// What there is to see of a sound.
#[derive(Clone, Copy, Debug, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "there is one at a time, and an allocation for each picture would cost more"
)]
pub enum Sight {
    /// The levels at that position.
    Moment(Moment),
    /// It is still to come, as the file has just been opened, or the player has gone to another
    /// place in it.
    Soon,
    /// Nothing, as the file cannot be decoded, or not that far.
    Nothing,
}

impl Spectrum {
    /// Look at this file, an absolute path, at this position.
    pub fn at(&mut self, path: &Path, position: Duration) -> Sight {
        if let Some(run) = &self.run {
            let number = moment(position);
            let mut known = run.known();
            let near = known.heard + moment(NEAR);
            if run.path == path && !known.stop && (known.first..=near).contains(&number) {
                known.heard = number;
                let sight = match known.moments.get(number - known.first) {
                    Some(moment) => Sight::Moment(*moment),
                    None if known.closed => Sight::Nothing,
                    None => Sight::Soon,
                };
                drop(known);
                run.changed.notify_all();
                return sight;
            }
            let closed = known.closed;
            drop(known);
            // Only one file is open at a time, also if its drive does not answer.
            if !closed {
                run.stop();
                return Sight::Soon;
            }
        }
        self.start(path, position);
        Sight::Soon
    }

    fn start(&mut self, path: &Path, position: Duration) {
        let number = moment(position);
        let run = Arc::new(Run {
            path: path.to_owned(),
            from: position,
            stop: AtomicBool::new(false),
            known: Mutex::new(Known {
                moments: VecDeque::new(),
                first: number,
                heard: number,
                stop: false,
                closed: false,
            }),
            changed: Condvar::new(),
        });
        let decoding = Arc::clone(&run);
        let thread = thread::Builder::new().name("spectrum".into());
        if thread.spawn(move || decoding.decode()).is_err() {
            run.known().closed = true;
        }
        self.run = Some(run);
    }

    /// Close the file. The next look opens it again.
    pub fn stop(&self) {
        if let Some(run) = &self.run {
            run.stop();
        }
    }

    /// Close the file, and have this wait for that as well.
    #[must_use]
    pub fn close_with(&self, player: Closed) -> Closed {
        self.stop();
        Closed {
            spectrum: self.run.clone().map(Showing),
            ..player
        }
    }
}

impl Drop for Spectrum {
    /// A program does not end while libmpv waits for its samples to be taken.
    fn drop(&mut self) {
        if let Some(run) = &self.run {
            run.stop();
            run.wait_closed(Instant::now() + CLOSE_TIME);
        }
    }
}

/// The file that a [`Spectrum`] has open.
pub(super) struct Showing(Arc<Run>);

impl Showing {
    /// Wait until it is closed, but not past this time.
    pub(super) fn wait(&self, end: Instant) {
        self.0.wait_closed(end);
    }
}

impl fmt::Debug for Showing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Showing").field(&self.0.path).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::tests::{TIMEOUT, write_samples};

    /// So many samples of a tone, which is this loud.
    #[expect(clippy::cast_precision_loss, reason = "they are few")]
    fn tone(hertz: f64, rate: u32, loud: f64, samples: usize) -> impl Iterator<Item = f64> {
        let step = TAU * hertz / f64::from(rate);
        (0..samples).map(move |index| (index as f64 * step).sin() * loud)
    }

    /// Write a WAV file with a second of each of these tones.
    #[expect(clippy::cast_possible_truncation, reason = "they are in range")]
    fn write(path: &Path, tones: &[f64]) {
        let samples = tones
            .iter()
            .flat_map(|hertz| tone(*hertz, 44_100, 16_000.0, 44_100));
        let samples: Vec<_> = samples.map(|sample| sample as i16).collect();
        write_samples(path, &samples);
    }

    fn seconds(seconds: f64) -> Duration {
        Duration::from_secs_f64(seconds)
    }

    /// Look at this second until it is known what there is.
    fn see(spectrum: &mut Spectrum, path: &Path, second: f64) -> Sight {
        let start = Instant::now();
        loop {
            let sight = spectrum.at(path, seconds(second));
            if sight != Sight::Soon {
                return sight;
            }
            assert!(start.elapsed() < TIMEOUT, "nothing comes of {second}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn loudest(moment: &Moment) -> usize {
        let parts = moment.levels.iter().enumerate();
        parts.max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0
    }

    fn part(sight: &Sight) -> usize {
        match sight {
            Sight::Moment(moment) => loudest(moment),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_tone_is_as_high_as_it_is_loud() {
        let mut meter = Meter::new();
        let mut moments = Vec::new();
        // 440 Hz is close to the middle of the 20th part. A tone that goes up to a tenth is at −23 dB.
        let silence = std::iter::repeat_n(0.0, 96_000);
        let samples = tone(440.0, RATE, 0.1, 48_000).chain(silence);
        #[expect(clippy::cast_possible_truncation, reason = "it is exact enough")]
        let samples: Vec<_> = samples.map(|sample| sample as f32).collect();
        for samples in samples.chunks(1000) {
            meter.add(samples, |moment| moments.push(moment));
        }
        assert_eq!(moments.len(), 180);
        let heard = moments[50];
        assert_eq!(loudest(&heard), 19);
        let high = (-23.0 - SILENT) / (LOUD - SILENT);
        let level = heard.levels[19];
        assert!((level - high).abs() < 0.03, "{level} for {high}");
        assert!((heard.marks[19] - level).abs() < 0.03);
        // An octave is a little more than five parts.
        assert!(
            heard.levels[8] < 0.05 && heard.levels[30] < 0.05,
            "{heard:?}"
        );
        // A tone of 440 Hz begins to go up seven times in a sixtieth of a second, or eight.
        let ups = heard.wave.windows(2);
        let ups = ups.filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0).count();
        assert!((7..=8).contains(&ups), "{ups}");
        let highest = heard.wave.iter().copied().fold(0.0, f32::max);
        assert!((highest - 0.1).abs() < 0.002, "{highest}");
        // The bars go down first, and then the marks.
        let later = moments[60 + 25];
        assert!(later.levels[19] < level - 0.3);
        assert!((later.marks[19] - level).abs() < 0.03);
        assert!(moments[179].levels[19] <= 0.0 && moments[179].marks[19] < 0.3);
        let mut moment = heard;
        for _ in 0..180 {
            moment = moment.fallen();
        }
        assert!(moment.is_silent() && !heard.is_silent());
    }

    #[test]
    fn each_position_has_its_own_levels() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Tones.wav");
        write(&path, &[440.0, 5000.0, 100.0]);
        let mut spectrum = Spectrum::default();
        assert_eq!(part(&see(&mut spectrum, &path, 0.0)), 19);
        // Forward, back to where nothing is known any more, and right before a change.
        for (second, expected) in [(2.5, 7), (0.5, 19), (1.95, 38), (0.9, 19), (1.2, 38)] {
            let seen = part(&see(&mut spectrum, &path, second));
            assert_eq!(seen, expected, "at {second}");
        }
        assert_eq!(see(&mut spectrum, &path, 4.0), Sight::Nothing);
        let other = dir.path().join("Other.wav");
        write(&other, &[1000.0]);
        assert_eq!(part(&see(&mut spectrum, &other, 0.5)), 25);
        // Something that has no sound, or is not there.
        for name in ["Text.wav", "Gone.wav"] {
            let path = dir.path().join(name);
            if name == "Text.wav" {
                std::fs::write(&path, "no sound").unwrap();
            }
            assert_eq!(see(&mut spectrum, &path, 0.0), Sight::Nothing);
        }
    }

    #[test]
    fn a_file_is_only_open_while_someone_looks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Long.wav");
        write(&path, &[440.0; 30]);
        let mut spectrum = Spectrum::default();
        see(&mut spectrum, &path, 1.0);
        let run = Arc::clone(spectrum.run.as_ref().unwrap());
        let known = |run: &Run| {
            let known = run.known();
            (known.moments.len(), known.closed)
        };
        let start = Instant::now();
        while known(&run).0 < moment(AHEAD) && start.elapsed() < TIMEOUT {
            thread::sleep(Duration::from_millis(10));
        }
        thread::sleep(Duration::from_millis(200));
        // It is not decoded to its end, but only so far ahead, with what comes at once.
        let (moments, closed) = known(&run);
        let most = moment(AHEAD) + 60;
        assert!(
            (moment(AHEAD)..most).contains(&moments) && !closed,
            "{moments}"
        );
        let start = Instant::now();
        spectrum.stop();
        run.wait_closed(Instant::now() + TIMEOUT);
        assert!(known(&run).1 && start.elapsed() < Duration::from_secs(1));
        // The same place is there again after that, from a new look at the file.
        assert_eq!(spectrum.at(&path, seconds(1.0)), Sight::Soon);
        assert_eq!(part(&see(&mut spectrum, &path, 1.0)), 19);
    }
}
