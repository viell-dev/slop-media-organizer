//! Versions 6 and 7 move fields between tags. Change their definitions and the values that the
//! library keeps together, once, before an older build can write the former tags again. Version 8
//! has which fields the user left to the app. Version 18 has the musicians in an ID3 tag as a list,
//! which is a field of **Performer**.

use std::borrow::Cow;

use rusqlite::{Connection, OptionalExtension, Result};

use super::{Custom, Field, FileId, Info, Stamp, attach_items, definitions, kept, query_entries};
use crate::tags::{NativeKey, Use, barred, r128_gain, release_key, stars};

const GAINS: [(&str, Field); 2] = [
    ("r128-track-gain", Field::ReplayGainTrackGain),
    ("r128-album-gain", Field::ReplayGainAlbumGain),
];

/// The definitions as the versions before 8 had them.
fn query(conn: &Connection) -> Result<Custom> {
    Ok(definitions::query(conn)?.with_shared_uses())
}

/// Gather groups in the saved order and keep the tags already shown or searched.
pub(super) fn tag_settings(conn: &Connection, in_use: Vec<Field>) -> Result<()> {
    let mut custom = query(conn)?;
    for field in in_use {
        custom.set_hidden(field, false);
    }
    definitions::store_order(conn, &custom)?;
    definitions::store_visibility(conn, &custom)
}

pub(super) fn stored_values(conn: &Connection) -> Result<()> {
    let mut custom = query(conn)?;
    let previous = custom.before_conversions();
    let mut chosen = definitions::query_keys(conn)?;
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
    definitions::store_keys(conn, &custom)?;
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

/// The tag that the release date takes in with version 7. Files mostly have the release date there.
const DATE: &str = "date";

/// Put the release date where the date was in the order. It is hidden if both were.
pub(super) fn date_settings(conn: &Connection) -> Result<()> {
    let release = Field::ReleaseDate.key();
    let mut ordered = conn.prepare("SELECT 1 FROM tag_order WHERE tag = ?1")?;
    if ordered.exists([DATE])? {
        conn.execute("DELETE FROM tag_order WHERE tag = ?1", [&release])?;
        let rename = "UPDATE tag_order SET tag = ?1 WHERE tag = ?2";
        conn.execute(rename, [release.as_ref(), DATE])?;
    }
    let changes = "SELECT value FROM options WHERE name = 'tag-visibility'";
    let changes: Option<String> = conn.query_row(changes, [], |row| row.get(0)).optional()?;
    if let Some(changes) = changes {
        let (dates, mut changes): (Vec<_>, Vec<_>) = changes
            .split(',')
            .partition(|key| [DATE, release.as_ref()].contains(key));
        if dates.len() == 2 {
            changes.push(&release);
        }
        let store = "UPDATE options SET value = ?1 WHERE name = 'tag-visibility'";
        conn.execute(store, [changes.join(",")])?;
    }
    Ok(())
}

/// Give the release date the fields of the date, behind its own, and what the library kept for it.
pub(super) fn release_dates(conn: &Connection) -> Result<()> {
    let custom = query(conn)?;
    let mut chosen = definitions::query_keys(conn)?;
    let chosen = [&Field::ReleaseDate.key(), DATE].map(|tag| chosen.remove(tag));
    let any = chosen.iter().any(Option::is_some);
    let (release, date): (Vec<_>, Vec<_>) = Custom::default()
        .keys(Field::ReleaseDate)
        .filter(|key| {
            let owner = custom.other_owner(Field::ReleaseDate, key.location, &key.name);
            // The tag did not have this field yet.
            owner.is_none() && !key.name.to_uppercase().ends_with("RELEASE DATE")
        })
        .cloned()
        .partition(|key| key.name == "TDRL" || key.name.to_uppercase().contains("RELEASE"));
    let [own, former] = chosen;
    let release = own.unwrap_or(release);
    let date = former.unwrap_or(date);
    let with = |keys: &[NativeKey]| {
        let mut custom = custom.clone();
        custom.choose(Field::ReleaseDate, Some(keys.to_vec()));
        custom
    };
    let (release_alone, date_alone) = (with(&release), with(&date));
    let mut both = custom.clone();
    let keys = any.then(|| {
        let mut keys = release.clone();
        keys.extend(
            date.into_iter()
                .filter(|key| !release.iter().any(|own| own.same(key))),
        );
        keys
    });
    both.choose(Field::ReleaseDate, keys);
    let mut dates = kept::of_tag(conn, DATE)?;
    conn.execute("DELETE FROM tag_fields WHERE tag = ?1", [DATE])?;
    definitions::store_keys(conn, &both)?;

    if kept::count(conn, Field::ReleaseDate)? == 0 && dates.is_empty() {
        return Ok(());
    }
    let entries = kept::remap(conn, &release_alone, &both)?;
    for entry in entries {
        let Some(value) = dates.remove(&entry.id) else {
            continue;
        };
        // It goes if another value counts now, as it does if another program changes the file. One
        // that has only lost its date does not count.
        let counts = entry.content.info().is_none_or(|info| {
            let before = info.in_file(&date_alone).values(Field::ReleaseDate);
            let after = info.in_file(&both).values(Field::ReleaseDate);
            before == after && (before.is_empty() || value.in_file == before)
        });
        if counts && entry.kept.get(Field::ReleaseDate).is_none() {
            kept::set(conn, entry.id, Field::ReleaseDate, Some(&value))?;
        }
    }
    conn.execute("DELETE FROM kept WHERE field = ?1", [DATE])?;
    Ok(())
}

/// Ratings are stars since version 7, whatever scale a file has. Before, the library had them as the
/// text of a field. What the files have in place of them is read again.
pub(super) fn ratings(conn: &Connection) -> Result<()> {
    if kept::count(conn, Field::Rating)? == 0 {
        return Ok(());
    }
    let custom = query(conn)?;
    let previous = custom.before_stars();
    for entry in super::query_files(conn, true)? {
        let Some(mut value) = entry.kept.get(Field::Rating).cloned() else {
            continue;
        };
        if let Some(info) = entry.content.info() {
            // It goes if another program has given the file another one, as it does not count then.
            let before = info.in_file(&previous).values(Field::Rating);
            if entry.kept.values(Field::Rating, &before).is_none() {
                kept::set(conn, entry.id, Field::Rating, None)?;
                continue;
            }
            let in_file = info.in_file(&custom).values(Field::Rating);
            value.in_file = in_file.into_iter().map(Cow::into_owned).collect();
        }
        for text in &mut value.values {
            if let Some(stars) = stars(text) {
                *text = stars;
            }
        }
        kept::set(conn, entry.id, Field::Rating, Some(&value))?;
    }
    Ok(())
}

/// Every use of a list was the choice of the user before version 8. The same as the default follows
/// the app now.
pub(super) fn defaults(conn: &Connection) -> Result<()> {
    let custom = query(conn)?;
    definitions::store_keys(conn, &custom.with_defaults_recognized())
}

/// Before version 18, each instrument had a key of its own, which no tag could have. The next refresh
/// reads the order of the musicians, which the index did not have.
pub(super) fn musicians(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "UPDATE files SET outdated = 1 WHERE id IN
             (SELECT file FROM items WHERE metadata = 'id3' AND key LIKE 'TMCL:%');
         UPDATE items SET key = 'TMCL', value = substr(key, 6) || char(0) || value
             WHERE metadata = 'id3' AND key LIKE 'TMCL:%';",
    )?;
    if kept::count(conn, Field::Performer)? == 0 {
        return Ok(());
    }
    let custom = definitions::query(conn)?;
    let mut previous = custom.clone();
    let keys = custom.keys(Field::Performer);
    let keys = keys.filter(|key| key.name != "TMCL").cloned().collect();
    previous.choose(Field::Performer, Some(keys));
    kept::remap(conn, &previous, &custom)?;
    Ok(())
}

fn migrate_values(conn: &Connection, previous: &Custom, custom: &Custom) -> Result<()> {
    let entries = kept::remap(conn, previous, custom)?;
    for (old, field) in GAINS {
        let mut values = kept::of_tag(conn, old)?;
        for value in values.values_mut() {
            for text in value.values.iter_mut().chain(&mut value.in_file) {
                if let Some(gain) = r128_gain(text) {
                    *text = gain;
                }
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
/// that change just as for a change of mapping, preserving any library override. Returns whether there
/// is one that does.
pub(super) fn follow_read(
    conn: &Connection,
    file: FileId,
    stamp: Stamp,
    info: &Info,
) -> Result<bool> {
    let mut pending = conn.prepare_cached(
        "SELECT 1 FROM files WHERE id = ?1 AND outdated
         AND EXISTS (SELECT 1 FROM kept WHERE file = ?1)",
    )?;
    if !pending.exists([file.0])? {
        return Ok(false);
    }
    let mut entries = query_entries(conn, &format!("WHERE id = {}", file.0))?;
    if entries[0].stamp != Some(stamp) {
        return Ok(false);
    }
    attach_items(conn, &mut entries, &format!("WHERE file = {}", file.0))?;
    let Some(old) = entries[0].content.info() else {
        return Ok(false);
    };
    let custom = definitions::query(conn)?;
    let changes = kept::of(conn, file)?.follow(old.in_file(&custom), info.in_file(&custom));
    kept::apply(conn, file, &changes)?;
    Ok(!changes.is_empty())
}
