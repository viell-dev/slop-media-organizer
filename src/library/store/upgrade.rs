//! Version 6 moves fields between tags. Change their definitions and the values that the
//! library keeps together, once, before an older build can write the former tags again.

use super::{
    Connection, Custom, Field, Location, kept, query_custom_tags, query_files, query_keys,
    store_keys,
};
use crate::tags::r128_gain;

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
    let custom = custom.settled();
    store_keys(conn, &custom)?;
    gains(conn, &custom)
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
            key.usage = crate::tags::Use::Read;
        }
    }
    let mut keys: Vec<_> = custom.keys(Field::ArtistSplit).cloned().collect();
    keys.retain(|key| !bars.iter().any(|other| other.same(key)));
    keys.extend(bars);
    custom.choose(Field::ArtistSplit, Some(keys));
}

fn gains(conn: &Connection, custom: &Custom) -> rusqlite::Result<()> {
    let entries = query_files(conn, true)?;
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
            let moved = values.remove(&entry.id);
            let previous = entry.kept.get(field);
            if previous.is_none() && moved.is_none() {
                continue;
            }
            let mut value = previous.cloned().unwrap_or_default();
            if let Some(moved) = moved {
                value.values.extend(moved.values);
                if previous.is_none() {
                    value.in_file = moved.in_file;
                }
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
