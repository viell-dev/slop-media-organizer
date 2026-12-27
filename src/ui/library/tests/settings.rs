//! **Settings**: the dialog, the groups of the Navigation panel, and whether subfolders are
//! included.

use std::{fs, path::Path, rc::Rc};

use gtk::{gdk, prelude::*};
use slop_media_organizer::tags::{self, Custom, Field, Fields};

use super::{
    Library, Paths, Target, activate, advanced, build, enabled, names, opened, paths, respond,
    selected, settled, wait_for,
};
use crate::ui::{
    appearance::Panel,
    canvas::input,
    issues, press_key,
    settings::Settings,
    testing::{assert_colored, button},
    widgets,
};

const DEFAULT: [&str; 16] = [
    "Entire collection",
    "My Library",
    "Videos",
    "This device",
    "Unavailable files",
    "Artist",
    "Album artist",
    "Album",
    "Title",
    "Genre",
    "Release year",
    "Recording year",
    "Release type",
    "Label",
    "Favorite",
    "Rating",
];

/// The open dialog.
pub(super) struct Dialog {
    pub(super) window: gtk::Window,
    pages: gtk::ListBox,
    groups: gtk::ListBox,
    subfolders: gtk::CheckButton,
}

impl Dialog {
    pub(super) fn open(library: &Library) -> Self {
        activate(library, "settings");
        let window = opened("Settings");
        assert_colored(&window, Panel::Files);
        let mut lists = widgets::<gtk::ListBox>(&window).into_iter();
        let dialog = Self {
            pages: lists.next().unwrap(),
            groups: lists.next().unwrap(),
            subfolders: check(&window, "Include subfolders by default"),
            window,
        };
        dialog.choose("Navigation");
        dialog
    }

    fn rows(&self) -> impl Iterator<Item = (gtk::ListBoxRow, gtk::CheckButton, String)> {
        let rows = (0..).map_while(|index| self.groups.row_at_index(index));
        rows.map(|row| {
            let check = widgets(&row).remove(0);
            let name = widgets::<gtk::Label>(&row)[0].text().into();
            (row, check, name)
        })
    }

    /// The names of the groups in order, with a minus before the hidden ones.
    fn groups(&self) -> Vec<String> {
        let rows = self.rows();
        rows.map(|(_, check, name)| {
            if check.is_active() {
                name
            } else {
                format!("-{name}")
            }
        })
        .collect()
    }

    fn row(&self, name: &str) -> (gtk::ListBoxRow, gtk::CheckButton) {
        let found = self.rows().find(|(.., row)| row == name);
        let (row, check, _) = found.unwrap();
        (row, check)
    }

    /// Move a group up with Alt+Up or down with Alt+Down.
    fn move_by(&self, name: &str, steps: i32) {
        self.groups.select_row(Some(&self.row(name).0));
        let key = if steps < 0 {
            gdk::Key::Up
        } else {
            gdk::Key::Down
        };
        for _ in 0..steps.abs() {
            assert!(press_key(&self.groups, key, gdk::ModifierType::ALT_MASK));
        }
        let selected = self.groups.selected_row().unwrap();
        assert_eq!(selected, self.row(name).0, "the moved row stays selected");
    }

    /// Show or hide a group with the pointer.
    fn toggle(&self, name: &str) {
        let (_, check) = self.row(name);
        check.set_active(!check.is_active());
    }

    /// Show the page with this name.
    pub(super) fn choose(&self, name: &str) {
        let rows = (0..).map_while(|index| self.pages.row_at_index(index));
        let mut rows = rows.filter(|row| widgets::<gtk::Label>(row)[0].text() == name);
        self.pages.select_row(rows.next().as_ref());
        let pages = widgets::<gtk::Stack>(&self.window).remove(0);
        assert_eq!(pages.visible_child_name().as_deref(), Some(name));
    }

    /// Show one of the advanced pages, which are locked at first.
    pub(super) fn choose_advanced(&self, name: &str) {
        self.choose(name);
        let mut buttons = self.page::<gtk::Button>().into_iter();
        let label = Some("_Unlock Advanced Settings…");
        if let Some(unlock) = buttons.find(|button| button.label().as_deref() == label) {
            unlock.emit_clicked();
            respond("Unlock");
        }
    }

    /// The widgets of one kind on the page in view.
    pub(super) fn page<T: IsA<gtk::Widget>>(&self) -> Vec<T> {
        let pages = widgets::<gtk::Stack>(&self.window).remove(0);
        widgets(&pages.visible_child().unwrap())
    }

    /// The check button with this label.
    #[track_caller]
    pub(super) fn check(&self, label: &str) -> gtk::CheckButton {
        check(&self.window, label)
    }

    pub(super) fn button(&self, label: &str) -> gtk::Button {
        button(self.window.upcast_ref(), label).unwrap()
    }

    pub(super) fn apply(&self) {
        self.button("_Apply").emit_clicked();
    }

    /// Apply the changes and close the dialog.
    pub(super) fn finish(self) {
        self.apply();
        assert!(!self.button("_Apply").is_sensitive(), "nothing is left");
        self.button("_Close").emit_clicked();
        wait_for(|| !self.window.is_visible());
    }
}

#[track_caller]
fn check(window: &gtk::Window, label: &str) -> gtk::CheckButton {
    let mut checks = widgets::<gtk::CheckButton>(window).into_iter();
    let labelled = |check: &gtk::CheckButton| {
        let labels = widgets::<gtk::Label>(check);
        labels.first().is_some_and(|first| first.text() == label)
    };
    checks.find(labelled).unwrap()
}

/// The names of the top rows of the Navigation panel.
fn top(library: &Library) -> Vec<String> {
    let rows = library.navigation.rows().into_iter();
    rows.filter_map(|(depth, name)| (depth == 0).then_some(name))
        .collect()
}

/// Choose the folder with the last of `names`, expanding the rows with the others, and wait until
/// the summary says `summary`.
#[track_caller]
fn choose(library: &Library, names: &[&str], summary: &str) {
    for length in 1..names.len() {
        library.navigation.expand_below(&names[..length], true);
    }
    library.navigation.choose_below(names);
    wait_for(|| library.summary.text() == summary);
}

/// The groups that the panel starts with, while there is no video and no file is unavailable.
fn default_top() -> Vec<&'static str> {
    let mut groups = DEFAULT.to_vec();
    groups.retain(|name| !["Videos", "Unavailable files"].contains(name));
    groups
}

/// Arrange the Navigation panel of a library with two albums and a broken file, next to the same
/// folder under This device.
pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("home/Music");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    for name in ["Album/a.flac", "Album/b.flac", "Other/c.flac", "top.flac"] {
        let path = music.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::copy(&fixture, &path).unwrap();
        let artist = Fields::from([(Field::Artist, vec!["Ada".to_owned()])]);
        tags::write(&path, &artist, &Custom::default()).unwrap();
    }
    fs::write(music.join("broken.mp3"), b"not audio").unwrap();
    fs::create_dir(dir.path().join("root")).unwrap();
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    assert!(
        !enabled(&library, "settings"),
        "the libraries are not known yet"
    );
    wait_for(|| settled(&library, 5, 1));
    wait_for(|| library.summary.text() == "Music · 5 files");
    assert_eq!(app.accels_for_action("win.settings"), ["<Control>comma"]);

    cancel_and_reset(&library, &paths);
    advanced::lock(&library, &paths);
    rearrange(&library);
    hide_the_chosen_group(&library);
    reveal(&library, &music);
    subfolders(&library);
    unavailable_files(&library, &music);
    failed_save(&library, &paths);
    closing_frees_everything(&library);
    let groups = top(&library);
    window.close();
    wait_for(|| !window.is_visible());

    // The next start has the same groups, and shows every file first where it can.
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| settled(&library, 5, 1));
    assert_eq!(top(&library), groups);
    wait_for(|| library.summary.text() == "My Library · 5 files");
    assert!(!library.navigation.subfolders.is_active());
    let dialog = Dialog::open(&library);
    dialog.button("_Reset Page").emit_clicked();
    dialog.finish();
    assert_eq!(top(&library), default_top());
    wait_for(|| library.summary.text() == "My Library · 5 files");
    window.close();
    wait_for(|| !window.is_visible());
}

/// Changes do nothing until they are applied. Cancel and Escape drop them, and Reset Page puts
/// back the defaults, which are to be applied too.
fn cancel_and_reset(library: &Library, paths: &Paths) {
    let before = library.navigation.rows();
    let dialog = Dialog::open(library);
    assert!(dialog.window.is_modal());
    assert_eq!(dialog.groups(), DEFAULT);
    assert!(dialog.pages.row_at_index(1).unwrap().is_selected());
    assert!(dialog.subfolders.is_active());
    assert!(!dialog.button("_Apply").is_sensitive());

    dialog.button("Move Down").emit_clicked();
    assert_eq!(dialog.groups()[..2], ["My Library", "Entire collection"]);
    assert!(dialog.button("_Apply").is_sensitive());
    dialog.button("Move Up").emit_clicked();
    assert!(!dialog.button("_Apply").is_sensitive(), "as it was");
    dialog.move_by("Artist", -9);
    assert_eq!(dialog.groups()[0], "Artist", "moves stop at the top");
    dialog.toggle("Genre");
    // Enter and Space do the same as a click on the check button.
    let (row, _) = dialog.row("Album");
    dialog.groups.emit_by_name::<()>("row-activated", &[&row]);
    dialog.subfolders.set_active(false);
    assert_eq!(
        dialog.groups()[..9],
        [
            "Artist",
            "Entire collection",
            "My Library",
            "Videos",
            "This device",
            "Unavailable files",
            "Album artist",
            "-Album",
            "Title"
        ]
    );
    dialog.button("_Cancel").emit_clicked();
    wait_for(|| !dialog.window.is_visible());

    let dialog = Dialog::open(library);
    assert_eq!(dialog.groups(), DEFAULT, "nothing was applied");
    dialog.toggle("Label");
    dialog.subfolders.set_active(false);
    dialog.button("_Reset Page").emit_clicked();
    assert_eq!(dialog.groups(), DEFAULT);
    assert!(dialog.subfolders.is_active());
    assert!(!dialog.button("_Apply").is_sensitive());
    dialog.toggle("Label");
    let escape = gdk::ModifierType::empty();
    assert!(press_key(&dialog.window, gdk::Key::Escape, escape));
    wait_for(|| !dialog.window.is_visible());
    assert_eq!(library.navigation.rows(), before);
    assert!(!paths.settings.exists());
}

/// Moving groups keeps the chosen folder, the selected files and the expanded rows, also those
/// under This device.
fn rearrange(library: &Rc<Library>) {
    let navigation = &library.navigation;
    navigation.expand(0, "This device", true);
    navigation.expand(1, "Home", true);
    let artists = ["Artist", "A"];
    navigation.expand_below(&artists[..1], true);
    wait_for(|| !navigation.below(&artists[..1]).is_empty());
    navigation.expand_below(&artists, true);
    wait_for(|| navigation.below(&artists) == ["Ada"]);
    let home = ["This device", "Home"];
    wait_for(|| navigation.below(&home) == ["Music"]);
    let album = ["My Library", "Music", "Album"];
    choose(library, &album, "Album · 2 files");
    input::click_row(&library.canvas, 1);
    assert_eq!(selected(library), ["b.flac"]);
    let rows = navigation.rows().len();

    let dialog = Dialog::open(library);
    dialog.move_by("This device", -3);
    dialog.move_by("Artist", -4);
    dialog.toggle("Genre");
    dialog.apply();
    assert_eq!(dialog.button("_Close").label().unwrap(), "_Close");
    assert_eq!(
        top(library),
        [
            "This device",
            "Artist",
            "Entire collection",
            "My Library",
            "Album artist",
            "Album",
            "Title",
            "Release year",
            "Recording year",
            "Release type",
            "Label",
            "Favorite",
            "Rating"
        ],
        "the dialog can stay open"
    );
    assert_eq!(navigation.rows().len(), rows - 1, "only Genre has gone");
    assert_eq!(navigation.below(&home), ["Music"]);
    assert_eq!(navigation.below(&artists), ["Ada"]);
    assert_eq!(navigation.name(), "Album");
    assert_eq!(selected(library), ["b.flac"]);
    wait_for(|| library.summary.text() == "Album · 1 of 2 files selected");

    // A folder under This device stays chosen as well.
    choose(
        library,
        &["This device", "Home", "Music"],
        "Music · 2 files",
    );
    dialog.move_by("This device", 20);
    dialog.finish();
    assert_eq!(top(library).last().unwrap(), "This device");
    assert_eq!(navigation.below(&home), ["Music"]);
    assert!(matches!(navigation.target(), Some(Target::Place(_))));
    wait_for(|| library.summary.text() == "Music · 2 files");
}

/// Hiding the group in view shows every file instead, with the same files selected. Entire collection or
/// a library cannot be hidden when it is the last of them.
fn hide_the_chosen_group(library: &Library) {
    let navigation = &library.navigation;
    choose(
        library,
        &["My Library", "Music", "Album"],
        "Album · 2 files",
    );
    input::click_row(&library.canvas, 0);
    let dialog = Dialog::open(library);
    dialog.toggle("My Library");
    let (row, all_files) = dialog.row("Entire collection");
    assert!(!all_files.is_sensitive() && row.has_tooltip());
    dialog.groups.emit_by_name::<()>("row-activated", &[&row]);
    assert!(all_files.is_active());
    dialog.apply();
    assert_eq!(navigation.target(), Some(Target::All));
    wait_for(|| library.summary.text() == "Entire collection · 1 of 5 files selected");
    assert_eq!(selected(library), ["a.flac"]);

    dialog.toggle("My Library");
    assert!(all_files.is_sensitive() && !row.has_tooltip());
    dialog.toggle("Entire collection");
    dialog.finish();
    assert_eq!(navigation.name(), "My Library", "the library is left");
    wait_for(|| library.summary.text() == "My Library · 1 of 5 files selected");
}

/// A command that leads to a hidden group shows it for as long as it is in use.
fn reveal(library: &Rc<Library>, music: &Path) {
    let navigation = &library.navigation;
    let all_files = || top(library).contains(&"Entire collection".to_owned());
    assert!(!all_files());
    let album = ["My Library", "Music", "Album"];
    choose(library, &album, "Album · 1 of 2 files selected");
    library.issues.widget.emit_clicked();
    let issues = issues::Opened::library();
    issues.select(0);
    issues.show.emit_clicked();
    wait_for(|| !issues.window.is_visible());
    wait_for(|| library.summary.text() == "Entire collection · 1 of 5 files selected");
    assert_eq!(selected(library), ["broken.mp3"]);
    assert!(all_files(), "Show in List needs it");
    let dialog = Dialog::open(library);
    assert!(
        dialog.groups().contains(&"-Entire collection".to_owned()),
        "it is still a hidden one"
    );
    dialog.move_by("Label", -1);
    dialog.finish();
    assert!(all_files(), "it stays while it is in view");
    navigation.choose(0, "Label");
    wait_for(|| !all_files());

    let dialog = Dialog::open(library);
    dialog.toggle("Entire collection");
    dialog.toggle("My Library");
    dialog.finish();
    let my_library = || top(library).contains(&"My Library".to_owned());
    assert!(!my_library());
    // As Add Folder does with a folder that a library has.
    library.show_folder(music.join("Other"));
    wait_for(|| library.summary.text() == "Other · 1 file");
    assert!(my_library());
    choose(library, &["My Library", "Music"], "Music · 5 files");
    assert!(my_library(), "a row of the same group is in view");
    navigation.choose(0, "Entire collection");
    wait_for(|| !my_library());
    wait_for(|| library.summary.text() == "Entire collection · 5 files");

    let dialog = Dialog::open(library);
    dialog.toggle("My Library");
    dialog.toggle("Entire collection");
    dialog.finish();
    assert_eq!(navigation.name(), "My Library");
}

/// The default for library folders takes effect at once. Until it changes again, the switch in
/// the window keeps what it was set to. No folder under This device is searched because of it.
fn subfolders(library: &Library) {
    let navigation = &library.navigation;
    let folder = ["My Library", "Music"];
    choose(library, &folder, "Music · 5 files");
    let set = |include| {
        let dialog = Dialog::open(library);
        dialog.subfolders.set_active(include);
        dialog.finish();
    };
    set(false);
    wait_for(|| library.summary.text() == "Music · 2 files");
    assert!(!navigation.subfolders.is_active());

    navigation.subfolders.set_active(true);
    wait_for(|| library.summary.text() == "Music · 5 files");
    let dialog = Dialog::open(library);
    assert!(!dialog.subfolders.is_active(), "the default is another");
    dialog.toggle("Title");
    dialog.finish();
    assert!(navigation.subfolders.is_active());
    wait_for(|| library.summary.text() == "Music · 5 files");

    let place = ["This device", "Home", "Music"];
    for (include, files) in [(true, 5), (false, 2)] {
        choose(library, &place, "Music · 2 files");
        set(include);
        assert!(!navigation.subfolders.is_active());
        choose(library, &place[..2], "Home · 0 files");
        assert!(!navigation.subfolders.is_active());
        navigation.choose_below(&folder);
        wait_for(|| library.summary.text() == format!("Music · {files} files"));
        assert_eq!(navigation.subfolders.is_active(), include);
    }
    choose(library, &place, "Music · 2 files");
    navigation.subfolders.set_active(true);
    wait_for(|| library.summary.text() == "Music · 5 files");
    set(true);
    set(false);
    assert!(
        navigation.subfolders.is_active(),
        "the folder in view stays"
    );
    assert_eq!(names(library).len(), 5);
    navigation.choose(0, "My Library");
}

/// **Unavailable files** can be chosen about while there are none, and shows when there are some,
/// unless it is hidden.
fn unavailable_files(library: &Library, music: &Path) {
    let navigation = &library.navigation;
    let shown = || top(library).contains(&"Unavailable files".to_owned());
    let switch = || {
        let dialog = Dialog::open(library);
        dialog.toggle("Unavailable files");
        dialog.finish();
    };
    assert!(!shown());
    let held = music.with_file_name("held.flac");
    fs::rename(music.join("top.flac"), &held).unwrap();
    super::refresh(library);
    wait_for(shown);
    navigation.choose(0, "Unavailable files");
    wait_for(|| library.summary.text() == "Unavailable files · 1 file");
    switch();
    assert!(!shown());
    assert_eq!(navigation.name(), "My Library");
    wait_for(|| library.summary.text() == "My Library · 5 files");
    switch();
    assert!(shown());
    fs::rename(&held, music.join("top.flac")).unwrap();
    super::refresh(library);
    wait_for(|| !shown());
}

/// Settings that cannot be stored are not used. The dialog says why and still has them.
fn failed_save(library: &Library, paths: &Paths) {
    let before = top(library);
    let stored = Settings::load(&paths.settings);
    let held = paths.settings.with_extension("held");
    fs::rename(&paths.settings, &held).unwrap();
    fs::create_dir(&paths.settings).unwrap();
    let dialog = Dialog::open(library);
    dialog.toggle("Album");
    let wanted = dialog.groups();
    dialog.apply();
    respond("_Close");
    assert!(dialog.window.is_visible());
    assert_eq!(dialog.groups(), wanted);
    assert!(dialog.button("_Apply").is_sensitive());
    assert_eq!(top(library), before);

    fs::remove_dir(&paths.settings).unwrap();
    fs::rename(&held, &paths.settings).unwrap();
    assert_eq!(Settings::load(&paths.settings), stored);
    dialog.finish();
    assert_eq!(top(library).len(), before.len() - 1);
}

/// Nothing of the dialog is left once it is closed, so opening it often takes no more memory.
fn closing_frees_everything(library: &Library) {
    let dialog = Dialog::open(library);
    let checks = widgets::<gtk::CheckButton>(&dialog.window).into_iter();
    let checks: Vec<_> = checks.map(|check| check.downgrade()).collect();
    assert!(checks.len() > Field::ALL.len());
    dialog.toggle("Album");
    dialog.finish();
    wait_for(|| checks.iter().all(|check| check.upgrade().is_none()));
}
