//! The definitions of tags as every grid of the application sees them: the custom tags, and the
//! native keys chosen for any tag.
//!
//! The library database holds the definitions. The index thread reads them when it opens the
//! database, and changes are written here on GTK's thread through a connection of their own, so
//! that a running refresh does not delay them. Each grid follows the definitions through a
//! listener.

pub(super) mod dialog;
mod sample;

pub(super) use self::sample::Sample;

use std::{
    cell::{Cell, RefCell},
    fmt, fs,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
};

use media_organizer::{
    library::{Error, FileId, RootId, Store},
    tags::{Custom, CustomId, Field, Format, Kept, Tags},
    tr, tr_count,
};

type Listener = Box<dyn Fn(&Custom) -> bool>;
type Editor = Box<dyn Fn(Field) -> Option<bool>>;
pub(super) type Wanted<'a> = &'a dyn Fn(Format, &Tags) -> bool;

/// What finds files to show the fields of a tag with. The files are of a format, or of any.
pub(super) trait Samples {
    /// A file, if possible one that is wanted.
    fn sample(&self, format: Option<Format>, wanted: Wanted<'_>) -> Option<Sample>;

    /// The wanted file of the library that comes after this one, or the first after the last. It is
    /// also the first if this one is not wanted itself.
    fn next(&self, format: Option<Format>, after: &Path, wanted: Wanted<'_>) -> Option<Next>;
}

/// One of the files that were looked for.
pub(super) struct Next {
    pub(super) sample: Sample,
    /// Its place among them, from 1.
    pub(super) place: usize,
    /// How many there are.
    pub(super) count: usize,
}

/// Why definitions were not stored.
#[derive(Debug)]
pub(super) enum Refused {
    /// The library refused a definition or could not store it.
    Library(Error),
    /// The named tag has unsaved edits, which were made for the keys it has now.
    PendingEdits(String),
    /// What had to be stored with the definitions could not be, for this reason.
    Other(String),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Library(error) => error.fmt(f),
            Self::Other(reason) => f.write_str(reason),
            Self::PendingEdits(name) => f.write_str(&tr!(
                // Translators: {name} is the name of a tag.
                "{name} has unsaved edits, which were made for its current fields. Save or \
                 discard them in the tag editor before changing the fields.",
                name
            )),
        }
    }
}

impl From<Error> for Refused {
    fn from(error: Error) -> Self {
        Self::Library(error)
    }
}

pub(super) struct CustomTags {
    database: PathBuf,
    /// Opened for the first change.
    store: RefCell<Option<Store>>,
    current: RefCell<Custom>,
    listeners: RefCell<Vec<Listener>>,
    /// Asks each grid that can hold edits whether it holds any in a tag.
    editors: RefCell<Vec<Editor>>,
    notifying: Cell<bool>,
    samples: RefCell<Option<Weak<dyn Samples>>>,
}

impl CustomTags {
    /// The custom tags of the library database at `database`, none until [`set`](Self::set)
    /// supplies the stored ones.
    pub(super) fn new(database: PathBuf) -> Rc<Self> {
        Rc::new(Self {
            database,
            store: RefCell::default(),
            current: RefCell::default(),
            listeners: RefCell::default(),
            editors: RefCell::default(),
            notifying: Cell::new(false),
            samples: RefCell::default(),
        })
    }

    /// The library database.
    pub(super) fn database(&self) -> &Path {
        &self.database
    }

    pub(super) fn current(&self) -> Custom {
        self.current.borrow().clone()
    }

    /// Call `changed` with the definitions after each change, until it returns `false`.
    pub(super) fn connect(&self, changed: impl Fn(&Custom) -> bool + 'static) {
        self.listeners.borrow_mut().push(Box::new(changed));
    }

    /// Ask `pending` whether its grid holds unsaved edits in a tag before the tag's keys
    /// change, until it returns `None`.
    pub(super) fn guard_edits(&self, pending: impl Fn(Field) -> Option<bool> + 'static) {
        self.editors.borrow_mut().push(Box::new(pending));
    }

    pub(super) fn set_samples(&self, samples: Weak<dyn Samples>) {
        self.samples.replace(Some(samples));
    }

    fn samples(&self) -> Option<Rc<dyn Samples>> {
        self.samples.borrow().as_ref()?.upgrade()
    }

    /// Take the definitions read from the database.
    pub(super) fn set(&self, custom: &Custom) {
        if *self.current.borrow() == *custom {
            return;
        }
        self.current.replace(custom.clone());
        assert!(
            !self.notifying.replace(true),
            "a listener does not change the custom tags"
        );
        // A listener may connect another while the list is out.
        let mut listeners = self.listeners.take();
        listeners.retain(|changed| changed(custom));
        listeners.append(&mut self.listeners.borrow_mut());
        self.listeners.replace(listeners);
        self.notifying.set(false);
    }

    /// The identity for a new tag.
    pub(super) fn next_id(&self) -> Result<CustomId, Error> {
        self.with_store(|store| store.next_custom_id())
    }

    /// What is lost with a custom tag, if only the library has some of its values.
    pub(super) fn lost_with(&self, id: CustomId) -> Option<String> {
        let files = self.with_store(|store| store.kept_count(Field::Custom(id)));
        // Without the library, the tag cannot be removed either.
        let files = files.ok().filter(|files| *files > 0)?;
        Some(tr_count!(
            // Translators: The value of a custom tag that is about to be removed.
            "Only the library has its value for {files} file. This value is lost.",
            "Only the library has its value for {files} files. These values are lost.",
            files
        ))
    }

    /// The files of a library folder of which some values are lost with it, as they are not in the
    /// files.
    pub(super) fn kept_in(&self, root: RootId) -> Result<Vec<FileId>, Error> {
        self.with_store(|store| store.kept_in(root))
    }

    /// What the library has for files beside what is in them.
    pub(super) fn kept(&self, files: &[FileId]) -> Result<Vec<(FileId, Kept)>, Error> {
        if files.is_empty() {
            return Ok(Vec::new());
        }
        self.with_store(|store| store.kept(files))
    }

    /// Keep the definitions `to` in place of `from`, which `to` was made of. The grids have the
    /// columns of new tags when this returns, and files keep the values of removed ones.
    ///
    /// Definitions that were changed since are refused, however often this is tried, as `to` has
    /// nothing of that change.
    ///
    /// An unsaved edit was made for the keys its file stores the tag under, and saving it under
    /// others would replace values the user never saw. So a tag's keys cannot change while a
    /// grid holds unsaved edits in it. A rename keeps them.
    ///
    /// Something `other` is stored together with them. It only runs once the definitions are
    /// accepted, and they are only kept if it succeeds.
    pub(super) fn store_with(
        &self,
        from: &Custom,
        to: &Custom,
        other: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), Refused> {
        let current = self.current();
        if *from != current {
            return Err(Error::TagsChanged.into());
        }
        // Asking about edits can commit one, which is no business of a refused change.
        let to = &to.checked_together(&current).map_err(Error::InvalidTag)?;
        for field in current.rekeyed(to) {
            let mut pending = false;
            self.editors
                .borrow_mut()
                .retain(|edits| edits(field).map(|edits| pending |= edits).is_some());
            if pending {
                return Err(Refused::PendingEdits(
                    current.display_name(field).to_owned(),
                ));
            }
        }
        let (result, custom) = self.with_store(|store| {
            let staged = store.stage_custom_tags(&current, to);
            let result = staged.map_err(Refused::from).and_then(|staged| {
                other().map_err(Refused::Other)?;
                Ok(staged.commit()?)
            });
            // Even a refused change may have found definitions another program instance made.
            Ok((result, store.custom_tags()?))
        })?;
        self.set(&custom);
        result
    }

    fn with_store<R>(
        &self,
        action: impl FnOnce(&mut Store) -> Result<R, Error>,
    ) -> Result<R, Error> {
        let mut store = self.store.borrow_mut();
        let store = match &mut *store {
            Some(store) if !store.is_read_only() => store,
            slot => {
                if let Some(folder) = self.database.parent() {
                    fs::create_dir_all(folder).map_err(Error::Path)?;
                }
                slot.insert(Store::open(&self.database)?)
            }
        };
        action(store)
    }
}

#[cfg(test)]
impl CustomTags {
    /// Define a tag with the usual keys.
    pub(super) fn define(&self, name: &str) -> CustomId {
        let id = self.next_id().unwrap();
        let mut custom = self.current();
        custom.insert(media_organizer::tags::CustomTag::named(id, name));
        self.replace(&custom).unwrap();
        id
    }

    /// Keep these definitions in place of the current ones.
    pub(super) fn replace(&self, custom: &Custom) -> Result<(), Refused> {
        self.store_with(&self.current(), custom, || Ok(()))
    }

    pub(super) fn remove(&self, id: CustomId) {
        let mut custom = self.current();
        custom.remove(id);
        self.replace(&custom).unwrap();
    }
}
