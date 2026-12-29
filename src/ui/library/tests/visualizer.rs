//! The visualizer in the place of the picture of videos.

use std::{f64::consts::TAU, fs, path::Path, rc::Rc, time::Duration};

use gtk::{gdk, prelude::*};
use media_organizer::visualizer::Style;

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
    let visualizer = &library.player.video.visualizer;
    wait_for(|| {
        visualizer.is_mapped()
            && visualizer.moment().is_some_and(|moment| {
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
    wait_for(|| video.visualizer.is_mapped() && !video.visualizer.is_followed());
    assert!(video.visualizer.moment().is_none());
    play(&library, song);
    wait_for_tone(&library, false);
    activate(&library, "play-pause");
    wait_for(|| !video.visualizer.is_followed());
    assert!(video.visualizer.moment().is_some(), "it stands still");
    views(&window, &library);
    styles(&library);

    // While a video is played, it has the place and the button.
    play(&library, "playback/video.mp4");
    wait_for(|| video.shows());
    assert!(!video.visualizer.is_visible());
    assert_eq!(button(&library), ("Video".to_owned(), true));
    play(&library, song);
    wait_for_tone(&library, false);
    assert_eq!(button(&library), ("Visualizer".to_owned(), true));
    assert!(video.panel.is_visible());

    // It goes with its own button or that of the panel, and is left as it was in the next window.
    press_button(&video.panel, "Close Visualizer");
    assert_eq!(is_open(), (false, false));
    wait_for(|| !video.visualizer.is_followed());
    bar.picture.emit_clicked();
    wait_for_tone(&library, false);
    window.close();
    wait_for(|| !window.is_visible());
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| library.player.video.visualizer.is_mapped());
    assert_eq!(button(&library), ("Visualizer".to_owned(), true));
    let visualizer = &library.player.video.visualizer;
    assert_eq!(visualizer.style(), Style::Wave);
    // The line lies still.
    wait_for(|| brightest(&library) > Some(200) && !visualizer.is_followed());
    choose(&library, Style::Bars);
    assert_eq!(brightest(&library), None);
    window.close();
    wait_for(|| !window.is_visible());
}

/// Choose a style from the menu in the heading of the panel.
fn choose(library: &Library, style: Style) {
    let video = &library.player.video;
    let button = widgets::<gtk::MenuButton>(&video.panel)
        .into_iter()
        .find(gtk::MenuButton::is_visible)
        .unwrap();
    assert_eq!(button.tooltip_text().unwrap(), "Style");
    let menu = button.menu_model().unwrap();
    let styles = menu.item_link(0, "section").unwrap();
    let text = |item, name| {
        let value = styles.item_attribute_value(item, name, None).unwrap();
        value.str().unwrap().to_owned()
    };
    let item = (0..styles.n_items())
        .find(|item| text(*item, "label") == style.name())
        .unwrap();
    let target = text(item, "target").to_variant();
    video
        .visualizer
        .activate_action(&text(item, "action"), Some(&target))
        .unwrap();
    assert_eq!(video.visualizer.style(), style);
}

/// How bright the brightest place of the picture is, for the styles that have one.
fn brightest(library: &Library) -> Option<u8> {
    let pixels = library.player.video.visualizer.pixels()?;
    let colors = pixels.as_chunks::<4>().0.iter();
    colors.flat_map(|pixel| &pixel[..3]).max().copied()
}

/// See the sound in each style, first while the song is paused, and then while it goes on.
fn styles(library: &Library) {
    let visualizer = &library.player.video.visualizer;
    assert!(!visualizer.is_followed(), "it is paused");
    let jump = |seconds| {
        let number = library.player.number();
        let position = Duration::from_secs(seconds);
        library.player.jump(number, position);
        wait_for(|| {
            let played = library.player.played.borrow();
            let now = played.as_ref().unwrap().position();
            now.abs_diff(position) < Duration::from_millis(100) && !visualizer.is_followed()
        });
    };
    for style in Style::ALL.into_iter().filter(|style| *style != Style::Bars) {
        jump(15);
        choose(library, style);
        wait_for(|| !visualizer.is_followed());
        assert!(brightest(library) > Some(100), "{style:?}");
        // It shows the place that the song is at, also while it stands still.
        let high = visualizer.pixels();
        jump(5);
        wait_for(|| visualizer.pixels() != high && !visualizer.is_followed());
        assert!(brightest(library) > Some(100), "{style:?}");
    }

    // Where the panel has only room for its heading, the picture waits.
    let parent = library.player.video.panel.parent();
    let paned = parent.and_downcast::<gtk::Paned>().unwrap();
    let edge = paned.position();
    paned.set_position(paned.max_position());
    wait_for(|| visualizer.height() == 0);
    for style in [Style::Star, Style::Whirl] {
        choose(library, style);
        wait_for(|| !visualizer.is_followed());
        assert!(visualizer.pixels().is_some_and(|pixels| pixels.is_empty()));
    }
    // The same goes for one that was chosen while the song went on.
    activate(library, "play-pause");
    wait_for(|| visualizer.is_followed());
    activate(library, "play-pause");
    wait_for(|| !visualizer.is_followed());
    paned.set_position(edge);
    wait_for(|| brightest(library) > Some(100) && !visualizer.is_followed());

    activate(library, "play-pause");
    wait_for(|| visualizer.is_followed());
    choose(library, Style::Wave);
    wait_for(|| brightest(library) > Some(200));
}

/// Go to the theater and to the whole screen, where the keys go to other places in the song.
fn views(window: &gtk::ApplicationWindow, library: &Library) {
    let video = &library.player.video;
    let whole = window.child().unwrap();
    let press = |key| assert!(press_key(&whole, key, gdk::ModifierType::empty()));
    // A maximized window stays so. Not every desktop of these tests can do that.
    let maximized = cfg!(windows);
    let size = window.default_size();
    if maximized {
        window.maximize();
        wait_for(|| window.is_maximized());
    }
    press_button(&video.panel, "Theater mode");
    wait_for(|| video.theater.is_mapped() && video.visualizer.width() == whole.width());
    assert_eq!(window.is_maximized(), maximized);
    let position = || library.player.played.borrow().as_ref().unwrap().position();
    for jumps in 1..=3 {
        press(gdk::Key::Right);
        wait_for(|| position().as_secs() >= jumps * 5);
    }
    wait_for_tone(library, true);
    wait_for(|| !video.visualizer.is_followed());
    activate(library, "fullscreen");
    wait_for(|| video.visualizer.height() == whole.height());
    let close = widgets::<gtk::Button>(&video.theater)
        .into_iter()
        .find(|button| button.tooltip_text().as_deref() == Some("Close theater mode"))
        .unwrap();
    assert!(
        video.theater.is_mapped() && !close.is_mapped(),
        "it has no heading"
    );
    // The next start has the window as it was before.
    assert_eq!(video.was_maximized(), Some(maximized));
    assert_eq!(window.default_size(), size);
    press(gdk::Key::Escape);
    wait_for(|| close.is_mapped() && window.is_maximized() == maximized);
    assert_eq!(video.was_maximized(), None);
    press(gdk::Key::Escape);
    assert_eq!(video.view(), View::Panel);
    wait_for(|| library.canvas.is_mapped() && video.visualizer.width() < whole.width());
    assert_eq!(window.is_maximized(), maximized);
}
