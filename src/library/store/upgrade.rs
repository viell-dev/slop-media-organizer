//! Version 6 moves fields between tags. Change their definitions and the values that the
//! library keeps together, once, before an older build can write the former tags again.

use super::{
    Connection, Custom, Field, Location, kept, query_custom_tags, query_files, query_keys,
    store_keys,
};
use crate::tags::{Use, r128_gain};

const GAINS: [(&str, Field, &str); 2] = [
    (
        "r128-track-gain",
        Field::ReplayGainTrackGain,
        "R128_TRACK_GAIN",
    ),
    (
        "r128-album-gain",
        Field::ReplayGainAlbumGain,
        "R128_ALBUM_GAIN",
    ),
];

pub(super) fn stored_values(conn: &Connection) -> rusqlite::Result<()> {
    let mut custom = query_custom_tags(conn)?;
    let mut chosen = query_keys(conn)?;
    for (old, field, name) in GAINS {
        if let Some(extra) = chosen.remove(old) {
            let mut keys: Vec<_> = custom
                .keys(field)
                .filter(|key| !(key.location == Location::Vorbis && key.name == name))
                .cloned()
                .collect();
            for key in extra {
                if !keys.iter().any(|known| known.same(&key)) {
                    keys.push(key);
                }
            }
            custom.choose(field, Some(keys));
            conn.execute("DELETE FROM tag_fields WHERE tag = ?1", [old])?;
        }
    }
    move_splits(&mut custom);
    // Older versions could write arbitrary text here. There is no unique inverse
    // for a release type such as compilation.
    if let Some(keys) = custom.chosen(Field::ReleaseType) {
        let mut keys = keys.to_vec();
        for key in &mut keys {
            if key.usage.writes() && crate::tags::release_key(key.location, &key.name) {
                key.usage = Use::Read;
            }
        }
        custom.choose(Field::ReleaseType, Some(keys));
    }
    let custom = custom.settled();
    store_keys(conn, &custom)?;
    migrate_values(conn, &custom)
}

/// The former names list may have choices for the fields that actually hold splits.
fn move_splits(custom: &mut Custom) {
    let Some(names) = custom.chosen(Field::ArtistNames) else {
        return;
    };
    let (mut bars, names): (Vec<_>, Vec<_>) = names.iter().cloned().partition(crate::tags::barred);
    if bars.is_empty() {
        return;
    }
    custom.choose(Field::ArtistNames, Some(names));
    for key in &mut bars {
        if key.usage.writes() {
            key.usage = Use::Read;
        }
    }
    let mut keys: Vec<_> = custom.keys(Field::ArtistSplit).cloned().collect();
    keys.retain(|key| !bars.iter().any(|other| other.same(key)));
    keys.extend(bars);
    custom.choose(Field::ArtistSplit, Some(keys));
}

fn migrate_values(conn: &Connection, custom: &Custom) -> rusqlite::Result<()> {
    let mut entries = query_files(conn, true)?;
    let previous = custom.before_conversions();
    for entry in &mut entries {
        if let Some(info) = entry.content.info() {
            let changes = entry
                .kept
                .follow(info.in_file(&previous), info.in_file(custom));
            for (field, value) in changes {
                kept::set(conn, entry.id, field, value.as_ref())?;
            }
        }
    }
    for (old, field, _) in GAINS {
        let mut stmt = conn.prepare(
            "SELECT file, in_file, value FROM kept WHERE field = ?1 ORDER BY file, in_file, position"
        )?;
        let mut rows = stmt.query([old])?;
        let mut values = std::collections::BTreeMap::new();
        while let Some(row) = rows.next()? {
            let file = super::FileId(row.get(0)?);
            let kept = values
                .entry(file)
                .or_insert_with(crate::tags::KeptValue::default);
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
                    .map(std::borrow::Cow::into_owned)
                    .collect();
            }
            kept::set(conn, entry.id, field, Some(&value))?;
        }
        conn.execute("DELETE FROM kept WHERE field = ?1", [old])?;
    }
    Ok(())
}
