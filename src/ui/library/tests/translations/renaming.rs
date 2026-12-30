//! **Rename Files**, with the windows for a template and its parts.

use media_organizer::{tr, tr_in};

use super::{
    super::{renaming as rename, *},
    check, unmarked,
};
use crate::ui::testing::front;

/// Check the texts of a window, apart from the names of the files and what a template looks like.
#[track_caller]
fn look(place: &str, window: &gtk::Window, least: usize) {
    let (marked, mut missing) = unmarked(window);
    missing.retain(|text| {
        let is_song = Path::new(text).extension().is_some_and(|end| end == "flac");
        let is_name = is_song || text.starts_with('{');
        !is_name && text != "Clash" && text != "Loose Tracks 2"
    });
    check(place, (marked, missing), least);
}

fn press(window: &gtk::Window, label: &str) {
    let find = || button(window.upcast_ref(), label).filter(WidgetExt::is_sensitive);
    wait_for(|| find().is_some());
    find().unwrap().emit_clicked();
}

fn close(window: &gtk::Window) {
    window.close();
    wait_for(|| !window.is_visible());
}

pub(super) fn open_all(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    for (name, number) in [("a.flac", "1"), ("b.flac", "2")] {
        rename::write_song(&music.join("Clash").join(name), "Same", number);
    }
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    fs::copy(tests.join("playback/silence.flac"), music.join("c.flac")).unwrap();
    let paths = paths(dir.path());
    // A rename that needs a drive which is missing.
    fs::create_dir(dir.path().join("data")).unwrap();
    let notes = "renames\t1\nact\tmove\nmount\t/nowhere\nready\n";
    fs::write(dir.path().join("data/rename-pending.txt"), notes).unwrap();
    let (window, library) = build(app, &paths, Some(music));
    window.present();
    wait_for_library(&library, 3, 1);

    let renaming = rename::open(&library, &["a.flac", "b.flac", "c.flac"]);
    let leave = tr!("Leave the Files as They Are");
    wait_for(|| button(renaming.upcast_ref(), leave).is_some());
    look("Rename Files after a rename that is halfway", &renaming, 12);
    press(&renaming, leave);
    wait_for(|| button(renaming.upcast_ref(), leave).is_none());
    let files = || widgets::<gtk::TreeExpander>(&renaming).len();
    wait_for(|| files() >= 5);
    look("Rename Files", &renaming, 20);
    template(&renaming);
    close(&renaming);
    window.close();
    wait_for(|| !window.is_visible());
}

fn template(renaming: &gtk::Window) {
    press(renaming, tr!("_New"));
    let editor = opened(tr!("New Template"));
    let mut lists = widgets::<gtk::ListBox>(&editor).into_iter();
    let steps = lists.find(|list| list.has_css_class("steps")).unwrap();
    assert!(steps.row_at_index(0).unwrap().activate());
    look("the window for a template", &editor, 30);
    // The name of a built-in one is taken in English, and as the list shows it.
    let name = widgets::<gtk::Entry>(&editor).remove(0);
    let own = name.text();
    let albums = tr_in!("rename template", "Albums");
    let save = button(editor.upcast_ref(), tr!("Save")).unwrap();
    for (text, is_free) in [("albums", false), (albums, false), (own.as_str(), true)] {
        name.set_text(text);
        wait_for(|| save.is_sensitive() == is_free);
    }

    let title = Field::Title.display_name();
    let part = rename::add_tag(&editor, "title", title);
    let mut choices = widgets::<gtk::CheckButton>(&part).into_iter();
    let only_if = tr!("Only if");
    let only_if = choices.find(|choice| choice.label().as_deref() == Some(only_if));
    only_if.unwrap().set_active(true);
    for _ in 0..2 {
        press(&part, tr!("Add Condition"));
    }
    look("the window for a tag in a template", &part, 60);
    close(&part);
    press(&editor, tr!("Add Text"));
    let part = front();
    look("the window for a text in a template", &part, 12);
    close(&part);
    close(&editor);
}
