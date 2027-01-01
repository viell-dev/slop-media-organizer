//! **Settings**: the pages with every tag, and the dialog that says where files store one.

use std::{fs, path::Path};

use gtk::{gdk, prelude::*};
use media_organizer::{
    folder::Column,
    grid::{CellId, Grid, RecordId},
    library::Store,
    tags::{self, Custom, CustomId, CustomTag, Field, Fields, Format, Location, NativeKey, Use},
};

use super::{
    Library, Paths, View, activate, build, button, custom::list_fields, editor_dialog, enabled,
    field, input, names, paths, respond, row, settings::Dialog, tag_dialog::TagDialog, text,
    wait_for, wait_for_library,
};
use crate::ui::{
    appearance::Panel,
    press_key,
    testing::{assert_clear_of_bars, assert_colored},
    widgets,
};

const NUMBER: Column = Column::Tag(Field::Isrc);

/// Write fields to a FLAC file, whichever tags have them.
fn write(path: &Path, fields: &[(&str, &str)]) {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    fs::copy(fixture, path).unwrap();
    for (key, value) in fields {
        let mut tag = CustomTag::named(CustomId(1), "Written");
        tag.keys = vec![NativeKey::new(Location::Vorbis, *key)];
        let written = Custom::from_iter([tag]);
        let edit = Fields::from([(Field::Custom(CustomId(1)), vec![(*value).to_owned()])]);
        tags::write(path, &edit, &written).unwrap();
    }
}

/// Give a FLAC file a cover, with Lofty's own writer.
pub(super) fn add_cover(path: &Path) {
    use lofty::{
        config::{ParseOptions, WriteOptions},
        file::AudioFile,
        flac::FlacFile,
        ogg::OggPictureStorage,
        picture::{MimeType, Picture, PictureInformation, PictureType},
    };
    let mut file = fs::File::open(path).unwrap();
    let mut flac = FlacFile::read_from(&mut file, ParseOptions::new()).unwrap();
    let picture = Picture::unchecked(vec![0xff, 0xd8, 0xff, 0xd9])
        .pic_type(PictureType::CoverFront)
        .mime_type(MimeType::Jpeg)
        .build();
    flac.insert_picture(picture, Some(PictureInformation::default()))
        .unwrap();
    flac.save_to_path(path, WriteOptions::new()).unwrap();
}

/// What the rows of a list of tags say: the names with what is said about them.
fn rows(list: &gtk::ListBox) -> Vec<String> {
    let rows = (0..).map_while(|index| list.row_at_index(index));
    rows.map(|row| {
        let labels = widgets::<gtk::Label>(&row).into_iter();
        let texts: Vec<_> = labels.map(|label| label.text().to_string()).collect();
        let name = &texts[1];
        match texts.last().map(String::as_str) {
            Some(kind @ ("Changed" | "Custom tag")) => format!("{name} | {kind}"),
            _ => name.clone(),
        }
    })
    .collect()
}

fn select(list: &gtk::ListBox, name: &str) -> gtk::ListBoxRow {
    let mut rows = rows(list).into_iter();
    let index = rows.position(|row| row.split(" | ").next() == Some(name));
    let row = list.row_at_index(i32::try_from(index.unwrap()).unwrap());
    list.unselect_all();
    list.select_row(row.as_ref());
    row.unwrap()
}

/// The page **Tag Mapping** with its list.
pub(super) struct Tags {
    pub(super) dialog: Dialog,
    list: gtk::ListBox,
}

impl Tags {
    pub(super) fn open(library: &Library) -> Self {
        let dialog = Dialog::open(library);
        dialog.choose_advanced("Tag Mapping");
        let list = dialog.page::<gtk::ListBox>().remove(0);
        Self { dialog, list }
    }

    fn rows(&self) -> Vec<String> {
        rows(&self.list)
    }

    /// The rows of tags that are not as they come with the app.
    pub(super) fn changed(&self) -> Vec<String> {
        let notes = ["Custom tag", "Changed"];
        let rows = self.rows().into_iter();
        rows.filter(|row| notes.iter().any(|note| row.ends_with(note)))
            .collect()
    }

    fn select(&self, name: &str) -> gtk::ListBoxRow {
        select(&self.list, name)
    }

    pub(super) fn edit(&self, name: &str, title: &str) -> TagDialog {
        self.select(name);
        self.dialog.button("_Edit Tag").emit_clicked();
        TagDialog::opened(title)
    }

    fn add(&self, name: &str) {
        self.dialog.button("Add C_ustom Tag").emit_clicked();
        let dialog = TagDialog::opened("Add Custom Tag");
        dialog.name.as_ref().unwrap().set_text(name);
        dialog.save();
        let selected = self.list.selected_rows().remove(0);
        let selected = usize::try_from(selected.index()).unwrap();
        assert_eq!(self.rows()[selected], format!("{name} | Custom tag"));
    }

    pub(super) fn remove(&self, name: &str) {
        self.select(name);
        self.dialog.button("Re_move Custom Tag").emit_clicked();
    }
}

pub(super) fn round_trip(app: &gtk::Application) {
    owner_fields(app);
    samples_of_a_field(app);
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    write(
        &music.join("a.flac"),
        &[("ISRCNO", "CN-041"), ("ARTIST", "Ada")],
    );
    add_cover(&music.join("a.flac"));
    write(
        &music.join("b.flac"),
        &[("ISRC", "7"), ("ISRC CODE", "CN 7"), ("SHELF", "3")],
    );
    let paths = paths(dir.path());
    // An earlier build already shows this column in the playlist.
    fs::create_dir_all(paths.playlist_columns.parent().unwrap()).unwrap();
    fs::write(
        &paths.playlist_columns,
        "[Columns]\norder=mb-work-id\n[mb-work-id]\nvisible=true\nwidth=194\n",
    )
    .unwrap();
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for_library(&library, 2, 0);

    assert!(!library.custom_tags.current().hidden(Field::MbWorkId));
    assert!(!library.custom_tags.current().hidden(Field::MbArtistId));
    hide_and_restore(&library);
    credit_panels(&library);
    bulk_fields(&library);
    choose_fields(&library);
    default_fields(&library);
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
    assert!(
        Field::ALL
            .iter()
            .all(|field| stored.chosen(*field).is_none())
    );
}

fn hide_and_restore(library: &Library) {
    let tags = Tags::open(library);
    let artist = field(Column::Tag(Field::Artist));
    let available = || library.canvas.read_grid(|grid| grid.available(artist));
    let navigable = || {
        library
            .navigation
            .rows()
            .contains(&(0, "Artist".to_owned()))
    };
    assert!(navigable());
    library
        .canvas
        .with_grid(|grid| grid.set_sorting([(artist, false)]));
    assert_eq!(names(library), ["b.flac", "a.flac"]);
    let check = |name| widgets::<gtk::CheckButton>(&tags.select(name)).remove(0);
    let pictures = check("Pictures");
    assert!(!pictures.is_active() && pictures.is_sensitive());
    check("Artist").set_active(true);
    for page in ["Tags", "Search", "Navigation"] {
        tags.dialog.choose(page);
        assert!(
            !tags
                .dialog
                .page::<gtk::Label>()
                .iter()
                .any(|label| label.text() == "Artist")
        );
    }
    assert!(available());
    tags.dialog.apply();
    assert!(!available());
    assert!(!navigable());
    assert_eq!(names(library), ["a.flac", "b.flac"]);
    assert!(
        !library
            .settings
            .borrow()
            .search
            .targets(&library.custom_tags.current())
            .fields
            .contains(&Field::Artist)
    );
    tags.dialog.choose("Tag Mapping");
    check("Artist").set_active(false);
    tags.dialog.choose("Search");
    assert!(tags.dialog.check("Artist").is_active());
    tags.dialog.finish();
    assert!(available());
    assert!(navigable());
    assert_eq!(names(library), ["b.flac", "a.flac"]);
    library.canvas.with_grid(|grid| grid.set_sorting([]));
}

fn credit_panels(library: &Library) {
    let tags = Tags::open(library);
    let dialog = tags.edit("Artist", "Edit Tag");
    dialog.choose_format(Some(Format::Flac));
    let lists = widgets::<gtk::ListBox>(&dialog.window);
    assert_eq!(lists.len(), 4);
    let panel = widgets::<gtk::DropDown>(&dialog.window)
        .into_iter()
        .find(|choice| super::tag_dialog::options(choice) == ["Text", "Names", "Split"])
        .unwrap();
    lists[1].select_row(lists[1].row_at_index(0).as_ref());
    assert_eq!(dialog.selected(), None);
    assert_eq!(super::tag_dialog::chosen(&panel), "Names");
    dialog.add(Location::Vorbis, "CREDITS");
    assert!(lists[1].selected_row().is_some());
    super::tag_dialog::choose(&panel, "Split");
    dialog.add(Location::Vorbis, "CREDIT_SPLIT");
    assert!(lists[2].selected_row().is_some());
    assert!(lists[1].selected_row().is_none());
    dialog.save();
    assert_eq!(tags.changed(), ["Artist | Changed"]);
    let dialog = tags.edit("Artist", "Edit Tag");
    let keys = |index: usize| {
        widgets::<gtk::Label>(&widgets::<gtk::ListBox>(&dialog.window)[index])
            .into_iter()
            .map(|label| label.text().to_string())
            .collect::<Vec<_>>()
    };
    assert!(keys(1).contains(&"CREDITS".to_owned()));
    assert!(keys(2).contains(&"CREDIT_SPLIT".to_owned()));
    let reset = dialog.button("Reset _All");
    assert!(reset.is_sensitive() && reset.tooltip_text().is_some());
    reset.emit_clicked();
    assert!(!reset.is_sensitive() && dialog.is_in_list());
    assert!(!keys(1).contains(&"CREDITS".to_owned()));
    assert!(!keys(2).contains(&"CREDIT_SPLIT".to_owned()));
    dialog.choose_format(None);
    dialog.scroll_to_end();
    dialog.save();
    assert_eq!(tags.changed(), [""; 0]);
    let sort = tags.edit("Artist sort", "Edit Tag");
    assert_eq!(widgets::<gtk::ListBox>(&sort.window).len(), 3);
    sort.escape();
    tags.dialog.finish();
}

fn group_selection(tags: &Tags) {
    // The list's Ctrl+A action covers every tag, including those without a column.
    tags.list.emit_by_name::<()>("select-all", &[]);
    assert_eq!(tags.list.selected_rows().len(), tags.rows().len());
    let moves: Vec<_> = tags
        .dialog
        .page::<gtk::Button>()
        .into_iter()
        .filter(|b| matches!(b.label().as_deref(), Some("Move Up" | "Move Down")))
        .collect();
    assert_eq!(moves.len(), 2);
    assert!(moves.iter().all(|button| !button.is_sensitive()));
    assert!(!tags.rows().contains(&"Artist split".to_owned()));
    let links = tags.select("Links & series");
    assert!(widgets::<gtk::CheckButton>(&links)[0].is_active());
    tags.list.emit_by_name::<()>("row-activated", &[&links]);
    wait_for(|| tags.rows().contains(&"Release series".to_owned()));
    assert!(tags.rows().contains(&"Recording website".to_owned()));
    let links = tags.select("Links & series");
    tags.list.emit_by_name::<()>("row-activated", &[&links]);
    wait_for(|| !tags.rows().contains(&"Release series".to_owned()));
    let group = tags.select("ReplayGain");
    assert!(gtk::test_accessible_has_state(
        &group,
        gtk::AccessibleState::Expanded
    ));
    let index = group.index();
    assert!(index >= 0);
    tags.list.emit_by_name::<()>("row-activated", &[&group]);
    assert_eq!(
        group.index(),
        index,
        "activation keeps the row alive until idle"
    );
    wait_for(|| tags.rows().contains(&"Track gain".to_owned()));
    let row = tags.select("Track gain");
    assert!(gtk::test_accessible_has_property(
        &row,
        gtk::AccessibleProperty::Level
    ));
    assert!(gtk::test_accessible_has_state(
        &row,
        gtk::AccessibleState::Checked
    ));
    assert!(moves.iter().all(WidgetExt::is_sensitive));
    let check = widgets::<gtk::CheckButton>(&row).remove(0);
    assert!(!check.is_active(), "ReplayGain starts visible");
    check.set_active(true);
    let group = tags.select("ReplayGain");
    wait_for(|| widgets::<gtk::CheckButton>(&group)[0].is_inconsistent());
    widgets::<gtk::CheckButton>(&group)[0].set_active(true);
    let peak = tags.select("Track peak");
    let first = tags.select("Track gain");
    tags.list.select_row(Some(&peak));
    assert!(press_key(
        &tags.list,
        gdk::Key::space,
        gdk::ModifierType::empty()
    ));
    wait_for(|| {
        [&first, &peak]
            .iter()
            .all(|row| !widgets::<gtk::CheckButton>(*row)[0].is_active())
    });
    assert_eq!(tags.list.selected_rows().len(), 2);
    assert!(press_key(
        &tags.list,
        gdk::Key::space,
        gdk::ModifierType::empty()
    ));
    wait_for(|| widgets::<gtk::CheckButton>(&group)[0].is_active());
    widgets::<gtk::CheckButton>(&group)[0].set_active(false);
    wait_for(|| !widgets::<gtk::CheckButton>(&first)[0].is_active());
}

fn bulk_fields(library: &Library) {
    let tags = Tags::open(library);
    group_selection(&tags);
    let first = tags.select("Track gain");
    let picture = tags.select("Pictures");
    tags.list.select_row(Some(&first));
    assert_eq!(tags.list.selected_rows().len(), 2);
    assert!(!tags.dialog.button("_Edit Tag").is_sensitive());
    assert!(!tags.dialog.button("Re_move Custom Tag").is_sensitive());
    let menu = tags
        .dialog
        .page::<gtk::MenuButton>()
        .into_iter()
        .find(|button| button.label().as_deref() == Some("Set All _Fields"))
        .unwrap();
    menu.popup();
    let popover = menu.popover().unwrap();
    wait_for(|| popover.is_mapped());
    let choice = |name| {
        widgets::<gtk::Button>(&popover)
            .into_iter()
            .find(|button| button.label().as_deref() == Some(name))
            .unwrap()
    };
    let labels: Vec<_> = widgets::<gtk::Button>(&popover)
        .into_iter()
        .filter_map(|button| button.label())
        .collect();
    let choices = [
        "Default",
        "Read only",
        "Read and remove",
        "Remove",
        "Ignore",
    ];
    assert_eq!(labels, choices);
    for name in ["Read only", "Read and remove"] {
        let button = choice(name);
        assert!(!button.is_sensitive());
    }
    assert!(widgets::<gtk::Label>(&popover).iter().any(|label| {
        let reason = label.text();
        reason.contains("Pictures") && reason.contains("Edit Tag")
    }));
    assert!(choice("Remove").activate());
    wait_for(|| tags.changed().len() == 3);
    assert!(picture.is_selected() && first.is_selected());
    for name in ["Pictures", "Track gain"] {
        let dialog = tags.edit(name, "Edit Tag");
        assert!(dialog.uses().iter().all(|usage| *usage == Use::Remove));
        dialog.escape();
    }
    // Several tags can go back to the defaults at once.
    let first = tags.select("Track gain");
    tags.select("Pictures");
    tags.list.select_row(Some(&first));
    menu.popup();
    wait_for(|| popover.is_mapped());
    assert!(choice("Default").activate());
    wait_for(|| tags.changed().is_empty());

    let child = tags.select("Track gain");
    let group = tags.select("ReplayGain");
    tags.list.select_row(Some(&child));
    menu.popup();
    wait_for(|| popover.is_mapped());
    assert!(choice("Remove").activate());
    wait_for(|| tags.changed().len() == 8);
    assert!(group.is_selected() && child.is_selected());
    assert!(tags.changed().contains(&"Album peak | Changed".into()));
    tags.dialog.button("_Reset Page").emit_clicked();
    tags.dialog.finish();
}

fn numbers(library: &Library) -> [String; 2] {
    ["a.flac", "b.flac"].map(|name| text(library, name, NUMBER))
}

/// A group takes one row until expanded. The panels of a tag share its row.
fn collapsed_tags() -> Vec<&'static str> {
    let mut names: Vec<_> = Field::ALL
        .into_iter()
        .filter(|field| field.companion_of().is_none())
        .map(|field| {
            field
                .group()
                .map_or(field.display_name(), tags::TagGroup::display_name)
        })
        .collect();
    names.dedup();
    names
}

/// Read the ISRC from three fields, with a file that shows what each has.
fn choose_fields(library: &Library) {
    assert_eq!(numbers(library), ["", "7"]);
    input::click_row(&library.canvas, row(library, "a.flac"));
    let tags = Tags::open(library);
    assert_eq!(tags.rows(), collapsed_tags());
    assert_eq!(tags.changed(), [""; 0]);
    pictures(&tags);
    subtrack_fields(&tags);
    let dialog = tags.edit("ISRC", "Edit Tag");
    assert!(dialog.name.is_none(), "a standard tag keeps its name");
    let reset = dialog.button("Reset _All");
    assert_eq!(
        dialog.format(),
        None,
        "it has the fields of all kinds of metadata"
    );
    assert!(!reset.is_sensitive(), "the tag is as the app has it");
    let usual = [
        "ID3v2 | TSRC",
        "Vorbis comment | ISRC",
        "MP4 | ----:com.apple.iTunes:ISRC",
        "Windows Media | WM/ISRC",
        "Matroska audio | ISRC",
        "Matroska audio | 30:ISRC",
        "Matroska video | ISRC",
        "Matroska video | 30:ISRC",
        "APEv2 | ISRC",
    ];
    assert_eq!(dialog.rows(), usual);
    wait_for(|| dialog.others().iter().any(|row| row.contains("image/jpeg")));
    assert_eq!(
        dialog.others(),
        [
            "Vorbis comment | ISRCNO | CN-041 | Add",
            "Vorbis comment | ARTIST | Ada | Artist",
            "Vorbis comment | METADATA_BLOCK_PICTURE | Cover Art (Front), image/jpeg, 4 bytes | Pictures"
        ],
        "those that no tag has come first"
    );
    // The list can have those of one file format alone.
    dialog.choose_format(Some(Format::Flac));
    assert_eq!(dialog.rows(), usual[1..2]);
    assert_eq!(dialog.kinds(), ["Vorbis comment"]);

    // A field of the file is added with its button, and others by name.
    dialog.button("Add").emit_clicked();
    wait_for(|| dialog.rows().len() == 2);
    dialog.add(Location::Vorbis, "Isrc code");
    assert!(reset.is_sensitive());
    let rows = [
        "Vorbis comment | ISRC",
        "Vorbis comment | ISRCNO | CN-041",
        "Vorbis comment | ISRC CODE",
    ];
    assert_eq!(dialog.rows(), rows);
    assert_eq!(dialog.selected(), Some(2));
    dialog.add(Location::Vorbis, "coverart");
    assert_eq!(
        dialog.error().unwrap(),
        "METADATA_BLOCK_PICTURE already stores Pictures. Choose Ignore for it in that tag first."
    );
    dialog.key.set_text("");
    wait_for(|| dialog.others().iter().any(|row| row.contains("image/jpeg")));
    assert_eq!(
        dialog.others(),
        [
            "Vorbis comment | ARTIST | Ada | Artist",
            "Vorbis comment | METADATA_BLOCK_PICTURE | Cover Art (Front), image/jpeg, 4 bytes | Pictures"
        ]
    );

    // The order can change, and the default fields can come back.
    dialog.press(gdk::Key::Up, gdk::ModifierType::ALT_MASK);
    assert_eq!(dialog.selected(), Some(1));
    assert_eq!(dialog.rows(), [rows[0], rows[2], rows[1]]);
    dialog.button("Move Down").emit_clicked();
    assert_eq!(dialog.rows(), rows);
    dialog.key.set_text("NOT ADDED YET");
    reset.emit_clicked();
    assert_eq!(dialog.rows(), rows[..1]);
    assert_eq!(dialog.key.text(), "");
    assert!(!reset.is_sensitive());
    let add = |key| dialog.add(Location::Vorbis, key);
    add("isrcno");
    add("ARTIST");
    let taken = "ARTIST already stores Artist. Choose Ignore for it in that tag first.";
    assert_eq!(dialog.error().unwrap(), taken);
    dialog.key.set_text("");
    add("Other");
    dialog.press(gdk::Key::Delete, gdk::ModifierType::empty());
    assert!(dialog.is_in_list());
    assert_eq!(dialog.selected(), Some(1), "the one that took its place");
    add("Isrc code");
    one_list(&dialog);
    dialog.save();

    assert_eq!(tags.changed(), ["ISRC | Changed"]);
    assert_eq!(numbers(library), ["", "7"], "nothing was applied yet");
    tags.dialog.apply();
    assert_eq!(numbers(library), ["CN-041", "7"]);
    assert!(library.state.borrow().is_idle(), "no file is read");
    tags.dialog.finish();
}

/// Fields follow the app until the user chooses what it does with them. The column **Default** always
/// says what that is, and is gray where it does not count.
fn default_fields(library: &Library) {
    let tags = Tags::open(library);
    let dialog = tags.edit("Label", "Edit Tag");
    dialog.choose_format(Some(Format::Flac));
    let [write, read] = [Use::Write, Use::Read].map(Use::title);
    let usual = ["LABEL", "PUBLISHER", "ORGANIZATION"];
    let vorbis = Location::Vorbis;
    assert_eq!(dialog.keys(vorbis), usual);
    assert_eq!(dialog.defaults(), [write, read, read]);
    let chosen = || {
        let choices = dialog.choices().into_iter();
        choices
            .map(|choice| super::tag_dialog::chosen(&choice))
            .collect::<Vec<_>>()
    };
    assert_eq!(chosen(), ["Default"; 3]);
    let options = super::tag_dialog::options(&dialog.choices()[0]);
    let uses = Use::ALL.map(Use::title);
    assert_eq!(options[0], "Default");
    assert_eq!(options[1..], uses);

    // A field that comes with the app stays in the list, and a field of the user has no default.
    let remove = dialog.button("_Remove");
    dialog.select(1);
    assert!(!remove.is_sensitive());
    let about = remove.tooltip_text().unwrap();
    dialog.press(gdk::Key::Delete, gdk::ModifierType::empty());
    assert_eq!(dialog.error().as_deref(), Some(&*about));
    dialog.add(vorbis, "IMPRINT");
    assert_eq!(dialog.selected(), Some(1));
    assert_eq!(dialog.defaults(), [write, "– (gray)", read, read]);
    assert!(remove.is_sensitive());
    remove.emit_clicked();
    assert_eq!(dialog.keys(vorbis), usual);

    // The other fields stay on Default, and so does one that goes back to it, in its old place.
    dialog.set_use(1, Use::Write);
    dialog.set_use(0, Use::Read);
    assert_eq!(dialog.keys(vorbis), ["PUBLISHER", "LABEL", "ORGANIZATION"]);
    let gray = |usage: &str| format!("{usage} (gray)");
    assert_eq!(dialog.defaults(), [gray(read), gray(write), read.into()]);
    assert_eq!(chosen(), [write, read, "Default"]);
    let reset = dialog.button("Reset _All");
    assert!(reset.is_sensitive());
    dialog.set_choice(1, "Default");
    dialog.set_choice(1, "Default");
    assert_eq!(dialog.keys(vorbis), usual);
    assert_eq!(dialog.defaults(), [write, read, read]);
    assert!(!reset.is_sensitive(), "nothing is changed any more");
    dialog.save();
    assert_eq!(tags.changed(), ["ISRC | Changed"]);

    // The user can choose what is the default anyway, which an update does not change then.
    let dialog = tags.edit("Label", "Edit Tag");
    dialog.set_use(0, Use::Write);
    assert_eq!(dialog.defaults()[0], gray(write));
    dialog.save();
    assert_eq!(tags.changed(), ["Label | Changed", "ISRC | Changed"]);
    let label = tags.edit("Label", "Edit Tag");
    label.button("Reset _All").emit_clicked();
    label.save();
    assert_eq!(tags.changed(), ["ISRC | Changed"]);
    values_that_do_not_count(&tags);
    tags.dialog.finish();
}

/// The value of a field that does not count is gray, and its tooltip says why.
fn values_that_do_not_count(tags: &Tags) {
    let dialog = tags.edit("ISRC", "Edit Tag");
    dialog.choose_format(Some(Format::Flac));
    let place = |key: &str| {
        let keys = dialog.keys(Location::Vorbis);
        keys.iter().position(|other| other == key).unwrap()
    };
    let number = place("ISRCNO");
    let unused = |key: &str| dialog.unused(place(key));
    assert_eq!(dialog.rows()[number], "Vorbis comment | ISRCNO | CN-041");
    assert_eq!(unused("ISRCNO"), None);
    dialog.set_use(number, Use::Ignore);
    let gray = "Vorbis comment | ISRCNO | CN-041 (gray)";
    assert_eq!(dialog.rows()[number], gray);
    let reason = "Not used: this field is on Ignore.";
    assert_eq!(unused("ISRCNO").as_deref(), Some(reason));
    dialog.set_use(number, Use::Write);
    assert_eq!(unused("ISRCNO"), None);
    dialog.escape();
}

/// Pictures have their own mapping, and can be written although they are data.
fn pictures(tags: &Tags) {
    let dialog = tags.edit("Pictures", "Edit Tag");
    dialog.choose_format(Some(Format::Flac));
    wait_for(|| dialog.rows()[0].contains("image/jpeg"));
    assert_eq!(
        dialog.rows()[0],
        "Vorbis comment | METADATA_BLOCK_PICTURE | Cover Art (Front), image/jpeg, 4 bytes"
    );
    // Finding a sample needs only the index. The dialog then reads the actual picture.
    let found = dialog.find_sample(0);
    assert_eq!(found, ["a.flac", "1 of 1 with METADATA_BLOCK_PICTURE"]);
    wait_for(|| dialog.rows()[0].contains("image/jpeg"));
    assert_eq!(dialog.uses()[0], Use::Write);
    let others_stay = || {
        let labels = widgets::<gtk::Label>(&dialog.window).into_iter();
        let mut texts = labels.map(|label| label.text());
        texts.any(|text| text.contains("It leaves all others as they are."))
    };
    assert!(others_stay());
    for usage in [Use::Remove, Use::Ignore, Use::Write] {
        dialog.set_use(0, usage);
        assert_eq!(dialog.uses()[0], usage);
        assert_eq!(others_stay(), usage == Use::Write);
    }
    dialog.escape();
}

/// The fields of all kinds of metadata are in one order, in which each can go anywhere.
fn one_list(dialog: &TagDialog) {
    dialog.choose_format(None);
    let places = || {
        let rows = dialog.rows().into_iter();
        let place = |row: String| row.split(" | ").take(2).collect::<Vec<_>>().join(" ");
        rows.map(place).collect::<Vec<_>>()
    };
    let before = places();
    let vorbis = ["ISRC", "ISRCNO", "ISRC CODE"].map(|key| format!("Vorbis comment {key}"));
    assert_eq!(before[1..4], vorbis);
    dialog.select(0);
    for _ in 0..2 {
        dialog.button("Move Down").emit_clicked();
    }
    assert_eq!(places()[..3], [&*vorbis[0], &*vorbis[1], "ID3v2 TSRC"]);
    // Those of another format do not show, and stay where they are.
    dialog.choose_format(Some(Format::Flac));
    dialog.select(1);
    dialog.press(gdk::Key::Up, gdk::ModifierType::ALT_MASK);
    dialog.choose_format(None);
    assert_eq!(places()[..3], [&*vorbis[1], &*vorbis[0], "ID3v2 TSRC"]);
    dialog.select(0);
    dialog.button("Move Down").emit_clicked();
    dialog.select(2);
    for _ in 0..2 {
        dialog.button("Move Up").emit_clicked();
    }
    assert_eq!(places(), before);
}

/// Add, rename and remove custom tags before anything is applied. The **Search** page has those
/// there are.
fn custom_tags(library: &Library) {
    let tags = Tags::open(library);
    tags.add("Shelf");
    tags.add("Other");
    let shelf = tags.edit("Shelf", "Edit Custom Tag");
    let reset = button(shelf.window.upcast_ref(), "Reset _All");
    assert!(reset.is_none(), "a custom tag has no defaults");
    shelf.name.as_ref().unwrap().set_text("other");
    assert_eq!(shelf.refused(), "Another tag is already named other.");
    shelf.name.as_ref().unwrap().set_text("Shelf mark");
    assert_eq!(shelf.keys(Location::Vorbis), ["SHELF"]);
    shelf.save();
    tags.dialog.choose("Search");
    tags.dialog.check("Other").set_active(true);
    tags.dialog.check("Shelf mark").set_active(true);
    tags.dialog.choose("Tag Mapping");
    let custom = ["Shelf mark | Custom tag", "Other | Custom tag"];
    assert_eq!(tags.changed()[1..], custom);
    tags.select("Title");
    let remove = tags.dialog.button("Re_move Custom Tag");
    assert!(!remove.is_sensitive());
    tags.remove("Other");
    assert_eq!(
        usize::try_from(tags.list.selected_rows()[0].index()).unwrap(),
        tags.rows().len() - 1
    );
    assert_eq!(tags.changed()[1..], custom[..1]);
    tags.dialog.choose("Search");
    let labels = tags.dialog.page::<gtk::CheckButton>();
    let last = labels.iter().rev().nth(1).unwrap();
    assert_eq!(widgets::<gtk::Label>(last)[0].text(), "Shelf mark");
    assert!(last.is_active(), "it is still the same tag");
    assert_eq!(library.canvas.read_grid(Grid::fields), list_fields(0));
    put_in_order(&tags);
    tags.dialog.finish();
    let order = library.custom_tags.current().order()[..2].to_vec();
    assert_eq!(
        library.custom_tags.current().display_name(order[0]),
        "Shelf mark"
    );
    assert_eq!(order[1], Field::Artist);
    library.canvas.read_grid(|grid| {
        assert_eq!(grid.fields(), list_fields(1));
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
    assert!(
        shelf
            .keys
            .contains(&NativeKey::new(Location::Vorbis, "SHELF"))
    );
}

/// Move the custom tag to the top and the title down on the page **Tags**. The other pages have the
/// same order.
fn put_in_order(tags: &Tags) {
    tags.dialog.choose("Tags");
    let list = tags.dialog.page::<gtk::ListBox>().remove(0);
    let first = |list, count| rows(list).into_iter().take(count).collect::<Vec<_>>();
    let usual = Custom::default();
    assert_eq!(
        rows(&list).len(),
        usual
            .columns()
            .filter(|field| field.group().is_none())
            .count()
            + 3,
        "it has the new tag, ReplayGain and MusicBrainz"
    );
    let group = select(&list, "MusicBrainz");
    list.emit_by_name::<()>("row-activated", &[&group]);
    wait_for(|| rows(&list).contains(&"Work ID".to_owned()));
    let expanded = rows(&list);
    assert!(expanded.contains(&"Work ID".to_owned()));
    assert!(expanded.contains(&"Artist ID".to_owned()));
    select(&list, "Shelf mark");
    while list.selected_row().unwrap().index() > 0 {
        let before = list.selected_row().unwrap().index();
        let moved = press_key(&list, gdk::Key::Up, gdk::ModifierType::ALT_MASK);
        assert!(moved);
        wait_for(|| list.selected_row().unwrap().index() < before);
    }
    select(&list, "Title");
    // The page about the Navigation panel has such buttons too.
    let mut buttons = tags.dialog.page::<gtk::Button>().into_iter();
    let down = buttons.find(|button| button.label().is_some_and(|label| label == "Move Down"));
    down.unwrap().emit_clicked();
    let order = ["Shelf mark | Custom tag", "Artist", "Title", "Album"];
    wait_for(|| first(&list, 4) == order);
    assert_eq!(first(&tags.list, 4), order);
    tags.dialog.choose("Search");
    let checks = tags.dialog.page::<gtk::CheckButton>();
    let names = checks.iter().map(widgets::<gtk::Label>);
    let names: Vec<_> = names.map(|labels| labels[0].text()).collect();
    assert_eq!(names[2..5], ["Shelf mark", "Artist", "Title"]);
    assert!(!names.iter().any(|name| name == "Pictures"));
    assert!(checks[2].is_active() && checks[3].is_active());
}

/// **Reset Page** puts the tags in the usual order on one page, and gives the standard ones their own
/// fields again on the other. Neither does what the other does, and the custom tag stays.
fn reset(library: &Library) {
    let tags = Tags::open(library);
    let changed = ["Shelf mark | Custom tag", "ISRC | Changed"];
    assert_eq!(tags.changed(), changed);
    let reset = tags.dialog.button("_Reset Page");
    reset.emit_clicked();
    assert_eq!(tags.changed(), changed[..1]);
    assert_eq!(tags.rows()[0], changed[0], "the order stays");
    tags.dialog.button("_Cancel").emit_clicked();
    wait_for(|| !tags.dialog.window.is_visible());

    let tags = Tags::open(library);
    let reset = tags.dialog.button("_Reset Page");
    tags.dialog.choose("Tags");
    let list = tags.dialog.page::<gtk::ListBox>().remove(0);
    assert_eq!(rows(&list)[0], changed[0]);
    reset.emit_clicked();
    assert_eq!(rows(&list)[0], "Title");
    let reordered = [changed[1], changed[0]];
    assert_eq!(tags.changed(), reordered, "the fields stay");
    assert_eq!(tags.rows()[0], "Title");
    tags.dialog.choose("Tag Mapping");
    reset.emit_clicked();
    assert_eq!(tags.changed(), changed[..1]);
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
    tags.remove("Elsewhere");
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

/// What a FLAC file has in each field of the ISRC.
fn stored(path: &Path) -> [String; 3] {
    let tags = tags::read(path, &Custom::default()).unwrap().tags;
    let (_, items) = tags.get(Location::Vorbis).unwrap();
    ["ISRC", "ISRCNO", "ISRC CODE"].map(|key| items.get(key).join("; "))
}

/// Open the tag editor on all `files` in view.
pub(super) fn open_editor(library: &Library, files: u32) -> (gtk::Window, View) {
    library
        .canvas
        .activate_action("grid.select-all", None)
        .unwrap();
    wait_for(|| enabled(library, "edit-tags"));
    activate(library, "edit-tags");
    let noun = if files == 1 { "File" } else { "Files" };
    let (window, view) = editor_dialog(&format!("Edit Tags of {files} {noun}"));
    assert_colored(&window, Panel::Files);
    wait_for(|| view.frame.status.text().is_empty());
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
    for key in ["ISRCNO", "ISRC CODE"] {
        let key = NativeKey::new(Location::Vorbis, key);
        chosen.add_key(Field::Isrc, &key).unwrap();
    }
    library.custom_tags.replace(&chosen).unwrap();
    let files = ["a.flac", "b.flac"].map(|name| music.join(name));
    let before = files.each_ref().map(|path| stored(path));
    assert_eq!(before, [["", "CN-041", ""], ["7", "", "CN 7"]]);

    // So does one of another tag, with the value that shows.
    let (window, _) = edit(library, 2, Column::Tag(Field::Album), "Same");
    wait_for(|| !window.is_visible());
    let shown = ["CN-041", "7"].map(|shown| [shown; 3]);
    assert_eq!(files.each_ref().map(|path| stored(path)), shown);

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
    chosen.choose(Field::Isrc, None);
    library.custom_tags.replace(&chosen).unwrap();
}

/// A field that is only read gives a tag its value until an edit, which leaves it alone.
fn read_only_fields(library: &Library, music: &Path) {
    let vorbis = Location::Vorbis;
    let mut other = library.custom_tags.current();
    other.choose(Field::Isrc, Some(vec![NativeKey::new(vorbis, "ISRCNO")]));
    library.custom_tags.replace(&other).unwrap();
    let edit = |text: &str| {
        let (window, _) = edit(library, 2, NUMBER, text);
        wait_for(|| !window.is_visible());
        wait_for(|| numbers(library) == [text; 2]);
        stored(&music.join("a.flac"))
    };
    assert_eq!(edit("CN-5"), ["", "CN-5", ""]);

    let tags = Tags::open(library);
    let dialog = tags.edit("ISRC", "Edit Tag");
    dialog.choose_format(Some(Format::Flac));
    assert_eq!(dialog.keys(vorbis), ["ISRC", "ISRCNO"]);
    assert_eq!(dialog.uses(), [Use::Ignore, Use::Write]);
    dialog.set_use(0, Use::Write);
    dialog.add(vorbis, "ISRC CODE");
    assert_eq!(dialog.uses(), [Use::Write; 3]);
    dialog.select(1);
    dialog.set_use(1, Use::Read);
    let keys = ["ISRC", "ISRC CODE", "ISRCNO"];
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
    assert_eq!(only, "ISRC", "that it is empty");
    // Without any field, the files have no say at all.
    let mut none = library.custom_tags.current();
    none.choose(Field::Isrc, Some(Vec::new()));
    library.custom_tags.replace(&none).unwrap();
    assert_eq!(edit("CN-7"), ["", "CN-5", ""]);
    assert_eq!(text(library, "a.flac", Column::Kept), "ISRC");
    none.choose(Field::Isrc, None);
    library.custom_tags.replace(&none).unwrap();
}

/// The context menu of a field goes through the files with a value in it.
fn samples_of_a_field(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    write(&music.join("a.flac"), &[("LABEL", "One")]);
    write(&music.join("b.flac"), &[("PUBLISHER", "Two")]);
    write(&music.join("c.flac"), &[("LABEL", "Three")]);
    let ogg = music.join("d.ogg");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.ogg");
    fs::copy(fixture, &ogg).unwrap();
    let edit = Fields::from([(Field::Label, vec!["Four".to_owned()])]);
    tags::write(&ogg, &edit, &Custom::default()).unwrap();
    let (window, library) = build(app, &paths(dir.path()), Some(music));
    window.present();
    wait_for_library(&library, 4, 0);

    let tags = Tags::open(&library);
    let dialog = tags.edit("Label", "Edit Tag");
    let row = |place: &str| {
        let rows = dialog.rows();
        let row = rows.iter().position(|row| row.starts_with(place));
        i32::try_from(row.unwrap()).unwrap()
    };
    let label = row("Vorbis comment | LABEL");
    assert_eq!(dialog.sample(), ["a.flac", ""]);
    // The next one, and after the last the first again.
    for (name, place, value) in [
        ("c.flac", "2 of 3", "Three"),
        ("d.ogg", "3 of 3", "Four"),
        ("a.flac", "1 of 3", "One"),
    ] {
        let place = format!("{place} with LABEL");
        assert_eq!(dialog.find_sample(label), [name, &place]);
        assert_eq!(
            dialog.rows()[usize::try_from(label).unwrap()],
            format!("Vorbis comment | LABEL | {value}")
        );
        assert_eq!(dialog.selected(), Some(label));
        assert!(dialog.is_in_list(), "the menu can open again from there");
    }
    // Only this field counts, not the others of the tag.
    let found = dialog.find_sample(row("Vorbis comment | PUBLISHER"));
    assert_eq!(found, ["b.flac", "1 of 1 with PUBLISHER"]);
    let found = dialog.find_sample(row("ID3v2 | TPUB"));
    assert_eq!(found, ["b.flac", "No file in the library has TPUB (ID3v2)"]);

    // A file format limits the search.
    dialog.choose_format(Some(Format::Flac));
    assert_eq!(dialog.sample(), ["a.flac", ""]);
    let found = dialog.find_sample(row("Vorbis comment | LABEL"));
    assert_eq!(found, ["c.flac", "2 of 2 with LABEL"]);
    dialog.choose_format(Some(Format::Opus));
    let found = dialog.find_sample(row("Vorbis comment | LABEL"));
    let none = "No file of this format in the library has LABEL (Vorbis comment)";
    assert_eq!(found, ["No such file in the library", none]);
    dialog.escape();
    tags.dialog.finish();
    window.close();
    wait_for(|| !window.is_visible());
}

/// The other fields of the sample are individual owners even when a tag has the rest.
fn owner_fields(app: &gtk::Application) {
    use lofty::{
        config::WriteOptions,
        id3::v2::{Frame, Id3v2Tag, PrivateFrame},
        tag::TagExt,
    };
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let path = music.join("Example.mp3");
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.mp3"),
        &path,
    )
    .unwrap();
    let mut tag = Id3v2Tag::new();
    for (owner, bytes) in [
        ("PeakValue", 32767_u32.to_le_bytes().to_vec()),
        ("Raw", vec![0; 1308]),
        ("WM/Provider", b"A\0M\0G\0".to_vec()),
        ("WM/WMCollectionGroupID", (1_u8..=16).collect()),
    ] {
        tag.insert(PrivateFrame::new(owner, bytes).into());
    }
    tag.save_to_path(&path, WriteOptions::new()).unwrap();
    let other = music.join("Other.mp3");
    fs::copy(&path, &other).unwrap();
    tag.retain(|frame| matches!(frame, Frame::Private(frame) if frame.owner == "PeakValue"));
    tag.save_to_path(&other, WriteOptions::new()).unwrap();
    let (window, library) = build(app, &paths(dir.path()), Some(music));
    window.present();
    wait_for_library(&library, 2, 0);
    let tags = Tags::open(&library);
    let dialog = tags.edit("Private frames", "Edit Tag");
    assert_eq!(dialog.rows(), ["ID3v2 | PRIV (any other) | 4 others"]);
    assert_eq!(dialog.uses(), [Use::Ignore]);
    assert_eq!(dialog.others()[0], "ID3v2 | PRIV:PeakValue | 32767 | Add");
    dialog.button("Add").emit_clicked();
    wait_for(|| dialog.rows().len() == 2);
    assert_eq!(dialog.uses(), [Use::Ignore; 2]);
    assert_eq!(dialog.rows()[1], "ID3v2 | PRIV (any other) | 3 others");
    let found = dialog.find_sample(1);
    assert_eq!(found, ["Example.mp3", "1 of 1 with PRIV (any other)"]);
    let found = dialog.find_sample(0);
    assert_eq!(found, ["Other.mp3", "2 of 2 with PRIV:PeakValue"]);
    assert_eq!(dialog.rows()[1], "ID3v2 | PRIV (any other)");
    let found = dialog.find_sample(0);
    assert_eq!(found, ["Example.mp3", "1 of 2 with PRIV:PeakValue"]);
    dialog.select(1);
    dialog.button("Move Up").emit_clicked();
    assert_eq!(dialog.selected(), Some(1));
    assert_eq!(
        dialog.others()[0],
        "ID3v2 | PRIV:Raw | Binary data, 1,308 bytes | Add"
    );
    dialog.button("Add").emit_clicked();
    wait_for(|| dialog.rows().len() == 3);
    assert_eq!(dialog.uses(), [Use::Ignore; 3]);
    let choices = dialog.choices();
    let options = |index: usize| super::tag_dialog::options(&choices[index]);
    assert_eq!(options(0), ["Remove", "Ignore"]);
    assert_eq!(options(1), options(0));
    assert_eq!(options(2), ["Default", "Remove", "Ignore"]);
    dialog.save();
    assert_clear_of_bars(&tags.list);
    tags.add("Level");
    let dialog = tags.edit("Level", "Edit Custom Tag");
    dialog.choose_format(Some(Format::Mp3));
    assert!(
        dialog
            .others()
            .iter()
            .any(|row| row.ends_with("32767 | Private frames"))
    );
    dialog.add(Location::Id3, "POPM:");
    assert!(
        dialog
            .keys(Location::Id3)
            .iter()
            .any(|name| name == "POPM (no owner)")
    );
    assert_eq!(dialog.uses().last(), Some(&Use::Read));
    let lists = widgets::<gtk::ListBox>(&dialog.window);
    let rows: Vec<_> = lists
        .iter()
        .flat_map(|list| (0..).map_while(|i| list.row_at_index(i)))
        .collect();
    wait_for(|| rows.iter().all(|row| row.height() > 0));
    let heights: Vec<_> = rows.iter().map(WidgetExt::height).collect();
    assert!(heights.iter().all(|h| *h == heights[0]), "{heights:?}");
    assert!(
        rows.iter()
            .all(|row| row.child().unwrap().margin_start() == 4)
    );
    dialog.escape();
    tags.dialog.finish();
    window.close();
    wait_for(|| !window.is_visible());
}

/// An added field has all the choices for subtracks and says which formats the app can read.
fn subtrack_fields(tags: &Tags) {
    let dialog = tags.edit("Subtracks", "Edit Tag");
    dialog.choose_format(Some(Format::Flac));
    let formats = || {
        let labels = widgets::<gtk::Label>(&dialog.window).into_iter();
        labels.filter(WidgetExt::is_visible).any(|label| {
            label.text().contains("XML lists") && label.label().contains("/issues/new")
        })
    };
    assert!(!formats());
    dialog.add(Location::Vorbis, "TRACK_LIST");
    assert!(formats());
    let index = usize::try_from(dialog.selected().unwrap()).unwrap();
    assert_eq!(dialog.uses()[index], Use::Read);
    let options = super::tag_dialog::options(&dialog.choices()[index]);
    assert_eq!(options, Use::ALL.map(Use::title)[1..]);
    dialog.escape();
}
