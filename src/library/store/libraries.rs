//! A library owns its folders. Moving a folder leaves its files and their values in place.

use std::collections::HashSet;

use rusqlite::{Connection, TransactionBehavior, params};

use super::{Error, Store, kept};
use crate::library::{FileId, Library, LibraryId, Result, RootId};

fn libraries(conn: &Connection) -> Result<Vec<Library>> {
    let mut stmt = conn.prepare("SELECT id, name FROM libraries ORDER BY id")?;
    let rows = stmt.query_map([], |row| {
        Ok(Library {
            id: LibraryId(row.get(0)?),
            name: row.get(1)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

impl Library {
    /// Whether a new library or the one being renamed can take this name.
    #[must_use]
    pub fn can_name(libraries: &[Self], rename: Option<LibraryId>, name: &str) -> bool {
        let name = name.trim().to_lowercase();
        !name.is_empty()
            && !libraries
                .iter()
                .any(|other| Some(other.id) != rename && other.name.to_lowercase() == name)
    }
}

impl Store {
    /// List the libraries in the order they were created. An index starts with My Library.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot read the libraries.
    pub fn libraries(&self) -> Result<Vec<Library>> {
        libraries(&self.conn)
    }

    /// Create an empty library, or rename the given one.
    ///
    /// # Errors
    /// Returns an error for an empty or duplicate name, a missing library or a database error.
    pub fn name_library(&mut self, rename: Option<LibraryId>, name: &str) -> Result<Library> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !Library::can_name(&libraries(&tx)?, rename, name) {
            return Err(Error::InvalidName);
        }
        let name = name.trim();
        let id = if let Some(id) = rename {
            if tx.execute(
                "UPDATE libraries SET name = ?1 WHERE id = ?2",
                params![name, id.0],
            )? == 0
            {
                return Err(Error::UnknownLibrary);
            }
            id
        } else {
            LibraryId(tx.query_row(
                "INSERT INTO libraries (name) VALUES (?1) RETURNING id",
                [name],
                |row| row.get(0),
            )?)
        };
        tx.commit()?;
        Ok(Library {
            id,
            name: name.to_owned(),
        })
    }

    /// Change just the library of a folder, even when its drive is disconnected.
    ///
    /// # Errors
    /// Returns an error if the folder or destination has gone or SQLite cannot write the change.
    pub fn move_root(&mut self, root: RootId, to: LibraryId) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE roots SET library = ?1 WHERE id = ?2",
            params![to.0, root.0],
        )?;
        if changed == 0 {
            return Err(Error::FoldersChanged);
        }
        Ok(())
    }

    /// Forget a library and the folders the user agreed to remove from it. Return false if more
    /// files now have values only in the library than the user saw in the sorted list of losses.
    ///
    /// # Errors
    /// Returns an error if this is the first library, its folders have changed, it has gone or
    /// SQLite cannot make the change.
    pub fn remove_library(
        &mut self,
        id: LibraryId,
        roots: &HashSet<RootId>,
        lost: &[FileId],
    ) -> Result<bool> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let known = libraries(&tx)?;
        match known.iter().position(|library| library.id == id) {
            None => return Err(Error::UnknownLibrary),
            Some(0) => return Err(Error::FirstLibrary),
            Some(_) => {}
        }
        let actual = tx
            .prepare("SELECT id FROM roots WHERE library = ?1")?
            .query_map([id.0], |row| Ok(RootId(row.get(0)?)))?
            .collect::<rusqlite::Result<HashSet<_>>>()?;
        if &actual != roots {
            return Err(Error::FoldersChanged);
        }
        for &root in roots {
            if kept::files_in(&tx, root)?
                .iter()
                .any(|file| lost.binary_search(file).is_err())
            {
                return Ok(false);
            }
        }
        tx.execute("DELETE FROM libraries WHERE id = ?1", [id.0])?;
        tx.commit()?;
        Ok(true)
    }
}
