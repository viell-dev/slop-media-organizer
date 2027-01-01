//! Folders under **This device** in the file list.
//!
//! A chosen folder is listed and read on a thread of its own, and nothing of it reaches the
//! index. Its files are shown through the same [`Files`] source as indexed ones, as entries of
//! a made-up library folder at the chosen path, so the columns, the selection and the tag editor
//! work as in the library. Their identities are negative, which no indexed file's is.

use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
};

use futures_channel::mpsc::unbounded;
use gtk::{gio, glib};
use media_organizer::{
    grid::{Grid, RecordId},
    issues::Issue,
    library::{
        self as index, Content, Edited, Entry, FileId, Files, LibraryId, ListState, LiveEvent,
        Presence, Root, RootId, Song, Songs, Texts,
    },
    tags::{Custom, Kept, is_on_cd, may_be_cd},
    tr, tr_count,
};

use super::{
    super::editor::LOADER_THREADS, Library, file_issue, player::PlayerBar, unlisted_issue,
    worker::Job,
};

/// The made-up library folder of a live list.
const ROOT: RootId = RootId(-1);

/// The number of the run that lists the folder. Later runs read edited files again.
const LISTING: usize = 0;

/// The files of a folder under **This device** and the work filling them in.
pub(super) struct Live {
    /// Which listing this is. A closing editor reads its files again only in the listing it
    /// was opened from.
    pub(super) serial: u64,
    folder: PathBuf,
    subfolders: bool,
    stage: Stage,
    /// The files, in listing order.
    entries: Vec<Rc<Entry>>,
    /// The songs within those that were read.
    songs: Songs,
    /// How many of them the listing has read.
    read: usize,
    /// The subfolders and entries that could not be listed.
    unlisted: Vec<(PathBuf, io::Error)>,
    /// The files to select once they are listed, and the one to focus.
    keep: Selected,
    /// The listing, while it runs, and reads of edited files.
    runs: Vec<Run>,
    /// How many runs have read edited files again, and the last one to read each such file.
    rereads: usize,
    latest: HashMap<usize, usize>,
    /// The searched text of the files.
    texts: Texts,
}

/// The path of a file in the folder, and which song within it if it is one.
pub(super) type Place = (PathBuf, Option<u32>);

/// What is selected, and the focused row.
pub(super) type Selected = (Vec<Place>, Option<Place>);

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
    number: usize,
}

impl Run {
    fn start(
        number: usize,
        work: impl FnOnce(&AtomicBool, &dyn Fn(LiveEvent) -> bool) + Send + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let (sender, events) = mpsc::channel();
        let flag = Arc::clone(&stop);
        thread::Builder::new()
            .name("location listing".into())
            .spawn(move || work(&flag, &|event| sender.send(event).is_ok()))
            .expect("listing thread starts");
        Self {
            stop,
            events,
            number,
        }
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Live {
    /// Find the songs within the files with other definitions.
    pub(super) fn find_songs(&mut self, custom: &Custom) {
        self.songs = Songs::new(custom.clone());
        for entry in &self.entries {
            self.songs.learn(entry);
        }
    }

    /// A folder about to be listed, with the files to select once they are found.
    fn new(
        serial: u64,
        (folder, subfolders): (PathBuf, bool),
        keep: Selected,
        custom: Custom,
    ) -> Self {
        Self {
            serial,
            folder,
            subfolders,
            stage: Stage::Looking,
            entries: Vec::new(),
            songs: Songs::new(custom),
            read: 0,
            unlisted: Vec::new(),
            keep,
            runs: Vec::new(),
            rereads: 0,
            latest: HashMap::new(),
            texts: Texts::default(),
        }
    }

    /// The folder, if it is a CD with songs that are listed.
    pub(super) fn cd(&self) -> Option<&Path> {
        let is_song = |entry: &Rc<Entry>| is_on_cd(&self.folder.join(&entry.path));
        let is_cd = may_be_cd(&self.folder) && self.entries.iter().any(is_song);
        is_cd.then_some(&self.folder)
    }

    pub(super) fn folder(&self) -> &Path {
        &self.folder
    }

    /// The file at a full path.
    pub(super) fn entry(&self, path: &Path) -> Option<Rc<Entry>> {
        let path = path.strip_prefix(&self.folder).ok()?;
        self.entries
            .iter()
            .find(|entry| entry.path == path)
            .cloned()
    }

    fn root(&self) -> Root {
        Root {
            id: ROOT,
            library: LibraryId(-1),
            path: self.folder.clone(),
        }
    }

    /// Take the files the listing found, none of them read yet.
    fn found(&mut self, files: Vec<PathBuf>, unlisted: Vec<(PathBuf, io::Error)>) {
        let entries = (1..).zip(files).map(|(number, path)| {
            Rc::new(Entry {
                id: FileId(-number),
                root: ROOT,
                path,
                stamp: None,
                content: Content::Unread,
                kept: Kept::default(),
                presence: Presence::Found,
                within: None,
            })
        });
        self.entries = entries.collect();
        self.unlisted = unlisted;
        self.stage = Stage::Listed;
    }

    /// Number a run that reads the files at `positions` again.
    fn read_again(&mut self, positions: impl Iterator<Item = usize>) -> usize {
        self.rereads += 1;
        self.latest
            .extend(positions.map(|position| (position, self.rereads)));
        self.rereads
    }

    /// Take what the run with this `number` read and return the new states. Runs overlap, so a
    /// file that a later run was asked to read keeps waiting for that one: what an earlier run
    /// reports may be from before the file was edited.
    fn take(&mut self, number: usize, batch: Vec<(usize, Content)>) -> Vec<Rc<Entry>> {
        if number == LISTING {
            self.read += batch.len();
        }
        batch
            .into_iter()
            .filter_map(|(position, content)| {
                let latest = self.latest.get(&position).copied().unwrap_or(LISTING);
                (number == latest).then(|| self.set(position, content))?
            })
            .collect()
    }

    /// Show what was read of the file at `position` and return its new state.
    fn set(&mut self, position: usize, content: Content) -> Option<Rc<Entry>> {
        let slot = self.entries.get_mut(position)?;
        *slot = Rc::new(Entry {
            content,
            ..Entry::clone(slot)
        });
        Some(Rc::clone(slot))
    }

    /// The position of the file with this identity, or that such a song is in.
    fn position(&self, id: FileId) -> Option<usize> {
        let position = usize::try_from(-1 - id.file().0).ok()?;
        (position < self.entries.len()).then_some(position)
    }

    /// The file at a path, if it is listed.
    pub(super) fn file(&self, path: &Path) -> Option<FileId> {
        let path = path.strip_prefix(&self.folder).ok()?;
        let entry = self.entries.iter().find(|entry| entry.path == path)?;
        Some(entry.id)
    }

    fn reading(&self) -> bool {
        self.runs.iter().any(|run| run.number == LISTING)
    }

    /// The number of files listed.
    pub(super) fn total(&self) -> usize {
        self.entries.len()
    }

    /// The summary above the list, for a folder shown as `name` in a list of at most `max_rows`
    /// files. `listed` counts the files in the list.
    pub(super) fn summary(&self, name: &str, listed: String, max_rows: usize) -> String {
        let total = self.entries.len();
        let text = match &self.stage {
            Stage::Looking => return tr!("{name} · Looking for files…", name),
            Stage::Failed(error) => return tr!("{name} could not be read: {error}", name, error),
            Stage::TooMany(files) => {
                return tr_count!(
                    "{name} has {files} file, more than the {max_rows} a list can show. \
                     Choose a folder with fewer.",
                    "{name} has {files} files, more than the {max_rows} a list can show. \
                     Choose a folder with fewer.",
                    files = *files,
                    name,
                    max_rows,
                );
            }
            Stage::Listed => listed,
        };
        if self.reading() {
            tr!(
                // Translators: {text} already gives the folder name and how many files it has.
                "{text} · Reading tags: {read} of {total}",
                text,
                read = self.read,
                total
            )
        } else {
            text
        }
    }

    /// What went wrong in the folder, each issue with the file it is about if that is listed.
    pub(super) fn issues(&self) -> impl Iterator<Item = (Issue, Option<FileId>)> {
        let unlisted = self.unlisted.iter();
        let unlisted = unlisted.map(|item| (unlisted_issue(&self.folder, item), None));
        let of_files = self.entries.iter().filter_map(|entry| {
            let issue = file_issue(entry, &self.songs, || self.folder.join(&entry.path))?;
            Some((issue, Some(entry.id)))
        });
        unlisted.chain(of_files)
    }
}

/// A file outside the library as a song, not read yet.
pub(super) fn unread_song(path: &Path) -> Song {
    Song {
        folder: path.parent().unwrap_or(Path::new("/")).into(),
        entry: Rc::new(Entry {
            id: FileId(-1),
            root: ROOT,
            path: path.file_name().unwrap_or_default().into(),
            stamp: None,
            content: Content::Unread,
            kept: Kept::default(),
            presence: Presence::Found,
            within: None,
        }),
    }
}

/// Read the files of songs on a thread of their own and show their tags in the playlist.
pub(super) fn read_songs(songs: Vec<Song>, player: std::rc::Weak<PlayerBar>) {
    if songs.is_empty() {
        return;
    }
    let files = songs.iter().map(Song::path).enumerate().collect();
    let (sender, mut batches) = unbounded();
    gio::spawn_blocking(move || {
        index::read_listed(files, LOADER_THREADS, &AtomicBool::new(false), |event| {
            // Nothing listens any more once the window has closed.
            sender.unbounded_send(event).is_ok()
        });
    });
    glib::spawn_future_local(async move {
        while let Ok(LiveEvent::Read(batch)) = batches.recv().await
            && let Some(player) = player.upgrade()
        {
            for (number, content) in batch {
                let Song { folder, entry } = &songs[number];
                player.follow(&Song {
                    folder: Rc::clone(folder),
                    entry: Rc::new(Entry {
                        content,
                        ..Entry::clone(entry)
                    }),
                });
            }
        }
    });
}

impl Library {
    /// Show **This device**: the files of `folder`, or an empty list while **This device** itself is
    /// selected. A folder already shown stays as it is, so that only the user's choice, a
    /// change of the subfolder setting and a refresh list it again.
    pub(super) fn show_place(&self, folder: Option<PathBuf>) {
        let subfolders = self.settings.borrow().subfolders.device;
        let shown = self.state.borrow().live.as_ref().is_some_and(|live| {
            Some(&live.folder) == folder.as_ref() && live.subfolders == subfolders
        });
        if shown {
            // Another row may lead to the same folder under another name.
            self.update_summary();
        } else {
            self.list_place(folder);
        }
    }

    /// List `folder` under **This device**, or nothing for **This device** itself. When it is the
    /// folder already shown, the selected files it still lists stay selected.
    pub(super) fn list_place(&self, folder: Option<PathBuf>) {
        self.list_place_with(folder, None);
    }

    /// Do the same, with these files selected if there are any.
    pub(super) fn list_place_with(&self, folder: Option<PathBuf>, selected: Option<Selected>) {
        let subfolders = self.settings.borrow().subfolders.device;
        let (limit, serial, previous) = {
            let mut state = self.state.borrow_mut();
            state.list = ListState::default();
            state.serial += 1;
            // Ending the previous listing stops its thread and discards its late reports.
            (state.max_rows, state.serial, state.live.take())
        };
        let keep = match previous {
            _ if selected.is_some() => selected.unwrap_or_default(),
            Some(live) if Some(&live.folder) == folder.as_ref() => match live.stage {
                // Its files are not listed yet, so it still has those it was to select.
                Stage::Looking => live.keep,
                _ => self.selected(),
            },
            _ => Selected::default(),
        };
        let live = folder.map(|folder| {
            let top = self.paths.places.file_system.clone();
            let work = folder.clone();
            let custom = self.custom_tags.current();
            let mut live = Live::new(serial, (folder, subfolders), keep, custom);
            live.runs.push(Run::start(LISTING, move |stop, emit| {
                let top = top.as_deref();
                index::list_folder(&work, subfolders, top, limit, LOADER_THREADS, stop, emit);
            }));
            live
        });
        let roots: Vec<_> = live.iter().map(Live::root).collect();
        self.state.borrow_mut().live = live;
        let files = Files::new(&roots, Vec::new(), self.columns());
        self.show_grid(Grid::with_row_selection(Box::new(files)));
        self.start_polling();
        self.update_summary();
        self.update_issues();
    }

    /// The selected files of the live list in view.
    pub(super) fn selected(&self) -> Selected {
        let selected = self.canvas.read_grid(|grid| {
            let files = grid.source::<Files>()?;
            let place = |record| {
                let entry = files.entry(record);
                (entry.path.clone(), entry.number())
            };
            let selected = grid.selected_records().into_iter().map(place).collect();
            Some((selected, grid.cursor_record().map(place)))
        });
        selected.unwrap_or_default()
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
                        self.apply_live(run.number, event);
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
            self.update_issues();
        }
        working
    }

    /// Show what the run with this `number` reports.
    fn apply_live(&self, number: usize, event: LiveEvent) {
        let mut state = self.state.borrow_mut();
        let Some(live) = state.live.as_mut() else {
            return;
        };
        match event {
            LiveEvent::Found { files, unlisted } => {
                live.found(files, unlisted);
                let keep = std::mem::take(&mut live.keep);
                drop(state);
                self.show_found(keep);
            }
            LiveEvent::TooMany(files) => live.stage = Stage::TooMany(files),
            LiveEvent::Failed(error) => live.stage = Stage::Failed(error),
            LiveEvent::Read(batch) => {
                let changed = live.take(number, batch);
                let folder: Rc<Path> = live.folder.as_path().into();
                let mut gone = Vec::new();
                let mut songs = Vec::new();
                for entry in &changed {
                    let old = live.songs.learn(entry).into_iter();
                    let new = live.songs.of(entry.id);
                    gone.extend(old.skip(new.len()).map(|song| song.id));
                    songs.extend(new.iter().cloned());
                }
                drop(state);
                for entry in &changed {
                    self.player.follow(&Song {
                        folder: Rc::clone(&folder),
                        entry: Rc::clone(entry),
                    });
                }
                if gone.into_iter().any(|song| self.lists(song)) {
                    // The recording has fewer songs now.
                    self.show_found(self.selected());
                    return;
                }
                let mut found = self.found(&changed);
                found.retain(|row| !self.lists(row.id));
                self.update_files(changed.into_iter().chain(songs), found);
            }
            LiveEvent::Finished => {
                drop(state);
                // With every value read, the rows take their places in the sort order.
                self.canvas.with_grid(Grid::resort);
            }
        }
    }

    /// The rows that these files of the live list have in it with the search as it is.
    fn found(&self, files: &[Rc<Entry>]) -> Vec<Rc<Entry>> {
        let custom = self.custom_tags.current();
        let targets = self.targets(&custom);
        let mut state = self.state.borrow_mut();
        let state = &mut *state;
        let Some(live) = &mut state.live else {
            return Vec::new();
        };
        let roots = [live.root()];
        let mut found = live.texts.filter(&state.query, &targets, &roots, &custom);
        let below = state.query.is_empty();
        let rows = files.iter();
        let rows = rows.flat_map(|file| live.songs.rows(file, below, |entry| found(entry)));
        rows.collect()
    }

    /// Show the files of the live list that the search finds, with those in `keep` selected.
    pub(super) fn show_found(&self, (selected, cursor): Selected) {
        let (root, entries) = {
            let state = self.state.borrow();
            let Some(live) = &state.live else {
                return;
            };
            (live.root(), live.entries.clone())
        };
        let entries = self.found(&entries);
        let records: HashMap<_, RecordId> = if selected.is_empty() && cursor.is_none() {
            HashMap::new()
        } else {
            let records = (0..).map(RecordId).zip(&entries);
            let place = |entry: &'_ Rc<Entry>| (entry.path.clone(), entry.number());
            records
                .map(|(record, entry)| (place(entry), record))
                .collect()
        };
        let record = |place: &Place| records.get(place).copied();
        let columns = self.columns();
        let rows = entries.iter().cloned();
        let files = if self.state.borrow().query.is_empty() {
            Files::with_songs_below(&[root], rows, columns)
        } else {
            Files::new(&[root], rows, columns)
        };
        let mut grid = Grid::with_row_selection(Box::new(files));
        self.canvas
            .read_grid(|before| grid.restore_expansion(before));
        grid.select_records(
            selected.iter().filter_map(record),
            cursor.as_ref().and_then(record),
        );
        self.show_grid(grid);
        self.update_summary();
    }

    /// Take the values now on disk for the files an editor had open from the live list with
    /// this `serial`. Those that are also in a library are read again into the index, matched
    /// by their paths as written.
    pub(super) fn reread_live(self: &Rc<Self>, serial: u64, files: Vec<Edited>) {
        let indexed = self
            .state
            .borrow()
            .indexed(files.iter().map(|edited| &edited.path));
        let edited = files.iter().filter_map(|edited| {
            let file = *indexed.get(&edited.path)?;
            Some(Edited {
                file,
                ..edited.clone()
            })
        });
        let edited: Vec<_> = edited.collect();
        if !edited.is_empty() {
            self.send(Job::Reread(edited));
        }
        {
            let mut state = self.state.borrow_mut();
            let Some(live) = state.live.as_mut().filter(|live| live.serial == serial) else {
                return;
            };
            let files: Vec<_> = files
                .into_iter()
                .filter_map(|edited| Some((live.position(edited.file)?, edited.path)))
                .collect();
            let number = live.read_again(files.iter().map(|(position, _)| *position));
            live.runs.push(Run::start(number, move |stop, emit| {
                index::read_listed(files, LOADER_THREADS, stop, emit);
            }));
        }
        self.start_polling();
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc, thread, time::Duration};

    use super::*;

    fn unreadable(error: &str) -> Content {
        Content::Unreadable {
            reason: error.into(),
            error: error.into(),
        }
    }

    #[test]
    fn dropping_a_run_stops_its_work() {
        let (sender, stopped) = mpsc::channel();
        let run = Run::start(LISTING, move |stop, _| {
            while !stop.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(1));
            }
            let _ = sender.send(());
        });
        assert!(stopped.try_recv().is_err(), "nothing else stops it");
        drop(run);
        let stopped = stopped.recv_timeout(Duration::from_secs(10));
        stopped.expect("the thread sees that its run was dropped");
    }

    #[test]
    fn a_late_read_does_not_replace_a_newer_one() {
        let mut live = Live::new(
            1,
            ("/music".into(), false),
            Selected::default(),
            Custom::default(),
        );
        live.found(vec!["a.mp3".into(), "b.mp3".into()], Vec::new());
        let first = live.read_again([0].into_iter());
        let second = live.read_again([0].into_iter());
        assert_eq!(live.take(second, vec![(0, unreadable("second"))]).len(), 1);
        assert_eq!(live.take(first, vec![(0, unreadable("first"))]).len(), 0);
        let listed = vec![(0, unreadable("old")), (1, unreadable("only"))];
        assert_eq!(live.take(LISTING, listed).len(), 1);
        let contents = live.entries.iter().map(|entry| entry.content.clone());
        assert_eq!(
            contents.collect::<Vec<_>>(),
            [unreadable("second"), unreadable("only")]
        );
        assert_eq!(live.read, 2, "the listing's progress counts every file");
        assert_eq!(live.issues().count(), 2);
    }
}
