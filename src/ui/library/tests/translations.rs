//! Open the main window with long, conspicuous translations. Inspect the heading, toolbar,
//! welcome and status lines. The contents of the panels and the grid have their own texts.

use super::*;

pub(in crate::ui) fn translate(app: &gtk::Application) {
    media_organizer::translation::start_test_language(include_str!(
        "../../../../po/media-organizer.pot"
    ));
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| library.welcome.is_visible() && library.state.borrow().is_idle());

    let panel = widgets::<gtk::Box>(&window)
        .into_iter()
        .find(|widget| widget.has_css_class("files-panel"))
        .unwrap();
    let mut missing = Vec::new();
    let mut checked = 0;
    let mut check = |text: &str| {
        if !text.is_empty() {
            checked += 1;
            if !text.starts_with('⟦') || !text.ends_with('⟧') {
                missing.push(text.to_owned());
            }
        }
    };
    let mut child = panel.first_child();
    while let Some(widget) = child {
        child = widget.next_sibling();
        let area = if widget.is::<gtk::Overlay>() {
            library.welcome.upcast_ref()
        } else {
            &widget
        };
        for label in widgets::<gtk::Label>(area) {
            check(&label.text());
        }
        for button in widgets::<gtk::Button>(area) {
            if let Some(tip) = button.tooltip_text() {
                check(&tip);
            }
        }
    }
    check(&library.search.placeholder_text().unwrap());
    check(&library.search.tooltip_text().unwrap());
    assert!(missing.is_empty(), "unmarked texts: {missing:#?}");
    assert!(checked >= 18, "only saw {checked} texts");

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
