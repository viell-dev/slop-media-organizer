//! Open the main window with long, conspicuous translations.

mod converting;
mod dialogs;
mod editing;
mod renaming;

use super::*;
use crate::ui::testing::{unmarked, unmarked_in_menu};

pub(in crate::ui) fn translate(app: &gtk::Application) {
    media_organizer::translation::start_test_language(include_str!(
        "../../../../po/media-organizer.pot"
    ));
    names_and_keys();
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    // The settings then show every page.
    fs::create_dir_all(paths.settings.parent().unwrap()).unwrap();
    fs::write(&paths.settings, "[Advanced]\nunlocked=true\n").unwrap();
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| library.welcome.is_visible() && library.state.borrow().is_idle());
    check("the empty window", unmarked(&window), 60);

    let music = dir.path().join("Music {name}");
    fs::create_dir(&music).unwrap();
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let file = music.join("a.flac");
    fs::copy(tests.join("playback/silence.flac"), &file).unwrap();
    tag_settings::add_cover(&file);
    tags::write(&file, &editing::tags(), &Custom::default()).unwrap();
    fs::write(music.join("a.lrc"), "La la").unwrap();
    library.show_folder(music.clone());
    wait_for_library(&library, 1, 0);
    wait_or_tell(
        || {
            library
                .summary
                .text()
                .starts_with("⟦Music {name} · ⟦1 file")
        },
        || library.summary.text().to_string(),
    );
    editing::windows(window.upcast_ref(), &library, &paths.wizard);
    song(&window, &library);
    navigation(&library, &music);
    pictures(&window, &library);
    // Once a menu was open, the window has its texts.
    lists(&library);
    window.close();
    wait_for(|| !window.is_visible());
    dialogs::open_all(app);
    converting::open_all(app);
    renaming::open_all(app);
}

/// A translation changes the label, even in a template, without changing its meaning.
fn names_and_keys() {
    use media_organizer::{
        folder::{Columns, names},
        languages,
        rename::Value,
        tags::{CustomId, CustomTag, DatePart, pictures, release},
    };

    let mut custom = Custom::default();
    let id = CustomId(1);
    custom.insert(CustomTag::named(id, "Studio note"));
    let columns = Columns::new(custom.clone());
    for tag in Field::ALL {
        let name = tag.display_name();
        assert!(name.starts_with('⟦'), "{name}");
        assert_eq!(Field::from_key(&tag.key()), Some(tag));
        assert_eq!(custom.english_name(tag), tag.english_name());
        assert!(!tag.english_name().contains('⟦'));
        if let Some(field) = columns.field(Column::Tag(tag)) {
            assert_eq!(columns.title(field), name);
        }
        if let Some(short) = tag.display_short_name() {
            assert!(short.starts_with('⟦'), "{short}");
        }
    }
    let error = tags::Error::InvalidValue {
        field: Field::Artist,
        reason: "Test",
    };
    let message = error.describe(&custom);
    assert!(message.contains(Field::Artist.display_name()) && message.contains("Test"));
    assert_eq!(error.to_string(), "Artist: Test");
    let note = Field::Custom(id);
    assert_eq!(custom.display_name(note), "Studio note");
    let placeholder = |tag| {
        names::placeholders(&custom)
            .find(|(t, _)| *t == tag)
            .unwrap()
            .1
    };
    assert_eq!(placeholder(Field::AlbumArtist), "%albumartist%");
    assert_eq!(placeholder(note), "%studionote%");
    for value in [
        Value::Tag(Field::Title),
        Value::DatePart(Field::ReleaseDate, DatePart::Year),
    ] {
        assert!(value.title(&custom).starts_with('⟦'));
        assert!(!value.key().contains('⟦'));
        assert_eq!(Value::from_key(&value.key()), Some(value));
    }

    assert_eq!(release::english_names(&["live; album"]), ["Album", "Live"]);
    assert!(release::display_name("Album").starts_with('⟦'));
    let choice = release::display_value("album");
    assert!(choice.contains(release::display_name("Album")) && choice.contains("(album)"));
    assert_eq!(release::display_name("My type"), "My type");
    let picture = pictures::display_text("Cover (front) (+2)");
    assert!(picture.starts_with("⟦Cover (front)") && picture.ends_with("⟧ (+2)"));
    assert!(pictures::display_text("Image").starts_with('⟦'));
    for own in ["", "My picture", "My picture (+2)"] {
        assert_eq!(pictures::display_text(own), own);
    }
    assert_eq!(languages::english_name("en-US"), Some("English"));
    assert_eq!(languages::long("en-US"), Some("eng"));
    let language = languages::display_name("en-US");
    assert!(language.starts_with('⟦') && language.contains("en-US"));
    assert_eq!(languages::display_name("xyz"), "xyz");
}

/// Everything that a window or a menu says is in the test language, and there are at least this
/// many such texts, so that a test which looks at the wrong place fails.
#[track_caller]
fn check(place: &str, texts: (usize, Vec<String>), least: usize) {
    check_except(place, texts, least, |_| false);
}

/// The same with other texts that `is_known` lets pass.
#[track_caller]
fn check_except(
    place: &str,
    (marked, mut missing): (usize, Vec<String>),
    least: usize,
    is_known: impl Fn(&str) -> bool,
) {
    // Numbers, times, paths and the languages in their lists are the same in every language. Values
    // can stand side by side.
    let is_value = |text: &str| {
        !text.contains(char::is_alphabetic)
            || (text.starts_with('⟦') && text.ends_with('⟧'))
            || Path::new(text).is_absolute()
            || Language::ALL.iter().any(|language| language.name == text)
            || [UNTRANSLATED, GTK, VALUES]
                .iter()
                .any(|texts| texts.contains(&text))
            || is_known(text)
    };
    missing.retain(|text| !text.split(" · ").all(is_value));
    assert!(missing.is_empty(), "unmarked texts of {place}: {missing:?}");
    assert!(marked >= least, "only {marked} texts of {place}");
}

/// A song that plays, in the list, the playlist and Now Playing.
fn song(window: &gtk::ApplicationWindow, library: &Library) {
    let player = &library.player;
    input::double_click_row(&library.canvas, 0);
    wait_for(|| player.now_playing.lyrics.source().is_some());
    wait_for(|| player.time.text().starts_with("0:01 / "));
    wait_for(|| enabled(library, "add-to-playlist"));
    activate(library, "add-to-playlist");
    wait_for(|| player.playlist.canvas.read_grid(Grid::rows) == 1);
    check("the window with a song", unmarked(window), 60);
    // The other states of the buttons.
    for command in ["play-pause", "repeat", "shuffle", "crossfade", "stop"] {
        activate(library, command);
        check(command, unmarked(window), 60);
    }
}

/// The menus of the lists. The commands for the columns come after those looked at here.
fn lists(library: &Library) {
    for (place, canvas, least) in [
        ("the menu of a file", &library.canvas, 10),
        ("the menu of a song", &library.player.playlist.canvas, 7),
    ] {
        let menu = input::right_click_row(canvas, 0);
        let commands = menu.menu_model().unwrap().item_link(0, "section").unwrap();
        check(place, unmarked_in_menu(&commands), least);
        menu.popdown();
    }
}

/// The menus of the libraries, of a folder in one and of a folder outside them.
fn navigation(library: &Library, music: &Path) {
    let state = library.state.borrow();
    let folder = |path: &str| Target::Folder {
        root: state.roots[0].id,
        path: path.into(),
    };
    for (target, least) in [
        (Target::Library(state.libraries[0].id), 5),
        (folder(""), 5),
        (folder("Album"), 5),
        (Target::Place(music.to_owned()), 5),
        (Target::Place(music.join("..")), 5),
    ] {
        let menu = state.menu(&target, true).unwrap();
        check(&format!("{target:?}"), unmarked_in_menu(&menu), least);
    }
}

fn has_chapters(menu: &gio::MenuModel) -> bool {
    let (_, missing) = unmarked_in_menu(menu);
    missing.iter().any(|text| text.starts_with("Second song"))
}

/// The visualizer and a video, with their menus.
fn pictures(window: &gtk::ApplicationWindow, library: &Library) {
    let video = &library.player.video;
    let menus = || {
        let buttons = widgets::<gtk::MenuButton>(&video.panel).into_iter();
        let buttons = buttons.filter(gtk::MenuButton::is_visible);
        buttons.filter_map(|button| button.menu_model())
    };
    library.player.picture.emit_clicked();
    wait_for(|| video.visualizer.is_mapped());
    check("the visualizer", unmarked(window), 60);
    for menu in menus() {
        check("the menu of the visualizer", unmarked_in_menu(&menu), 9);
    }
    super::video::play(library, "playback/concert.mkv");
    wait_for(|| video.shows());
    activate(library, "play-pause");
    wait_for(|| menus().any(|menu| has_chapters(&menu)));
    check("the window with a video", unmarked(window), 60);
    for menu in menus() {
        check("the menu of the video", unmarked_in_menu(&menu), 7);
    }
}

// The app name, a shortcut, formats, the name of the first library, which is in the index, and the
// technical details of a file that cannot be read.
const UNTRANSLATED: &[&str] = &[
    "Cannot read audio metadata: no format could be determined from the provided file",
    "F11",
    "FLAC",
    "MP3",
    "Media Organizer",
    "My Library",
];

// GTK translates these itself, which has no test language: the button of a message without another
// one, and what a list to choose from has while it is closed.
const GTK: &[&str] = &["Close", "_Close", "(None)", "Search…"];

// What the files of this test have in them.
const VALUES: &[&str] = &[
    "AC3 5.1",
    "Books",
    "FLAC ⟦stereo··⟧",
    "First__song",
    "First_song",
    "Hall",
    "La la",
    "Music",
    "Music {name}",
    "Second song",
];
