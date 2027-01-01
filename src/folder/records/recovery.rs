//! What the editor can do after a save found a changed or unavailable file.

use super::{Field, HashSet, Metadata, Path, RecordId, Records, State};

/// Why the file cannot take the edits of the recording that was opened.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unavailable {
    /// There is nothing at this path.
    Missing,
    /// It was not possible to read the file.
    Unreadable,
    /// Another recording has taken its place.
    Replaced,
}

impl Unavailable {
    /// A failed read is only evidence that the file is missing if the path says so too.
    pub(crate) fn at(path: &Path) -> Self {
        match path.try_exists() {
            Ok(false) => Self::Missing,
            _ => Self::Unreadable,
        }
    }
}

/// The file has either been read again or could not be. Values stay in the grid and its source.
#[derive(Debug, Default)]
pub struct Blocked {
    /// Why a new read is needed, if it is.
    pub unavailable: Option<Unavailable>,
    /// Fields that changed on disk while the file had edits.
    pub changed: HashSet<Field>,
}

impl Records {
    /// The last blocked save of this record's file, if it has not been saved since.
    #[must_use]
    pub fn blocked(&self, record: RecordId) -> Option<&Blocked> {
        self.blocked.get(&self.place(record))
    }

    /// Whether the last save or Try Again could not read the file as the recording that was opened.
    pub(super) fn is_unavailable(&self, record: RecordId) -> bool {
        let block = self.blocked(record);
        block.is_some_and(|block| block.unavailable.is_some())
    }

    pub(crate) fn unavailable(&mut self, record: RecordId, why: Unavailable) {
        let file = self.place(record);
        self.blocked.entry(file).or_default().unavailable = Some(why);
    }

    /// Only a read from outside the editor can conflict with the edits still in the grid.
    pub(super) fn replace_tags(&mut self, file: usize, mut now: Metadata, external: bool) {
        now.set_custom(self.columns.custom());
        let entry = &mut self.entries[file];
        if external && let Some(before) = entry.metadata() {
            let block = self.blocked.entry(file).or_default();
            block.unavailable = None;
            let fields = before.fields.keys().chain(now.fields.keys());
            let changed = fields.filter(|key| before.fields.get(key) != now.fields.get(key));
            block.changed.extend(changed.copied());
        }
        entry.versions.push(now.version);
        entry.state = State::Loaded(Box::new(now));
    }

    /// Take a read made by Try Again without accepting or dropping any edits.
    pub fn retried(&mut self, record: RecordId, result: Result<Metadata, Unavailable>) {
        match result {
            Err(why) => self.unavailable(record, why),
            Ok(now) => {
                let file = self.place(record);
                self.replace_tags(file, now, true);
                self.settle(self.entries[file].row, Ok(()));
                self.find_songs(file);
            }
        }
    }
}
