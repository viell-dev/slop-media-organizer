//! Two library folders with the same name are told apart as long as both are there.

use std::{fs, path::Path};

use gtk::prelude::*;
use media_organizer::{
    folder::Column,
    grid::{CellId, FieldId, Grid},
};

use super::{activate, build, enabled, field, paths, respond, settled, tree, wait_for};
use crate::ui::{canvas::Canvas, library::Target};

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    let music = |above: &str| {
        let music = dir.path().join(above).join("Music");
        fs::create_dir_all(music.join("Ada")).unwrap();
        fs::copy(&fixture, music.join("Ada/a.flac")).unwrap();
        music
    };
    let (window, library) = build(app, &paths(dir.path()), Some(music("old")));
    window.present();
    wait_for(|| settled(&library, 1, 0));
    let navigation = &library.navigation;
    assert_eq!(navigation.name(), "Music");
    navigation.expand(1, "Music", true);
    let songs = &library.player.playlist.canvas;
    library.canvas.with_grid(Grid::select_all);
    wait_for(|| enabled(&library, "add-to-playlist"));
    activate(&library, "add-to-playlist");
    // Sorted by a column that has the names, which puts the folder added last first.
    let folder = field(Column::Folder);
    let sorting = [(folder, false)];
    library.canvas.with_grid(|grid| grid.set_sorting(sorting));
    let shown = [&library.canvas, songs].map(|canvas| folders(canvas, folder));
    assert_eq!(shown, [["Music/Ada"]; 2]);

    let new = music("new");
    assert!(navigation.select(&Target::All));
    library.show_folder(new.clone());
    wait_for(|| settled(&library, 2, 0));
    wait_for(|| navigation.name() == "Music (new)");
    let both = [(1, "Music (old)"), (2, "Ada"), (1, "Music (new)")];
    assert_eq!(navigation.rows(), tree(&both, &[]), "one stays expanded");
    assert_eq!(folders(songs, folder), ["Music (old)/Ada"]);
    assert!(navigation.select(&Target::All));
    let longer = ["Music (new)/Ada", "Music (old)/Ada"];
    wait_for(|| folders(&library.canvas, folder) == longer);

    let remove = library.action("remove-from-library").unwrap();
    remove.activate(Some(&new.to_variant()));
    respond("Remove from Library");
    wait_for(|| settled(&library, 1, 0));
    assert_eq!(navigation.rows(), tree(&[(1, "Music"), (2, "Ada")], &[]));
    let shown = [&library.canvas, songs].map(|canvas| folders(canvas, folder));
    assert_eq!(shown, [["Music/Ada"]; 2]);
    window.close();
    wait_for(|| !window.is_visible());
}

/// What the files have in the column **Folder**, from the first row.
fn folders(canvas: &Canvas, field: FieldId) -> Vec<String> {
    canvas.read_grid(|grid| {
        let records = (0..grid.rows()).map(|row| grid.record_at(row).unwrap());
        let texts = records.map(|record| grid.value(CellId { record, field }).replace('\\', "/"));
        texts.collect()
    })
}
