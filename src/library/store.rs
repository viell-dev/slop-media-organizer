//! SQLite persistence for the library index.

mod kept;

use std::{
    collections::HashMap,
    ffi::OsString,
    fmt, io,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::{
    Connection, OptionalExtension, Row, Transaction, TransactionBehavior, config::DbConfig, params,
};

use super::{
    Content, Edited, Entry, FileId, Info, Library, LibraryId, Moved, Presence, Result, Root,
    RootId, Stamp, Update,
};
use crate::{
    folder::path_key,
    tags::{
        Custom, CustomId, CustomTag, Field, Invalid, Items, Kept, KeptChanges, Location, NativeKey,
        Packer, TagKind, Use,
    },
};

const VERSION: i64 = 4;

/// The free pages, of 4 KiB each, from which on compacting an index can be worth it.
const MANY_FREE: i64 = 1024;

/// The tables of version 1 with the `tag` column of version 2. Later versions change them
/// through the statements below, which a new index runs too, so that new and upgraded indexes
/// have one schema.
const SCHEMA: &str = "
    CREATE TABLE roots (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        path BLOB NOT NULL UNIQUE
    );
    CREATE TABLE files (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        root INTEGER NOT NULL REFERENCES roots(id) ON DELETE CASCADE,
        path BLOB NOT NULL,
        missing INTEGER NOT NULL DEFAULT 0,
        size INTEGER,
        modified_ns INTEGER,
        device INTEGER,
        inode INTEGER,
        state INTEGER NOT NULL DEFAULT 0 CHECK (state IN (0, 1, 2)),
        error TEXT,
        format TEXT,
        duration_ms INTEGER,
        bitrate_kbps INTEGER,
        sample_rate INTEGER,
        channels INTEGER,
        info_size INTEGER,
        tag TEXT,
        UNIQUE (root, path)
    );
";

/// The tables version 2 added. Items are a file's text by native key. Custom tag IDs are never
/// reused, as column settings name them.
const SCHEMA_2: &str = "
    CREATE TABLE items (
        file INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
        key TEXT NOT NULL,
        position INTEGER NOT NULL,
        value TEXT NOT NULL,
        PRIMARY KEY (file, key, position)
    ) WITHOUT ROWID;
    CREATE TABLE custom_tags (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL,
        id3 TEXT,
        vorbis TEXT,
        ape TEXT,
        mp4 TEXT,
        riff TEXT
    );
";

/// Version 1 stored field values, which cannot give the items. Every file becomes unread, so
/// the next refresh reads it again.
const UPGRADE_1: &str = "
    DROP TABLE tags;
    ALTER TABLE files ADD COLUMN tag TEXT;
    UPDATE files SET state = 0, error = NULL, format = NULL, duration_ms = NULL,
                     bitrate_kbps = NULL, sample_rate = NULL, channels = NULL, info_size = NULL;
";

/// Version 3 added libraries, which own the library folders, and a short reason beside each
/// read error. Errors stored before have none, and stand in for it until the next refresh,
/// which tries every unreadable file again.
///
/// Every folder of an older index moves into the first library. SQLite cannot add a required
/// reference to an existing table, so the folders table is rebuilt, with its IDs and their
/// high-water mark. Foreign keys must be off meanwhile, or dropping the old table would delete
/// its files.
const SCHEMA_3: &str = "
    CREATE TABLE libraries (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL
    );
    INSERT INTO libraries (name) VALUES ('My Library');
    CREATE TABLE roots_3 (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        library INTEGER NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
        path BLOB NOT NULL UNIQUE
    );
    INSERT INTO roots_3 (id, library, path)
        SELECT id, (SELECT id FROM libraries), path FROM roots;
    DELETE FROM sqlite_sequence WHERE name = 'roots_3';
    INSERT INTO sqlite_sequence (name, seq)
        SELECT 'roots_3', seq FROM sqlite_sequence WHERE name = 'roots';
    DROP TABLE roots;
    ALTER TABLE roots_3 RENAME TO roots;
    ALTER TABLE files ADD COLUMN reason TEXT;
";

/// Builds with version 3 may have added these tables already. `tag_keys` had the native keys of a
/// tag beyond the first one in each format of a custom tag.
const ADDED_TO_3: &str = "
    CREATE TABLE IF NOT EXISTS tag_keys (
        tag TEXT NOT NULL,
        format TEXT NOT NULL,
        position INTEGER NOT NULL,
        key TEXT NOT NULL,
        PRIMARY KEY (tag, format, position)
    ) WITHOUT ROWID;
";

/// Version 4 has the native keys chosen for any tag in one table, each with its use. A standard
/// tag that was left without any in a format has a single row without a key there.
///
/// Where a custom tag of an older index has no first key in a format, a build that only knew first
/// keys has taken the tag out of it.
///
/// The order in which the user wants to see the tags is only there if it is not the usual one, so
/// that a later build can change that.
///
/// Earlier builds did not read every item of ID3 and MP4 tags that a field has by now, such as the
/// people of a production. With a time that such files never had, the next refresh reads them
/// again. Their old values show until then.
const SCHEMA_4: &str = "
    CREATE TABLE tag_fields (
        tag TEXT NOT NULL,
        format TEXT NOT NULL,
        position INTEGER NOT NULL,
        key TEXT,
        usage TEXT,
        PRIMARY KEY (tag, format, position)
    ) WITHOUT ROWID;
    INSERT INTO tag_fields (tag, format, position, key, usage)
        SELECT 'custom-' || id, 'id3', 0, id3, 'write' FROM custom_tags WHERE id3 IS NOT NULL
        UNION ALL
        SELECT 'custom-' || id, 'vorbis', 0, vorbis, 'write'
            FROM custom_tags WHERE vorbis IS NOT NULL
        UNION ALL
        SELECT 'custom-' || id, 'ape', 0, ape, 'write' FROM custom_tags WHERE ape IS NOT NULL
        UNION ALL
        SELECT 'custom-' || id, 'mp4', 0, mp4, 'write' FROM custom_tags WHERE mp4 IS NOT NULL
        UNION ALL
        SELECT 'custom-' || id, 'riff', 0, riff, 'write' FROM custom_tags WHERE riff IS NOT NULL;
    INSERT INTO tag_fields (tag, format, position, key, usage)
        SELECT tag, format, position, key, 'write' FROM tag_keys AS further
        WHERE tag NOT LIKE 'custom-%' OR EXISTS (
            SELECT 1 FROM tag_fields AS first
            WHERE first.tag = further.tag AND first.format = further.format AND first.position = 0
        );
    DROP TABLE tag_keys;
    CREATE TABLE tag_order (
        position INTEGER PRIMARY KEY,
        tag TEXT NOT NULL
    );
    ALTER TABLE custom_tags DROP COLUMN id3;
    ALTER TABLE custom_tags DROP COLUMN vorbis;
    ALTER TABLE custom_tags DROP COLUMN ape;
    ALTER TABLE custom_tags DROP COLUMN mp4;
    ALTER TABLE custom_tags DROP COLUMN riff;
    UPDATE files SET modified_ns = 0 WHERE tag LIKE 'id3v2%' OR tag = 'mp4';
";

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
    /// The library to add a folder to no longer exists.
    UnknownLibrary,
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
            Self::Sqlite(error) => error.fmt(f),
            Self::Path(error) => error.fmt(f),
            Self::NewerSchema(version) => write!(
                f,
                "This library index uses schema version {version}, but this build supports up to {VERSION}."
            ),
            Self::OverlappingRoot(path) => {
                write!(
                    f,
                    "This folder overlaps the library folder {}.",
                    path.display()
                )
            }
            Self::UnknownLibrary => f.write_str("This library has been removed."),
            Self::InvalidTag(invalid) => invalid.fmt(f),
            Self::TagsChanged => f.write_str(
                "The tags have been changed elsewhere meanwhile. Open this window again before \
                 changing them.",
            ),
            Self::UnknownFile => f.write_str(
                "It does not know the file as it is now. Refresh the library and open the editor \
                 again.",
            ),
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
    /// Whether the last read succeeded.
    pub readable: bool,
    pub presence: Presence,
}

impl Store {
    /// Open or create an index. The parent directory must already exist.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot open or initialize the database or its schema is newer.
    pub fn open(path: &Path) -> Result<Self> {
        Self::initialize(Connection::open(path)?)
    }

    /// Create an index that lasts for the lifetime of the connection.
    #[cfg(test)]
    pub(super) fn open_in_memory() -> Result<Self> {
        Self::initialize(Connection::open_in_memory()?)
    }

    fn initialize(mut conn: Connection) -> Result<Self> {
        // Saving a file holds the lock while it is replaced, which a slow drive can take long for.
        conn.busy_timeout(Duration::from_secs(30))?;
        // A rejected connection must neither change journal mode nor merge a newer index's
        // WAL into the database when SQLite closes it.
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
        if schema_version(&conn)? < VERSION {
            // Version 3 rebuilds a table that others refer to. The setting cannot change
            // inside a transaction.
            conn.pragma_update(None, "foreign_keys", false)?;
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            // Another connection may have changed the schema while we waited for the lock.
            let version = schema_version(&tx)?;
            if version == 0 {
                tx.execute_batch(SCHEMA)?;
            } else if version == 1 {
                tx.execute_batch(UPGRADE_1)?;
            }
            if version < 2 {
                tx.execute_batch(SCHEMA_2)?;
            }
            if version < 3 {
                tx.execute_batch(SCHEMA_3)?;
            }
            if version < VERSION {
                tx.execute_batch(ADDED_TO_3)?;
                tx.execute_batch(kept::TABLE)?;
                tx.execute_batch(SCHEMA_4)?;
                tx.pragma_update(None, "user_version", VERSION)?;
            }
            tx.commit()?;
        }
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, false)?;
        Ok(Self { conn })
    }

    /// List the libraries in the order they were created. An index always starts with one,
    /// named My Library.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot read the libraries.
    pub fn libraries(&self) -> Result<Vec<Library>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name FROM libraries ORDER BY id")?;
        let libraries = stmt.query_map([], |row| {
            Ok(Library {
                id: LibraryId(row.get(0)?),
                name: row.get(1)?,
            })
        })?;
        Ok(libraries.collect::<rusqlite::Result<_>>()?)
    }

    /// Create an empty library with this name. The app has one library so far, and shows as many
    /// as there are.
    #[cfg(test)]
    pub(super) fn add_library(&mut self, name: &str) -> Result<Library> {
        let id = self.conn.query_row(
            "INSERT INTO libraries (name) VALUES (?1) RETURNING id",
            [name],
            |row| row.get(0),
        )?;
        Ok(Library {
            id: LibraryId(id),
            name: name.to_owned(),
        })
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
    /// Returns an error if the path overlaps an existing root of any library, the library does
    /// not exist, or the path cannot be made absolute or written to the index.
    pub fn add_root(&mut self, library: LibraryId, path: &Path) -> Result<Root> {
        let path: PathBuf = std::path::absolute(path)
            .map_err(Error::Path)?
            .components()
            .collect();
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
            if path.starts_with(&root.path) || root.path.starts_with(&path) {
                return Err(Error::OverlappingRoot(root.path));
            }
        }
        let id = RootId(tx.query_row(
            "INSERT INTO roots (library, path) VALUES (?1, ?2) RETURNING id",
            params![library.0, path.as_os_str().as_bytes()],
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

    /// The definitions of tags: the custom tags and the native keys chosen for any tag.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot read the definitions.
    pub fn custom_tags(&self) -> Result<Custom> {
        Ok(query_custom_tags(&self.conn)?)
    }

    /// The identity for the next custom tag, which no tag has had.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot read the last identity.
    pub fn next_custom_id(&self) -> Result<CustomId> {
        Ok(next_custom_id(&self.conn)?)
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
        if query_custom_tags(&tx)? != *from {
            return Err(Error::TagsChanged);
        }
        let to = to.checked(from).map_err(Error::InvalidTag)?;
        for tag in from.iter().filter(|tag| to.get(tag.id).is_none()) {
            tx.execute("DELETE FROM custom_tags WHERE id = ?1", [tag.id.0])?;
            kept::forget(&tx, Field::Custom(tag.id))?;
        }
        let next = next_custom_id(&tx)?;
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
        store_keys(&tx, &to)?;
        store_order(&tx, &to)?;
        Ok(Staged(tx))
    }

    /// Read all indexed files and their tags, ordered naturally by root and then relative path.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot read the index.
    pub fn entries(&self) -> Result<Vec<Entry>> {
        // Read roots, files and tags from one snapshot even if a refresh commits meanwhile.
        let tx = self.conn.unchecked_transaction()?;
        let ranks: HashMap<_, _> = query_roots(&tx)?
            .into_iter()
            .enumerate()
            .map(|(rank, root)| (root.id, rank))
            .collect();
        let mut entries = query_entries(&tx)?;
        attach_items(&tx, &mut entries)?;
        for (file, kept) in kept::all(&tx)? {
            if let Ok(index) = entries.binary_search_by_key(&file, |entry| entry.id) {
                entries[index].kept = kept;
            }
        }
        tx.commit()?;
        entries.sort_by_cached_key(|entry| (ranks[&entry.root], path_key(&entry.path), entry.id));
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

    /// Commit updates in input order as one transaction. Unknown file IDs are ignored.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot write the updates.
    pub fn apply(&mut self, updates: &[Update<'_>]) -> Result<()> {
        let tx = self.conn.transaction()?;
        apply(&tx, updates)?;
        tx.commit()?;
        Ok(())
    }

    /// Forget those of these files that are missing. Returns them.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot perform the deletion.
    pub fn forget(&mut self, files: &[FileId]) -> Result<Vec<FileId>> {
        let tx = self.conn.transaction()?;
        let forgotten = forget(&tx, files)?;
        tx.commit()?;
        Ok(forgotten)
    }

    /// Do the same, but spare the files for which the index has values that are in no file. Returns
    /// those that it forgot and those that it spared.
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

    /// Keep values for a file that it cannot hold, or forget those of a field, once they are
    /// [committed](Staged::commit). That is to follow right after the file is replaced.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot write the values, or if what the index has for the file
    /// can be that of another one.
    pub fn stage_kept(&mut self, edited: &Edited, changes: &KeptChanges) -> Result<Staged<'_>> {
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
            None => changes.values().all(Option::is_none),
        };
        if !same {
            return Err(Error::UnknownFile);
        }
        for (field, value) in changes {
            kept::set(&tx, edited.file, *field, value.as_ref())?;
        }
        // A full disk is to show before the file is replaced.
        tx.cache_flush()?;
        Ok(Staged(tx))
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

    /// Commit what a refresh found before it reads any file, and return the identities of the new
    /// files, which come with their folders. No two files can end up with the same path.
    pub(super) fn record_found<'a>(
        &mut self,
        moved: &[Moved],
        presences: &[(FileId, Presence)],
        new: impl Iterator<Item = (RootId, &'a [PathBuf])>,
    ) -> Result<Vec<Vec<FileId>>> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Files can trade places, so all of them leave theirs first. No path in a folder starts
        // with a slash.
        for Moved { file, .. } in moved {
            tx.prepare_cached("UPDATE files SET path = CAST('/' || id AS BLOB) WHERE id = ?1")?
                .execute([file.0])?;
        }
        for moved in moved {
            tx.prepare_cached("UPDATE files SET root = ?2, path = ?3, missing = ?4 WHERE id = ?1")?
                .execute(params![
                    moved.file.0,
                    moved.root.0,
                    moved.path.as_os_str().as_bytes(),
                    presence_code(moved.presence)
                ])?;
        }
        for (file, presence) in presences {
            set_presence(&tx, *file, *presence)?;
        }
        let ids = new.map(|(root, paths)| insert_files(&tx, root, paths));
        let ids = ids.collect::<Result<_>>()?;
        tx.commit()?;
        Ok(ids)
    }
}

fn schema_version(conn: &Connection) -> Result<i64> {
    let version = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version > VERSION {
        return Err(Error::NewerSchema(version));
    }
    Ok(version)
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

fn next_custom_id(conn: &Connection) -> rusqlite::Result<CustomId> {
    let last: Option<u32> = conn
        .query_row(
            "SELECT seq FROM sqlite_sequence WHERE name = 'custom_tags'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    Ok(CustomId(last.unwrap_or(0) + 1))
}

fn query_custom_tags(conn: &Connection) -> rusqlite::Result<Custom> {
    let mut stmt = conn.prepare("SELECT id, name FROM custom_tags")?;
    let tags = stmt.query_map([], |row| {
        Ok(CustomTag {
            id: CustomId(row.get(0)?),
            name: row.get(1)?,
            keys: [const { Vec::new() }; 5],
        })
    })?;
    let mut custom: Custom = tags.collect::<rusqlite::Result<_>>()?;
    let mut stmt = conn
        .prepare("SELECT tag, format, key, usage FROM tag_fields ORDER BY tag, format, position")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let (tag, format): (String, String) = (row.get(0)?, row.get(1)?);
        // A later build can have fields and formats that this one does not know.
        let (Some(field), Some(location)) = (Field::from_key(&tag), Location::from_code(&format))
        else {
            continue;
        };
        let mut keys = custom.chosen(field, location).unwrap_or_default().to_vec();
        if let Some(name) = row.get(2)? {
            // A use that only a later build knows is not a reason to write.
            let usage = row.get_ref(3)?.as_str().ok().and_then(Use::from_code);
            let usage = usage.unwrap_or(Use::Read);
            keys.push(NativeKey { name, usage });
        }
        custom.choose(field, location, Some(keys));
    }
    let mut stmt = conn.prepare("SELECT tag FROM tag_order ORDER BY position")?;
    let order = stmt.query_map([], |row| row.get::<_, String>(0))?;
    let order: Vec<_> = order.collect::<rusqlite::Result<_>>()?;
    custom.reorder(order.iter().filter_map(|tag| Field::from_key(tag)));
    Ok(custom.settled())
}

/// Store the order of the tags.
fn store_order(conn: &Connection, custom: &Custom) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM tag_order", [])?;
    if custom.fields().eq(custom.order().iter().copied()) {
        return Ok(());
    }
    let mut insert = conn.prepare("INSERT INTO tag_order (tag) VALUES (?1)")?;
    for field in custom.order() {
        insert.execute([field.key()])?;
    }
    Ok(())
}

/// Store the keys chosen for every tag.
fn store_keys(conn: &Connection, custom: &Custom) -> rusqlite::Result<()> {
    let mut stored: Vec<_> = conn
        .prepare("SELECT DISTINCT tag, format FROM tag_fields")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    // What a later build stored for a field of its own stays.
    stored.retain(|(tag, format): &(String, String)| {
        Field::from_key(tag).is_some() && Location::from_code(format).is_some()
    });
    for (tag, format) in stored {
        conn.execute(
            "DELETE FROM tag_fields WHERE tag = ?1 AND format = ?2",
            [tag, format],
        )?;
    }
    let tags = custom.iter().flat_map(|tag| {
        let keys = move |location: Location| &tag.keys[location as usize][..];
        Location::ALL.map(|location| (Field::Custom(tag.id), location, keys(location)))
    });
    let mut insert = conn.prepare(
        "INSERT INTO tag_fields (tag, format, position, key, usage) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for (field, location, keys) in custom.chosen_keys().chain(tags) {
        let (tag, format) = (field.key(), location.code());
        for (position, key) in (0_i64..).zip(keys) {
            let usage = key.usage.code();
            insert.execute(params![tag, format, position, key.name, usage])?;
        }
        if keys.is_empty() && !matches!(field, Field::Custom(_)) {
            insert.execute(params![tag, format, 0, None::<&str>, None::<&str>])?;
        }
    }
    Ok(())
}

fn query_entries(conn: &Connection) -> rusqlite::Result<Vec<Entry>> {
    let mut stmt = conn.prepare(
        "SELECT id, root, path, missing, size, modified_ns, device, inode,
                state, error, format, duration_ms, bitrate_kbps, sample_rate, channels, info_size,
                tag, COALESCE(reason, error)
         FROM files ORDER BY id",
    )?;
    stmt.query_map([], |row| {
        let content = match row.get::<_, i64>(8)? {
            0 => Content::Unread,
            1 => Content::Readable(Box::new(Info {
                format: row.get(10)?,
                duration_ms: decode_u64(row.get(11)?),
                bitrate_kbps: row.get(12)?,
                sample_rate: row.get(13)?,
                channels: row.get(14)?,
                size: decode_u64(row.get(15)?),
                tag: TagKind::from_code(row.get_ref(16)?.as_str()?).ok_or(
                    rusqlite::Error::InvalidColumnType(
                        16,
                        "tag".into(),
                        rusqlite::types::Type::Text,
                    ),
                )?,
                items: Items::default(),
            })),
            2 => Content::Unreadable {
                reason: row.get::<_, String>(17)?.into_boxed_str(),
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
        })
    })?
    .collect()
}

/// Give each entry its items. The entries are in the order of their IDs.
fn attach_items(conn: &Connection, entries: &mut [Entry]) -> rusqlite::Result<()> {
    let mut attach = |file: FileId, items| {
        if let Ok(index) = entries.binary_search_by_key(&file, |entry| entry.id)
            && let Content::Readable(info) = &mut entries[index].content
        {
            info.items = items;
        }
    };
    // The primary key supplies this order directly.
    let mut stmt =
        conn.prepare("SELECT file, key, value FROM items ORDER BY file, key, position")?;
    let mut rows = stmt.query([])?;
    let mut packer = Packer::default();
    let mut last = None;
    while let Some(row) = rows.next()? {
        let file = FileId(row.get(0)?);
        if let Some(done) = last.replace(file)
            && done != file
        {
            attach(done, packer.finish());
        }
        packer.push(row.get_ref(1)?.as_str()?, row.get_ref(2)?.as_str()?);
    }
    if let Some(done) = last {
        attach(done, packer.finish());
    }
    Ok(())
}

const TRACKED: &str =
    "SELECT id, root, path, size, modified_ns, device, inode, state, missing FROM files";

fn read_tracked(row: &Row<'_>) -> rusqlite::Result<Tracked> {
    Ok(Tracked {
        id: FileId(row.get(0)?),
        root: RootId(row.get(1)?),
        path: read_path(row, 2)?,
        stamp: read_stamp(row, 3)?,
        readable: row.get::<_, i64>(7)? == 1,
        presence: read_presence(row, 8)?,
    })
}

fn tracked_file(conn: &Connection, file: FileId) -> rusqlite::Result<Option<Tracked>> {
    conn.prepare_cached(&format!("{TRACKED} WHERE id = ?1"))?
        .query_row([file.0], read_tracked)
        .optional()
}

fn read_path(row: &Row<'_>, column: usize) -> rusqlite::Result<PathBuf> {
    Ok(OsString::from_vec(row.get(column)?).into())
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
            let path = path.as_os_str().as_bytes();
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
    let mut stmt = conn.prepare("DELETE FROM files WHERE id = ?1 AND missing = ?2")?;
    let mut forgotten = Vec::new();
    for file in files {
        if stmt.execute(params![file.0, presence_code(Presence::Missing)])? > 0 {
            forgotten.push(*file);
        }
    }
    Ok(forgotten)
}

fn apply(conn: &Connection, updates: &[Update<'_>]) -> Result<()> {
    for update in updates {
        match update {
            Update::Read { id, stamp, content } => write_read(conn, *id, *stamp, content)?,
            Update::Presence(id, presence) => set_presence(conn, *id, *presence)?,
            Update::Remove(id) => {
                conn.prepare_cached("DELETE FROM files WHERE id = ?1")?
                    .execute([id.0])?;
            }
        }
    }
    Ok(())
}

fn set_presence(conn: &Connection, file: FileId, presence: Presence) -> rusqlite::Result<()> {
    conn.prepare_cached("UPDATE files SET missing = ?1 WHERE id = ?2")?
        .execute(params![presence_code(presence), file.0])?;
    Ok(())
}

fn write_read(conn: &Connection, id: FileId, stamp: Stamp, content: &Content) -> Result<()> {
    let (state, problem, info) = match content {
        Content::Unread => (0, None, None),
        Content::Readable(info) => (1, None, Some(info.as_ref())),
        Content::Unreadable { reason, error } => (2, Some((reason.as_ref(), error.as_ref())), None),
    };
    let changed = conn
        .prepare_cached(
            "UPDATE files SET missing = 0, size = ?2, modified_ns = ?3, device = ?4, inode = ?5,
                          state = ?6, error = ?7, format = ?8, duration_ms = ?9, bitrate_kbps = ?10,
                          sample_rate = ?11, channels = ?12, info_size = ?13, tag = ?14,
                          reason = ?15
         WHERE id = ?1",
        )?
        .execute(params![
            id.0,
            encode_u64(stamp.size),
            stamp.modified_ns,
            encode_u64(stamp.device),
            encode_u64(stamp.inode),
            state,
            problem.map(|(_, error)| error),
            info.map(|info| &info.format),
            info.map(|info| encode_u64(info.duration_ms)),
            info.and_then(|info| info.bitrate_kbps),
            info.and_then(|info| info.sample_rate),
            info.and_then(|info| info.channels),
            info.map(|info| encode_u64(info.size)),
            info.map(|info| info.tag.code()),
            problem.map(|(reason, _)| reason),
        ])?;
    if changed == 0 {
        return Ok(());
    }

    conn.prepare_cached("DELETE FROM items WHERE file = ?1")?
        .execute([id.0])?;
    if let Some(info) = info {
        let mut insert = conn.prepare_cached(
            "INSERT INTO items (file, key, position, value) VALUES (?1, ?2, ?3, ?4)",
        )?;
        for (key, values) in info.items.iter() {
            for (position, value) in (0_i64..).zip(values) {
                insert.execute(params![id.0, key, position, value])?;
            }
        }
    }
    Ok(())
}
