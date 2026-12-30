//! Showing videos, in the panel, in the theater and on the whole screen.

use std::{fs, path::Path, rc::Rc, time::Duration};

use gtk::{gdk, prelude::*};
use media_organizer::player::{Contents, DiscMenu, DiscTitle, Event};

use super::{
    super::{live::unread_song, player::State, video::View},
    Library, activate, build, enabled, names, paths, refresh, wait_for, wait_for_library,
};
use crate::ui::{
    icons::Icon,
    testing::{press_key, widgets},
};

/// What the player's button for the picture is for now, and whether it is lit.
pub(super) fn button(library: &Library) -> (String, bool) {
    let button = &library.player.picture;
    assert!(button.is_sensitive() && button.is_visible());
    let tip = button.tooltip_text().unwrap();
    let what = tip.split(' ').next().unwrap();
    let icon = if what == "Video" {
        Icon::Video
    } else {
        Icon::Visualizer
    };
    assert_eq!(Icon::of(button), Some(icon));
    (what.to_owned(), button.is_active())
}

/// Press the button of a panel's heading that has this tooltip.
pub(super) fn press_button(panel: &gtk::Box, tip: &str) {
    let mut buttons = widgets::<gtk::Button>(panel).into_iter();
    let button = buttons.find(|button| button.tooltip_text().as_deref() == Some(tip));
    button.unwrap().emit_clicked();
}

pub(super) fn play(library: &Library, name: &str) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    library.player.play(&unread_song(&folder.join(name)));
    library.update_actions();
}

/// How many colors the middle of the picture has at a few places, once it is drawn. Without OpenGL,
/// the panel says so, and there is none.
pub(super) fn colors(library: &Library, area: &gtk::GLArea) -> Option<usize> {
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
    wait_for_library(&library, 0, 0);
    let video = Rc::clone(&library.player.video);
    let now_playing = &library.player.now_playing.widget;
    assert!(!enabled(&library, "fullscreen"));
    assert!(!video.panel.is_visible());
    let is = |what: &str, lit| assert_eq!(button(&library), (what.to_owned(), lit));
    is("Visualizer", false);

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
    wait_for(|| video.panel.height() > 200 && now_playing.height() > video.panel.height());
    let height = video.panel.height();
    now_playing.set_visible(false);
    wait_for(|| video.panel.height() > height * 2);
    now_playing.set_visible(true);
    wait_for(|| video.panel.height() == height);

    // Closed, it opens again with the button of the player.
    is("Video", true);
    press_button(&video.panel, "Close Video");
    assert!(!video.panel.is_visible() && !video.area.is_visible());
    is("Video", false);
    library.player.picture.emit_clicked();
    wait_for(|| video.panel.height() == height);
    is("Video", true);
    assert_eq!(drawn(4), has_picture);

    if has_picture {
        views(&window, &library);
        disc_menus(&window, &library);
    }
    choices(&library);

    // It goes away with the video. A song has none.
    activate(&library, "play-pause");
    wait_for(|| !video.panel.is_visible() && !enabled(&library, "fullscreen"));
    if has_picture {
        play(&library, "playback/silent.mp4");
        wait_for(|| video.panel.is_mapped());
    }
    play(&library, "playback/silence.flac");
    wait_for(|| !video.panel.is_visible());

    // It is left closed for the next video too, also with a song in between, and in the next window.
    // The visualizer goes its own way.
    is("Visualizer", false);
    play(&library, "playback/video.mp4");
    wait_for(|| video.panel.is_mapped());
    library.player.picture.emit_clicked();
    is("Video", false);
    play(&library, "playback/silence.flac");
    wait_for(|| !video.shows());
    library.player.picture.emit_clicked();
    is("Visualizer", true);
    play(&library, "playback/video.mp4");
    wait_for(|| video.shows());
    is("Video", false);
    assert!(!video.panel.is_visible());
    if has_picture {
        larger_while_closed(&library);
    }
    window.close();
    wait_for(|| !window.is_visible());
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for_library(&library, 0, 0);
    let video = &library.player.video;
    assert_eq!(button(&library), ("Visualizer".to_owned(), true));
    play(&library, "playback/video.mp4");
    wait_for(|| video.shows());
    assert_eq!(button(&library), ("Video".to_owned(), false));
    assert!(!video.panel.is_visible() && library.player.now_playing.widget.is_visible());
    window.close();
    wait_for(|| !window.is_visible());
    without_picture(app);
    navigation(app);
}

/// The theater has the picture of a video whose panel is closed, and the button closes it there.
fn larger_while_closed(library: &Library) {
    let video = &library.player.video;
    activate(library, "theater");
    wait_for(|| video.area.is_mapped());
    assert_eq!(button(library), ("Video".to_owned(), true));
    library.player.picture.emit_clicked();
    assert_eq!(button(library), ("Video".to_owned(), false));
    assert_eq!(video.view(), View::Panel);
    assert!(!video.panel.is_visible() && !video.area.is_visible());
}

/// Where OpenGL cannot be used, videos are heard, and the panel says why there is no picture.
fn without_picture(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let (window, library) = build(app, &paths(dir.path()), None);
    window.present();
    wait_for_library(&library, 0, 0);
    let video = &library.player.video;
    video.go_without_picture("it is not there");
    play(&library, "playback/silent.mp4");
    let failure = || match &library.player.played.borrow().as_ref()?.state {
        State::Failed(reason) => Some(reason.clone()),
        _ => None,
    };
    wait_for(|| failure().is_some());
    let expected = "it has no sound, and its picture cannot be shown";
    assert_eq!(failure().as_deref(), Some(expected));

    play(&library, "playback/concert.mkv");
    wait_for(|| video.panel.is_mapped() && video.places[0].reason.is_mapped());
    assert!(!video.area.get_visible());
    video.change_theater();
    wait_for(|| video.places[1].reason.is_mapped());
    assert_eq!(
        video.places[1].reason.text(),
        "There is no picture, as OpenGL cannot be used: it is not there"
    );
    video.change_theater();
    // It is not said in the place of the visualizer, as when a video is to follow a song.
    let reason = &video.places[0].reason;
    play(&library, "playback/silence.flac");
    wait_for(|| !video.shows());
    library.player.picture.emit_clicked();
    video.go_without_picture("it is not there");
    assert!(video.panel.is_visible() && !reason.get_visible());
    play(&library, "playback/concert.mkv");
    wait_for(|| reason.is_mapped());
    window.close();
    wait_for(|| !window.is_visible());
}

/// A selection made on the disc stays in this playlist entry. Test the actual rendering
/// area, whose aspect ratio need not be that of the video.
fn disc_menus(window: &gtk::ApplicationWindow, library: &Library) {
    let player = &library.player;
    let video = &player.video;
    let area = &video.area;
    let whole = window.child().unwrap();
    let press = |key| assert!(press_key(&whole, key, gdk::ModifierType::empty()));
    let length = |seconds| {
        wait_for(|| {
            player.seek.is_sensitive()
                && (seconds..seconds + 1.0).contains(&player.seek.adjustment().upper())
        });
    };
    let open = || {
        area.activate_action("video.disc", None).unwrap();
        wait_for(|| player.played.borrow().as_ref().unwrap().menu() == DiscMenu::Shown);
        assert!(player.time.text().is_empty() && !player.seek.is_sensitive());
        assert!(!player.played.borrow().as_ref().unwrap().can_seek());
        buttons_drawn(library);
    };
    let controllers = area.observe_controllers();
    let all = || controllers.iter::<gtk::glib::Object>().map(Result::unwrap);
    let point = |aspect: f64, side: f64| {
        let width = f64::from(area.width());
        let height = f64::from(area.height());
        let x = width / 2.0 + side * width.min(height * aspect) / 4.0;
        let y = height / 2.0;
        for motion in all().filter_map(|c| c.downcast::<gtk::EventControllerMotion>().ok()) {
            motion.emit_by_name::<()>("motion", &[&x, &y]);
        }
        (x, y)
    };
    let click = |aspect| {
        let (x, y) = point(aspect, 1.0);
        let clicks = all().filter_map(|c| c.downcast::<gtk::GestureClick>().ok());
        let button = clicks.filter(|click| click.button() == gdk::BUTTON_PRIMARY);
        for click in button {
            for signal in ["pressed", "released"] {
                click.emit_by_name::<()>(signal, &[&1, &x, &y]);
            }
        }
    };

    play(library, "discs/menu.iso");
    length(24.0);
    let button = widgets::<gtk::MenuButton>(&video.panel).remove(0);
    let items = widgets::<gtk::Widget>(&button.popover().unwrap());
    if !items.iter().any(|item| {
        item.type_().name() == "GtkModelButton" && item.property::<String>("text") == "Disc Menu"
    }) {
        return; // Older mpv.
    }
    let number = player.number();
    activate(library, "play-pause");
    library.canvas.grab_focus();
    open();
    assert!(area.is_focus());
    press(gdk::Key::Right);
    // GTK can send a motion signal without a real pointer event after a key press.
    point(4.0 / 3.0, -1.0);
    press(gdk::Key::Return);
    length(13.0);
    assert_eq!(player.number(), number);
    video.change_theater();
    wait_for(|| video.theater.is_mapped());
    // A disc can still show its menu after the player has given up waiting.
    let about = player.about.text();
    player.receive(number, Event::NoMenu("No menu"));
    assert_eq!(player.about.text(), "No menu");
    open();
    assert_eq!(player.about.text(), about);
    click(4.0 / 3.0);
    length(13.0);
    assert_eq!(player.number(), number);
    assert!(player.is(&State::Playing));
    video.change_theater();
    wait_for(|| video.panel.is_mapped());
    automatic_menu(library, &whole);
    video.change_theater();
    wait_for(|| video.theater.is_mapped());

    play(library, "discs/hdmv/BDMV/index.bdmv");
    length(24.0);
    activate(library, "fullscreen");
    wait_for(|| area.height() == whole.height());
    open();
    wait_for(|| !player.widget.is_visible());
    assert!(whole.cursor().is_none());
    click(16.0 / 9.0);
    length(13.0);
    assert_eq!(video.view(), View::Fullscreen);
    wait_for(|| whole.cursor().and_then(|c| c.name()).as_deref() == Some("none"));
    press(gdk::Key::Escape);
    press(gdk::Key::Escape);
    wait_for(|| video.panel.is_mapped());
    slow_menu(library);
}

// The titles are solid colors. Only the menu has two buttons on a third color.
fn buttons_drawn(library: &Library) {
    let area = &library.player.video.area;
    wait_for(|| colors(library, area).is_some_and(|count| count >= 3));
}

/// When the interview ends, the disc returns to its menu of its own accord.
fn automatic_menu(library: &Library, whole: &gtk::Widget) {
    let player = &library.player;
    library.canvas.grab_focus();
    assert!(library.canvas.is_focus());
    player
        .seek
        .emit_by_name::<bool>("change-value", &[&gtk::ScrollType::Jump, &11.0]);
    wait_for(|| player.played.borrow().as_ref().unwrap().menu() == DiscMenu::Shown);
    buttons_drawn(library);
    assert!(library.canvas.is_focus());
    assert!(!press_key(
        whole,
        gdk::Key::Return,
        gdk::ModifierType::empty()
    ));
}

/// Hold back the news that a Blu-ray menu is ready, as when Java starts slowly.
fn slow_menu(library: &Library) {
    let player = &library.player;
    // Start from direct playback, so the disc cannot send a menu of its own.
    play(library, "discs/hdmv/BDMV/index.bdmv");
    wait_for(|| player.played.borrow().as_ref().unwrap().menu() == DiscMenu::Available);
    activate(library, "play-pause");
    let number = player.number();
    let about = player.about.text();
    let report = |menu| {
        player.receive(
            number,
            Event::Opened(Contents {
                picture: true,
                menu,
                titles: vec![DiscTitle {
                    number: 0,
                    chosen: false,
                    length: Duration::from_secs(24),
                }],
                ..Contents::default()
            }),
        );
    };
    report(DiscMenu::Opening);
    wait_for(|| player.about.text().contains("Titles"));
    assert!(player.time.text().is_empty() && !player.seek.is_sensitive());
    report(DiscMenu::Shown);
    assert_eq!(player.about.text(), about);
}

/// The menu goes to a chapter and changes the sound and the subtitles.
fn choices(library: &Library) {
    let video = &library.player.video;
    play(library, "playback/concert.mkv");
    wait_for(|| video.panel.is_mapped());
    activate(library, "play-pause");
    let position = || {
        let played = library.player.played.borrow();
        played.as_ref().unwrap().position().as_millis()
    };
    // The labels of what is chosen in the menu, which the first use of each of its pages builds.
    let chosen = || {
        let button = widgets::<gtk::MenuButton>(&video.panel).remove(0);
        let items = widgets::<gtk::Widget>(&button.popover().unwrap()).into_iter();
        let items = items.filter(|item| item.type_().name() == "GtkModelButton");
        let items = items.filter(|item| item.property::<bool>("active"));
        let texts: Vec<_> = items.map(|item| item.property::<String>("text")).collect();
        texts.join("\n")
    };
    let choose = |name: &str, number: i64, expected: &str| {
        let name = format!("video.{name}");
        let number = number.to_variant();
        video.panel.activate_action(&name, Some(&number)).unwrap();
        wait_for(|| chosen() == expected);
    };
    let sound = "English · FLAC stereo";
    wait_for(|| chosen() == format!("First_song · 0:00\n{sound}\nOff"));
    let second = "Second song · 0:01";
    choose("chapter", 1, &format!("{second}\n{sound}\nOff"));
    wait_for(|| position() == 1000);
    let sound = "Hall · Japanese · AC3 5.1";
    choose("audio", 2, &format!("{second}\n{sound}\nOff"));
    choose("subtitles", 2, &format!("{second}\n{sound}\nGerman"));
    choose("subtitles", 0, &format!("{second}\n{sound}\nOff"));

    // The keys for a page go through the chapters while the picture is large.
    let whole = library.window.upgrade().unwrap().child().unwrap();
    let press = |key| press_key(&whole, key, gdk::ModifierType::empty());
    video.change_theater();
    wait_for(|| video.theater.is_mapped());
    assert!(press(gdk::Key::Page_Down));
    wait_for(|| position() == 2500);
    assert!(press(gdk::Key::Page_Up));
    wait_for(|| position() < 2500);
    video.change_theater();
    wait_for(|| video.panel.is_mapped());
    long_list(library);
}

/// A list in the menu opens where the current chapter is.
fn long_list(library: &Library) {
    let video = &library.player.video;
    play(library, "playback/chapters.mkv");
    activate(library, "play-pause");
    let part = Some(40_i64.to_variant());
    wait_for(|| {
        let _ = video.panel.activate_action("video.chapter", part.as_ref());
        let played = library.player.played.borrow();
        played.as_ref().unwrap().position().as_millis() == 4000
    });
    let button = widgets::<gtk::MenuButton>(&video.panel).remove(0);
    button.popup();
    let menu = button.popover().unwrap();
    let items = || {
        let items = widgets::<gtk::Widget>(&menu).into_iter();
        items.filter(|item| item.type_().name() == "GtkModelButton" && item.is_mapped())
    };
    let text = |item: &gtk::Widget| item.property::<String>("text");
    let window = widgets::<gtk::ScrolledWindow>(&menu).remove(0);
    wait_for(|| window.height() > 0);
    let chapters = items().find(|item| text(item) == "Chapters");
    assert!(chapters.unwrap().activate());
    let is_shown = |name: &str| {
        let item = items().find(|item| text(item) == name).unwrap();
        let place = item.compute_bounds(&window).unwrap();
        let bottom = f64::from(place.y() + place.height());
        place.height() > 0.0 && place.y() >= 0.0 && bottom <= f64::from(window.height())
    };
    wait_for(|| is_shown("Part 41 · 0:04"));
    assert!(!is_shown("Part 1 · 0:00"));
    let chosen = items().find(|item| item.property("active"));
    assert_eq!(text(&chosen.unwrap()), "Part 41 · 0:04");
    menu.popdown();
    wait_for(|| !menu.is_mapped());
}

/// A video stays with the other files, also with a saved layout that had a Videos group.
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
    let paths = paths(dir.path());
    fs::create_dir_all(paths.settings.parent().unwrap()).unwrap();
    let saved = "[Navigation]\norder=videos,locations,all-files,library-1\n";
    fs::write(&paths.settings, saved).unwrap();
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for_library(&library, 1, 0);
    add("videos/video.mkv");
    refresh(&library);
    wait_for_library(&library, 2, 0);
    wait_for(|| names(&library) == ["tone.flac", "video.mkv"]);
    assert!(
        !library
            .navigation
            .rows()
            .contains(&(0, "Videos".to_owned()))
    );
    window.close();
    wait_for(|| !window.is_visible());

    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| library.summary.text() == "Entire collection · 2 files");
    assert_eq!(names(&library), ["tone.flac", "video.mkv"]);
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
