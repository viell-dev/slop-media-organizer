//! How far the refreshes have got, as a whole and with each library folder.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use media_organizer::{
    library::{Event, Refresh, RootId},
    tr, tr_count,
};

use super::{Library, Pending, State, Target};

/// How long a refresh has a folder to do before its row says so. Most have nothing new, and are done
/// sooner.
const DELAY: Duration = Duration::from_millis(500);

/// What a refresh does with a library folder.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Work {
    /// Nothing yet, as something else comes first.
    Waiting,
    Looking,
    Reading(Files),
}

impl Work {
    pub(super) fn text(self) -> String {
        match self {
            Self::Waiting => tr!("Waiting for its turn").to_owned(),
            Self::Looking => tr!("Looking for files").to_owned(),
            Self::Reading(files) => files.text(),
        }
    }

    /// What is done with two folders, given what is done with each.
    fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::Reading(one), Self::Reading(two)) => Self::Reading(Files {
                read: one.read + two.read,
                all: one.all + two.all,
            }),
            (Self::Waiting, other) => other,
            (work, _) => work,
        }
    }
}

/// Files that a refresh reads.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Files {
    pub(super) read: usize,
    pub(super) all: usize,
}

impl Files {
    fn text(self) -> String {
        tr_count!(
            "Reading tags: {read} of {all} file",
            "Reading tags: {read} of {all} files",
            all = self.all,
            read = self.read
        )
    }
}

#[derive(Default)]
pub(super) struct Progress {
    /// The files of the current run of refreshes.
    files: Files,
    /// Whether these are only the ones that the running refresh has found so far.
    looking: bool,
    /// The library folder that it looks through.
    at: Option<RootId>,
    /// What it has found in the library folders, and whether that is all.
    folders: HashMap<RootId, (Files, bool)>,
    /// Since when each library folder has something to be done.
    since: HashMap<RootId, Instant>,
}

impl Progress {
    /// Start counting afresh, for a new run of refreshes.
    pub(super) fn restart(&mut self) {
        self.files = Files::default();
        self.end();
    }

    /// Take what the running refresh tells, except about the files that it has read.
    pub(super) fn follow(&mut self, event: &Event) {
        self.looking = match event {
            Event::Found(_) => true,
            Event::Looking(_) | Event::Read(_) => self.looking,
            _ => false,
        };
        match event {
            Event::Looking(root) => self.at = Some(*root),
            Event::Found(files) => {
                self.files.all += files.len();
                for file in files {
                    self.folders.entry(file.root).or_default().0.all += 1;
                }
            }
            Event::Listed(listing) => {
                self.files.all += listing.to_read;
                let (files, complete) = self.folders.entry(listing.root).or_default();
                files.all += listing.to_read;
                *complete = true;
            }
            Event::Failed { root, .. } => self.folders.entry(*root).or_default().1 = true,
            _ => {}
        }
    }

    /// Count files that the running refresh has read, given by the library folders they are in.
    pub(super) fn read(&mut self, files: impl IntoIterator<Item = RootId>) {
        for root in files {
            self.files.read += 1;
            self.folders.entry(root).or_default().0.read += 1;
        }
    }

    /// The running refresh is over.
    pub(super) fn end(&mut self) {
        self.looking = false;
        self.at = None;
        self.folders.clear();
    }

    /// The text of the status line while there are refreshes.
    pub(super) fn text(&self) -> String {
        let Files { read, all } = self.files;
        match (all, self.looking) {
            (0, false) => tr!("Refreshing · Looking for files").to_owned(),
            (0, true) => tr!("Refreshing · Looking for files found so far").to_owned(),
            (_, false) => tr_count!(
                "Refreshing · Reading tags: {read} of {all} file",
                "Refreshing · Reading tags: {read} of {all} files",
                all,
                read,
            ),
            (_, true) => tr_count!(
                "Refreshing · Reading tags: {read} of {all} file found so far",
                "Refreshing · Reading tags: {read} of {all} files found so far",
                all,
                read,
            ),
        }
    }

    /// What the running refresh does with a library folder, which it may have been `asked` for.
    fn work(&self, root: RootId, asked: bool) -> Option<Work> {
        match self.folders.get(&root) {
            Some((files, true)) => (files.read < files.all).then_some(Work::Reading(*files)),
            _ if !asked => None,
            _ if self.at == Some(root) => Some(Work::Looking),
            _ => Some(Work::Waiting),
        }
    }
}

impl State {
    /// Whether the index thread is at a refresh.
    pub(super) fn is_refreshing(&self) -> bool {
        let running = self.pending.front();
        running.is_some_and(|(kind, _)| kind.is_refresh())
    }

    /// What is done with each library folder that there is something to do with.
    fn work(&self) -> HashMap<RootId, Work> {
        let asks = |what: &Refresh, root: RootId| {
            let folders = what.folders.as_ref();
            folders.is_none_or(|folders| folders.iter().any(|(folder, _)| *folder == root))
        };
        let work = self.roots.iter().filter_map(|root| {
            let mut jobs = self.pending.iter().enumerate();
            let work = jobs.find_map(|(place, (kind, _))| match kind {
                Pending::Refresh(what) if place == 0 => {
                    self.progress.work(root.id, asks(what, root.id))
                }
                Pending::Refresh(what) => asks(what, root.id).then_some(Work::Waiting),
                _ => None,
            });
            Some((root.id, work?))
        });
        work.collect()
    }
}

impl Library {
    /// Show in the navigation tree what is done with each library folder, and with those of each
    /// library together.
    pub(super) fn show_work(&self) {
        let mut shown = HashMap::new();
        {
            let mut state = self.state.borrow_mut();
            let state = &mut *state;
            let work = state.work();
            let (now, since) = (Instant::now(), &mut state.progress.since);
            since.retain(|root, _| work.contains_key(root));
            for root in &state.roots {
                let Some(&work) = work.get(&root.id) else {
                    continue;
                };
                if now - *since.entry(root.id).or_insert(now) < DELAY {
                    continue;
                }
                let folder = Target::Folder {
                    root: root.id,
                    path: "".into(),
                };
                shown.insert(folder, work);
                let library = shown.entry(Target::Library(root.library));
                library
                    .and_modify(|all| *all = all.and(work))
                    .or_insert(work);
            }
        }
        self.navigation.show_work(shown);
    }
}

#[cfg(test)]
mod tests {
    use super::{Files, Work};

    #[test]
    fn a_library_has_the_work_of_its_folders() {
        let reading = |read, all| Work::Reading(Files { read, all });
        let (waiting, looking) = (Work::Waiting, Work::Looking);
        assert_eq!(waiting.and(waiting), waiting);
        assert_eq!(waiting.and(looking), looking);
        assert_eq!(looking.and(waiting), looking);
        assert_eq!(waiting.and(reading(1, 2)), reading(1, 2));
        assert_eq!(reading(1, 2).and(reading(0, 30)), reading(1, 32));
    }
}
