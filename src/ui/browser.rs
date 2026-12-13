//! Opening a folder and filling the grid from it in the background.

mod saving;

use std::{
    cell::RefCell,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Duration,
};

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::{
    folder::{self, Loaded, Loading, Progress, Records, Scan},
    grid::Grid,
};

use super::{MAX_ROWS, canvas::Canvas};

/// The application's name, shown in the window title.
pub(super) const APP_NAME: &str = "Media Organizer";

/// How often loaded files are moved into the grid while a folder loads.
const DELIVERY_INTERVAL: Duration = Duration::from_millis(50);

/// Loader threads. Reading tags mostly waits on storage, so this exceeds the core count of small
/// machines; on a network share, round trips rather than processing set the pace.
const LOADER_THREADS: NonZeroUsize = NonZeroUsize::new(8).expect("nonzero");

/// The folder shown in the grid and the background work filling it.
pub(super) struct Browser {
    window: glib::WeakRef<gtk::Window>,
    canvas: Canvas,
    status: gtk::Label,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    folder: Option<PathBuf>,
    subfolders: bool,
    /// Counts opened folders, so a scan that finishes after another folder was opened is ignored.
    generation: u64,
    /// Folders, and links named like audio files, that the scan could not read.
    unlisted: usize,
    saving: bool,
    undo: Vec<saving::Job>,
    loading: Option<Loading>,
    delivery: Option<glib::SourceId>,
}

impl Browser {
    pub(super) fn new(window: &gtk::Window, canvas: Canvas, status: gtk::Label) -> Rc<Self> {
        Rc::new(Self {
            window: window.downgrade(),
            canvas,
            status,
            state: RefCell::new(State {
                subfolders: true,
                ..State::default()
            }),
        })
    }

    /// An empty grid with the folder columns.
    pub(super) fn empty_grid(folder: PathBuf) -> Grid {
        Grid::new(Box::new(Records::new(folder, Vec::new())))
    }

    pub(super) fn subfolders(&self) -> bool {
        self.state.borrow().subfolders
    }

    /// Ask for a folder with the desktop's folder chooser, then open it.
    pub(super) fn choose(self: &Rc<Self>) {
        if self.state.borrow().saving {
            return;
        }
        let browser = Rc::clone(self);
        glib::spawn_future_local(async move {
            let dialog = gtk::FileDialog::builder()
                .title("Open Folder")
                .modal(true)
                .build();
            if let Some(folder) = &browser.state.borrow().folder {
                dialog.set_initial_folder(Some(&gio::File::for_path(folder)));
            }
            match dialog.select_folder_future(browser.window().as_ref()).await {
                Ok(file) => match file.path() {
                    Some(folder) => browser.open(folder).await,
                    None => browser.status.set_text("Only local folders can be opened."),
                },
                Err(error) if is_dismissed(&error) => {}
                Err(error) => browser
                    .status
                    .set_text(&format!("Could not choose a folder: {error}")),
            }
        });
    }

    /// Open `folder` after confirming that unsaved edits may be discarded.
    pub(super) async fn open(self: &Rc<Self>, folder: PathBuf) {
        if self.confirm_discard().await {
            self.load(folder).await;
        }
    }

    /// Change whether subfolders are listed, and start reopening the current folder if one is
    /// open. Returns once the change is accepted, without waiting for the folder to load.
    ///
    /// Returns `false`, keeping the current setting, if the user chose to keep unsaved edits.
    pub(super) async fn set_subfolders(self: &Rc<Self>, subfolders: bool) -> bool {
        let folder = self.state.borrow().folder.clone();
        if folder.is_some() && !self.confirm_discard().await {
            return false;
        }
        self.state.borrow_mut().subfolders = subfolders;
        if let Some(folder) = folder {
            let browser = Rc::clone(self);
            glib::spawn_future_local(async move { browser.load(folder).await });
        }
        true
    }

    fn window(&self) -> Option<gtk::Window> {
        self.window.upgrade()
    }

    async fn confirm_discard(&self) -> bool {
        if self.state.borrow().saving {
            return false;
        }
        // Text typed into an open editor counts as an edit, as it would on clicking elsewhere.
        self.canvas.commit_edit();
        let edits = self.canvas.pending_edits();
        if edits == 0 {
            return true;
        }
        let dialog = gtk::AlertDialog::builder()
            .modal(true)
            .message("Discard unsaved edits?")
            .detail(format!(
                "{} {} not been saved.",
                count(edits, "edited cell", "edited cells"),
                if edits == 1 { "has" } else { "have" },
            ))
            .buttons(["Cancel", "Discard Edits"])
            .cancel_button(0)
            .default_button(0)
            .build();
        dialog.choose_future(self.window().as_ref()).await == Ok(1)
    }

    async fn load(self: &Rc<Self>, folder: PathBuf) {
        if self.state.borrow().saving {
            return;
        }
        self.stop();
        let (generation, subfolders) = {
            let mut state = self.state.borrow_mut();
            state.generation += 1;
            state.folder = Some(folder.clone());
            state.unlisted = 0;
            (state.generation, state.subfolders)
        };
        if let Some(window) = self.window() {
            window.set_title(Some(&format!("{} — {APP_NAME}", folder_name(&folder))));
        }
        self.canvas.set_grid(Self::empty_grid(folder.clone()));
        self.status
            .set_text(&format!("Listing audio files in {}…", folder_name(&folder)));

        let root = folder.clone();
        let scanned = gio::spawn_blocking(move || {
            // Joining hundreds of thousands of paths takes long enough to stall a frame.
            folder::scan(&root, subfolders).map(|scan| {
                let paths = scan.files.iter().map(|file| root.join(file)).collect();
                (scan, paths)
            })
        })
        .await
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        if self.state.borrow().generation != generation {
            return;
        }
        match scanned {
            Ok((scan, paths)) => self.show(folder, scan, paths),
            Err(error) => self
                .status
                .set_text(&format!("Could not open {}: {error}", folder.display())),
        }
    }

    /// Show the files found in `folder` and start reading them from their full `paths`.
    fn show(self: &Rc<Self>, folder: PathBuf, scan: Scan, paths: Vec<PathBuf>) {
        let files = scan.files.len();
        if files > usize::try_from(MAX_ROWS).unwrap_or(usize::MAX) {
            self.status.set_text(&format!(
                "{} has {files} audio files. This version shows at most {MAX_ROWS}; \
                 open a subfolder instead.",
                folder_name(&folder),
            ));
            return;
        }
        let records = Records::new(folder, scan.files);
        let progress = records.progress();
        self.canvas.set_grid(Grid::new(Box::new(records)));
        self.state.borrow_mut().unlisted = scan.errors.len();
        self.status.set_text(&self.describe(progress));
        if progress.done() {
            return;
        }

        let (sender, receiver) = mpsc::channel();
        let loading = folder::load(paths, LOADER_THREADS, move |loaded| {
            sender.send(loaded).is_ok()
        });
        let browser = Rc::downgrade(self);
        let delivery =
            glib::timeout_add_local(DELIVERY_INTERVAL, move || deliver(&browser, &receiver));
        let mut state = self.state.borrow_mut();
        state.loading = Some(loading);
        state.delivery = Some(delivery);
    }

    /// Move loaded files into the grid. Stops once every file has been delivered.
    fn receive(&self, receiver: &Receiver<Loaded>) -> glib::ControlFlow {
        let mut batch = Vec::new();
        let finished = loop {
            match receiver.try_recv() {
                Ok(loaded) => batch.push(loaded),
                Err(TryRecvError::Empty) => break false,
                Err(TryRecvError::Disconnected) => break true,
            }
        };
        if batch.is_empty() && !finished {
            return glib::ControlFlow::Continue;
        }
        let progress = self.canvas.update_source(|records: &mut Records| {
            for loaded in batch {
                records.set(loaded.record, loaded.result);
            }
            records.progress()
        });
        let Some(progress) = progress else {
            return glib::ControlFlow::Break;
        };
        self.status.set_text(&self.describe(progress));
        if finished || progress.done() {
            let mut state = self.state.borrow_mut();
            state.loading = None;
            // Returning `Break` removes the source, so it must not be removed again.
            state.delivery = None;
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    }

    fn describe(&self, progress: Progress) -> String {
        status(progress, self.state.borrow().unlisted)
    }

    /// Stop loading the current folder. Workers finish the files they are reading and exit.
    fn stop(&self) {
        let mut state = self.state.borrow_mut();
        if let Some(loading) = state.loading.take() {
            loading.cancel();
        }
        if let Some(delivery) = state.delivery.take() {
            delivery.remove();
        }
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        self.stop();
    }
}

fn deliver(browser: &Weak<Browser>, receiver: &Receiver<Loaded>) -> glib::ControlFlow {
    match browser.upgrade() {
        Some(browser) => browser.receive(receiver),
        None => glib::ControlFlow::Break,
    }
}

fn is_dismissed(error: &glib::Error) -> bool {
    error.matches(gtk::DialogError::Dismissed) || error.matches(gtk::DialogError::Cancelled)
}

fn folder_name(folder: &Path) -> String {
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// The status line for a folder's loading progress.
fn status(progress: Progress, unlisted: usize) -> String {
    let read = progress.loaded + progress.failed;
    let mut parts = vec![if progress.total == 0 {
        "No audio files found".to_owned()
    } else if progress.done() {
        count(progress.total, "file", "files")
    } else {
        format!(
            "Reading tags: {read} of {}",
            count(progress.total, "file", "files")
        )
    }];
    if progress.failed > 0 {
        parts.push(format!("{} could not be read", progress.failed));
    }
    if unlisted > 0 {
        parts.push(format!(
            "{} could not be listed",
            count(unlisted, "item", "items")
        ));
    }
    parts.join(" · ")
}

fn count<T: Copy + std::fmt::Display + PartialEq + From<u8>>(
    number: T,
    one: &str,
    many: &str,
) -> String {
    let noun = if number == T::from(1) { one } else { many };
    format!("{number} {noun}")
}

#[cfg(test)]
pub(super) mod tests {
    use std::{cell::Cell, fs};

    use lofty::{config::WriteOptions, ogg::tag::VorbisComments, prelude::*};
    use slop_media_organizer::{
        folder::{COLUMNS, Column},
        grid::{CellId, FieldId, Position, RecordId, Select},
        tags::Field,
    };

    use super::*;
    use crate::ui::wait_for;

    /// Open a folder of fixtures, let it load in the background, and confirm that unsaved edits
    /// are only discarded with consent.
    pub(in crate::ui) fn open_folder() {
        let dir = fixture_folder();
        let view = super::super::build(Browser::empty_grid(PathBuf::new()));
        let window = gtk::Window::builder()
            .default_width(900)
            .default_height(400)
            .child(&view.layout)
            .build();
        let browser = Browser::new(&window, view.canvas.clone(), view.status.clone());
        let header = gtk::HeaderBar::new();
        browser.install_save_actions(&window, &header);
        window.set_titlebar(Some(&header));
        window.present();

        let root = dir.path().to_owned();
        let opened = run(&browser, |browser| async move { browser.open(root).await });
        wait_for(|| opened.get() && view.status.text() == "10 files · 1 could not be read");
        let name = dir.path().file_name().unwrap().to_string_lossy();
        assert_eq!(
            window.title().as_deref(),
            Some(format!("{name} — {APP_NAME}").as_str())
        );
        loaded_cells(&view.canvas);
        save_and_undo(&view, dir.path());
        id3_cancellation(&view, dir.path());
        conversions(&browser, &view);
        partial_undo(&browser, &view);
        repair_without_undo(&browser, &view);
        reopen(
            &browser,
            &view,
            dir.path(),
            "10 files · 1 could not be read",
        );
        unsaved_edits_need_consent(&browser, &view);
        close_with_form_edit(&window, &view);
    }

    /// A folder with the fixtures in a subfolder, an unreadable file, an unrelated file, and a
    /// FLAC file whose title contains a NUL character.
    fn fixture_folder() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let album = dir.path().join("Album");
        fs::create_dir(&album).unwrap();
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        for entry in fs::read_dir(&fixtures).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|extension| extension != "sh") {
                fs::copy(&path, album.join(path.file_name().unwrap())).unwrap();
            }
        }
        fs::write(dir.path().join("broken.mp3"), b"not audio").unwrap();
        fs::write(dir.path().join("notes.txt"), b"not listed").unwrap();
        // Vorbis comments may contain NUL characters, which GTK text cannot hold.
        let nul = dir.path().join("nul.flac");
        fs::copy(fixtures.join("tone.flac"), &nul).unwrap();
        let mut comments = VorbisComments::default();
        comments.insert("TITLE".into(), "foo\0bar".into());
        comments
            .save_to_path(&nul, WriteOptions::default())
            .unwrap();

        dir
    }

    /// Loaded values appear, and only tag cells the file can store are editable.
    fn loaded_cells(canvas: &Canvas) {
        let title = field(Column::Tag(Field::Title));
        let format = field(Column::Format);
        let (first, broken) = canvas.with_grid(|grid| {
            (
                grid.value(CellId {
                    record: RecordId(0),
                    field: format,
                })
                .into_owned(),
                grid.editable(CellId {
                    record: RecordId(8),
                    field: title,
                }),
            )
        });
        assert_eq!(first, "AIFF", "the first file, Album/tone.aiff, has loaded");
        assert!(!broken, "a file that failed to load stays read-only");
        assert!(canvas.with_grid(|grid| {
            grid.editable(CellId {
                record: RecordId(0),
                field: title,
            }) && !grid.editable(CellId {
                record: RecordId(0),
                field: format,
            })
        }));

        let nul_title = Position {
            row: 9,
            column: title.0,
        };
        canvas.with_grid(|grid| grid.select(nul_title, Select::Replace));
        canvas.activate_action("grid.edit", None).unwrap();
        assert!(canvas.editor().is_none(), "no editor for NUL text");
        assert_eq!(
            canvas.with_grid(|grid| grid.text(nul_title).into_owned()),
            "foo\u{2400}bar"
        );
    }

    fn artist_entry(view: &crate::ui::View) -> gtk::Entry {
        let panel = view.layout.first_child().unwrap().last_child().unwrap();
        panel.set_visible(true);
        let content = panel
            .downcast::<gtk::ScrolledWindow>()
            .unwrap()
            .child()
            .and_downcast::<gtk::Viewport>()
            .unwrap()
            .child()
            .unwrap();
        wait_for(|| content.first_child().unwrap().next_sibling().is_some());
        content
            .first_child()
            .unwrap()
            .next_sibling()
            .unwrap()
            .next_sibling()
            .unwrap()
            .last_child()
            .and_downcast::<gtk::Entry>()
            .unwrap()
    }

    fn save_and_undo(view: &crate::ui::View, root: &Path) {
        use slop_media_organizer::tags;
        let canvas = &view.canvas;
        let artist = field(Column::Tag(Field::Artist));
        let path = root.join("Album/tone.flac");
        let before = tags::read(&path).unwrap().fields;
        let invalid = CellId {
            record: RecordId(2),
            field: field(Column::Tag(Field::TrackNumber)),
        };
        canvas.with_grid(|grid| {
            assert!(grid.edit(invalid, "01"));
            grid.select(
                Position {
                    row: 1,
                    column: artist.0,
                },
                Select::Replace,
            );
        });
        let form_artist = artist_entry(view);
        canvas.activate_action("grid.edit", None).unwrap();
        let entry = canvas.editor().expect("cell editor");
        entry.set_text("First; Second");
        canvas.activate_action("batch.save", None).unwrap();
        wait_for(|| view.status.text().starts_with("Saving "));
        assert!(!canvas.is_sensitive());
        let window = canvas.root().and_downcast::<gtk::Window>().unwrap();
        window.close();
        assert_eq!(
            view.status.text(),
            "Wait for the current batch to finish before closing"
        );
        assert!(window.is_visible());
        wait_for(|| view.status.text() == "Saved 1 of 2 · 1 failed");
        assert!(canvas.is_sensitive());
        wait_for(|| form_artist.text() == "First; Second");
        assert_eq!(
            tags::read(&path).unwrap().fields[&Field::Artist],
            ["First", "Second"]
        );
        assert_eq!(canvas.pending_edits(), 1);
        canvas.with_grid(|grid| {
            assert_eq!(grid.value(invalid), "01");
            assert_eq!(
                grid.value(CellId {
                    record: invalid.record,
                    field: field(Column::Status)
                }),
                concat!(
                    "Saving failed: Cannot edit TrackNumber: ",
                    "M4A stores numbers without leading zeros or signs"
                )
            );
        });
        canvas.activate_action("batch.undo", None).unwrap();
        wait_for(|| view.status.text() == "Restored 1 of 1 · 0 failed");
        assert_eq!(tags::read(&path).unwrap().fields, before);
        wait_for(|| form_artist.text().is_empty());
        assert_eq!(canvas.pending_edits(), 1);
        canvas.with_grid(|grid| {
            assert!(grid.edit(invalid, ""));
            assert_eq!(
                grid.value(CellId {
                    record: RecordId(1),
                    field: artist
                }),
                ""
            );
        });
        assert_eq!(canvas.pending_edits(), 0);
    }

    fn id3_cancellation(view: &crate::ui::View, root: &Path) {
        use slop_media_organizer::tags;
        let path = root.join("Album/tone.mp3");
        let before = fs::read(&path).unwrap();
        let cell = CellId {
            record: RecordId(3),
            field: field(Column::Tag(Field::Comment)),
        };
        view.canvas
            .with_grid(|grid| assert!(grid.edit(cell, "x; y")));
        let action = |name| view.canvas.activate_action(name, None).unwrap();
        action("batch.save");
        respond("Cancel");
        wait_for(|| view.status.text() == "Save cancelled");
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(view.canvas.pending_edits(), 1);
        action("batch.save");
        respond("Save");
        wait_for(|| view.status.text() == "Saved 1 of 1 · 0 failed");
        assert_eq!(tags::read(&path).unwrap().fields[&Field::Comment], ["x; y"]);
        let saved = fs::read(&path).unwrap();
        action("batch.undo");
        respond("Cancel");
        wait_for(|| view.status.text() == "Undo Save cancelled");
        assert_eq!(fs::read(&path).unwrap(), saved);
        action("batch.undo");
        respond("Undo Save");
        wait_for(|| view.status.text() == "Restored 1 of 1 · 0 failed");
        assert!(
            !tags::read(&path)
                .unwrap()
                .fields
                .contains_key(&Field::Comment)
        );
    }

    fn reopen(browser: &Rc<Browser>, view: &crate::ui::View, path: &Path, status: &str) {
        let path = path.to_owned();
        let opened = run(browser, |browser| async move { browser.open(path).await });
        wait_for(|| opened.get() && view.status.text() == status);
    }

    fn repair_without_undo(browser: &Rc<Browser>, view: &crate::ui::View) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("repair.mp3");
        let fixture =
            fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.mp3"))
                .unwrap();
        // Replace the fixture's empty ID3 header with a v2.3 artist containing two values.
        let audio = fixture
            .windows(2)
            .position(|bytes| bytes == [0xff, 0xfb])
            .unwrap();
        let header = b"ID3\x03\0\0\0\0\0\x0eTPE1\0\0\0\x04\0\0\0A\0B";
        fs::write(&path, [header.as_slice(), &fixture[audio..]].concat()).unwrap();
        reopen(browser, view, dir.path(), "1 file");
        let cell = CellId {
            record: RecordId(0),
            field: field(Column::Tag(Field::Artist)),
        };
        view.canvas.with_grid(|grid| {
            assert_eq!(grid.value(cell), "A; B");
            assert!(grid.edit(cell, "C"));
        });
        view.canvas.activate_action("batch.save", None).unwrap();
        respond("Save");
        wait_for(|| view.status.text() == "Saved 1 of 1 · 0 failed · 1 cannot be undone");
        view.canvas.with_grid(|grid| {
            assert_eq!(
                grid.value(CellId {
                    field: field(Column::Status),
                    ..cell
                }),
                "Saved. Undo Save cannot restore this file's previous values"
            );
        });
        view.canvas.activate_action("batch.undo", None).unwrap();
        assert_eq!(view.status.text(), "No save to undo");
    }

    fn blocked_rename(view: &crate::ui::View) {
        let canvas = &view.canvas;
        let name = Position {
            row: 2,
            column: field(Column::FileName).0,
        };
        canvas.with_grid(|grid| {
            grid.select(name, Select::Replace);
            assert_eq!(grid.fill("Other.flac"), 1);
            assert!(grid.edit(
                grid.cell(Position {
                    row: 2,
                    column: field(Column::Tag(Field::Title)).0
                }),
                "Saved title"
            ));
        });
        canvas.activate_action("batch.save", None).unwrap();
        wait_for(|| {
            view.status.text() == "0 fully saved · 1 partial (tags saved, rename failed) · 0 failed"
        });
        assert_eq!(canvas.pending_edits(), 1);
        canvas.with_grid(|grid| {
            assert_eq!(grid.text(name), "Other.flac");
            assert!(
                grid.text(Position {
                    row: 2,
                    column: field(Column::Status).0
                })
                .contains("Rename failed")
            );
        });
        canvas.activate_action("batch.undo", None).unwrap();
        wait_for(|| view.status.text() == "Restored 1 of 1 · 0 failed");
        canvas.with_grid(|grid| {
            assert_eq!(
                grid.text(Position {
                    row: 2,
                    column: field(Column::Tag(Field::Title)).0
                }),
                ""
            );
            assert_eq!(grid.text(name), "Other.flac");
            assert_eq!(grid.undo(), 1);
            assert_eq!(grid.text(name), "01 - First.flac");
        });
    }

    fn bulk_file_names(canvas: &crate::ui::Canvas) {
        use crate::ui::apply_dialog;
        use gtk::subclass::prelude::ObjectSubclassIsExt;
        let first = Position {
            row: 0,
            column: field(Column::FileName).0,
        };
        canvas.with_grid(|grid| {
            let name = grid.cell(first);
            assert!(!grid.edit(name, "bad.mp3"));
            assert!(!grid.edit(name, "../bad.flac"));
            grid.select(first, Select::Replace);
        });
        canvas.activate_action("grid.upper", None).unwrap();
        canvas.with_grid(|grid| assert_eq!(grid.text(first), "01 - FIRST.flac"));
        canvas.activate_action("grid.undo", None).unwrap();
        apply_dialog(canvas, "grid.fill", "Fill with Value", "wrong.mp3");
        assert_eq!(
            canvas.imp().edit_status.upgrade().unwrap().text(),
            "0 cells changed · 1 invalid file name skipped"
        );
    }

    fn conversions(browser: &Rc<Browser>, view: &crate::ui::View) {
        use crate::ui::apply_dialog;
        use gtk::subclass::prelude::ObjectSubclassIsExt;
        use slop_media_organizer::tags;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let original = root.join("01 - First.flac");
        let target = root.join("Song 01 First.flac");
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac"),
            &original,
        )
        .unwrap();
        fs::copy(&original, root.join("Other.flac")).unwrap();
        fs::copy(&original, root.join("02 - Unselected.flac")).unwrap();
        reopen(browser, view, root, "3 files");
        let canvas = &view.canvas;
        let action = |name| canvas.activate_action(name, None).unwrap();
        let text =
            |row, column| canvas.with_grid(|grid| grid.text(Position { row, column }).into_owned());
        let position = |row, column| Position {
            row,
            column: field(column).0,
        };
        bulk_file_names(canvas);
        canvas.with_grid(|grid| {
            grid.select(position(0, Column::Tag(Field::Album)), Select::Replace);
            grid.select(position(2, Column::Tag(Field::Album)), Select::Add);
        });
        let import = || {
            apply_dialog(
                canvas,
                "grid.from-name",
                "Tags from File Name",
                "%track% - %title%",
            );
        };
        let expand = || {
            apply_dialog(
                canvas,
                "grid.to-name",
                "File Name from Tags",
                "Song %track:2% %title%",
            );
        };
        expand();
        assert_eq!(
            canvas.imp().edit_status.upgrade().unwrap().text(),
            "0 cells changed · 2 skipped · See Status"
        );
        assert_eq!(
            text(0, field(Column::Status).0),
            "All template fields are empty"
        );
        import();
        assert_eq!(canvas.pending_edits(), 2);
        assert_eq!(text(0, field(Column::Tag(Field::TrackNumber)).0), "1");
        assert_eq!(text(0, field(Column::Tag(Field::Title)).0), "First");
        assert_eq!(
            text(2, field(Column::Status).0),
            "File name did not match pattern"
        );
        action("grid.undo");
        assert_eq!(canvas.pending_edits(), 0);
        import();
        canvas.with_grid(|grid| {
            grid.select(position(0, Column::Tag(Field::Album)), Select::Replace);
        });
        expand();
        assert_eq!(text(0, field(Column::FileName).0), "Song 01 First.flac");
        action("grid.undo");
        assert_eq!(text(0, field(Column::FileName).0), "01 - First.flac");
        expand();
        action("batch.save");
        wait_for(|| view.status.text() == "Saved 1 of 1 · 0 failed");
        assert_eq!(canvas.pending_edits(), 0);
        assert_eq!(
            tags::read(&target).unwrap().fields[&Field::Title],
            ["First"]
        );
        assert_eq!(text(0, field(Column::FileName).0), "Song 01 First.flac");
        reopen(browser, view, root, "3 files");
        assert_eq!(text(2, field(Column::FileName).0), "Song 01 First.flac");
        action("batch.undo");
        wait_for(|| view.status.text() == "Restored 1 of 1 · 0 failed");
        assert_eq!(text(2, field(Column::FileName).0), "01 - First.flac");
        assert_eq!(text(2, field(Column::Tag(Field::Title)).0), "");
        assert!(original.exists() && !target.exists());
        blocked_rename(view);
    }

    fn partial_undo(browser: &Rc<Browser>, view: &crate::ui::View) {
        use slop_media_organizer::tags;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let album = root.join("sub");
        fs::create_dir(&album).unwrap();
        let first = root.join("a.flac");
        let second = album.join("b.flac");
        let alias = root.join("alias.flac");
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac"),
            &first,
        )
        .unwrap();
        fs::copy(&first, &second).unwrap();
        std::os::unix::fs::symlink(&first, &alias).unwrap();
        let original = fs::read(&first).unwrap();
        let title = |row| CellId {
            record: RecordId(row),
            field: field(Column::Tag(Field::Title)),
        };
        reopen(browser, view, root, "3 files");
        let action = |name| view.canvas.activate_action(name, None).unwrap();
        view.canvas.with_grid(|grid| {
            assert!(grid.edit(title(0), "First"));
            assert!(grid.edit(title(1), "Alias"));
        });
        action("batch.save");
        wait_for(|| view.status.text() == "Saved 0 of 2 · 2 failed");
        assert_eq!(fs::read(&first).unwrap(), original);
        assert_eq!(view.canvas.pending_edits(), 2);
        view.canvas.with_grid(|grid| {
            for row in 0..2 {
                assert_eq!(
                    grid.value(CellId {
                        field: field(Column::Status),
                        ..title(row)
                    }),
                    "Saving failed: Multiple edited rows point to this file. Edit only one"
                );
            }
            assert!(grid.edit(title(1), ""));
            assert!(grid.edit(title(2), "Second"));
        });
        action("batch.save");
        wait_for(|| view.status.text() == "Saved 2 of 2 · 0 failed");
        reopen(browser, view, &album, "1 file");
        action("batch.undo");
        wait_for(|| {
            view.status.text()
                == "Restored 1 of 2 · 1 failed · Reopen the folder for 1 missing or unreadable file"
        });
        assert_eq!(tags::read(&first).unwrap().fields[&Field::Title], ["First"]);
        assert!(
            !tags::read(&second)
                .unwrap()
                .fields
                .contains_key(&Field::Title)
        );
        view.canvas
            .with_grid(|grid| assert_eq!(grid.value(title(0)), ""));
        reopen(browser, view, root, "3 files");
        action("batch.undo");
        wait_for(|| view.status.text() == "Restored 1 of 1 · 0 failed");
        assert!(
            !tags::read(&first)
                .unwrap()
                .fields
                .contains_key(&Field::Title)
        );
    }

    fn close_with_form_edit(window: &gtk::Window, view: &crate::ui::View) {
        view.canvas
            .with_grid(|grid| grid.select(Position { row: 1, column: 2 }, Select::Replace));
        let entry = artist_entry(view);
        wait_for(|| entry.is_editable());
        entry.set_text("Unsaved");
        window.close();
        respond("Cancel");
        wait_for(|| view.canvas.pending_edits() == 1);
        assert!(window.is_visible());
        window.close();
        respond("Discard Edits");
        wait_for(|| !window.is_visible());
    }

    /// Unsaved edits, including text typed into an open editor, are discarded only with consent.
    fn unsaved_edits_need_consent(browser: &Rc<Browser>, view: &crate::ui::View) {
        let title = field(Column::Tag(Field::Title));
        // Text typed into the editor but not committed still counts as an unsaved edit.
        let first_title = Position {
            row: 0,
            column: title.0,
        };
        view.canvas
            .with_grid(|grid| grid.select(first_title, Select::Replace));
        view.canvas.activate_action("grid.edit", None).unwrap();
        let entry = view.canvas.editor().expect("cell editor");
        entry.set_text("Typed");
        assert_eq!(view.canvas.pending_edits(), 0);
        let kept = run(browser, |browser| async move {
            assert!(!browser.set_subfolders(false).await);
        });
        respond("Cancel");
        wait_for(|| kept.get());
        assert!(browser.subfolders());
        assert_eq!(view.canvas.pending_edits(), 1);
        assert_eq!(
            view.canvas
                .with_grid(|grid| grid.text(first_title).into_owned()),
            "Typed"
        );

        let discarded = run(browser, |browser| async move {
            assert!(browser.set_subfolders(false).await);
        });
        respond("Discard Edits");
        wait_for(|| discarded.get());
        // The setting changes as soon as the user agrees, before the folder has been listed.
        assert!(!browser.subfolders());
        wait_for(|| view.status.text() == "2 files · 1 could not be read");
        assert!(!browser.subfolders());
        assert_eq!(view.canvas.pending_edits(), 0);
    }

    fn field(column: Column) -> FieldId {
        FieldId(COLUMNS.iter().position(|&known| known == column).unwrap())
    }

    /// Run `task` on the main loop and return a flag that is set when it finishes.
    fn run<F: Future<Output = ()> + 'static>(
        browser: &Rc<Browser>,
        task: impl FnOnce(Rc<Browser>) -> F,
    ) -> Rc<Cell<bool>> {
        let done = Rc::new(Cell::new(false));
        let future = task(Rc::clone(browser));
        let flag = Rc::clone(&done);
        glib::spawn_future_local(async move {
            future.await;
            flag.set(true);
        });
        done
    }

    /// Press the button labelled `label` in the open alert dialog.
    fn respond(label: &str) {
        let find = || {
            gtk::Window::list_toplevels()
                .into_iter()
                .filter_map(|window| window.downcast::<gtk::Window>().ok())
                .filter(gtk::prelude::WidgetExt::is_visible)
                .filter(|window| window.is_modal() && window.transient_for().is_some())
                .find_map(|window| button(window.upcast_ref(), label))
        };
        wait_for(|| find().is_some());
        let button = find().unwrap();
        let dialog = button.root().and_downcast::<gtk::Window>().unwrap();
        button.emit_clicked();
        wait_for(|| !dialog.is_visible());
    }

    fn button(widget: &gtk::Widget, label: &str) -> Option<gtk::Button> {
        if let Some(button) = widget.downcast_ref::<gtk::Button>()
            && button.label().as_deref() == Some(label)
        {
            return Some(button.clone());
        }
        let mut child = widget.first_child();
        while let Some(widget) = child {
            if let Some(found) = button(&widget, label) {
                return Some(found);
            }
            child = widget.next_sibling();
        }
        None
    }

    fn progress(loaded: u32, failed: u32, total: u32) -> Progress {
        Progress {
            loaded,
            failed,
            total,
        }
    }

    #[test]
    fn status_reports_progress_failures_and_unlisted() {
        assert_eq!(status(progress(0, 0, 0), 0), "No audio files found");
        assert_eq!(status(progress(0, 0, 1), 0), "Reading tags: 0 of 1 file");
        assert_eq!(
            status(progress(3, 1, 10), 0),
            "Reading tags: 4 of 10 files · 1 could not be read"
        );
        assert_eq!(status(progress(1, 0, 1), 0), "1 file");
        assert_eq!(
            status(progress(8, 2, 10), 1),
            "10 files · 2 could not be read · 1 item could not be listed"
        );
        assert_eq!(
            status(progress(0, 0, 0), 3),
            "No audio files found · 3 items could not be listed"
        );
    }
}
