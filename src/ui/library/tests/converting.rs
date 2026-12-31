//! **Convert Files**: the window, the page of the settings that belongs to it, and how the library and
//! the lists take the new files.

use std::{env, fs, path::Path, rc::Rc};

use gtk::prelude::*;
use media_organizer::{
    convert::Search,
    library::{Renamed, RenamedFiles, Store},
    tags::{self, Custom, Field, Format, Kept, KeptValue},
};

use super::{
    Instance, Job, Library, activate, build, enabled, input, names, paths, refresh, row, select,
    settled, wait_for, wait_for_library,
};
use crate::ui::{
    convert::the_usual_settings_come_first,
    opened, session,
    testing::{button, write_tones},
    widgets,
};

const FORMATS: &str = "Show _all formats";
const INCOMING: &str = "_In the folder “incoming” of their library folder";
pub(super) const ELSEWHERE: &str = "In anoth_er folder";
const NAMES: &str = "If a file with the new name is there";

/// Convert files in a library, look at formats that make no sense, stop a conversion, and convert files
/// in a folder that is in no library.
pub(super) fn round_trip(app: &gtk::Application) {
    the_usual_settings_come_first();
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    let loose = dir.path().join("home/Loose");
    for (path, format) in [
        (music.join("Album/One.flac"), "flac"),
        (music.join("Album/Two.wav"), "wav"),
        (music.join("Album/Three.ogg"), "ogg"),
        (loose.join("Four.flac"), "flac"),
    ] {
        copy(&path, format);
    }
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for_library(&library, 3, 0);
    assert!(!enabled(&library, "convert-files"), "nothing is selected");
    if Search::new(None, &paths.programs).program.is_some() {
        convert(&library, &music);
        lossy(&library);
        stop(&library, &music);
        songs(&library, &music);
        elsewhere(&library, &loose);
        advanced(&library, &loose, &paths.converting);
    } else {
        // CI sets this for the test of the Windows package.
        assert!(env::var_os("PACKAGE").is_none(), "the package has FFmpeg");
        eprintln!("There is no FFmpeg for this test.");
        let window = open(&library, &["One.flac"]);
        wait_for(|| says(&window, "FFmpeg, which was not found"));
        assert!(!is_offered(&window, "Convert"));
        window.close();
        wait_for(|| !window.is_visible());
    }
    settings(&library, dir.path());
    window.close();
    wait_for(|| !window.is_visible());
}

fn copy(path: &Path, format: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    fs::copy(fixtures.join(format!("tone.{format}")), path).unwrap();
}

/// Select these files, and open the window on them.
fn open(library: &Library, files: &[&str]) -> gtk::Window {
    wait_for(|| library.state.borrow().is_idle());
    wait_for(|| {
        files
            .iter()
            .all(|file| names(library).iter().any(|name| name == file))
    });
    select(library, files);
    wait_for(|| enabled(library, "convert-files"));
    activate(library, "convert-files");
    let window = opened("Convert Files");
    assert!(!enabled(library, "convert-files"), "it is open already");
    window
}

pub(super) fn says(window: &gtk::Window, text: &str) -> bool {
    let mut labels = widgets::<gtk::Label>(window).into_iter();
    labels.any(|label| label.is_mapped() && label.text().contains(text))
}

/// Where a label is, and how wide it is.
pub(super) fn place(window: &gtk::Window, text: &str) -> [f32; 3] {
    let mut labels = widgets::<gtk::Label>(window).into_iter();
    let label = labels.find(|label| label.is_mapped() && label.text().contains(text));
    let bounds = label.unwrap().compute_bounds(window).unwrap();
    [bounds.x(), bounds.y(), bounds.width()]
}

pub(super) fn is_offered(window: &gtk::Window, label: &str) -> bool {
    button(window.upcast_ref(), label).is_some_and(|button| button.is_sensitive())
}

#[track_caller]
pub(super) fn press(window: &gtk::Window, label: &str) {
    wait_for(|| is_offered(window, label));
    button(window.upcast_ref(), label).unwrap().emit_clicked();
}

pub(super) fn check(window: &gtk::Window, label: &str) -> gtk::CheckButton {
    let mut checks = widgets::<gtk::CheckButton>(window).into_iter();
    checks
        .find(|check| check.is_mapped() && check.label().as_deref() == Some(label))
        .unwrap()
}

fn list_of(window: &gtk::Window) -> gtk::DropDown {
    widgets::<gtk::DropDown>(window).remove(0)
}

/// The formats in the list.
fn formats(window: &gtk::Window) -> Vec<String> {
    let names = list_of(window).model().and_downcast::<gtk::StringList>();
    let names = names.into_iter().flat_map(|names| names.snapshot());
    let names = names.filter_map(|name| name.downcast::<gtk::StringObject>().ok());
    names.map(|name| name.string().into()).collect()
}

/// Make MP3 files, first beside those that are there and then in a folder of their own.
fn convert(library: &Library, music: &Path) {
    let window = open(library, &["One.flac", "Two.wav"]);
    // One of them is FLAC already.
    wait_for(|| is_offered(&window, "Convert 1 File"));
    assert!(says(&window, "It is FLAC already"));
    assert_eq!(formats(&window), ["FLAC", "MP3"]);
    let list = list_of(&window);
    list.set_selected(1);
    wait_for(|| is_offered(&window, "Convert 2 Files"));
    wait_for(|| place(&window, "Two.mp3")[2] > 1.0);
    let before = place(&window, "Two.mp3");
    press(&window, "Convert 2 Files");
    assert_eq!(session::held(), ["Files are being converted"]);
    // The app can go on playing meanwhile.
    assert!(!window.is_modal());
    wait_for(|| says(&window, "2 files were converted."));
    assert_eq!(session::held(), [""; 0]);
    assert_eq!(place(&window, "Two.mp3"), before, "nothing has moved");
    press(&window, "Close");
    wait_for(|| !window.is_visible());
    for name in ["One", "Two"] {
        let new = music.join(format!("Album/{name}.mp3"));
        let new = tags::read(&new, &Custom::default()).unwrap();
        assert_eq!(new.format, Format::Mp3);
    }
    wait_for_library(library, 5, 0);

    // The names are taken now, but not in another folder, which has to be chosen first.
    let window = open(library, &["One.flac"]);
    wait_for(|| says(&window, "There is a file “One.mp3” already"));
    assert!(!is_offered(&window, "Convert"));
    wait_for(|| place(&window, "In another folder")[2] > 1.0);
    let before = place(&window, "In another folder");
    check(&window, ELSEWHERE).set_active(true);
    let warning = "Choose the folder for the new files.";
    wait_for(|| says(&window, warning) && place(&window, warning)[2] > 1.0);
    let after = place(&window, "In another folder");
    assert_eq!(after, before, "the button beside it stays in place");
    assert!(says(&window, "One.mp3"));
    assert!(!is_offered(&window, "Convert 1 File"));
    check(&window, INCOMING).set_active(true);
    press(&window, "Convert 1 File");
    wait_for(|| says(&window, "1 file was converted."));
    press(&window, "Close");
    wait_for(|| !window.is_visible());
    assert!(music.join("incoming/Album/One.mp3").is_file());
    wait_for_library(library, 6, 0);
}

/// Nothing is offered for a lossy file that would make it worse or larger, unless the user asks.
fn lossy(library: &Library) {
    let window = open(library, &["Three.ogg"]);
    wait_for(|| is_offered(&window, "Convert 1 File"));
    assert_eq!(formats(&window), ["MP3"]);
    assert!(says(&window, "The file is lossy already."));
    check(&window, FORMATS).set_active(true);
    assert_eq!(formats(&window), ["FLAC", "MP3"]);
    let list = list_of(&window);
    assert_eq!(list.selected(), 1, "the format stays");
    list.set_selected(0);
    wait_for(|| says(&window, "FLAC does not make the sound any better"));
    window.close();
    wait_for(|| !window.is_visible());

    let window = open(library, &["Two.mp3"]);
    wait_for(|| says(&window, "Turn on “Show all formats”"));
    assert_eq!(formats(&window), ["No useful format"]);
    assert!(!list_of(&window).is_sensitive());
    assert!(!is_offered(&window, "Convert"));
    // The format that all of them have is there too, for another folder.
    check(&window, FORMATS).set_active(true);
    list_of(&window).set_selected(1);
    check(&window, INCOMING).set_active(true);
    wait_for(|| is_offered(&window, "Convert 1 File"));
    window.close();
    wait_for(|| !window.is_visible());
}

/// The app can be closed right after a conversion. The new files then still get what only the library
/// knows, which no later refresh could find.
pub(super) fn before_closing(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let instance = Instance::default();
    instance.present(app, || Some(paths.clone()), vec![music.clone()]);
    let library = instance.library.borrow().upgrade().unwrap();
    wait_for(|| settled(&library, 0, 0) && !library.welcome.is_visible());

    let new = music.join("New.flac");
    copy(&new, "flac");
    let value = KeptValue {
        values: vec!["2004-06".into()],
        in_file: vec!["2004".into()],
    };
    let kept: Kept = [(Field::ReleaseDate, value)].into_iter().collect();
    let file = Renamed {
        from: dir.path().join("Old.wav"),
        to: new.clone(),
        kept: kept.clone(),
    };
    library.send(Job::Add(RenamedFiles {
        files: vec![file],
        copies: true,
        ..RenamedFiles::default()
    }));
    library.window.upgrade().unwrap().close();
    assert!(instance.finish().is_none());
    let store = Store::open(&paths.database).unwrap();
    assert_eq!(store.kept_at(&new).unwrap(), Some(kept));
}

/// A conversion that is stopped leaves nothing behind.
fn stop(library: &Rc<Library>, music: &Path) {
    write_tones(&music.join("Album/Long.wav"), &[0.1; 600]);
    refresh(library);
    wait_for_library(library, 7, 0);
    let window = open(library, &["Long.wav"]);
    press(&window, "Convert 1 File");
    press(&window, "Stop");
    assert!(window.is_visible(), "it waits for the program");
    assert!(!is_offered(&window, "Stop"));
    assert!(!enabled(library, "update"), "a restart would stop it too");
    wait_for(|| says(&window, "Stopped. 0 files were converted."));
    window.close();
    wait_for(|| !window.is_visible());
    wait_for(|| enabled(library, "update"));
    let files = fs::read_dir(music.join("Album")).unwrap();
    assert_eq!(files.count(), 6);
}

/// Songs that are selected within a recording become files of their own. The recording itself is not
/// meant then, even if it is selected with them.
fn songs(library: &Rc<Library>, music: &Path) {
    let folder = music.join("Concert");
    fs::create_dir(&folder).unwrap();
    write_tones(&folder.join("Concert.wav"), &[0.1; 4]);
    let sheet = "TITLE \"Live\"\nFILE \"Concert.wav\" WAVE\n\
        TRACK 01 AUDIO\n TITLE \"Harbor Lights\"\n INDEX 01 00:00:00\n\
        TRACK 02 AUDIO\n TITLE \"Low Tide\"\n INDEX 01 00:01:00\n";
    fs::write(folder.join("Concert.cue"), sheet).unwrap();
    refresh(library);
    wait_for_library(library, 8, 0);
    let file = row(library, "Concert.wav");
    let canvas = &library.canvas;
    canvas.with_grid(|grid| {
        grid.set_expanded(grid.record_at(file).unwrap(), true);
        let selected = [file, file + 2].map(|row| grid.record_at(row).unwrap());
        grid.select_records(selected, None);
    });
    wait_for(|| enabled(library, "convert-files"));
    let menu = input::right_click_row(canvas, file + 2);
    let model = menu.menu_model().unwrap();
    let rows = model.item_link(0, "section").unwrap_or(model);
    let labels = (0..rows.n_items()).filter_map(|item| {
        let label = rows.item_attribute_value(item, "label", None)?;
        label.get::<String>()
    });
    let labels: Vec<_> = labels.collect();
    assert!(
        labels.contains(&"Convert 1 Subtrack".to_owned()),
        "{labels:?}"
    );
    menu.popdown();
    activate(library, "convert-files");
    let window = opened("Convert Files");
    wait_for(|| is_offered(&window, "Convert 1 Subtrack"));
    assert_eq!(formats(&window), ["FLAC", "MP3"]);
    assert!(says(&window, "2. Low Tide (Concert.wav)"));
    assert!(says(&window, "02 Low Tide.flac"));
    press(&window, "Convert 1 Subtrack");
    wait_for(|| says(&window, "1 subtrack was converted."));
    press(&window, "Close");
    wait_for(|| !window.is_visible());
    let new = tags::read(&folder.join("02 Low Tide.flac"), &Custom::default()).unwrap();
    assert_eq!(new.fields[&Field::Album], ["Live"]);
    assert_eq!(new.properties.duration().as_secs(), 1);
    wait_for_library(library, 9, 0);
}

/// New files in a folder under **This device** show up there.
fn elsewhere(library: &Rc<Library>, folder: &Path) {
    wait_for(|| library.state.borrow().is_idle());
    library.list_place(Some(folder.to_owned()));
    wait_for(|| names(library) == ["Four.flac"]);
    let window = open(library, &["Four.flac"]);
    wait_for(|| is_offered(&window, "Convert 1 File"));
    assert!(!check(&window, INCOMING).is_sensitive());
    press(&window, "Convert 1 File");
    wait_for(|| says(&window, "1 file was converted."));
    press(&window, "Close");
    wait_for(|| !window.is_visible());
    wait_for(|| names(library) == ["Four.flac", "Four.mp3"]);
}

/// The list with this name in the advanced view.
pub(super) fn choice(window: &gtk::Window, name: &str) -> gtk::DropDown {
    let mut labels = widgets::<gtk::Label>(window).into_iter();
    let label = labels.find(|label| label.is_mapped() && label.text() == name);
    let next = label.unwrap().next_sibling();
    let mut next = std::iter::successors(next, WidgetExt::next_sibling);
    let list = next.find(|widget| widget.get_visible() && widget.is::<gtk::DropDown>());
    list.and_downcast().unwrap()
}

/// Choose something by its title.
pub(super) fn choose(window: &gtk::Window, name: &str, title: &str) {
    let list = choice(window, name);
    let titles = list.model().and_downcast::<gtk::StringList>().unwrap();
    let mut places = 0..titles.n_items();
    let place = places.find(|place| titles.string(*place).as_deref() == Some(title));
    list.set_selected(place.unwrap());
}

pub(super) fn chosen(window: &gtk::Window, name: &str) -> String {
    let title = choice(window, name).selected_item();
    let title = title.and_downcast::<gtk::StringObject>();
    title.unwrap().string().into()
}

/// The text with more options, of the format in view.
fn more(window: &gtk::Window) -> gtk::Entry {
    let mut entries = widgets::<gtk::Entry>(window).into_iter();
    entries.find(WidgetExt::is_mapped).unwrap()
}

/// The advanced view has the usual settings at first. What is chosen counts while it is open, and is
/// there again the next time.
fn advanced(library: &Library, folder: &Path, file: &Path) {
    let window = open(library, &["Four.flac"]);
    wait_for(|| says(&window, "There is a file “Four.mp3” already"));
    assert!(!says(&window, "Bitrate"));
    press(&window, "Show Advanced Settings");
    assert!(!is_offered(&window, "Convert"), "nothing has changed yet");
    for (name, title) in [
        ("Bitrate", "Variable"),
        ("Quality", "V0 (best, about 245 kbit/s)"),
        ("Channels", "Joint stereo"),
        ("Effort", "Chosen by the encoder"),
        ("Sample rate", "Unchanged, up to 48 kHz"),
        ("Cut off above", "Chosen by the encoder"),
        (NAMES, "Leave this file out"),
    ] {
        assert_eq!(chosen(&window, name), title);
    }
    // None of the files is an MP3 file.
    assert!(!says(&window, "Convert MP3 files again"));
    choose(&window, NAMES, "Add a number");
    wait_for(|| is_offered(&window, "Convert 1 File"));
    assert!(says(&window, "Four (2).mp3"));
    choose(&window, "Bitrate", "Constant");
    assert_eq!(chosen(&window, "Quality"), "320 kbit/s");
    choose(&window, "Quality", "64 kbit/s");
    choose(&window, "Channels", "Mono");
    choose(&window, "Sample rate", "22.05 kHz");
    wait_for(|| says(&window, "→ 22.05 kHz"));

    // A wrong option is no reason to lose the others.
    more(&window).set_text("-vn song.mp3");
    assert!(!is_offered(&window, "Convert 1 File"));
    wait_for(|| says(&window, "“-vn” is no option that can be used here."));
    more(&window).set_text("-reservoir 0");
    wait_for(|| is_offered(&window, "Convert 1 File"));
    assert!(says(&window, "Tags and pictures are copied."));
    check(&window, "Copy _tags").set_active(false);
    wait_for(|| says(&window, "Pictures are copied, but no tags."));
    // The simple view never has any of it.
    press(&window, "Use Simple Settings");
    wait_for(|| says(&window, "There is a file “Four.mp3” already"));
    assert!(says(&window, "Tags and pictures are copied."));
    assert!(!file.exists());
    press(&window, "Show Advanced Settings");
    press(&window, "Convert 1 File");
    wait_for(|| says(&window, "1 file was converted."));
    window.close();
    wait_for(|| !window.is_visible());
    let new = tags::read(&folder.join("Four (2).mp3"), &Custom::default()).unwrap();
    assert_eq!(new.properties.sample_rate(), Some(22_050));
    assert_eq!(new.properties.channels(), Some(1));
    wait_for(|| names(library).len() == 3);

    let window = open(library, &["Four.flac", "Four.mp3"]);
    wait_for(|| says(&window, "There is a file “Four.mp3” already"));
    press(&window, "Show Advanced Settings");
    wait_for(|| is_offered(&window, "Convert 1 File"));
    assert!(says(&window, "Four (3).mp3"));
    assert!(says(&window, "Convert MP3 files again"));
    for (name, title) in [
        ("Bitrate", "Constant"),
        ("Quality", "64 kbit/s"),
        ("Channels", "Mono"),
        ("Sample rate", "22.05 kHz"),
        ("Cut off above", "Chosen by the encoder"),
    ] {
        assert_eq!(chosen(&window, name), title);
    }
    assert_eq!(more(&window).text(), "-reservoir 0");
    assert!(!check(&window, "Copy _tags").is_active());
    // Another format has its own.
    check(&window, FORMATS).set_active(true);
    list_of(&window).set_selected(0);
    wait_for(|| says(&window, "Level"));
    assert_eq!(chosen(&window, "Level"), "8 (usual)");
    assert_eq!(chosen(&window, "Bits"), "Unchanged, up to 24");
    assert_eq!(more(&window).text(), "");
    choose(&window, "Level", "12 (smallest)");
    wait_for(|| says(&window, "Not every player can play FLAC files of level 12."));
    window.close();
    wait_for(|| !window.is_visible());
}

/// The gear opens the page about the programs. A file that is no FFmpeg is passed over.
fn settings(library: &Library, folder: &Path) {
    let wrong = folder.join("wrong");
    fs::write(&wrong, "This is no program").unwrap();
    library.settings.borrow_mut().converter = Some(wrong);
    let first = names(library).remove(0);
    let window = open(library, &[&first]);
    let mut gears = widgets::<gtk::Button>(&window).into_iter();
    let gear = gears.find(|button| {
        button.tooltip_text().as_deref() == Some("Choose the program that converts files")
    });
    gear.unwrap().emit_clicked();
    let settings = opened("Settings");
    wait_for(|| says(&settings, "wrong does not work: "));
    assert!(says(&settings, "In use: ") || says(&settings, "There is no FFmpeg that works"));
    assert!(check(&settings, "_This file:").is_active());
    settings.close();
    wait_for(|| !settings.is_visible());
    library.settings.borrow_mut().converter = None;
    window.close();
    wait_for(|| !window.is_visible());
}
