//! **Settings**: the page with every tag, and the dialog that says where files store one.

use std::{fs, path::Path};

use gtk::{gdk, prelude::*};
use slop_media_organizer::{
    folder::{COLUMNS, Column},
    grid::{CellId, Grid, RecordId},
    library::Store,
    tags::{self, Custom, CustomId, CustomTag, Field, Fields, Location, Use},
};

use super::{
    Library, Paths, View, activate, build, editor_dialog, enabled, field, input, names, paths,
    respond, row, settings::Dialog, settled, tag_dialog::TagDialog, text, wait_for,
};
use crate::ui::{press_key, widgets};

const NUMBER: Column = Column::Tag(Field::CatalogNumber);

/// Write fields to a FLAC file, whichever tags have them.
fn write(path: &Path, fields: &[(&str, &str)]) {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    fs::copy(fixture, path).unwrap();
    for (key, value) in fields {
        let mut tag = CustomTag::named(CustomId(1), "Written");
        tag.keys[Location::Vorbis as usize] = vec![(*key).into()];
        let written = Custom::from_iter([tag]);
        let edit = Fields::from([(Field::Custom(CustomId(1)), vec![(*value).to_owned()])]);
        tags::write(path, &edit, &written).unwrap();
    }
}

/// The page with its list.
struct Tags {
    dialog: Dialog,
    list: gtk::ListBox,
}

impl Tags {
    fn open(library: &Library) -> Self {
        let dialog = Dialog::open(library);
        dialog.choose("Tags");
        let list = dialog.page::<gtk::ListBox>().remove(0);
        Self { dialog, list }
    }

    /// The names with what is said about them.
    fn rows(&self) -> Vec<String> {
        let rows = (0..).map_while(|index| self.list.row_at_index(index));
        rows.map(|row| {
            let labels = widgets::<gtk::Label>(&row).into_iter();
            let texts: Vec<_> = labels.map(|label| label.text().to_string()).collect();
            texts.join(" | ")
        })
        .collect()
    }

    /// The rows that say something about the tag.
    fn changed(&self) -> Vec<String> {
        let rows = self.rows().into_iter();
        rows.filter(|row| row.contains(" | ")).collect()
    }

    fn select(&self, name: &str) -> gtk::ListBoxRow {
        let mut rows = self.rows().into_iter();
        let index = rows.position(|row| row.split(" | ").next() == Some(name));
        let index = i32::try_from(index.unwrap()).unwrap();
        self.list.select_row(self.list.row_at_index(index).as_ref());
        self.list.row_at_index(index).unwrap()
    }

    fn edit(&self, name: &str, title: &str) -> TagDialog {
        self.select(name);
        self.dialog.button("_Edit Tag…").emit_clicked();
        TagDialog::opened(title)
    }

    fn add(&self, name: &str) {
        self.dialog.button("Add C_ustom Tag…").emit_clicked();
        let dialog = TagDialog::opened("Add Custom Tag");
        dialog.name.as_ref().unwrap().set_text(name);
        dialog.save();
        let selected = self.list.selected_row().unwrap();
        let selected = usize::try_from(selected.index()).unwrap();
        assert_eq!(self.rows()[selected], format!("{name} | Custom tag"));
    }
}

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    write(
        &music.join("a.flac"),
        &[("LABELNO", "CN-041"), ("ARTIST", "Ada")],
    );
    write(
        &music.join("b.flac"),
        &[
            ("CATALOGNUMBER", "7"),
            ("CATALOG NUMBER", "CN 7"),
            ("SHELF", "3"),
        ],
    );
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for(|| settled(&library, 2, 0));

    choose_fields(&library);
    custom_tags(&library);
    reset(&library);
    changed_elsewhere(&library, &paths);
    differing_values(&library, &music);
    read_only_fields(&library, &music);
    window.close();
    wait_for(|| !window.is_visible());
    let stored = Store::open(&paths.database).unwrap().custom_tags().unwrap();
    let names: Vec<_> = stored.iter().map(|tag| tag.name.as_str()).collect();
    assert_eq!(names, ["Shelf mark"]);
    assert_eq!(stored.chosen_keys().count(), 0);
}

fn numbers(library: &Library) -> [String; 2] {
    ["a.flac", "b.flac"].map(|name| text(library, name, NUMBER))
}

/// Read the catalog number from three fields, with a file that shows what each has.
fn choose_fields(library: &Library) {
    assert_eq!(numbers(library), ["", "7"]);
    input::click_row(&library.canvas, row(library, "a.flac"));
    let tags = Tags::open(library);
    assert_eq!(tags.rows().len(), Field::ALL.len());
    assert_eq!(tags.changed(), [""; 0]);
    let dialog = tags.edit("Catalog number", "Edit Tag");
    assert!(dialog.name.is_none(), "a standard tag keeps its name");
    let built_in = dialog.built_in.as_ref().unwrap();
    assert_eq!(dialog.format(), Location::Vorbis);
    assert!(built_in.is_active());
    assert_eq!(dialog.rows(), ["CATALOGNUMBER | Not in the file"]);
    assert_eq!(
        dialog.others(),
        ["LABELNO | CN-041 | Add", "ARTIST | Ada | Artist"],
        "those that no tag has come first"
    );

    // A field of the file is added with its button, and others by name.
    dialog.button("Add").emit_clicked();
    dialog.add("Catalog number");
    assert!(!built_in.is_active());
    let rows = [
        "CATALOGNUMBER | Not in the file",
        "LABELNO | CN-041 | Shown",
        "CATALOG NUMBER | Not in the file",
    ];
    assert_eq!(dialog.rows(), rows);
    assert_eq!(dialog.others(), ["ARTIST | Ada | Artist"]);
    assert_eq!(dialog.selected(), Some(2));

    // The order can change, and the built-in fields can come back.
    dialog.press(gdk::Key::Up, gdk::ModifierType::ALT_MASK);
    assert_eq!(dialog.selected(), Some(1));
    assert_eq!(dialog.rows(), [rows[0], rows[2], rows[1]]);
    dialog.button("Move Down").emit_clicked();
    assert_eq!(dialog.rows(), rows);
    built_in.set_active(true);
    assert_eq!(dialog.rows(), rows[..1]);
    built_in.set_active(false);
    assert_eq!(dialog.rows(), rows[..1], "the same fields, now chosen");
    dialog.add("labelno");
    dialog.add("ARTIST");
    assert_eq!(dialog.error().unwrap(), "ARTIST already stores Artist.");
    dialog.key.set_text("");
    dialog.add("Other");
    dialog.press(gdk::Key::Delete, gdk::ModifierType::empty());
    assert!(dialog.is_in_list());
    assert_eq!(dialog.selected(), Some(1), "the one that took its place");
    dialog.add("Catalog number");

    // A format that has the number together with the total has nothing to choose.
    dialog.save();
    let total = tags.edit("Total tracks", "Edit Tag");
    assert!(total.key.is_sensitive());
    assert_eq!(total.keys(Location::Id3), ["TRCK"]);
    assert!(!total.key.is_sensitive() && !total.built_in.as_ref().unwrap().is_sensitive());
    total.press(gdk::Key::Delete, gdk::ModifierType::empty());
    assert_eq!(total.rows().len(), 1);
    total.save();

    assert_eq!(tags.changed(), ["Catalog number | Changed fields"]);
    assert_eq!(numbers(library), ["", "7"], "nothing was applied yet");
    tags.dialog.apply();
    assert_eq!(numbers(library), ["CN-041", "7"]);
    assert!(library.state.borrow().pending.is_empty(), "no file is read");
    tags.dialog.finish();
}

/// Add, rename and remove custom tags before anything is applied. The **Search** page has those
/// there are.
fn custom_tags(library: &Library) {
    let tags = Tags::open(library);
    tags.add("Shelf");
    tags.add("Other");
    let shelf = tags.edit("Shelf", "Edit Custom Tag");
    assert!(shelf.built_in.is_none());
    shelf.name.as_ref().unwrap().set_text("other");
    assert_eq!(shelf.refused(), "Another tag is already named other.");
    shelf.name.as_ref().unwrap().set_text("Shelf mark");
    assert_eq!(shelf.keys(Location::Vorbis), ["SHELF"]);
    shelf.save();
    tags.dialog.choose("Search");
    tags.dialog.check("Other").set_active(true);
    tags.dialog.check("Shelf mark").set_active(true);
    tags.dialog.choose("Tags");
    let custom = ["Shelf mark | Custom tag", "Other | Custom tag"];
    assert_eq!(tags.changed()[1..], custom);
    let remove = tags.dialog.button("Re_move Custom Tag");
    tags.select("Title");
    assert!(!remove.is_sensitive());
    tags.select("Other");
    remove.emit_clicked();
    assert_eq!(tags.changed()[1..], custom[..1]);
    tags.dialog.choose("Search");
    let labels = tags.dialog.page::<gtk::CheckButton>();
    let last = labels.iter().rev().nth(1).unwrap();
    assert_eq!(widgets::<gtk::Label>(last)[0].text(), "Shelf mark");
    assert!(last.is_active(), "it is still the same tag");
    assert_eq!(library.canvas.read_grid(Grid::fields), COLUMNS.len());
    put_in_order(&tags);
    tags.dialog.finish();
    let order = library.custom_tags.current().order()[..2].to_vec();
    assert_eq!(library.custom_tags.current().name(order[0]), "Shelf mark");
    assert_eq!(order[1], Field::Artist);
    library.canvas.read_grid(|grid| {
        assert_eq!(grid.fields(), COLUMNS.len() + 1);
        let last = grid.field(grid.columns() - 1);
        assert_eq!(grid.title(last), "Shelf mark");
    });
    library.search.set_text("3");
    wait_for(|| names(library) == ["b.flac"]);
    library.search.set_text("");
    wait_for(|| names(library).len() == 2);

    // Enter edits the selected tag, and what is not applied is dropped.
    let tags = Tags::open(library);
    let row = tags.select("Shelf mark");
    tags.list.emit_by_name::<()>("row-activated", &[&row]);
    let shelf = TagDialog::opened("Edit Custom Tag");
    shelf.set_keys(Location::Vorbis, &["ELSEWHERE"]);
    shelf.save();
    tags.dialog.button("_Cancel").emit_clicked();
    wait_for(|| !tags.dialog.window.is_visible());
    let custom = library.custom_tags.current();
    let shelf = custom.iter().next().unwrap();
    assert_eq!(shelf.keys[Location::Vorbis as usize], ["SHELF".into()]);
}

/// Move the custom tag to the top and the title down. The **Search** page has the same order.
fn put_in_order(tags: &Tags) {
    tags.dialog.choose("Tags");
    let first = |count| tags.rows().into_iter().take(count).collect::<Vec<_>>();
    tags.select("Shelf mark");
    for _ in 0..Field::ALL.len() {
        let moved = press_key(&tags.list, gdk::Key::Up, gdk::ModifierType::ALT_MASK);
        assert!(moved);
    }
    tags.select("Title");
    // The page about the navigation pane has such buttons too.
    let mut buttons = tags.dialog.page::<gtk::Button>().into_iter();
    let down = buttons.find(|button| button.label().is_some_and(|label| label == "Move Down"));
    down.unwrap().emit_clicked();
    let order = ["Shelf mark | Custom tag", "Artist", "Title", "Album"];
    assert_eq!(first(4), order);
    tags.dialog.choose("Search");
    let checks = tags.dialog.page::<gtk::CheckButton>();
    let names = checks.iter().map(widgets::<gtk::Label>);
    let names: Vec<_> = names.map(|labels| labels[0].text()).collect();
    assert_eq!(names[2..5], ["Shelf mark", "Artist", "Title"]);
    assert!(checks[2].is_active() && checks[3].is_active());
}

/// **Reset Page** gives the standard tags their own fields again, puts all tags in the usual order
/// and keeps the custom tag.
fn reset(library: &Library) {
    let tags = Tags::open(library);
    assert_eq!(tags.changed().len(), 2);
    tags.dialog.button("_Reset Page").emit_clicked();
    assert_eq!(tags.changed(), ["Shelf mark | Custom tag"]);
    assert_eq!(tags.rows()[0], "Title");
    assert_eq!(numbers(library), ["CN-041", "7"]);
    tags.dialog.finish();
    assert_eq!(numbers(library), ["", "7"]);
}

/// Another program instance adds a tag and changes a setting while the dialog has changes. None of
/// those is applied, also when it is tried again, and the dialog has the other tag once it is
/// opened again. Neither are changed tags kept when the settings cannot be.
fn changed_elsewhere(library: &Library, paths: &Paths) {
    let tags = Tags::open(library);
    tags.add("Stale");
    tags.dialog.choose("Search");
    let folder = tags.dialog.check("Folder");
    folder.set_active(!folder.is_active());
    let settings = fs::read_to_string(&paths.settings).unwrap();
    let was = format!("folder={}", !folder.is_active());
    assert!(settings.contains(&was), "{settings}");
    let settings = settings.replace(&was, &format!("folder={}", folder.is_active()));
    fs::write(&paths.settings, &settings).unwrap();
    let mut other = Store::open(&paths.database).unwrap();
    let from = other.custom_tags().unwrap();
    let mut to = from.clone();
    let id = other.next_custom_id().unwrap();
    to.insert(CustomTag::named(id, "Elsewhere"));
    other.set_custom_tags(&from, &to).unwrap();
    for _ in 0..2 {
        tags.dialog.apply();
        respond("_Close");
        assert!(tags.dialog.button("_Apply").is_sensitive());
        assert_eq!(other.custom_tags().unwrap(), to);
        assert_eq!(fs::read_to_string(&paths.settings).unwrap(), settings);
    }
    tags.dialog.button("_Cancel").emit_clicked();
    wait_for(|| !tags.dialog.window.is_visible());

    let tags = Tags::open(library);
    let custom = ["Shelf mark | Custom tag", "Elsewhere | Custom tag"];
    assert_eq!(tags.changed(), custom);
    tags.select("Elsewhere");
    tags.dialog.button("Re_move Custom Tag").emit_clicked();
    let held = paths.settings.with_extension("held");
    fs::rename(&paths.settings, &held).unwrap();
    fs::create_dir(&paths.settings).unwrap();
    tags.dialog.apply();
    respond("_Close");
    assert_eq!(other.custom_tags().unwrap(), to);
    fs::remove_dir(&paths.settings).unwrap();
    fs::rename(&held, &paths.settings).unwrap();
    tags.dialog.finish();
    assert_eq!(other.custom_tags().unwrap(), from);
}

/// What a FLAC file has in each field of the catalog number.
fn stored(path: &Path) -> [String; 3] {
    let items = tags::read(path, &Custom::default()).unwrap().items;
    ["CATALOGNUMBER", "LABELNO", "CATALOG NUMBER"].map(|key| items.get(key).join("; "))
}

/// Open the tag editor on all `files` in view.
pub(super) fn open_editor(library: &Library, files: u32) -> (gtk::Window, View) {
    library
        .canvas
        .activate_action("grid.select-all", None)
        .unwrap();
    wait_for(|| enabled(library, "edit-tags"));
    activate(library, "edit-tags");
    let (window, view) = editor_dialog(&format!("Edit Tags of {files} Files"));
    wait_for(|| view.status.text().is_empty());
    (window, view)
}

/// Change a tag of all files in the tag editor and save.
pub(super) fn edit(
    library: &Library,
    files: u32,
    column: Column,
    text: &str,
) -> (gtk::Window, View) {
    let (window, view) = open_editor(library, files);
    view.canvas.with_grid(|grid| {
        for record in (0..files).map(RecordId) {
            let cell = CellId {
                record,
                field: field(column),
            };
            assert!(grid.edit(cell, text));
        }
    });
    window.activate_action("batch.save", None).unwrap();
    (window, view)
}

/// An edit of a tag writes all its fields, also where those have different values.
fn differing_values(library: &Library, music: &Path) {
    let mut chosen = library.custom_tags.current();
    for key in ["LABELNO", "CATALOG NUMBER"] {
        chosen
            .add_key(Field::CatalogNumber, Location::Vorbis, key)
            .unwrap();
    }
    library.custom_tags.replace(&chosen).unwrap();
    let files = ["a.flac", "b.flac"].map(|name| music.join(name));
    let before = files.each_ref().map(|path| stored(path));
    assert_eq!(before, [["", "CN-041", ""], ["7", "", "CN 7"]]);

    // Another tag leaves them alone.
    let (window, _) = edit(library, 2, Column::Tag(Field::Album), "Same");
    wait_for(|| !window.is_visible());
    assert_eq!(files.each_ref().map(|path| stored(path)), before);

    let (window, _) = edit(library, 2, NUMBER, "CN-8");
    wait_for(|| !window.is_visible());
    for path in &files {
        assert_eq!(stored(path), ["CN-8"; 3]);
    }
    wait_for(|| numbers(library) == ["CN-8", "CN-8"]);

    let (window, _) = edit(library, 2, NUMBER, "");
    wait_for(|| !window.is_visible());
    for path in &files {
        assert_eq!(stored(path), [""; 3]);
    }
    chosen.choose(Field::CatalogNumber, Location::Vorbis, None);
    library.custom_tags.replace(&chosen).unwrap();
}

/// A field that is only read gives a tag its value until an edit, which leaves it alone.
fn read_only_fields(library: &Library, music: &Path) {
    let vorbis = Location::Vorbis;
    let mut other = library.custom_tags.current();
    other.choose(Field::CatalogNumber, vorbis, Some(vec!["LABELNO".into()]));
    library.custom_tags.replace(&other).unwrap();
    let edit = |text: &str| {
        let (window, _) = edit(library, 2, NUMBER, text);
        wait_for(|| !window.is_visible());
        wait_for(|| numbers(library) == [text; 2]);
        stored(&music.join("a.flac"))
    };
    assert_eq!(edit("CN-5"), ["", "CN-5", ""]);

    let tags = Tags::open(library);
    let dialog = tags.edit("Catalog number", "Edit Tag");
    dialog.choose_format(vorbis);
    dialog.add("CATALOGNUMBER");
    dialog.add("CATALOG NUMBER");
    assert_eq!(dialog.uses(), [Use::Write; 3]);
    dialog.select(0);
    dialog.set_use(0, Use::Read);
    let keys = ["CATALOGNUMBER", "CATALOG NUMBER", "LABELNO"];
    assert_eq!(dialog.keys(vorbis), keys, "it is tried after the others");
    assert_eq!(dialog.uses(), [Use::Write, Use::Write, Use::Read]);
    dialog.select(2);
    dialog.press(gdk::Key::Up, gdk::ModifierType::ALT_MASK);
    assert_eq!(dialog.selected(), Some(2), "and stays there");
    dialog.select(0);
    dialog.set_use(0, Use::Update);
    assert_eq!(dialog.keys(vorbis), keys);
    dialog.save();
    tags.dialog.finish();
    assert_eq!(numbers(library), ["CN-5"; 2]);

    assert_eq!(edit("CN-9"), ["", "CN-5", "CN-9"], "no field to update yet");
    assert_eq!(text(library, "a.flac", Column::Kept), "");
    assert_eq!(edit(""), ["", "CN-5", ""]);
    let only = text(library, "a.flac", Column::Kept);
    assert_eq!(only, "Catalog number", "that it is empty");
    // Without any field, the files have no say at all.
    let mut none = library.custom_tags.current();
    none.choose(Field::CatalogNumber, vorbis, Some(Vec::new()));
    library.custom_tags.replace(&none).unwrap();
    assert_eq!(edit("CN-7"), ["", "CN-5", ""]);
    assert_eq!(text(library, "a.flac", Column::Kept), "Catalog number");
    none.choose(Field::CatalogNumber, vorbis, None);
    library.custom_tags.replace(&none).unwrap();
}
