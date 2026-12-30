//! The panels of the window: opening, closing and resizing them, what the next start has of that
//! and of the window, and toolbars that are too narrow for their controls.

use super::*;
use crate::ui::{icons::SIZE, library::player::Yielding, testing::widgets, toolbar::Toolbar};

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
    wait_for_library(&library, 0, 0);
    let sides = &library.panels.get().unwrap().sides;
    let [navigation, lists] = [0, 1].map(|side: usize| sides[side].pair.paned());
    let playlist = &library.player.playlist.widget;
    let now_playing = &library.player.now_playing.widget;
    wait_for(|| navigation.position() == panels::WIDTH && now_playing.width() == panels::WIDTH);
    let songs = &library.player.playlist.canvas;
    assert_eq!(
        songs.height(),
        11 * songs.row_height(),
        "ten songs and the headings"
    );
    // The toolbars leave some out, which have no size.
    let is_shown = |icon: &gtk::Image| icon.has_css_class("app-icon") && icon.width() > 0;
    let icons = widgets::<gtk::Image>(&window).into_iter().filter(is_shown);
    let icons: Vec<_> = icons.map(|icon| [icon.width(), icon.height()]).collect();
    assert_eq!(icons, vec![[SIZE; 2]; icons.len()]);
    assert!(icons.len() > 20);
    // They take each click on them and up to 6 pixels beside them, also those on buttons.
    let is_line = |widget: &gtk::Widget| {
        let parent = widget.parent().filter(|_| widget.is_mapped());
        widget.css_name() == "separator" && parent.is_some_and(|parent| parent.is::<gtk::Paned>())
    };
    let lines = widgets::<gtk::Widget>(&window).into_iter().filter(is_line);
    let lines: Vec<_> = lines
        .filter_map(|line| line.compute_bounds(&line))
        .map(|line| line.width().min(line.height()).to_string())
        .collect();
    assert_eq!(lines, ["1"; 3]);
    // The upper end of a button right below one of them is the button's.
    let button = widgets::<gtk::Button>(playlist)
        .into_iter()
        .find(|button| {
            button
                .tooltip_text()
                .is_some_and(|text| text == "Close Playlist")
        })
        .unwrap();
    let place = button.compute_bounds(&window).unwrap();
    let [x, y] = [place.x() + place.width() / 2.0, place.y() + 1.0].map(f64::from);
    let hit = window.pick(x, y, gtk::PickFlags::DEFAULT).unwrap();
    assert!(hit.is_ancestor(&button) || hit == button, "{hit:?}");
    give_way(&window, &library);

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
    // The next start has the sizes that were chosen, not those that there is room for.
    first.set_active(true);
    second.set_active(false);
    window.child().unwrap().set_margin_end(window.width() - 780);
    wait_for(|| now_playing.width() < panels::WIDTH - 30);
    wait_for(|| {
        let file = crate::ui::key_file::read(&paths.panels);
        file.boolean("Panels", "playlist") == Ok(false)
            && file.integer("Panels", "navigation-size") == Ok(270)
    });
    window.close();
    wait_for(|| !window.is_visible());

    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for_library(&library, 0, 0);
    assert!(toggle(&window, "Navigation").is_active());
    let playlist = &library.player.playlist.widget;
    assert!(!playlist.is_visible());
    toggle(&window, "Playlist").set_active(true);
    wait_for(|| playlist.height() == height);
    let navigation = library.panels.get().unwrap().sides[0].pair.paned();
    let now_playing = &library.player.now_playing.widget;
    assert_eq!(navigation.position(), 270);
    assert_eq!(now_playing.width(), panels::WIDTH - 30);
    window.close();
    wait_for(|| !window.is_visible());
    keep_size(app, &paths);
}

/// The next start has the window as large as it was, and maximized if it was that.
fn keep_size(app: &gtk::Application, paths: &Paths) {
    let start = || {
        let (window, library) = build(app, paths, None);
        window.present();
        wait_for_library(&library, 0, 0);
        (window, library)
    };
    let end = |window: &gtk::ApplicationWindow| {
        window.close();
        wait_for(|| !window.is_visible());
    };
    let wait_for_size = |window: &gtk::ApplicationWindow| {
        // Some desktops of these tests have a frame in the window.
        let fits = |length: i32, shown: i32| (0..=10).contains(&(length - shown));
        let has = || {
            window.default_size() == (1000, 640)
                && fits(1000, window.width())
                && fits(640, window.height())
        };
        let state = || {
            let shown = (window.width(), window.height());
            format!("{shown:?} of {:?}", window.default_size())
        };
        wait_or_tell(has, state);
    };
    // An open window does not always take another size from the app: the desktop can still answer to
    // the one before. So this only opens windows with a size.
    fs::write(&paths.panels, "[Window]\nwidth=1000\nheight=640\n").unwrap();
    let (window, library) = start();
    wait_for_size(&window);
    // Close with no changes left on the timer.
    library.panels.get().unwrap().save.flush();
    fs::remove_file(&paths.panels).unwrap();
    end(&window);
    assert!(paths.panels.exists());
    let start = || start().0;
    let window = start();
    wait_for_size(&window);
    // Not every desktop of these tests can do this.
    if cfg!(windows) {
        window.maximize();
        wait_for(|| window.is_maximized() && window.width() > 1000);
        window.minimize();
        wait_for(|| !window.is_maximized());
        end(&window);
        let window = start();
        wait_for(|| window.is_maximized() && window.width() > 1000);
        window.unmaximize();
        wait_for_size(&window);
        end(&window);
        let window = start();
        wait_for_size(&window);
        assert!(!window.is_maximized());
        end(&window);
    } else {
        end(&window);
    }
}

/// The files are the first to get less room, and every panel gets its size back.
fn give_way(window: &gtk::ApplicationWindow, library: &Library) {
    let sides = &library.panels.get().unwrap().sides;
    let [navigation, lists, right] = [0, 1, 2].map(|side: usize| sides[side].pair.paned());
    let files = lists.start_child().unwrap();
    let now_playing = &library.player.now_playing.widget;
    let chosen = panels::WIDTH - 30;
    right.set_position(right.position() + 30);
    wait_for(|| now_playing.width() == chosen);
    let least = |height| files.measure(gtk::Orientation::Horizontal, height).0;
    let width = files.width();
    // As far as the pointer could drag it.
    navigation.set_position(navigation.max_position());
    wait_for(|| files.width() == least(files.height()));
    assert!(now_playing.width() < chosen);
    // The files then have several lines of buttons. In a wide window, they have one.
    let part = &sides[2].pair;
    let height = |part: &gtk::Widget, width| part.measure(gtk::Orientation::Vertical, width).0;
    let same = || {
        let [whole, lists] = [part.upcast_ref(), sides[1].pair.upcast_ref::<gtk::Widget>()];
        assert_eq!(height(whole, whole.width()), height(lists, lists.width()));
        assert_eq!(height(whole, -1), height(whole, 1 << 20));
        assert!(height(whole, -1) < height(whole, whole.width()));
    };
    same();
    now_playing.set_visible(false);
    wait_for(|| files.width() > least(files.height()));
    same();
    now_playing.set_visible(true);
    wait_for(|| now_playing.width() < chosen && files.width() == least(files.height()));
    navigation.set_position(panels::WIDTH);
    wait_for(|| files.width() == width && now_playing.width() == chosen);

    // As in a window that is narrower by this. Without a window manager, X11 keeps the window.
    let content = window.child().unwrap();
    content.set_margin_end(100);
    wait_for(|| files.width() == width - 100);
    let shown = || [navigation.position(), now_playing.width()];
    assert_eq!(shown(), [panels::WIDTH, chosen]);
    content.set_margin_end(0);
    wait_for(|| files.width() == width);
    assert_eq!(shown(), [panels::WIDTH, chosen]);
}

/// In a narrow window, the player first leaves out the equalizer, and then the time. The seek track
/// stays, however long the song is.
fn leave_out(window: &gtk::ApplicationWindow, library: &Library) {
    let (seek, time) = (&library.player.seek, &library.player.time);
    time.set_text("1:23:45 / 2:34:56");
    let row = widgets::<Yielding>(window).pop().unwrap();
    // It has the seek track above the row.
    let part = row.parent().and_then(|place| place.parent()).unwrap();
    let buttons = widgets::<gtk::Button>(&row);
    let names = ["shuffle", "repeat", "crossfade", "equalizer", "picture"];
    let shown = |width| {
        let height = part.measure(gtk::Orientation::Vertical, -1).0;
        part.size_allocate(&gtk::Allocation::new(0, 0, width, height), -1);
        assert!(seek.is_mapped() && seek.width() > width / 2);
        let buttons = buttons.iter().zip(names);
        let buttons = buttons.filter(|(button, _)| button.is_child_visible());
        let mut list = buttons.map(|(_, name)| name).collect::<Vec<_>>();
        list.extend(time.is_child_visible().then_some("time"));
        list.join(" ")
    };
    let left = |rest: &str| format!("shuffle repeat crossfade {rest}");
    let all = row.measure(gtk::Orientation::Horizontal, -1).1;
    let button = buttons[4].measure(gtk::Orientation::Horizontal, -1).1 + 12;
    let least = part.measure(gtk::Orientation::Horizontal, -1).0;
    assert!(least < all - button, "the time needs more than that");
    let whole = left("equalizer picture time");
    assert_eq!(shown(all), whole);
    assert_eq!(shown(all - 1), left("picture time"));
    assert_eq!(shown(all - button), left("picture time"));
    assert_eq!(shown(all - button - 1), left("picture"));
    assert_eq!(shown(least), left("picture"));
    assert_eq!(shown(all), whole, "they come back");

    let ends = || {
        let bounds = |widget: &gtk::Widget| widget.compute_bounds(&row).unwrap();
        let (start, end) = (bounds(buttons[0].upcast_ref()), bounds(time.upcast_ref()));
        (start.x() < 1.0, end.x() < 1.0)
    };
    assert_eq!(ends(), (true, false));
    row.set_direction(gtk::TextDirection::Rtl);
    shown(all + 40);
    assert_eq!(ends(), (false, true), "mirrored");
    row.set_direction(gtk::TextDirection::Ltr);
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
