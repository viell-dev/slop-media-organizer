//! The list of problem files in a library with more of them than fit in view.

use std::fs;

use gtk::prelude::*;
use slop_media_organizer::{grid::Grid, library::Scope};

use super::{Paths, RecordId, activate, build, problems_window, row, selected, wait_for};
use crate::ui::canvas::input;

/// The number of unreadable files, several times what fits in either list.
const FILES: u32 = 120;

/// Show in Library scrolls to a file far below the rows in view. A list that may show fewer
/// files than have a problem says so.
pub(super) fn show_far_file(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    for index in 1..=FILES {
        fs::write(music.join(format!("{index}.mp3")), b"not audio").unwrap();
    }
    let paths = Paths {
        database: dir.path().join("data/library.sqlite3"),
        columns: dir.path().join("config/library-columns.ini"),
        editor_columns: dir.path().join("config/columns.ini"),
        places: super::places(dir.path()),
    };
    let (window, library) = build(app, &paths, Some(music));
    window.present();
    let counts = format!("{FILES} could not be read");
    wait_for(|| library.problems.label().as_deref() == Some(counts.as_str()));
    wait_for(|| library.state.borrow().pending.is_empty());
    assert!(matches!(
        library.navigation.scope(),
        Some(Scope::Folder { .. })
    ));
    let target = format!("{FILES}.mp3");
    wait_for(|| library.canvas.height() > 0);
    assert!(!input::row_in_view(&library.canvas, row(&library, &target)));

    activate(&library, "problem-files");
    let (problems, list, show) = problems_window();
    wait_for(|| list.height() > 0);
    assert_eq!(list.read_grid(Grid::rows), FILES);
    let note = |list: &gtk::Widget| {
        let body = list.ancestor(gtk::ScrolledWindow::static_type()).unwrap();
        let controls = body.next_sibling().unwrap();
        controls.first_child().and_downcast::<gtk::Label>().unwrap()
    };
    let text = note(list.upcast_ref()).text();
    assert!(text.starts_with("120 files are missing or"), "{text}");
    list.with_grid(|grid| grid.select_records([RecordId(FILES - 1)], None));
    wait_for(|| show.is_sensitive());
    show.emit_clicked();
    wait_for(|| !problems.is_visible());
    assert_eq!(selected(&library), [target.as_str()]);
    wait_for(|| input::row_in_view(&library.canvas, row(&library, &target)));

    library.state.borrow_mut().max_rows = 3;
    activate(&library, "problem-files");
    let (problems, list, _) = problems_window();
    assert_eq!(list.read_grid(Grid::rows), 3);
    let text = note(list.upcast_ref()).text();
    assert!(
        text.starts_with("This list has the first 3 of 120 files that are missing or"),
        "{text}"
    );
    problems.close();
    wait_for(|| !problems.is_visible());
    window.close();
    wait_for(|| !window.is_visible());
}
