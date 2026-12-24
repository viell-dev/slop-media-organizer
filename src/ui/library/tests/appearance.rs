//! **Appearance**: themes, light and dark from the settings and from the desktop, and where the
//! names in the navigation pane start.

use super::{settings::Dialog, *};
use crate::ui::{appearance::Panel, testing::widgets};

/// Stands in for the service that knows the preferences of the desktop.
struct Portal {
    bus: gio::DBusConnection,
    _name: gio::OwnerId,
}

impl Portal {
    fn start(name: &str) -> Self {
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).unwrap();
        let owned = std::rc::Rc::new(std::cell::Cell::new(false));
        let acquired = std::rc::Rc::clone(&owned);
        let flags = gio::BusNameOwnerFlags::NONE;
        let id = gio::bus_own_name_on_connection(
            &bus,
            name,
            flags,
            move |_, _| acquired.set(true),
            |_, _| {},
        );
        wait_for(|| owned.get());
        Self { bus, _name: id }
    }

    /// Prefer dark, or say that there is no preference, as a schedule of the desktop does.
    fn prefer_dark(&self, dark: bool) {
        let value = u32::from(dark).to_variant();
        let change = (
            "org.freedesktop.appearance",
            "color-scheme",
            glib::Variant::from_variant(&value),
        );
        self.bus
            .emit_signal(
                None,
                "/org/freedesktop/portal/desktop",
                "org.freedesktop.portal.Settings",
                "SettingChanged",
                Some(&change.to_variant()),
            )
            .unwrap();
    }
}

/// The dialog with its lists of themes, modes and colors.
fn open(library: &Library) -> (Dialog, Vec<gtk::DropDown>) {
    let dialog = Dialog::open(library);
    dialog.choose("Appearance");
    let lists = dialog.page::<gtk::DropDown>();
    assert_eq!(lists.len(), 2 + Panel::ALL.len());
    (dialog, lists)
}

/// Whether the text of the list is light, as it is on a dark background.
fn looks_dark(library: &Library) -> bool {
    library.canvas.color().red() > 0.5
}

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("home/Music");
    fs::create_dir_all(&music).unwrap();
    fs::create_dir(dir.path().join("root")).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    let song = music.join("a.flac");
    fs::copy(fixture, &song).unwrap();
    let fields = Fields::from([
        (Field::Artist, vec!["Ada".to_owned()]),
        (Field::Album, vec!["Post".to_owned()]),
    ]);
    tags::write(&song, &fields, &Custom::default()).unwrap();
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music));
    window.present();
    wait_for(|| settled(&library, 1, 0));

    let portal = Portal::start(paths.portal);
    follow_the_desktop(&library, &portal);
    try_and_drop(&library, &paths);
    keep(&library, &portal, &paths);
    window_controls(&library);
    names_line_up(&library);
    window.close();
    wait_for(|| !window.is_visible());

    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| settled(&library, 1, 0));
    wait_for(|| looks_dark(&library));
    window.close();
    wait_for(|| !window.is_visible());
}

fn follow_the_desktop(library: &Library, portal: &Portal) {
    assert!(!looks_dark(library));
    for dark in [true, false] {
        portal.prefer_dark(dark);
        wait_for(|| looks_dark(library) == dark);
    }
}

/// The windows show a choice at once, and look as before if it is not applied.
fn try_and_drop(library: &Library, paths: &Paths) {
    let stored = fs::read(&paths.settings).ok();
    let (dialog, lists) = open(library);
    lists[1].set_selected(1);
    wait_for(|| looks_dark(library));
    // Themes that others made have their own colors.
    assert!(lists[2].is_sensitive());
    lists[0].set_selected(1);
    assert!(!lists[2].is_sensitive());
    assert!(looks_dark(library));
    dialog.button("_Cancel").emit_clicked();
    wait_for(|| !dialog.window.is_visible());
    wait_for(|| !looks_dark(library));
    assert_eq!(fs::read(&paths.settings).ok(), stored);
}

/// Every theme follows the desktop until the user chooses light or dark.
fn keep(library: &Library, portal: &Portal, paths: &Paths) {
    for theme in [1, 2, 0] {
        let (dialog, lists) = open(library);
        lists[0].set_selected(theme);
        dialog.finish();
        for dark in [true, false] {
            portal.prefer_dark(dark);
            wait_for(|| library.style.is_dark() == dark);
            // What the desktop's own theme makes of it is its own matter.
            wait_for(|| theme == 2 || looks_dark(library) == dark);
        }
    }
    let (dialog, lists) = open(library);
    lists[1].set_selected(1);
    // The same color for two panels is fine.
    lists[2].set_selected(lists[3].selected());
    dialog.finish();
    portal.prefer_dark(true);
    portal.prefer_dark(false);
    wait_for(|| looks_dark(library));
    let stored = fs::read_to_string(&paths.settings).unwrap();
    assert!(stored.contains("color-mode=dark"), "{stored}");
    assert!(stored.contains("navigation=blue"), "{stored}");
}

fn window_controls(library: &Library) {
    let before = library.header.shows_title_buttons();
    let (dialog, _) = open(library);
    let check = dialog.check("Show window controls");
    assert_eq!(check.is_active(), before);
    check.set_active(!before);
    assert_eq!(library.header.shows_title_buttons(), !before);
    dialog.button("_Reset Page").emit_clicked();
    assert_eq!(library.header.shows_title_buttons(), before);
    dialog.button("_Cancel").emit_clicked();
    wait_for(|| !dialog.window.is_visible());
}

/// Names start at the same place in a level whether the row can be expanded or not, and those of
/// the first level inside a group start below the name of the group.
fn names_line_up(library: &Library) {
    let navigation = &library.navigation;
    for (above, name) in [
        (&["Artist"][..], "A"),
        (&["Artist", "A"], "Ada"),
        (&["Artist", "A", "Ada"], "Post"),
    ] {
        navigation.expand_below(above, true);
        wait_for(|| navigation.below(above).iter().any(|below| below == name));
    }
    let start = |name: &str| {
        let labels = widgets::<gtk::Label>(&navigation.widget).into_iter();
        let mut labels = labels.filter(|label| label.is_mapped() && label.text() == name);
        let bounds = labels.next()?.compute_bounds(&navigation.widget)?;
        Some(bounds.x())
    };
    let names = ["Entire collection", "Artist", "Music", "A", "Ada", "Post"];
    let places = [58.0, 58.0, 58.0, 58.0, 78.0, 98.0];
    wait_for(|| names.map(start) == places.map(Some));
}
