//! A library owns its folders. Moving a folder leaves its files and their values in place.

use std::{collections::HashSet, sync::LazyLock};

use rusqlite::{Connection, TransactionBehavior, params};

use super::{Error, Store, kept};
use crate::{
    library::{FileId, Library, LibraryId, Result, RootId},
    tr_mark, translation,
};

/// What the index has for the first library until the user gives it a name.
const UNNAMED: &str = tr_mark!("My Library");

fn libraries(conn: &Connection) -> Result<Vec<Library>> {
    let mut stmt = conn.prepare("SELECT id, name FROM libraries ORDER BY id")?;
    let rows = stmt.query_map([], |row| {
        Ok(Library {
            id: LibraryId(row.get(0)?),
            name: row.get(1)?,
        })
    })?;
    let mut libraries: Vec<_> = rows.collect::<rusqlite::Result<_>>()?;
    if let Some(first) = libraries.first_mut()
        && first.name == UNNAMED
    {
        Library::first_name().clone_into(&mut first.name);
    }
    Ok(libraries)
}

impl Library {
    /// What the first library is called in the language of the app until it gets another name.
    #[must_use]
    pub fn first_name() -> &'static str {
        translation::find(UNNAMED)
    }

    /// Whether this is the first library, which does not need a name from the user.
    #[must_use]
    pub fn is_first(libraries: &[Self], id: LibraryId) -> bool {
        libraries.first().is_some_and(|first| first.id == id)
    }

    /// Whether a name that was typed for the first library gives it back the one it had. An empty
    /// one does, and so does the one that it has in any language.
    fn is_unnamed(libraries: &[Self], rename: Option<LibraryId>, name: &str) -> bool {
        static NAMES: LazyLock<Vec<String>> = LazyLock::new(|| translation::everywhere(UNNAMED));
        rename.is_some_and(|id| Self::is_first(libraries, id))
            && (name.is_empty() || NAMES.iter().any(|known| known == name))
    }

    /// Whether a new library or the one being renamed can take this name. The first one can go
    /// without.
    #[must_use]
    pub fn can_name(libraries: &[Self], rename: Option<LibraryId>, name: &str) -> bool {
        let mut name = name.trim();
        if Self::is_unnamed(libraries, rename, name) {
            name = Self::first_name();
        }
        let name = name.to_lowercase();
        !name.is_empty()
            && !libraries
                .iter()
                .any(|other| Some(other.id) != rename && other.name.to_lowercase() == name)
    }
}

impl Store {
    /// List the libraries in the order they were created. An index starts with one.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot read the libraries.
    pub fn libraries(&self) -> Result<Vec<Library>> {
        libraries(&self.conn)
    }

    /// Create an empty library, or rename the given one. Without a name, the first one goes by
    /// [`Library::first_name`] again.
    ///
    /// # Errors
    /// Returns an error for a duplicate name or one that is needed, a missing library or a database
    /// error.
    pub fn name_library(&mut self, rename: Option<LibraryId>, name: &str) -> Result<Library> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let known = libraries(&tx)?;
        if !Library::can_name(&known, rename, name) {
            return Err(Error::InvalidName);
        }
        let name = name.trim();
        let (name, shown) = if Library::is_unnamed(&known, rename, name) {
            (UNNAMED, Library::first_name())
        } else {
            (name, name)
        };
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
            name: shown.to_owned(),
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
