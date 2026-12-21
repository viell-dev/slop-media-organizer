//! Version 6 moves fields between tags. Change their definitions and the values that the
//! library keeps together, once, before an older build can write the former tags again.

use std::{borrow::Cow, collections::BTreeMap};

use rusqlite::{Connection, Result};

use super::{
    Custom, Field, FileId, Info, Stamp, attach_items, kept, query_custom_tags, query_entries,
    query_files, query_keys, store_keys, store_order, store_visibility,
};
use crate::tags::{KeptValue, NativeKey, Use, barred, r128_gain, release_key};

const GAINS: [(&str, Field); 2] = [
    ("r128-track-gain", Field::ReplayGainTrackGain),
    ("r128-album-gain", Field::ReplayGainAlbumGain),
];

/// Gather groups in the saved order and keep the tags already shown or searched.
pub(super) fn tag_settings(conn: &Connection, in_use: Vec<Field>) -> Result<()> {
    let mut custom = query_custom_tags(conn)?;
    for field in in_use {
        custom.set_hidden(field, false);
    }
    store_order(conn, &custom)?;
    store_visibility(conn, &custom)
}

pub(super) fn stored_values(conn: &Connection) -> Result<()> {
    // A previous index only recorded the presence of binary items. Refresh every file
    // once, keeping the IDs and stamps that identify moved files and playlist entries.
    conn.execute("UPDATE files SET outdated = 1", [])?;
    conn.execute(
        "UPDATE items SET value = CAST('Binary data' AS BLOB) WHERE value = '(data)'",
        [],
    )?;
    let mut custom = query_custom_tags(conn)?;
    let previous = custom.before_conversions();
    let mut chosen = query_keys(conn)?;
    for (old, field) in GAINS {
        if let Some(extra) = chosen.remove(old) {
            move_keys(&mut custom, field, extra);
            conn.execute("DELETE FROM tag_fields WHERE tag = ?1", [old])?;
        }
    }
    move_splits(&mut custom);
    move_owners(&mut custom);
    // Version 5 included Ignore by default in every chosen list. Writing is no longer
    // possible either, as several numbers can mean compilation.
    if let Some(keys) = custom.chosen(Field::ReleaseType) {
        let mut keys = keys.to_vec();
        for key in &mut keys {
            if (key.usage == Use::Ignore || key.usage.writes())
                && release_key(key.location, &key.name)
            {
                key.usage = Use::Read;
            }
        }
        custom.choose(Field::ReleaseType, Some(keys));
    }
    for field in [
        Field::ReplayGainTrackGain,
        Field::ReplayGainAlbumGain,
        Field::ArtistSplit,
        Field::ReleaseStatus,
        Field::Medium,
    ] {
        custom.add_converted_keys(field);
    }
    let custom = custom.settled();
    store_keys(conn, &custom)?;
    migrate_values(conn, &previous, &custom)
}

/// An explicit choice for a whole frame still covers the new built-in owners. With
/// the defaults the named owners start as read only, independently of the rest.
fn move_owners(custom: &mut Custom) {
    for field in [Field::RelativeVolume, Field::MbRecordingId] {
        let mut keys: Vec<_> = custom.keys(field).cloned().collect();
        let defaults = Custom::default();
        for key in defaults.keys(field) {
            let Some(family) = key.family() else { continue };
            let previous = custom
                .fields()
                .filter_map(|other| custom.chosen(other))
                .flatten()
                .find(|other| other.catch_all() && other.name == family);
            let mut named = key.clone();
            if let Some(previous) = previous {
                named.usage = previous.usage;
            }
            if let Some(current) = keys.iter_mut().find(|k| k.same(key)) {
                current.usage = named.usage;
            } else if custom.other_owner(field, key.location, &key.name).is_none() {
                keys.push(named);
            }
        }
        if !custom.keys(field).eq(&keys) {
            custom.choose(field, Some(keys));
        }
    }
}

/// The former names list may have choices for the fields that actually hold splits.
fn move_splits(custom: &mut Custom) {
    let Some(names) = custom.chosen(Field::ArtistNames) else {
        return;
    };
    let (mut bars, names): (Vec<_>, Vec<_>) = names.iter().cloned().partition(barred);
    if bars.is_empty() {
        return;
    }
    custom.choose(Field::ArtistNames, Some(names));
    for key in &mut bars {
        if key.usage.writes() {
            key.usage = Use::Read;
        }
    }
    move_keys(custom, Field::ArtistSplit, bars);
}

fn move_keys(custom: &mut Custom, field: Field, moved: Vec<NativeKey>) {
    let mut keys: Vec<_> = custom.keys(field).cloned().collect();
    keys.retain(|key| !moved.iter().any(|other| other.same(key)));
    keys.extend(moved);
    custom.choose(field, Some(keys));
}

fn migrate_values(conn: &Connection, previous: &Custom, custom: &Custom) -> Result<()> {
    let mut entries = query_files(conn, true)?;
    for entry in &mut entries {
        if let Some(info) = entry.content.info() {
            let changes = entry
                .kept
                .follow(info.in_file(previous), info.in_file(custom));
            for (field, value) in changes {
                kept::set(conn, entry.id, field, value.as_ref())?;
            }
        }
    }
    for (old, field) in GAINS {
        let mut stmt = conn.prepare(
            "SELECT file, in_file, value FROM kept WHERE field = ?1 ORDER BY file, in_file, position"
        )?;
        let mut rows = stmt.query([old])?;
        let mut values = BTreeMap::<_, KeptValue>::new();
        while let Some(row) = rows.next()? {
            let file = FileId(row.get(0)?);
            let kept = values.entry(file).or_default();
            let text: String = row.get(2)?;
            let text = r128_gain(&text).unwrap_or(text);
            if row.get(1)? {
                kept.in_file.push(text);
            } else {
                kept.values.push(text);
            }
        }
        for entry in &entries {
            let Some(mut value) = values.remove(&entry.id) else {
                continue;
            };
            if let Some(previous) = entry.kept.get(field) {
                value.values.splice(..0, previous.values.iter().cloned());
                value.in_file.clone_from(&previous.in_file);
            }
            // The first field can now be another one. Remember what the index already saw,
            // so that only a later change in the file displaces the library value.
            if let Some(info) = entry.content.info() {
                value.in_file = info
                    .in_file(custom)
                    .values(field)
                    .into_iter()
                    .map(Cow::into_owned)
                    .collect();
            }
            kept::set(conn, entry.id, field, Some(&value))?;
        }
        conn.execute("DELETE FROM kept WHERE field = ?1", [old])?;
    }
    Ok(())
}

/// An unchanged file can supply a value for the first time after an upgrade. Follow
/// that change just as for a change of mapping, preserving any library override.
pub(super) fn follow_read(
    conn: &Connection,
    file: FileId,
    stamp: Stamp,
    info: &Info,
) -> Result<()> {
    let mut pending = conn.prepare_cached(
        "SELECT 1 FROM files WHERE id = ?1 AND outdated
         AND EXISTS (SELECT 1 FROM kept WHERE file = ?1)",
    )?;
    if !pending.exists([file.0])? {
        return Ok(());
    }
    let mut entries = query_entries(conn, &format!("WHERE id = {}", file.0))?;
    if entries[0].stamp != Some(stamp) {
        return Ok(());
    }
    attach_items(conn, &mut entries, &format!("WHERE file = {}", file.0))?;
    if let Some(old) = entries[0].content.info() {
        let custom = query_custom_tags(conn)?;
        let changes = kept::of(conn, file)?.follow(old.in_file(&custom), info.in_file(&custom));
        for (field, value) in changes {
            kept::set(conn, file, field, value.as_ref())?;
        }
    }
    Ok(())
}
