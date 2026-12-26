//! The definitions of tags and what a save does to metadata, as the index stores them.

use std::collections::{BTreeMap, HashMap};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use crate::tags::{
    Custom, CustomId, CustomTag, Field, Format, Id3Version, Location, NativeKey, Rules, Use,
};

/// The option for the version of `ID3v2` that a save writes.
const ID3_VERSION: &str = "id3v2";
/// The option for metadata that does not belong in the format of its file. The one for a kind of
/// metadata in a format has the [name](option_for) of both.
const FOREIGN: &str = "metadata/foreign";
/// The option that a save removes what is in the list of no tag, with [`REMOVE`] for its value.
const UNMAPPED: &str = "metadata/unmapped";
const REMOVE: &str = "remove";

/// The use of a field that is left to the app.
const DEFAULT: &str = "default";

/// What comes before the key of a tag that is hidden although others of its group are not. The key
/// alone means a hidden tag without a group, or one that is shown although its group starts hidden,
/// as `ReplayGain` did in earlier builds.
const HIDDEN: char = '-';

fn option_for(format: Format, location: Location) -> String {
    format!("metadata/{}/{}", format.code(), location.code())
}

/// The ID that the next custom tag gets. Those of removed ones are not used again.
pub(super) fn next_id(conn: &Connection) -> rusqlite::Result<CustomId> {
    let last: Option<u32> = conn
        .query_row(
            "SELECT seq FROM sqlite_sequence WHERE name = 'custom_tags'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    Ok(CustomId(last.unwrap_or(0) + 1))
}

/// The definitions, with every key left to one tag.
pub(super) fn query(conn: &Connection) -> rusqlite::Result<Custom> {
    let mut stmt = conn.prepare("SELECT id, name FROM custom_tags")?;
    let tags = stmt.query_map([], |row| {
        Ok(CustomTag {
            id: CustomId(row.get(0)?),
            name: row.get(1)?,
            keys: Vec::new(),
        })
    })?;
    let mut custom: Custom = tags.collect::<rusqlite::Result<_>>()?;
    let choices = query_keys(conn)?.into_iter();
    custom.choose_many(choices.filter_map(|(name, keys)| Some((Field::from_key(&name)?, keys))));
    let mut stmt = conn.prepare("SELECT tag FROM tag_order ORDER BY position")?;
    let order = stmt.query_map([], |row| row.get::<_, String>(0))?;
    let order: Vec<_> = order.collect::<rusqlite::Result<_>>()?;
    custom.reorder(order.iter().filter_map(|tag| Field::from_key(tag)));
    query_options(conn, &mut custom)?;
    Ok(custom.settled())
}

/// The keys chosen for each tag by its stored name, which can be one that only another build has.
pub(super) fn query_keys(conn: &Connection) -> rusqlite::Result<BTreeMap<String, Vec<NativeKey>>> {
    let mut chosen: BTreeMap<_, Vec<_>> = BTreeMap::new();
    let mut stmt =
        conn.prepare("SELECT tag, metadata, key, usage FROM tag_fields ORDER BY tag, position")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(0)?;
        let tag = Field::from_key(&name);
        let keys = chosen.entry(name).or_default();
        let location = row.get_ref(1)?.as_str_or_null()?;
        let name: Option<String> = row.get(2)?;
        if let (Some(location), Some(name)) = (location.and_then(Location::from_code), name) {
            let usage = row.get_ref(3)?.as_str_or_null()?;
            // A use that only a later build knows is not a reason to write.
            let chosen = usage.and_then(Use::from_code).unwrap_or(Use::Read);
            let key = NativeKey::new(location, name).with(chosen);
            if usage != Some(DEFAULT) {
                keys.push(key);
            } else if let Some(usage) = tag.and_then(|tag| key.usual(tag)) {
                keys.push(NativeKey {
                    usage,
                    default: true,
                    ..key
                });
            }
        }
    }
    Ok(chosen)
}

/// Put the fields that the app has by default in the lists of the user that lack them.
pub(super) fn complete(conn: &mut Connection) -> rusqlite::Result<()> {
    // Most lists are complete, which does not need a lock.
    let custom = query(conn)?;
    if custom.completed() == custom {
        return Ok(());
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    store_keys(&tx, &query(&tx)?.completed())?;
    tx.commit()
}

fn query_options(conn: &Connection, custom: &mut Custom) -> rusqlite::Result<()> {
    let mut rules = Rules::default();
    let mut stmt = conn.prepare("SELECT name, value FROM options")?;
    let options = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let options: HashMap<String, String> = options.collect::<rusqlite::Result<_>>()?;
    if let Some(changes) = options.get("tag-visibility") {
        for change in changes.split(',') {
            let (key, hidden) = match change.strip_prefix(HIDDEN) {
                Some(key) => (key, true),
                None => (change, false),
            };
            if let Some(field) = Field::from_key(key)
                && custom.order().contains(&field)
            {
                custom.set_hidden(field, hidden || field.group().is_none());
            }
        }
    }
    let usage = |name: &str| Use::from_code(options.get(name)?);
    for format in Format::ALL {
        for (location, _) in format.metadata() {
            if let Some(usage) = usage(&option_for(format, *location)) {
                rules.choose(format, *location, usage);
            }
        }
    }
    if let Some(usage) = usage(FOREIGN) {
        rules.choose_foreign(usage);
    }
    rules.remove_unmapped = options.get(UNMAPPED).is_some_and(|value| value == REMOVE);
    let id3 = options.get(ID3_VERSION);
    if let Some(version) = id3.and_then(|version| Id3Version::from_code(version)) {
        rules.id3 = version;
    }
    custom.set_rules(rules);
    Ok(())
}

/// Store everything but the custom tags themselves, which have IDs of their own.
pub(super) fn store(conn: &Connection, custom: &Custom) -> rusqlite::Result<()> {
    store_keys(conn, custom)?;
    store_order(conn, custom)?;
    store_visibility(conn, custom)?;
    store_rules(conn, custom.rules())
}

/// Store which tags are not hidden or shown as usual.
pub(super) fn store_visibility(conn: &Connection, custom: &Custom) -> rusqlite::Result<()> {
    let changes = custom
        .fields()
        .filter(|field| field.has_column() && custom.hidden(*field) != field.starts_hidden());
    let keys: Vec<_> = changes
        .map(|field| match (field.group(), custom.hidden(field)) {
            (Some(_), true) => format!("{HIDDEN}{}", field.key()).into(),
            _ => field.key(),
        })
        .collect();
    if keys.is_empty() {
        conn.execute("DELETE FROM options WHERE name = 'tag-visibility'", [])?;
        return Ok(());
    }
    conn.execute(
        "INSERT OR REPLACE INTO options (name, value) VALUES ('tag-visibility', ?1)",
        [keys.join(",")],
    )?;
    Ok(())
}

/// Store what a save does to metadata, as far as it is not the usual.
fn store_rules(conn: &Connection, rules: &Rules) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM options WHERE name LIKE 'metadata/%' OR name = ?1",
        [ID3_VERSION],
    )?;
    let mut insert = conn.prepare("INSERT INTO options (name, value) VALUES (?1, ?2)")?;
    for (format, location, usage) in rules.chosen() {
        insert.execute([&option_for(format, location), usage.code()])?;
    }
    let usual = Rules::default();
    if rules.foreign() != usual.foreign() {
        insert.execute([FOREIGN, rules.foreign().code()])?;
    }
    if rules.id3 != usual.id3 {
        insert.execute([ID3_VERSION, rules.id3.code()])?;
    }
    if rules.remove_unmapped {
        insert.execute([UNMAPPED, REMOVE])?;
    }
    Ok(())
}

/// Store the order of the tags.
pub(super) fn store_order(conn: &Connection, custom: &Custom) -> rusqlite::Result<()> {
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
pub(super) fn store_keys(conn: &Connection, custom: &Custom) -> rusqlite::Result<()> {
    let mut stored: Vec<_> = conn
        .prepare("SELECT DISTINCT tag FROM tag_fields")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    // What a later build stored for a tag of its own stays.
    stored.retain(|tag: &String| Field::from_key(tag).is_some());
    for tag in stored {
        conn.execute("DELETE FROM tag_fields WHERE tag = ?1", [tag])?;
    }
    let mut insert = conn.prepare(
        "INSERT INTO tag_fields (tag, position, metadata, key, usage) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for field in custom.fields() {
        let Some(keys) = custom.chosen(field) else {
            continue;
        };
        let tag = field.key();
        for (position, key) in (0_i64..).zip(keys) {
            let metadata = key.location.code();
            let usage = if key.default {
                DEFAULT
            } else {
                key.usage.code()
            };
            insert.execute(params![tag, position, metadata, key.name, usage])?;
        }
        if keys.is_empty() && !matches!(field, Field::Custom(_)) {
            let none = None::<&str>;
            insert.execute(params![tag, 0, none, none, none])?;
        }
    }
    Ok(())
}
