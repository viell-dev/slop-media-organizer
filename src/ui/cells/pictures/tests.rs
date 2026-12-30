//! The dialog for pictures, in a window. All pictures are made up.

use std::path::Path;

use lofty::{
    config::WriteOptions,
    id3::v2::{AttachedPictureFrame, Frame, Id3v2Tag},
    ogg::{OggPictureStorage, tag::VorbisComments},
    picture::{MimeType, PictureType},
    tag::TagExt,
};
use media_organizer::{
    folder::{Column, Records},
    grid::{Grid, Position, Select},
    tags::{self, Custom, Field},
};

use super::*;
use crate::ui::{
    canvas::Canvas,
    issues, opened,
    testing::{field, press_key, wait_for},
};

/// Write a picture in one color.
fn paint(path: &Path, color: [u8; 4]) {
    let pixels = glib::Bytes::from_owned(color.repeat(30 * 20));
    let format = gdk::MemoryFormat::R8g8b8a8;
    let texture = gdk::MemoryTexture::new(30, 20, format, &pixels, 30 * 4);
    texture.save_to_png(path).unwrap();
}

/// Wait for something that a button does.
fn finish(task: impl Future<Output = ()> + 'static) {
    let done = Rc::new(Cell::new(false));
    let is_done = Rc::clone(&done);
    glib::spawn_future_local(async move {
        task.await;
        is_done.set(true);
    });
    wait_for(|| done.get());
}

impl Dialog {
    /// Choose a file for a button.
    fn choose(self: &Rc<Self>, path: &Path, row: Option<usize>) {
        let (dialog, files) = (Rc::clone(self), vec![path.to_owned()]);
        finish(async move { dialog.take(Ok(New::Files(files)), row).await });
    }

    /// Drop files on the list.
    fn drop_files(&self, files: &[gio::File]) {
        assert_eq!(self.drops.widget().as_ref(), Some(self.list.upcast_ref()));
        let files = glib::BoxedValue(gdk::FileList::from_array(files).to_value());
        let is_taken = self
            .drops
            .emit_by_name::<bool>("drop", &[&files, &0.0f64, &0.0f64]);
        assert!(is_taken);
        self.wait_for_the_new();
    }

    /// Wait until the dialog says something about what it has got.
    fn wait_for_the_new(&self) {
        self.message.set_text("");
        wait_for(|| self.editing.is_sensitive() && !self.message.text().is_empty());
    }

    /// Paste what is on the clipboard.
    fn paste_content(&self, content: &gdk::ContentProvider) {
        let clipboard = self.window.upgrade().unwrap().clipboard();
        clipboard.set_content(Some(content)).unwrap();
        self.paste_copied();
    }

    fn paste_copied(&self) {
        self.buttons.paste.emit_clicked();
        self.wait_for_the_new();
    }

    /// Whether the list shows all of a row.
    fn is_in_view(&self, place: i32) -> bool {
        let row = self.list.row_at_index(place).unwrap();
        let view = self.list.parent().unwrap();
        let bounds = row.compute_bounds(&view).unwrap();
        let bottom = f64::from(bounds.y() + bounds.height());
        row.height() > 0 && bounds.y() >= 0.0 && bottom <= f64::from(view.height())
    }

    /// The bytes of the picture in a row.
    fn bytes(&self, canvas: &Canvas, row: usize) -> Vec<u8> {
        let pictures = self.pictures.borrow();
        let source = pictures
            .as_ref()
            .unwrap()
            .source(&canvas.cells().grid(), row);
        source.unwrap().read().unwrap().to_vec()
    }

    /// The texts of each row.
    fn texts(&self) -> Vec<[String; 4]> {
        self.rows.borrow().iter().map(Row::texts).collect()
    }

    fn says(&self, text: &str) -> bool {
        self.message.text().contains(text)
    }

    fn choose_type(&self, kind: &str) {
        let place = Kind::all().position(|known| known.title() == kind);
        self.kind.set_selected(place.unwrap().try_into().unwrap());
    }
}

const SONGS: [&str; 4] = ["1.mp3", "2.flac", "3.m4a", "4.webm"];

fn songs(folder: &Path) -> Grid {
    let mut records = Records::new(
        folder.into(),
        SONGS.map(Into::into).into(),
        Custom::default(),
    );
    for (record, name) in (0..).map(RecordId).zip(SONGS) {
        let sound = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone");
        let path = folder.join(name);
        std::fs::copy(sound.with_extension(path.extension().unwrap()), &path).unwrap();
        records.set(record, tags::read(&path, &Custom::default()));
    }
    let mut grid = Grid::new(Box::new(records));
    let pictures = field(Column::Tag(Field::Pictures));
    let others = grid.column_layout();
    let others: Vec<_> = others.filter(|(field, _)| *field != pictures).collect();
    grid.set_column_layout([(pictures, true)].into_iter().chain(others));
    grid
}

/// What the column shows for the songs.
fn labels(canvas: &Canvas) -> Vec<String> {
    canvas.read_grid(|grid| {
        let rows = (0..grid.rows()).map(|row| Position { row, column: 0 });
        rows.map(|at| grid.text(at).into_owned()).collect()
    })
}

fn select(canvas: &Canvas, [first, last]: [u32; 2]) {
    canvas.with_grid(|grid| {
        let [first, last] = [first, last].map(|row| Position { row, column: 0 });
        grid.select(first, Select::Replace);
        grid.select(last, Select::Extend);
    });
}

fn status(canvas: &Canvas) -> String {
    canvas.cells().status().text().into()
}

pub(in crate::ui) fn edit_pictures() {
    let folder = tempfile::tempdir().unwrap();
    let view = crate::ui::build(songs(folder.path()));
    let window = gtk::Window::builder()
        .default_width(700)
        .default_height(400)
        .child(&view.frame.layout)
        .build();
    window.present();
    let canvas = view.canvas;
    wait_for(|| canvas.is_drawable());
    cells_open_the_dialog(&canvas);
    let open = || {
        let files = canvas.cells().grid().touched_records();
        let dialog = show(canvas.cells(), &window, &files).unwrap();
        wait_for(|| dialog.buttons.add.is_sensitive());
        dialog
    };
    several_files(&canvas, folder.path(), &open);
    drops_and_pastes(&canvas, folder.path(), &open);
    damaged_by_windows(&canvas, folder.path(), &open);
    one_file(&canvas, folder.path(), &open);
    window.close();
}

fn cells_open_the_dialog(canvas: &Canvas) {
    select(canvas, [0, 0]);
    canvas.activate_action("grid.open", None).unwrap();
    let dialog = opened("Edit Pictures of “1.mp3”");
    dialog.close();
    wait_for(|| !dialog.is_visible());
    canvas.activate_action("grid.clear", None).unwrap();
    let hint = "Press Enter to edit the pictures";
    assert_eq!(status(canvas), hint);
    canvas.cells().report("");
    canvas.grab_focus();
    assert!(press_key(canvas, gdk::Key::a, gdk::ModifierType::empty()));
    assert_eq!(status(canvas), hint);

    select(canvas, [3, 3]);
    canvas.activate_action("grid.edit", None).unwrap();
    let refused = "The WebM guidelines do not support attachments. You can only remove pictures from WebM files";
    assert_eq!(status(canvas), refused);
}

fn several_files(canvas: &Canvas, folder: &Path, open: &dyn Fn() -> Rc<Dialog>) {
    let [red, blue, broken] = ["red.png", "blue.png", "broken.png"].map(|name| folder.join(name));
    paint(&red, [255, 0, 0, 255]);
    paint(&blue, [0, 0, 255, 255]);
    let bytes = std::fs::read(&red).unwrap();
    std::fs::write(&broken, &bytes[..40]).unwrap();
    let size = format!("PNG · 30 × 20 · {} bytes", bytes.len());

    select(canvas, [0, 3]);
    let dialog = open();
    let window = dialog.window.upgrade().unwrap();
    assert_eq!(window.title().as_deref(), Some("Edit Pictures of 3 Files"));
    assert_eq!(dialog.texts(), [[""; 4]; 0]);
    assert!(!dialog.apply.is_sensitive());
    assert!(dialog.says("1 file is left out: the WebM guidelines do not support attachments"));
    assert!(!dialog.replaces.is_sensitive() && dialog.replaces.is_active());
    dialog.choose(&broken, None);
    assert!(dialog.says("The picture is damaged"));
    dialog.choose(&folder.join("1.mp3"), None);
    assert!(dialog.says("Only JPEG and PNG files can be added"));
    dialog.choose(&red, None);
    let row =
        |state: &str, count: &str| ["Cover (front)", &size, state, count].map(ToOwned::to_owned);
    assert_eq!(dialog.texts(), [row("New", "All 3 files")]);
    assert!(dialog.replaces.is_sensitive());
    dialog.apply.emit_clicked();
    let front = ["Cover (front)", "Cover (front)", "1 picture", ""];
    let first = labels(canvas);
    assert_eq!([&first[0], &first[1], &first[3]], [front[0], front[1], ""]);
    assert_ne!(first[2], "");
    assert_eq!(status(canvas), "3 cells changed");
    info_lists_the_pictures(canvas, folder, &window);
    canvas.cells().undo();
    assert_eq!(labels(canvas), [""; 4]);
    canvas.cells().redo();
    assert_eq!(labels(canvas), first);

    let dialog = open();
    assert_eq!(dialog.texts(), [row("New", "All 3 files")]);
    assert_eq!(dialog.selected(), [0]);
    dialog.choose(&blue, None);
    let states = |dialog: &Dialog| -> Vec<_> {
        let texts = dialog.texts().into_iter();
        texts
            .map(|[name, _, state, _]| format!("{name}: {state}"))
            .collect()
    };
    let replaced = "Cover (front): Replaced by the new cover";
    assert_eq!(states(&dialog), ["Cover (front): New", replaced]);
    assert_eq!(dialog.selected(), [1], "the new one is selected");
    dialog.replaces.set_active(false);
    assert_eq!(states(&dialog), ["Cover (front): New"; 2]);
    dialog.replaces.set_active(true);
    dialog.choose_type("Cover (back)");
    assert_eq!(states(&dialog), ["Cover (back): New", "Cover (front): New"]);
    assert!(!dialog.replaces.is_sensitive());
    dialog.description.set_text("Tray");
    assert_eq!(states(&dialog)[0], "Cover (back) “Tray”: New");
    assert!(dialog.says("1 MP4 file does not get the type and the description"));
    assert_eq!(
        dialog.description.text(),
        "Tray",
        "and it stays while typing"
    );
    dialog.select(0);
    assert_eq!(dialog.description.text(), "");
    assert_eq!(dialog.kind.selected(), 0);
    dialog.select(1);
    assert_eq!(dialog.description.text(), "Tray");

    // All of them go.
    dialog.list.select_all();
    assert!(!dialog.kind.is_sensitive() && !dialog.buttons.save.is_sensitive());
    assert!(press_key(
        &dialog.list,
        gdk::Key::Delete,
        gdk::ModifierType::empty()
    ));
    assert_eq!(dialog.texts(), [[""; 4]; 0]);
    dialog.apply.emit_clicked();
    assert_eq!(labels(canvas), [""; 4]);
    // That is what the files have.
    let pending = |grid: &Grid| grid.pending_edits();
    assert_eq!(canvas.read_grid(pending), 0);
}

/// The list shows them without its other changes.
fn info_lists_the_pictures(canvas: &Canvas, folder: &Path, window: &gtk::Window) {
    let previews = canvas.read_grid(|grid| {
        let records = grid.source::<Records>().unwrap();
        records.review(grid.changes());
        records.previews(grid.unseen_changes())
    });
    issues::preview(window, previews, folder.join("settings.ini"), |_| ());
    let list = issues::Opened::preview();
    let shown = list.issues();
    assert_eq!(shown.len(), 3);
    assert_eq!(shown[0][0], "Pictures: 1.mp3");
    let text = "Pictures (ID3v2.4 · APIC): (empty) → “Cover (front), PNG, ";
    assert!(shown[0][2].starts_with(text), "{}", shown[0][2]);
    assert!(!shown[0][2].contains("Other changes"));
    list.window.close();
}

fn drops_and_pastes(canvas: &Canvas, folder: &Path, open: &dyn Fn() -> Rc<Dialog>) {
    select(canvas, [0, 1]);
    let dialog = open();
    let kinds = |dialog: &Dialog| -> Vec<_> {
        let texts = dialog.texts().into_iter();
        texts
            .map(|[name, format, ..]| (name, format.split(' ').next().unwrap().to_owned()))
            .collect()
    };
    let row = |name: &str, format: &str| (name.to_owned(), format.to_owned());
    let file = |name| gio::File::for_path(folder.join(name));
    let link = gio::File::for_uri("https://example.com/cover.jpg");

    // Files are added as they are, and the others are left out.
    dialog.drop_files(&[file("red.png"), file("1.mp3"), file("blue.png")]);
    let both = [row("Cover (front)", "PNG"), row("Other", "PNG")];
    assert_eq!(kinds(&dialog), both);
    assert!(dialog.says("Left out 1 of 3 files. 1.mp3: Only JPEG and PNG files can be added"));
    let blue = std::fs::read(folder.join("blue.png")).unwrap();
    assert_eq!(dialog.bytes(canvas, 1), blue);
    dialog.drop_files(&[file("")]);
    assert!(dialog.says("You can only add picture files, not a folder."));
    dialog.drop_files(std::slice::from_ref(&link));
    assert!(dialog.says("This is only a link to a picture."));
    assert_eq!(kinds(&dialog), both);
    dialog.list.select_all();
    dialog.remove();

    // Copied files, and a picture that is not in a file.
    let files = |files: &[gio::File]| {
        gdk::ContentProvider::for_value(&gdk::FileList::from_array(files).to_value())
    };
    dialog.paste_content(&files(&[file("broken.png")]));
    assert!(dialog.says("The picture is damaged"));
    dialog.paste_content(&files(&[file("blue.png")]));
    assert_eq!(dialog.bytes(canvas, 2), blue);
    let jpeg = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/crates/lofty/tests/picture/assets/jpeg_640x628.jpg"
    ));
    let bytes =
        |format, bytes: &[u8]| gdk::ContentProvider::for_bytes(format, &glib::Bytes::from(bytes));
    dialog.paste_content(&gdk::ContentProvider::new_union(&[
        files(&[link]),
        bytes("image/jpeg", jpeg),
    ]));
    assert_eq!(dialog.bytes(canvas, 3), jpeg);
    let texture = gdk::Texture::from_filename(folder.join("blue.png")).unwrap();
    dialog.paste_content(&bytes("image/tiff", &texture.save_to_tiff_bytes()));
    let texture =
        gdk::Texture::from_bytes(&glib::Bytes::from_owned(dialog.bytes(canvas, 4))).unwrap();
    assert_eq!((texture.width(), texture.height()), (30, 20));
    dialog.paste_content(&gdk::ContentProvider::for_value(&"Words".to_value()));
    assert!(dialog.says("There is no picture on the clipboard."));
    let now = [
        ("Cover (front)", "PNG"),
        ("Other", "JPEG"),
        ("Other", "PNG"),
    ];
    assert_eq!(kinds(&dialog), now.map(|(name, format)| row(name, format)));
    #[cfg(windows)]
    pastes_from_another_program(&dialog, folder);
    dialog.window.upgrade().unwrap().close();

    let dialog = open();
    let many = ["red.png", "blue.png"].repeat(4);
    dialog.drop_files(&many.into_iter().map(file).collect::<Vec<_>>());
    assert_eq!(dialog.selected(), [7]);
    wait_for(|| dialog.is_in_view(7));
    assert!(!dialog.is_in_view(0));
    // It says why a file is left out, and also why the others cannot be stored.
    for row in [0, 1] {
        dialog.select(row);
        dialog.choose_type("Icon");
    }
    let refusal = "A file can only have one picture of each of the two types for icons.";
    assert!(dialog.says(refusal));
    dialog.drop_files(&[file("1.mp3")]);
    assert!(dialog.says("Only JPEG and PNG files can be added") && dialog.says(refusal));
    assert!(!dialog.apply.is_sensitive());
    dialog.window.upgrade().unwrap().close();
}

/// GTK only reads the files that the app itself has copied.
#[cfg(windows)]
fn pastes_from_another_program(dialog: &Dialog, folder: &Path) {
    // The tests of the package only find the programs of one folder by their names.
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
    let program = system.join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let copy = |command: &str| {
        let mut shell = std::process::Command::new(&program);
        let shell = shell.args(["-NoProfile", "-Command", command]);
        let shell = RefCell::new(shell.current_dir(folder).spawn().unwrap());
        // The app can have to hand over what it has copied before that.
        wait_for(|| shell.borrow_mut().try_wait().unwrap().is_some());
        assert!(shell.into_inner().wait().unwrap().success());
    };
    let clipboard = dialog.window.upgrade().unwrap().clipboard();
    let before = dialog.texts().len();
    std::fs::copy(folder.join("red.png"), folder.join("Ærø 桜.png")).unwrap();
    copy("Set-Clipboard -Path *.png");
    wait_for(|| !clipboard.is_local());
    dialog.paste_copied();
    assert!(dialog.says("Left out 1 of 4 files. broken.png: The picture is damaged"));
    assert_eq!(dialog.texts().len(), before + 3);
    let formats = clipboard.formats();
    copy("Set-Clipboard -Value Words");
    wait_for(|| clipboard.formats() != formats);
    dialog.paste_copied();
    assert!(dialog.says("There is no picture on the clipboard."));
}

/// Give the first two songs a cover with a description, which Windows has damaged in the first one.
fn damage(folder: &Path) {
    let red = std::fs::read(folder.join("red.png")).unwrap();
    let cover = |bytes| {
        lofty::picture::Picture::unchecked(bytes)
            .pic_type(PictureType::CoverFront)
            .mime_type(MimeType::Png)
    };
    let picture = cover([b"Tray\0", &*red].concat()).build();
    let frame = AttachedPictureFrame::new(lofty::TextEncoding::Latin1, picture);
    let mut tag = Id3v2Tag::new();
    tag.insert(Frame::Picture(frame));
    let options = WriteOptions::new();
    tag.save_to_path(folder.join(SONGS[0]), options).unwrap();
    let picture = cover(red).description("Tray").build();
    let mut tag = VorbisComments::new();
    tag.insert_picture(picture, None).unwrap();
    tag.save_to_path(folder.join(SONGS[1]), options).unwrap();
}

fn damaged_by_windows(canvas: &Canvas, folder: &Path, open: &dyn Fn() -> Rc<Dialog>) {
    let songs = SONGS.map(|name| folder.join(name));
    let read = || {
        canvas.with_grid(|grid| {
            grid.update_source(|records: &mut Records| {
                for (record, path) in (0..).map(RecordId).zip(&songs) {
                    records.set(record, tags::read(path, &Custom::default()));
                }
            });
        });
    };
    let whole = songs.each_ref().map(|path| std::fs::read(path).unwrap());
    damage(folder);
    read();
    select(canvas, [2, 2]);
    let dialog = open();
    assert!(!dialog.damage.line.is_visible());
    dialog.window.upgrade().unwrap().close();

    select(canvas, [0, 1]);
    let dialog = open();
    let states = || -> Vec<_> {
        let texts = dialog.texts().into_iter();
        texts
            .map(|[name, _, state, files]| [name, state, files])
            .collect()
    };
    let row = |state: &str| ["Cover (front) “Tray”", state, "All 2 files"].map(ToOwned::to_owned);
    assert_eq!(states(), [row("Damaged by Windows in 1 file")]);
    let text = "Windows has damaged pictures in 1 file. Most programs do not show them.";
    assert_eq!(dialog.damage.text.text(), text);
    assert!(dialog.damage.repair.is_visible() && !dialog.apply.is_sensitive());
    assert_eq!(
        dialog.bytes(canvas, 0),
        std::fs::read(folder.join("red.png")).unwrap()
    );
    dialog.damage.repair.emit_clicked();
    assert_eq!(states(), [row("")]);
    assert!(dialog.damage.line.is_visible() && !dialog.damage.repair.is_sensitive());
    assert!(dialog.apply.is_focus() && dialog.apply.is_sensitive());
    dialog.apply.emit_clicked();
    assert_eq!(status(canvas), "1 cell changed");
    canvas.cells().undo();

    for (path, bytes) in songs.iter().zip(whole) {
        std::fs::write(path, bytes).unwrap();
    }
    read();
}

fn one_file(canvas: &Canvas, folder: &Path, open: &dyn Fn() -> Rc<Dialog>) {
    select(canvas, [1, 1]);
    let dialog = open();
    dialog.choose(&folder.join("red.png"), None);
    assert_eq!(dialog.texts()[0][3], "", "there is only one file");
    dialog.choose_type("Artist");
    // Nothing else can be done while a picture is read.
    let (reading, blue) = (Rc::clone(&dialog), folder.join("blue.png"));
    let blue = Ok(New::Files(vec![blue]));
    glib::spawn_future_local(async move { reading.take(blue, Some(0)).await });
    wait_for(|| dialog.says("Reading the picture…"));
    assert!(!dialog.apply.is_sensitive() && !dialog.description.is_sensitive());
    assert!(!dialog.list.is_sensitive() && !dialog.buttons.add.is_sensitive());
    wait_for(|| dialog.apply.is_sensitive());
    assert!(dialog.buttons.add.is_sensitive() && dialog.says("You can undo"));
    assert_eq!(dialog.selected(), [0]);
    assert_eq!(dialog.texts()[0][0], "Artist");
    dialog.choose(&folder.join("broken.png"), Some(0));
    assert!(dialog.says("The picture is damaged") && dialog.apply.is_sensitive());
    assert_eq!(dialog.selected(), [0]);

    // Windows takes the extension from the filter.
    for (encoding, name, filter) in [
        (Encoding::Jpeg, "cover.jpg", Some("JPEG (.jpg)")),
        (Encoding::Unknown, "cover.bin", None),
    ] {
        let chooser = saving(Kind::FRONT, encoding);
        assert_eq!(chooser.initial_name().unwrap(), name);
        let first = chooser.filters().and_then(|filters| filters.item(0));
        let first = first.and_downcast::<gtk::FileFilter>();
        let first = first.and_then(|filter| filter.name());
        assert_eq!(first.as_deref(), filter);
    }
    let copy = folder.join("copy.png");
    let source = {
        let pictures = dialog.pictures.borrow();
        let grid = canvas.cells().grid();
        pictures.as_ref().unwrap().source(&grid, 0).unwrap()
    };
    let (saving, path) = (Rc::clone(&dialog), copy.clone());
    finish(async move { saving.save(source, path).await });
    assert!(dialog.says("Saved the picture as copy.png."));
    let [blue, copy] = [folder.join("blue.png"), copy].map(|path| std::fs::read(path).unwrap());
    assert_eq!(blue, copy);

    // The files of another folder do not get it.
    dialog.cells.upgrade().unwrap().outdate();
    dialog.apply.emit_clicked();
    assert_eq!(labels(canvas), [""; 4]);
}
