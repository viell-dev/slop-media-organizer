//! The dialogs of the library window.

use media_organizer::{
    folder::Records,
    tags::{CustomId, CustomTag, Location, NativeKey, Use},
    tr, tr_in,
};

use super::{
    super::{deleting::select, subtracks::open as edit_subtracks, updates::updatable, *},
    check, unmarked,
};
use crate::ui::{dialog, issues, library::Refresh, rename::Renamed, testing::front};

/// Check the texts of the dialog in front.
#[track_caller]
fn look(place: &str, least: usize) -> gtk::Window {
    let window = front();
    check(place, unmarked(&window), least);
    window
}

#[track_caller]
fn look_and_close(place: &str, least: usize) {
    let window = look(place, least);
    window.close();
    wait_for(|| !window.is_visible());
}

/// The same for a question, which its buttons close.
#[track_caller]
fn answer(place: &str, least: usize, label: &str) {
    let window = look(place, least);
    press(&window, label);
    wait_for(|| !window.is_visible());
}

fn press(window: &gtk::Window, label: &str) {
    button(window.upcast_ref(), label).unwrap().emit_clicked();
}

/// Run a window action for a folder or a library.
fn run(library: &Library, name: &str, target: &impl ToVariant) {
    let action = library.action(name).unwrap();
    wait_for(|| action.is_enabled());
    action.activate(Some(&target.to_variant()));
}

pub(super) fn open_all(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    for name in ["a.flac", "b.flac"] {
        fs::copy(tests.join("playback/silence.flac"), music.join(name)).unwrap();
    }
    let sheet = "FILE a.wav WAVE\nTRACK 01 AUDIO\nTITLE One\nINDEX 01 00:00:00\n\
        TRACK 02 AUDIO\nTITLE Two\nINDEX 01 00:40:00\n";
    fs::write(music.join("a.cue"), sheet).unwrap();
    fs::write(music.join("broken.flac"), "not audio").unwrap();
    let mut paths = paths(dir.path());
    let (copy, _server) = updatable(dir.path());
    paths.copy = Some(copy);
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for_library(&library, 3, 1);

    libraries(&library, &music);
    deleting(&library, &music);
    subtracks(&library);
    missing(&library, &music);
    of_the_app(&library, window.upcast_ref(), dir.path());
    window.close();
    wait_for(|| !window.is_visible());
}

fn libraries(library: &Rc<Library>, music: &Path) {
    activate(library, "refresh");
    look_and_close("the refresh of all folders", 10);
    run(library, "refresh-folder", &music);
    look_and_close("the refresh of a folder", 10);
    run(library, "remove-from-library", &music);
    answer("the question about a folder", 4, tr!("Cancel"));

    activate(library, "new-library");
    let dialog = look("a new library", 5);
    widgets::<gtk::Entry>(&dialog)[0].set_text("Books");
    press(&dialog, tr!("Create"));
    wait_for(|| library.state.borrow().libraries.len() == 2);
    let id = library.state.borrow().libraries[0].id.0;
    run(library, "rename-library", &id);
    look_and_close("the name of a library", 5);
    run(library, "remove-library", &id);
    answer("the question about a library", 4, tr!("Cancel"));
    run(library, "move-to-library", &music);
    look_and_close("the move of a folder", 6);
    let folders = (0..7).map(|number| music.join(number.to_string()));
    library.choose_library(folders.collect(), None);
    look_and_close("the library for new folders", 6);
}

fn deleting(library: &Library, music: &Path) {
    assert!(library.navigation.select(&Target::All));
    let has = |name| names(library).iter().any(|known| known == name);
    wait_or_tell(
        || has("b.flac") && has("broken.flac"),
        || format!("{:?}", names(library)),
    );
    select(library, &["b.flac"]);
    activate(library, "delete-files");
    look_and_close("the question about a file", 6);
    select(library, &["b.flac", "broken.flac"]);
    activate(library, "delete-files");
    look_and_close("the question about files", 6);
    run(library, "delete-folder", &music);
    look_and_close("the question about a folder on the disk", 7);

    library.list_issues();
    look_and_close("the issues", 8);
}

fn subtracks(library: &Rc<Library>) {
    let editor = edit_subtracks(library, "a.flac");
    let window = editor.window.upgrade().unwrap();
    check("the Subtrack Editor", unmarked(&window), 20);
    editor.run("divide");
    let dialog = look("the split into equal parts", 6);
    widgets::<gtk::SpinButton>(&dialog)[0].set_value(3.0);
    press(&dialog, tr!("_Split"));
    wait_for(|| editor.strip.songs().len() == 3);
    editor.places[1].set_active(false);
    check("the Subtrack Editor after a change", unmarked(&window), 20);
    window.close();
    wait_for(|| front() != window);
    let question = look("the question about the changes", 3);
    press(&question, tr!("Discard Changes"));
    wait_for(|| !window.is_visible() && enabled(library, "remove-subtracks"));
    activate(library, "remove-subtracks");
    look_and_close("the question about subtracks", 6);
}

fn missing(library: &Rc<Library>, music: &Path) {
    wait_for(|| library.state.borrow().is_idle());
    fs::remove_file(music.join("b.flac")).unwrap();
    library.send(Job::Refresh(Refresh::default()));
    wait_for_library(library, 3, 1);
    library
        .canvas
        .activate_action("grid.select-all", None)
        .unwrap();
    wait_for(|| enabled(library, "forget-files"));
    activate(library, "forget-files");
    answer("the question about a missing file", 4, tr!("Cancel"));
    let ids = library
        .state
        .borrow()
        .entries
        .iter()
        .map(|entry| entry.id)
        .collect();
    glib::spawn_future_local(Rc::clone(library).forget_spared(ids));
    answer("the question about values that no file has", 4, tr!("Keep"));
}

/// Those that are not about files.
fn of_the_app(library: &Rc<Library>, window: &gtk::Window, dir: &Path) {
    edit_custom_tag(library, window);
    activate(library, "equalizer");
    let equalizer = opened(tr!("Equalizer"));
    // The names of the presets are in a list, which only opens on a click.
    check("the equalizer", unmarked(&equalizer), 20);
    equalizer_presets(library, &equalizer);
    equalizer.close();

    let updates = library.updates.as_ref().unwrap();
    wait_for(|| updates.button.is_visible());
    activate(library, "update");
    look_and_close("the update", 5);

    dialog::ask_to_delete(window, tr!("Delete Folder"), "Mine", || ());
    look_and_close("the question about something of the user's own", 5);
    let notes = vec![tr!("Failed to list").to_owned(); 12];
    let undone = false;
    library.renamed(&Renamed::Done { notes, undone }, None);
    answer("the notes of a rename", 2, "_Close");

    let previews = changes(dir);
    issues::preview(window, previews, dir.join("settings.ini"), |_| ());
    let window = front();
    let (marked, mut missing) = unmarked(&window);
    // The names of the tags are marked, but have their values beside them.
    missing.retain(|text| !text.contains(" → "));
    check("what a save changes", (marked, missing), 8);
    window.close();
}

/// The extra text in the list must never become part of the name that the user edits.
fn edit_custom_tag(library: &Library, window: &gtk::Window) {
    let id = CustomId(1);
    let name = Field::Title.display_name();
    let custom = Custom::from_iter([CustomTag::named(id, name)]);
    let tag = Field::Custom(id);
    assert_ne!(custom.display_name(tag), name);
    crate::ui::custom_tags::dialog::open(window, &library.custom_tags, &custom, tag, |_| Ok(()));
    let dialog = opened(tr!("Edit Custom Tag"));
    let entries = widgets::<gtk::Entry>(&dialog);
    assert_eq!(entries[0].text(), name);
    dialog.close();
    wait_for(|| !dialog.is_visible());
}

/// The settings file has none of the shown names. A preset of the user's own cannot have the name of
/// a built-in one, neither in English nor as the list shows it.
fn equalizer_presets(library: &Library, equalizer: &gtk::Window) {
    let file = gtk::glib::KeyFile::new();
    library.player.equalizing.store(&file);
    assert_eq!(file.string("Equalizer", "built-in").unwrap(), "flat");

    widgets::<gtk::CheckButton>(equalizer)[0].activate();
    press(equalizer, tr!("_Save"));
    let dialog = look("the name of a preset", 4);
    let name = widgets::<gtk::Entry>(&dialog).remove(0);
    let save = button(dialog.upcast_ref(), tr!("Save")).unwrap();
    let shown = tr_in!("equalizer preset", "Bass Boost");
    assert_ne!(shown, "Bass Boost");
    for (text, is_free) in [("bass boost", false), (shown, false), ("Mine", true)] {
        name.set_text(text);
        assert_eq!(save.is_sensitive(), is_free, "{text}");
    }
    dialog.close();
    wait_for(|| !dialog.is_visible());
}

/// A file with a value that a save writes to another tag.
fn changes(dir: &Path) -> Vec<media_organizer::folder::Changed> {
    let mut custom = Custom::default();
    custom.choose(
        Field::Medium,
        Some(vec![
            NativeKey::new(Location::Vorbis, "MEDIA").with(Use::Write),
            NativeKey::new(Location::Vorbis, "SOURCE").with(Use::Take),
        ]),
    );
    let path = dir.join("Music/a.flac");
    let fields = Fields::from([(Field::Medium, vec!["CD".to_owned()])]);
    let mut before = Custom::default();
    let source = NativeKey::new(Location::Vorbis, "SOURCE").with(Use::Write);
    before.choose(Field::Medium, Some(vec![source]));
    tags::write(&path, &fields, &before).unwrap();
    let mut records = Records::new(dir.join("Music"), vec!["a.flac".into()], custom.clone());
    records.set(RecordId(0), tags::read(&path, &custom));
    records.review(std::iter::empty());
    records.previews(std::iter::empty())
}
