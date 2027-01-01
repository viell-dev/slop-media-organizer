//! The Subtrack Editor and **Remove Subtracks**.

use std::{
    fs,
    path::Path,
    pin::pin,
    rc::Rc,
    task::{Context, Waker},
};

use gtk::{gdk, glib, prelude::*};
use media_organizer::{
    grid::{CellId, FieldId, Grid, Position, RecordId, Select},
    subtracks,
    tags::{self, Custom, CustomId, CustomTag, Field, Fields, Location, Use},
};

use super::{
    Library, build, button, enabled, input, opened, paths, respond, row, wait_for, widgets,
};
use crate::ui::{library::subtracks::SubtrackEditor, session};

const START: FieldId = FieldId(0);
const TITLE: FieldId = FieldId(3);
const ARTIST: FieldId = FieldId(4);

/// The commands for subtracks in the menu of a file, which is selected then.
fn menu(library: &Library, name: &str) -> Vec<String> {
    let menu = input::right_click_row(&library.canvas, row(library, name));
    let rows = menu.menu_model().unwrap().item_link(0, "section").unwrap();
    let label = |item| rows.item_attribute_value(item, "label", None);
    let labels = (0..rows.n_items()).filter_map(label);
    let labels = labels.filter_map(|label| label.get::<String>());
    let commands = ["Edit Subtracks", "Remove Subtracks"];
    let labels = labels.filter(|label| commands.contains(&label.as_str()));
    menu.popdown();
    labels.collect()
}

/// Open the editor on a file, once it has been read.
pub(super) fn open(library: &Rc<Library>, name: &str) -> Rc<SubtrackEditor> {
    menu(library, name);
    wait_for(|| enabled(library, "edit-subtracks"));
    let editor = library.open_subtracks().unwrap();
    // Clicks go to parts of the width.
    wait_for(|| !editor.strip.songs().is_empty() && editor.strip.width() > 0);
    editor
}

fn save(library: &Library, editor: &Rc<SubtrackEditor>) {
    let window = editor.window.upgrade().unwrap();
    editor.save.activate(None);
    wait_for(|| editor.is_saving() || !window.is_visible());
    if editor.is_saving() {
        // The window only hears of the end in the main loop, so this is while the file is saved.
        let before = editor.strip.songs();
        if editor.offers("undo") {
            editor.run("undo");
        }
        assert_eq!(editor.strip.songs(), before);
        let mut second = pin!(Rc::clone(editor).save());
        let mut context = Context::from_waker(Waker::noop());
        assert!(second.as_mut().poll(&mut context).is_ready());
    }
    wait_for(|| !window.is_visible());
    wait_for(|| library.state.borrow().is_idle() && enabled(library, "edit-tags"));
}

fn type_in(editor: &SubtrackEditor, song: u32, field: FieldId, text: &str) {
    let record = RecordId(song);
    editor
        .canvas
        .with_grid(|grid| grid.edit(CellId { record, field }, text));
}

/// What a column of the table shows.
fn column(editor: &SubtrackEditor, field: FieldId) -> Vec<String> {
    editor.canvas.read_grid(|grid| {
        let records = (0..grid.rows()).map(|row| grid.record_at(row).unwrap());
        let texts = records.map(|record| grid.value(CellId { record, field }).into_owned());
        texts.collect()
    })
}

/// The titles of the songs that the library has within a file.
fn songs(library: &Library, name: &str) -> Vec<String> {
    let state = library.state.borrow();
    let mut files = state.entries.iter();
    let file = files.find(|entry| entry.path.file_name().unwrap() == name);
    let songs = file.unwrap().songs(&Custom::default()).into_iter();
    let custom = Custom::default();
    songs
        .map(|song| song.values(Field::Title, &custom).join("/"))
        .collect()
}

/// When the songs start that are listed in the tags of a file.
fn in_tags(path: &Path) -> Vec<f64> {
    let data = tags::read(path, &Custom::default()).unwrap();
    let songs = subtracks::list(data.in_file(), None, data.properties.duration());
    let starts = songs.iter().map(|song| song.part.start.as_secs_f64());
    starts.collect()
}

/// Mark the songs of a recording while it plays, and save them in its tags.
fn marks_what_is_heard(library: &Rc<Library>, music: &Path) {
    assert_eq!(menu(library, "a.flac"), ["Edit Subtracks"]);
    let editor = open(library, "a.flac");
    assert_eq!(editor.strip.songs(), ["0 "]);
    assert_eq!(editor.note.text(), "Split the file to give it subtracks.");
    let checked = || [0, 1].map(|place| editor.places[place].is_active());
    assert_eq!(checked(), [true, false]);
    assert!(!editor.save.is_enabled() && !editor.offers("split") && !editor.offers("join"));
    // One song has no place for a title of its own.
    type_in(&editor, 0, TITLE, "Tidewater");
    wait_for(|| editor.strip.songs() == ["0 Tidewater"]);
    assert!(!editor.save.is_enabled());
    editor.run("undo");

    editor.run("play");
    wait_for(|| editor.offers("split"));
    editor.run("pause");
    let player = &library.player;
    let path = music.join("a.flac");
    let paused = |at: u64| {
        let place = player.place_in(&path);
        place.is_some_and(|(place, paused)| paused && place.as_secs() == at)
    };
    wait_for(|| player.place_in(&path).is_some_and(|(_, paused)| paused));
    // A click goes there, and the player stays paused.
    editor.strip.press(0.5, 1);
    wait_for(|| paused(30));
    editor.run("split");
    wait_for(|| editor.strip.songs() == ["0 ", "30 "]);
    assert_eq!(editor.strip.selected(), Some(1));
    editor.strip.press(0.75, 1);
    wait_for(|| paused(45));
    let window = editor.window.upgrade().unwrap();
    editor.run("split");
    type_in(&editor, 0, TITLE, "Tidewater");
    type_in(&editor, 2, TITLE, "Encore");
    type_in(&editor, 2, ARTIST, "Milo Reyes");
    wait_for(|| editor.strip.songs() == ["0 Tidewater", "30 ", "45 Encore"]);
    assert_eq!(
        column(&editor, ARTIST),
        ["Nora Vale", "Nora Vale", "Milo Reyes"]
    );
    assert_eq!(
        session::held(),
        ["The subtracks have changes that are not saved"]
    );

    // The commands of the table undo what was done in any way.
    let run = |name| editor.canvas.activate_action(name, None).unwrap();
    run("grid.undo");
    wait_for(|| editor.strip.songs() == ["0 ", "30 ", "45 "]);
    run("grid.undo");
    wait_for(|| editor.strip.songs() == ["0 ", "30 "]);
    run("grid.redo");
    editor.run("redo");
    wait_for(|| editor.strip.songs() == ["0 Tidewater", "30 ", "45 Encore"]);

    editor.strip.drag(0.5, 0.25);
    assert_eq!(editor.strip.songs(), ["0 Tidewater", "15 ", "45 Encore"]);
    assert_eq!(
        column(&editor, FieldId(1)),
        ["0:15.000", "0:45.000", "1:00.000"]
    );
    // It stops at the next border.
    editor.strip.drag(0.25, 0.9);
    assert_eq!(editor.strip.songs(), ["0 Tidewater", "44 ", "45 Encore"]);
    editor.run("undo");
    editor.run("join");
    assert_eq!(editor.strip.songs(), ["0 Tidewater", "45 Encore"]);

    window.close();
    respond("Cancel");
    assert!(window.is_visible());
    save(library, &editor);
    assert_eq!(session::held(), [""; 0]);
    wait_for(|| songs(library, "a.flac") == ["Tidewater", "Encore"]);
    let starts = in_tags(&path);
    assert!(
        starts.len() == 2 && (45.0..45.1).contains(&starts[1]),
        "{starts:?}"
    );
    assert!(!path.with_extension("cue").exists());
}

/// Move the list of a recording beside it, and take it away again.
fn moves_and_removes(library: &Rc<Library>, music: &Path) {
    let path = music.join("a.flac");
    let sheet = path.with_extension("cue");
    // Without a change, it only closes.
    let before = fs::read(&path).unwrap();
    let editor = open(library, "a.flac");
    save(library, &editor);
    assert_eq!(fs::read(&path).unwrap(), before);
    let editor = open(library, "a.flac");
    editor.places[1].set_active(true);
    assert!(editor.save.is_enabled());
    editor.places[0].set_active(false);
    assert!(
        editor
            .note
            .text()
            .ends_with("The list in CUESHEET is removed.")
    );
    editor.places[1].set_active(false);
    assert_eq!(
        editor.note.text(),
        "Choose where to save the subtracks. The list in CUESHEET is removed."
    );
    assert!(!editor.save.is_enabled());
    editor.places[1].set_active(true);
    type_in(&editor, 1, TITLE, "The \"Encore\"");
    save(library, &editor);
    assert_eq!(in_tags(&path).len(), 0);
    let text = fs::read_to_string(&sheet).unwrap();
    assert!(
        text.contains("TITLE \"The 'Encore'\"\r\n    PERFORMER \"Milo Reyes\""),
        "{text}"
    );
    // The library has the marks that a sheet has no place for, and the editor shows them.
    wait_for(|| songs(library, "a.flac") == ["Tidewater", "The \"Encore\""]);
    let editor = open(library, "a.flac");
    assert_eq!(column(&editor, TITLE), ["Tidewater", "The \"Encore\""]);
    write_in(&editor, 1, TITLE, "Encore");
    save(library, &editor);
    wait_for(|| songs(library, "a.flac") == ["Tidewater", "Encore"]);

    let items = ["Edit Subtracks", "Remove Subtracks"];
    assert_eq!(menu(library, "a.flac"), items);
    wait_for(|| enabled(library, "remove-subtracks"));
    super::activate(library, "remove-subtracks");
    // Closed before the file is read, it says nothing more.
    let all = gtk::Window::list_toplevels().into_iter();
    let mut all = all.filter_map(|window| window.downcast::<gtk::Window>().ok());
    let early = all.find(|window| {
        window
            .title()
            .is_some_and(|title| title == "Remove Subtracks")
    });
    let early = early.unwrap();
    assert!(!early.emit_by_name::<bool>("close-request", &[]));
    early.destroy();
    wait_for(|| enabled(library, "remove-subtracks"));
    super::activate(library, "remove-subtracks");
    let question = opened("Remove Subtracks");
    let says = |text: &str| {
        let labels = widgets::<gtk::Label>(&question);
        labels.iter().any(|label| label.text() == text)
    };
    wait_for(|| says("Remove the subtracks of “a.flac”?"));
    let note = "“a.cue” gets the name “a.cue.bak”.\nThe sound stays as it is.";
    assert!(says(note));
    button(question.upcast_ref(), "_Remove")
        .unwrap()
        .emit_clicked();
    wait_for(|| !question.is_visible());
    wait_for(|| songs(library, "a.flac").is_empty() && enabled(library, "edit-tags"));
    // Keep the window alive past the delay for showing it while files are still being read.
    let closed = std::time::Instant::now();
    wait_for(|| closed.elapsed().as_millis() >= 400);
    assert!(!question.is_visible(), "Remove Subtracks opened again");
    assert!(!sheet.exists() && sheet.with_extension("cue.bak").exists());
    assert_eq!(menu(library, "a.flac"), items[..1]);
}

/// Take the songs of a sheet from somewhere else, and close without saving them.
fn takes_a_sheet(library: &Rc<Library>, music: &Path) {
    library.settings.borrow_mut().subtracks_beside = true;
    let editor = open(library, "a.flac");
    assert!(!editor.places[0].is_active() && editor.places[1].is_active());
    let context = glib::MainContext::default();
    let take = |name: &str| {
        let (editor, path) = (Rc::clone(&editor), music.join(name));
        context.spawn_local(async move { editor.take_sheet(path).await });
    };
    take("a.cue.bak");
    wait_for(|| editor.strip.songs() == ["0 Tidewater", "45 Encore"]);
    assert_eq!(column(&editor, ARTIST), ["Nora Vale", "Milo Reyes"]);
    take("long.txt");
    respond("Close");
    assert_eq!(editor.strip.songs().len(), 2);
    type_in(&editor, 1, START, "2:00");
    wait_for(|| editor.message.text().contains("before the end"));
    assert_eq!(column(&editor, START)[1], "0:45.000");
    type_in(&editor, 1, START, "1:23:456");
    wait_for(|| editor.message.text() == "Type a time such as 5:12.480");
    assert_eq!(column(&editor, START)[1], "0:45.000");
    // A save does not go on without what was typed last.
    write_in(&editor, 1, START, "9:00");
    editor.save.activate(None);
    wait_for(|| editor.message.text().contains("before the end"));
    let window = editor.window.upgrade().unwrap();
    assert!(window.is_visible() && editor.save.is_enabled());
    // That is so too if a click on the button takes the focus from the cell before.
    editor.canvas.grab_focus();
    type_in(&editor, 1, START, "0:30");
    wait_for(|| editor.strip.songs() == ["0 Tidewater", "30 Encore"]);
    write_in(&editor, 1, START, "9:00");
    editor.places[1].grab_focus();
    editor.canvas.commit_edit();
    wait_for(|| editor.message.text().contains("before the end"));
    let saves = || {
        editor.save.activate(None);
        glib::MainContext::default().iteration(false);
        editor.is_saving()
    };
    assert!(!saves());
    editor.run("undo");
    wait_for(|| editor.strip.songs() == ["0 Tidewater", "45 Encore"]);

    // Nothing is there before the first song, which can be heard all the same.
    take("gap.cue");
    wait_for(|| editor.strip.songs() == ["20 One", "40 Two"]);
    editor.strip.press(0.1, 2);
    let place = || library.player.place_in(&music.join("a.flac"));
    wait_for(|| place().is_some_and(|(place, _)| (6..12).contains(&place.as_secs())));
    library.player.stop();

    // What is typed into an open cell counts once the session ends.
    editor.run("undo");
    editor.run("undo");
    wait_for(|| editor.strip.songs() == ["0 "] && session::held().is_empty());
    write_in(&editor, 0, TITLE, "Tidewater");
    assert_eq!(session::held(), [""; 0]);
    let app = window.application().unwrap();
    app.emit_by_name::<()>("query-end", &[]);
    assert_eq!(
        session::held(),
        ["The subtracks have changes that are not saved"]
    );
    window.close();
    respond("Discard Changes");
    wait_for(|| !window.is_visible() && enabled(library, "edit-tags"));
    assert_eq!(session::held(), [""; 0]);
    library.settings.borrow_mut().subtracks_beside = false;
}

/// Escape ends a selection in the table first, and closes the window after that, which asks if
/// there are changes.
fn closes_with_escape(library: &Rc<Library>, long: &str) {
    let escape = |editor: &SubtrackEditor, window: &gtk::Window| {
        let handled = input::press(&editor.canvas, gdk::Key::Escape, gdk::ModifierType::empty());
        if !handled {
            input::escape(window);
        }
    };
    let editor = open(library, long);
    let window = editor.window.upgrade().unwrap();
    input::press(
        &editor.canvas,
        gdk::Key::Down,
        gdk::ModifierType::SHIFT_MASK,
    );
    escape(&editor, &window);
    assert!(window.is_visible());
    assert!(editor.canvas.read_grid(Grid::selects_one_cell));
    escape(&editor, &window);
    wait_for(|| !window.is_visible() && enabled(library, "edit-tags"));

    let before = songs(library, long);
    let editor = open(library, long);
    let window = editor.window.upgrade().unwrap();
    type_in(&editor, 1, TITLE, "Encore");
    escape(&editor, &window);
    respond("Discard Changes");
    wait_for(|| !window.is_visible() && enabled(library, "edit-tags"));
    assert_eq!(songs(library, long), before);
}

/// Try a save again that could only do one half.
fn saves_the_other_half(library: &Rc<Library>, long: &str) {
    let editor = open(library, long);
    let window = editor.window.upgrade().unwrap();
    editor.places[0].set_active(true);
    editor.places[1].set_active(false);
    type_in(&editor, 1, TITLE, "The \"Encore\"");
    editor.save.activate(None);
    respond("Close");
    wait_for(|| editor.save.is_enabled() && !editor.is_saving());
    assert!(window.is_visible());
    assert_eq!(column(&editor, TITLE), ["One", "The \"Encore\""]);
    // Nothing is to do for the sheet if that can stay.
    editor.places[1].set_active(true);
    save(library, &editor);
    wait_for(|| songs(library, long) == ["One", "The \"Encore\""]);
}

/// A save changes both lists or none of them, and makes them the same if they differ.
fn keeps_both_lists_the_same(library: &Rc<Library>, recording: &Path) {
    let sheet = recording.with_extension("cue");
    let titles = || {
        let data = tags::read(recording, &Custom::default()).unwrap();
        let songs = subtracks::list(data.in_file(), None, data.properties.duration());
        let titles = songs.iter().map(|song| song.own(Field::Title).concat());
        titles.collect::<Vec<_>>()
    };
    let name = recording.file_name().unwrap().to_str().unwrap();
    let differ = "The lists of subtracks differ. Save makes them the same.";

    let (before, text) = (titles(), fs::read_to_string(&sheet).unwrap());
    let free = fs::metadata(recording).unwrap().permissions();
    let mut locked = free.clone();
    locked.set_readonly(true);
    fs::set_permissions(recording, locked).unwrap();
    // Root can write to it all the same.
    if fs::File::options().write(true).open(recording).is_ok() {
        return;
    }
    let editor = open(library, name);
    let window = editor.window.upgrade().unwrap();
    type_in(&editor, 0, TITLE, "First");
    editor.save.activate(None);
    respond("Close");
    wait_for(|| editor.save.is_enabled() && !editor.is_saving());
    assert!(window.is_visible());
    assert!(!editor.note.text().contains(differ));
    assert_eq!(
        session::held(),
        ["The subtracks have changes that are not saved"]
    );
    assert_eq!(column(&editor, TITLE), ["First", "The \"Encore\""]);
    assert_eq!(
        (titles(), fs::read_to_string(&sheet).unwrap()),
        (before, text)
    );
    fs::set_permissions(recording, free).unwrap();
    save(library, &editor);
    assert_eq!(session::held(), [""; 0]);
    // A sheet cannot have the quotation marks that the library keeps.
    assert_eq!(titles(), ["First", "The 'Encore'"]);

    // As if the app had ended between the two.
    let text = fs::read_to_string(&sheet).unwrap();
    assert!(text.contains("\"First\""), "{text}");
    fs::write(&sheet, text.replace("\"First\"", "\"Second\"")).unwrap();
    let editor = open(library, name);
    assert!(editor.note.text().contains(differ));
    // There is no change, and still something to save.
    save(library, &editor);
    assert_eq!(titles(), ["Second", "The 'Encore'"]);
}

/// What **Tag Mapping** says about the list of Helium holds at once, without a look at the files.
fn follows_tag_mapping(library: &Rc<Library>, recording: &Path) {
    let name = recording.file_name().unwrap().to_str().unwrap();
    let choose = |usage| {
        let mut custom = library.custom_tags.current();
        let keys = custom.keys(Field::Subtracks).cloned();
        let keys = keys.map(|key| match key.name.as_str() {
            "H2_SUBTRACKS" => key.with(usage),
            _ => key,
        });
        custom.choose(Field::Subtracks, Some(keys.collect()));
        library.custom_tags.replace(&custom).unwrap();
        wait_for(|| library.state.borrow().is_idle());
    };
    let lengths = || {
        let data = tags::read(recording, &Custom::default()).unwrap();
        let (_, items) = data.tags.get(Location::Vorbis).unwrap();
        let mut items = items.iter();
        let (_, texts) = items.find(|(key, _)| *key == "H2_SUBTRACKS")?;
        let lengths = texts[0].split("<SongLength>").skip(1);
        let lengths = lengths.map(|text| text.split_once('<').unwrap().0.to_owned());
        Some(lengths.collect::<Vec<_>>().join(" "))
    };
    let counts = |subtracks: u32| {
        // Files can still be selected.
        let text = format!("3 files, {subtracks} subtracks");
        wait_for(|| library.summary.text().ends_with(&text));
    };
    counts(4);
    choose(Use::Ignore);
    counts(2);
    choose(Use::Update);
    counts(4);

    let [no_room, removed] = [
        "The list in H2_SUBTRACKS has no room for these subtracks and stays as it is.",
        "The list in H2_SUBTRACKS is removed.",
    ];
    let editor = open(library, name);
    assert!(!editor.note.text().contains("H2_SUBTRACKS"));
    type_in(&editor, 0, START, "0:05");
    wait_for(|| editor.note.text().ends_with(no_room));
    editor.run("undo");
    type_in(&editor, 1, START, "0:45");
    wait_for(|| editor.offers("undo") && !editor.note.text().contains("H2_SUBTRACKS"));
    save(library, &editor);
    assert_eq!(lengths().as_deref(), Some("45 15"));
    assert_eq!(in_tags(recording), [0.0, 45.0]);

    choose(Use::Take);
    let editor = open(library, name);
    assert!(
        !editor.note.text().contains("H2_SUBTRACKS"),
        "nothing is to be saved"
    );
    type_in(&editor, 1, TITLE, "Encore");
    wait_for(|| editor.note.text().ends_with(removed));
    save(library, &editor);
    assert_eq!(lengths(), None);

    choose(Use::Remove);
    names_what_is_lost(library, recording, removed);
    choose(Use::Update);
    counts(4);
}

/// The line at the bottom names what nothing else has, or says how much that is, whatever has
/// changed. A list of Helium is set to **Remove**, and `removed` says that it goes.
fn names_what_is_lost(library: &Rc<Library>, recording: &Path, removed: &str) {
    let name = recording.file_name().unwrap().to_str().unwrap();
    for (song, lost) in [
        (
            "<Rating>4</Rating>",
            "This is lost, as nothing else has it: 1. Rating: 4.",
        ),
        (
            "<Rating>4</Rating><Comment>Recorded from the back of the room, with the doors open and the \
             rain on the roof</Comment>",
            "2 values are lost, as nothing else has them.",
        ),
    ] {
        let mut custom = Custom::default();
        let list = Field::Custom(CustomId(1));
        custom.insert(CustomTag::named(CustomId(1), "H2_SUBTRACKS"));
        let helium = format!(
            "<Tracks><Track><Title>One</Title>{song}<SongLength>45</SongLength></Track>\
             <Track><Title>Encore</Title><SongLength>15</SongLength></Track></Tracks>"
        );
        let helium = Fields::from([(list, vec![helium])]);
        tags::write(recording, &helium, &custom).unwrap();
        let editor = open(library, name);
        assert!(
            !editor.note.text().contains("lost"),
            "nothing is to be saved"
        );
        type_in(&editor, 1, TITLE, "Last");
        wait_for(|| editor.note.text().ends_with(&format!("{removed} {lost}")));
        editor.run("undo");
        wait_for(|| !editor.note.text().contains("lost"));
        // The same goes for a file that is one song again.
        let second = Position {
            row: 1,
            column: TITLE.0,
        };
        let select = |grid: &mut Grid| grid.select(second, Select::Replace);
        editor.canvas.with_grid(select);
        wait_for(|| editor.offers("join"));
        editor.run("join");
        let joined = "The file is one song again. The list in CUESHEET is removed.";
        wait_for(|| editor.note.text() == format!("{joined} {removed} {lost}"));
        editor.run("undo");
        wait_for(|| !editor.note.text().contains("lost"));
        let window = editor.window.upgrade().unwrap();
        window.close();
        wait_for(|| !window.is_visible() && enabled(library, "edit-tags"));
    }
}

/// Type into a cell without leaving it.
fn write_in(editor: &SubtrackEditor, row: u32, field: FieldId, text: &str) {
    let cell = Position {
        row,
        column: field.0,
    };
    let canvas = &editor.canvas;
    canvas.with_grid(|grid| grid.select(cell, Select::Replace));
    canvas.activate_action("grid.edit", None).unwrap();
    canvas.editor().expect("cell editor").set_text(text);
}

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let silence = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/playback/silence.flac");
    let recording = music.join("a.flac");
    fs::copy(&silence, &recording).unwrap();
    let artist = Fields::from([(Field::Artist, vec!["Nora Vale".to_owned()])]);
    tags::write(&recording, &artist, &Custom::default()).unwrap();
    fs::write(music.join("long.txt"), "No sheet").unwrap();
    let gap = "FILE a.wav WAVE\nTRACK 01 AUDIO\nTITLE One\nINDEX 01 00:20:00\n\
        TRACK 02 AUDIO\nTITLE Two\nINDEX 01 00:40:00\n";
    fs::write(music.join("gap.cue"), gap).unwrap();
    // The sheet beside it cannot get another name, which would be too long.
    let long = "z".repeat(250) + ".flac";
    fs::copy(&recording, music.join(&long)).unwrap();
    let sheet = gap.replace("20:00", "00:00");
    fs::write(music.join(&long).with_extension("cue"), sheet).unwrap();
    let mix = music.join("mix.flac");
    fs::copy(&recording, &mix).unwrap();
    let mut custom = Custom::default();
    let list = Field::Custom(CustomId(1));
    custom.insert(CustomTag::named(CustomId(1), "H2_SUBTRACKS"));
    let helium = "<Tracks><Track><Title>One</Title><SongLength>30</SongLength></Track>\
        <Track><Title>Two</Title><SongLength>30</SongLength></Track></Tracks>";
    let helium = Fields::from([(list, vec![helium.to_owned()])]);
    tags::write(&mix, &helium, &custom).unwrap();
    let (window, library) = build(app, &paths(dir.path()), Some(music.clone()));
    window.present();
    wait_for(|| library.summary.text() == "Music · 3 files, 4 subtracks");
    wait_for(|| library.state.borrow().is_idle());

    marks_what_is_heard(&library, &music);
    moves_and_removes(&library, &music);
    takes_a_sheet(&library, &music);
    closes_with_escape(&library, &long);
    saves_the_other_half(&library, &long);
    keeps_both_lists_the_same(&library, &music.join(&long));
    follows_tag_mapping(&library, &mix);
    window.close();
}
