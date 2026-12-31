//! Create an index or upgrade it in one transaction.

use rusqlite::{Connection, TransactionBehavior};

use super::{Error, Field, Result, VERSION, before, kept, upgrade};

/// The tables of version 1 with the `tag` column of version 2. Later versions change them
/// through the statements below, which a new index runs too, so that new and upgraded indexes
/// have one schema.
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
        tag TEXT,
        UNIQUE (root, path)
    );
";

/// The tables version 2 added. Items are a file's text by native key. Custom tag IDs are never
/// reused, as column settings name them.
const SCHEMA_2: &str = "
    CREATE TABLE items (
        file INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
        key TEXT NOT NULL,
        position INTEGER NOT NULL,
        value TEXT NOT NULL,
        PRIMARY KEY (file, key, position)
    ) WITHOUT ROWID;
    CREATE TABLE custom_tags (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL,
        id3 TEXT,
        vorbis TEXT,
        ape TEXT,
        mp4 TEXT,
        riff TEXT
    );
";

/// Version 1 stored field values, which cannot give the items. Every file becomes unread, so
/// the next refresh reads it again.
const UPGRADE_1: &str = "
    DROP TABLE tags;
    ALTER TABLE files ADD COLUMN tag TEXT;
    UPDATE files SET state = 0, error = NULL, format = NULL, duration_ms = NULL,
                     bitrate_kbps = NULL, sample_rate = NULL, channels = NULL, info_size = NULL;
";

/// Version 3 added libraries, which own the library folders, and a short reason beside each
/// read error. Errors stored before have none, and stand in for it until the next refresh,
/// which tries every unreadable file again.
///
/// Every folder of an older index moves into the first library. SQLite cannot add a required
/// reference to an existing table, so the folders table is rebuilt, with its IDs and their
/// high-water mark. Foreign keys must be off meanwhile, or dropping the old table would delete
/// its files.
const SCHEMA_3: &str = "
    CREATE TABLE libraries (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL
    );
    INSERT INTO libraries (name) VALUES ('My Library');
    CREATE TABLE roots_3 (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        library INTEGER NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
        path BLOB NOT NULL UNIQUE
    );
    INSERT INTO roots_3 (id, library, path)
        SELECT id, (SELECT id FROM libraries), path FROM roots;
    DELETE FROM sqlite_sequence WHERE name = 'roots_3';
    INSERT INTO sqlite_sequence (name, seq)
        SELECT 'roots_3', seq FROM sqlite_sequence WHERE name = 'roots';
    DROP TABLE roots;
    ALTER TABLE roots_3 RENAME TO roots;
    ALTER TABLE files ADD COLUMN reason TEXT;
";

/// Builds with version 3 may have added these tables already. `tag_keys` had the native keys of a
/// tag beyond the first one in each format of a custom tag.
const ADDED_TO_3: &str = "
    CREATE TABLE IF NOT EXISTS tag_keys (
        tag TEXT NOT NULL,
        format TEXT NOT NULL,
        position INTEGER NOT NULL,
        key TEXT NOT NULL,
        PRIMARY KEY (tag, format, position)
    ) WITHOUT ROWID;
";

/// Version 4 has the native keys chosen for any tag in one table, each with its use. A standard
/// tag that was left without any in a format has a single row without a key there.
///
/// Where a custom tag of an older index has no first key in a format, a build that only knew first
/// keys has taken the tag out of it.
///
/// The order in which the user wants to see the tags is only there if it is not the usual one, so
/// that a later build can change that.
///
/// Earlier builds did not read every item of ID3 and MP4 tags that a field has by now, such as the
/// people of a production. With a time that such files never had, the next refresh reads them
/// again. Their old values show until then.
const SCHEMA_4: &str = "
    CREATE TABLE tag_fields (
        tag TEXT NOT NULL,
        format TEXT NOT NULL,
        position INTEGER NOT NULL,
        key TEXT,
        usage TEXT,
        PRIMARY KEY (tag, format, position)
    ) WITHOUT ROWID;
    INSERT INTO tag_fields (tag, format, position, key, usage)
        SELECT 'custom-' || id, 'id3', 0, id3, 'write' FROM custom_tags WHERE id3 IS NOT NULL
        UNION ALL
        SELECT 'custom-' || id, 'vorbis', 0, vorbis, 'write'
            FROM custom_tags WHERE vorbis IS NOT NULL
        UNION ALL
        SELECT 'custom-' || id, 'ape', 0, ape, 'write' FROM custom_tags WHERE ape IS NOT NULL
        UNION ALL
        SELECT 'custom-' || id, 'mp4', 0, mp4, 'write' FROM custom_tags WHERE mp4 IS NOT NULL
        UNION ALL
        SELECT 'custom-' || id, 'riff', 0, riff, 'write' FROM custom_tags WHERE riff IS NOT NULL;
    INSERT INTO tag_fields (tag, format, position, key, usage)
        SELECT tag, format, position, key, 'write' FROM tag_keys AS further
        WHERE tag NOT LIKE 'custom-%' OR EXISTS (
            SELECT 1 FROM tag_fields AS first
            WHERE first.tag = further.tag AND first.format = further.format AND first.position = 0
        );
    DROP TABLE tag_keys;
    CREATE TABLE tag_order (
        position INTEGER PRIMARY KEY,
        tag TEXT NOT NULL
    );
    ALTER TABLE custom_tags DROP COLUMN id3;
    ALTER TABLE custom_tags DROP COLUMN vorbis;
    ALTER TABLE custom_tags DROP COLUMN ape;
    ALTER TABLE custom_tags DROP COLUMN mp4;
    ALTER TABLE custom_tags DROP COLUMN riff;
";

/// Version 5 has the items of every kind of metadata in a file, not only of one. `metadata` is the
/// [`Location`] of an item, and the [kinds](TagKind) in a file. Formats have their
/// [code](Format::code) in place of their title.
///
/// The fields of a tag are in one list over all kinds of metadata. Those of custom tags come in the
/// order in which a save had looked for them, while standard tags get their built-in ones, as the
/// older lists were only each a part of those. A standard tag without any field has a single row
/// without one.
///
/// `options` has what the user chose for the metadata of files, as far as it is not the usual.
///
/// `outdated` marks the files that the next refresh reads again, as an earlier version did not read
/// all of this. Old values show until then.
const SCHEMA_5: &str = "
    CREATE TABLE items_5 (
        file INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
        metadata TEXT NOT NULL,
        key TEXT NOT NULL,
        position INTEGER NOT NULL,
        value TEXT NOT NULL,
        PRIMARY KEY (file, metadata, key, position)
    ) WITHOUT ROWID;
    INSERT INTO items_5 (file, metadata, key, position, value)
        SELECT file, CASE WHEN tag LIKE 'id3v2%' THEN 'id3' ELSE tag END, key, position, value
        FROM items JOIN files ON files.id = file WHERE tag IS NOT NULL;
    DROP TABLE items;
    ALTER TABLE items_5 RENAME TO items;
    ALTER TABLE files RENAME COLUMN tag TO metadata;
    ALTER TABLE files ADD COLUMN outdated INTEGER NOT NULL DEFAULT 0;
    UPDATE files SET format = CASE format
        WHEN 'MPEG audio' THEN 'mp3'
        WHEN 'FLAC' THEN 'flac'
        WHEN 'Ogg Vorbis' THEN 'ogg-vorbis'
        WHEN 'Opus' THEN 'opus'
        WHEN 'MP4' THEN 'm4a'
        WHEN 'WavPack' THEN 'wavpack'
        WHEN 'Monkey''s Audio' THEN 'monkeys-audio'
        WHEN 'WAV' THEN 'wav'
        WHEN 'AIFF' THEN 'aiff'
    END;
    CREATE TABLE tag_fields_5 (
        tag TEXT NOT NULL,
        position INTEGER NOT NULL,
        metadata TEXT,
        key TEXT,
        usage TEXT,
        PRIMARY KEY (tag, position)
    ) WITHOUT ROWID;
    INSERT INTO tag_fields_5 (tag, position, metadata, key, usage)
        SELECT tag, ROW_NUMBER() OVER (
            PARTITION BY tag ORDER BY usage = 'read', format <> 'id3', format, position
        ), format, key, usage
        FROM tag_fields WHERE tag LIKE 'custom-%' AND key IS NOT NULL;
    DROP TABLE tag_fields;
    ALTER TABLE tag_fields_5 RENAME TO tag_fields;
    CREATE TABLE options (
        name TEXT PRIMARY KEY,
        value TEXT NOT NULL
    ) WITHOUT ROWID;
";

/// Version 9 has the size of the picture of videos.
const SCHEMA_9: &str = "
    ALTER TABLE files ADD COLUMN width INTEGER;
    ALTER TABLE files ADD COLUMN height INTEGER;
";

/// Version 16 has the CUE sheet beside a file and the songs for which the library has values.
/// Keep the time and title even when the file no longer lists a song. A NULL value stands for
/// a field that the user cleared on a song that would otherwise inherit it.
const SCHEMA_16: &str = "
    ALTER TABLE files ADD COLUMN sheet_size INTEGER;
    ALTER TABLE files ADD COLUMN sheet_modified_ns INTEGER;
    ALTER TABLE files ADD COLUMN sheet TEXT;

    CREATE TABLE subtracks (
        id INTEGER PRIMARY KEY,
        file INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
        start_ns INTEGER NOT NULL,
        end_ns INTEGER,
        title TEXT NOT NULL
    );
    CREATE INDEX subtracks_of_file ON subtracks(file);
    CREATE TABLE subtrack_kept (
        subtrack INTEGER NOT NULL REFERENCES subtracks(id) ON DELETE CASCADE,
        field TEXT NOT NULL,
        in_file INTEGER NOT NULL CHECK (in_file IN (0, 1)),
        position INTEGER NOT NULL,
        value TEXT,
        PRIMARY KEY (subtrack, field, in_file, position)
    ) WITHOUT ROWID;

    CREATE VIEW kept_values AS
        SELECT file, NULL AS song, field, in_file, position, value,
               NULL AS start_ns, NULL AS end_ns, NULL AS title FROM kept
        UNION ALL
        SELECT s.file, s.id, k.field, k.in_file, k.position, k.value, s.start_ns, s.end_ns, s.title
        FROM subtracks s JOIN subtrack_kept k ON k.subtrack = s.id;
";

fn schema_version(conn: &Connection) -> Result<i64> {
    let version = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version > VERSION {
        return Err(Error::NewerSchema(version));
    }
    Ok(version)
}

pub(super) fn initialize(conn: &mut Connection, in_use: impl FnOnce() -> Vec<Field>) -> Result<()> {
    let version = schema_version(conn)?;
    if version < VERSION {
        if version > 0 {
            before::keep(conn);
        }
        // Version 3 rebuilds a table that others refer to. The setting cannot change
        // inside a transaction.
        conn.pragma_update(None, "foreign_keys", false)?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Another connection may have changed the schema while we waited for the lock.
        let version = schema_version(&tx)?;
        if version == 0 {
            tx.execute_batch(SCHEMA)?;
        } else if version == 1 {
            tx.execute_batch(UPGRADE_1)?;
        }
        if version < 2 {
            tx.execute_batch(SCHEMA_2)?;
        }
        if version < 3 {
            tx.execute_batch(SCHEMA_3)?;
        }
        if version < 4 {
            tx.execute_batch(ADDED_TO_3)?;
            tx.execute_batch(kept::TABLE)?;
            tx.execute_batch(SCHEMA_4)?;
        }
        if version < 5 {
            tx.execute_batch(SCHEMA_5)?;
        }
        // The upgrades below read files, for which they need all columns.
        if version < 9 {
            tx.execute_batch(SCHEMA_9)?;
        }
        if version < 16 {
            tx.execute_batch(SCHEMA_16)?;
        }
        if version < 7 {
            kept::hyphenate_dates(&tx)?;
            // Before anything stores the order and the hidden tags without the former tag.
            upgrade::date_settings(&tx)?;
        }
        if version < 6 {
            // Earlier readers only recorded the presence of binary data. Refresh every
            // file once, keeping its identity and treating placeholders as descriptions.
            tx.execute("UPDATE files SET outdated = 1", [])?;
            tx.execute(
                "UPDATE items SET value = CAST('Binary data' AS BLOB) WHERE value = '(data)'",
                [],
            )?;
            if version == 5 {
                upgrade::stored_values(&tx)?;
            }
            upgrade::tag_settings(&tx, in_use())?;
        }
        if version < 7 {
            upgrade::release_dates(&tx)?;
            upgrade::ratings(&tx)?;
            // Earlier readers dropped dates in ID3 tags with other separators.
            let id3 = "UPDATE files SET outdated = 1 WHERE metadata LIKE '%id3v2%'";
            tx.execute(id3, [])?;
        }
        if version < 8 {
            upgrade::defaults(&tx)?;
        }
        if version < 9 {
            // Earlier readers took a video that is named like a song for one.
            tx.execute("UPDATE files SET outdated = 1 WHERE format = 'm4a'", [])?;
        }
        if version < 11 {
            // Earlier readers did not know the tags in these files.
            let matroska = "UPDATE files SET outdated = 1 WHERE format IN ('matroska', 'webm')";
            tx.execute(matroska, [])?;
        }
        if version < 14 {
            // Earlier readers listed Windows Media files as videos without tags.
            tx.execute("UPDATE files SET outdated = 1 WHERE format = 'asf'", [])?;
        }
        if version < 15 {
            // Earlier readers did not know the tags in these files.
            let videos = "UPDATE files SET outdated = 1 WHERE format IN ('quicktime', 'avi')";
            tx.execute(videos, [])?;
        }
        if version < 17 {
            // Earlier readers did not know these chapters. Those in comments are text, which the
            // index has already.
            tx.execute(
                "UPDATE files SET outdated = 1 WHERE format = 'm4a' OR id IN
                    (SELECT file FROM items WHERE metadata = 'id3' AND key = 'CHAP')",
                [],
            )?;
        }
        if version < 18 {
            upgrade::musicians(&tx)?;
        }
        if version < 19 {
            // Earlier readers kept only the last URL of each kind.
            tx.execute(
                "UPDATE files SET outdated = 1 WHERE id IN
                    (SELECT file FROM items WHERE metadata = 'id3' AND key IN ('WCOM', 'WOAR'))",
                [],
            )?;
        }
        if version < 20 {
            // Audio-only WebM files share the format of MKA files.
            tx.execute(
                "UPDATE files SET outdated = 1 WHERE format IN ('matroska-audio', 'matroska', 'webm')",
                [],
            )?;
        }
        // Version 10 has discs, version 11 songs in Matroska files, version 12 AAC, Musepack and
        // Speex, version 13 True Audio, TAK, RF64, BW64 and Ogg FLAC, and version 14 Windows Media
        // audio. Version 15 has the tags in QuickTime and AVI videos, version 17 the chapters of
        // audio files, version 18 the musicians in an ID3 tag as one list, version 19 repeated
        // ID3 links and version 20 attached pictures. Earlier builds refuse a newer index.
        tx.pragma_update(None, "user_version", VERSION)?;
        tx.commit()?;
    } else {
        before::tidy(conn);
    }
    Ok(())
}
