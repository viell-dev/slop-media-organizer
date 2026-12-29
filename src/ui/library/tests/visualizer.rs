//! The visualizer in the place of the picture of videos.

use std::{f64::consts::TAU, fs, path::Path, rc::Rc};

use gtk::{gdk, prelude::*};

use super::{
    super::{Library, video::View},
    activate, build, enabled, paths,
    video::{button, play, press_button},
    wait_for, wait_for_library,
};
use crate::ui::testing::{press_key, widgets};

/// Write a WAV file with ten seconds of a low tone and then as much of a high one.
#[expect(clippy::cast_possible_truncation, reason = "they are in range")]
fn write(path: &Path) {
    const RATE: u32 = 8000;
    let samples = (0..RATE * 20).map(|index| {
        let hertz = if index < RATE * 10 { 200.0 } else { 2000.0 };
        let angle = TAU * hertz * f64::from(index) / f64::from(RATE);
        (angle.sin() * 16_000.0) as i16
    });
    let samples: Vec<_> = samples.flat_map(i16::to_le_bytes).collect();
    let size = u32::try_from(samples.len()).unwrap();
    let mut file = Vec::new();
    file.extend(b"RIFF");
    file.extend((36 + size).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    file.extend([1_u16, 1].map(u16::to_le_bytes).concat());
    file.extend([RATE, RATE * 2].map(u32::to_le_bytes).concat());
    file.extend([2_u16, 16].map(u16::to_le_bytes).concat());
    file.extend(b"data");
    file.extend(size.to_le_bytes());
    file.extend(samples);
    fs::write(path, file).unwrap();
}

/// Wait until the bars show a sound that is loudest in the lower half of them, or in the upper one.
fn wait_for_tone(library: &Library, high: bool) {
    let bars = &library.player.video.bars;
    wait_for(|| {
        bars.is_mapped()
            && bars.moment().is_some_and(|moment| {
                let half = moment.levels.len() / 2;
                let [low, up] = [&moment.levels[..half], &moment.levels[half..]]
                    .map(|levels| levels.iter().copied().fold(0.0, f32::max));
                low.max(up) > 0.5 && (up > low) == high
            })
    });
}

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let song = dir.path().join("Tones.wav");
    write(&song);
    let song = song.to_str().unwrap();
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for_library(&library, 0, 0);
    let bar = &library.player;
    let video = Rc::clone(&bar.video);
    let is_open = || (bar.picture.is_active(), video.panel.is_visible());
    assert_eq!(is_open(), (false, false), "it starts closed");
    assert!(!enabled(&library, "theater"));

    // It can be opened before anything is played, and has nothing to do then.
    bar.picture.emit_clicked();
    assert_eq!(is_open(), (true, true));
    wait_for(|| video.bars.is_mapped() && !video.bars.is_followed());
    assert!(video.bars.moment().is_none());
    play(&library, song);
    wait_for_tone(&library, false);
    activate(&library, "play-pause");
    wait_for(|| !video.bars.is_followed());
    assert!(video.bars.moment().is_some(), "it stands still");
    views(&window, &library);

    // While a video is played, it has the place and the button.
    play(&library, "playback/video.mp4");
    wait_for(|| video.shows());
    assert!(!video.bars.is_visible());
    assert_eq!(button(&library), ("Video".to_owned(), true));
    play(&library, song);
    wait_for_tone(&library, false);
    assert_eq!(button(&library), ("Visualizer".to_owned(), true));
    assert!(video.panel.is_visible());

    // It goes with its own button or that of the panel, and is left as it was in the next window.
    press_button(&video.panel, "Close Visualizer");
    assert_eq!(is_open(), (false, false));
    wait_for(|| !video.bars.is_followed());
    bar.picture.emit_clicked();
    wait_for_tone(&library, false);
    window.close();
    wait_for(|| !window.is_visible());
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| library.player.video.bars.is_mapped());
    assert_eq!(button(&library), ("Visualizer".to_owned(), true));
    window.close();
    wait_for(|| !window.is_visible());
}

/// Go to the theater and to the whole screen, where the keys go to other places in the song.
fn views(window: &gtk::ApplicationWindow, library: &Library) {
    let video = &library.player.video;
    let whole = window.child().unwrap();
    let press = |key| assert!(press_key(&whole, key, gdk::ModifierType::empty()));
    press_button(&video.panel, "Theater mode");
    wait_for(|| video.theater.is_mapped() && video.bars.width() == whole.width());
    let position = || library.player.played.borrow().as_ref().unwrap().position();
    for jumps in 1..=3 {
        press(gdk::Key::Right);
        wait_for(|| position().as_secs() >= jumps * 5);
    }
    wait_for_tone(library, true);
    wait_for(|| !video.bars.is_followed());
    activate(library, "fullscreen");
    wait_for(|| video.bars.height() == whole.height());
    let close = widgets::<gtk::Button>(&video.theater)
        .into_iter()
        .find(|button| button.tooltip_text().as_deref() == Some("Close theater mode"))
        .unwrap();
    assert!(
        video.theater.is_mapped() && !close.is_mapped(),
        "it has no heading"
    );
    press(gdk::Key::Escape);
    wait_for(|| close.is_mapped());
    press(gdk::Key::Escape);
    assert_eq!(video.view(), View::Panel);
    wait_for(|| library.canvas.is_mapped() && video.bars.width() < whole.width());
}
