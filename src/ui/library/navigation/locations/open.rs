//! Open drives that are not mounted.

use std::{cell::RefCell, future::Future, path::Path, pin::Pin, rc::Rc, time::Duration};

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::mounts;

use super::{Locations, Target};

/// How long a drive has to stay chosen before it is opened, so that going past it with the
/// arrow keys does not mount it.
const OPEN_DELAY: Duration = Duration::from_millis(300);

/// How long the desktop has to say where a drive is after mounting it.
const ANNOUNCE_TIME: Duration = Duration::from_secs(10);

/// Opens the drive with this number, asking questions such as for a password over this window.
/// An error completes a sentence that starts with the name of the drive.
pub(super) type Opener = Box<dyn Fn(u32, Option<gtk::Window>) -> Opening>;

type Opening = Pin<Box<dyn Future<Output = Result<(), String>>>>;

/// How opening a drive goes.
pub(super) enum Progress {
    /// Under way, with a number of its own.
    Opening(u32),
    /// What went wrong, as [`Opener`] returns it.
    Failed(String),
}

/// Open drives of the desktop.
pub(super) fn volumes(volumes: &Rc<RefCell<Vec<gio::Volume>>>) -> Opener {
    let volumes = Rc::clone(volumes);
    Box::new(move |number, window| {
        let volume = volumes.borrow().get(number as usize).cloned();
        Box::pin(async move {
            match volume {
                Some(volume) => open(&volume, window).await,
                None => Err("is no longer available".to_owned()),
            }
        })
    })
}

async fn open(volume: &gio::Volume, window: Option<gtk::Window>) -> Result<(), String> {
    // The desktop would mount a network share with a command that only an administrator can use,
    // also where the system mounts it for everyone who opens its folder.
    let name = volume.name();
    let device = volume.identifier(gio::VOLUME_IDENTIFIER_KIND_UNIX_DEVICE);
    let opened =
        gio::spawn_blocking(move || mounts::open_automatic(&name, device.as_ref().map(Path::new)));
    match opened.await.expect("opening a folder does not panic") {
        Ok(true) => return Ok(()),
        Ok(false) => {}
        Err(error) => {
            return Err(format!(
                "could not be opened: the system could not mount it: {error}"
            ));
        }
    }
    if volume.get_mount().is_none() {
        let questions = gtk::MountOperation::new(window.as_ref());
        let mounted = volume.mount_future(gio::MountMountFlags::NONE, Some(&questions));
        if let Err(error) = mounted.await {
            return Err(failure(&error));
        }
    }
    match volume.get_mount() {
        Some(mount) if mount.root().path().is_none() => {
            Err("has no folder that other programs can open".to_owned())
        }
        _ => Ok(()),
    }
}

/// What to say about a drive that could not be mounted.
fn failure(error: &glib::Error) -> String {
    if error.matches(gio::IOErrorEnum::FailedHandled) || error.matches(gio::IOErrorEnum::Cancelled)
    {
        // The user dismissed the question, or the desktop has explained the failure.
        return "was not opened".to_owned();
    }
    // Commands can explain themselves at length.
    let mut lines = error.message().lines().map(str::trim);
    let line = lines
        .find(|line| !line.is_empty())
        .unwrap_or("unknown error");
    format!("could not be opened: {line}")
}

impl Locations {
    /// Open drives with `opener`.
    #[cfg(test)]
    pub(in crate::ui::library::navigation) fn set_opener(
        &self,
        opener: impl AsyncFn(u32) -> Result<(), String> + 'static,
    ) {
        let opener = Rc::new(opener);
        *self.opener.borrow_mut() = Box::new(move |number, _| {
            let opener = Rc::clone(&opener);
            Box::pin(async move { opener(number).await })
        });
    }

    /// Call `progressed` when a drive is being opened and when that fails.
    pub(in crate::ui::library::navigation) fn connect_progressed(
        &self,
        progressed: impl Fn() + 'static,
    ) {
        self.progressed.replace(Some(Box::new(progressed)));
    }

    fn set_progress(&self, number: u32, progress: Progress) {
        self.progress.borrow_mut().insert(number, progress);
        if let Some(progressed) = &*self.progressed.borrow() {
            progressed();
        }
    }

    /// What to say about the drive with this number, which is chosen and called `name`.
    pub(in crate::ui::library::navigation) fn status(&self, number: u32, name: &str) -> String {
        match self.progress.borrow().get(&number) {
            Some(Progress::Failed(reason)) => format!("{name} {reason} · Press F5 to try again"),
            // One that has only just been chosen is opened in a moment.
            Some(Progress::Opening(_)) | None => format!("{name} · Opening…"),
        }
    }

    /// The rows under a drive that is not mounted, which are none. A row that is still expanded
    /// a moment later was expanded by the user: the tree also asks for the rows to learn whether
    /// there can be any. The drive is then chosen, which says how opening it goes.
    pub(super) fn unopened(self: &Rc<Self>, number: u32) -> gio::ListModel {
        let rows = gio::ListStore::new::<glib::BoxedAnyObject>();
        let (this, wanted) = (Rc::downgrade(self), rows.downgrade());
        glib::idle_add_local_once(move || {
            let (Some(this), Some(_)) = (this.upgrade(), wanted.upgrade()) else {
                return;
            };
            if this.chosen() == Some(number) {
                this.open(number);
            } else if let Some(selection) = this.selection()
                && let Some(row) = this.row(&Target::Drive(number))
            {
                selection.set_selected(row.position());
            }
        });
        rows.upcast()
    }

    /// Open a drive whose row is being chosen, if it is still chosen in a moment.
    pub(in crate::ui::library::navigation) fn choose(self: &Rc<Self>, number: u32) {
        let mut progress = self.progress.borrow_mut();
        if matches!(progress.get(&number), Some(Progress::Failed(_))) {
            progress.remove(&number);
        }
        drop(progress);
        let this = Rc::downgrade(self);
        glib::timeout_add_local_once(OPEN_DELAY, move || {
            // Expanding the row opens it at once, which may have failed by now.
            if let Some(this) = this.upgrade()
                && this.chosen() == Some(number)
                && !this.progress.borrow().contains_key(&number)
            {
                this.open(number);
            }
        });
    }

    /// The attempt to open a drive that is under way.
    fn attempt(&self, number: u32) -> Option<u32> {
        match self.progress.borrow().get(&number) {
            Some(Progress::Opening(attempt)) => Some(*attempt),
            _ => None,
        }
    }

    /// Open a drive, unless that is under way.
    pub(in crate::ui::library::navigation) fn open(self: &Rc<Self>, number: u32) {
        if self.attempt(number).is_some() {
            return;
        }
        let attempt = self.attempts.get();
        self.attempts.set(attempt.wrapping_add(1));
        self.set_progress(number, Progress::Opening(attempt));
        let window = self.list.upgrade().and_then(|list| list.root());
        let opened = (self.opener.borrow())(number, window.and_downcast());
        let this = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let mut opened = opened.await;
            if opened.is_ok() {
                // The row is replaced as soon as the desktop announces the mount.
                if let Some(this) = this.upgrade() {
                    this.update_drives();
                }
                glib::timeout_future(ANNOUNCE_TIME).await;
                opened = Err("was opened, but the desktop does not say where it is".to_owned());
            }
            // Once the row is replaced or gone there is nothing left to say.
            if let (Some(this), Err(reason)) = (this.upgrade(), opened)
                && this.attempt(number) == Some(attempt)
            {
                if let Some(row) = this.row(&Target::Drive(number)) {
                    row.set_expanded(false);
                }
                this.set_progress(number, Progress::Failed(reason));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_is_told_in_one_line() {
        let error = |kind, text: &str| failure(&glib::Error::new(kind, text));
        assert_eq!(
            error(
                gio::IOErrorEnum::Failed,
                "\n mount: /mnt/a: must be superuser to use mount.\n  dmesg(1) may have more"
            ),
            "could not be opened: mount: /mnt/a: must be superuser to use mount."
        );
        assert_eq!(
            error(gio::IOErrorEnum::Failed, ""),
            "could not be opened: unknown error"
        );
        assert_eq!(
            error(gio::IOErrorEnum::FailedHandled, "x"),
            "was not opened"
        );
    }
}
