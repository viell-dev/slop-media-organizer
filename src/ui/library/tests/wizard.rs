//! The tag wizard, from the form to the files.

mod credits;
mod pictures;
mod tempo;

use std::{fs, path::Path};

use gtk::{
    gdk::{Key, ModifierType as Mod},
    glib,
    prelude::*,
};
use media_organizer::{
    grid::{Position, Select},
    tags::{self, Custom, Field, Fields},
};

use super::{
    activate, build, enabled, input, opened, paths, play, row, title_of, wait_for,
    wait_for_library, widgets,
};
use crate::ui::{appearance::Panel, library::Library};
use crate::ui::{
    canvas::assert_label,
    testing::{assert_colored, button, press_key, respond},
};

/// The open wizard.
struct Form {
    window: gtk::Window,
    layout: gtk::Box,
    notebook: gtk::Notebook,
}

impl Form {
    fn open(library: &Library) -> Self {
        wait_for(|| enabled(library, "edit-in-wizard"));
        activate(library, "edit-in-wizard");
        let window = opened("Edit Tags (wizard)");
        assert_colored(&window, Panel::Files);
        let layout = window.child().and_downcast::<gtk::Box>().unwrap();
        let notebook = widgets(&layout).remove(0);
        let form = Self {
            window,
            layout,
            notebook,
        };
        wait_for(|| form.details().contains("Hz"));
        form
    }

    fn label(&self, text: &str) -> gtk::Label {
        let labels = widgets::<gtk::Label>(&self.window).into_iter();
        let mut labels = labels.filter(|label| label.text() == text);
        labels.next().unwrap_or_else(|| panic!("no {text}"))
    }

    /// Listen to the file that is shown.
    fn play(&self) {
        let buttons = widgets::<gtk::Button>(&self.layout).into_iter();
        let has_tip = |button: &gtk::Button| button.tooltip_text().is_some_and(|tip| tip == "Play");
        buttons.filter(has_tip).for_each(|play| play.emit_clicked());
    }

    /// The label of a tag, with the lock before it and the value behind it.
    fn tag(&self, name: &str) -> gtk::Label {
        let labels = widgets::<gtk::Label>(&self.notebook).into_iter();
        let mut labels = labels.filter(|label| label.text() == name);
        // The name of a tab only has its mark behind it.
        let is_tag = |label: &gtk::Label| {
            let value = label.next_sibling();
            value.is_some_and(|value| value.first_child().is_some())
        };
        labels.find(is_tag).unwrap_or_else(|| panic!("no {name}"))
    }

    fn entry(&self, name: &str) -> gtk::Entry {
        widgets(&self.tag(name).next_sibling().unwrap()).remove(0)
    }

    fn lock(&self, name: &str) -> gtk::ToggleButton {
        let lock = self.tag(name).prev_sibling();
        lock.and_downcast().unwrap()
    }

    fn value(&self, name: &str) -> String {
        self.entry(name).text().into()
    }

    /// Type a value without leaving the field.
    fn write(&self, name: &str, text: &str) -> gtk::Entry {
        let entry = self.entry(name);
        entry.grab_focus();
        entry.set_text(text);
        entry
    }

    fn press(&self, key: Key, modifiers: Mod) -> bool {
        press_key(&self.layout, key, modifiers)
    }

    /// Have the form show what a command has changed.
    fn catch_up(&self) {
        let context = glib::MainContext::default();
        while context.iteration(false) {}
        assert!(self.window.is_visible());
    }

    fn undo(&self) {
        assert!(self.press(Key::z, Mod::CONTROL_MASK));
        self.catch_up();
    }

    fn next(&self) {
        assert!(self.press(Key::Page_Down, Mod::empty()));
    }

    fn previous(&self) {
        assert!(self.press(Key::Page_Up, Mod::empty()));
    }

    /// The tag with the focus, by the name that a screen reader has for it.
    fn has_focus(&self, name: &str) -> bool {
        let focus = gtk::prelude::GtkWindowExt::focus(&self.window);
        focus.is_some_and(|focus| focus.is_ancestor(&self.tag(name).next_sibling().unwrap()))
    }

    /// What is said about the file above the tabs.
    fn details(&self) -> String {
        let header = self.notebook.prev_sibling().unwrap();
        let labels = widgets::<gtk::Label>(&header).into_iter();
        let labels = labels.filter(|label| label.parent().as_ref() == Some(&header));
        let labels: Vec<_> = labels.map(|label| label.text()).collect();
        labels.join("|")
    }

    fn tabs(&self) -> Vec<String> {
        let pages = (0..self.notebook.n_pages()).map(|page| self.notebook.nth_page(Some(page)));
        let names = pages.map(|page| self.notebook.tab_label(&page.unwrap()).unwrap());
        names
            .map(|name| widgets::<gtk::Label>(&name)[0].text().into())
            .collect()
    }

    fn says(&self, text: &str) -> bool {
        let mut labels = widgets::<gtk::Label>(&self.layout).into_iter();
        labels.any(|label| label.is_visible() && label.text() == text)
    }

    /// The part of a value that is typed into.
    fn text(&self, name: &str) -> gtk::Text {
        self.entry(name).delegate().and_downcast().unwrap()
    }

    fn save(self) {
        self.window.activate_action("batch.save", None).unwrap();
        // What is being saved stays as it is.
        assert!(!self.press(Key::z, Mod::CONTROL_MASK));
        wait_for(|| !self.window.is_visible());
    }

    /// Close the window without an edit.
    fn close(self) {
        self.window.close();
        wait_for(|| !self.window.is_visible());
    }
}

/// What a file has for these tags.
fn saved(path: &Path, fields: [Field; 3]) -> [String; 3] {
    let read = tags::read(path, &Custom::default()).unwrap();
    fields.map(|field| {
        read.fields
            .get(&field)
            .map_or_else(String::new, |values| values.join("; "))
    })
}

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    for (name, title) in [("a.flac", "One"), ("b.flac", "Two"), ("c.flac", "Three")] {
        let path = music.join(name);
        fs::copy("tests/fixtures/tone.flac", &path).unwrap();
        play::tag(&path, title);
    }
    let (window, library) = build(app, &paths(dir.path()), Some(music.clone()));
    window.present();
    wait_for_library(&library, 3, 0);
    library
        .canvas
        .activate_action("grid.select-all", None)
        .unwrap();
    look_up(&library);
    entering(&library);
    typing(&library);
    locks(&library);
    hidden(&library);
    lists(&library);
    credits::all_people(&library);
    lyrics(&library);
    refused(&library);
    templates(&library, &dir.path().join("config/wizard.ini"));
    own_template(&library);
    share_template(&library, &dir.path().join("Default.json"));
    let form = Form::open(&library);
    form.write("Title", "First");
    form.next();
    form.lock("Album").emit_clicked();
    form.write("Album", "Another");
    form.save();
    wait_for(|| title_of(&library, "a.flac") == "First");
    let fields = [Field::Title, Field::Artist, Field::Album];
    let titles = [("a.flac", "First"), ("b.flac", "Two"), ("c.flac", "Three")];
    for (name, title) in titles {
        assert_eq!(
            saved(&music.join(name), fields),
            [title, "Björk", "Another"]
        );
    }
    single(&library);
    window.close();
    subtracks(app, &music);
    recover_edits(app);
    tempo::round_trip(app);
    pictures::round_trip(app);
}

/// Try a missing file again, and take one value from it without losing a deliberate clear.
fn recover_edits(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let path = music.join("a.flac");
    fs::copy("tests/fixtures/tone.flac", &path).unwrap();
    play::tag(&path, "Original");
    let (window, library) = build(app, &paths(dir.path()), Some(music));
    window.present();
    wait_for_library(&library, 1, 0);
    input::click_row(&library.canvas, 0);
    let form = Form::open(&library);
    let review = button(form.window.upcast_ref(), "Review Edits").unwrap();
    assert!(!review.is_visible());
    form.write("Title", "Mine");
    form.write("Album", "");
    let moved = dir.path().join("moved.flac");
    fs::rename(&path, &moved).unwrap();
    form.window.activate_action("batch.save", None).unwrap();
    wait_for(|| review.is_visible());
    review.emit_clicked();
    let dialog = opened("Review Edits");
    let click = |name| button(dialog.upcast_ref(), name).unwrap().emit_clicked();
    play::tag(&moved, "Theirs");
    fs::rename(&moved, &path).unwrap();
    let original = fs::read(&path).unwrap();
    click("Try Again");
    wait_for(|| button(dialog.upcast_ref(), "Try Again").is_none());
    let [keep, take]: [gtk::CheckButton; 2] = widgets(&dialog).try_into().unwrap();
    assert_label(&keep, "Title, Your edit, Mine");
    assert_label(&take, "Title, In file, Theirs");
    take.set_active(true);
    click("Apply");
    // GTK 4.14 still looks up the parent when the last reference to the dialog goes.
    drop(dialog);
    wait_for(|| form.value("Title") == "Theirs");
    assert_eq!(form.value("Album"), "");
    form.undo();
    assert_eq!(form.value("Title"), "Mine");
    assert_eq!(fs::read(&path).unwrap(), original);
    form.save();
    let fields = [Field::Title, Field::Artist, Field::Album];
    assert_eq!(saved(&path, fields), ["Mine", "Björk", ""]);
    window.close();
}

/// What is typed is an edit once the user goes on, and each file has its own values.
fn entering(library: &Library) {
    let form = Form::open(library);
    assert_eq!(
        form.details(),
        "1 of 3|a.flac|FLAC · 0:00 · 44100 Hz|Template"
    );
    assert_eq!(form.value("Title"), "One");
    assert!(form.has_focus("Title"));
    let title = form.entry("Title");
    assert_eq!(title.selection_bounds(), Some((0, 3)), "typing replaces it");
    title.set_text("First");
    title.emit_activate();
    assert!(form.has_focus("Subtitle"), "Enter goes on");
    wait_for(|| form.says("Saving will change 1 edited file"));
    assert!(title.has_css_class("changed"));
    form.write("Subtitle", "The start");
    form.next();
    assert_eq!(
        form.details(),
        "2 of 3|b.flac|FLAC · 0:00 · 44100 Hz|Template"
    );
    assert_eq!([form.value("Title"), form.value("Subtitle")], ["Two", ""]);
    assert!(form.has_focus("Subtitle"), "it stays at the same tag");
    assert!(!title.has_css_class("changed"));
    form.previous();
    assert_eq!(
        [form.value("Title"), form.value("Subtitle")],
        ["First", "The start"]
    );

    // Escape brings back what was there, and closes the window only after that.
    form.write("Title", "Nothing");
    assert!(form.press(Key::Escape, Mod::empty()));
    assert_eq!(form.value("Title"), "First");
    assert!(!form.press(Key::Escape, Mod::empty()));

    // Undo goes back through the entries.
    for expected in [["First", ""], ["One", ""]] {
        form.undo();
        assert_eq!([form.value("Title"), form.value("Subtitle")], expected);
    }
    assert!(form.press(Key::y, Mod::CONTROL_MASK));
    form.catch_up();
    assert_eq!(form.value("Title"), "First");
    form.undo();
    form.close();
}

/// Text that is on its way to a field, or that was taken back, goes nowhere else.
fn typing(library: &Library) {
    let form = Form::open(library);
    let paste = |form: &Form| {
        form.window.clipboard().set_text("Pasted");
        form.entry("Subtitle").grab_focus();
        form.text("Subtitle").emit_paste_clipboard();
    };
    paste(&form);
    wait_for(|| form.value("Subtitle") == "Pasted");
    paste(&form);
    form.next();
    assert!(form.has_focus("Subtitle"), "with new fields as well");
    form.catch_up();
    std::thread::sleep(std::time::Duration::from_millis(50));
    form.catch_up();
    assert_eq!(form.value("Subtitle"), "", "it was for the first file");
    form.previous();
    assert_eq!(form.value("Subtitle"), "Pasted");
    form.undo();
    assert_eq!(form.value("Subtitle"), "");

    // An input method needs all keys as long as it is composing.
    let text = form.text("Subtitle");
    text.emit_by_name::<()>("preedit-changed", &[&"ni"]);
    for key in [Key::Escape, Key::Page_Down, Key::F4] {
        assert!(!form.press(key, Mod::empty()));
    }
    text.emit_by_name::<()>("preedit-changed", &[&""]);

    // Redo brings back the text that was undone last, and not an edit from before.
    form.write("Title", "First").emit_activate();
    form.undo();
    assert_eq!(form.value("Title"), "One");
    let text = form.text("Title");
    text.grab_focus_without_selecting();
    text.set_position(-1);
    text.emit_insert_at_cursor("!");
    assert_eq!(form.value("Title"), "One!");
    assert!(!form.press(Key::z, Mod::CONTROL_MASK), "the field does it");
    text.activate_action("text.undo", None).unwrap();
    assert_eq!(form.value("Title"), "One");
    assert!(form.press(Key::y, Mod::CONTROL_MASK));
    assert_eq!(form.value("Title"), "One!");
    assert!(form.press(Key::Escape, Mod::empty()));
    form.close();
}

/// A tag without a column has no place for a command, which does not go to another one then.
fn hidden(library: &Library) {
    let shown = library.custom_tags.current();
    let mut custom = shown.clone();
    custom.set_hidden(Field::TrackNumber, true);
    library.custom_tags.replace(&custom).unwrap();
    let form = Form::open(library);
    let buttons = widgets::<gtk::Button>(&form.layout).into_iter();
    let mut undo = buttons.filter(|button| button.label().is_some_and(|label| label == "Undo"));
    let commands = undo.next().unwrap();
    let windows = || {
        let windows = gtk::Window::list_toplevels().into_iter();
        windows.filter(WidgetExt::is_visible).count()
    };
    let before = windows();
    commands.activate_action("wizard.number", None).unwrap();
    assert!(form.says("Track is hidden under Tag Mapping"));
    assert_eq!(windows(), before, "nothing asks how to number them");
    assert_eq!(form.value("Title"), "One");
    form.close();
    library.custom_tags.replace(&shown).unwrap();
}

/// A locked tag has the same value in all files, also in those before.
fn locks(library: &Library) {
    let form = Form::open(library);
    form.next();
    form.write("Mood", "Calm");
    form.next();
    let lock = form.lock("Mood");
    assert_label(&lock, "Mood: the same in all files");
    form.previous();
    form.entry("Mood").grab_focus();
    assert!(form.press(Key::l, Mod::CONTROL_MASK));
    assert!(lock.is_active() && form.says("Mood changed: 2 files"));
    assert!(form.entry("Mood").has_css_class("locked"));
    form.next();
    assert_eq!(form.value("Mood"), "Calm");
    // A value that is typed later goes to all as well.
    form.write("Mood", "Wild");
    form.previous();
    form.previous();
    assert_eq!(form.value("Mood"), "Wild");
    assert!(lock.is_active());
    form.undo();
    assert!(lock.is_active() && form.value("Mood") == "Calm");
    form.undo();
    assert!(!lock.is_active(), "they are no longer the same");
    assert_eq!(form.value("Mood"), "");
    form.undo();

    // An open lock changes nothing.
    form.lock("Artist").emit_clicked();
    assert!(form.lock("Artist").is_active() && form.says("Artist now goes to all files"));
    form.lock("Artist").emit_clicked();
    form.write("Artist", "Kim").emit_activate();
    form.next();
    assert_eq!(form.value("Artist"), "Björk");
    form.undo();
    form.close();
}

/// The list of values is for all files if the lock is closed, and else for the one that is shown.
fn lists(library: &Library) {
    let form = Form::open(library);
    let split = |title: &str| {
        assert!(form.press(Key::F4, Mod::empty()));
        let dialog = opened(title);
        let buttons = widgets::<gtk::Button>(&dialog).into_iter();
        let mut buttons = buttons.filter(|button| button.label().is_some_and(|l| l == "_Split"));
        buttons.next().unwrap().emit_clicked();
        wait_for(|| !dialog.is_visible());
        form.catch_up();
    };
    form.write("Genre", "Folk/Pop");
    split("Split Genre of “One”");
    assert_eq!(form.value("Genre"), "Folk; Pop");
    form.next();
    assert_eq!(form.value("Genre"), "");
    form.previous();
    form.write("Genre", "Jazz/Pop");
    assert!(form.press(Key::l, Mod::CONTROL_MASK));
    split("Split Genre of 3 Files");
    form.next();
    form.next();
    assert_eq!(form.value("Genre"), "Jazz; Pop");
    form.undo();
    assert_eq!(form.value("Genre"), "Jazz/Pop");
    for _ in 0..4 {
        form.undo();
    }
    // Other files get the separate values, and the one that they are from keeps them.
    form.previous();
    form.previous();
    form.write("Genre", "Folk/Pop");
    split("Split Genre of “One”");
    assert!(form.press(Key::l, Mod::CONTROL_MASK));
    assert!(form.says("Genre changed: 2 files"));
    form.next();
    form.next();
    split("Split Genre of 3 Files");
    assert_eq!(form.value("Genre"), "Folk; Pop");
    assert!(form.lock("Genre").is_active());
    for _ in 0..3 {
        form.undo();
    }
    form.close();
}

/// The lyrics have a tab with the buttons of their window.
fn lyrics(library: &Library) {
    let form = Form::open(library);
    let place = form.tag("Lyrics").next_sibling().unwrap();
    let buffer = widgets::<gtk::TextView>(&place).remove(0).buffer();
    let buttons = widgets::<gtk::Button>(&place);
    let button = |label| {
        let mut buttons = buttons.iter();
        buttons.find(|button| {
            button
                .label()
                .is_some_and(|text| text.replace('_', "") == label)
        })
    };
    let remove = button("Remove Times").expect("the button is there");
    assert!(button("Open File").is_some() && !remove.is_sensitive());
    buffer.set_text("[00:01.00]One\n[00:02.00]Two");
    assert!(remove.is_sensitive());
    remove.emit_clicked();
    let text = |buffer: &gtk::TextBuffer| {
        let (start, end) = buffer.bounds();
        buffer.text(&start, &end, true)
    };
    assert_eq!(text(&buffer), "One\nTwo");
    form.next();
    assert_eq!(text(&buffer), "");
    form.previous();
    assert_eq!(text(&buffer), "One\nTwo");
    form.undo();
    form.close();
}

/// A text that the field cannot hold stays there, and so does the user. A file with a value that its
/// tag cannot have is left out of a save, as in the table.
fn refused(library: &Library) {
    let form = Form::open(library);
    form.entry("Artist").grab_focus();
    form.write("Title", &"long ".repeat(20_000));
    form.next();
    assert!(form.details().starts_with("1 of 3") && form.has_focus("Title"));
    assert!(form.value("Title").len() > 60_000);
    let labels = widgets::<gtk::Label>(&form.layout).into_iter();
    let mut texts = labels.map(|label| label.text());
    assert!(texts.any(|text| text.starts_with("The text is too long to enter here")));
    let choice = widgets::<gtk::DropDown>(&form.layout).remove(0);
    choice.set_selected(1);
    assert!(choice.selected() == 0 && form.has_focus("Title"));
    assert!(form.press(Key::Escape, Mod::empty()));
    assert_eq!(form.value("Title"), "One");
    let rating = form.write("Rating", "9");
    form.next();
    assert!(form.details().starts_with("2 of 3"));
    assert!(!rating.has_css_class("invalid"));
    form.previous();
    assert!(rating.has_css_class("invalid"));
    let tip = rating.parent().unwrap().tooltip_text().unwrap();
    assert!(tip.starts_with("Cannot save this value. "), "{tip}");
    // It is an issue before a save, and still the only one after it.
    wait_for(|| form.says("1 issue"));
    let save = button(form.window.upcast_ref(), "Save").unwrap();
    form.window.activate_action("batch.save", None).unwrap();
    assert!(!save.is_sensitive());
    wait_for(|| save.is_sensitive());
    assert!(form.says("1 issue") && rating.has_css_class("invalid"));
    form.undo();
    assert!(!rating.has_css_class("invalid"));

    // Closing the window would lose it, although it is no edit.
    form.write("Title", &"long ".repeat(20_000));
    form.window.close();
    assert!(form.window.is_visible() && form.has_focus("Title"));
    respond("Discard Edits");
    wait_for(|| !form.window.is_visible());
}

/// Another template shows the same values elsewhere, and stays chosen.
fn templates(library: &Library, settings: &Path) {
    let form = Form::open(library);
    let default = [
        "Song",
        "Album",
        "People",
        "Lyrics",
        "Sort & Original",
        "Other",
    ];
    assert_eq!(form.tabs(), default);
    let choice = |form: &Form| widgets::<gtk::DropDown>(&form.layout).remove(0);
    form.write("Subtitle", "Kept");
    choice(&form).set_selected(1);
    assert!(form.tabs().contains(&"Release".to_owned()));
    assert_eq!(form.value("Subtitle"), "Kept");
    form.undo();
    form.close();
    let kept = fs::read_to_string(settings).unwrap();
    assert!(kept.contains("template=Advanced"), "{kept}");
    let form = Form::open(library);
    assert_eq!(choice(&form).selected(), 1);
    // A tag that this template has shows in a tab of its own with the other one.
    form.write("Release country", "Sweden");
    choice(&form).set_selected(0);
    assert_eq!(form.tabs().last().unwrap(), "Not in This Template");
    assert_eq!(form.value("Release country"), "Sweden");
    form.undo();
    form.close();
}

/// The user makes a template from one that comes with the app, changes it and deletes it.
fn own_template(library: &Library) {
    let form = Form::open(library);
    // What is typed in the form stays, and the new template is in use at once.
    form.write("Title", "Typed");
    make_template(&form);
    assert_eq!(form.tabs()[..2], ["Main", "Album"]);
    assert_eq!(form.value("Title"), "Typed");
    assert_eq!(form.value("Release country"), "");
    form.undo();
    form.close();

    // It is there the next time, and the tags of a tab that is removed go to the last one.
    let form = Form::open(library);
    assert_eq!(form.tabs()[0], "Main");
    change_template(&form);
    assert!(!form.tabs().contains(&"Album".to_owned()));
    assert_eq!(form.tabs().last().unwrap(), "Not in This Template");
    assert_eq!(form.value("Artist"), "Björk");
    delete_template(&form);
    assert_eq!(form.tabs()[..2], ["Song", "Album"]);
    form.close();
}

/// The template on disk should come back as a new choice, keeping an edit in progress.
fn share_template(library: &Library, path: &Path) {
    let form = Form::open(library);
    let edit = button(form.window.upcast_ref(), "E_dit").unwrap();
    let choice = widgets::<gtk::DropDown>(&form.layout).remove(0);
    let tabs = form.tabs();
    crate::ui::template_file::choose_next(path);
    edit.activate_action("template.export", None).unwrap();
    wait_for(|| path.exists());
    choice.set_selected(1);
    form.write("Title", "Typed");
    crate::ui::template_file::choose_next(path);
    edit.activate_action("template.import", None).unwrap();
    wait_for(|| choice.selected() == 2);
    assert_eq!(form.tabs(), tabs);
    assert_eq!(form.value("Title"), "Typed");
    form.undo();
    form.close();
}

fn count(list: &gtk::ListBox) -> usize {
    (0..).map_while(|at| list.row_at_index(at)).count()
}

fn make_template(form: &Form) {
    press(&form.window, "E_dit");
    let window = opened("New Template");
    let [name, title]: [gtk::Entry; 2] = widgets(&window).try_into().unwrap();
    let [_, tags, unused]: [gtk::ListBox; 3] = widgets(&window).try_into().unwrap();
    assert_eq!([name.text(), title.text()], ["Default 2", "Song"]);
    let save = button(window.upcast_ref(), "_Save").unwrap();
    for (typed, possible) in [("default", false), (" ", false), ("Mine", true)] {
        name.set_text(typed);
        assert_eq!(save.is_sensitive(), possible, "{typed}");
    }
    title.set_text("Main");
    let (used, left) = (count(&tags), count(&unused));
    let filter = widgets::<gtk::SearchEntry>(&window).remove(0);
    let found = || {
        let all = (0..).map_while(|at| unused.row_at_index(at));
        all.filter(WidgetExt::is_child_visible).count()
    };
    // What the search finds is selected at once, and nothing if there is none.
    let add = button(window.upcast_ref(), "‹ Add to Main").unwrap();
    filter.set_text("no such tag");
    assert!(found() == 0 && !add.is_sensitive());
    filter.set_text("release country");
    assert!(found() == 1 && add.is_sensitive());
    add.emit_clicked();
    assert!(found() == 0 && !add.is_sensitive());
    assert_eq!([count(&tags), count(&unused)], [used + 1, left - 1]);
    press(&window, "_Remove ›");
    assert_eq!([count(&tags), count(&unused)], [used, left]);
    tags.select_row(tags.row_at_index(0).as_ref());
    filter.emit_activate();
    assert_eq!([count(&tags), count(&unused)], [used + 1, left - 1]);
    let place = || tags.selected_row().map(|row| row.index());
    assert_eq!(place(), Some(1), "below the selected one");
    assert!(press_key(&tags, Key::Up, Mod::ALT_MASK));
    assert_eq!(place(), Some(0));
    save.emit_clicked();
    wait_for(|| !window.is_visible());
}

fn change_template(form: &Form) {
    press(&form.window, "E_dit");
    let window = opened("Edit Template");
    let name = widgets::<gtk::Entry>(&window).remove(0);
    assert_eq!(name.text(), "Mine");
    let copy = button(window.upcast_ref(), "Save as _New").unwrap();
    assert!(!copy.is_sensitive(), "it needs another name");
    let list = widgets::<gtk::ListBox>(&window).remove(0);
    list.select_row(list.row_at_index(1).as_ref());
    press(&window, "Remo_ve");
    name.set_text("Without album");
    assert!(copy.is_sensitive());
    press(&window, "_Save");
    wait_for(|| !window.is_visible());
}

fn delete_template(form: &Form) {
    press(&form.window, "E_dit");
    let window = opened("Edit Template");
    // Without a tab, there is nowhere to put a tag.
    let [places, inside, outside]: [gtk::ListBox; 3] = widgets(&window).try_into().unwrap();
    while count(&places) > 0 {
        press(&window, "Remo_ve");
    }
    outside.row_at_index(0).unwrap().emit_activate();
    assert_eq!(count(&inside), 0);
    press(&window, "_Delete");
    respond("Delete");
    wait_for(|| !window.is_visible());
}

fn press(window: &gtk::Window, label: &str) {
    button(window.upcast_ref(), label).unwrap().emit_clicked();
}

/// There is nothing to lock or to go to with only one file.
fn single(library: &Library) {
    input::click_row(&library.canvas, row(library, "b.flac"));
    let form = Form::open(library);
    assert_eq!(
        form.details(),
        "1 of 1|b.flac|FLAC · 0:00 · 44100 Hz|Template"
    );
    assert!(!form.label("1 of 1").is_visible());
    assert!(form.tag("Title").prev_sibling().is_none());
    form.next();
    form.close();
}

/// Subtracks have the values of their recording until they get others.
fn subtracks(app: &gtk::Application, music: &Path) {
    let dir = tempfile::tempdir().unwrap();
    fs::copy("tests/playback/silence.flac", music.join("a.flac")).unwrap();
    let genre = Fields::from([(Field::Genre, vec!["Folk".to_owned()])]);
    tags::write(&music.join("a.flac"), &genre, &Custom::default()).unwrap();
    fs::write(
        music.join("a.cue"),
        "FILE a.flac WAVE\nTRACK 01 AUDIO\nTITLE One\nINDEX 01 00:00:00\n\
        TRACK 02 AUDIO\nTITLE Two\nINDEX 01 00:30:00\n",
    )
    .unwrap();
    fs::write(music.join("d.flac"), "no music").unwrap();
    let (window, library) = build(app, &paths(dir.path()), Some(music.to_owned()));
    window.present();
    wait_for(|| {
        library
            .summary
            .text()
            .starts_with("Music · 4 files, 2 subtracks")
    });
    let file = row(&library, "a.flac");
    library.canvas.with_grid(|grid| {
        grid.set_expanded(grid.record_at(file).unwrap(), true);
    });
    input::click_row(&library.canvas, file + 2);
    let form = Form::open(&library);
    assert!(
        form.details().contains("Subtrack 2 · FLAC"),
        "{}",
        form.details()
    );
    let genre = form.entry("Genre");
    assert_eq!(genre.text(), "Folk");
    assert!(genre.has_css_class("inherited"));
    // An empty value is that of the recording, unless the user wants none.
    form.write("Genre", "").emit_activate();
    assert_eq!(genre.text(), "Folk");
    genre.activate_action("field.keep-empty", None).unwrap();
    form.catch_up();
    assert_eq!(genre.text(), "");
    assert_eq!(genre.placeholder_text().as_deref(), Some("(empty)"));
    form.undo();
    assert_eq!(genre.text(), "Folk");
    form.close();
    together(&library, music);
    window.close();
}

/// A recording can be there with only some of its subtracks, or these without it.
fn together(library: &Library, music: &Path) {
    let select = |names: [(&str, u32); 2]| {
        let rows = names.map(|(name, below)| row(library, name) + below);
        library.canvas.with_grid(|grid| {
            for (row, how) in rows.into_iter().zip([Select::Replace, Select::Add]) {
                grid.select(Position { row, column: 0 }, how);
            }
        });
    };
    select([("a.flac", 0), ("a.flac", 2)]);
    let form = Form::open(library);
    assert!(form.details().starts_with("1 of 2"));
    form.next();
    assert_eq!(form.value("Title"), "Two");
    form.play();
    let playing = library.player.playing().unwrap();
    assert_eq!(playing.path, music.join("a.flac"));
    assert_eq!(playing.number, Some(2));
    library.player.stop();
    form.close();

    // What is not possible is said by name.
    select([("a.flac", 0), ("d.flac", 0)]);
    let form = Form::open(library);
    form.write("Mood", "Calm");
    assert!(form.press(Key::l, Mod::CONTROL_MASK));
    assert!(form.says("Mood not changed: “d.flac”"));
    form.write("Mood", "Wild").emit_activate();
    assert!(form.says("Mood changed: 1 file · Not changed: “d.flac”"));
    form.undo();
    form.undo();
    form.close();

    // No value is the same for both only if the subtrack does not show that of its recording.
    select([("b.flac", 0), ("a.flac", 2)]);
    let form = Form::open(library);
    form.press(Key::Page_Down, Mod::empty());
    assert_eq!(form.value("Genre"), "");
    let marks = || {
        let files: gtk::ListView = widgets(&form.window).remove(0);
        let marks = widgets::<gtk::Image>(&files).into_iter();
        marks.map(|mark| mark.is_visible()).collect::<Vec<_>>()
    };
    assert_eq!(marks(), [false, false]);
    form.play();
    wait_for(|| marks() == [false, true]);
    library.player.stop();
    wait_for(|| marks() == [false, false]);
    form.entry("Genre").grab_focus();
    assert!(form.press(Key::l, Mod::CONTROL_MASK));
    assert!(form.says("Genre changed: 1 song"));
    form.previous();
    assert_eq!(form.value("Genre"), "");
    assert!(form.lock("Genre").is_active());
    // So it is with an empty text that is entered later.
    form.write("Genre", "Jazz").emit_activate();
    form.write("Genre", "").emit_activate();
    assert_eq!(form.value("Genre"), "");
    form.next();
    assert_eq!(form.value("Genre"), "");
    for _ in 0..3 {
        form.undo();
    }
    assert!(!form.lock("Genre").is_active());
    form.close();
}

fn look_up(library: &Library) {
    let form = Form::open(library);
    let commands = button(form.layout.upcast_ref(), "Undo").unwrap();
    let worker = super::lookup::server();
    commands.activate_action("wizard.look-up", None).unwrap();
    super::lookup::choose();
    worker.join().unwrap();
    wait_for(|| form.value("Title") == "Low Tide");
    form.undo();
    assert_eq!(form.value("Title"), "One");
    form.close();
}
