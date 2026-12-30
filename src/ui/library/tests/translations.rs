//! Open the main window with long, conspicuous translations.

use super::*;
use crate::ui::testing::unmarked;

pub(in crate::ui) fn translate(app: &gtk::Application) {
    media_organizer::translation::start_test_language(include_str!(
        "../../../../po/media-organizer.pot"
    ));
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| library.welcome.is_visible() && library.state.borrow().is_idle());

    let (marked, mut missing) = unmarked(&window);
    assert!(marked >= 18, "only saw {marked} texts in the test language");
    missing.retain(|text| !UNTRANSLATED.contains(&text.as_str()));
    assert!(missing.is_empty(), "unmarked texts: {missing:?}");

    let music = dir.path().join("Music {name}");
    fs::create_dir(&music).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac"),
        music.join("a.flac"),
    )
    .unwrap();
    library.show_folder(music);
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
    window.close();
    wait_for(|| !window.is_visible());
}

// The app name, shortcuts and values, and the texts of panels still to be translated.
// Remove the latter as each panel gets its marks.
const UNTRANSLATED: &[&str] = &[
    "100%",
    "Album",
    "Album artist",
    "Artist",
    "Bars",
    "Close Video",
    "Crossfade: 5 seconds",
    "Dots",
    "Equalizer: off",
    "Every file in My Library",
    "Every file of every library",
    "F11",
    "Favorite",
    "Fire",
    "Folders on this computer and its drives, outside the library",
    "Fullscreen",
    "Genre",
    "Label",
    "Lyrics",
    "Media Organizer",
    "Mist",
    "Mute (Ctrl+M)",
    "My Library",
    "Next (Ctrl+N)",
    "Not rated",
    "Nothing was played yet.",
    "Play (Ctrl+P)",
    "Previous (Ctrl+B)",
    "Rating",
    "Recording year",
    "Release type",
    "Release year",
    "Repeat: off (Ctrl+L)",
    "Shuffle (Ctrl+U)",
    "Star",
    "Stop (Ctrl+Shift+P)",
    "Style",
    "The favorites of every library",
    "The files of every library by album",
    "The files of every library by album artist",
    "The files of every library by artist",
    "The files of every library by genre",
    "The files of every library by label",
    "The files of every library by rating",
    "The files of every library by recording year",
    "The files of every library by release type",
    "The files of every library by release year",
    "The files of every library by title",
    "The playlist is empty. Select files and press Ctrl+Enter to add them.",
    "Theater Mode",
    "Theater mode",
    "This device",
    "Title",
    "Video",
    "Video menu",
    "Visualizer (or the picture of a video)",
    "Wave",
    "Whirl",
];
