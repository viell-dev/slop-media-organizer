//! The tag editor reads a fixed list of files in the background. The library opens it as a
//! modal window on the selected files.

mod saving;

use std::{
    cell::RefCell,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    sync::{
        Arc,
        atomic::AtomicBool,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::Duration,
};

use gtk::{glib, prelude::*};
use slop_media_organizer::{
    folder::{self, Loaded, Loading, Progress, Records},
    grid::{CellId, Grid, Position, RecordId, Select},
    library::FileId,
    tags::{self, Custom, Kept, Metadata},
};

use super::{
    View,
    canvas::Canvas,
    custom_tags::CustomTags,
    issues::{self, ListButton},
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
    /// How many files a save changes.
    changes: gtk::Label,
    info: ListButton,
    issues: ListButton,
    /// Closes the window, or stops a save.
    cancel: gtk::Button,
    custom_tags: Rc<CustomTags>,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    /// The files in the library, by record.
    indexed: Vec<Option<FileId>>,
    /// Tells a running save to stop once it is set.
    saving: Option<Arc<AtomicBool>>,
    loading: Option<Loading>,
    delivery: Option<glib::SourceId>,
    /// Runs once when the window has agreed to close.
    closed: Option<Box<dyn FnOnce(Inodes)>>,
}

/// The inode numbers that each file had while it was open, in the order in which they were given.
/// The last one is that of the file as it was saved.
pub(super) type Inodes = Vec<Vec<u64>>;

/// Open the editor on `files`, in display order, in a modal window over `parent`. `paths` keeps
/// the editor's column layout, and `custom_tags` are the custom tags it has columns for. `settings`
/// say how it works, and `never_split` adds a name to those that are never split, or says why it
/// cannot.
///
/// `closed` runs after the window has closed: once a running save has finished and the user has
/// agreed to discard any unsaved edits.
pub(super) fn open_dialog(
    parent: &gtk::Window,
    files: Vec<File>,
    paths: &super::library::Paths,
    custom_tags: &Rc<CustomTags>,
    settings: &Settings,
    never_split: impl Fn(&str) -> Result<(), String> + 'static,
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
    let editor = Editor::new(
        window.upcast_ref(),
        &view,
        custom_tags,
        settings,
        paths.settings.clone(),
    );
    view.canvas.connect_never_split(never_split);
    // The settings name the custom tags' columns, which the grid has by now.
    view.canvas
        .configure_column_settings(paths.editor_columns.clone());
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
        settings_path: PathBuf,
    ) -> Rc<Self> {
        let canvas = view.canvas.clone();
        canvas.follow_custom_tags(custom_tags, |grid, custom| {
            grid.reshape_source(|records: &mut Records| records.set_custom(custom))
        });
        canvas.set_name_options(settings.names.clone());
        canvas.set_split_rules(settings.splitting.clone());
        let editor = Rc::new(Self {
            window: window.downgrade(),
            canvas,
            status: view.status.clone(),
            changes: view.changes.clone(),
            info: view.info.clone(),
            issues: view.issues.clone(),
            cancel: gtk::Button::with_label("Cancel"),
            custom_tags: Rc::clone(custom_tags),
            state: RefCell::default(),
        });
        editor.changes.set_tooltip_text(Some(
            "A save also writes the open files without an edit in which the settings under Metadata \
             in Files and Tag Mapping change something",
        ));
        // Reading, saving and edits raise issues, and editing a file can settle its own.
        let weak = Rc::downgrade(&editor);
        editor.canvas.connect_grid_changed(move || {
            if let Some(editor) = weak.upgrade() {
                editor.review();
            }
        });
        let weak = Rc::downgrade(&editor);
        editor.info.widget.connect_clicked(move |_| {
            if let Some(editor) = weak.upgrade() {
                editor.list_changes(settings_path.clone());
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

    /// Show what a save would do to the files.
    fn review(&self) {
        let (issues, files, edited, others) = self.canvas.read_grid(|grid| {
            grid.source::<Records>().map_or((0, 0, 0, 0), |records| {
                records.review(grid.changes());
                let others = records.other_count();
                (
                    records.issue_count(),
                    records.preview_count(),
                    records.edited_files(),
                    others,
                )
            })
        });
        self.issues.set_count(issues);
        self.info.set_files(files);
        let state = self.state.borrow();
        // The numbers change with every file that is read or written.
        let busy = state.loading.is_some() || state.saving.is_some();
        let changes = if busy {
            String::new()
        } else {
            changes(edited, others)
        };
        self.changes.set_visible(!changes.is_empty());
        self.changes.set_text(&changes);
    }

    fn list_changes(&self, settings: PathBuf) {
        let Some(window) = self.window() else { return };
        if !self.canvas.commit_edit() {
            return;
        }
        // The usual review runs at idle, after the click that committed an open cell.
        self.review();
        let previews = self.canvas.read_grid(|grid| {
            grid.source::<Records>()
                .map_or_else(Vec::new, Records::previews)
        });
        if previews.is_empty() {
            return;
        }
        let canvas = self.canvas.downgrade();
        issues::preview(&window, previews, settings, move |files| {
            if let Some(canvas) = canvas.upgrade() {
                select_files(&canvas, &files);
            }
        });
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
        if self.state.borrow().saving.is_some() {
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
        let read = move |path: &Path| tags::read(path, &custom);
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
        if self.state.borrow().saving.is_some() {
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
            drop(state);
            self.review();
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

/// How many files a save changes: those with an edit, and others.
fn changes(edited: usize, others: usize) -> String {
    let edited_files = || count(edited, "edited file", "edited files");
    match (edited, others) {
        (0, 0) => String::new(),
        (_, 0) => format!("Save changes {}", edited_files()),
        (0, _) => format!(
            "Save changes {} without an edit",
            count(others, "file", "files")
        ),
        _ => format!(
            "Save changes {} and {}",
            edited_files(),
            count(others, "other", "others")
        ),
    }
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
        save_information(dir.path());
        let (window, editor, view) = test_editor();
        reopen(&editor, &view, dir.path(), 2);
        loaded_cells(&view.canvas);
        crate::ui::canvas::assert_column_states(
            &view.canvas,
            "Italic headings in the grid mark read-only columns.",
            false,
        );
        partial_save(&window, &view, dir.path());

        let (window, editor, view) = test_editor();
        let others = fixture_folder();
        let linked = others.path().join("linked.mp3");
        fs::copy(others.path().join("Album/tone.mp3"), &linked).unwrap();
        set_version(&linked, 3);
        fs::hard_link(&linked, others.path().join("second name")).unwrap();
        reopen(&editor, &view, others.path(), 2);
        unedited_files(&window, &view, others.path());

        let (window, editor, view) = test_editor();
        conversions(&window, &editor, &view);

        let (window, editor, view) = test_editor();
        duplicate_targets(&window, &editor, &view);

        let (window, editor, view) = test_editor();
        reopen(&editor, &view, dir.path(), 1);
        unsaved_edits_need_consent(&window, &view);

        let (window, _, _) = test_editor();
        window.activate_action("batch.save", None).unwrap();
        wait_for(|| !window.is_visible());
    }

    fn test_editor() -> (gtk::Window, Rc<Editor>, crate::ui::View) {
        test_editor_with_settings(PathBuf::new())
    }

    fn test_editor_with_settings(settings: PathBuf) -> (gtk::Window, Rc<Editor>, crate::ui::View) {
        // No test of the editor defines a custom tag, so the database is never opened.
        let custom_tags = CustomTags::new(PathBuf::new());
        let view = super::super::build(Editor::empty_grid(&custom_tags.current()));
        let window = gtk::Window::builder()
            .default_width(900)
            .default_height(400)
            .child(&view.layout)
            .build();
        let editor = Editor::new(&window, &view, &custom_tags, &Settings::default(), settings);
        let header = gtk::HeaderBar::new();
        editor.install_save_actions(&window, &header);
        window.set_titlebar(Some(&header));
        window.present();
        (window, editor, view)
    }

    /// The toggle filters whole files and the details of a file. Its setting survives reopening
    /// the window, even when only changes to the files remain.
    fn save_information(root: &Path) {
        use crate::ui::{canvas::assert_label, widgets};
        use tags::Id3Version;
        let settings = root.join("settings.ini");
        let (window, editor, view) = test_editor_with_settings(settings);
        let mp3 = root.join("Album/tone.mp3");
        let original = fs::read(&mp3).unwrap();
        set_version(&mp3, 3);
        let files = [mp3.clone(), root.join("Album/tone.m4a")];
        editor.open(
            files
                .into_iter()
                .zip(1..)
                .map(|(path, id)| File {
                    path,
                    indexed: Some((FileId(id), Kept::default())),
                })
                .collect(),
        );
        wait_for(|| view.status.text().is_empty() && view.info.count() == 1);
        let info = &view.info.widget;
        let label = "Only in the library and other changes on save · 1 file";
        assert_eq!(info.tooltip_text().as_deref(), Some(label));
        assert_label(info, label);
        let open = || {
            info.emit_clicked();
            let list = issues::Opened::preview();
            let toggle = widgets::<gtk::CheckButton>(&list.window).remove(0);
            (list, toggle)
        };
        let (list, toggle) = open();
        assert!(!toggle.is_active());
        assert_eq!(list.list.model().unwrap().n_items(), 0);
        assert!(!list.show.is_sensitive());
        assert_eq!(list.note.text(), "(1 file)");
        assert!(widgets::<gtk::Label>(&list.window).iter().any(
            |label| label.is_visible() && label.text() == "No values are only in the library."
        ));
        toggle.set_active(true);
        assert!(list.issues()[0][2].contains("Convert ID3v2.3 to ID3v2.4"));
        list.window.close();

        let track = CellId {
            record: RecordId(1),
            field: field(Column::Tag(Field::TrackNumber)),
        };
        view.canvas
            .with_grid(|grid| assert!(grid.edit(track, "02")));
        wait_for(|| view.info.count() == 2);
        let (list, toggle) = open();
        assert!(toggle.is_active());
        assert_eq!(list.issues().len(), 2);
        assert!(list.issues()[1][2].contains("Track (MP4 · trkn): (empty) → “2”"));
        toggle.set_active(false);
        let rows = list.issues();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0][0], "Only in the library: tone.m4a");
        assert!(rows[0][2].contains("Track: “02” · File: “2”"));
        assert!(!rows[0][2].contains("trkn"));
        list.show.emit_clicked();
        wait_for(|| !list.window.is_visible());
        view.canvas.with_grid(|grid| {
            assert!(grid.is_selected(Position { row: 1, column: 0 }));
            assert!(!grid.is_selected(Position { row: 0, column: 0 }));
            assert_eq!(grid.undo(), 1);
        });
        wait_for(|| view.info.count() == 1);
        let mut custom = Custom::default();
        let mut rules = custom.rules().clone();
        rules.id3 = Id3Version::Same;
        custom.set_rules(rules);
        editor.custom_tags.set(&custom);
        wait_for(|| !info.is_sensitive());
        editor.custom_tags.set(&Custom::default());
        wait_for(|| view.info.count() == 1);
        window.close();
        wait_for(|| !window.is_visible());
        fs::write(mp3, original).unwrap();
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
        let (_, paste_during_save) = canvas.imp().paste_request();
        let (_, paste_after_failure) = canvas.imp().paste_request();
        canvas.activate_action("grid.edit", None).unwrap();
        let entry = canvas.editor().expect("cell editor");
        entry.set_text("First; Second");
        canvas.activate_action("batch.save", None).unwrap();
        wait_for(|| view.status.text().starts_with("Saving "));
        assert!(!canvas.is_sensitive());
        assert!(!view.changes.is_visible());
        assert!(button(window.upcast_ref(), "Stop").is_some_and(|stop| stop.is_sensitive()));
        paste_during_save(Ok(Some("Late clipboard text".into())));
        assert_eq!(artist_text(), "First; Second");
        window.close();
        assert_eq!(
            view.status.text(),
            "Wait for the save to finish, or stop it, before closing"
        );
        assert!(window.is_visible());
        // A save converts the tag of one other file, and adds a field to two.
        wait_for(|| view.status.text().starts_with("Saved"));
        assert_eq!(view.status.text(), "Saved 4 of 5 · 1 failed");
        assert!(button(window.upcast_ref(), "Cancel").is_some());
        assert_eq!(view.changes.text(), "Save changes 1 edited file");
        assert!(canvas.is_sensitive());
        paste_after_failure(Ok(Some("Another late clipboard result".into())));
        assert_eq!(artist_text(), "First; Second");
        assert_eq!(
            canvas.imp().edit_status.upgrade().unwrap().text(),
            "Paste discarded because a save started"
        );
        assert_eq!(
            tags::read(&path, &Custom::default()).unwrap().fields[&Field::Artist],
            ["First", "Second"]
        );
        assert_eq!(canvas.pending_edits(), 1);
        canvas.with_grid(|grid| {
            assert_eq!(grid.value(invalid), "01");
            assert_eq!(
                grid.invalid_reason(invalid),
                Some("M4A stores numbers without leading zeros")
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
            "Track: M4A stores numbers without leading zeros"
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

    /// Give the `ID3v2` tag that a file starts with another minor version.
    fn set_version(path: &Path, version: u8) {
        let mut bytes = fs::read(path).unwrap();
        assert_eq!(&bytes[..3], b"ID3");
        bytes[3] = version;
        fs::write(path, bytes).unwrap();
    }

    /// A save also writes files without an edit in which the settings change something, and no
    /// others. The window says so before that. One that fails is left alone by the next save.
    fn unedited_files(window: &gtk::Window, view: &crate::ui::View, root: &Path) {
        use std::os::unix::fs::MetadataExt;
        let [ogg, opus, converted] =
            ["ogg", "opus", "wav"].map(|ext| root.join(format!("Album/tone.{ext}")));
        let files = || {
            let files = folder::scan(root, true).unwrap().files.into_iter();
            let files = files.map(|file| root.join(file));
            let files = files.map(|path| (fs::metadata(&path).unwrap().ino(), path));
            files.collect::<Vec<_>>()
        };
        let before = files();
        let changes = |text| wait_for(|| view.changes.is_visible() && view.changes.text() == text);
        let titles = || {
            let issues = |grid: &Grid| grid.source::<Records>().unwrap().issues();
            let issues = view.canvas.read_grid(issues).into_iter();
            let titles = issues.map(|(issue, _)| issue.title());
            titles.filter(|title| !title.starts_with("Failed to read"))
        };
        let action = |name| view.canvas.activate_action(name, None).unwrap();
        changes("Save changes 4 files without an edit");
        assert!(titles().eq(["Save converts the tag: tone.wav"]));
        let comment = CellId {
            record: RecordId(6),
            field: field(Column::Tag(Field::Comment)),
        };
        view.canvas
            .with_grid(|grid| assert!(grid.edit(comment, "x; y")));
        changes("Save changes 1 edited file and 3 others");
        action("grid.undo");
        changes("Save changes 4 files without an edit");

        action("batch.save");
        wait_for(|| view.status.text() == "Saved 3 of 4 · 1 failed");
        wait_for(|| !view.changes.is_visible());
        assert_eq!(view.info.count(), 0);
        assert!(titles().eq(["Failed to save: linked.mp3"]));
        let after = files();
        let written = before.iter().zip(&after).filter(|(old, new)| old != new);
        let written: Vec<_> = written.map(|(_, (_, path))| path).collect();
        assert_eq!(written, [&ogg, &opus, &converted]);
        let tags = tags::read(&converted, &Custom::default()).unwrap();
        let id3 = tags.tags.get(tags::Location::Id3);
        assert_eq!(id3.unwrap().0, tags::TagKind::Id3v24);
        assert_eq!(tags.fields[&Field::Title], ["Wave"]);

        action("batch.save");
        wait_for(|| !window.is_visible());
        assert_eq!(files(), after);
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
