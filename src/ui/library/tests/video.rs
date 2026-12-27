//! Showing videos, in the panel, in the theater and on the whole screen.

use std::{fs, path::Path, rc::Rc};

use gtk::{gdk, prelude::*};

use super::{
    super::{live::unread_song, video::View},
    Library, activate, build, enabled, names, paths, refresh, settled, wait_for,
};
use crate::ui::testing::{press_key, widgets};

/// Press the button of a panel's heading that has this tooltip.
fn press_button(panel: &gtk::Box, tip: &str) {
    let mut buttons = widgets::<gtk::Button>(panel).into_iter();
    let button = buttons.find(|button| button.tooltip_text().as_deref() == Some(tip));
    button.unwrap().emit_clicked();
}

fn play(library: &Library, name: &str) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    library.player.play(&unread_song(&folder.join(name)));
    library.update_actions();
}

/// How many colors the middle of the picture has at a few places, once it is drawn. Without OpenGL,
/// the panel says so, and there is none.
fn colors(library: &Library, area: &gtk::GLArea) -> Option<usize> {
    if !area.is_mapped() {
        return None;
    }
    let paintable = gtk::WidgetPaintable::new(Some(area));
    let snapshot = gtk::Snapshot::new();
    let (width, height) = (area.width(), area.height());
    paintable.snapshot(&snapshot, width.into(), height.into());
    let renderer = library.window.upgrade()?.renderer()?;
    let texture = renderer.render_texture(snapshot.to_node()?, None);
    let stride = usize::try_from(texture.width()).ok()? * 4;
    let rows = usize::try_from(texture.height()).ok()?;
    let mut data = vec![0; stride * rows];
    texture.download(&mut data, stride);
    let middle = &data[rows / 2 * stride..][..stride];
    let mut colors: Vec<_> = middle.chunks(4).step_by(8).collect();
    colors.sort_unstable();
    colors.dedup();
    Some(colors.len())
}

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| settled(&library, 0, 0));
    let video = Rc::clone(&library.player.video);
    let now_playing = &library.player.now_playing.widget;
    assert!(!enabled(&library, "fullscreen"));
    assert!(!video.panel.is_visible() && !video.toggle.is_visible());

    // The panel is there with the video. It stays below the one about the song, or takes its place.
    play(&library, "playback/video.mp4");
    wait_for(|| video.panel.is_mapped());
    activate(&library, "play-pause");
    let drawn = |least| {
        let area = &video.area;
        wait_for(|| !area.get_visible() || colors(&library, area).is_some_and(|all| all >= least));
        area.get_visible()
    };
    let has_picture = drawn(4);
    assert_eq!(has_picture, video.places[0].reason.text().is_empty());
    let height = video.panel.height();
    assert!(height > 200 && now_playing.height() > height);
    now_playing.set_visible(false);
    wait_for(|| video.panel.height() > height * 2);
    now_playing.set_visible(true);
    wait_for(|| video.panel.height() == height);

    // Closed, it opens again with its button.
    press_button(&video.panel, "Close Video");
    assert!(!video.panel.is_visible() && !video.area.is_visible());
    video.toggle.set_active(true);
    wait_for(|| video.panel.height() == height);
    assert_eq!(drawn(4), has_picture);

    views(&window, &library);

    // It goes away with the video. A song has none.
    activate(&library, "play-pause");
    wait_for(|| !video.panel.is_visible() && !enabled(&library, "fullscreen"));
    play(&library, "playback/silent.mp4");
    wait_for(|| video.panel.is_mapped());
    play(&library, "playback/silence.flac");
    wait_for(|| !video.panel.is_visible());

    // It is left closed for the next video too, and in the next window.
    video.toggle.set_active(false);
    play(&library, "playback/video.mp4");
    wait_for(|| video.toggle.is_visible());
    assert!(!video.panel.is_visible());
    window.close();
    wait_for(|| !window.is_visible());
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| settled(&library, 0, 0));
    assert!(!library.player.video.toggle.is_active());
    assert!(library.player.now_playing.widget.is_visible());
    window.close();
    wait_for(|| !window.is_visible());
    navigation(app);
}

/// The navigation has **Videos** while the library has any.
fn navigation(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let add = |file: &str| {
        let name = Path::new(file).file_name().unwrap();
        fs::copy(tests.join(file), music.join(name)).unwrap();
    };
    add("fixtures/tone.flac");
    let (window, library) = build(app, &paths(dir.path()), Some(music.clone()));
    window.present();
    wait_for(|| settled(&library, 1, 0));
    let navigation = &library.navigation;
    let shown = || navigation.rows().contains(&(0, "Videos".to_owned()));
    assert!(!shown());

    add("videos/video.mkv");
    refresh(&library);
    wait_for(shown);
    navigation.choose(0, "Videos");
    wait_for(|| library.summary.text() == "Videos · 1 file");
    // What is found while they are shown joins them.
    for file in ["fixtures/tone.mp3", "videos/video.avi"] {
        add(file);
    }
    refresh(&library);
    wait_for(|| library.summary.text() == "Videos · 2 files");
    assert_eq!(names(&library), ["video.avi", "video.mkv"]);

    window.close();
    wait_for(|| !window.is_visible());
}

/// Go to the theater and to the whole screen, and back step by step.
fn views(window: &gtk::ApplicationWindow, library: &Library) {
    let video = &library.player.video;
    let bar = &library.player.widget;
    let whole = window.child().unwrap();
    let press = |key| assert!(press_key(&whole, key, gdk::ModifierType::empty()));
    library.canvas.grab_focus();
    let panel = video.area.width();
    wait_for(|| enabled(library, "theater"));
    press_button(&video.panel, "Theater mode");
    wait_for(|| video.theater.is_mapped() && video.area.width() == whole.width());
    assert!(!library.canvas.is_mapped() && bar.is_mapped());
    assert!(video.area.height() < whole.height() - bar.height());

    activate(library, "fullscreen");
    assert_eq!(video.view(), View::Fullscreen);
    wait_for(|| video.area.height() == whole.height());
    assert!(bar.is_mapped(), "it is there at first");
    // It goes once the pointer rests.
    wait_for(|| !bar.is_visible());
    press(gdk::Key::Escape);
    assert_eq!(video.view(), View::Theater);
    wait_for(|| bar.is_mapped() && video.area.height() < whole.height() - bar.height());
    press(gdk::Key::Escape);
    assert_eq!(video.view(), View::Panel);
    wait_for(|| library.canvas.is_mapped() && video.area.width() == panel);
    assert!(!press_key(
        &whole,
        gdk::Key::Escape,
        gdk::ModifierType::empty()
    ));
}
