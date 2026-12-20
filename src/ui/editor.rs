//! The tag editor reads a fixed list of files in the background. The library opens it as a
//! modal window on the selected files.

mod saving;

use std::{
    cell::RefCell,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Duration,
};

use gtk::{glib, prelude::*};
use slop_media_organizer::{
    folder::{self, Loaded, Loading, Progress, Records},
    grid::{CellId, Grid, Position, RecordId, Select},
    library::FileId,
    tags::{self, Custom, Kept, Metadata, Writing},
};

use super::{
    View,
    canvas::Canvas,
    custom_tags::CustomTags,
    issues::{self, IssuesButton},
    settings::Settings,
};

/// The application's name, shown in the window title.
pub(super) const APP_NAME: &str = "Media Organizer";

/// How often loaded files are moved into the grid while files load.
const DELIVERY_INTERVAL: Duration = Duration::from_millis(50);

/// Loader threads. Reading tags mostly waits on storage, so this exceeds the core count of small
/// machines; on a network share, round trips rather than processing set the pace.
pub(super) const LOADER_THREADS: NonZeroUsize = NonZeroUsize::new(8).expect("nonzero");

/// A file to edit.
pub(super) struct File {
    pub(super) path: PathBuf,
    /// The file in the library, with what that keeps for it. There is none for a file that was
    /// not opened from there.
    pub(super) indexed: Option<(FileId, Kept)>,
}

impl From<PathBuf> for File {
    fn from(path: PathBuf) -> Self {
        let indexed = None;
        Self { path, indexed }
    }
}

/// The files shown in the grid and the background work filling it.
pub(super) struct Editor {
    window: glib::WeakRef<gtk::Window>,
    canvas: Canvas,
    status: gtk::Label,
    issues: IssuesButton,
    custom_tags: Rc<CustomTags>,
    writing: Writing,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    /// The files in the library, by record.
    indexed: Vec<Option<FileId>>,
    saving: bool,
    loading: Option<Loading>,
    delivery: Option<glib::SourceId>,
    /// Runs once when the window has agreed to close.
    closed: Option<Box<dyn FnOnce(Inodes)>>,
}

/// The inode numbers that each file had while it was open, in the order in which they were given.
/// The last one is that of the file as it was saved.
pub(super) type Inodes = Vec<Vec<u64>>;

/// Open the editor on `files`, in display order, in a modal window over `parent`. `columns` keeps
/// the editor's column layout, and `custom_tags` are the custom tags it has columns for. `settings`
/// say how it works.
///
/// `closed` runs after the window has closed: once a running save has finished and the user has
/// agreed to discard any unsaved edits.
pub(super) fn open_dialog(
    parent: &gtk::Window,
    files: Vec<File>,
    columns: PathBuf,
    custom_tags: &Rc<CustomTags>,
    settings: &Settings,
    closed: impl FnOnce(Inodes) + 'static,
) -> gtk::Window {
    let view = super::build(Editor::empty_grid(&custom_tags.current()));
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
    let editor = Editor::new(window.upcast_ref(), &view, custom_tags, settings);
    // The settings name the custom tags' columns, which the grid has by now.
    view.canvas.configure_column_settings(columns);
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
        view: &View,
        custom_tags: &Rc<CustomTags>,
        settings: &Settings,
    ) -> Rc<Self> {
        let canvas = view.canvas.clone();
        canvas.follow_custom_tags(custom_tags, |grid, custom| {
            grid.reshape_source(|records: &mut Records| records.set_custom(custom))
        });
        canvas.set_name_options(settings.names.clone());
        let editor = Rc::new(Self {
            window: window.downgrade(),
            canvas,
            status: view.status.clone(),
            issues: view.issues.clone(),
            custom_tags: Rc::clone(custom_tags),
            writing: settings.writing,
            state: RefCell::default(),
        });
        // Reading, saving and edits raise issues, and editing a file can settle its own.
        let weak = Rc::downgrade(&editor);
        editor.canvas.connect_grid_changed(move || {
            if let Some(editor) = weak.upgrade() {
                editor.update_issues();
            }
        });
        let weak = Rc::downgrade(&editor);
        editor.issues.widget.connect_clicked(move |_| {
            if let Some(editor) = weak.upgrade() {
                editor.list_issues();
            }
        });
        editor
    }

    fn update_issues(&self) {
        let issues = self.canvas.read_grid(|grid| {
            grid.source::<Records>().map_or(0, |records| {
                records.review(grid.changes(), self.writing);
                records.issue_count()
            })
        });
        self.issues.set_count(issues);
    }

    /// List the issues in their own window, from which the files of some can be selected here.
    fn list_issues(&self) {
        let Some(window) = self.window() else {
            return;
        };
        let issues: Vec<_> = self.canvas.read_grid(|grid| {
            let records = grid.source::<Records>();
            let issues = records.map_or_else(Vec::new, Records::issues).into_iter();
            issues.map(|(issue, file)| (issue, Some(file))).collect()
        });
        let total = issues.len();
        let canvas = self.canvas.downgrade();
        issues::open(&window, issues, total, move |files| {
            if let Some(canvas) = canvas.upgrade() {
                select_files(&canvas, &files);
            }
        });
    }

    /// An empty grid with the file columns and those of the custom tags.
    pub(super) fn empty_grid(custom: &Custom) -> Grid {
        Grid::new(Box::new(Records::new(
            PathBuf::new(),
            Vec::new(),
            custom.clone(),
        )))
    }

    /// Show `files` in that order and start reading their tags.
    ///
    /// The Folder column is relative to the deepest folder containing them all.
    pub(super) fn open(self: &Rc<Self>, files: Vec<File>) {
        if self.state.borrow().saving {
            return;
        }
        self.stop();
        let (files, indexed): (Vec<_>, Vec<_>) = files
            .into_iter()
            .map(|file| (file.path, file.indexed))
            .unzip();
        let (indexed, kept) = indexed.into_iter().map(Option::unzip).unzip();
        let root = common_folder(&files);
        let relative = files
            .iter()
            .map(|file| file.strip_prefix(&root).unwrap_or(file).to_owned())
            .collect();
        let custom = self.custom_tags.current();
        let records = Records::new(root, relative, custom.clone()).with_library(kept);
        let progress = records.progress();
        self.canvas.set_grid(Grid::new(Box::new(records)));
        self.status.set_text(&status(progress));
        self.state.borrow_mut().indexed = indexed;
        if progress.done() {
            return;
        }

        let (sender, receiver) = mpsc::channel();
        let new_id3v23 = self.writing.new_id3v23;
        let read = move |path: &Path| {
            let mut data = tags::read(path, &custom)?;
            data.set_new_id3v23(new_id3v23);
            Ok(data)
        };
        let deliver_all = move |loaded| sender.send(loaded).is_ok();
        let loading = folder::load(files, LOADER_THREADS, read, deliver_all);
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
        self.canvas.discard_pastes(None);
        self.stop();
        self.canvas.flush_column_settings();
        if let Some(closed) = self.state.borrow_mut().closed.take() {
            let inodes = self.canvas.read_grid(|grid| {
                let records = grid.source::<Records>().expect("the grid has the files");
                let files = (0..records.progress().total).map(RecordId);
                files.map(|file| records.inodes(file).to_vec()).collect()
            });
            glib::idle_add_local_once(move || closed(inodes));
        }
    }

    /// Move loaded files into the grid. Stops once every file has been delivered.
    fn receive(&self, receiver: &Receiver<Loaded<Metadata>>) -> glib::ControlFlow {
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

fn deliver(editor: &Weak<Editor>, receiver: &Receiver<Loaded<Metadata>>) -> glib::ControlFlow {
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

/// Select the whole rows of `files`, with the first of them scrolled into view.
fn select_files(canvas: &Canvas, files: &[RecordId]) {
    canvas.with_grid(|grid| {
        let field = grid.field(0);
        let mut rows: Vec<_> = files
            .iter()
            .filter_map(|&record| grid.position(CellId { record, field }))
            .map(|position| position.row)
            .collect();
        rows.sort_unstable();
        // Neighbouring rows make one range, so that selecting many files stays fast.
        for (index, run) in rows.chunk_by(|a, b| a + 1 == *b).enumerate() {
            let at = |row| Position { row, column: 0 };
            let how = if index == 0 {
                Select::Replace
            } else {
                Select::Add
            };
            grid.select_row_at(at(run[0]), how);
            if let [_, .., last] = run {
                grid.select_row_at(at(*last), Select::Extend);
            }
        }
    });
    canvas.reveal_cursor();
    canvas.grab_focus();
}

/// The status line for reading the files' tags, which is empty once they are read.
fn status(progress: Progress) -> String {
    if progress.done() {
        return String::new();
    }
    let read = progress.loaded + progress.failed;
    format!(
        "Reading tags: {read} of {}",
        count(progress.total, "file", "files")
    )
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

    use lofty::{config::WriteOptions, ogg::tag::VorbisComments, prelude::*};
    use slop_media_organizer::{
        folder::{COLUMNS, Column},
        grid::{CellId, FieldId, Position, RecordId, Select},
        tags::Field,
    };

    use super::*;
    use crate::ui::wait_for;

    /// Exercise successful saves, partial failures, and consent to discard unsaved edits.
    pub(in crate::ui) fn open_files() {
        let dir = fixture_folder();
        let (window, editor, view) = test_editor();
        reopen(&editor, &view, dir.path(), 1);
        loaded_cells(&view.canvas);
        crate::ui::canvas::assert_column_states(
            &view.canvas,
            "Italic headings in the grid mark read-only columns.",
            false,
        );
        partial_save(&window, &view, dir.path());

        let (window, editor, view) = test_editor();
        reopen(&editor, &view, dir.path(), 1);
        id3_upgrade(&window, &view, dir.path());

        let (window, editor, view) = test_editor();
        conversions(&window, &editor, &view);

        let (window, editor, view) = test_editor();
        duplicate_targets(&window, &editor, &view);

        let (window, editor, view) = test_editor();
        reopen(&editor, &view, dir.path(), 1);
        unsaved_edits_need_consent(&window, &view);
        close_with_form_edit(&window, &view);

        let (window, _, _) = test_editor();
        window.activate_action("batch.save", None).unwrap();
        wait_for(|| !window.is_visible());
    }

    fn test_editor() -> (gtk::Window, Rc<Editor>, crate::ui::View) {
        // No test of the editor defines a custom tag, so the database is never opened.
        let custom_tags = CustomTags::new(PathBuf::new());
        let view = super::super::build(Editor::empty_grid(&custom_tags.current()));
        let window = gtk::Window::builder()
            .default_width(900)
            .default_height(400)
            .child(&view.layout)
            .build();
        let editor = Editor::new(&window, &view, &custom_tags, &Settings::default());
        let header = gtk::HeaderBar::new();
        editor.install_save_actions(&window, &header);
        window.set_titlebar(Some(&header));
        window.present();
        (window, editor, view)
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
        // A v2.2 title exercises the upgrade question and both responses.
        let wav = album.join("tone.wav");
        let mut bytes = fs::read(&wav).unwrap();
        bytes.extend(b"ID3 \x15\0\0\0ID3\x02\0\0\0\0\0\x0bTT2\0\0\x05\0Wave\0");
        let size = u32::try_from(bytes.len() - 8).unwrap();
        bytes[4..8].copy_from_slice(&size.to_le_bytes());
        fs::write(wav, bytes).unwrap();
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

    fn partial_save(window: &gtk::Window, view: &crate::ui::View, root: &Path) {
        use gtk::subclass::prelude::ObjectSubclassIsExt;
        use slop_media_organizer::tags;
        let canvas = &view.canvas;
        let artist = CellId {
            record: RecordId(1),
            field: field(Column::Tag(Field::Artist)),
        };
        let artist_text = || canvas.read_grid(|grid| grid.value(artist).into_owned());
        let path = root.join("Album/tone.flac");
        let invalid = CellId {
            record: RecordId(2),
            field: field(Column::Tag(Field::TrackNumber)),
        };
        canvas.with_grid(|grid| {
            assert!(grid.edit(invalid, "01"));
            grid.select(
                Position {
                    row: 1,
                    column: artist.field.0,
                },
                Select::Replace,
            );
        });
        let form_artist = artist_entry(view);
        let (_, paste_during_save) = canvas.imp().paste_request();
        let (_, paste_after_failure) = canvas.imp().paste_request();
        canvas.activate_action("grid.edit", None).unwrap();
        let entry = canvas.editor().expect("cell editor");
        entry.set_text("First; Second");
        canvas.activate_action("batch.save", None).unwrap();
        wait_for(|| view.status.text().starts_with("Saving "));
        assert!(!canvas.is_sensitive());
        paste_during_save(Ok(Some("Late clipboard text".into())));
        assert_eq!(artist_text(), "First; Second");
        window.close();
        assert_eq!(
            view.status.text(),
            "Wait for the current batch to finish before closing"
        );
        assert!(window.is_visible());
        wait_for(|| view.status.text() == "Saved 1 of 2 · 1 failed");
        assert!(canvas.is_sensitive());
        paste_after_failure(Ok(Some("Another late clipboard result".into())));
        assert_eq!(artist_text(), "First; Second");
        assert_eq!(
            canvas.imp().edit_status.upgrade().unwrap().text(),
            "Paste discarded because a save started"
        );
        wait_for(|| form_artist.text() == "First; Second");
        assert_eq!(
            tags::read(&path, &Custom::default()).unwrap().fields[&Field::Artist],
            ["First", "Second"]
        );
        assert_eq!(canvas.pending_edits(), 1);
        canvas.with_grid(|grid| {
            assert_eq!(grid.value(invalid), "01");
            assert_eq!(
                grid.invalid_reason(invalid),
                Some("M4A stores numbers without leading zeros or signs")
            );
        });
        assert!(window.is_visible());
        issues(view, invalid.record);
        canvas.with_grid(|grid| {
            assert!(grid.edit(invalid, "1"));
            assert_eq!(grid.invalid_reason(invalid), None);
            assert_eq!(grid.source::<Records>().unwrap().issue_count(), 1);
            assert_eq!(grid.undo(), 1);
            assert_eq!(grid.value(invalid), "01");
            assert_eq!(grid.redo(), 1);
        });
        assert_eq!(canvas.pending_edits(), 1);
        let (_, paste_after_close) = canvas.imp().paste_request();
        canvas.activate_action("batch.save", None).unwrap();
        wait_for(|| !window.is_visible());
        paste_after_close(Ok(Some("Clipboard result after close".into())));
        assert_eq!(view.status.text(), "Saved 1 of 1 · 0 failed");
        assert_eq!(canvas.pending_edits(), 0);
        assert_eq!(
            tags::read(&root.join("Album/tone.m4a"), &Custom::default())
                .unwrap()
                .fields[&Field::TrackNumber],
            ["1"]
        );
    }

    /// The button counts the file that could not be read and the one that could not be saved.
    /// Its window leads to the rows of both. `unsaved` is the latter.
    fn issues(view: &crate::ui::View, unsaved: RecordId) {
        wait_for(|| view.issues.count() == 2);
        assert_eq!(view.issues.widget.tooltip_text().unwrap(), "2 issues");
        view.issues.widget.emit_clicked();
        let opened = issues::Opened::wait();
        let issues = opened.issues();
        let [unsaved_file, unread] = &issues[..] else {
            panic!("two issues, not {issues:?}");
        };
        assert_eq!(unsaved_file[0], "Failed to save: tone.m4a");
        assert_eq!(
            unsaved_file[2],
            "Track: M4A stores numbers without leading zeros or signs"
        );
        assert!(unread[0].starts_with("Failed to read: "), "{unread:?}");
        assert_eq!(unread[2], "Not a recognized audio file");
        opened.list.model().unwrap().select_all();
        wait_for(|| opened.show.is_sensitive());
        opened.show.emit_clicked();
        wait_for(|| !opened.window.is_visible());
        view.canvas.with_grid(|grid| {
            let cell = |column| {
                grid.cell(Position {
                    row: unsaved.0,
                    column,
                })
                .record
            };
            assert_eq!(cell(0), unsaved, "the rows are in their first order");
            let selected: Vec<_> = (0..grid.rows())
                .filter(|&row| grid.is_selected(Position { row, column: 1 }))
                .collect();
            assert_eq!(selected.len(), 2);
            assert_eq!(selected[0], unsaved.0);
        });
        assert!(view.canvas.is_focus());
    }

    /// The issues say that a tag is converted before a save does that.
    fn id3_upgrade(window: &gtk::Window, view: &crate::ui::View, root: &Path) {
        use slop_media_organizer::tags;
        let path = root.join("Album/tone.wav");
        let cell = CellId {
            record: RecordId(6),
            field: field(Column::Tag(Field::Comment)),
        };
        view.canvas
            .with_grid(|grid| assert!(grid.edit(cell, "x; y")));
        let action = |name| view.canvas.activate_action(name, None).unwrap();
        wait_for(|| view.issues.count() == 2);
        let issues = view
            .canvas
            .read_grid(|grid| grid.source::<Records>().unwrap().issues());
        let titles = issues.iter().map(|(issue, _)| issue.title());
        assert!(
            titles
                .into_iter()
                .any(|title| title == "Save converts the tag: tone.wav")
        );
        action("batch.save");
        wait_for(|| !window.is_visible());
        let after = tags::read(&path, &Custom::default()).unwrap();
        assert_eq!(after.tag, tags::TagKind::Id3v24);
        assert_eq!(after.fields[&Field::Comment], ["x; y"]);
    }

    /// Open the audio files in `folder` and its subfolders and wait until they are read, when
    /// this number of `issues` is left.
    fn reopen(editor: &Rc<Editor>, view: &crate::ui::View, folder: &Path, issues: usize) {
        let files = folder::scan(folder, true)
            .unwrap()
            .files
            .into_iter()
            .map(|file| folder.join(file).into())
            .collect();
        editor.open(files);
        assert!(view.status.text().starts_with("Reading tags: 0 of "));
        wait_for(|| view.status.text().is_empty());
        wait_for(|| view.issues.count() == issues);
    }

    fn conversions(window: &gtk::Window, editor: &Rc<Editor>, view: &crate::ui::View) {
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
        reopen(editor, view, root, 0);
        let canvas = &view.canvas;
        let action = |name| canvas.activate_action(name, None).unwrap();
        let text = |row, column| {
            // The fields that start hidden put later columns left of their field's number.
            let field = field(column);
            canvas.with_grid(|grid| {
                let column = (0..grid.columns())
                    .find(|&column| grid.field(column) == field)
                    .expect("the column is shown");
                grid.text(Position { row, column }).into_owned()
            })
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
            "2 cells changed · 1 file skipped"
        );
        assert_eq!(canvas.pending_edits(), 2);
        assert_eq!(text(0, Column::Tag(Field::TrackNumber)), "1");
        assert_eq!(text(0, Column::Tag(Field::Title)), "First");
        assert_eq!(text(1, Column::Tag(Field::Title)), "");
        wait_for(|| view.issues.count() == 1);
        view.issues.widget.emit_clicked();
        let opened = issues::Opened::wait();
        let issues = opened.issues();
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0][0], "Skipped: Other.flac");
        assert_eq!(issues[0][2], "File name did not match pattern");
        opened.show.emit_clicked();
        wait_for(|| !opened.window.is_visible());
        canvas.with_grid(|grid| {
            assert_eq!(grid.cursor(), Some(Position { row: 2, column: 0 }));
            let selected = (0..3).map(|row| grid.is_selected(Position { row, column: 3 }));
            assert_eq!(selected.collect::<Vec<_>>(), [false, false, true]);
            grid.select(album(0), Select::Replace);
            grid.select(album(2), Select::Add);
        });
        action("grid.undo");
        assert_eq!(canvas.pending_edits(), 0);
        import();
        action("batch.save");
        wait_for(|| !window.is_visible());
        assert_eq!(canvas.pending_edits(), 0);
        assert_eq!(
            tags::read(&original, &Custom::default()).unwrap().fields[&Field::Title],
            ["First"]
        );
    }

    fn duplicate_targets(window: &gtk::Window, editor: &Rc<Editor>, view: &crate::ui::View) {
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
        reopen(editor, view, root, 0);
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
            let issues = grid.source::<Records>().unwrap().issues();
            let files: Vec<_> = issues.iter().map(|(_, record)| *record).collect();
            assert_eq!(files, [RecordId(0), RecordId(1)]);
            for (issue, _) in issues {
                assert_eq!(
                    issue.reason(),
                    "Multiple edited rows point to this file. Edit only one"
                );
            }
            assert!(grid.edit(title(1), ""));
            assert!(grid.edit(title(2), "Second"));
        });
        action("batch.save");
        wait_for(|| !window.is_visible());
        assert_eq!(view.status.text(), "Saved 2 of 2 · 0 failed");
        assert_eq!(
            tags::read(&first, &Custom::default()).unwrap().fields[&Field::Title],
            ["First"]
        );
        assert_eq!(
            tags::read(&second, &Custom::default()).unwrap().fields[&Field::Title],
            ["Second"]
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
        let cancel = button(&window.titlebar().unwrap(), "Cancel").unwrap();
        cancel.emit_clicked();
        respond("Cancel");
        wait_for(|| view.canvas.pending_edits() == 1);
        assert!(window.is_visible());
        cancel.emit_clicked();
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

    pub(in crate::ui) fn button(widget: &gtk::Widget, label: &str) -> Option<gtk::Button> {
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
    fn status_reports_progress_until_every_file_is_read() {
        assert_eq!(status(progress(0, 0, 0)), "");
        assert_eq!(status(progress(0, 0, 1)), "Reading tags: 0 of 1 file");
        assert_eq!(status(progress(3, 1, 10)), "Reading tags: 4 of 10 files");
        assert_eq!(status(progress(8, 2, 10)), "");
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
