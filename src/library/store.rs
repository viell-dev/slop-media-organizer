//! SQLite persistence for the library index.

use std::{
    collections::HashMap,
    ffi::OsString,
    fmt, io,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, config::DbConfig, params};

use super::{Content, Entry, FileId, Info, Result, Root, RootId, Stamp, Update};
use crate::{
    folder::path_key,
    tags::{Field, Fields},
};

const VERSION: i64 = 1;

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
        UNIQUE (root, path)
    );
    CREATE TABLE tags (
        file INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
        field TEXT NOT NULL,
        position INTEGER NOT NULL,
        value TEXT NOT NULL,
        PRIMARY KEY (file, field, position)
    ) WITHOUT ROWID;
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
    /// The folder overlaps this existing root.
    OverlappingRoot(PathBuf),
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

/// Only the stored information needed to decide whether to refresh a file.
pub(super) struct Tracked {
    pub id: FileId,
    pub stamp: Option<Stamp>,
    pub unread: bool,
    pub missing: bool,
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
    ///
    /// # Errors
    /// Returns an error if SQLite cannot create the database.
    pub fn open_in_memory() -> Result<Self> {
        Self::initialize(Connection::open_in_memory()?)
    }

    fn initialize(mut conn: Connection) -> Result<Self> {
        conn.busy_timeout(Duration::from_secs(5))?;
        // A rejected connection must neither change journal mode nor merge a newer index's
        // WAL into the database when SQLite closes it.
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
        if schema_version(&conn)? == 0 {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            // Another connection may have created the schema while we waited for the lock.
            if schema_version(&tx)? == 0 {
                tx.execute_batch(SCHEMA)?;
                tx.pragma_update(None, "user_version", VERSION)?;
            }
            tx.commit()?;
        }
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, false)?;
        Ok(Self { conn })
    }

    /// List included folders in natural path order.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot read the folders.
    pub fn roots(&self) -> Result<Vec<Root>> {
        Ok(query_roots(&self.conn)?)
    }

    /// Add a folder without scanning it. Relative paths are made absolute without resolving links.
    ///
    /// # Errors
    /// Returns an error if the path overlaps an existing root, cannot be made absolute, or
    /// cannot be written to the index.
    pub fn add_root(&mut self, path: &Path) -> Result<Root> {
        let path: PathBuf = std::path::absolute(path)
            .map_err(Error::Path)?
            .components()
            .collect();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        for root in query_roots(&tx)? {
            if path.starts_with(&root.path) || root.path.starts_with(&path) {
                return Err(Error::OverlappingRoot(root.path));
            }
        }
        let id = RootId(tx.query_row(
            "INSERT INTO roots (path) VALUES (?1) RETURNING id",
            [path.as_os_str().as_bytes()],
            |row| row.get(0),
        )?);
        tx.commit()?;
        Ok(Root { id, path })
    }

    /// Remove a folder and its entries from the index. Audio files stay on disk.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot perform the deletion.
    pub fn remove_root(&mut self, id: RootId) -> Result<()> {
        self.conn
            .execute("DELETE FROM roots WHERE id = ?1", [id.0])?;
        Ok(())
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
        attach_tags(&tx, &mut entries)?;
        tx.commit()?;
        entries.sort_by_cached_key(|entry| (ranks[&entry.root], path_key(&entry.path), entry.id));
        Ok(entries)
    }

    /// Insert relative paths as unread files, returning their IDs in input order.
    ///
    /// A path already indexed under the root retains its ID and metadata.
    ///
    /// # Errors
    /// Returns an error if the root does not exist or SQLite cannot write the entries.
    pub fn insert_files(&mut self, root: RootId, paths: &[PathBuf]) -> Result<Vec<FileId>> {
        let tx = self.conn.transaction()?;
        let ids = insert_files(&tx, root, paths)?;
        tx.commit()?;
        Ok(ids)
    }

    /// Commit updates in input order as one transaction. Unknown file IDs are ignored.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot write the updates.
    pub fn apply(&mut self, updates: &[Update]) -> Result<()> {
        let tx = self.conn.transaction()?;
        apply(&tx, updates)?;
        tx.commit()?;
        Ok(())
    }

    pub(super) fn tracked(&self, root: RootId) -> Result<HashMap<PathBuf, Tracked>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, path, size, modified_ns, device, inode, state, missing
             FROM files WHERE root = ?1",
        )?;
        let rows = stmt.query_map([root.0], |row| {
            Ok((
                read_path(row, 1)?,
                Tracked {
                    id: FileId(row.get(0)?),
                    stamp: read_stamp(row, 2)?,
                    unread: row.get::<_, i64>(6)? == 0,
                    missing: row.get(7)?,
                },
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(super) fn record_listing(
        &mut self,
        root: RootId,
        paths: &[PathBuf],
        updates: &[Update],
    ) -> Result<Option<Vec<FileId>>> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM roots WHERE id = ?1)",
            [root.0],
            |row| row.get::<_, bool>(0),
        )?;
        if !exists {
            return Ok(None);
        }
        let ids = insert_files(&tx, root, paths)?;
        apply(&tx, updates)?;
        tx.commit()?;
        Ok(Some(ids))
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
    let mut stmt = conn.prepare("SELECT id, path FROM roots")?;
    let mut roots = stmt
        .query_map([], |row| {
            Ok(Root {
                id: RootId(row.get(0)?),
                path: read_path(row, 1)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    roots.sort_by_cached_key(|root| (path_key(&root.path), root.id));
    Ok(roots)
}

fn query_entries(conn: &Connection) -> rusqlite::Result<Vec<Entry>> {
    let mut stmt = conn.prepare(
        "SELECT id, root, path, missing, size, modified_ns, device, inode,
                state, error, format, duration_ms, bitrate_kbps, sample_rate, channels, info_size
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
                fields: Fields::new(),
            })),
            2 => Content::Unreadable(row.get::<_, String>(9)?.into_boxed_str()),
            value => return Err(rusqlite::Error::IntegralValueOutOfRange(8, value)),
        };
        Ok(Entry {
            id: FileId(row.get(0)?),
            root: RootId(row.get(1)?),
            path: read_path(row, 2)?,
            missing: row.get(3)?,
            stamp: read_stamp(row, 4)?,
            content,
        })
    })?
    .collect()
}

fn attach_tags(conn: &Connection, entries: &mut [Entry]) -> rusqlite::Result<()> {
    // Both streams are in rowid order. The tag primary key supplies that order directly.
    let mut entries = entries.iter_mut().peekable();
    let mut stmt =
        conn.prepare("SELECT file, field, value FROM tags ORDER BY file, field, position")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let file = FileId(row.get(0)?);
        while entries.peek().is_some_and(|entry| entry.id < file) {
            entries.next();
        }
        if let Some(entry) = entries.peek_mut()
            && entry.id == file
            && let Content::Readable(info) = &mut entry.content
            && let Some(field) = Field::from_key(row.get_ref(1)?.as_str()?)
        {
            info.fields.entry(field).or_default().push(row.get(2)?);
        }
    }
    Ok(())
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

fn apply(conn: &Connection, updates: &[Update]) -> Result<()> {
    for update in updates {
        match update {
            Update::Read { id, stamp, content } => write_read(conn, *id, *stamp, content)?,
            Update::Missing(id) | Update::Present(id) => {
                conn.prepare_cached("UPDATE files SET missing = ?1 WHERE id = ?2")?
                    .execute(params![matches!(update, Update::Missing(_)), id.0])?;
            }
        }
    }
    Ok(())
}

fn write_read(conn: &Connection, id: FileId, stamp: Stamp, content: &Content) -> Result<()> {
    let (state, error, info) = match content {
        Content::Unread => (0, None, None),
        Content::Readable(info) => (1, None, Some(info.as_ref())),
        Content::Unreadable(error) => (2, Some(error.as_ref()), None),
    };
    let changed = conn
        .prepare_cached(
            "UPDATE files SET missing = 0, size = ?2, modified_ns = ?3, device = ?4, inode = ?5,
                          state = ?6, error = ?7, format = ?8, duration_ms = ?9, bitrate_kbps = ?10,
                          sample_rate = ?11, channels = ?12, info_size = ?13
         WHERE id = ?1",
        )?
        .execute(params![
            id.0,
            encode_u64(stamp.size),
            stamp.modified_ns,
            encode_u64(stamp.device),
            encode_u64(stamp.inode),
            state,
            error,
            info.map(|info| &info.format),
            info.map(|info| encode_u64(info.duration_ms)),
            info.and_then(|info| info.bitrate_kbps),
            info.and_then(|info| info.sample_rate),
            info.and_then(|info| info.channels),
            info.map(|info| encode_u64(info.size)),
        ])?;
    if changed == 0 {
        return Ok(());
    }

    conn.prepare_cached("DELETE FROM tags WHERE file = ?1")?
        .execute([id.0])?;
    if let Some(info) = info {
        let mut insert = conn.prepare_cached(
            "INSERT INTO tags (file, field, position, value) VALUES (?1, ?2, ?3, ?4)",
        )?;
        for (field, values) in &info.fields {
            for (position, value) in (0_i64..).zip(values) {
                insert.execute(params![id.0, field.key(), position, value])?;
            }
        }
    }
    Ok(())
}
