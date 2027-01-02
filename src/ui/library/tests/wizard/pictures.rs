//! The line for the pictures of a file. All pictures are made up.

use lofty::{
    TextEncoding,
    config::WriteOptions,
    id3::v2::{AttachedPictureFrame, Frame, Id3v2Tag},
    ogg::{OggPictureStorage, tag::VorbisComments},
    picture::{MimeType, Picture, PictureInformation, PictureType},
    tag::TagExt,
};

use super::*;
use gtk::gdk;

/// A front cover of this size, in one color.
fn cover([width, height]: [i32; 2]) -> Picture {
    let pixels = [200, 80, 40, 255].repeat(usize::try_from(width * height).unwrap());
    let pixels = glib::Bytes::from_owned(pixels);
    let format = gdk::MemoryFormat::R8g8b8a8;
    let stride = usize::try_from(width * 4).unwrap();
    let texture = gdk::MemoryTexture::new(width, height, format, &pixels, stride);
    Picture::unchecked(texture.save_to_png_bytes().to_vec())
        .pic_type(PictureType::CoverFront)
        .mime_type(MimeType::Png)
        .build()
}

/// Two songs with covers of their own, one that cannot have any, and one that has none yet. Windows
/// has damaged the first cover, which had a description.
fn songs(music: &Path) {
    let to = |name: &str| music.join(name);
    for (name, sound) in [
        ("a.mp3", "fixtures/tone.mp3"),
        ("b.flac", "playback/silence.flac"),
        ("c.webm", "fixtures/tone.webm"),
        ("d.mp3", "fixtures/tone.mp3"),
    ] {
        fs::copy(Path::new("tests").join(sound), to(name)).unwrap();
    }
    let whole = cover([30, 20]);
    let damaged = Picture::unchecked([b"Tray\0", whole.data()].concat())
        .pic_type(PictureType::CoverFront)
        .mime_type(MimeType::Png);
    let damaged = AttachedPictureFrame::new(TextEncoding::Latin1, damaged.build());
    let mut tag = Id3v2Tag::new();
    tag.insert(Frame::Picture(damaged));
    tag.save_to_path(to("a.mp3"), WriteOptions::new()).unwrap();
    let mut tag = VorbisComments::new();
    let about = PictureInformation::default();
    tag.insert_picture(cover([20, 30]), Some(about)).unwrap();
    tag.save_to_path(to("b.flac"), WriteOptions::new()).unwrap();
    let cue = "FILE b.flac WAVE\nTRACK 01 AUDIO\nTITLE One\nINDEX 01 00:00:00\n\
        TRACK 02 AUDIO\nTITLE Two\nINDEX 01 00:30:00\n";
    fs::write(to("b.cue"), cue).unwrap();
}

impl Form {
    fn pictures(&self) -> gtk::Widget {
        self.tag("Pictures").next_sibling().unwrap()
    }

    fn picture_text(&self) -> gtk::Label {
        widgets(&self.pictures()).remove(0)
    }

    /// Whether it says that Windows has damaged the picture.
    fn is_damaged(&self) -> bool {
        let damage = self.picture_text().next_sibling().unwrap();
        damage.is_visible()
    }

    /// Wait until the first picture shows, by its size.
    fn shows(&self, size: [i32; 2]) {
        let image: gtk::Image = widgets(&self.pictures()).remove(0);
        wait_for(|| {
            let shown = image.paintable().and_downcast::<gdk::Texture>();
            shown.is_some_and(|shown| [shown.width(), shown.height()] == size)
        });
        assert_eq!(self.picture_text().text(), "Cover (front)");
        assert_eq!(self.is_damaged(), size == [30, 20]);
    }

    fn shows_none(&self) {
        let image: gtk::Image = widgets(&self.pictures()).remove(0);
        assert!(image.paintable().and_downcast::<gdk::Texture>().is_none());
        assert_eq!(self.picture_text().text(), "No pictures");
        assert!(!self.is_damaged());
    }

    /// Editing the pictures says why it is not possible, as the button does.
    fn refuses(&self, reason: &str) {
        let edit = button(&self.pictures(), "Edit").unwrap();
        let tip = edit.tooltip_text().unwrap();
        assert!(tip.starts_with(reason), "{tip}");
        assert!(edit.is_sensitive(), "the focus can stay here");
        edit.emit_clicked();
        assert!(self.says(&tip));
    }
}

/// Take all pictures out of the files that the window is about.
fn remove_all(title: &str) {
    let dialog = opened(title);
    let list = widgets::<gtk::ListBox>(&dialog).remove(0);
    let remove = button(dialog.upcast_ref(), "_Remove").unwrap();
    wait_for(|| {
        list.select_all();
        remove.is_sensitive()
    });
    remove.emit_clicked();
    press(&dialog, "_Apply");
    wait_for(|| !dialog.is_visible());
}

/// Repair the pictures of the files that the window is about.
fn repair_all(title: &str) {
    let dialog = opened(title);
    let repair = button(dialog.upcast_ref(), "Repa_ir All").unwrap();
    wait_for(|| repair.is_mapped() && repair.is_sensitive());
    repair.emit_clicked();
    press(&dialog, "_Apply");
    wait_for(|| !dialog.is_visible());
}

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    songs(&music);
    let (window, library) = build(app, &paths(dir.path()), Some(music.clone()));
    window.present();
    let count = "Music · 4 files, 2 subtracks";
    wait_for(|| library.summary.text().starts_with(count));
    let select_all = || {
        let canvas = &library.canvas;
        canvas.activate_action("grid.select-all", None).unwrap();
    };
    select_all();
    each_file(&library);
    all_files(&library);
    subtrack(&library);
    select_all();
    without_the_tag(&library);
    repaired(&library, &music.join("a.mp3"));

    let form = Form::open(&library);
    form.notebook.set_current_page(Some(1));
    press(&form.window, "Edit");
    remove_all("Edit Pictures of “a.mp3”");
    form.catch_up();
    form.save();
    let has_one = |name: &str| tags::first_picture(&music.join(name)).unwrap().is_some();
    assert_eq!(["a.mp3", "b.flac"].map(has_one), [false, true]);
    window.close();
    wait_for(|| !window.is_visible());
}

/// Each file has its own picture and is edited alone.
fn each_file(library: &Library) {
    let form = Form::open(library);
    form.notebook.set_current_page(Some(1));
    let label = form.tag("Pictures");
    assert!(label.prev_sibling().and_downcast::<gtk::Entry>().is_none());
    form.shows([30, 20]);
    button(&form.pictures(), "Edit").unwrap().grab_focus();
    form.next();
    form.shows([20, 30]);
    assert!(form.has_focus("Pictures"));
    form.next();
    form.shows_none();
    form.refuses("The WebM guidelines do not support attachments. You can only remove pictures from WebM files");
    form.next();
    form.shows_none();
    for _ in 0..3 {
        form.previous();
    }
    form.shows([30, 20]);

    assert!(form.has_focus("Pictures"));
    assert!(form.press(Key::F4, Mod::empty()));
    remove_all("Edit Pictures of “a.mp3”");
    form.catch_up();
    form.shows_none();
    assert!(form.picture_text().has_css_class("changed"));
    assert!(form.says("Saving will change 1 edited file"));
    form.next();
    form.shows([20, 30]);
    assert!(!form.picture_text().has_css_class("changed"));
    form.previous();
    form.undo();
    form.shows([30, 20]);
    assert!(!form.picture_text().has_css_class("changed"));
    form.close();
}

/// The other button and the menu are for all files, also from one that has no pictures.
fn all_files(library: &Library) {
    let form = Form::open(library);
    form.notebook.set_current_page(Some(1));
    form.next();
    form.next();
    let edits: [&dyn Fn(); 2] = [&|| press(&form.window, "Edit for All 4 Files"), &|| {
        let menu = widgets::<gtk::MenuButton>(&form.layout)
            .into_iter()
            .find(|button| button.label().as_deref() == Some("More"))
            .unwrap();
        menu.activate_action("wizard.pictures", None).unwrap();
    }];
    for edit in edits {
        edit();
        remove_all("Edit Pictures of 3 Files");
        form.catch_up();
        assert!(form.says("Saving will change 2 edited files"));
        for _ in 0..2 {
            form.previous();
            form.shows_none();
        }
        form.undo();
        form.shows([30, 20]);
        form.next();
        form.shows([20, 30]);
        form.next();
    }
    form.close();
}

/// A subtrack shows what its recording has.
fn subtrack(library: &Library) {
    let file = row(library, "b.flac");
    library.canvas.with_grid(|grid| {
        grid.set_expanded(grid.record_at(file).unwrap(), true);
    });
    input::click_row(&library.canvas, file + 1);
    let form = Form::open(library);
    form.notebook.set_current_page(Some(1));
    form.shows([20, 30]);
    assert!(form.picture_text().has_css_class("inherited"));
    form.refuses("");
    form.close();
    library.canvas.with_grid(|grid| {
        grid.set_expanded(grid.record_at(file).unwrap(), false);
    });
}

/// Make a template without the tab that has the pictures.
fn leave_out_album(form: &Form) {
    press(&form.window, "E_dit");
    let window = opened("New Template");
    let places = widgets::<gtk::ListBox>(&window).remove(0);
    places.select_row(places.row_at_index(1).as_ref());
    press(&window, "Remo_ve");
    press(&window, "_Save");
    wait_for(|| !window.is_visible());
    assert!(!form.tabs().contains(&"Album".to_owned()));
}

/// The picture gets its description back.
fn repaired(library: &Library, file: &Path) {
    let form = Form::open(library);
    form.notebook.set_current_page(Some(1));
    form.shows([30, 20]);
    let has_damage = || {
        let (picture, _) = tags::first_picture(file).unwrap().unwrap();
        assert_eq!(picture.description, "Tray");
        picture.is_damaged()
    };
    assert!(has_damage());
    press(&form.window, "Edit for All 4 Files");
    repair_all("Edit Pictures of 3 Files");
    form.catch_up();
    assert!(form.says("Saving will change 1 edited file"));
    assert_eq!(form.picture_text().text(), "Tray");
    wait_for(|| !form.is_damaged());
    form.save();
    assert!(!has_damage());
}

/// With a template that does not have them, they are with the other tags that it leaves out.
fn without_the_tag(library: &Library) {
    let form = Form::open(library);
    leave_out_album(&form);
    assert_eq!(form.tabs().last().unwrap(), "Not in This Template");
    form.shows([30, 20]);
    let choice = widgets::<gtk::DropDown>(&form.layout).remove(0);
    choice.set_selected(0);
    assert_eq!(form.tabs()[1], "Album");
    form.close();
}
