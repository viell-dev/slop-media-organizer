//! Which of the indexed files a list shows as they change, and how many there are.
//!
//! The list shows the files of a scope that a search finds. Files that leave either with new tags
//! stay in it until it is made again, so that a file does not vanish under the user's hands.

use std::{borrow::Borrow, collections::HashMap, rc::Rc};

use super::{Entry, FileId, Files, Root, Songs};
use crate::{folder::file_key, grid::Source};

/// Put files in the order that a list has without a sort: by their library folder, the folder that
/// they are in, and their name. A file of a folder that is not among the `roots` comes last.
pub fn sort_files<E: Borrow<Entry>>(files: &mut [E], roots: &[Root]) {
    let ranks: HashMap<_, _> = roots.iter().map(|root| root.id).zip(0..).collect();
    files.sort_by_cached_key(|file| {
        let file = file.borrow();
        let rank = ranks.get(&file.root).copied().unwrap_or(usize::MAX);
        (rank, file_key(&file.path), file.id)
    });
}

/// The states of an indexed file before and after a change.
#[derive(Clone, Debug)]
pub struct Change {
    /// The state before.
    pub old: Rc<Entry>,
    /// The state after.
    pub new: Rc<Entry>,
    /// The songs within the file before.
    pub old_songs: Vec<Rc<Entry>>,
    /// The songs within the file after.
    pub new_songs: Vec<Rc<Entry>>,
}

impl Change {
    /// Whether the file is at another path now.
    #[must_use]
    pub fn moved(&self) -> bool {
        (self.old.root, &self.old.path) != (self.new.root, &self.new.path)
    }
}

/// Whether something holds for a file.
pub type Test<'a, File> = Box<dyn FnMut(&File) -> bool + 'a>;

/// What decides whether a file is in a list.
pub struct Rules<'a> {
    /// Whether the scope has the file, from [`Scope::filter`](super::Scope::filter).
    pub in_scope: Test<'a, Entry>,
    /// Whether the search finds it, from [`Texts::filter`](super::Texts::filter).
    pub found: Test<'a, Rc<Entry>>,
    /// The songs within the files.
    pub songs: &'a Songs,
    /// Whether these are listed below their file, and with it. Otherwise each is listed by itself, in
    /// place of its file.
    pub below: bool,
    /// The most files the list can show. A list of more is empty instead of showing part of them,
    /// so that no command can act on files the user cannot see.
    pub limit: usize,
}

impl Rules<'_> {
    /// What a list has of a file with these songs, whether or not a search finds it.
    fn in_scope(&mut self, file: &Rc<Entry>, songs: &[Rc<Entry>]) -> Vec<Rc<Entry>> {
        rows(file, songs, self.below, |entry| (self.in_scope)(entry))
    }

    /// The rows that a file with these songs has in a list.
    fn rows(&mut self, file: &Rc<Entry>, songs: &[Rc<Entry>]) -> Vec<Rc<Entry>> {
        rows(file, songs, self.below, |entry| {
            (self.in_scope)(entry) && (self.found)(entry)
        })
    }

    /// Whether a row counts as one of the files. Those below another one do not.
    fn counts(&self, row: &Entry) -> bool {
        !self.below || row.within.is_none()
    }
}

/// The rows of a file with these songs for which a `test` holds. By itself, a file is only listed if
/// none of its songs is. Below it, all of them are.
fn rows(
    file: &Rc<Entry>,
    songs: &[Rc<Entry>],
    below: bool,
    mut test: impl FnMut(&Rc<Entry>) -> bool,
) -> Vec<Rc<Entry>> {
    if !below {
        let rows: Vec<_> = songs.iter().filter(|song| test(song)).cloned().collect();
        if !rows.is_empty() {
            return rows;
        }
    }
    if !test(file) {
        return Vec::new();
    }
    let songs = songs.iter().filter(|_| below);
    [file].into_iter().chain(songs).cloned().collect()
}

/// How to bring a list up to date.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// Add these files. The others stay.
    Add(Vec<Rc<Entry>>),
    /// Leave it empty, as there are still too many files.
    StayEmpty,
    /// Make the whole list again with [`ListState::list`].
    Again,
}

/// How many files there are besides those that a list shows.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ListState {
    /// The files in the scope, whether or not the search finds them, and those still listed after
    /// they left it.
    pub in_scope: usize,
    /// The files to list when there are more than the list can show.
    pub hidden: Option<usize>,
}

impl ListState {
    /// The files to show in a new list, or none if there are too many.
    pub fn list(&mut self, entries: &[Rc<Entry>], mut rules: Rules<'_>) -> Vec<Rc<Entry>> {
        self.in_scope = 0;
        let mut shown = Vec::new();
        for file in entries {
            let songs = rules.songs.of(file.id);
            let in_scope = rules.in_scope(file, songs);
            self.in_scope += in_scope.iter().filter(|row| rules.counts(row)).count();
            if !in_scope.is_empty() {
                shown.append(&mut rules.rows(file, songs));
            }
        }
        self.hidden = (shown.len() > rules.limit).then_some(shown.len());
        if self.hidden.is_some() {
            shown.clear();
        }
        shown
    }

    /// Count files that have changed or are new, and find those to add to the list. `listed` is
    /// what it shows now.
    pub fn follow(
        &mut self,
        changed: &[Change],
        mut added: Vec<Rc<Entry>>,
        mut rules: Rules<'_>,
        listed: &Files,
    ) -> Step {
        added.retain(|entry| (rules.in_scope)(entry));
        self.in_scope += added.len();
        added.retain(|entry| (rules.found)(entry));
        // Files that are not in the list can enter it with their new tags. A list too long to show
        // has none, and counts the files it would have.
        let mut left = 0;
        let mut again = false;
        let unlisted = |row: &Rc<Entry>| !lists(listed, row.id);
        for change in changed {
            let (old, new) = (&change.old_songs, &change.new_songs);
            let before = rules.in_scope(&change.old, old);
            let now = rules.in_scope(&change.new, new);
            let counts = |row: &&Rc<Entry>| unlisted(row) && rules.counts(row);
            self.in_scope += now.iter().filter(counts).count();
            self.in_scope -= before.iter().filter(counts).count();
            if self.hidden.is_some() {
                let rows = rules.rows(&change.old, old).into_iter();
                left += rows.filter(unlisted).count();
            }
            let rows = rules.rows(&change.new, new).into_iter();
            added.extend(rows.filter(unlisted));
            // The recording has fewer songs now.
            let gone = old.iter().skip(new.len());
            again |= gone.into_iter().any(|song| lists(listed, song.id));
        }
        if let Some(hidden) = &mut self.hidden {
            *hidden = *hidden + added.len() - left;
            return if *hidden > rules.limit {
                Step::StayEmpty
            } else {
                Step::Again
            };
        }
        if again {
            return Step::Again;
        }
        add(added, rules.limit, listed)
    }

    /// Count the files of a scope that has gained and lost some without a change of them, such as
    /// a group of names by new sort orders, and find those to add to the list.
    pub fn recount(&mut self, entries: &[Rc<Entry>], mut rules: Rules<'_>, listed: &Files) -> Step {
        let mut added = Vec::new();
        self.in_scope = 0;
        for file in entries {
            let songs = rules.songs.of(file.id);
            let known = |row: &&Rc<Entry>| lists(listed, row.id);
            let still = [file].into_iter().chain(songs).filter(known);
            self.in_scope += still.filter(|row| rules.counts(row)).count();
            let entered = rules.in_scope(file, songs).into_iter();
            let entered = entered.filter(|row| !known(&row) && rules.counts(row));
            self.in_scope += entered.count();
            let rows = rules.rows(file, songs).into_iter();
            added.extend(rows.filter(|row| !known(&row)));
        }
        if self.hidden.is_some() {
            return Step::Again;
        }
        add(added, rules.limit, listed)
    }
}

fn lists(listed: &Files, file: FileId) -> bool {
    listed.record(file).is_some()
}

/// Add files to a list that shows all it has, unless it becomes too long.
fn add(added: Vec<Rc<Entry>>, limit: usize, listed: &Files) -> Step {
    if listed.records() as usize + added.len() > limit {
        Step::Again
    } else {
        Step::Add(added)
    }
}
