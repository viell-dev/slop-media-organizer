use std::{
    f64::consts::TAU,
    fs,
    path::PathBuf,
    sync::atomic::Ordering,
    thread,
    time::{Duration, Instant},
};

use super::*;
use crate::testing;

/// Write a WAV file with these samples of 16 bits, of all channels in turn. `speakers` has a bit
/// for each channel.
fn write(path: &Path, rate: u32, speakers: u32, samples: &[f64]) {
    let channels = speakers.count_ones();
    let size = u32::try_from(samples.len() * 2).unwrap();
    let mut file = Vec::new();
    let mut long = |numbers: &[u32]| file.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
    let text = |text: &[u8; 4]| u32::from_le_bytes(*text);
    long(&[text(b"RIFF"), 60 + size, text(b"WAVE"), text(b"fmt "), 40]);
    // The extensible format, for the speakers.
    long(&[
        0xFFFE | channels << 16,
        rate,
        rate * channels * 2,
        (channels * 2) | (16 << 16),
    ]);
    long(&[
        0x0010_0016,
        speakers,
        1,
        0x0010_0000,
        0xAA00_0080,
        0x719B_3800,
    ]);
    long(&[text(b"data"), size]);
    #[expect(clippy::cast_possible_truncation, reason = "they are in range")]
    let samples = samples
        .iter()
        .map(|sample| (sample * 32768.0).round() as i16);
    file.extend(samples.flat_map(i16::to_le_bytes));
    fs::write(path, file).unwrap();
}

/// Seconds, and the level of each channel in dB below the highest one.
type Part<'a> = (f64, &'a [f64]);

/// A tone with these parts.
fn tone(rate: u32, parts: &[Part]) -> Vec<f64> {
    let mut samples = Vec::new();
    let mut time = 0;
    for (seconds, levels) in parts {
        let gains: Vec<_> = levels.iter().map(|db| 10_f64.powf(db / 20.0)).collect();
        let end = f64::from(time) + seconds * f64::from(rate);
        while f64::from(time) < end {
            let sample = (f64::from(time) / f64::from(rate) * 1000.0 * TAU).sin();
            samples.extend(gains.iter().map(|gain| gain * sample));
            time += 1;
        }
    }
    samples
}

fn measure(path: &Path) -> Loudness {
    Loudness::measure(path, &AtomicBool::new(false)).unwrap()
}

fn gain(values: &Values) -> f64 {
    values.gain.strip_suffix(" dB").unwrap().parse().unwrap()
}

const STEREO: u32 = 0x3;

#[test]
fn each_part_measures_as_a_file_cut_at_the_same_samples() {
    use crate::{player::Part, subtracks::Position};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("recording.wav");
    let rate = 44_100;
    let mut samples = tone(rate, &[(4.0, &[-30.0, -28.0])]);
    // Both sides of a CUE border, a gap and an end have different peaks. None of the
    // borders is at the edge of a block from the decoder.
    let start = 2 * 588;
    let border = 2 * 76 * 588;
    let end = 2 * 44_100 * 2;
    // At 44.1 kHz, 3009 ms falls between frames 132696 and 132697.
    let last = 2 * 132_696;
    for (index, peak) in [
        (start - 1, 0.875),
        (start, 0.5),
        (border, 0.25),
        (end, 0.75),
        (last, 0.125),
    ] {
        samples[index] = peak;
    }
    write(&path, rate, STEREO, &samples);
    let time = |frames| Position::frames(frames).time();
    let parts = [
        Part {
            start: time(76),
            end: Some(time(150)),
        },
        Part::default(),
        Part {
            start: Duration::from_millis(3009),
            end: None,
        },
        Part {
            start: time(1),
            end: Some(time(76)),
        },
    ];
    let measured = Loudness::measure_parts(&path, &parts, &AtomicBool::new(false)).unwrap();
    assert_eq!(measured.len(), parts.len());
    let cuts = [
        border..end,
        0..samples.len(),
        last..samples.len(),
        start..border,
    ];
    for (song, cut) in measured.iter().zip(cuts) {
        write(&path, rate, STEREO, &samples[cut]);
        let separate = measure(&path);
        assert_eq!(
            Values::of([song]).unwrap(),
            Values::of([&separate]).unwrap()
        );
    }
}

/// The signals with which the EBU has meters checked, from Tech 3341.
#[test]
fn the_signals_of_the_ebu_have_their_loudness() {
    let dir = tempfile::tempdir().unwrap();
    let (loud, soft, softer) = (&[-23.0; 2], &[-36.0; 2], &[-72.0; 2]);
    let cases: [(u32, &[Part], f64); 6] = [
        (STEREO, &[(20.0, loud)], -23.0),
        (STEREO, &[(20.0, &[-33.0; 2])], -33.0),
        (STEREO, &[(10.0, soft), (60.0, loud), (10.0, soft)], -23.0),
        (
            STEREO,
            &[
                (10.0, softer),
                (10.0, soft),
                (60.0, loud),
                (10.0, soft),
                (10.0, softer),
            ],
            -23.0,
        ),
        (
            STEREO,
            &[
                (20.0, &[-26.0; 2]),
                (20.1, &[-20.0; 2]),
                (20.0, &[-26.0; 2]),
            ],
            -23.0,
        ),
        // Left, right, center and two at the back.
        (0x37, &[(20.0, &[-28.0, -28.0, -24.0, -30.0, -30.0])], -23.0),
    ];
    thread::scope(|scope| {
        for (index, (speakers, parts, loudness)) in cases.into_iter().enumerate() {
            let path = dir.path().join(format!("{index}.wav"));
            scope.spawn(move || {
                write(&path, 48_000, speakers, &tone(48_000, parts));
                let values = Values::of([&measure(&path)]).unwrap();
                let expected = TARGET - loudness;
                assert!(
                    (gain(&values) - expected).abs() <= 0.1,
                    "{index}: {values:?}, not {expected}"
                );
            });
        }
    });
}

/// A tone that is cut in two: the first file starts low and ends loud, and the second goes on a
/// little louder. The values are those of `FFmpeg`'s meter and of `ebur128` on its own.
#[test]
fn files_are_measured_on_their_own_and_as_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut both = Vec::new();
    for index in 0..90 * 44_100 {
        let level = match index / 441_000 {
            0 | 1 => 0.05,
            2 => 0.15,
            3 => 0.2,
            _ => 0.5,
        };
        let sample = level * (TAU * 997.0 * f64::from(index) / 44_100.0).sin();
        both.extend([sample; 2]);
    }
    let (a, b) = both.split_at(2 * 1_323_000);
    let files = [("a", a), ("b", b), ("both", &both)].map(|(name, samples)| {
        let path = dir.path().join(format!("{name}.wav"));
        write(&path, 44_100, STEREO, samples);
        measure(&path)
    });
    let [a, b, both] = &files;
    let check = |files: &[&Loudness], expected: f64, peak| {
        let values = Values::of(files.iter().copied()).unwrap();
        assert!((gain(&values) - expected).abs() < 0.02, "{values:?}");
        assert_eq!(values.peak, peak);
        values
    };
    check(&[a], 2.39, "0.149994");
    check(&[b], -11.33, "0.500000");
    let one = check(&[a, b], -10.75, "0.500000");
    assert_eq!(
        check(&[b, a], -10.75, "0.500000"),
        one,
        "in the other order"
    );
    // The blocks that span the cut are missing.
    let whole = check(&[both], -10.73, "0.500000");
    assert!((gain(&whole) - gain(&one)).abs() <= 0.05);
    assert!(
        one.range.ends_with(" dB") && one.range != "0.00 dB",
        "{one:?}"
    );
}

#[test]
fn files_of_different_forms_are_measured_as_one() {
    let dir = tempfile::tempdir().unwrap();
    let file = |rate, speakers: u32, level: f64| {
        let path = dir.path().join(format!("{rate} {speakers}.wav"));
        let levels = vec![level; speakers.count_ones() as usize];
        write(&path, rate, speakers, &tone(rate, &[(3.0, &levels)]));
        measure(&path)
    };
    // One channel is as loud as two that are each 3 dB lower.
    let mono = file(22_050, 0x4, -20.0);
    let stereo = file(48_000, STEREO, -23.01);
    for files in [vec![&mono], vec![&stereo], vec![&mono, &stereo]] {
        let values = Values::of(files.iter().copied()).unwrap();
        assert!((gain(&values) - 5.0).abs() <= 0.1, "{values:?}");
    }
    // What is only for low sounds counts for the peak, but not for the loudness.
    let path = dir.path().join("low.wav");
    write(
        &path,
        48_000,
        0xB,
        &tone(48_000, &[(3.0, &[-23.0, -23.0, -6.0206])]),
    );
    let values = Values::of([&measure(&path)]).unwrap();
    assert!((gain(&values) - 5.0).abs() <= 0.1, "{values:?}");
    assert_eq!(values.peak, "0.500000");
}

/// By BS.1770, a channel counts for 1.5 dB more if its speaker is at a side.
#[test]
fn each_channel_counts_by_its_speaker() {
    let dir = tempfile::tempdir().unwrap();
    let (left, low, back_left, back, side_left, above) = (0x1, 0x8, 0x10, 0x100, 0x200, 0x1000);
    thread::scope(|scope| {
        // The speakers of a file, the one of the channel with the sound, and what that counts for.
        for (speakers, loud, more) in [
            (0x3, left, 0.0),
            // Four, five and six channels, with the ones behind at the back or at the sides.
            (0x107, back, 0.0),
            (0x33, back_left, 1.5),
            (0x37, back_left, 1.5),
            (0x60F, side_left, 1.5),
            // Seven and eight.
            (0x70F, back, 0.0),
            (0x70F, side_left, 1.5),
            (0x63F, back_left, 0.0),
            (0x63F, side_left, 1.5),
            (0x500F, above, 0.0),
        ] {
            let path = dir.path().join(format!("{speakers} {loud}.wav"));
            scope.spawn(move || {
                let bits = (0..32)
                    .map(|bit| 1 << bit)
                    .filter(|bit| speakers & bit != 0);
                let levels = bits.map(|bit| match bit {
                    _ if bit == loud => -20.0,
                    _ if bit == low => -10.0,
                    _ => -60.0,
                });
                let levels: Vec<_> = levels.collect();
                write(&path, 48_000, speakers, &tone(48_000, &[(3.0, &levels)]));
                let gain = gain(&Values::of([&measure(&path)]).unwrap());
                // One channel is 3 dB softer than two with the same level.
                let expected = TARGET - (-23.0 + more);
                assert!(
                    (gain - expected).abs() <= 0.1,
                    "{speakers:#x} {loud:#x}: {gain}, not {expected}"
                );
            });
        }
    });
}

#[test]
fn silence_and_very_short_files_have_no_values() {
    let dir = tempfile::tempdir().unwrap();
    let file = |name, samples: Vec<f64>| {
        let path = dir.path().join(name);
        write(&path, 44_100, STEREO, &samples);
        measure(&path)
    };
    let silent = file("silent.wav", vec![0.0; 88_200]);
    let short = file("short.wav", tone(44_100, &[(0.3, &[-6.0; 2])]));
    let loud = file("loud.wav", tone(44_100, &[(2.0, &[-23.0; 2])]));
    assert_eq!(Values::of([&silent]), None);
    assert_eq!(Values::of([&short]), None);
    assert_eq!(Values::of([]), None);
    // Beside another file they change nothing but the peak.
    let values = Values::of([&silent, &loud, &short]).unwrap();
    let alone = Values::of([&loud]).unwrap();
    assert_eq!(values.gain, alone.gain);
    assert_eq!([&*values.peak, &*alone.peak], ["0.501190", "0.070801"]);
}

#[test]
fn every_kind_of_file_can_be_measured() {
    for kind in [
        "aac", "aiff", "dff", "dsf", "flac", "m4a", "mka", "mp2", "mp3", "mpc", "oga", "ogg",
        "opus", "spx", "tak", "tta", "wav", "webm", "wma", "wv",
    ] {
        let path = fixture(&format!("tone.{kind}"));
        let loudness = measure(&path);
        assert!(
            (0.1..0.2).contains(&loudness.peak),
            "{kind}: {}",
            loudness.peak
        );
    }
}

#[test]
fn rf64_and_bw64_measure_like_the_same_wav() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.wav");
    let original = measure(&fixture("tone.wav"));
    for kind in [b"RF64", b"BW64"] {
        fs::write(&path, testing::long_wav(*kind)).unwrap();
        assert_eq!(measure(&path).peak.to_bits(), original.peak.to_bits());
    }
}

/// The sound of a video is measured like a song.
#[test]
fn every_kind_of_video_is_measured() {
    let videos = fs::read_dir(fixture("../videos")).unwrap();
    for video in videos {
        let path = video.unwrap().path();
        let loudness = measure(&path);
        let peak = 0.1..0.2;
        assert!(
            peak.contains(&loudness.peak),
            "{}: {}",
            path.display(),
            loudness.peak
        );
    }
    let silent = fixture("../playback/silent.mp4");
    let error = Loudness::measure(&silent, &AtomicBool::new(false)).unwrap_err();
    assert_eq!(error, "it has no sound that can be played");
}

fn fixture(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    folder.join(name)
}

#[test]
fn what_cannot_be_measured_has_a_reason() {
    let dir = tempfile::tempdir().unwrap();
    let text = dir.path().join("text.mp3");
    fs::write(&text, "not audio").unwrap();
    for (path, expected) in [
        (dir.path().join("gone.flac"), "not found"),
        (text, "it is not a recognized audio or video file"),
    ] {
        let error = Loudness::measure(&path, &AtomicBool::new(false)).unwrap_err();
        assert_eq!(error, expected);
    }
}

/// libmpv takes its length from its size, and would miss some sound in it.
#[test]
fn a_dsd_file_with_a_large_cover_is_measured() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.dsf");
    let song = testing::dsf_with_large_tag(4);
    fs::write(&path, &song).unwrap();
    assert!(measure(&path).peak < 0.001);
    fs::write(&path, &song[..500_000]).unwrap();
    let error = Loudness::measure(&path, &AtomicBool::new(false)).unwrap_err();
    assert_eq!(error, "it ends after 0:01 of 0:04");
}

/// The rest of it can be missing, or on a drive that is gone.
#[test]
fn a_file_that_ends_too_early_is_not_measured() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.flac");
    let song = fs::read(fixture("../playback/silence.flac")).unwrap();
    fs::write(&path, &song).unwrap();
    measure(&path);
    fs::write(&path, &song[..song.len() - 2000]).unwrap();
    let error = Loudness::measure(&path, &AtomicBool::new(false)).unwrap_err();
    assert!(
        error.starts_with("it ends after 0:") && error.ends_with(" of 1:00"),
        "{error}"
    );
}

#[test]
fn measuring_can_be_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("long.wav");
    write(&path, 8_000, 0x4, &vec![0.1; 8_000 * 3600]);
    let stop = AtomicBool::new(false);
    thread::scope(|scope| {
        let measured = scope.spawn(|| {
            let start = Instant::now();
            let _ = Loudness::measure(&path, &stop);
            start.elapsed()
        });
        thread::sleep(Duration::from_millis(50));
        stop.store(true, Ordering::Relaxed);
        assert!(measured.join().unwrap() < Duration::from_secs(1));
    });
    // Nothing of it is left to be waited for either.
    let stopped = Loudness::measure(&path, &AtomicBool::new(true));
    assert!(stopped.is_err() || Values::of([&stopped.unwrap()]).is_none());
    // What was decoded until then is there, and no more of it is decoded.
    let stop = AtomicBool::new(false);
    let take = |samples: &mut usize, more: &[f32]| {
        *samples += more.len();
        stop.store(true, Ordering::Relaxed);
    };
    let samples = decode(&path, &stop, Purpose::Measure, |_| Some(0), take).unwrap();
    assert!((1..8_000 * 60).contains(&samples), "{samples}");
}
