//! **Convert Files**: the window, the page of the settings that belongs to it, and how the library and
//! the lists take the new files.

use std::{env, fs, path::Path, rc::Rc};

use gtk::prelude::*;
use media_organizer::{
    convert::Search,
    tags::{self, Custom, Format},
};

use super::{
    Library, activate, build, enabled, names, paths, refresh, select, wait_for, wait_for_library,
};
use crate::ui::{
    opened, session,
    testing::{button, write_tones},
    widgets,
};

const FORMATS: &str = "Show _all formats";

/// Convert files in a library, look at formats that make no sense, stop a conversion, and convert files
/// in a folder that is in no library.
pub(super) fn round_trip(app: &gtk::Application) {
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
        elsewhere(&library, &loose);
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

fn says(window: &gtk::Window, text: &str) -> bool {
    let mut labels = widgets::<gtk::Label>(window).into_iter();
    labels.any(|label| label.is_mapped() && label.text().contains(text))
}

fn is_offered(window: &gtk::Window, label: &str) -> bool {
    button(window.upcast_ref(), label).is_some_and(|button| button.is_sensitive())
}

#[track_caller]
fn press(window: &gtk::Window, label: &str) {
    wait_for(|| is_offered(window, label));
    button(window.upcast_ref(), label).unwrap().emit_clicked();
}

fn check(window: &gtk::Window, label: &str) -> gtk::CheckButton {
    let mut checks = widgets::<gtk::CheckButton>(window).into_iter();
    checks
        .find(|check| check.label().as_deref() == Some(label))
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
    press(&window, "Convert 2 Files");
    assert_eq!(session::held(), ["Files are being converted"]);
    // The app can go on playing meanwhile.
    assert!(!window.is_modal());
    wait_for(|| says(&window, "2 files were converted."));
    assert_eq!(session::held(), [""; 0]);
    press(&window, "Close");
    wait_for(|| !window.is_visible());
    for name in ["One", "Two"] {
        let new = music.join(format!("Album/{name}.mp3"));
        let new = tags::read(&new, &Custom::default()).unwrap();
        assert_eq!(new.format, Format::Mp3);
    }
    wait_for_library(library, 5, 0);

    // The names are taken now, but not in another folder.
    let window = open(library, &["One.flac"]);
    wait_for(|| says(&window, "There is a file “One.mp3” already"));
    assert!(!is_offered(&window, "Convert"));
    let folder = "In the folder “converted” of their _library folder";
    check(&window, folder).set_active(true);
    press(&window, "Convert 1 File");
    wait_for(|| says(&window, "1 file was converted."));
    press(&window, "Close");
    wait_for(|| !window.is_visible());
    assert!(music.join("converted/Album/One.mp3").is_file());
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
    wait_for(|| says(&window, "No format makes these files better"));
    assert_eq!(formats(&window), [""; 0]);
    assert!(!is_offered(&window, "Convert"));
    // The format that all of them have is there too, for another folder.
    check(&window, FORMATS).set_active(true);
    list_of(&window).set_selected(1);
    let folder = "In the folder “converted” of their _library folder";
    check(&window, folder).set_active(true);
    wait_for(|| is_offered(&window, "Convert 1 File"));
    window.close();
    wait_for(|| !window.is_visible());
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
    wait_for(|| says(&window, "Stopped. 0 files were converted."));
    window.close();
    wait_for(|| !window.is_visible());
    let files = fs::read_dir(music.join("Album")).unwrap();
    assert_eq!(files.count(), 6);
}

/// New files in a folder under **This device** show up there.
fn elsewhere(library: &Rc<Library>, folder: &Path) {
    wait_for(|| library.state.borrow().is_idle());
    library.list_place(Some(folder.to_owned()));
    wait_for(|| names(library) == ["Four.flac"]);
    let window = open(library, &["Four.flac"]);
    wait_for(|| is_offered(&window, "Convert 1 File"));
    let converted = check(
        &window,
        "In the folder “converted” of their _library folder",
    );
    assert!(!converted.is_sensitive());
    press(&window, "Convert 1 File");
    wait_for(|| says(&window, "1 file was converted."));
    press(&window, "Close");
    wait_for(|| !window.is_visible());
    wait_for(|| names(library) == ["Four.flac", "Four.mp3"]);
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
