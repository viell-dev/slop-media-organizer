//! The panels of the window: opening, closing and resizing them, what the next start has of that,
//! and toolbars that are too narrow for their controls.

use super::*;
use crate::ui::{testing::widgets, toolbar::Toolbar};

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
    let [navigation, lists, right] = &library.panels.get().unwrap().sides[..] else {
        panic!("there are three panels");
    };
    let playlist = &library.player.playlist.widget;
    let first = library.player.playlist.first_height();
    wait_for(|| navigation.paned.position() == panels::WIDTH);
    wait_for(|| (playlist.height() - first).abs() <= 1);
    let now_playing = &library.player.now_playing.widget;
    wait_for(|| (now_playing.width() - panels::WIDTH).abs() <= 1);
    wait_for(|| now_playing.width_request() == -1);
    right.paned.set_position(right.paned.position() + 30);
    wait_for(|| (now_playing.width() + 30 - panels::WIDTH).abs() <= 1);
    // It is only the size to start with.
    wait_for(|| playlist.height_request() == -1);

    let [first, second] = ["Navigation", "Playlist"].map(|name| toggle(&window, name));
    assert!(first.is_active() && second.is_active());
    navigation.paned.set_position(270);
    lists.paned.set_position(lists.paned.position() + 40);
    let height = playlist.height() - 40;
    wait_for(|| (playlist.height() - height).abs() <= 1);
    close(&window, "Navigation");
    wait_for(|| !first.is_active() && second.is_active());
    second.set_active(false);
    wait_for(|| !playlist.is_visible());
    second.set_active(true);
    wait_for(|| (playlist.height() - height).abs() <= 1);
    wrap(&window);
    window.close();
    wait_for(|| !window.is_visible());

    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| settled(&library, 0, 0));
    let playlist = &library.player.playlist.widget;
    wait_for(|| (playlist.height() - height).abs() <= 1);
    assert!(!toggle(&window, "Navigation").is_active());
    toggle(&window, "Navigation").set_active(true);
    let panels = library.panels.get().unwrap();
    wait_for(|| panels.sides[0].paned.position() == 270);
    window.close();
    wait_for(|| !window.is_visible());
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
