//! Open the main window with long, conspicuous translations.

use super::*;
use crate::ui::testing::unmarked;

pub(in crate::ui) fn translate(app: &gtk::Application) {
    media_organizer::translation::start_test_language(include_str!(
        "../../../../po/media-organizer.pot"
    ));
    names_and_keys();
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

/// A translation changes the label, even in a template, without changing its meaning.
fn names_and_keys() {
    use media_organizer::{
        folder::{Columns, names},
        languages,
        rename::Value,
        tags::{CustomId, CustomTag, DatePart, release},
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
    assert!(
        error
            .describe(&custom)
            .starts_with(Field::Artist.display_name())
    );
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
    assert_eq!(languages::english_name("en-US"), Some("English"));
    assert_eq!(languages::long("en-US"), Some("eng"));
    let language = languages::display_name("en-US");
    assert!(language.starts_with('⟦') && language.contains("en-US"));
    assert_eq!(languages::display_name("xyz"), "xyz");
}

// The app name, shortcuts and values, and the texts of panels still to be translated.
// Remove the latter as each panel gets its marks.
const UNTRANSLATED: &[&str] = &[
    "100%",
    "Bars",
    "Close Video",
    "Crossfade: 5 seconds",
    "Dots",
    "Equalizer: off",
    "Every file in My Library",
    "Every file of every library",
    "F11",
    "Fire",
    "Folders on this computer and its drives, outside the library",
    "Fullscreen",
    "Media Organizer",
    "Mist",
    "Mute (Ctrl+M)",
    "My Library",
    "Next (Ctrl+N)",
    "Not rated",
    "Nothing was played yet.",
    "Play (Ctrl+P)",
    "Previous (Ctrl+B)",
    "Repeat: off (Ctrl+L)",
    "Shuffle (Ctrl+U)",
    "Star",
    "Stop (Ctrl+Shift+P)",
    "Style",
    "The playlist is empty. Select files and press Ctrl+Enter to add them.",
    "Theater Mode",
    "Theater mode",
    "This device",
    "Video",
    "Video menu",
    "Visualizer (or the picture of a video)",
    "Wave",
    "Whirl",
];
