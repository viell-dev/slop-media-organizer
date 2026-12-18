//! The custom tags as every grid of the application sees them.
//!
//! The library database holds the definitions. The index thread reads them when it opens the
//! database, and changes are written here on GTK's thread through a connection of their own, so
//! that a running refresh does not delay them. Each grid follows the definitions through a
//! listener.

pub(super) mod dialog;

use std::{
    cell::{Cell, RefCell},
    fs,
    path::PathBuf,
    rc::Rc,
};

use slop_media_organizer::{
    library::{Error, Store},
    tags::{Custom, CustomId, CustomTag, Draft},
};

type Listener = Box<dyn Fn(&Custom) -> bool>;

pub(super) struct CustomTags {
    database: PathBuf,
    /// Opened for the first change.
    store: RefCell<Option<Store>>,
    current: RefCell<Custom>,
    listeners: RefCell<Vec<Listener>>,
    notifying: Cell<bool>,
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
            notifying: Cell::new(false),
        })
    }

    pub(super) fn current(&self) -> Custom {
        self.current.borrow().clone()
    }

    /// Call `changed` with the definitions after each change, until it returns `false`.
    pub(super) fn connect(&self, changed: impl Fn(&Custom) -> bool + 'static) {
        self.listeners.borrow_mut().push(Box::new(changed));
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

    /// Define a tag. The grids have its column when this returns.
    pub(super) fn add(&self, draft: &Draft) -> Result<CustomTag, Error> {
        self.change(|store| store.add_custom_tag(draft))
    }

    /// Change a tag's name and locations.
    pub(super) fn update(&self, id: CustomId, draft: &Draft) -> Result<CustomTag, Error> {
        self.change(|store| store.update_custom_tag(id, draft))
    }

    /// Forget a tag. Files keep its values.
    pub(super) fn remove(&self, id: CustomId) -> Result<(), Error> {
        self.change(|store| store.remove_custom_tag(id))
    }

    fn change<R>(&self, change: impl FnOnce(&mut Store) -> Result<R, Error>) -> Result<R, Error> {
        let mut store = self.store.borrow_mut();
        let store = match &mut *store {
            Some(store) => store,
            slot => {
                if let Some(folder) = self.database.parent() {
                    fs::create_dir_all(folder).map_err(Error::Path)?;
                }
                slot.insert(Store::open(&self.database)?)
            }
        };
        let result = change(store);
        // Even a refused change may have found definitions another program instance made.
        let custom = store.custom_tags()?;
        self.set(&custom);
        result
    }
}
