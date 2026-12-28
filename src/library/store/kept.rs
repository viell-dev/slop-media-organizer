//! The values that only the library has for files and for individual songs in them.

use std::{
    collections::{BTreeMap, HashSet},
    time::Duration,
};

use rusqlite::{Connection, Row, params, params_from_iter};

use super::{decode_u64, encode_u64};
use crate::{
    library::{Entry, FileId, RootId},
    player::Part,
    subtracks::KeptSong,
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
        if let Some(value) = row.get::<_, Option<String>>(2)? {
            values.push(value);
        }
    }
    Ok(())
}

/// What the library has for a file.
pub(super) fn of(conn: &Connection, file: FileId) -> rusqlite::Result<Kept> {
    Ok(read(conn, Some(file))?
        .pop()
        .map_or_else(Kept::default, |(_, kept)| kept))
}

/// What the library has for every file, in order of the files.
pub(super) fn all(conn: &Connection) -> rusqlite::Result<Vec<(FileId, Kept)>> {
    read(conn, None)
}

/// One query sees the file and its songs together, also while another connection saves.
/// The rows for the file itself come first. Song IDs are unique across files.
fn read(conn: &Connection, file: Option<FileId>) -> rusqlite::Result<Vec<(FileId, Kept)>> {
    let only = if file.is_some() {
        "WHERE file = ?1"
    } else {
        ""
    };
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT field, in_file, value, file, song, start_ns, end_ns, title
         FROM kept_values {only} ORDER BY file, song, field, in_file, position"
    ))?;
    let mut rows = stmt.query(params_from_iter(file.map(|id| id.0)))?;
    let mut files = Vec::new();
    let mut next = rows.next()?;
    while let Some(first) = next {
        let file = first.get::<_, i64>(3)?;
        let mut fields = BTreeMap::new();
        let mut songs = Vec::new();
        while let Some(row) = next {
            if row.get::<_, i64>(3)? != file {
                break;
            }
            let Some(song) = row.get::<_, Option<i64>>(4)? else {
                add(&mut fields, row)?;
                next = rows.next()?;
                continue;
            };
            let time = |ns| Duration::from_nanos(decode_u64(ns));
            let part = Part {
                start: time(row.get(5)?),
                end: row.get::<_, Option<i64>>(6)?.map(time),
            };
            let title = row.get(7)?;
            let mut values = BTreeMap::new();
            while let Some(value) = next {
                if value.get::<_, Option<i64>>(4)? != Some(song) {
                    break;
                }
                add(&mut values, value)?;
                next = rows.next()?;
            }
            songs.push(KeptSong {
                part,
                title,
                kept: values.into_iter().collect(),
            });
        }
        let mut kept: Kept = fields.into_iter().collect();
        kept.set_songs(songs);
        files.push((FileId(file), kept));
    }
    Ok(files)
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
    let mut stmt = conn.prepare("SELECT DISTINCT file FROM kept_values")?;
    let files = stmt.query_map([], |row| Ok(FileId(row.get(0)?)))?;
    files.collect()
}

/// The number of files for which the library has values of a field.
pub(super) fn count(conn: &Connection, field: Field) -> rusqlite::Result<u32> {
    let count = "SELECT COUNT(DISTINCT file) FROM kept_values WHERE field = ?1";
    conn.query_row(count, [field.key()], |row| row.get(0))
}

/// The files in a library folder for which the library has values.
pub(super) fn files_in(conn: &Connection, root: RootId) -> rusqlite::Result<Vec<FileId>> {
    // Probe the two indexes for this folder. A correlated lookup on the union makes
    // SQLite build a temporary index over the values of every folder.
    let mut stmt = conn.prepare(
        "SELECT id FROM files
         WHERE root = ?1 AND (EXISTS(SELECT 1 FROM kept WHERE file = files.id)
                           OR EXISTS(SELECT 1 FROM subtracks WHERE file = files.id))
         ORDER BY id",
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
    let Some(value) = value else {
        return Ok(());
    };
    let mut insert = conn.prepare_cached(
        "INSERT INTO kept (file, field, in_file, position, value) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    insert_values(&mut insert, file.0, &key, value)
}

fn insert_values(
    insert: &mut rusqlite::Statement<'_>,
    id: i64,
    key: &str,
    KeptValue { values, in_file }: &KeptValue,
) -> rusqlite::Result<()> {
    for (in_file, values) in [(false, values), (true, in_file)] {
        for (position, value) in (0_i64..).zip(values) {
            insert.execute(params![id, key, in_file, position, value])?;
        }
    }
    Ok(())
}

/// Replace all the songs with values, including those for which the file has no match now.
/// The caller holds the write lock for the check and both parts of the replacement.
pub(super) fn set_songs(
    conn: &Connection,
    file: FileId,
    songs: &[KeptSong],
) -> rusqlite::Result<()> {
    let nanos = |time: Duration| {
        u64::try_from(time.as_nanos())
            .map(encode_u64)
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))
    };
    conn.prepare_cached("DELETE FROM subtracks WHERE file = ?1")?
        .execute([file.0])?;
    let mut track = conn.prepare_cached(
        "INSERT INTO subtracks (file, start_ns, end_ns, title) VALUES (?1, ?2, ?3, ?4)",
    )?;
    let mut insert = conn.prepare_cached(
        "INSERT INTO subtrack_kept (subtrack, field, in_file, position, value)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for song in songs.iter().filter(|song| !song.kept.is_empty()) {
        let start = nanos(song.part.start)?;
        let end = song.part.end.map(nanos).transpose()?;
        let id = track.insert(params![file.0, start, end, song.title])?;
        for (field, value) in song.kept.iter() {
            let key = field.key();
            if value.values.is_empty() && value.in_file.is_empty() {
                insert.execute(params![id, key, false, 0, rusqlite::types::Null])?;
            } else {
                insert_values(&mut insert, id, &key, value)?;
            }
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
    conn.execute("DELETE FROM subtrack_kept WHERE field = ?1", [field.key()])?;
    conn.execute(
        "DELETE FROM subtracks
         WHERE NOT EXISTS(SELECT 1 FROM subtrack_kept WHERE subtrack = subtracks.id)",
        [],
    )?;
    Ok(())
}
