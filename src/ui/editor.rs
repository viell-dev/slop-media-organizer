//! The tag editor: the grid on a fixed list of files, read in the background, with Save and
//! Undo Save. The library opens it as a modal dialog on the selected files.

mod saving;

pub(super) use saving::UndoHistory;

use std::{
    cell::RefCell,
    num::NonZeroUsize,
    path::PathBuf,
    rc::{Rc, Weak},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Duration,
};

use gtk::{glib, prelude::*};
use slop_media_organizer::{
    folder::{self, Loaded, Loading, Progress, Records},
    grid::Grid,
};

use super::canvas::Canvas;

/// The application's name, shown in the window title.
pub(super) const APP_NAME: &str = "Media Organizer";

/// How often loaded files are moved into the grid while files load.
const DELIVERY_INTERVAL: Duration = Duration::from_millis(50);

/// Loader threads. Reading tags mostly waits on storage, so this exceeds the core count of small
/// machines; on a network share, round trips rather than processing set the pace.
pub(super) const LOADER_THREADS: NonZeroUsize = NonZeroUsize::new(8).expect("nonzero");

/// The files shown in the grid and the background work filling it.
pub(super) struct Editor {
    window: glib::WeakRef<gtk::Window>,
    canvas: Canvas,
    status: gtk::Label,
    /// The session's Undo Save history, shared with the library and later editors.
    undo: UndoHistory,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    /// Counts opened file lists, so files read for an earlier list are ignored.
    generation: u64,
    saving: bool,
    loading: Option<Loading>,
    delivery: Option<glib::SourceId>,
    /// Runs once when the window has agreed to close.
    closed: Option<Box<dyn FnOnce()>>,
}

/// Open the editor on `files`, given as full paths in display order, in a modal window over
/// `parent`. `columns` keeps the editor's column layout.
///
/// `closed` runs after the window has closed: once a running save has finished and the user has
/// agreed to discard any unsaved edits.
pub(super) fn open_dialog(
    parent: &gtk::Window,
    files: Vec<PathBuf>,
    undo: UndoHistory,
    columns: PathBuf,
    closed: impl FnOnce() + 'static,
) -> gtk::Window {
    let view = super::build(Editor::empty_grid());
    let title = match files.len() {
        1 => "Edit Tags of 1 File".to_owned(),
        count => format!("Edit Tags of {count} Files"),
    };
    let window = gtk::Window::builder()
        .title(title)
        .modal(true)
        .transient_for(parent)
        .destroy_with_parent(true)
        .default_width(1100)
        .default_height(640)
        .child(&view.layout)
        .build();
    // Application shortcuts such as Ctrl+S reach only windows the application knows.
    window.set_application(parent.application().as_ref());
    view.canvas.configure_column_settings(columns);
    let editor = Editor::new(window.upcast_ref(), view.canvas.clone(), view.status, undo);
    let header = gtk::HeaderBar::new();
    editor.install_save_actions(window.upcast_ref(), &header);
    window.set_titlebar(Some(&header));
    editor.state.borrow_mut().closed = Some(Box::new(closed));
    editor.open(files);
    window.present();
    window
}

impl Editor {
    pub(super) fn new(
        window: &gtk::Window,
        canvas: Canvas,
        status: gtk::Label,
        undo: UndoHistory,
    ) -> Rc<Self> {
        Rc::new(Self {
            window: window.downgrade(),
            canvas,
            status,
            undo,
            state: RefCell::default(),
        })
    }

    /// An empty grid with the file columns.
    pub(super) fn empty_grid() -> Grid {
        Grid::new(Box::new(Records::new(PathBuf::new(), Vec::new())))
    }

    /// Show `files`, given as full paths, in that order and start reading their tags.
    ///
    /// The Folder column is relative to the deepest folder containing them all.
    pub(super) fn open(self: &Rc<Self>, files: Vec<PathBuf>) {
        if self.state.borrow().saving {
            return;
        }
        self.stop();
        self.state.borrow_mut().generation += 1;
        let root = common_folder(&files);
        let relative = files
            .iter()
            .map(|file| file.strip_prefix(&root).unwrap_or(file).to_owned())
            .collect();
        let records = Records::new(root, relative);
        let progress = records.progress();
        self.canvas.set_grid(Grid::new(Box::new(records)));
        self.status.set_text(&status(progress));
        if progress.done() {
            return;
        }

        let (sender, receiver) = mpsc::channel();
        let loading = folder::load(files, LOADER_THREADS, move |loaded| {
            sender.send(loaded).is_ok()
        });
        let editor = Rc::downgrade(self);
        let delivery =
            glib::timeout_add_local(DELIVERY_INTERVAL, move || deliver(&editor, &receiver));
        let mut state = self.state.borrow_mut();
        state.loading = Some(loading);
        state.delivery = Some(delivery);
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

    /// Stop background work and save the column layout as the window closes, then run the
    /// closing callback once the window is gone.
    fn closing(&self) {
        self.stop();
        self.canvas.flush_column_settings();
        if let Some(closed) = self.state.borrow_mut().closed.take() {
            glib::idle_add_local_once(closed);
        }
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
        self.status.set_text(&status(progress));
        if finished || progress.done() {
            let mut state = self.state.borrow_mut();
            state.loading = None;
            // Returning `Break` removes the source, so it must not be removed again.
            state.delivery = None;
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    }

    /// Stop reading files. Workers finish the files they are reading and exit.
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

impl Drop for Editor {
    fn drop(&mut self) {
        self.stop();
    }
}

fn deliver(editor: &Weak<Editor>, receiver: &Receiver<Loaded>) -> glib::ControlFlow {
    match editor.upgrade() {
        Some(editor) => editor.receive(receiver),
        None => glib::ControlFlow::Break,
    }
}

/// The deepest folder containing every file, or the root of the file system.
fn common_folder(files: &[PathBuf]) -> PathBuf {
    let mut folders = files.iter().filter_map(|file| file.parent());
    let Some(first) = folders.next() else {
        return PathBuf::new();
    };
    folders.fold(first.to_owned(), |common, folder| {
        common
            .components()
            .zip(folder.components())
            .take_while(|(a, b)| a == b)
            .map(|(component, _)| component)
            .collect()
    })
}

/// The status line for reading the files' tags.
fn status(progress: Progress) -> String {
    let read = progress.loaded + progress.failed;
    let mut parts = vec![if progress.total == 0 {
        "No files".to_owned()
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
    parts.join(" · ")
}

pub(super) fn count<T: Copy + std::fmt::Display + PartialEq + From<u8>>(
    number: T,
    one: &str,
    many: &str,
) -> String {
    let noun = if number == T::from(1) { one } else { many };
    format!("{number} {noun}")
}

#[cfg(test)]
pub(super) mod tests {
    use std::{fs, path::Path};

    use lofty::{config::WriteOptions, id3::v2::Id3v2Tag, ogg::tag::VorbisComments, prelude::*};
    use slop_media_organizer::{
        folder::{COLUMNS, Column},
        grid::{CellId, FieldId, Position, RecordId, Select},
        tags::Field,
    };

    use super::*;
    use crate::ui::wait_for;

    /// Open the fixture files, let them load in the background, save and undo, and confirm that
    /// unsaved edits are only discarded with consent.
    pub(in crate::ui) fn open_files() {
        let dir = fixture_folder();
        let view = super::super::build(Editor::empty_grid());
        let window = gtk::Window::builder()
            .default_width(900)
            .default_height(400)
            .child(&view.layout)
            .build();
        let editor = Editor::new(
            &window,
            view.canvas.clone(),
            view.status.clone(),
            UndoHistory::default(),
        );
        let header = gtk::HeaderBar::new();
        editor.install_save_actions(&window, &header);
        window.set_titlebar(Some(&header));
        window.present();

        reopen(&editor, &view, dir.path(), "10 files · 1 could not be read");
        loaded_cells(&view.canvas);
        save_and_undo(&view, dir.path());
        id3_cancellation(&view, dir.path());
        conversions(&editor, &view);
        partial_undo(&editor, &view);
        repair_without_undo(&editor, &view);
        reopen(&editor, &view, dir.path(), "10 files · 1 could not be read");
        unsaved_edits_need_consent(&window, &view);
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
        let mut id3 = Id3v2Tag::new();
        id3.set_title("Wave".into());
        id3.save_to_path(dir.path().join("Album/tone.wav"), WriteOptions::new())
            .unwrap();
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
                grid.invalid_reason(invalid),
                Some("M4A stores numbers without leading zeros or signs")
            );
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
            assert_eq!(grid.invalid_reason(invalid), None);
            assert_eq!(
                grid.value(CellId {
                    field: field(Column::Status),
                    ..invalid
                }),
                ""
            );
            assert_eq!(
                grid.value(CellId {
                    record: RecordId(1),
                    field: artist
                }),
                ""
            );
        });
        assert_eq!(canvas.pending_edits(), 0);
        canvas.activate_action("batch.save", None).unwrap();
        assert_eq!(view.status.text(), "No pending edits");
        assert_eq!(canvas.with_grid(Grid::undo), 0);
    }

    fn id3_cancellation(view: &crate::ui::View, root: &Path) {
        use slop_media_organizer::tags;
        let path = root.join("Album/tone.wav");
        let before = fs::read(&path).unwrap();
        let cell = CellId {
            record: RecordId(6),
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

    /// Open the audio files in `folder` and its subfolders and wait for `status`.
    fn reopen(editor: &Rc<Editor>, view: &crate::ui::View, folder: &Path, status: &str) {
        let files = folder::scan(folder, true)
            .unwrap()
            .files
            .into_iter()
            .map(|file| folder.join(file))
            .collect();
        editor.open(files);
        wait_for(|| view.status.text() == status);
    }

    fn repair_without_undo(editor: &Rc<Editor>, view: &crate::ui::View) {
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
        reopen(editor, view, dir.path(), "1 file");
        let cell = CellId {
            record: RecordId(0),
            field: field(Column::Tag(Field::Artist)),
        };
        view.canvas.with_grid(|grid| {
            assert_eq!(grid.value(cell), "A; B");
            assert!(grid.edit(cell, "C"));
        });
        view.canvas.activate_action("batch.save", None).unwrap();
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

    fn conversions(editor: &Rc<Editor>, view: &crate::ui::View) {
        use crate::ui::apply_dialog;
        use gtk::subclass::prelude::ObjectSubclassIsExt;
        use slop_media_organizer::tags;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let original = root.join("01 - First.flac");
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac"),
            &original,
        )
        .unwrap();
        fs::copy(&original, root.join("Other.flac")).unwrap();
        fs::copy(&original, root.join("02 - Unselected.flac")).unwrap();
        reopen(editor, view, root, "3 files");
        let canvas = &view.canvas;
        let action = |name| canvas.activate_action(name, None).unwrap();
        let text = |row, column| {
            let column = field(column).0;
            canvas.with_grid(|grid| grid.text(Position { row, column }).into_owned())
        };
        let album = |row| Position {
            row,
            column: field(Column::Tag(Field::Album)).0,
        };
        canvas.with_grid(|grid| {
            assert!(!grid.edit(
                CellId {
                    record: RecordId(0),
                    field: field(Column::FileName)
                },
                "renamed.flac"
            ));
            grid.select(album(0), Select::Replace);
            grid.select(album(2), Select::Add);
        });
        let import = || {
            apply_dialog(
                canvas,
                "grid.from-name",
                "Tags from File Name",
                "%track% - %title%",
            );
        };
        import();
        assert_eq!(
            canvas.imp().edit_status.upgrade().unwrap().text(),
            "2 cells changed · 1 skipped · See Status"
        );
        assert_eq!(canvas.pending_edits(), 2);
        assert_eq!(text(0, Column::Tag(Field::TrackNumber)), "1");
        assert_eq!(text(0, Column::Tag(Field::Title)), "First");
        assert_eq!(text(1, Column::Tag(Field::Title)), "");
        assert_eq!(text(2, Column::Status), "File name did not match pattern");
        action("grid.undo");
        assert_eq!(canvas.pending_edits(), 0);
        import();
        action("batch.save");
        wait_for(|| view.status.text() == "Saved 1 of 1 · 0 failed");
        assert_eq!(canvas.pending_edits(), 0);
        let title = |path: &Path| tags::read(path).unwrap().fields.remove(&Field::Title);
        assert_eq!(title(&original), Some(vec!["First".to_owned()]));
        reopen(editor, view, root, "3 files");
        assert_eq!(text(0, Column::FileName), "01 - First.flac");
        action("batch.undo");
        wait_for(|| view.status.text() == "Restored 1 of 1 · 0 failed");
        assert_eq!(text(0, Column::Tag(Field::Title)), "");
        assert_eq!(title(&original), None);
    }

    fn partial_undo(editor: &Rc<Editor>, view: &crate::ui::View) {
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
        reopen(editor, view, root, "3 files");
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
        reopen(editor, view, &album, "1 file");
        action("batch.undo");
        wait_for(|| {
            view.status.text()
                == "Restored 1 of 2 · 1 failed · 1 file is not open here or could not be read. \
                    Use Undo Last Save in the library"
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
        reopen(editor, view, root, "3 files");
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
        // The form still shows the previous selection, which was editable too. Let it catch up
        // before typing, or the update would replace the text.
        let context = glib::MainContext::default();
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_millis(100) {
            context.iteration(false);
            std::thread::sleep(Duration::from_millis(5));
        }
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

    /// Text typed into an open cell editor counts as an unsaved edit when the window closes.
    fn unsaved_edits_need_consent(window: &gtk::Window, view: &crate::ui::View) {
        let title = field(Column::Tag(Field::Title));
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
        window.close();
        respond("Cancel");
        wait_for(|| view.canvas.pending_edits() == 1);
        assert!(window.is_visible());
        assert_eq!(
            view.canvas
                .with_grid(|grid| grid.text(first_title).into_owned()),
            "Typed"
        );
        view.canvas.activate_action("grid.undo", None).unwrap();
        assert_eq!(view.canvas.pending_edits(), 0);
    }

    fn field(column: Column) -> FieldId {
        FieldId(COLUMNS.iter().position(|&known| known == column).unwrap())
    }

    /// Press the button labelled `label` in the open alert dialog.
    pub(in crate::ui) fn respond(label: &str) {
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
    fn status_reports_progress_and_failures() {
        assert_eq!(status(progress(0, 0, 0)), "No files");
        assert_eq!(status(progress(0, 0, 1)), "Reading tags: 0 of 1 file");
        assert_eq!(
            status(progress(3, 1, 10)),
            "Reading tags: 4 of 10 files · 1 could not be read"
        );
        assert_eq!(status(progress(1, 0, 1)), "1 file");
        assert_eq!(status(progress(8, 2, 10)), "10 files · 2 could not be read");
    }

    #[test]
    fn common_folder_is_the_deepest_shared_one() {
        let paths = |paths: &[&str]| paths.iter().map(PathBuf::from).collect::<Vec<_>>();
        assert_eq!(common_folder(&[]), PathBuf::new());
        assert_eq!(common_folder(&paths(&["/a/b/c.flac"])), Path::new("/a/b"));
        assert_eq!(
            common_folder(&paths(&["/a/b/c.flac", "/a/b/d/e.flac", "/a/x.flac"])),
            Path::new("/a")
        );
        assert_eq!(
            common_folder(&paths(&["/a/c.flac", "/b/d.flac"])),
            Path::new("/")
        );
    }
}
