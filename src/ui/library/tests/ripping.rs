//! **Rip Songs** with a made-up CD, and how the library takes the new files.

use std::{
    env, fs, io,
    path::Path,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    thread,
    time::Duration,
};

use gtk::prelude::*;
use media_organizer::{
    cd::{Contents, FRAMES, Frame, Source, Track},
    convert::{Disc, Search},
    folder::pictures,
    tags::{self, Custom, Field, Fields, Format, Location, Metadata, Use},
    tr,
};

use super::{
    Library, activate, build, enabled, input, libraries, names, paths, row, select, wait_for,
    wait_for_library,
};
use super::{
    converting::{
        ELSEWHERE, check, choice, choose, chosen, is_offered, place as place_of, press, says,
    },
    lookup, renaming,
};
use crate::ui::{
    library::{Target, converting::DISC},
    opened,
    testing::write_tones,
    widgets,
};

const INCOMING: &str = "_In the folder “incoming” of your library folder";
const AGAIN: &str = "_Read each song until two readings are the same";
const TREBLE: &str = "Turn the raised treble of this CD _down";

/// A CD with songs of so many seconds. A place in its second song is never read the same twice, and the
/// treble of that one is raised.
struct Cd {
    seconds: [u32; 3],
    readings: AtomicU32,
}

impl Source for Cd {
    fn contents(&self) -> io::Result<Contents> {
        let mut start = 0;
        let tracks = self.seconds.iter().zip(1..).map(|(seconds, number)| {
            let track = Track {
                number,
                start,
                length: seconds * 75,
                data: false,
                emphasis: number == 2,
            };
            start += track.length;
            track
        });
        Ok(Contents {
            tracks: tracks.collect(),
        })
    }

    fn read(&self, start: u32, sound: &mut [Frame]) -> io::Result<()> {
        if self.seconds[0] == 60 {
            thread::sleep(Duration::from_millis(20));
        }
        let scratch = (self.seconds[0] + 1) * 75 * FRAMES;
        for (place, frame) in (start * FRAMES..).zip(sound) {
            // No two places sound alike, so that readings can be lined up.
            let sample = place.wrapping_mul(0x9e37_79b9) >> 20;
            *frame = sample.to_le_bytes();
            if (scratch..scratch + FRAMES).contains(&place) {
                let reading = self.readings.fetch_add(1, Ordering::Relaxed);
                *frame = reading.wrapping_mul(0x5bd1_e995).to_le_bytes();
            }
        }
        Ok(())
    }
}

/// Have this disc in the drive from now on, or say why there is none. `folder` has its texts.
pub(super) fn insert(seconds: [u32; 3], folder: &Path) {
    let folder = folder.to_owned();
    DISC.set(Some(Arc::new(move || {
        let drive = move || {
            let readings = AtomicU32::default();
            Ok(Box::new(Cd { seconds, readings }) as Box<dyn Source>)
        };
        Disc::new(drive, &folder)
    })));
}

/// Have the real drives again.
pub(super) fn remove() {
    DISC.take();
}

/// What the desktop says about the songs of a CD, with the artist of the album if it has one.
pub(super) fn write_texts(folder: &Path, artists: [&str; 4]) {
    let [artists @ .., album_artist] = artists;
    fs::create_dir_all(folder).unwrap();
    let titles = ["GLASS HARBOR", "", "THE FERRY HOME"];
    for (number, (title, artist)) in (1..).zip(titles.into_iter().zip(artists)) {
        let song = folder.join(format!("Track {number}.wav"));
        write_tones(&song, &[0.1]);
        let values = [
            (Field::Title, title),
            (Field::Artist, artist),
            (Field::AlbumArtist, album_artist),
            (Field::Album, "PAPER LANTERNS"),
        ];
        let values = values.into_iter().filter(|(_, text)| !text.is_empty());
        let values = values.map(|(field, text)| (field, vec![text.to_owned()]));
        tags::write(&song, &Fields::from_iter(values), &Custom::default()).unwrap();
    }
}

/// Rip songs with the texts of the CD, and again with tags that were looked up.
pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    let texts = dir.path().join("texts");
    fs::create_dir(&music).unwrap();
    write_texts(&texts, ["ADA FERN", "ADA FERN", "ADA FERN", ""]);
    insert([2, 3, 1], &texts);
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for_library(&library, 0, 0);
    let has_program = Search::new(None, &paths.programs).program.is_some();
    from_the_menu(&library, dir.path(), has_program);
    if has_program {
        with_texts(&library, &music);
        into_the_collection(&library, &music);
        with_a_look_up(&library, &music);
        with_a_hidden_song(&library);
        with_two_artists(&library, &dir.path().join("other texts"));
        stopped(&library, &music);
        insert([1, 1, 1], &texts);
        after_an_update(&library, &paths.converting, &music);
        let folders = [&*music, &dir.path().join("Talks")];
        with_several_library_folders(&library, &paths.converting, folders);
    } else {
        assert!(env::var_os("PACKAGE").is_none(), "the package has FFmpeg");
        eprintln!("There is no FFmpeg for this test.");
        let rip = open(&library, &[1]);
        wait_for(|| says(&rip, "FFmpeg, which was not found"));
        close(&rip);
    }
    without_a_disc(&library);
    window.close();
    wait_for(|| !window.is_visible());
    insert([1, 1, 1], &texts);
    without_a_library_folder(app);
    remove();
}

pub(super) fn open(library: &Rc<Library>, songs: &[u8]) -> gtk::Window {
    wait_for(|| library.state.borrow().is_idle());
    let window = library.window.upgrade().unwrap();
    library.rip(window.upcast_ref(), "disc".into(), Some(songs.to_vec()));
    opened(tr!("Rip Songs"))
}

fn close(window: &gtk::Window) {
    window.close();
    wait_for(|| !window.is_visible());
}

fn entry(window: &gtk::Window, index: usize) -> gtk::Entry {
    let mut entries = widgets::<gtk::Entry>(window).into_iter();
    let entry = entries.by_ref().filter(WidgetExt::is_mapped).nth(index);
    entry.unwrap()
}

fn read(path: &Path) -> Metadata {
    tags::read(path, &Custom::default()).unwrap()
}

/// Songs of a CD under **This device** offer to be ripped, copied and played, and nothing that would
/// change them.
fn from_the_menu(library: &Rc<Library>, dir: &Path, has_program: bool) {
    let folder = dir.join("home/gvfs/cdda:host=sr0");
    if cfg!(windows) {
        // It has no such names.
        return;
    }
    let songs = ["Track 1.wav", "Track 2.wav", "Track 3.wav"];
    fs::create_dir_all(&folder).unwrap();
    for song in songs {
        write_tones(&folder.join(song), &[0.1]);
    }
    library.list_place(Some(folder.clone()));
    wait_for(|| names(library) == songs);
    select(library, &songs[1..]);
    wait_for(|| enabled(library, "rip-songs"));
    let menu = input::right_click_row(&library.canvas, row(library, songs[1]));
    let model = menu.menu_model().unwrap();
    let rows = model.item_link(0, "section").unwrap_or(model);
    let labels = (0..rows.n_items()).filter_map(|item| {
        let label = rows.item_attribute_value(item, "label", None)?;
        label.get::<String>()
    });
    let labels: Vec<_> = labels.collect();
    assert_eq!(
        labels,
        [
            "Rip 2 Songs",
            "Rename 2 Files",
            "Add 2 Files to Playlist",
            "Play 2 Files Next",
            "Select All"
        ]
    );
    menu.popdown();
    activate(library, "rip-songs");
    let window = opened("Rip Songs");
    wait_for(|| says(&window, "THE FERRY HOME") || says(&window, "FFmpeg, which was not found"));
    assert!(!says(&window, "GLASS HARBOR"));
    close(&window);
    library.list_place(None);
    from_navigation(library, &folder, songs, has_program);
}

/// The CD itself offers to rip all its songs, also those that a search leaves out. No other folder
/// does.
fn from_navigation(library: &Rc<Library>, folder: &Path, songs: [&str; 3], has_program: bool) {
    let navigation = &library.navigation;
    let labels = |row: &str| {
        let menu = navigation.right_click(1, row).unwrap();
        let model = menu.menu_model().unwrap();
        let labels = (0..model.n_items()).map(|item| {
            let label = model.item_attribute_value(item, "label", None).unwrap();
            label.get::<String>().unwrap()
        });
        menu.popdown();
        labels.collect::<Vec<_>>()
    };
    navigation.expand(0, "This device", true);
    navigation.set_drives(&[("Audio CD", folder)]);
    let all = "Rip All Songs";
    assert!(!labels("Home").iter().any(|label| label == all));
    assert!(!enabled(library, "rip-listed"));
    let expected = ["Play", "Add to Playlist", all];
    assert_eq!(labels("Audio CD"), expected);
    wait_for(|| names(library) == songs);
    library.search.set_text("Track 2");
    wait_for(|| names(library) == songs[1..2]);
    wait_for(|| enabled(library, "rip-listed"));
    libraries::command(library, 1, "Audio CD", all);
    let window = opened("Rip Songs");
    if has_program {
        wait_for(|| is_offered(&window, "Rip 3 Songs"));
        assert!(says(&window, "GLASS HARBOR") && says(&window, "THE FERRY HOME"));
    }
    close(&window);
    library.search.set_text("");
    navigation.set_drives(&[]);
    navigation.expand(0, "This device", false);
    assert!(navigation.select(&Target::All));
}

/// The files get what the CD says, with what was typed, and show up in the library.
fn with_texts(library: &Rc<Library>, music: &Path) {
    let window = open(library, &[1, 2]);
    wait_for(|| is_offered(&window, "Rip 2 Songs"));
    let [album, artist] = [0, 1].map(|index| entry(&window, index));
    assert_eq!(
        [album.text(), artist.text()],
        ["PAPER LANTERNS", "ADA FERN"]
    );
    assert_eq!(chosen(&window, "Names"), "Albums");
    assert!(check(&window, INCOMING).is_active());
    let place = |path: &str| path.replace('/', std::path::MAIN_SEPARATOR_STR);
    let first = place("incoming/ADA FERN/PAPER LANTERNS/01. ADA FERN - GLASS HARBOR.flac");
    assert!(says(&window, &first));
    album.set_text("Paper Lanterns");
    artist.set_text("Ada Fern");
    assert!(!is_offered(&window, "Rip"), "it is not taken yet");
    wait_for(|| is_offered(&window, "Rip 2 Songs"));
    let first = place("incoming/Ada Fern/Paper Lanterns/01. Ada Fern - GLASS HARBOR.flac");
    assert!(says(&window, &first));
    assert!(says(&window, "0:03"));
    wait_for(|| place_of(&window, &first)[2] > 1.0);
    let before = place_of(&window, &first);
    press(&window, "Rip 2 Songs");
    wait_for(|| says(&window, "2 songs were ripped."));
    assert_eq!(place_of(&window, &first), before, "nothing has moved");
    assert!(says(&window, "✓ Two readings are the same"));
    let doubt = "No two of 5 readings agree at 0:01";
    assert!(says(&window, &format!("⚠ {doubt}")));
    assert!(says(
        &window,
        "1 song has places where the sound is uncertain or missing"
    ));
    press(&window, "Close");
    wait_for(|| !window.is_visible());
    wait_for_library(library, 2, 0);
    let song = read(&music.join(first));
    assert_eq!(song.properties.duration().as_secs(), 2);
    for (field, value) in [
        (Field::Title, "GLASS HARBOR"),
        (Field::Artist, "Ada Fern"),
        (Field::AlbumArtist, "Ada Fern"),
        (Field::Album, "Paper Lanterns"),
        (Field::TrackNumber, "1"),
    ] {
        assert_eq!(song.fields[&field], [value], "{field:?}");
    }
}

/// **Rename Files** moves an album out of the folder for new files with its cover, and back.
fn into_the_collection(library: &Rc<Library>, music: &Path) {
    let album = "Ada Fern/Paper Lanterns";
    let songs = ["01. Ada Fern - GLASS HARBOR", "02. Ada Fern - Track 02"];
    let songs = songs.map(|song| format!("{song}.flac"));
    let cover = music.join("incoming").join(album).join("cover.jpg");
    fs::write(cover, "picture").unwrap();
    let [first, second] = &songs;
    let all = |folder: &str| [first, second, "cover.jpg"].map(|file| format!("{folder}/{file}"));
    let new = all(&format!("incoming/{album}"));
    assert_eq!(renaming::files(music), new);
    library.navigation.select(&Target::All);
    wait_for(|| names(library).len() == 2);
    let window = renaming::open(library, &[first, second]);
    // **Albums** comes after **Loose Tracks**.
    choice(&window, "Template").set_selected(1);
    renaming::finish(library, &window, "Move 2 Files");
    let sorted = renaming::files(music);
    assert_eq!(sorted.len(), 3);
    assert!(
        sorted.iter().all(|file| file.starts_with(album)),
        "{sorted:?}"
    );
    assert!(music.join("incoming").is_dir());
    assert_eq!(fs::read_dir(music.join("incoming")).unwrap().count(), 0);

    let shown = names(library);
    let shown: Vec<_> = shown.iter().map(String::as_str).collect();
    let window = renaming::open(library, &shown);
    renaming::finish(library, &window, "_Undo Last Rename");
    assert_eq!(renaming::files(music), new);
    wait_for_library(library, 2, 0);
}

/// A look-up is for the whole disc, also if only some of its songs are ripped. The choices of the last
/// time are there again.
fn with_a_look_up(library: &Rc<Library>, music: &Path) {
    // That is about other files.
    let before = library.custom_tags.current();
    let mut custom = before.clone();
    let mut rules = custom.rules().clone();
    rules.choose(Format::Flac, Location::Vorbis, Use::Ignore);
    custom.set_rules(rules);
    library.custom_tags.replace(&custom).unwrap();
    let window = open(library, &[2]);
    // On Windows, where the case of a name does not matter, there is such a file already.
    wait_for(|| says(&window, "02. ADA FERN - Track 02.flac"));
    let format = widgets::<gtk::DropDown>(&window).remove(0);
    // What was just typed counts, also with a space after it.
    entry(&window, 1).set_text("Ada ");
    format.set_selected(1);
    wait_for(|| says(&window, "02. Ada - Track 02.mp3"));
    assert_eq!(entry(&window, 1).text(), "Ada ");
    choose(&window, "Names", "Loose Tracks");
    // A folder for the album is only made among other new files. This is the library folder itself.
    check(&window, ELSEWHERE).set_active(true);
    check(&window, AGAIN).set_active(false);
    let treble = check(&window, TREBLE);
    assert!(treble.is_visible() && treble.is_active());
    treble.set_active(false);
    let worker = lookup::server();
    press(&window, "Look _Up Tags");
    lookup::choose_for("Look Up Tags for 3 Songs", "Match in Track Order");
    worker.join().unwrap();
    wait_for(|| entry(&window, 0).text() == "Paper Lanterns");
    // The test swaps the first two songs.
    wait_for(|| says(&window, "Glass Harbor.mp3"));
    press(&window, "Rip 1 Song");
    wait_for(|| says(&window, "1 song was ripped."));
    assert!(says(&window, "✓ Read once"));
    press(&window, "Close");
    wait_for(|| !window.is_visible());
    wait_for_library(library, 3, 0);
    let mut files = fs::read_dir(music).unwrap().flatten();
    let file = files.find(|file| file.path().extension().is_some_and(|end| end == "mp3"));
    let file = file.unwrap().path();
    let song = read(&file);
    let mut covers = 0;
    pictures::read(&file, |_, _| covers += 1).unwrap();
    assert_eq!(covers, 1);
    assert_eq!(song.fields[&Field::Title], ["Glass Harbor"]);
    assert_eq!(song.fields[&Field::Album], ["Paper Lanterns"]);

    let window = open(library, &[2]);
    wait_for(|| says(&window, "ADA FERN - Track 02.mp3"));
    assert_eq!(chosen(&window, "Names"), "Loose Tracks");
    assert!(check(&window, ELSEWHERE).is_active());
    assert!(!check(&window, AGAIN).is_active());
    assert!(!check(&window, TREBLE).is_active());
    close(&window);
    library.custom_tags.replace(&before).unwrap();
}

/// A release also lists what is no song of the CD.
fn with_a_hidden_song(library: &Rc<Library>) {
    let window = open(library, &[1]);
    wait_for(|| is_offered(&window, "Rip 1 Song"));
    let mut checks = widgets::<gtk::CheckButton>(&window).into_iter();
    let treble = checks.find(|check| check.label().as_deref() == Some(TREBLE));
    assert!(!treble.unwrap().is_visible(), "the first song has no mark");
    let worker = lookup::serve(None, true);
    press(&window, "Look _Up Tags");
    let found = lookup::find("Look Up Tags for 3 Songs");
    worker.join().unwrap();
    press(&found, "Match in Track Order");
    let picks = widgets::<gtk::DropDown>(&found);
    // The first choice is none, and the second one is the hidden song.
    let picks: Vec<_> = picks.iter().map(gtk::DropDown::selected).collect();
    assert_eq!(picks, [2, 3, 4]);
    close(&found);
    close(&window);
}

/// The songs with another artist keep that, also if the one of the album is the same for a moment.
fn with_two_artists(library: &Rc<Library>, texts: &Path) {
    write_texts(texts, ["ADA FERN", "", "Ada", "ADA FERN"]);
    insert([2, 3, 1], texts);
    let window = open(library, &[1, 2, 3]);
    let has = |names: [&str; 3]| {
        names
            .iter()
            .all(|name| says(&window, &format!("{name}.mp3")))
    };
    let last = "Ada - THE FERRY HOME";
    wait_for(|| has(["ADA FERN - GLASS HARBOR", "ADA FERN - Track 02", last]));
    for typed in ["Ada", "Ada Fern"] {
        entry(&window, 1).set_text(typed);
        let [one, two] = ["GLASS HARBOR", "Track 02"].map(|title| format!("{typed} - {title}"));
        wait_for(|| has([&one, &two, last]));
    }
    close(&window);
}

/// Ripping that is stopped leaves nothing behind.
fn stopped(library: &Rc<Library>, music: &Path) {
    // The drive takes seconds for this.
    insert([60, 1, 1], music);
    let files = || fs::read_dir(music).unwrap().count();
    let before = files();
    let window = open(library, &[1, 3]);
    press(&window, "Rip 2 Songs");
    press(&window, "Stop");
    wait_for(|| says(&window, "Stopped. 0 songs were ripped."));
    close(&window);
    assert_eq!(files(), before);
}

/// Leave the choices as earlier versions did, which only kept the folder.
fn as_before(choices: &Path, folder: &Path) {
    let folder = folder.to_str().unwrap().replace('\\', "\\\\");
    fs::write(choices, format!("[Rip Songs]\nfolder={folder}\n")).unwrap();
}

/// Earlier versions kept the library folder without the user choosing it, so new files go to the
/// folder for them in there. Any other folder was chosen, and stays.
fn after_an_update(library: &Rc<Library>, choices: &Path, music: &Path) {
    let chosen = music.with_file_name("Chosen");
    fs::create_dir(&chosen).unwrap();
    for (folder, option) in [(music, INCOMING), (&*chosen, ELSEWHERE)] {
        as_before(choices, folder);
        // The others are in there already on Windows, where the case of a name does not matter.
        let window = open(library, &[3]);
        wait_for(|| is_offered(&window, "Rip 1 Song"));
        assert!(check(&window, option).is_active(), "{option}");
        assert!(says(&window, folder.to_str().unwrap()));
        close(&window);
    }
}

/// A CD belongs to no library folder, so the user chooses one, which is there again the next time.
fn with_several_library_folders(library: &Rc<Library>, choices: &Path, [music, talks]: [&Path; 2]) {
    fs::create_dir(talks).unwrap();
    library.show_folder(talks.to_owned());
    wait_for(|| library.state.borrow().roots.len() == 2);
    let label = "_In the folder “incoming” of the library folder";
    let folders = |window: &gtk::Window| {
        let lists = widgets::<gtk::DropDown>(window).into_iter();
        let mut shown = lists.filter(WidgetExt::is_mapped);
        shown.nth(1).unwrap()
    };
    let window = open(library, &[1]);
    wait_for(|| is_offered(&window, "Rip 1 Song"));
    assert!(!check(&window, label).is_active());
    let before = renaming::files(music);
    // This chooses the folder for new files as well.
    folders(&window).set_selected(1);
    assert!(check(&window, label).is_active());
    press(&window, "Rip 1 Song");
    wait_for(|| says(&window, "1 song was ripped."));
    close(&window);
    let song = "incoming/ADA FERN/PAPER LANTERNS/01. ADA FERN - GLASS HARBOR.flac";
    assert_eq!(renaming::files(talks), [song]);
    assert_eq!(renaming::files(music), before);
    let window = open(library, &[1]);
    wait_for(|| says(&window, "There is a file"));
    assert!(check(&window, label).is_active());
    assert_eq!(folders(&window).selected(), 1);
    close(&window);
    // It does not have to be the first one after an update either.
    as_before(choices, talks);
    let window = open(library, &[1]);
    assert!(check(&window, label).is_active());
    assert_eq!(folders(&window).selected(), 1);
    close(&window);
}

/// Without a library folder, there is no folder for new files either.
fn without_a_library_folder(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let (window, library) = build(app, &paths(dir.path()), None);
    window.present();
    let rip = open(&library, &[1]);
    assert!(!check(&rip, INCOMING).is_sensitive());
    assert!(check(&rip, ELSEWHERE).is_active());
    close(&rip);
    window.close();
    wait_for(|| !window.is_visible());
}

/// The reason is there in place of the songs.
fn without_a_disc(library: &Rc<Library>) {
    DISC.set(Some(Arc::new(|| Err("no disc".to_owned()))));
    let window = open(library, &[1]);
    wait_for(|| says(&window, "The CD cannot be read: no disc."));
    assert!(!is_offered(&window, "Rip"));
    assert!(!is_offered(&window, "Look _Up Tags"));
    close(&window);
}
