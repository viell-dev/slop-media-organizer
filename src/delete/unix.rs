//! What deleting needs of Linux.

use std::{fs, io, path::Path, sync::Mutex};

use gtk::{
    gio::{self, prelude::*},
    glib,
};

/// Whether something can be moved to the trash. Not every drive has one.
pub(super) fn has_trash(path: &Path) -> bool {
    // GLib is not ready for several threads that ask for the first time (#518).
    static ASKING: Mutex<()> = Mutex::new(());
    let _alone = ASKING.lock();
    let can = gio::FILE_ATTRIBUTE_ACCESS_CAN_TRASH;
    let file = gio::File::for_path(path);
    let info = file.query_info(
        can,
        gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS,
        gio::Cancellable::NONE,
    );
    info.is_ok_and(|info| info.boolean(can))
}

/// Move a file, a folder or a link to the trash, or leave it where it is.
pub(super) fn trash(path: &Path) -> io::Result<()> {
    let file = gio::File::for_path(path);
    file.trash(gio::Cancellable::NONE).map_err(reason)
}

fn reason(error: glib::Error) -> io::Error {
    let kind = match error.kind::<gio::IOErrorEnum>() {
        Some(gio::IOErrorEnum::NotFound) => io::ErrorKind::NotFound,
        Some(gio::IOErrorEnum::PermissionDenied) => io::ErrorKind::PermissionDenied,
        _ => io::ErrorKind::Other,
    };
    io::Error::new(kind, error)
}

/// Delete a file.
pub(super) fn remove_file(path: &Path) -> io::Result<()> {
    fs::remove_file(path)
}

/// Delete an empty folder, but not a link that has taken its place.
pub(crate) fn remove_folder(path: &Path) -> io::Result<()> {
    fs::remove_dir(path)
}

/// Delete a symbolic link, but not what it leads to.
pub(super) fn remove_link(path: &Path) -> io::Result<()> {
    fs::remove_file(path)
}
