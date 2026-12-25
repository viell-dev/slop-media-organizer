//! The table of the values that only the library has.

use std::collections::{BTreeMap, HashSet};

use rusqlite::{Connection, Row, params};

use crate::{
    library::{Entry, FileId, RootId},
    tags::{Custom, Field, Kept, KeptChanges, KeptValue, iso_date},
};

/// The values of a field that its file cannot hold, and those that the file had in place of them.
/// Some builds with version 3 of the schema have added the table.
pub(super) const TABLE: &str = "
    CREATE TABLE IF NOT EXISTS kept (
        file INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
        field TEXT NOT NULL,
        in_file INTEGER NOT NULL CHECK (in_file IN (0, 1)),
        position INTEGER NOT NULL,
        value TEXT NOT NULL,
        PRIMARY KEY (file, field, in_file, position)
    ) WITHOUT ROWID;
";

/// Add a row with the columns `field`, `in_file` and `value` to the values of a file.
fn add(values: &mut BTreeMap<Field, KeptValue>, row: &Row<'_>) -> rusqlite::Result<()> {
    // A later build can have fields that this one does not know.
    if let Some(field) = Field::from_key(row.get_ref(0)?.as_str()?) {
        let kept = values.entry(field).or_default();
        let values = if row.get(1)? {
            &mut kept.in_file
        } else {
            &mut kept.values
        };
        values.push(row.get(2)?);
    }
    Ok(())
}

/// What the library has for a file.
pub(super) fn of(conn: &Connection, file: FileId) -> rusqlite::Result<Kept> {
    let mut stmt = conn.prepare_cached(
        "SELECT field, in_file, value FROM kept WHERE file = ?1 ORDER BY field, in_file, position",
    )?;
    let mut rows = stmt.query([file.0])?;
    let mut values = BTreeMap::new();
    while let Some(row) = rows.next()? {
        add(&mut values, row)?;
    }
    Ok(values.into_iter().collect())
}

/// What the library has for every file, in order of the files.
pub(super) fn all(conn: &Connection) -> rusqlite::Result<Vec<(FileId, Kept)>> {
    let mut stmt = conn.prepare(
        "SELECT field, in_file, value, file FROM kept ORDER BY file, field, in_file, position",
    )?;
    let mut rows = stmt.query([])?;
    let mut files: Vec<(FileId, BTreeMap<_, _>)> = Vec::new();
    while let Some(row) = rows.next()? {
        let file = FileId(row.get(3)?);
        if files.last().is_none_or(|(last, _)| *last != file) {
            files.push((file, BTreeMap::new()));
        }
        if let Some((_, values)) = files.last_mut() {
            add(values, row)?;
        }
    }
    let kept = |values: BTreeMap<_, _>| values.into_iter().collect();
    let files = files.into_iter();
    Ok(files.map(|(file, values)| (file, kept(values))).collect())
}

/// What the library has for a tag by its stored name, which can be one of an earlier build.
pub(super) fn of_tag(
    conn: &Connection,
    tag: &str,
) -> rusqlite::Result<BTreeMap<FileId, KeptValue>> {
    let mut stmt = conn.prepare(
        "SELECT file, in_file, value FROM kept WHERE field = ?1 ORDER BY file, in_file, position",
    )?;
    let mut rows = stmt.query([tag])?;
    let mut files = BTreeMap::<_, KeptValue>::new();
    while let Some(row) = rows.next()? {
        let kept = files.entry(FileId(row.get(0)?)).or_default();
        let values = if row.get(1)? {
            &mut kept.in_file
        } else {
            &mut kept.values
        };
        values.push(row.get(2)?);
    }
    Ok(files)
}

/// The files for which the library has values.
pub(super) fn files(conn: &Connection) -> rusqlite::Result<HashSet<FileId>> {
    let mut stmt = conn.prepare("SELECT DISTINCT file FROM kept")?;
    let files = stmt.query_map([], |row| Ok(FileId(row.get(0)?)))?;
    files.collect()
}

/// The number of files for which the library has values of a field.
pub(super) fn count(conn: &Connection, field: Field) -> rusqlite::Result<u32> {
    let count = "SELECT COUNT(DISTINCT file) FROM kept WHERE field = ?1";
    conn.query_row(count, [field.key()], |row| row.get(0))
}

/// The files in a library folder for which the library has values.
pub(super) fn files_in(conn: &Connection, root: RootId) -> rusqlite::Result<Vec<FileId>> {
    let mut stmt = conn.prepare(
        "SELECT id FROM files
         WHERE root = ?1 AND EXISTS(SELECT 1 FROM kept WHERE file = files.id) ORDER BY id",
    )?;
    let files = stmt.query_map([root.0], |row| Ok(FileId(row.get(0)?)))?;
    files.collect()
}

/// Keep library overrides when the same file supplies different values under new mappings.
/// The R128 upgrade also needs the updated entries to merge the former gain tags.
pub(super) fn remap(conn: &Connection, from: &Custom, to: &Custom) -> rusqlite::Result<Vec<Entry>> {
    let mut entries = super::query_files(conn, true)?;
    for entry in &mut entries {
        if let Some(info) = entry.content.info() {
            let changes = entry.kept.follow(info.in_file(from), info.in_file(to));
            apply(conn, entry.id, &changes)?;
        }
    }
    Ok(entries)
}

pub(super) fn apply(
    conn: &Connection,
    file: FileId,
    changes: &KeptChanges,
) -> rusqlite::Result<()> {
    for (&field, value) in changes {
        set(conn, file, field, value.as_ref())?;
    }
    Ok(())
}

/// Keep other values for a field of a file that the index has, or none.
pub(super) fn set(
    conn: &Connection,
    file: FileId,
    field: Field,
    value: Option<&KeptValue>,
) -> rusqlite::Result<()> {
    let key = field.key();
    conn.prepare_cached("DELETE FROM kept WHERE file = ?1 AND field = ?2")?
        .execute(params![file.0, key])?;
    let Some(KeptValue { values, in_file }) = value else {
        return Ok(());
    };
    let mut insert = conn.prepare_cached(
        "INSERT INTO kept (file, field, in_file, position, value) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for (in_file, values) in [(false, values), (true, in_file)] {
        for (position, value) in (0_i64..).zip(values) {
            insert.execute(params![file.0, key, in_file, position, value])?;
        }
    }
    Ok(())
}

/// Write the dates that files had with hyphens, as the app reads them since version 7. Otherwise they
/// would look like a change by another program.
pub(super) fn hyphenate_dates(conn: &Connection) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare(
        "SELECT file, field, position, value FROM kept WHERE in_file = 1
         AND field IN ('date', 'release-date', 'original-date', 'recording-date')",
    )?;
    let dates = stmt.query_map([], |row| {
        let (file, field, position) = (row.get(0)?, row.get(1)?, row.get(2)?);
        Ok((file, field, position, row.get(3)?))
    })?;
    let dates: Vec<(i64, String, i64, String)> = dates.collect::<Result<_, _>>()?;
    let update = "UPDATE kept SET value = ?4
                  WHERE in_file = 1 AND file = ?1 AND field = ?2 AND position = ?3";
    for (file, field, position, date) in dates {
        conn.execute(update, params![file, field, position, iso_date(&date)])?;
    }
    Ok(())
}

/// Forget the values of a field of every file.
pub(super) fn forget(conn: &Connection, field: Field) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM kept WHERE field = ?1", [field.key()])?;
    Ok(())
}
