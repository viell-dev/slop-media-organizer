//! **Appearance**: themes, light and dark from the settings and from the desktop, and where the
//! names in the Navigation panel start.

#[cfg_attr(windows, path = "appearance/windows.rs")]
#[cfg_attr(not(windows), path = "appearance/portal.rs")]
mod portal;

use media_organizer::translation::Language;

use super::{settings::Dialog, *};
use crate::ui::{appearance::Panel, dialog, testing::widgets};

use portal::Portal;

/// The dialog with its lists of themes, modes and colors.
fn open(library: &Library) -> (Dialog, Vec<gtk::DropDown>) {
    let dialog = Dialog::open(library);
    dialog.choose("Appearance");
    let lists = dialog.page::<gtk::DropDown>();
    assert_eq!(lists.len(), 3 + Panel::ALL.len());
    assert_eq!(lists[2].is_visible(), Language::ALL.len() > 1);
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
    wait_for_library(&library, 1, 0);

    let portal = Portal::start(&library, &paths);
    follow_the_desktop(&library, &portal);
    try_and_drop(&library, &paths);
    keep(&library, &portal, &paths);
    window_controls(&library);
    names_line_up(&library);
    larger_text(window.upcast_ref());
    window.close();
    wait_for(|| !window.is_visible());

    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for_library(&library, 1, 0);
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
    assert!(lists[3].is_sensitive());
    lists[0].set_selected(1);
    assert!(!lists[3].is_sensitive());
    assert!(lists[2].is_sensitive());
    lists[2].set_selected(1);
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
    assert_eq!(lists[2].selected(), 0);
    let languages = lists[2].model().and_downcast::<gtk::StringList>().unwrap();
    let names = (1..languages.n_items()).map(|i| languages.string(i).unwrap().to_lowercase());
    assert!(names.is_sorted());
    lists[2].set_selected(1);
    let name = languages.string(1).unwrap();
    let chosen = Language::ALL
        .iter()
        .find(|item| *item.label() == *name)
        .unwrap();
    // The same color for two panels is fine.
    lists[3].set_selected(lists[4].selected());
    dialog.finish();
    portal.prefer_dark(true);
    portal.prefer_dark(false);
    wait_for(|| looks_dark(library));
    let stored = fs::read_to_string(&paths.settings).unwrap();
    assert!(stored.contains("color-mode=dark"), "{stored}");
    assert!(
        stored.contains(&format!("language={}", chosen.key)),
        "{stored}"
    );
    assert!(stored.contains("navigation=blue"), "{stored}");
}

fn window_controls(library: &Library) {
    let before = library.header.shows_title_buttons();
    let (dialog, lists) = open(library);
    assert_eq!(lists[2].selected(), 1);
    let check = dialog.check("Show window controls");
    assert_eq!(check.is_active(), before);
    check.set_active(!before);
    assert_eq!(library.header.shows_title_buttons(), !before);
    dialog.button("_Reset Page").emit_clicked();
    assert_eq!(lists[2].selected(), 0);
    assert_eq!(library.header.shows_title_buttons(), before);
    dialog.button("_Cancel").emit_clicked();
    wait_for(|| !dialog.window.is_visible());
}

/// New windows are larger where the desktop has larger text, as with a scale of 150% on Windows.
fn larger_text(parent: &gtk::Window) {
    let settings = gtk::Settings::default().unwrap();
    let size = || {
        let window = dialog::modal(parent, "", 400);
        dialog::set_height(&window, 300);
        let size = window.default_size();
        window.destroy();
        size
    };
    settings.set_gtk_xft_dpi(96 * 1024);
    assert_eq!(size(), (400, 300));
    settings.set_gtk_xft_dpi(144 * 1024);
    assert_eq!(size(), (600, 450));
    assert_eq!(dialog::for_text(-1, gtk::Orientation::Horizontal), -1);
    // The screen has no room for ten times the height.
    settings.set_gtk_xft_dpi(960 * 1024);
    let (_, height) = size();
    assert!((301..3000).contains(&height), "{height}");
    settings.reset_property("gtk-xft-dpi");
}

/// Names line up whether the row can be expanded or not. The first tag starts below its group
/// name, a folder has an icon before its name, and each further level adds 20 pixels.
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
    let places = [58.0, 58.0, 76.0, 58.0, 78.0, 98.0];
    wait_for(|| names.map(start) == places.map(Some));
}
