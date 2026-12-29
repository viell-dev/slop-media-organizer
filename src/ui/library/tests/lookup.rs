//! Exercise the same search and matching page in both editors, with a local fixture server.

use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    thread,
};

use super::*;
use crate::ui::cells::lookup::PORT;

const TITLE: &str = "Look Up Tags for 3 Files";

pub(super) fn server() -> thread::JoinHandle<()> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    PORT.set(listener.local_addr().unwrap().port());
    thread::spawn(move || {
        let mut album: serde_json::Value =
            serde_json::from_str(include_str!("../../../musicbrainz/lanterns.json")).unwrap();
        let media = album["media"].as_array_mut().unwrap();
        media.truncate(1);
        let disc = media[0].as_object_mut().unwrap();
        disc.remove("pregap");
        disc.remove("data-tracks");
        let page = serde_json::json!({"releases":[album]});
        for body in [page.to_string(), album.to_string()] {
            let (mut socket, _) = listener.accept().unwrap();
            let request = BufReader::new(&socket)
                .lines()
                .map(Result::unwrap)
                .take_while(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            assert!(!request.contains(".flac"));
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    })
}

fn check(window: &gtk::Window, name: &str) -> gtk::CheckButton {
    widgets::<gtk::CheckButton>(window)
        .into_iter()
        .find(|b| b.label().as_deref() == Some(name))
        .unwrap()
}

fn filter_tracks(pick: &gtk::DropDown) {
    let search = widgets::<gtk::SearchEntry>(pick).remove(0);
    let rows = widgets::<gtk::ListView>(pick).remove(0).model().unwrap();
    assert_eq!(rows.n_items(), 4);
    search.insert_text("harb", &mut 0);
    wait_or_tell(
        || rows.n_items() == 1,
        || format!("Expected only Glass Harbor, got {} rows", rows.n_items()),
    );
    let only = rows
        .item(0)
        .unwrap()
        .downcast::<gtk::StringObject>()
        .unwrap();
    assert!(only.string().contains("Glass Harbor"));
    search.set_text("");
    wait_for(|| rows.n_items() == 4);
}

fn toggle_tags(window: &gtk::Window) {
    let title = check(window, "Title");
    let artist = check(window, "Artist");
    // GTK orders focus by the positions of the rows after the match changes.
    wait_for(|| artist.is_mapped() && artist.width() > 0);
    assert!(title.grab_focus());
    title.set_active(false);
    assert!(title.is_focus());
    assert!(window.child_focus(gtk::DirectionType::TabForward));
    assert!(artist.is_focus());
    artist.set_active(false);
    assert!(artist.is_focus());
    title.set_active(true);
    let all = check(window, "Tag");
    assert!(all.is_inconsistent());
    all.set_active(true);
    assert!(!all.is_inconsistent());
    all.set_active(false);
    assert!(!check(window, "Title").is_active());
    all.set_active(true);
}

pub(super) fn choose() {
    let window = opened(TITLE);
    let action = |name: &str| button(window.upcast_ref(), name).unwrap();
    let entries = widgets::<gtk::Entry>(&window);
    entries[0].set_text("Paper Lanterns");
    entries[0].emit_activate();
    wait_for(|| action("Next").is_sensitive());
    action("Next").emit_clicked();
    let ready = || button(window.upcast_ref(), "Back").is_some();
    wait_for(ready);
    action("Back").emit_clicked();
    action("Next").emit_clicked();
    wait_for(ready);
    action("Match in File Order").emit_clicked();
    let picks = widgets::<gtk::DropDown>(&window);
    assert_eq!(picks.len(), 3);
    filter_tracks(&picks[0]);
    toggle_tags(&window);
    // Only Glass Harbor has a composer. Removing its match changes the available tags.
    picks[0].set_selected(0);
    assert!(
        widgets::<gtk::CheckButton>(&window)
            .iter()
            .all(|b| b.label().as_deref() != Some("Composer"))
    );
    picks[0].set_selected(1);
    assert!(check(&window, "Composer").is_active());
    assert!(check(&window, Field::MbRecordingId.title()).is_active());
    assert!(check(&window, Field::MbReleaseTrackId.title()).is_active());
    picks[0].set_selected(2);
    assert_eq!(picks[1].selected(), 1);
    check(&window, "Overwrite existing values").set_active(true);
    check(&window, "Composer").set_active(false);
    assert!(action("Apply").is_sensitive());
    action("Apply").emit_clicked();
    wait_for(|| !window.is_visible());
}

pub(super) fn table(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    for name in ["a.flac", "b.flac", "c.flac"] {
        let path = music.join(name);
        fs::copy("tests/fixtures/tone.flac", &path).unwrap();
        play::tag(&path, "Old");
    }
    let (window, library) = build(app, &paths(dir.path()), Some(music));
    window.present();
    wait_for_library(&library, 3, 0);
    library
        .canvas
        .activate_action("grid.select-all", None)
        .unwrap();
    wait_for(|| enabled(&library, "edit-tags"));
    activate(&library, "edit-tags");
    let (editor, view) = editor_dialog("Edit Tags of 3 Files");
    wait_for(|| view.frame.status.text().is_empty());
    let canvas = &view.canvas;
    canvas.activate_action("grid.select-all", None).unwrap();
    let open = || canvas.activate_action("grid.look-up", None).unwrap();
    let value = |tag| {
        canvas.read_grid(|grid| {
            grid.value(CellId {
                record: RecordId(0),
                field: field(Column::Tag(tag)),
            })
            .into_owned()
        })
    };
    let worker = server();
    open();
    choose();
    worker.join().unwrap();
    assert_eq!(value(Field::Title), "Low Tide");
    assert_eq!(
        value(Field::MbReleaseId),
        "11111111-2222-3333-4444-555555555555"
    );
    canvas.activate_action("grid.undo", None).unwrap();
    assert_eq!(value(Field::Title), "Old");
    assert_eq!(value(Field::MbReleaseId), "");
    let worker = server();
    open();
    let dialog = opened(TITLE);
    let click = |name| button(dialog.upcast_ref(), name).unwrap().emit_clicked();
    click("Search");
    wait_for(|| button(dialog.upcast_ref(), "Next").unwrap().is_sensitive());
    click("Next");
    wait_for(|| button(dialog.upcast_ref(), "Back").is_some());
    worker.join().unwrap();
    click("Match in File Order");
    assert!(!check(&dialog, "Composer").is_active());
    click("Back");
    click("Search by Track Lengths");
    assert!(button(dialog.upcast_ref(), "Stop").unwrap().is_visible());
    let weak = dialog.downgrade();
    dialog.close();
    drop(dialog);
    wait_for(|| weak.upgrade().is_none());
    editor.close();
    wait_for(|| !editor.is_visible());
    window.close();
    wait_for(|| !window.is_visible());
}
