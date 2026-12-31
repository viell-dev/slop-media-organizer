//! SQLite persistence for the library index.

mod before;
mod definitions;
mod kept;
mod libraries;
mod schema;
mod upgrade;

use std::{
    fmt,
    fs::File,
    io,
    path::{Path, PathBuf},
    slice,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use rusqlite::{
    Connection, ErrorCode, MAIN_DB, OptionalExtension, Row, Transaction, TransactionBehavior,
    config::DbConfig, params, types::Type,
};

use super::{
    Content, Edited, Entry, FileId, Info, LibraryId, Moved, Presence, Result, Root, RootId, Stamp,
    Update, renamed::place, sort_files,
};
use crate::{
    folder::path_key,
    held::patiently,
    paths::{self, to_bytes},
    subtracks::{Beside, KeptSong, SheetStamp},
    tags::{
        Custom, CustomId, Field, Format, Invalid, Items, Kept, KeptChanges, Location, Packer,
        TagKind, Tags, is_cd,
    },
    tr,
};

/// The form of the index. A build cannot read an index with a format of files that it does not know, so
/// a release with new formats has a new version too.
const VERSION: i64 = 20;

/// The free pages, of 4 KiB each, from which on compacting an index can be worth it.
const MANY_FREE: i64 = 1024;

/// A library database or path error.
#[derive(Debug)]
pub enum Error {
    /// A SQLite operation failed.
    Sqlite(rusqlite::Error),
    /// An input path could not be made absolute.
    Path(io::Error),
    /// This build cannot open a newer schema.
    NewerSchema(i64),
    /// The folder overlaps this existing root, of any library.
    OverlappingRoot(PathBuf),
    /// The folder is a music CD, whose songs are other ones with the next CD in the drive.
    MusicCd,
    /// The requested library no longer exists.
    UnknownLibrary,
    /// The chosen name is empty or already in use.
    InvalidName,
    /// The first library stays even when the user has made others.
    FirstLibrary,
    /// A folder was moved, removed or added after the user chose what to change.
    FoldersChanged,
    /// The definition of a tag breaks a rule or conflicts with another tag.
    InvalidTag(Invalid),
    /// Something else changed the definitions of tags meanwhile.
    TagsChanged,
    /// The index does not have the file, or another one was in its place when it last looked.
    UnknownFile,
}

/// Accepted changes that are not kept yet, and are dropped with this. Nothing else can change the
/// index until then.
#[derive(Debug)]
pub struct Staged<'a>(Transaction<'a>);

/// What the library has for the songs in a file before a change and what it gets. These are all songs
/// with values, even ones that no longer have a match in the recording.
pub(super) struct SongChanges<'a> {
    pub before: &'a [KeptSong],
    pub after: &'a [KeptSong],
}

impl SongChanges<'_> {
    fn apply(self, tx: &Transaction<'_>, file: FileId, now: &Kept) -> Result<()> {
        if self.before != now.songs() {
            return Err(Error::UnknownFile);
        }
        if self.after != self.before {
            kept::set_songs(tx, file, self.after)?;
        }
        Ok(())
    }
}

impl Staged<'_> {
    /// Keep the changes.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot write them.
    pub fn commit(self) -> Result<()> {
        Ok(self.0.commit()?)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sqlite(error) if error.sqlite_error_code() == Some(ErrorCode::ReadOnly) => {
                f.write_str(tr!(
                    "The app can only read the file of the library now. Another program may have it \
                     open, or it is protected against changes."
                ))
            }
            Self::Sqlite(error) => error.fmt(f),
            Self::Path(error) => error.fmt(f),
            Self::NewerSchema(_) => f.write_str(tr!(
                // Translators: “Go back to an older version” is a title in the guide, which is in
                // English.
                "A newer version of the app has changed the library, and this version cannot open it. \
                 Update the app, or see “Go back to an older version” in the guide."
            )),
            Self::OverlappingRoot(path) => f.write_str(&tr!(
                "This folder overlaps the library folder {folder}.",
                folder = path.display()
            )),
            Self::MusicCd => f.write_str(tr!(
                // Translators: Rip Songs is a command that copies songs from a CD.
                "A music CD cannot be in the library, which would take the songs of the next CD for \
                 the same ones. Rip Songs can make files of them in a folder of the library."
            )),
            Self::UnknownLibrary => f.write_str(tr!("This library has been removed.")),
            Self::InvalidName => f.write_str(tr!("Enter a name that no other library has.")),
            Self::FirstLibrary => f.write_str(tr!("The first library cannot be removed.")),
            Self::FoldersChanged => f.write_str(tr!("The library folders have changed. Try again.")),
            Self::InvalidTag(invalid) => invalid.fmt(f),
            Self::TagsChanged => f.write_str(tr!(
                "The tags have been changed elsewhere meanwhile. Open this window again before \
                 changing them."
            )),
            Self::UnknownFile => f.write_str(tr!(
                // Translators: In “The library cannot keep what does not fit into the file: {error}”.
                // “It” is the library.
                "It does not know the file as it is now. Refresh the library and open the editor \
                 again."
            )),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Sqlite(error) => Some(error),
            Self::Path(error) => Some(error),
            _ => None,
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sqlite(error)
    }
}

/// One connection to a persistent library database.
pub struct Store {
    conn: Connection,
}

/// Only the stored information needed to find a file again and decide whether to refresh it.
pub(super) struct Tracked {
    pub id: FileId,
    pub root: RootId,
    pub path: PathBuf,
    /// The file as it was when it was last read, if it ever was.
    pub stamp: Option<Stamp>,
    /// The CUE sheet beside it as it was then.
    pub sheet: Option<SheetStamp>,
    /// Whether the last read succeeded and got all that this version reads.
    pub readable: bool,
    pub presence: Presence,
}

impl Store {
    /// Open or create an index. The parent directory must already exist.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot open or initialize the database or its schema is newer.
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_with_tags(path, Vec::new)
    }

    /// Open an index, asking for tags already in use only while upgrading to version 6.
    ///
    /// # Errors
    /// As for [`Self::open`].
    pub fn open_with_tags(path: &Path, in_use: impl FnOnce() -> Vec<Field>) -> Result<Self> {
        wait_for(path);
        Self::initialize(Connection::open(path)?, in_use)
    }

    /// Whether the index can only be read, as SQLite opens a file that it may not write to.
    #[must_use]
    pub fn is_read_only(&self) -> bool {
        self.conn.is_readonly(MAIN_DB).unwrap_or_default()
    }

    /// Create an index that lasts for the lifetime of the connection.
    #[cfg(test)]
    pub(super) fn open_in_memory() -> Result<Self> {
        Self::initialize(Connection::open_in_memory()?, Vec::new)
    }

    fn initialize(mut conn: Connection, in_use: impl FnOnce() -> Vec<Field>) -> Result<Self> {
        conn.busy_handler(Some(wait_to_write))?;
        // A rejected connection must neither change journal mode nor merge a newer index's
        // WAL into the database when SQLite closes it.
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
        schema::initialize(&mut conn, in_use)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        definitions::complete(&mut conn)?;
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, false)?;
        Ok(Self { conn })
    }

    /// List the folders of every library in natural path order.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot read the folders.
    pub fn roots(&self) -> Result<Vec<Root>> {
        Ok(query_roots(&self.conn)?)
    }

    /// Add a folder to a library without scanning it. Relative paths are made absolute without
    /// resolving links.
    ///
    /// # Errors
    /// Returns an error if the path overlaps an existing root of any library or is a music CD, the
    /// library does not exist, or the path cannot be made absolute or written to the index.
    pub fn add_root(&mut self, library: LibraryId, path: &Path) -> Result<Root> {
        let path = paths::absolute(path).map_err(Error::Path)?;
        if is_cd(&path) {
            return Err(Error::MusicCd);
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM libraries WHERE id = ?1)",
            [library.0],
            |row| row.get::<_, bool>(0),
        )?;
        if !exists {
            return Err(Error::UnknownLibrary);
        }
        for root in query_roots(&tx)? {
            if paths::is_in(&path, &root.path) || paths::is_in(&root.path, &path) {
                return Err(Error::OverlappingRoot(root.path));
            }
        }
        let id = RootId(tx.query_row(
            "INSERT INTO roots (library, path) VALUES (?1, ?2) RETURNING id",
            params![library.0, to_bytes(&path)],
            |row| row.get(0),
        )?);
        tx.commit()?;
        Ok(Root { id, library, path })
    }

    /// Remove a folder and its entries from the index. Audio files stay on disk.
    ///
    /// `lost` are the files of the folder that [`kept_in`](Self::kept_in) returned, whose values
    /// are lost with it. Return whether the folder was removed, which it is not if there are others
    /// by now.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot perform the deletion.
    pub fn remove_root(&mut self, id: RootId, lost: &[FileId]) -> Result<bool> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let kept = kept::files_in(&tx, id)?;
        if !kept.iter().all(|file| lost.binary_search(file).is_ok()) {
            return Ok(false);
        }
        tx.execute("DELETE FROM roots WHERE id = ?1", [id.0])?;
        tx.commit()?;
        Ok(true)
    }

    /// Give the space of what the index has forgotten back to the drive, if that is a quarter of
    /// its size or more. Otherwise the index uses this space again as it grows. Returns whether
    /// it did.
    ///
    /// This writes the whole index anew. Other connections can read meanwhile, but have to wait
    /// to write.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot write the index, which then stays as it was.
    pub fn compact(&self) -> Result<bool> {
        let pages = |count| {
            self.conn
                .pragma_query_value(None, count, |row| row.get::<_, i64>(0))
        };
        let free = pages("freelist_count")?;
        if free < MANY_FREE || free < pages("page_count")? / 4 {
            return Ok(false);
        }
        self.conn.execute_batch("VACUUM")?;
        // The new index is in the write-ahead log until then.
        self.conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(true)
    }

    /// The definitions of tags: the custom tags, the native keys chosen for any tag, and what a save
    /// does to metadata.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot read the definitions.
    pub fn custom_tags(&self) -> Result<Custom> {
        Ok(definitions::query(&self.conn)?)
    }

    /// The identity for the next custom tag, which no tag has had.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot read the last identity.
    pub fn next_custom_id(&self) -> Result<CustomId> {
        Ok(definitions::next_id(&self.conn)?)
    }

    /// Replace the definitions `from` with `to`. A new custom tag has an identity from
    /// [`next_custom_id`](Self::next_custom_id) on. Files keep the values of a removed one, while
    /// those that only the library has go with it.
    ///
    /// # Errors
    /// Returns [`Error::TagsChanged`] if the index does not have the definitions `from`,
    /// [`Error::InvalidTag`] if a changed definition breaks a format's rules or takes a name or
    /// key that another tag has, and an error if SQLite cannot write them.
    pub fn set_custom_tags(&mut self, from: &Custom, to: &Custom) -> Result<()> {
        self.stage_custom_tags(from, to)?.commit()
    }

    /// Do the same, but keep the definitions only when they are [committed](Staged::commit).
    ///
    /// # Errors
    /// Returns the errors of [`set_custom_tags`](Self::set_custom_tags).
    pub fn stage_custom_tags(&mut self, from: &Custom, to: &Custom) -> Result<Staged<'_>> {
        // Compared with the stored definitions, as another connection may have changed them.
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if definitions::query(&tx)? != *from {
            return Err(Error::TagsChanged);
        }
        let to = to.checked_together(from).map_err(Error::InvalidTag)?;
        for tag in from.iter().filter(|tag| to.get(tag.id).is_none()) {
            tx.execute("DELETE FROM custom_tags WHERE id = ?1", [tag.id.0])?;
            kept::forget(&tx, Field::Custom(tag.id))?;
        }
        let next = definitions::next_id(&tx)?;
        for tag in to.iter() {
            if from.get(tag.id).is_none() && tag.id < next {
                return Err(Error::TagsChanged);
            }
            tx.execute(
                "INSERT INTO custom_tags (id, name) VALUES (?1, ?2)
                 ON CONFLICT (id) DO UPDATE SET name = excluded.name",
                params![tag.id.0, tag.name],
            )?;
        }
        definitions::store(&tx, &to)?;
        kept::remap(&tx, from, &to)?;
        Ok(Staged(tx))
    }

    /// Read all indexed files and their tags, ordered naturally by root and then relative path.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot read the index.
    pub fn entries(&self) -> Result<Vec<Entry>> {
        // Read roots, files and tags from one snapshot even if a refresh commits meanwhile.
        let tx = self.conn.unchecked_transaction()?;
        let roots = query_roots(&tx)?;
        let mut entries = query_files(&tx, false)?;
        tx.commit()?;
        sort_files(&mut entries, &roots);
        Ok(entries)
    }

    /// Insert relative paths as unread files, returning their IDs in input order.
    ///
    /// A path already indexed under the root retains its ID and metadata. A refresh does this with
    /// [`record_found`](Self::record_found).
    #[cfg(test)]
    pub(super) fn insert_files(&mut self, root: RootId, paths: &[PathBuf]) -> Result<Vec<FileId>> {
        let tx = self.conn.transaction()?;
        let ids = insert_files(&tx, root, paths)?;
        tx.commit()?;
        Ok(ids)
    }

    /// Commit updates in input order as one transaction. Unknown file IDs are ignored. Returns the
    /// files for which the index [has](Self::kept) other values now beside what is in them, as this
    /// version of the app reads the same file in another way.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot write the updates.
    pub fn apply(&mut self, updates: &[Update<'_>]) -> Result<Vec<FileId>> {
        // It reads first. SQLite does not wait for other connections if a transaction wants to write
        // only later.
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let followed = apply(&tx, updates)?;
        tx.commit()?;
        Ok(followed)
    }

    /// Forget those of these files that are unavailable, as they are missing or not reachable.
    /// Returns them.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot perform the deletion.
    pub fn forget(&mut self, files: &[FileId]) -> Result<Vec<FileId>> {
        let tx = self.conn.transaction()?;
        let forgotten = forget(&tx, files)?;
        tx.commit()?;
        Ok(forgotten)
    }

    /// Do the same with files that are missing, but spare those for which the index has values that
    /// are in no file. Returns those that it forgot and those that it spared.
    pub(super) fn forget_unless_kept(
        &mut self,
        files: &[FileId],
    ) -> Result<(Vec<FileId>, Vec<FileId>)> {
        // An editor can keep values meanwhile.
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let kept = kept::files(&tx)?;
        let files = files.iter().copied();
        let (spared, missing): (Vec<_>, Vec<_>) = files.partition(|file| kept.contains(file));
        let forgotten = forget(&tx, &missing)?;
        tx.commit()?;
        Ok((forgotten, spared))
    }

    /// The files in a library folder for which the index has values that are not in them.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot read the index.
    pub fn kept_in(&self, root: RootId) -> Result<Vec<FileId>> {
        Ok(kept::files_in(&self.conn, root)?)
    }

    /// The number of files for which only the index has a value of this field.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot read the index.
    pub fn kept_count(&self, field: Field) -> Result<u32> {
        Ok(kept::count(&self.conn, field)?)
    }

    /// What the index has for files beside what is in them.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot read the index.
    pub fn kept(&self, files: &[FileId]) -> Result<Vec<(FileId, Kept)>> {
        let kept = |file: &FileId| Ok((*file, kept::of(&self.conn, *file)?));
        files.iter().map(kept).collect()
    }

    /// The same for the file with a full path, or nothing if it is not in a library.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot read the index.
    pub fn kept_at(&self, path: &Path) -> Result<Option<Kept>> {
        let roots = self.roots()?;
        let Some((root, path)) = place(&roots, path) else {
            return Ok(None);
        };
        let file = "SELECT id FROM files WHERE root = ?1 AND path = ?2";
        let mut file = self.conn.prepare_cached(file)?;
        let at = params![root.0, to_bytes(path)];
        let file = file.query_row(at, |row| Ok(FileId(row.get(0)?)));
        let file = file.optional()?;
        Ok(file.map(|file| kept::of(&self.conn, file)).transpose()?)
    }

    /// Keep values for a file that it cannot hold, or forget those of a field, once they are
    /// [committed](Staged::commit).
    ///
    /// # Errors
    /// Returns an error if SQLite cannot write the values, or if what the index has for the file
    /// can be that of another one.
    pub fn stage_kept(&mut self, edited: &Edited, changes: &KeptChanges) -> Result<Staged<'_>> {
        self.stage_after(edited, changes, &KeptChanges::new(), None)
    }

    /// Check that the library still has the values of the first commit. A different writer
    /// might have changed them or removed the file while the lock was released. For a rollback,
    /// what `songs` get is what the library had before that commit.
    pub(super) fn stage_after(
        &mut self,
        edited: &Edited,
        changes: &KeptChanges,
        expected: &KeptChanges,
        songs: Option<SongChanges<'_>>,
    ) -> Result<Staged<'_>> {
        let tx = self.for_kept(edited, changes, songs.is_some())?;
        if songs.is_some() || !expected.is_empty() {
            let now = kept::of(&tx, edited.file)?;
            if expected
                .iter()
                .any(|(&field, value)| now.get(field) != value.as_ref())
            {
                return Err(Error::UnknownFile);
            }
            if let Some(songs) = songs {
                songs.apply(&tx, edited.file, &now)?;
            }
        }
        kept::apply(&tx, edited.file, changes)?;
        // A full disk is to show before the file is replaced.
        tx.cache_flush()?;
        Ok(Staged(tx))
    }

    /// Keep what is coming out of the file before replacing it, while the file can still be either
    /// version. Return exactly what to restore if replacement fails, including which tags had
    /// nothing in the library. The caller knows what its `songs` had.
    pub(super) fn take_values(
        &mut self,
        edited: &Edited,
        incoming: &KeptChanges,
        songs: Option<SongChanges<'_>>,
    ) -> Result<KeptChanges> {
        let tx = self.for_kept(edited, incoming, songs.is_some())?;
        let before = kept::of(&tx, edited.file)?;
        if let Some(songs) = songs {
            songs.apply(&tx, edited.file, &before)?;
        }
        let undo = incoming
            .keys()
            .map(|&field| (field, before.get(field).cloned()))
            .collect();
        kept::apply(&tx, edited.file, incoming)?;
        tx.commit()?;
        Ok(undo)
    }

    /// Check the file under the write lock. A refresh can have run since the last transaction.
    fn for_kept(
        &mut self,
        edited: &Edited,
        changes: &KeptChanges,
        songs: bool,
    ) -> Result<Transaction<'_>> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let known = tracked_file(&tx, edited.file)?;
        let same = match &known {
            Some(known) => {
                let folder = "SELECT path FROM roots WHERE id = ?1";
                let folder = tx.query_row(folder, [known.root.0], |row| read_path(row, 0))?;
                edited.is(&folder.join(&known.path), known.stamp)
            }
            // There is nothing left to forget.
            None => !songs && changes.values().all(Option::is_none),
        };
        if !same {
            return Err(Error::UnknownFile);
        }
        Ok(tx)
    }

    /// Keep values for files that have none yet, or not the same ones.
    pub(super) fn keep(&mut self, files: &[(FileId, &Kept)]) -> Result<()> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        for (file, kept) in files {
            keep(&tx, *file, kept)?;
        }
        Ok(tx.commit()?)
    }

    /// Add files that are still to be read, together with values for them, once others have `moved` out
    /// of their way. Returns their identities.
    pub(super) fn add_with(
        &mut self,
        files: &[(RootId, PathBuf, Option<Stamp>, &Kept)],
        moved: &[Moved],
    ) -> Result<Vec<FileId>> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        move_files(&tx, moved)?;
        let mut ids = Vec::new();
        for (root, path, stamp, kept) in files {
            for id in insert_files(&tx, *root, slice::from_ref(path))? {
                if let Some(stamp) = stamp {
                    write_read(&tx, id, *stamp, &Content::Unread)?;
                }
                keep(&tx, id, kept)?;
                ids.push(id);
            }
        }
        tx.commit()?;
        Ok(ids)
    }

    /// The files of all folders.
    pub(super) fn tracked(&self) -> Result<Vec<Tracked>> {
        let mut stmt = self.conn.prepare(TRACKED)?;
        let files = stmt.query_map([], read_tracked)?;
        Ok(files.collect::<rusqlite::Result<_>>()?)
    }

    /// The same for one file, if the index has it.
    pub(super) fn tracked_file(&self, file: FileId) -> Result<Option<Tracked>> {
        Ok(tracked_file(&self.conn, file)?)
    }

    /// The same for the file with a path in a library folder.
    pub(super) fn tracked_at(&self, root: RootId, path: &Path) -> Result<Option<Tracked>> {
        let file = format!("{TRACKED} WHERE root = ?1 AND path = ?2");
        let mut file = self.conn.prepare_cached(&file)?;
        let file = file.query_row(params![root.0, to_bytes(path)], read_tracked);
        Ok(file.optional()?)
    }

    /// The text of the CUE sheet beside a file, as far as it is known.
    pub(super) fn sheet_text(&self, file: FileId) -> Result<Option<Box<str>>> {
        let mut sheet = self
            .conn
            .prepare_cached("SELECT sheet FROM files WHERE id = ?1")?;
        let text = sheet.query_row([file.0], |row| row.get::<_, Option<String>>(0));
        Ok(text.optional()?.flatten().map(String::into_boxed_str))
    }

    /// Commit what a refresh found before it reads any file, and return the identities of the new
    /// files, which come with their folders. No two files can end up with the same path.
    pub(super) fn record_found<'a>(
        &mut self,
        moved: &[Moved],
        presences: &[(FileId, Presence)],
        renumbered: &[(FileId, Stamp)],
        new: impl Iterator<Item = (RootId, &'a [PathBuf])>,
    ) -> Result<Vec<Vec<FileId>>> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        move_files(&tx, moved)?;
        for (file, presence) in presences {
            set_presence(&tx, *file, *presence)?;
        }
        for (file, stamp) in renumbered {
            tx.prepare_cached("UPDATE files SET device = ?2, inode = ?3 WHERE id = ?1")?
                .execute(params![
                    file.0,
                    encode_u64(stamp.device),
                    encode_u64(stamp.inode)
                ])?;
        }
        let ids = new.map(|(root, paths)| insert_files(&tx, root, paths));
        let ids = ids.collect::<Result<_>>()?;
        tx.commit()?;
        Ok(ids)
    }
}

fn query_roots(conn: &Connection) -> rusqlite::Result<Vec<Root>> {
    let mut stmt = conn.prepare("SELECT id, library, path FROM roots")?;
    let mut roots = stmt
        .query_map([], |row| {
            Ok(Root {
                id: RootId(row.get(0)?),
                library: LibraryId(row.get(1)?),
                path: read_path(row, 2)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    roots.sort_by_cached_key(|root| (path_key(&root.path), root.id));
    Ok(roots)
}

/// The files in the index by their IDs, or only those for which the library has values.
fn query_files(conn: &Connection, with_kept: bool) -> rusqlite::Result<Vec<Entry>> {
    let only = |column| {
        if with_kept {
            format!("WHERE {column} IN (SELECT file FROM kept_values)")
        } else {
            String::new()
        }
    };
    let mut entries = query_entries(conn, &only("id"))?;
    attach_items(conn, &mut entries, &only("file"))?;
    for (file, kept) in kept::all(conn)? {
        if let Ok(index) = entries.binary_search_by_key(&file, |entry| entry.id) {
            entries[index].kept = kept;
        }
    }
    Ok(entries)
}

fn query_entries(conn: &Connection, only: &str) -> rusqlite::Result<Vec<Entry>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT id, root, path, missing, size, modified_ns, device, inode,
                state, error, format, duration_ms, bitrate_kbps, sample_rate, channels, info_size,
                COALESCE(reason, error), metadata, width, height,
                sheet_size, sheet_modified_ns, sheet
         FROM files {only} ORDER BY id",
    ))?;
    stmt.query_map([], |row| {
        let content = match row.get::<_, i64>(8)? {
            0 => Content::Unread,
            1 => Content::Readable(Arc::new(Info {
                format: read_format(row, 10)?,
                duration_ms: decode_u64(row.get(11)?),
                bitrate_kbps: row.get(12)?,
                sample_rate: row.get(13)?,
                channels: row.get(14)?,
                resolution: row.get(18).ok().zip(row.get(19).ok()),
                size: decode_u64(row.get(15)?),
                tags: read_kinds(row, 17)?,
                sheet: read_sheet(row, 20, 9)?.map(Box::new),
            })),
            2 => Content::Unreadable {
                reason: row.get::<_, String>(16)?.into_boxed_str(),
                error: row.get::<_, String>(9)?.into_boxed_str(),
            },
            value => return Err(rusqlite::Error::IntegralValueOutOfRange(8, value)),
        };
        Ok(Entry {
            id: FileId(row.get(0)?),
            root: RootId(row.get(1)?),
            path: read_path(row, 2)?,
            presence: read_presence(row, 3)?,
            stamp: read_stamp(row, 4)?,
            content,
            kept: Kept::default(),
            within: None,
        })
    })?
    .collect()
}

fn read_sheet(row: &Row<'_>, column: usize, problem: usize) -> rusqlite::Result<Option<Beside>> {
    let Some(stamp) = read_sheet_stamp(row, column)? else {
        return Ok(None);
    };
    let text = |column| row.get::<_, Option<String>>(column);
    Ok(Some(Beside {
        stamp,
        text: text(column + 2)?.map(String::into_boxed_str),
        problem: text(problem)?.map(String::into_boxed_str),
    }))
}

fn read_sheet_stamp(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<SheetStamp>> {
    let Some(size) = row.get::<_, Option<i64>>(column)? else {
        return Ok(None);
    };
    Ok(Some(SheetStamp {
        size: decode_u64(size),
        modified_ns: row.get(column + 1)?,
    }))
}

/// The kinds of metadata that a file has, still without their items.
fn read_kinds(row: &Row<'_>, column: usize) -> rusqlite::Result<Tags> {
    let kinds = row.get_ref(column)?.as_str()?.split_whitespace();
    let kinds = kinds.filter_map(TagKind::from_code);
    Ok(kinds.map(|kind| (kind, Items::default())).collect())
}

fn store_kinds(tags: &Tags) -> String {
    let kinds: Vec<_> = tags.iter().map(|(kind, _)| kind.code()).collect();
    kinds.join(" ")
}

fn read_format(row: &Row<'_>, column: usize) -> rusqlite::Result<Format> {
    let format = Format::from_code(row.get_ref(column)?.as_str()?);
    format.ok_or_else(|| {
        let name = "format".into();
        rusqlite::Error::InvalidColumnType(column, name, rusqlite::types::Type::Text)
    })
}

/// Give each entry the items of its metadata. The entries are in the order of their IDs.
fn attach_items(conn: &Connection, entries: &mut [Entry], only: &str) -> rusqlite::Result<()> {
    let attach = |entries: &mut [Entry], (file, location): (FileId, Option<Location>), items| {
        if let Some(location) = location
            && let Ok(index) = entries.binary_search_by_key(&file, |entry| entry.id)
            && let Some(info) = entries[index].content.info_mut()
        {
            info.tags.fill(location, items);
        }
    };
    // The primary key supplies this order directly.
    let mut stmt = conn.prepare(&format!(
        "SELECT file, metadata, key, value FROM items {only}
         ORDER BY file, metadata, key, position",
    ))?;
    let mut rows = stmt.query([])?;
    let mut packer = Packer::default();
    let mut last = None;
    while let Some(row) = rows.next()? {
        let code = row.get_ref(1)?.as_str()?;
        if code == "chapters" {
            let file = FileId(row.get(0)?);
            if let Ok(index) = entries.binary_search_by_key(&file, |entry| entry.id)
                && let Some(info) = entries[index].content.info_mut()
            {
                let key = row.get_ref(2)?.as_str()?;
                let text = row.get_ref(3)?.as_str()?;
                info.tags.chapters =
                    crate::subtracks::chapters::Binary::load(key, text).map(Into::into);
            }
            continue;
        }
        let location = Location::from_code(code);
        let tag = (FileId(row.get(0)?), location);
        if let Some(done) = last.replace(tag)
            && done != tag
        {
            attach(entries, done, packer.finish());
        }
        let key = row.get_ref(2)?.as_str()?;
        // SQLite preserves a BLOB in a TEXT column. Descriptions have their own storage
        // class so no user text, even a literal description, has a special meaning.
        match row.get_ref(3)? {
            rusqlite::types::ValueRef::Blob(bytes) => {
                let text =
                    std::str::from_utf8(bytes).map_err(|e| rusqlite::Error::Utf8Error(3, e))?;
                packer.push_item(key, text, crate::tags::ItemContent::Description);
            }
            text => packer.push(key, text.as_str()?),
        }
    }
    if let Some(done) = last {
        attach(entries, done, packer.finish());
    }
    Ok(())
}

const TRACKED: &str =
    "SELECT id, root, path, size, modified_ns, device, inode, state = 1 AND NOT outdated, missing,
            sheet_size, sheet_modified_ns
     FROM files";

fn read_tracked(row: &Row<'_>) -> rusqlite::Result<Tracked> {
    Ok(Tracked {
        id: FileId(row.get(0)?),
        root: RootId(row.get(1)?),
        path: read_path(row, 2)?,
        stamp: read_stamp(row, 3)?,
        sheet: read_sheet_stamp(row, 9)?,
        readable: row.get(7)?,
        presence: read_presence(row, 8)?,
    })
}

fn tracked_file(conn: &Connection, file: FileId) -> rusqlite::Result<Option<Tracked>> {
    conn.prepare_cached(&format!("{TRACKED} WHERE id = ?1"))?
        .query_row([file.0], read_tracked)
        .optional()
}

fn read_path(row: &Row<'_>, column: usize) -> rusqlite::Result<PathBuf> {
    let unusable = || {
        let reason = "the index has a path from another system";
        rusqlite::Error::FromSqlConversionFailure(column, Type::Blob, reason.into())
    };
    paths::from_bytes(row.get(column)?).ok_or_else(unusable)
}

fn read_stamp(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<Stamp>> {
    let Some(size) = row.get::<_, Option<i64>>(column)? else {
        return Ok(None);
    };
    Ok(Some(Stamp {
        size: decode_u64(size),
        modified_ns: row.get(column + 1)?,
        device: decode_u64(row.get(column + 2)?),
        inode: decode_u64(row.get(column + 3)?),
    }))
}

/// The `missing` column. Indexes from before files could be out of reach have only 0 and 1.
fn presence_code(presence: Presence) -> i64 {
    match presence {
        Presence::Found => 0,
        Presence::Missing => 1,
        Presence::Unreachable => 2,
    }
}

fn read_presence(row: &Row<'_>, column: usize) -> rusqlite::Result<Presence> {
    match row.get(column)? {
        0 => Ok(Presence::Found),
        1 => Ok(Presence::Missing),
        2 => Ok(Presence::Unreachable),
        value => Err(rusqlite::Error::IntegralValueOutOfRange(column, value)),
    }
}

// SQLite INTEGER is signed. Preserve the bits rather than converting through REAL.
fn encode_u64(value: u64) -> i64 {
    i64::from_ne_bytes(value.to_ne_bytes())
}

fn decode_u64(value: i64) -> u64 {
    u64::from_ne_bytes(value.to_ne_bytes())
}

/// Keep values for a file that has none yet, or not the same ones.
fn keep(conn: &Connection, file: FileId, kept: &Kept) -> Result<()> {
    for (field, value) in kept.iter() {
        kept::set(conn, file, field, Some(value))?;
    }
    if !kept.songs().is_empty() {
        kept::set_songs(conn, file, kept.songs())?;
    }
    Ok(())
}

/// Files can trade places, so all of them leave theirs first. No path in a folder starts with a slash.
fn move_files(conn: &Connection, moved: &[Moved]) -> rusqlite::Result<()> {
    for Moved { file, .. } in moved {
        conn.prepare_cached("UPDATE files SET path = CAST('/' || id AS BLOB) WHERE id = ?1")?
            .execute([file.0])?;
    }
    for moved in moved {
        conn.prepare_cached("UPDATE files SET root = ?2, path = ?3, missing = ?4 WHERE id = ?1")?
            .execute(params![
                moved.file.0,
                moved.root.0,
                to_bytes(&moved.path),
                presence_code(moved.presence)
            ])?;
    }
    Ok(())
}

fn insert_files(conn: &Connection, root: RootId, paths: &[PathBuf]) -> Result<Vec<FileId>> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let mut insert = conn.prepare_cached(
        "INSERT INTO files (root, path) VALUES (?1, ?2)
         ON CONFLICT(root, path) DO NOTHING RETURNING id",
    )?;
    let mut existing = conn.prepare_cached("SELECT id FROM files WHERE root = ?1 AND path = ?2")?;
    paths
        .iter()
        .map(|path| {
            let path = to_bytes(path);
            let inserted = insert
                .query_row(params![root.0, path], |row| row.get(0))
                .optional()?;
            let id = match inserted {
                Some(id) => id,
                None => existing.query_row(params![root.0, path], |row| row.get(0))?,
            };
            Ok(FileId(id))
        })
        .collect()
}

fn forget(conn: &Connection, files: &[FileId]) -> rusqlite::Result<Vec<FileId>> {
    let mut stmt = conn.prepare("DELETE FROM files WHERE id = ?1 AND missing <> ?2")?;
    let mut forgotten = Vec::new();
    for file in files {
        if stmt.execute(params![file.0, presence_code(Presence::Found)])? > 0 {
            forgotten.push(*file);
        }
    }
    Ok(forgotten)
}

/// Wait until no other program keeps the files of an index from this one, if that is only for a
/// while. SQLite does not wait, and opens an index that it cannot write to just then for reading only.
fn wait_for(path: &Path) {
    // Elsewhere no program can keep them, and closing a file there would take the locks from it that
    // SQLite has through another connection.
    if cfg!(windows) {
        for end in ["", "-wal", "-shm"] {
            let mut file = path.as_os_str().to_owned();
            file.push(end);
            let _ = patiently(|| File::options().read(true).write(true).open(&file));
        }
    }
}

/// When a connection last found out that it has to wait for another one, which writes.
static WAITED: Mutex<Option<Instant>> = Mutex::new(None);

/// How long a connection waits before it tries again.
const RETRY: Duration = Duration::from_millis(5);

/// Wait before another try to write. Returns whether to try again.
fn wait_to_write(tries: i32) -> bool {
    *WAITED.lock().expect("nothing panics with it") = Some(Instant::now());
    thread::sleep(RETRY);
    // Saving a file holds the lock while it is replaced, which a slow drive can take long for.
    tries < 6000
}

/// Let those write that wait for it. Without this, one that writes again and again keeps them from
/// it, as they rarely try in the short time between two transactions.
pub(super) fn let_others_write() {
    let waited = *WAITED.lock().expect("nothing panics with it");
    if waited.is_some_and(|at| at.elapsed() < 4 * RETRY) {
        thread::sleep(4 * RETRY);
    }
}

fn apply(conn: &Connection, updates: &[Update<'_>]) -> Result<Vec<FileId>> {
    let mut followed = Vec::new();
    for update in updates {
        match update {
            Update::Read { id, stamp, content } => {
                if write_read(conn, *id, *stamp, content)? {
                    followed.push(*id);
                }
            }
            Update::Presence(id, presence) => set_presence(conn, *id, *presence)?,
            Update::Remove(id) => {
                conn.prepare_cached("DELETE FROM files WHERE id = ?1")?
                    .execute([id.0])?;
            }
        }
    }
    Ok(followed)
}

fn set_presence(conn: &Connection, file: FileId, presence: Presence) -> rusqlite::Result<()> {
    conn.prepare_cached("UPDATE files SET missing = ?1 WHERE id = ?2")?
        .execute(params![presence_code(presence), file.0])?;
    Ok(())
}

/// Returns whether what the index has beside the content of the file [follows](upgrade::follow_read)
/// it.
fn write_read(conn: &Connection, id: FileId, stamp: Stamp, content: &Content) -> Result<bool> {
    let (state, problem, info) = match content {
        Content::Unread => (0, None, None),
        Content::Readable(info) => (1, None, Some(info.as_ref())),
        Content::Unreadable { reason, error } => (2, Some((reason.as_ref(), error.as_ref())), None),
    };
    let followed = match info {
        Some(info) => upgrade::follow_read(conn, id, stamp, info)?,
        None => false,
    };
    let sheet = info.and_then(|info| info.sheet.as_deref());
    let changed = conn
        .prepare_cached(
            "UPDATE files SET missing = 0, size = ?2, modified_ns = ?3, device = ?4, inode = ?5,
                          state = ?6, error = ?7, format = ?8, duration_ms = ?9, bitrate_kbps = ?10,
                          sample_rate = ?11, channels = ?12, info_size = ?13, metadata = ?14,
                          reason = ?15, width = ?16, height = ?17, sheet_size = ?18,
                          sheet_modified_ns = ?19, sheet = ?20, outdated = 0
         WHERE id = ?1",
        )?
        .execute(params![
            id.0,
            encode_u64(stamp.size),
            stamp.modified_ns,
            encode_u64(stamp.device),
            encode_u64(stamp.inode),
            state,
            problem
                .map(|(_, error)| error)
                .or(sheet.and_then(|sheet| sheet.problem.as_deref())),
            info.map(|info| info.format.code()),
            info.map(|info| encode_u64(info.duration_ms)),
            info.and_then(|info| info.bitrate_kbps),
            info.and_then(|info| info.sample_rate),
            info.and_then(|info| info.channels),
            info.map(|info| encode_u64(info.size)),
            info.map(|info| store_kinds(&info.tags)),
            problem.map(|(reason, _)| reason),
            info.and_then(|info| info.resolution)
                .map(|(width, _)| width),
            info.and_then(|info| info.resolution)
                .map(|(_, height)| height),
            sheet.map(|sheet| encode_u64(sheet.stamp.size)),
            sheet.map(|sheet| sheet.stamp.modified_ns),
            sheet.and_then(|sheet| sheet.text.as_deref()),
        ])?;
    if changed == 0 {
        return Ok(false);
    }

    conn.prepare_cached("DELETE FROM items WHERE file = ?1")?
        .execute([id.0])?;
    if let Some(info) = info {
        let mut insert = conn.prepare_cached(
            "INSERT INTO items (file, metadata, key, position, value) VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        if let Some(chapters) = &info.tags.chapters {
            let (kind, text) = chapters.stored();
            insert.execute(params![id.0, "chapters", kind, 0, text])?;
        }
        for (kind, items) in info.tags.iter() {
            let code = kind.location().code();
            for (position, (key, text, content)) in (0_i64..).zip(items.entries()) {
                let bytes = text.as_bytes();
                let value: &dyn rusqlite::ToSql = match content {
                    crate::tags::ItemContent::Value => &text,
                    crate::tags::ItemContent::Description => &bytes,
                };
                insert.execute(params![id.0, code, key, position, value])?;
            }
        }
    }
    Ok(followed)
}
