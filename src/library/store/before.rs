//! The copy of an index from before an upgrade, which the earlier version of the app can still open.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::Connection;

/// How long the copy stays. What the library has got since then would be missing in it.
const KEPT: Duration = Duration::from_hours(30 * 24);

/// Where the copy of an index is, unless the index is only in memory. There is never more than one.
fn place(conn: &Connection) -> Option<PathBuf> {
    let index = Path::new(conn.path()?);
    let mut name = index.file_stem()?.to_owned();
    name.push("-before-update");
    Some(match index.extension() {
        Some(extension) => index.with_file_name(name).with_added_extension(extension),
        None => index.with_file_name(name),
    })
}

/// Copy an index that is about to be upgraded, in place of an earlier copy.
///
/// An upgrade that fails changes nothing, so it does not need the copy. It goes on without one if there
/// is no room for it, and the earlier copy stays then. Its date shows that it is from another upgrade.
pub(super) fn keep(conn: &Connection) {
    let Some(copy) = place(conn) else { return };
    // A copy that is cut off must not look like one that is complete.
    let new = copy.with_added_extension("new");
    let _ = fs::remove_file(&new);
    if write(conn, &new)
        .and_then(|()| fs::rename(&new, &copy))
        .is_err()
    {
        let _ = fs::remove_file(&new);
    } else if let Some(folder) = copy.parent() {
        // A power cut must not take the copy and leave the upgrade. Windows does not open a folder like
        // this, and only has the copy by then as a rule.
        let _ = fs::File::open(folder).and_then(|folder| folder.sync_all());
    }
}

/// Write all of an index into one new file, with what SQLite has beside it.
fn write(conn: &Connection, new: &Path) -> io::Result<()> {
    let name = new.to_str().ok_or(io::ErrorKind::InvalidFilename)?;
    conn.execute("VACUUM INTO ?1", [name])
        .map_err(io::Error::other)?;
    fs::File::options().write(true).open(new)?.sync_all()
}

/// Delete the copy once it is old.
pub(super) fn tidy(conn: &Connection) {
    let Some(copy) = place(conn) else { return };
    let written = fs::metadata(&copy).and_then(|copy| copy.modified());
    // A time in the future says nothing.
    let age = written.ok().and_then(|written| written.elapsed().ok());
    if age.is_some_and(|age| age > KEPT) {
        let _ = fs::remove_file(copy);
    }
}
