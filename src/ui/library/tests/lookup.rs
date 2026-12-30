//! Exercise the same search and matching page in both editors, with a local fixture server.

use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    sync::mpsc,
    thread,
};

use super::*;
use crate::ui::cells::lookup::PORT;

const TITLE: &str = "Look Up Tags for 3 Files";

pub(super) fn server() -> thread::JoinHandle<()> {
    serve(None, false)
}

/// With `more`, the disc has a hidden song before the first one and a track with files.
pub(super) fn serve(wait: Option<mpsc::Receiver<()>>, more: bool) -> thread::JoinHandle<()> {
    let pixels = glib::Bytes::from_owned([10_u8, 20, 200, 255].repeat(30 * 20));
    let image = gdk::MemoryTexture::new(30, 20, gdk::MemoryFormat::R8g8b8a8, &pixels, 120);
    let png = image.save_to_png_bytes();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    PORT.set(listener.local_addr().unwrap().port());
    thread::spawn(move || {
        let mut album: serde_json::Value =
            serde_json::from_str(include_str!("../../../musicbrainz/lanterns.json")).unwrap();
        let media = album["media"].as_array_mut().unwrap();
        media.truncate(1);
        let disc = media[0].as_object_mut().unwrap();
        if !more {
            disc.remove("pregap");
            disc.remove("data-tracks");
        }
        let page = serde_json::json!({"releases":[album]});
        let replies = [
            page.to_string().into_bytes(),
            album.to_string().into_bytes(),
            png.to_vec(),
        ];
        for (i, body) in replies.into_iter().enumerate() {
            let (mut socket, _) = listener.accept().unwrap();
            let request = BufReader::new(&socket)
                .lines()
                .map(Result::unwrap)
                .take_while(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            assert!(!request.contains(".flac"));
            assert_eq!(request.contains("/front-1200"), i == 2);
            if i == 2
                && let Some(wait) = &wait
            {
                wait.recv_timeout(std::time::Duration::from_secs(8))
                    .unwrap();
            }
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                body.len()
            )
            .unwrap();
            socket.write_all(&body).unwrap();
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
    choose_for(TITLE, "Match in File Order");
}

/// Go on to the songs of the album in the window with this title.
pub(super) fn find(title: &str) -> gtk::Window {
    let window = opened(title);
    let action = |name: &str| button(window.upcast_ref(), name).unwrap();
    let entries = widgets::<gtk::Entry>(&window);
    entries[0].set_text("Paper Lanterns");
    entries[0].emit_activate();
    wait_for(|| action("Next").is_sensitive());
    // The texts of a release are below the titles of their columns.
    let place = |text: &str| {
        let mut labels = widgets::<gtk::Label>(&window).into_iter();
        let label = labels.find(|label| label.text() == text).unwrap();
        label.compute_bounds(&window).unwrap().x()
    };
    let is_close = |one: f32, other: f32| (one - other).abs() < 0.5;
    wait_or_tell(
        || {
            is_close(place("Label"), place("Pier Nine; Low Tide"))
                && is_close(place("Barcode"), place("1234567890123"))
        },
        || {
            let texts = ["Label", "Pier Nine; Low Tide", "Barcode", "1234567890123"];
            format!("The columns are at {:?}", texts.map(place))
        },
    );
    action("Next").emit_clicked();
    wait_for(|| button(window.upcast_ref(), "Back").is_some());
    wait_for(|| check(&window, "Front cover").is_sensitive());
    window
}

/// The same in a window with another title, given the button that matches everything in its order.
pub(super) fn choose_for(title: &str, in_order: &str) {
    let window = find(title);
    let action = |name: &str| button(window.upcast_ref(), name).unwrap();
    assert!(!check(&window, "Front cover").is_active());
    check(&window, "Front cover").set_active(true);
    action("Back").emit_clicked();
    action("Next").emit_clicked();
    wait_for(|| button(window.upcast_ref(), "Back").is_some());
    let picks = widgets::<gtk::DropDown>(&window);
    assert_eq!(picks.len(), 3);
    for pick in &picks {
        pick.set_selected(0);
    }
    let labels = widgets::<gtk::Label>(&window).into_iter();
    let mut texts = labels.map(|label| label.text());
    let hint = format!("matched. Choose the tracks above, or “{in_order}”.");
    assert!(texts.any(|text| text.starts_with("No ") && text.ends_with(&hint)));
    action(in_order).emit_clicked();
    // The columns are the same in all rows, whatever is chosen there.
    picks[2].set_selected(0);
    wait_for(|| picks.iter().all(|pick| pick.width() > 1));
    let edges = picks.iter().map(|pick| {
        let bounds = pick.compute_bounds(&window).unwrap();
        (bounds.x(), bounds.width())
    });
    let edges: Vec<_> = edges.collect();
    assert!(edges.iter().all(|edge| *edge == edges[0]), "{edges:?}");
    action(in_order).emit_clicked();
    filter_tracks(&picks[0]);
    let front = check(&window, "Front cover");
    wait_for(|| front.is_sensitive());
    assert!(front.is_active());
    assert!(
        widgets::<gtk::Label>(&window)
            .iter()
            .any(|label| label.text().contains("30 × 20"))
    );
    toggle_tags(&window);
    assert!(front.is_active());
    // Only Glass Harbor has a composer. Removing its match changes the available tags.
    picks[0].set_selected(0);
    assert!(
        widgets::<gtk::CheckButton>(&window)
            .iter()
            .all(|b| b.label().as_deref() != Some("Composer"))
    );
    picks[0].set_selected(1);
    assert!(check(&window, "Composer").is_active());
    assert!(check(&window, Field::MbRecordingId.display_name()).is_active());
    assert!(check(&window, Field::MbReleaseTrackId.display_name()).is_active());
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
    // One cell is for all files.
    let canvas = &view.canvas;
    let selected = canvas.read_grid(|grid| grid.selected_ranges().collect::<Vec<_>>());
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].0, selected[0].1);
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
    assert_eq!(value(Field::Pictures), "Cover (front)");
    assert_eq!(
        value(Field::MbReleaseId),
        "11111111-2222-3333-4444-555555555555"
    );
    canvas.activate_action("grid.undo", None).unwrap();
    assert_eq!(value(Field::Title), "Old");
    assert_eq!(value(Field::Pictures), "");
    assert_eq!(value(Field::MbReleaseId), "");
    let (release, stalled) = mpsc::channel();
    let worker = serve(Some(stalled), false);
    open();
    let dialog = opened(TITLE);
    let click = |name| button(dialog.upcast_ref(), name).unwrap().emit_clicked();
    click("Search");
    wait_for(|| button(dialog.upcast_ref(), "Next").unwrap().is_sensitive());
    click("Next");
    wait_for(|| button(dialog.upcast_ref(), "Back").is_some());
    click("Match in File Order");
    assert!(button(dialog.upcast_ref(), "Apply").unwrap().is_sensitive());
    assert!(!check(&dialog, "Front cover").is_sensitive());
    assert!(!check(&dialog, "Composer").is_active());
    let all = check(&dialog, "Tag");
    all.set_active(true);
    all.set_active(false);
    release.send(()).unwrap();
    wait_for(|| check(&dialog, "Front cover").is_sensitive());
    assert!(!check(&dialog, "Front cover").is_active());
    assert!(!button(dialog.upcast_ref(), "Apply").unwrap().is_sensitive());
    worker.join().unwrap();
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
