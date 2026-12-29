//! **Remove from Library** for files that are not in their place.

use std::{fs, path::Path};

use gtk::prelude::*;

use super::{
    Library, Target, activate, build, deleting::songs, input, names, paths, play::tag, playlist,
    refresh, respond, row, wait_for, wait_for_library, widgets,
};

/// What the menu of a file offers to take away, with all files selected.
fn offers(library: &Library, name: &str) -> Vec<String> {
    let canvas = &library.canvas;
    canvas.activate_action("grid.select-all", None).unwrap();
    let menu = input::right_click_row(canvas, row(library, name));
    let items = menu.menu_model().unwrap();
    let items = items.item_link(0, "section").unwrap_or(items);
    menu.popdown();
    let label = |item| items.item_attribute_value(item, "label", None)?.get();
    let labels = (0..items.n_items()).filter_map(label);
    labels
        .filter(|label: &String| label.starts_with("Remove") || label.starts_with("Delete"))
        .collect()
}

/// Give this answer to the question whether to remove unavailable files, once it has this detail.
pub(super) fn answer(library: &Library, files: &str, detail: &str, answer: &str) {
    activate(library, "forget-files");
    let question = format!("Remove {files} from the library?");
    let texts = || {
        let windows = gtk::Window::list_toplevels().into_iter();
        let windows = windows.filter(WidgetExt::is_visible);
        let labels = windows.flat_map(|window| widgets::<gtk::Label>(&window));
        labels.map(|label| label.text()).collect::<Vec<_>>()
    };
    wait_for(|| texts().iter().any(|text| *text == question));
    let texts = texts();
    assert!(texts.iter().any(|text| text == detail), "{texts:?}");
    respond(answer);
}

/// Remove a file that is missing and one on a drive that is away, but not the one that is there.
pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let [music, share, away] = ["Music", "Share", "Away"].map(|name| dir.path().join(name));
    let [a, b, c] = [
        music.join("a.flac"),
        music.join("b.flac"),
        share.join("c.flac"),
    ];
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    for file in [&a, &b, &c] {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::copy(&fixture, file).unwrap();
        tag(file, "Tide");
    }
    let (window, library) = build(app, &paths(dir.path()), Some(music));
    window.present();
    wait_for_library(&library, 2, 0);
    library.show_folder(share.clone());
    wait_for_library(&library, 3, 0);
    assert!(library.navigation.select(&Target::All));
    wait_for(|| names(&library) == ["a.flac", "b.flac", "c.flac"]);
    playlist::add(&library, &["c.flac"]);
    assert_eq!(offers(&library, "a.flac"), ["Delete 3 Files"]);

    fs::remove_file(&b).unwrap();
    fs::rename(&share, &away).unwrap();
    refresh(&library);
    // The folder that is away is an issue.
    wait_for_library(&library, 3, 1);
    let both = "Remove 2 Files from Library";
    assert_eq!(offers(&library, "a.flac"), [both, "Delete 3 Files"]);
    let detail = "The library forgets these files. Nothing on your drives changes.\n\n1 file is \
                  not reachable at the moment, and comes back with the next refresh once the \
                  drive is there.";
    let files = "2 unavailable files";
    answer(&library, files, detail, "Cancel");
    library.navigation.choose_below(&["Unavailable files"]);
    wait_for(|| library.summary.text() == "Unavailable files · 2 of 2 files selected");
    assert_eq!(offers(&library, "b.flac"), [both, "Delete 2 Files"]);
    answer(&library, files, detail, "Remove from Library");
    wait_for(|| library.summary.text() == "Entire collection · 1 file");
    wait_for_library(&library, 1, 1);
    assert_eq!(offers(&library, "a.flac"), ["Delete 1 File"]);
    assert_eq!(songs(&library), [c]);

    fs::rename(&away, &share).unwrap();
    refresh(&library);
    wait_for_library(&library, 2, 0);
    assert_eq!(names(&library), ["a.flac", "c.flac"]);
    window.close();
    wait_for(|| !window.is_visible());
}
