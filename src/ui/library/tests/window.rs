//! The panels of the window: opening, closing and resizing them, what the next start has of that,
//! and toolbars that are too narrow for their controls.

use super::*;
use crate::ui::{library::player::Yielding, testing::widgets, toolbar::Toolbar};

fn toggle(window: &gtk::ApplicationWindow, name: &str) -> gtk::ToggleButton {
    let mut toggles = widgets::<gtk::ToggleButton>(window).into_iter();
    toggles
        .find(|toggle| toggle.tooltip_text().as_deref() == Some(name))
        .unwrap()
}

fn close(window: &gtk::ApplicationWindow, name: &str) {
    let mut buttons = widgets::<gtk::Button>(window).into_iter();
    let tip = format!("Close {name}");
    let button = buttons.find(|button| button.tooltip_text().as_deref() == Some(&*tip));
    button.unwrap().emit_clicked();
}

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    for folder in ["home", "root"] {
        fs::create_dir(dir.path().join(folder)).unwrap();
    }
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| settled(&library, 0, 0));
    let sides = &library.panels.get().unwrap().sides;
    let [navigation, lists, right] = [0, 1, 2].map(|side: usize| sides[side].pair.paned());
    let playlist = &library.player.playlist.widget;
    let now_playing = &library.player.now_playing.widget;
    wait_for(|| navigation.position() == panels::WIDTH && now_playing.width() == panels::WIDTH);
    let songs = &library.player.playlist.canvas;
    assert_eq!(
        songs.height(),
        11 * songs.row_height(),
        "ten songs and the headings"
    );
    give_way(&window, &library);
    right.set_position(right.position() + 30);
    wait_for(|| now_playing.width() == panels::WIDTH - 30);

    let [first, second] = ["Navigation", "Playlist"].map(|name| toggle(&window, name));
    assert!(first.is_active() && second.is_active());
    navigation.set_position(270);
    let height = playlist.height() - 40;
    lists.set_position(lists.position() + 40);
    wait_for(|| playlist.height() == height);
    close(&window, "Navigation");
    wait_for(|| !first.is_active() && second.is_active());
    second.set_active(false);
    wait_for(|| !playlist.is_visible());
    second.set_active(true);
    wait_for(|| playlist.height() == height);
    wrap(&window);
    leave_out(&window, &library);
    window.close();
    wait_for(|| !window.is_visible());

    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| settled(&library, 0, 0));
    let playlist = &library.player.playlist.widget;
    wait_for(|| playlist.height() == height);
    assert!(!toggle(&window, "Navigation").is_active());
    toggle(&window, "Navigation").set_active(true);
    let panels = library.panels.get().unwrap();
    wait_for(|| panels.sides[0].pair.paned().position() == 270);
    let now_playing = &library.player.now_playing.widget;
    assert_eq!(now_playing.width(), panels::WIDTH - 30);
    window.close();
    wait_for(|| !window.is_visible());
}

/// The files are the first to get less room, and every panel gets its size back.
fn give_way(window: &gtk::ApplicationWindow, library: &Library) {
    let sides = &library.panels.get().unwrap().sides;
    let [navigation, lists] = [0, 1].map(|side: usize| sides[side].pair.paned());
    let files = lists.start_child().unwrap();
    let now_playing = &library.player.now_playing.widget;
    let least =
        |widget: &gtk::Widget, height| widget.measure(gtk::Orientation::Horizontal, height).0;
    let width = files.width();
    // As far as the pointer could drag it.
    navigation.set_position(navigation.max_position());
    wait_for(|| files.width() == least(&files, files.height()));
    assert!(now_playing.width() < panels::WIDTH);
    navigation.set_position(panels::WIDTH);
    wait_for(|| files.width() == width && now_playing.width() == panels::WIDTH);

    // As in a window that is narrower by this. Without a window manager, X11 keeps the window.
    let content = window.child().unwrap();
    content.set_margin_end(100);
    wait_for(|| files.width() == width - 100);
    let shown = || [navigation.position(), now_playing.width()];
    assert_eq!(shown(), [panels::WIDTH; 2]);
    content.set_margin_end(0);
    wait_for(|| files.width() == width);
    assert_eq!(shown(), [panels::WIDTH; 2]);
}

/// In a narrow window, the player first leaves out what the app only plans to have, and then the
/// time. The seek track stays, however long the song is.
fn leave_out(window: &gtk::ApplicationWindow, library: &Library) {
    let time = &library.player.time;
    time.set_text("1:23:45");
    let row = widgets::<Yielding>(window).pop().unwrap();
    let buttons = widgets::<gtk::Button>(&row);
    let shown = |width| {
        let height = row.measure(gtk::Orientation::Vertical, -1).0;
        row.size_allocate(&gtk::Allocation::new(0, 0, width, height), -1);
        let buttons = buttons.iter().filter(|button| button.is_child_visible());
        (buttons.count(), time.is_child_visible())
    };
    let (least, all, ..) = row.measure(gtk::Orientation::Horizontal, -1);
    assert_eq!(shown(all), (5, true));
    assert_eq!(shown(all - 1), (4, true));
    let (_, button, ..) = buttons[4].measure(gtk::Orientation::Horizontal, -1);
    let two = 2 * (button + 12);
    assert_eq!(shown(all - two), (3, true));
    assert_eq!(shown(all - two - 1), (3, false));
    assert_eq!(shown(least), (3, false));
    assert_eq!(shown(all), (5, true), "they come back");
    let end = time.compute_bounds(&row).unwrap();
    assert!((f64::from(end.x() + end.width()) - f64::from(all)).abs() < 1.0);
    time.set_text("");
}

/// The search field and what is beside it go to a second line first, and the other controls to
/// further ones when those are too many as well.
fn wrap(window: &gtk::ApplicationWindow) {
    let toolbar = widgets::<Toolbar>(window).into_iter();
    let toolbar = toolbar.max_by_key(|toolbar| toolbar.observe_children().n_items());
    let toolbar = toolbar.unwrap();
    let buttons = widgets::<gtk::Button>(&toolbar);
    assert!(!buttons.iter().all(WidgetExt::is_sensitive));
    for button in buttons {
        let hand = button.cursor().and_then(|cursor| cursor.name());
        assert_eq!(
            hand.is_some(),
            button.is_sensitive(),
            "a hand says it works"
        );
    }
    let height = |width| toolbar.measure(gtk::Orientation::Vertical, width).0;
    let (narrowest, whole, ..) = toolbar.measure(gtk::Orientation::Horizontal, -1);
    let one = height(whole);
    let two = height(whole - 1);
    assert!(two > one && two < 3 * one);
    let end = toolbar.last_child().unwrap();
    let (_, end, ..) = end.measure(gtk::Orientation::Horizontal, -1);
    assert_eq!(height(whole - end), two, "the others still fit on one");
    // The last of the others makes a second line, which has room for the search field too.
    assert_eq!(height(whole - end - 7), two);
    assert!(height(narrowest) > two);
    divider();
}

/// A divider is only there between two controls on the same line.
fn divider() {
    let control = || {
        gtk::Box::builder()
            .width_request(100)
            .height_request(20)
            .build()
    };
    let [first, second, end] = [control(), control(), control()];
    let line = gtk::Separator::new(gtk::Orientation::Vertical);
    let toolbar = Toolbar::new("Test");
    toolbar.append(&first);
    toolbar.append(&line);
    toolbar.append(&second);
    toolbar.append_end(&end);
    let window = gtk::Window::builder().child(&toolbar).build();
    window.present();
    wait_for(|| toolbar.is_mapped());
    let place = |width| {
        let height = toolbar.measure(gtk::Orientation::Vertical, width).0;
        toolbar.size_allocate(&gtk::Allocation::new(0, 0, width, height), -1);
        let top = second.compute_bounds(&toolbar).unwrap().y();
        (top > 0.0, line.is_child_visible())
    };
    let (_, all, ..) = toolbar.measure(gtk::Orientation::Horizontal, -1);
    assert_eq!(place(all), (false, true));
    assert_eq!(place(150), (true, false));
    assert_eq!(place(all), (false, true), "it comes back");
    window.close();
}
