//! The lock over the category **Advanced**, whose pages decide what is written to the files.
//!
//! It is opened once, for good, and its state is no part of [`Settings`](super::Settings): it is
//! stored at once, so neither **Cancel** nor a reset of a page locks the pages again. The lock makes
//! sure that the user knows what the pages can do, and a reset does not take that away.

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
};

use gtk::{accessible::Relation, gio, glib, prelude::*};
use media_organizer::tr;

use super::{
    dialog::{Category, Page, heading},
    flag,
};
use crate::ui::key_file;

/// Where the settings file has whether they are unlocked.
const UNLOCKED: (&str, &str) = ("Advanced", "unlocked");

/// What a locked page says in place of its settings.
fn about() -> [&'static str; 3] {
    [
        tr!(
            // Translators: Metadata in Files and Tag Mapping are pages of the settings.
            "Metadata in Files chooses which kinds of metadata a save writes or removes, such as \
             ID3v1. Tag Mapping chooses the fields that files store each tag in, such as TPE1 for \
             Artist."
        ),
        tr!(
            "A wrong choice can delete tags from many files with one save, and the app cannot \
             bring them back. It can also put tags where other programs do not look for them."
        ),
        tr!(
            // Translators: Updates is a page of the settings. Betas and alphas are test versions.
            "Nothing is written before you save in the tag editor. Once unlocked, both pages stay \
             unlocked, and Updates can also offer betas and alphas."
        ),
    ]
}

/// Whether the advanced settings can be seen and changed.
pub(super) struct Lock {
    /// The settings file.
    file: PathBuf,
    unlocked: Cell<bool>,
    /// What follows once they are unlocked.
    waiting: RefCell<Vec<Box<dyn FnOnce()>>>,
}

impl Lock {
    /// The lock as the settings file at `path` has it. Without one, it is locked.
    pub(super) fn load(path: &Path) -> Rc<Self> {
        let unlocked = flag(&key_file::read(path), UNLOCKED);
        Rc::new(Self {
            file: path.to_owned(),
            unlocked: Cell::new(unlocked.unwrap_or(false)),
            waiting: RefCell::default(),
        })
    }

    /// Whether the user has unlocked them.
    pub(super) fn is_unlocked(&self) -> bool {
        self.unlocked.get()
    }

    /// Call `unlocked` once the pages are unlocked, if they are not yet.
    pub(super) fn connect_unlocked(&self, unlocked: impl FnOnce() + 'static) {
        self.waiting.borrow_mut().push(Box::new(unlocked));
    }

    /// Unlock the pages for good. If that cannot be stored, they stay locked.
    fn unlock(&self) -> Result<(), String> {
        let (group, key) = UNLOCKED;
        key_file::change(&self.file, |file| file.set_boolean(group, key, true))?;
        self.unlocked.set(true);
        for unlocked in self.waiting.take() {
            unlocked();
        }
        Ok(())
    }

    /// Whether `page` is one that shows the lock in place of its settings.
    pub(super) fn covers(&self, page: &Page) -> bool {
        page.category == Category::Advanced && !self.is_unlocked()
    }

    /// Show the lock on `page` in place of its settings until it is unlocked.
    pub(super) fn cover(self: &Rc<Self>, page: &Page) -> gtk::Box {
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let cover = cover(self);
        content.append(&cover);
        content.append(&page.content);
        page.content.set_visible(false);
        self.connect_unlocked(glib::clone!(
            #[weak]
            content,
            #[weak]
            cover,
            #[weak(rename_to = settings)]
            page.content,
            move || {
                settings.set_visible(true);
                // The focus is on the button that goes away. The other page is not in view.
                if settings.is_mapped() {
                    settings.child_focus(gtk::DirectionType::TabForward);
                }
                content.remove(&cover);
            }
        ));
        content
    }
}

/// What a locked page shows: what its settings do, and the button that unlocks them.
fn cover(lock: &Rc<Lock>) -> gtk::Box {
    let cover = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let title = heading(tr!("These settings are locked"));
    cover.append(&title);
    let about = about().map(|text| {
        gtk::Label::builder()
            .label(text)
            .wrap(true)
            .xalign(0.0)
            .build()
    });
    for paragraph in &about {
        cover.append(paragraph);
    }
    let unlock = gtk::Button::builder()
        .label(tr!("_Unlock Advanced Settings"))
        .use_underline(true)
        .halign(gtk::Align::Start)
        .margin_top(6)
        .build();
    let [what, risk, after] = &about;
    unlock.update_relation(&[Relation::DescribedBy(&[
        title.upcast_ref(),
        what.upcast_ref(),
        risk.upcast_ref(),
        after.upcast_ref(),
    ])]);
    unlock.connect_clicked(glib::clone!(
        #[strong]
        lock,
        move |unlock| ask(&lock, unlock.root().and_downcast::<gtk::Window>())
    ));
    cover.append(&unlock);
    cover
}

/// Ask once more, and unlock the pages if the answer is yes.
fn ask(lock: &Rc<Lock>, window: Option<gtk::Window>) {
    let question = gtk::AlertDialog::builder()
        .modal(true)
        .message(tr!("Unlock the advanced settings?"))
        .detail(tr!(
            "With a wrong choice, one save can delete tags from many files. You are only asked \
             this once."
        ))
        .buttons([tr!("Cancel"), tr!("Unlock")])
        .cancel_button(0)
        .default_button(0)
        .build();
    let lock = Rc::clone(lock);
    let parent = window.clone();
    question.choose(parent.as_ref(), gio::Cancellable::NONE, move |answer| {
        if answer == Ok(1)
            && let Err(error) = lock.unlock()
        {
            gtk::AlertDialog::builder()
                .modal(true)
                .message(tr!("Could not unlock the advanced settings"))
                .detail(error)
                .build()
                .show(window.as_ref());
        }
    });
}

#[cfg(test)]
mod tests {
    use std::fs;

    use media_organizer::tags::Custom;

    use super::{
        super::{Known, Settings},
        *,
    };

    #[test]
    fn unlocking_is_stored_at_once_and_stays() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config/settings.ini");
        let lock = Lock::load(&path);
        assert!(!lock.is_unlocked());
        assert!(!path.exists(), "looking at it writes nothing");
        let told = Rc::new(Cell::new(0));
        for _ in 0..2 {
            let told = Rc::clone(&told);
            lock.connect_unlocked(move || told.set(told.get() + 1));
        }
        lock.unlock().unwrap();
        assert!(lock.is_unlocked());
        assert_eq!(told.get(), 2, "both pages are unlocked");
        assert!(Lock::load(&path).is_unlocked());

        // The other settings have their defaults, and are stored beside it. Neither changed ones nor
        // the defaults lock it again.
        let default = Settings::load(&path);
        assert_eq!(default, Settings::default());
        let mut settings = default.complete(&Known {
            libraries: Vec::new(),
            custom: Custom::default(),
            updates: None,
            menu_entry: None,
            programs: PathBuf::new(),
            restart: None,
        });
        settings.subfolders.library = false;
        settings.store(&default, &path).unwrap();
        assert!(!Settings::load(&path).subfolders.library);
        assert!(Lock::load(&path).is_unlocked());
        default.store(&settings, &path).unwrap();
        assert!(Lock::load(&path).is_unlocked());

        // It is only asked again if the file is lost.
        fs::remove_file(&path).unwrap();
        assert!(!Lock::load(&path).is_unlocked());
    }

    #[test]
    fn unlocking_keeps_the_other_settings_or_fails() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.ini");
        let stored = "[Navigation]\ninclude-subfolders=false\n[Later]\nnew=1\n";
        fs::write(&path, stored).unwrap();
        let before = Settings::load(&path);
        assert!(!before.subfolders.library);
        assert!(!before.subfolders.device);
        Lock::load(&path).unlock().unwrap();
        assert_eq!(Settings::load(&path), before);
        let file = key_file::read(&path);
        assert_eq!(file.string("Later", "new").unwrap(), "1");

        // A folder is in the place of the file.
        let lock = Lock::load(directory.path());
        lock.connect_unlocked(|| panic!("it is still locked"));
        assert!(lock.unlock().is_err());
        assert!(!lock.is_unlocked());
    }
}
