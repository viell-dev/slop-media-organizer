use std::f64::consts::TAU;

use super::*;

const RATE: u32 = 44_100;

const FLAT: Equalizer = Equalizer {
    preamp: 0,
    bands: [0; BANDS.len()],
};

/// Two seconds with a tone at each of these frequencies, all at once, each this loud.
fn tones(frequencies: &[f64], level: f64) -> Vec<i16> {
    let samples = (0..2 * RATE).map(|sample| {
        let time = f64::from(sample) / f64::from(RATE);
        let tones = frequencies.iter();
        let tones = tones.map(|frequency| (TAU * frequency * time).sin());
        #[expect(clippy::cast_possible_truncation, reason = "it is in range")]
        let sample = (tones.sum::<f64>() * level * 32768.0).round() as i16;
        sample
    });
    samples.collect()
}

/// How loud the tone with this frequency is in the samples.
fn level(samples: &[f32], frequency: f64) -> f64 {
    let (mut sine, mut cosine) = (0.0, 0.0);
    for (index, sample) in (0_u32..).zip(samples) {
        let angle = TAU * frequency * f64::from(index) / f64::from(RATE);
        sine += f64::from(*sample) * angle.sin();
        cosine += f64::from(*sample) * angle.cos();
    }
    let count = f64::from(u32::try_from(samples.len()).unwrap());
    sine.hypot(cosine) * 2.0 / count
}

/// An engine with this equalizer whose sound goes into a file, with another one that is open and
/// waits.
fn waiting(path: &Path, samples: &Path, equalizer: Equalizer) -> (Engine, Receiver<Message>) {
    let (wake, inbox) = mpsc::channel();
    let mut engine = engine(ReplayGain::Off, wake).unwrap();
    set(&mut engine, equalizer);
    engine.record(samples);
    engine.load(1, path.to_owned().into(), true).unwrap();
    wait_until_ready(&mut engine, &inbox);
    (engine, inbox)
}

fn set(engine: &mut Engine, equalizer: Equalizer) {
    let settings = Settings {
        equalizer,
        ..engine.settings
    };
    engine.set(settings).unwrap();
}

/// Play to the end, and return what was heard.
fn rest(mut engine: Engine, inbox: &Receiver<Message>, samples: &Path) -> Vec<f32> {
    engine.set_paused(false).unwrap();
    while engine.stage != Stage::Over {
        inbox.recv_timeout(TIMEOUT).unwrap();
        engine.take_events(&|_, _| {}).unwrap();
    }
    drop(engine);
    read_samples(samples)
}

/// What is heard of a file that starts with the first of these and goes on with the last one. The
/// change comes after about a second, as that much is ready by then.
fn changed(path: &Path, from: Equalizer, to: Equalizer) -> Vec<f32> {
    let dir = tempfile::tempdir().unwrap();
    let samples = dir.path().join("samples");
    let (mut engine, inbox) = waiting(path, &samples, from);
    let filters = engine.filters.get();
    set(&mut engine, to);
    assert_eq!(engine.filters.get(), filters, "they do not start again");
    rest(engine, &inbox, &samples)
}

#[test]
fn each_band_is_raised_by_itself() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tones.wav");
    let sound = tones(&BANDS, 0.05);
    write_samples(&path, &sound);
    let flat = changed(&path, FLAT, FLAT);
    let sound: Vec<_> = sound.into_iter().map(|s| f32::from(s) / 32768.0).collect();
    assert!(flat == sound, "nothing touches the sound");

    for band in 0..BANDS.len() {
        let mut equalizer = FLAT;
        equalizer.bands[band] = 6;
        let heard = changed(&path, equalizer, equalizer);
        // The lowest ones take a while to get there.
        let end = heard.len() / 2..;
        for (other, frequency) in BANDS.into_iter().enumerate() {
            let [before, after] = [&flat, &heard].map(|all| level(&all[end.clone()], frequency));
            let gain = 20.0 * (after / before).log10();
            let expected = match other.abs_diff(band) {
                0 => 5.9..6.1,
                1 => 0.3..3.0,
                _ => -0.1..1.0,
            };
            assert!(expected.contains(&gain), "{band} {other}: {gain}");
        }
    }
}

#[test]
fn a_change_loses_nothing_and_does_not_click() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.wav");
    write_samples(&path, &tones(&[50.0], 0.2));
    let rock = Equalizer {
        preamp: -5,
        bands: [5, 4, 2, -1, -3, -1, 2, 4, 5, 4],
    };
    for (from, to) in [(FLAT, rock), (rock, FLAT)] {
        let [before, after] = [from, to].map(|it| changed(&path, it, it));
        let heard = changed(&path, from, to);
        assert_eq!(heard.len(), before.len());
        let same = heard
            .iter()
            .zip(&before)
            .take_while(|(a, b)| (*a - *b).abs() < 1e-6);
        assert!((1..heard.len()).contains(&same.count()));
        let end = heard.iter().zip(&after).rev().take(1000);
        assert!(end.into_iter().all(|(a, b)| (a - b).abs() < 1e-3));
        // A jump is as sharp as it is high, and between the two levels that is more than 0.08.
        let bends = heard.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs());
        assert!(bends.fold(0.0, f32::max) < 0.01);
    }
}

/// The gain changes once for each decibel that a slider is dragged over, more often than it takes to
/// get there.
#[test]
fn a_slider_that_is_dragged_makes_no_steps() {
    let dir = tempfile::tempdir().unwrap();
    let [path, samples, commands] =
        ["level.wav", "samples", "commands"].map(|name| dir.path().join(name));
    write_samples(&path, &vec![8192; 2 * RATE as usize]);
    let changes = (0_u32..=12).map(|step| {
        let time = 1.0 + f64::from(step) / 60.0;
        let gain = 10_f64.powf(f64::from(step) / 20.0);
        format!("{time} volume@gain volume '{}';\n", toward(gain))
    });
    fs::write(&commands, changes.collect::<String>()).unwrap();
    let (engine, inbox) = waiting(&path, &samples, FLAT);
    // The filter for this sends each of them at its time.
    let commands = commands.to_str().unwrap().replace('\\', "/");
    let commands = commands.replace(':', "\\:");
    let level = Filters::default().to_string();
    let first = "volume@gain";
    let level = level.replace(first, &format!("asendcmd=f='{commands}',{first}"));
    engine.mpv.set_property("af", level.as_str()).unwrap();
    engine.go_to(Duration::ZERO, None).unwrap();
    let heard = rest(engine, &inbox, &samples);
    let heard = &heard[heard.len() - 2 * RATE as usize..];
    assert!((heard[0] - 0.25).abs() < 1e-6);
    let end = heard.last().unwrap();
    assert!((end - 0.25 * 10_f32.powf(0.6)).abs() < 1e-4, "{end}");
    let steps = heard.windows(2).map(|pair| (pair[1] - pair[0]).abs());
    let highest = steps.fold(0.0, f32::max);
    assert!((1e-4..3e-3).contains(&highest), "{highest}");
}

/// libmpv starts the filters again for each track.
#[test]
fn another_track_goes_on_with_a_change() {
    let dir = tempfile::tempdir().unwrap();
    let (path, samples) = (dir.path().join("tone.wav"), dir.path().join("samples"));
    write_samples(&path, &tones(&[1000.0], 0.1));
    let mut louder = FLAT;
    louder.bands[5] = 6;
    for (from, to, expected) in [(FLAT, louder, 0.1995), (louder, FLAT, 0.1)] {
        let (mut engine, inbox) = waiting(&path, &samples, from);
        engine
            .mpv
            .command("audio-add", &[path.to_str().unwrap(), "auto"])
            .unwrap();
        set(&mut engine, to);
        engine.choose(Kind::Audio, Some(2)).unwrap();
        let heard = rest(engine, &inbox, &samples);
        let level = level(&heard[heard.len() - RATE as usize / 2..], 1000.0);
        assert!((level / expected - 1.0).abs() < 0.01, "{level}");
    }
}

#[test]
fn other_places_and_files_go_on_with_a_change() {
    let dir = tempfile::tempdir().unwrap();
    let (path, samples) = (dir.path().join("tone.wav"), dir.path().join("samples"));
    write_samples(&path, &tones(&[1000.0], 0.1));
    let mut louder = FLAT;
    louder.bands[5] = 6;
    let (mut engine, inbox) = waiting(&path, &samples, FLAT);
    set(&mut engine, louder);
    // Leave more than the PCM output's 65,536 samples after the jump. Otherwise libmpv can
    // reach the end while paused and discard that sound before the next file is queued.
    engine.go_to(Duration::from_millis(250), None).unwrap();
    let next = Some((2, path.clone().into()));
    engine.set_next(1, next, false, &|_, _| {}).unwrap();
    let heard = rest(engine, &inbox, &samples);
    // What was ready before the jump can have been written already.
    let second = RATE as usize;
    let end = heard.last_chunk::<{ 3 * RATE as usize }>();
    let end = end.unwrap_or_else(|| panic!("only {} samples", heard.len()));
    for part in [&end[second / 2..second], &end[2 * second..]] {
        assert!((level(part, 1000.0) / 0.1995 - 1.0).abs() < 0.01);
    }
}

/// The highest bands are above what these files can have, or exactly at the end of it.
#[test]
fn files_with_fewer_samples_are_played() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("speech.wav");
    write_samples(&path, &tones(&[1000.0], 0.1));
    let file = fs::read(&path).unwrap();
    let all = Equalizer {
        preamp: -MOST,
        bands: [MOST; BANDS.len()],
    };
    for rate in [8000_u32, 11_025, 16_000, 22_050, 24_000, 32_000] {
        // With the same samples, the tone is lower.
        let mut file = file.clone();
        file[24..28].copy_from_slice(&rate.to_le_bytes());
        file[28..32].copy_from_slice(&(rate * 2).to_le_bytes());
        fs::write(&path, file).unwrap();
        for (from, to) in [(all, all), (FLAT, all)] {
            let heard = changed(&path, from, to);
            assert_eq!(heard.len(), 2 * RATE as usize);
            // The change comes in the second half.
            let end = heard[heard.len() - 10_000..].iter();
            let loudest = end.fold(0.0, |most: f32, sample| most.max(sample.abs()));
            assert!((0.1..0.3).contains(&loudest), "{rate}: {loudest}");
        }
    }
}
