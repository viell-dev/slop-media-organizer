//! The list of issues in a library with more of them than fit in view.

use std::fs;

use gtk::prelude::*;
use slop_media_organizer::library::Scope;

use super::{build, paths, row, selected, settled, wait_for};
use crate::ui::{canvas::input, issues};

/// The number of unreadable files, several times what fits in either list.
const FILES: u32 = 120;

/// Show in List scrolls to a file far below the rows in view. A list that may show fewer issues
/// than there are says so.
pub(super) fn show_far_file(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    for index in 1..=FILES {
        fs::write(music.join(format!("{index}.mp3")), b"not audio").unwrap();
    }
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music));
    window.present();
    wait_for(|| settled(&library, FILES as usize, FILES as usize));
    assert!(matches!(
        library.navigation.scope(),
        Some(Scope::Folder { .. })
    ));
    let target = format!("{FILES}.mp3");
    wait_for(|| library.canvas.height() > 0);
    assert!(!input::row_in_view(&library.canvas, row(&library, &target)));

    library.issues.widget.emit_clicked();
    let opened = issues::Opened::wait();
    let issues = opened.issues();
    assert_eq!(issues.len(), FILES as usize);
    assert_eq!(opened.note.text(), "120 issues");
    let title = format!("Failed to read: {target}");
    let position = issues.iter().position(|issue| issue[0] == title).unwrap();
    opened.select(u32::try_from(position).unwrap());
    opened.show.emit_clicked();
    wait_for(|| !opened.window.is_visible());
    assert_eq!(selected(&library), [target.as_str()]);
    wait_for(|| input::row_in_view(&library.canvas, row(&library, &target)));

    library.state.borrow_mut().max_rows = 3;
    library.issues.widget.emit_clicked();
    let opened = issues::Opened::wait();
    assert_eq!(opened.issues().len(), 3);
    assert_eq!(opened.note.text(), "The first 3 of 120 issues");
    opened.window.close();
    wait_for(|| !opened.window.is_visible());
    window.close();
    wait_for(|| !window.is_visible());
}
