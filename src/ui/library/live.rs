//! Folders under **This PC** in the file list.
//!
//! A chosen folder is listed and read on a thread of its own, and nothing of it reaches the
//! index. Its files are shown through the same [`Files`] source as indexed ones, as entries of
//! a made-up library folder at the chosen path, so the columns, the selection and the tag editor
//! work as in the library. Their identities are negative, which no indexed file's is.

use std::{
    collections::HashMap,
    fmt::Write as _,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
};

use gtk::prelude::*;
use slop_media_organizer::{
    grid::{Grid, RecordId},
    library::{self as index, Content, Entry, FileId, Files, LibraryId, LiveEvent, Root, RootId},
};

use super::{
    super::editor::{LOADER_THREADS, count},
    Library, Pending,
    worker::Job,
};

/// The made-up library folder of a live list.
const ROOT: RootId = RootId(-1);

/// The files of a folder under **This PC** and the work filling them in.
pub(super) struct Live {
    /// Which listing this is. A closing editor reads its files again only in the listing it
    /// was opened from.
    pub(super) serial: u64,
    folder: PathBuf,
    subfolders: bool,
    stage: Stage,
    /// The files, in listing order.
    entries: Vec<Rc<Entry>>,
    /// How many of them the listing has read, and how many could not be read at the last try.
    read: usize,
    unreadable: usize,
    /// The number of subfolders and entries that could not be listed.
    unlisted: usize,
    /// The files to select once they are listed again, and the one to focus.
    keep: (Vec<PathBuf>, Option<PathBuf>),
    /// The listing, while it runs, and reads of edited files.
    runs: Vec<Run>,
}

enum Stage {
    Looking,
    Listed,
    TooMany(usize),
    Failed(String),
}

/// Work on a thread of its own. Dropping it cancels the work and ignores what it still reports.
struct Run {
    stop: Arc<AtomicBool>,
    events: Receiver<LiveEvent>,
    /// Whether this is the listing rather than a read of edited files.
    listing: bool,
}

impl Run {
    fn start(
        listing: bool,
        work: impl FnOnce(&AtomicBool, &dyn Fn(LiveEvent) -> bool) + Send + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let (sender, events) = mpsc::channel();
        let flag = Arc::clone(&stop);
        thread::Builder::new()
            .name("this pc listing".into())
            .spawn(move || work(&flag, &|event| sender.send(event).is_ok()))
            .expect("listing thread starts");
        Self {
            stop,
            events,
            listing,
        }
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Live {
    fn root(&self) -> Root {
        Root {
            id: ROOT,
            library: LibraryId(-1),
            path: self.folder.clone(),
        }
    }

    /// Show what was read of the file at `position` and return its new state.
    fn set(&mut self, position: usize, content: Content) -> Option<Rc<Entry>> {
        let slot = self.entries.get_mut(position)?;
        let failed = |content: &Content| usize::from(matches!(content, Content::Unreadable { .. }));
        self.unreadable = self.unreadable + failed(&content) - failed(&slot.content);
        *slot = Rc::new(Entry {
            content,
            ..Entry::clone(slot)
        });
        Some(Rc::clone(slot))
    }

    /// The position of the file with this identity.
    fn position(&self, id: FileId) -> Option<usize> {
        let position = usize::try_from(-1 - id.0).ok()?;
        (position < self.entries.len()).then_some(position)
    }

    fn reading(&self) -> bool {
        self.runs.iter().any(|run| run.listing)
    }

    /// The summary above the list, for a folder shown as `name` with `selected` files selected
    /// in a list of at most `max_rows`.
    pub(super) fn summary(&self, name: &str, selected: u32, max_rows: usize) -> String {
        let total = self.entries.len();
        let mut text = match &self.stage {
            Stage::Looking => return format!("{name} · Looking for files…"),
            Stage::Failed(error) => {
                return format!("Could not read {}: {error}", self.folder.display());
            }
            Stage::TooMany(files) => {
                return format!(
                    "{name} has {}, more than the {max_rows} a list can show. Choose a folder \
                     with fewer.",
                    count(*files, "file", "files"),
                );
            }
            Stage::Listed if selected == 0 => format!("{name} · {}", count(total, "file", "files")),
            Stage::Listed => {
                format!(
                    "{name} · {selected} of {} selected",
                    count(total, "file", "files")
                )
            }
        };
        if self.reading() {
            let _ = write!(text, " · Reading tags: {} of {total}", self.read);
        }
        if self.unreadable > 0 {
            let _ = write!(text, " · {} could not be read", self.unreadable);
        }
        if self.unlisted > 0 {
            let items = count(self.unlisted, "item", "items");
            let _ = write!(text, " · {items} could not be listed");
        }
        text
    }
}

impl Library {
    /// Show **This PC**: the files of `folder`, or an empty list while **This PC** itself is
    /// selected. A folder already shown stays as it is, so that only the user's choice, a
    /// change of Include Subfolders and Refresh list it again.
    pub(super) fn show_place(&self, folder: Option<PathBuf>) {
        let subfolders = self.navigation.subfolders.is_active();
        let (limit, serial, keep) = {
            let mut state = self.state.borrow_mut();
            state.hidden = None;
            let shown = state.live.as_ref().is_some_and(|live| {
                Some(&live.folder) == folder.as_ref() && live.subfolders == subfolders
            });
            if shown {
                return;
            }
            // Ending the previous listing stops its thread and discards its late reports.
            state.live = None;
            state.serial += 1;
            (
                state.max_rows,
                state.serial,
                state.keep.take().unwrap_or_default(),
            )
        };
        let live = folder.map(|folder| {
            let top = self.paths.places.file_system.clone();
            let work = folder.clone();
            let listing = Run::start(true, move |stop, emit| {
                index::list_folder(&work, subfolders, &top, limit, LOADER_THREADS, stop, emit);
            });
            Live {
                serial,
                folder,
                subfolders,
                stage: Stage::Looking,
                entries: Vec::new(),
                read: 0,
                unreadable: 0,
                unlisted: 0,
                keep,
                runs: vec![listing],
            }
        });
        let roots: Vec<_> = live.iter().map(Live::root).collect();
        self.state.borrow_mut().live = live;
        self.canvas
            .set_grid(Grid::with_row_selection(Box::new(Files::new(
                &roots,
                Vec::new(),
                self.custom_tags.current(),
            ))));
        self.start_polling();
        self.update_summary();
        self.update_actions();
    }

    /// List the chosen folder under **This PC** again, keeping the selected files it still has.
    pub(super) fn relist(&self) {
        let keep = self.canvas.read_grid(|grid| {
            let files = grid.source::<Files>()?;
            let path = |record| files.entry(record).path.clone();
            let selected = grid.selected_records().into_iter().map(path).collect();
            Some((selected, grid.cursor_record().map(path)))
        });
        {
            let mut state = self.state.borrow_mut();
            let Some(live) = state.live.take() else {
                return;
            };
            state.keep = keep;
            drop(live);
        }
        self.show_scope();
    }

    /// Collect what the threads of the live list report. Return whether any is still at work.
    pub(super) fn poll_live(&self) -> bool {
        let Some((serial, mut runs)) = ({
            let mut state = self.state.borrow_mut();
            let live = state.live.as_mut();
            live.map(|live| (live.serial, std::mem::take(&mut live.runs)))
        }) else {
            return false;
        };
        let mut changed = false;
        runs.retain(|run| {
            loop {
                match run.events.try_recv() {
                    Ok(event) => {
                        changed = true;
                        self.apply_live(run.listing, event);
                    }
                    Err(TryRecvError::Empty) => return true,
                    Err(TryRecvError::Disconnected) => {
                        changed = true;
                        return false;
                    }
                }
            }
        });
        let working = !runs.is_empty();
        if let Some(live) = self.state.borrow_mut().live.as_mut()
            && live.serial == serial
        {
            // Reads started meanwhile come after those that were already at work.
            runs.append(&mut live.runs);
            live.runs = runs;
        }
        if changed {
            self.update_summary();
        }
        working
    }

    fn apply_live(&self, listing: bool, event: LiveEvent) {
        let mut state = self.state.borrow_mut();
        let Some(live) = state.live.as_mut() else {
            return;
        };
        match event {
            LiveEvent::Found { files, unlisted } => {
                let entries = (1..).zip(files).map(|(number, path)| {
                    Rc::new(Entry {
                        id: FileId(-number),
                        root: ROOT,
                        path,
                        stamp: None,
                        content: Content::Unread,
                        missing: false,
                    })
                });
                live.entries = entries.collect();
                live.unlisted = unlisted;
                live.stage = Stage::Listed;
                let files = Files::new(
                    &[live.root()],
                    live.entries.iter().cloned(),
                    self.custom_tags.current(),
                );
                let (selected, cursor) = std::mem::take(&mut live.keep);
                let records: HashMap<&Path, RecordId> = if selected.is_empty() && cursor.is_none() {
                    HashMap::new()
                } else {
                    let records = (0..).map(RecordId).zip(&live.entries);
                    records
                        .map(|(record, entry)| (entry.path.as_path(), record))
                        .collect()
                };
                let record = |path: &PathBuf| records.get(path.as_path()).copied();
                let mut grid = Grid::with_row_selection(Box::new(files));
                grid.select_records(
                    selected.iter().filter_map(record),
                    cursor.as_ref().and_then(record),
                );
                drop(state);
                self.canvas.set_grid(grid);
            }
            LiveEvent::TooMany(files) => live.stage = Stage::TooMany(files),
            LiveEvent::Failed(error) => live.stage = Stage::Failed(error),
            LiveEvent::Read(batch) => {
                if listing {
                    live.read += batch.len();
                }
                let changed: Vec<_> = batch
                    .into_iter()
                    .filter_map(|(position, content)| live.set(position, content))
                    .collect();
                drop(state);
                self.canvas.with_grid(|grid| {
                    grid.extend_source(|files: &mut Files| {
                        for entry in changed {
                            files.replace(entry);
                        }
                    });
                });
            }
            LiveEvent::Finished => {
                drop(state);
                // With every value read, the rows take their places in the sort order.
                self.canvas.with_grid(Grid::resort);
            }
        }
    }

    /// Take the values now on disk for the files an editor had open from the live list with
    /// this `serial`. Those that are also in a library are read again into the index, matched
    /// by their paths as written.
    pub(super) fn reread_live(self: &Rc<Self>, serial: u64, files: Vec<(FileId, PathBuf)>) {
        let indexed = self
            .state
            .borrow()
            .indexed(files.iter().map(|(_, path)| path));
        if !indexed.is_empty() {
            self.send(Job::Reread(indexed), Pending::Reread);
        }
        {
            let mut state = self.state.borrow_mut();
            let Some(live) = state.live.as_mut().filter(|live| live.serial == serial) else {
                return;
            };
            let files: Vec<_> = files
                .into_iter()
                .filter_map(|(id, path)| Some((live.position(id)?, path)))
                .collect();
            live.runs.push(Run::start(false, move |stop, emit| {
                index::read_listed(files, LOADER_THREADS, stop, emit);
            }));
        }
        self.start_polling();
    }
}
