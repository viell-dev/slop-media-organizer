//! The definitions of tags as the index keeps them, and what they show of indexed files.

use std::fmt::Write;

use super::*;

/// Change the stored definitions.
fn redefine(store: &mut Store, change: impl FnOnce(&mut Custom)) -> Result<Custom> {
    let from = store.custom_tags()?;
    let mut to = from.clone();
    change(&mut to);
    store.set_custom_tags(&from, &to)?;
    store.custom_tags()
}

/// Define a custom tag with the usual keys.
pub(super) fn define(store: &mut Store, name: &str) -> CustomTag {
    let tag = CustomTag::named(store.next_custom_id().unwrap(), name);
    let custom = redefine(store, |custom| custom.insert(tag.clone())).unwrap();
    custom.get(tag.id).unwrap().clone()
}

#[test]
fn custom_tags_are_checked_stored_and_keep_their_identity() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    assert_eq!(store.custom_tags().unwrap(), Custom::default());

    let rating = define(&mut store, "My Rating");
    let occasion = define(&mut store, "Occasion");
    assert_ne!(occasion.id, rating.id);

    // Another connection sees the definitions, and its own are checked against them.
    let mut other = Store::open(&db).unwrap();
    let known = other.custom_tags().unwrap();
    assert_eq!(known.iter().collect::<Vec<_>>(), [&rating, &occasion]);
    let next = other.next_custom_id().unwrap();
    let taken = {
        let mut tag = CustomTag::named(next, "Stars");
        tag.keys = written(&["MY RATING"]);
        tag
    };
    for tag in [
        CustomTag::named(next, "my rating"),
        CustomTag::named(next, "Title"),
        taken,
    ] {
        let refused = redefine(&mut other, |custom| custom.insert(tag.clone()));
        assert!(
            matches!(refused, Err(Error::InvalidTag(_))),
            "{tag:?} was accepted"
        );
    }
    assert_eq!(other.custom_tags().unwrap(), known);

    // A rename keeps the identity, and with it the column key.
    let mut stars = rating.clone();
    stars.name = "Stars".into();
    stars.keys.push(NativeKey::new(Location::Riff, "irtg"));
    let renamed = redefine(&mut other, |custom| custom.insert(stars)).unwrap();
    let renamed = renamed.get(rating.id).unwrap();
    assert_eq!(renamed.name, "Stars");
    let last = renamed.keys.last().unwrap();
    assert_eq!(*last, NativeKey::new(Location::Riff, "IRTG"));

    // Definitions based on others than the stored ones are refused.
    let mut stale = known.clone();
    stale.remove(occasion.id);
    let refused = store.set_custom_tags(&known, &stale);
    assert!(matches!(refused, Err(Error::TagsChanged)));
    assert_eq!(
        store.custom_tags().unwrap().get(rating.id),
        Some(renamed),
        "the other connection's change stays"
    );

    // The freed name and keys can be used again, under a new identity.
    redefine(&mut store, |custom| custom.remove(occasion.id)).unwrap();
    let old_id = redefine(&mut store, |custom| custom.insert(occasion.clone()));
    assert!(matches!(old_id, Err(Error::TagsChanged)));
    let again = define(&mut other, "Occasion");
    assert!(again.id > occasion.id);
    drop((store, other));
    let stored = Store::open(&db).unwrap().custom_tags().unwrap();
    assert_eq!(stored.iter().collect::<Vec<_>>(), [renamed, &again]);
}

/// Keys of Vorbis comments that a save writes.
fn written(keys: &[&str]) -> Vec<NativeKey> {
    let keys = keys.iter();
    keys.map(|&key| NativeKey::new(Location::Vorbis, key))
        .collect()
}

#[test]
fn chosen_keys_are_stored_in_order_with_their_uses() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let shelf = Field::Custom(define(&mut store, "Shelf").id);
    let uses = [
        ("CATALOGNUMBER", Use::Update),
        ("CATNO", Use::Remove),
        ("NUMBER", Use::Ignore),
        ("CATALOG", Use::Take),
        ("CATALOG NO", Use::Read),
    ];
    let number = uses.map(|(name, usage)| NativeKey::new(Location::Vorbis, name).with(usage));
    let mut number = number.to_vec();
    number.insert(1, NativeKey::new(Location::Ape, "CatNo"));
    let custom = redefine(&mut store, |custom| {
        custom.choose(Field::CatalogNumber, Some(number.clone()));
        custom.choose(Field::Mood, Some(Vec::new()));
        custom.choose(shelf, Some(written(&["RACK", "SHELF"])));
    })
    .unwrap();
    // Fields that the app has by default and that are not in a list are ignored.
    let ignored = |field| {
        let keys = custom.keys(field);
        // Those in files that the app did not know at first are left to it.
        let keys = keys.filter(|key| !key.location.defaults_for_old_lists());
        keys.partition::<Vec<_>, _>(|key| key.usual(field).is_some() && key.usage == Use::Ignore)
    };
    let (more, listed) = ignored(Field::CatalogNumber);
    assert!(more.len() > 2 && listed.into_iter().eq(&number));
    let (more, listed) = ignored(Field::Mood);
    assert!(!more.is_empty() && listed.is_empty());
    assert_eq!(custom.chosen(Field::Title), None);
    assert_eq!(custom.chosen(shelf).unwrap(), written(&["RACK", "SHELF"]));
    drop(store);

    // A later build can store keys for tags and metadata of its own, and other uses.
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(
        "INSERT INTO tag_fields VALUES
             ('future', 0, 'vorbis', 'KEPT', 'write'), ('custom-1', 2, 'new', 'A', 'write');
         UPDATE tag_fields SET usage = 'future' WHERE key = 'SHELF'",
    )
    .unwrap();
    let mut store = Store::open(&db).unwrap();
    let custom = store.custom_tags().unwrap();
    let [_, read] = custom.chosen(shelf).unwrap() else {
        panic!("the key of unknown metadata is left out");
    };
    assert_eq!((&*read.name, read.usage), ("SHELF", Use::Read));

    // Back to the built-in mapping, and without the custom tag.
    let custom = redefine(&mut store, |custom| {
        custom.choose(Field::CatalogNumber, None);
        custom.choose(Field::Mood, None);
        custom.remove(CustomId(1));
    })
    .unwrap();
    assert_eq!(custom, Custom::default());
    let mut kept = conn
        .prepare("SELECT tag FROM tag_fields ORDER BY tag")
        .unwrap();
    let kept = kept.query_map([], |row| row.get(0)).unwrap();
    let kept: Vec<String> = kept.map(std::result::Result::unwrap).collect();
    assert_eq!(kept, ["future"]);
}

#[test]
fn what_a_save_does_to_metadata_is_stored_if_it_is_not_the_usual() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch("INSERT INTO options VALUES ('later', '1')")
        .unwrap();
    let options = || {
        let mut options = conn
            .prepare("SELECT name || '=' || value FROM options")
            .unwrap();
        let options = options.query_map([], |row| row.get(0)).unwrap();
        options.collect::<rusqlite::Result<Vec<String>>>().unwrap()
    };
    let chosen = redefine(&mut store, |custom| {
        let mut rules = custom.rules().clone();
        rules.choose(Format::Mp3, Location::Id3v1, Use::Remove);
        rules.choose(Format::Flac, Location::Vorbis, Use::Read);
        rules.choose(Format::Wav, Location::Riff, Use::Write);
        rules.choose_foreign(Use::Take);
        rules.id3 = Id3Version::V3;
        rules.remove_unmapped = true;
        custom.set_rules(rules);
    })
    .unwrap();
    let rules = chosen.rules();
    assert_eq!(rules.of(Format::Mp3, Location::Id3v1), Use::Remove);
    assert_eq!(rules.of(Format::Flac, Location::Id3), Use::Take);
    assert_eq!(rules.id3, Id3Version::V3);
    assert!(rules.remove_unmapped);
    assert_eq!(
        options(),
        [
            "id3v2=2.3",
            "later=1",
            "metadata/flac/vorbis=read",
            "metadata/foreign=take",
            "metadata/mp3/id3v1=remove",
            "metadata/unmapped=remove",
        ]
    );
    let other = Store::open(&db).unwrap().custom_tags().unwrap();
    assert_eq!(other, chosen);

    redefine(&mut store, |custom| {
        custom.set_rules(tags::Rules::default());
    })
    .unwrap();
    assert_eq!(options(), ["later=1"]);
}

/// What version 3 had for the definitions, and nothing else but what the upgrade needs.
const SCHEMA_3: &str = "
    CREATE TABLE files (id INTEGER PRIMARY KEY, tag TEXT, modified_ns INTEGER, format TEXT);
    CREATE TABLE items (
        file INTEGER NOT NULL,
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
    PRAGMA user_version = 3;
";

/// Builds from before several keys could be chosen made an index without this table. They can also
/// have changed one that has it.
const TAG_KEYS: &str = "
    CREATE TABLE tag_keys (
        tag TEXT NOT NULL,
        format TEXT NOT NULL,
        position INTEGER NOT NULL,
        key TEXT NOT NULL,
        PRIMARY KEY (tag, format, position)
    ) WITHOUT ROWID;
";

/// Earlier versions did not read every kind of metadata.
#[test]
fn files_of_an_earlier_version_keep_their_values_until_they_are_read_again() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(SCHEMA_3).unwrap();
    conn.execute_batch(
        "INSERT INTO files (tag, modified_ns, format) VALUES
             ('id3v2.3', 5, 'MPEG audio'), ('ape', 6, 'Monkey''s Audio'), (NULL, NULL, NULL);
         INSERT INTO items VALUES (1, 'TIT2', 0, 'One'), (1, 'TIT2', 1, 'Two'), (2, 'Title', 0, 'A')",
    )
    .unwrap();
    Store::open(&db).unwrap();
    let rows = |query| {
        let mut rows = conn.prepare(query).unwrap();
        let rows = rows.query_map([], |row| row.get(0)).unwrap();
        rows.collect::<rusqlite::Result<Vec<String>>>().unwrap()
    };
    assert_eq!(
        rows("SELECT concat_ws(' ', metadata, modified_ns, format, outdated) FROM files"),
        ["id3v2.3 5 mp3 1", "ape 6 monkeys-audio 1", "1"]
    );
    assert_eq!(
        rows("SELECT concat_ws(' ', file, metadata, key, position, value) FROM items"),
        ["1 id3 TIT2 0 One", "1 id3 TIT2 1 Two", "2 ape Title 0 A"]
    );
}

/// The definitions in an index of version 3 with these rows.
fn upgraded(rows: &str) -> Custom {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(SCHEMA_3).unwrap();
    conn.execute_batch(rows).unwrap();
    drop(conn);
    let custom = Store::open(&db).unwrap().custom_tags().unwrap();
    assert_eq!(Store::open(&db).unwrap().custom_tags().unwrap(), custom);
    custom
}

#[test]
fn the_custom_tags_of_an_index_of_the_third_version_stay() {
    let shelf = "INSERT INTO custom_tags (name, id3, vorbis, riff)
         VALUES ('Shelf', 'TXXX:Shelf', 'RACK', 'ISHF');";
    let mut expected = Custom::default();
    let mut tag = CustomTag::named(CustomId(1), "Shelf");
    tag.keys = vec![
        NativeKey::new(Location::Id3, "TXXX:Shelf"),
        NativeKey::new(Location::Riff, "ISHF"),
        NativeKey::new(Location::Vorbis, "RACK"),
    ];
    expected.insert(tag.clone());
    assert_eq!(upgraded(shelf), expected);

    // The next key of the tag in MP4 belongs to a first one that an earlier build has removed.
    // Standard tags get the built-in keys of all kinds of metadata again.
    let further = "INSERT INTO tag_keys VALUES
        ('custom-1', 'vorbis', 1, 'SHELF'), ('custom-1', 'mp4', 1, '----:a:B'),
        ('catalog-number', 'vorbis', 0, 'CATNO'), ('catalog-number', 'vorbis', 1, 'NUMBER');";
    tag.keys.push(NativeKey::new(Location::Vorbis, "SHELF"));
    expected.insert(tag);
    assert_eq!(upgraded(&[shelf, TAG_KEYS, further].concat()), expected);
}

#[test]
fn a_custom_tag_keeps_a_key_that_a_standard_field_has_by_now() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let tag = define(&mut store, "Imprint");
    // What builds accepted before there was a field for the release date.
    Connection::open(&db)
        .unwrap()
        .execute(
            "UPDATE tag_fields SET key = CASE metadata WHEN 'id3' THEN 'TXXX:ReleaseDate'
                WHEN 'mp4' THEN '----:com.apple.iTunes:ReleaseDate' ELSE 'RELEASEDATE' END",
            [],
        )
        .unwrap();
    let custom = store.custom_tags().unwrap();
    let has = |field, location, name| {
        let mut keys = custom.keys(field);
        keys.any(|key| key.location == location && key.name == name)
    };
    for (location, name) in [
        (Location::Vorbis, "RELEASEDATE"),
        (Location::Id3, "TXXX:ReleaseDate"),
        (Location::Mp4, "----:com.apple.iTunes:ReleaseDate"),
    ] {
        assert!(has(Field::Custom(tag.id), location, name), "{name}");
        assert!(!has(Field::ReleaseDate, location, name), "{name}");
    }
    assert!(has(Field::ReleaseDate, Location::Id3, "TDRL"));
}

#[test]
fn a_custom_tag_shows_indexed_values_without_another_read() {
    let dir = tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let flac = music.join("tone.flac");
    let mp3 = music.join("tone.mp3");
    fixture("tone.flac", &flac);
    fixture("tone.mp3", &mp3);
    // Written while a definition existed, as by another program.
    let writing: Custom = [CustomTag {
        id: CustomId(1),
        name: "Written".into(),
        keys: vec![
            NativeKey::new(Location::Id3, "TXXX:Occasion"),
            NativeKey::new(Location::Vorbis, "OCCASION"),
        ],
    }]
    .into_iter()
    .collect();
    let value = Fields::from([(Field::Custom(CustomId(1)), vec!["Party".into()])]);
    tags::write(&flac, &value, &writing).unwrap();
    tags::write(&mp3, &value, &writing).unwrap();

    let mut store = Store::open(&dir.path().join("library.db")).unwrap();
    let root = store.add_root(MY_LIBRARY, &music).unwrap();
    let roots = [root];
    run_refresh(&mut store);
    let entries = store.entries().unwrap();
    let mut files = Files::new(
        &roots,
        entries.iter().cloned().map(Rc::new),
        store.custom_tags().unwrap(),
    );
    assert_eq!(files.fields(), COLUMNS.len());

    // Defining the tag after the read shows the values the index already holds.
    let occasion = define(&mut store, "Occasion");
    let mapping = files.set_custom(&store.custom_tags().unwrap());
    assert_eq!(mapping.len(), COLUMNS.len());
    assert!(
        mapping
            .iter()
            .enumerate()
            .all(|(from, &to)| to == Some(FieldId(from)))
    );
    let field = FieldId(COLUMNS.len());
    assert_eq!(files.fields(), COLUMNS.len() + 1);
    assert_eq!(files.title(field), "Occasion");
    assert_eq!(
        files.field_key(field).unwrap(),
        format!("custom-{}", occasion.id.0)
    );
    assert!(files.shown_by_default(field));
    for record in [0, 1] {
        assert_eq!(files.text(RecordId(record), field), "Party");
    }

    // Changing where it is stored follows at once too, and the key stays.
    let mut event = occasion.clone();
    event.name = "Event".into();
    let mut keys = event.keys.iter_mut();
    let key = keys.find(|key| key.location == Location::Vorbis);
    key.unwrap().name = "EVENT".into();
    let custom = redefine(&mut store, |custom| custom.insert(event)).unwrap();
    let kept = files.set_custom(&custom);
    assert_eq!(kept.last(), Some(&Some(field)), "the column stays in place");
    assert_eq!(files.title(field), "Event");
    assert_eq!(
        files.field_key(field).unwrap(),
        format!("custom-{}", occasion.id.0)
    );
    let texts: Vec<_> = [0, 1]
        .map(|record| files.text(RecordId(record), field).into_owned())
        .into();
    assert_eq!(texts, ["", "Party"], "only the MP3 file still has the item");

    // Removing it removes the column and leaves the files alone.
    let custom = redefine(&mut store, |custom| custom.remove(occasion.id)).unwrap();
    let mapping = files.set_custom(&custom);
    assert_eq!(mapping.last(), Some(&None));
    assert_eq!(files.fields(), COLUMNS.len());
    assert_eq!(
        tags::read(&flac, &writing).unwrap().fields[&Field::Custom(CustomId(1))],
        ["Party"]
    );
}

#[test]
fn the_order_of_the_tags_is_stored_unless_it_is_the_usual_one() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let rating = Field::Custom(define(&mut store, "My rating").id);
    let conn = Connection::open(&db).unwrap();
    let rows = || {
        let count = "SELECT count(*) FROM tag_order";
        let rows: i64 = conn.query_row(count, [], |row| row.get(0)).unwrap();
        usize::try_from(rows).unwrap()
    };
    assert_eq!(rows(), 0);
    let last = Field::ALL.len();
    let moved = redefine(&mut store, |custom| custom.move_field(last, 1)).unwrap();
    assert_eq!(moved.order()[..3], [Field::Title, rating, Field::Artist]);
    assert_eq!(rows(), last + 1);

    // Another build can lack a tag, and have one that this one does not know.
    conn.execute("UPDATE tag_order SET tag = 'later' WHERE tag = 'album'", [])
        .unwrap();
    let order = store.custom_tags().unwrap().order().to_vec();
    let start = [Field::Title, rating, Field::Artist, Field::Album];
    assert_eq!(order[..4], start);

    let usual = redefine(&mut store, |custom| custom.move_field(1, last)).unwrap();
    assert!(usual.fields().eq(usual.order().iter().copied()));
    assert_eq!(rows(), 0);
}

/// An older index can have a custom tag with both the name and a field of a new standard tag.
/// Its ID, settings and values still belong to it, even after changing another mapping.
#[test]
fn existing_custom_tags_keep_newly_recognized_keys() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    drop(Store::open(&db).unwrap());
    Connection::open(&db)
        .unwrap()
        .execute_batch(
            "INSERT INTO custom_tags (id, name) VALUES (1, 'Rating');
             INSERT INTO tag_fields VALUES ('custom-1', 0, 'vorbis', 'RATING', 'write');
             INSERT INTO tag_fields VALUES ('custom-1', 1, 'id3', 'POPM', 'ignore');",
        )
        .unwrap();
    let mut store = Store::open(&db).unwrap();
    let rating = Field::Custom(CustomId(1));
    let before = store.custom_tags().unwrap();
    assert_eq!(before.get(CustomId(1)).unwrap().name, "Rating");
    assert_eq!(before.display_name(rating), "Rating (custom tag)");
    assert_eq!(before.display_name(Field::Rating), "Rating");
    let keys: Vec<_> = before.keys(rating).cloned().collect();
    assert_eq!(keys.len(), 2);
    for key in &keys {
        assert!(!before.keys(Field::Rating).any(|other| other.same(key)));
    }
    let after = redefine(&mut store, |custom| {
        custom.choose(Field::Pictures, Some(Vec::new()));
    })
    .unwrap();
    assert!(after.keys(rating).eq(&keys));
    let tags: Tags = [(TagKind::Vorbis, [("RATING", "5")].into_iter().collect())]
        .into_iter()
        .collect();
    let file = tags::InFile {
        format: Format::Flac,
        tags: &tags,
        custom: &after,
    };
    assert_eq!(file.values(rating), ["5"]);
    assert_eq!(file.values(Field::Rating), [] as [&str; 0]);

    let changed = redefine(&mut store, |custom| {
        let keys = keys.iter().cloned().map(|key| key.with(Use::Remove));
        custom.choose(rating, Some(keys.collect()));
    })
    .unwrap();
    assert!(changed.keys(rating).all(|key| key.usage == Use::Remove));
    assert_eq!(changed.keys(rating).len(), 2);
}

#[test]
fn visibility_migrates_once_and_follows_the_tag() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    drop(Store::open(&db).unwrap());
    let conn = Connection::open(&db).unwrap();
    go_back(&conn, 5);
    conn.execute_batch(
        "INSERT INTO tag_order(tag) VALUES ('replay-gain-track-gain'),('title'),('replay-gain-album-gain');"
    ).unwrap();
    let gain = Field::ReplayGainTrackGain;
    let work = Field::MbWorkId;
    let mut store = Store::open_with_tags(&db, || vec![work]).unwrap();
    let custom = store.custom_tags().unwrap();
    assert!(!custom.hidden(gain) && !custom.hidden(work));
    assert!(!custom.hidden(Field::MbArtistId));
    let extra = Field::Custom(define(&mut store, "Shelf").id);
    let custom = redefine(&mut store, |custom| {
        custom.set_hidden(gain, true);
        custom.set_hidden(Field::MbArtistId, true);
        custom.set_hidden(extra, true);
        custom.set_hidden(Field::Pictures, true);
        custom.set_hidden(Field::ReleaseDate, true);
    })
    .unwrap();
    drop(store);
    let store = Store::open_with_tags(&db, || panic!("already upgraded")).unwrap();
    let position = |field| custom.order().iter().position(|f| *f == field).unwrap();
    assert!(position(Field::ReplayGainAlbumGain) < position(Field::Title));
    assert_eq!(store.custom_tags().unwrap(), custom);
    for tag in [
        gain,
        extra,
        Field::Pictures,
        Field::ReleaseDate,
        Field::MbArtistId,
    ] {
        assert!(custom.hidden(tag));
    }
    assert!(!custom.hidden(work));

    // Builds in which ReplayGain started hidden stored the tags of it that were shown.
    let conn = Connection::open(&db).unwrap();
    let old = "UPDATE options SET value = 'replay-gain-track-gain,release-date' WHERE name = 'tag-visibility'";
    assert_eq!(conn.execute(old, []).unwrap(), 1);
    let custom = store.custom_tags().unwrap();
    assert!(!custom.hidden(gain) && !custom.hidden(Field::ReplayGainTrackPeak));
    assert!(custom.hidden(Field::ReleaseDate) && !custom.hidden(work));
}

#[test]
fn version_three_picture_markers_are_descriptions_before_refresh() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(SCHEMA_3).unwrap();
    conn.execute_batch(
        "INSERT INTO files (tag, modified_ns, format) VALUES ('id3v2.3', 5, 'MPEG audio');
        INSERT INTO items VALUES (1, 'APIC', 0, '(data)');",
    )
    .unwrap();
    Store::open(&db).unwrap();
    let value: Vec<u8> = conn
        .query_row("SELECT value FROM items", [], |row| row.get(0))
        .unwrap();
    assert_eq!(value, b"Binary data");
}

/// An index of version 6 after these statements, as this version opens it.
fn upgraded_from_six(sql: &str) -> Custom {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    drop(Store::open(&db).unwrap());
    let conn = Connection::open(&db).unwrap();
    go_back(&conn, 6);
    conn.execute_batch(sql).unwrap();
    drop(conn);
    Store::open(&db).unwrap().custom_tags().unwrap()
}

/// The release date has taken in the date. It has the place of that, and is hidden if both were.
#[test]
fn the_release_date_takes_the_place_of_the_former_date() {
    let (release, title) = (Field::ReleaseDate, Field::Title);
    let order = "INSERT INTO tag_order(tag) VALUES ('date'),('title'),('release-date');";
    let hide = |tags: &str| format!("INSERT INTO options VALUES ('tag-visibility','{tags}');");
    for (tags, hidden) in [
        ("date", false),
        ("release-date", false),
        ("title,release-date", false),
        ("title,date,genre,release-date", true),
    ] {
        let custom = upgraded_from_six(&format!("{order}{}", hide(tags)));
        assert_eq!(custom.order()[0], release);
        assert_eq!(custom.order().len(), Field::ALL.len());
        assert_eq!(custom.hidden(release), hidden, "{tags}");
        assert_eq!(custom.hidden(title), tags.contains("title"), "{tags}");
    }
    assert_eq!(upgraded_from_six(""), Custom::default());
}

#[test]
fn chosen_fields_of_the_former_date_come_after_those_of_the_release_date() {
    let keys = |custom: &Custom| -> Vec<(String, Use)> {
        let keys = custom.keys(Field::ReleaseDate);
        keys.filter(|key| key.location == Location::Vorbis)
            .map(|key| (key.name.clone(), key.usage))
            .collect()
    };
    let list = |keys: &[(&str, Use)]| -> Vec<(String, Use)> {
        keys.iter()
            .map(|(name, usage)| ((*name).to_owned(), *usage))
            .collect()
    };
    let custom = upgraded_from_six(
        "INSERT INTO tag_fields VALUES ('date',0,'vorbis','MYDATE','write'),
                                       ('date',1,'vorbis','DATE','update');",
    );
    // What a list of the user did not have starts on Ignore.
    let expected = [
        ("RELEASEDATE", Use::Update),
        ("RELEASE DATE", Use::Ignore),
        ("RELEASEYEAR", Use::Update),
        ("MYDATE", Use::Write),
        ("DATE", Use::Update),
        ("YEAR", Use::Ignore),
    ];
    assert_eq!(keys(&custom), list(&expected));
    let custom = upgraded_from_six(
        "INSERT INTO tag_fields VALUES ('release-date',0,'vorbis','RELEASEDATE','ignore');",
    );
    let expected = [
        ("RELEASEDATE", Use::Ignore),
        ("RELEASE DATE", Use::Ignore),
        ("RELEASEYEAR", Use::Ignore),
        ("DATE", Use::Write),
        ("YEAR", Use::Update),
    ];
    assert_eq!(keys(&custom), list(&expected));
    // A custom tag keeps the field that it has.
    let custom = upgraded_from_six(
        "INSERT INTO custom_tags (id, name) VALUES (1, 'Plain');
         INSERT INTO tag_fields VALUES ('custom-1',0,'vorbis','DATE','write'),
                                       ('date',0,'vorbis','YEAR','write');",
    );
    let expected = [
        ("RELEASEDATE", Use::Update),
        ("RELEASE DATE", Use::Ignore),
        ("RELEASEYEAR", Use::Update),
        ("YEAR", Use::Write),
    ];
    assert_eq!(keys(&custom), list(&expected));
}

/// The keys of a tag in Vorbis comments with their uses, and whether they follow the app.
fn uses(custom: &Custom, field: Field) -> Vec<(&str, Use, bool)> {
    let keys = custom.keys(field);
    keys.filter(|key| key.location == Location::Vorbis)
        .map(|key| (key.name.as_str(), key.usage, key.default))
        .collect()
}

/// Version 7 had complete lists, in which every use was a choice of the user.
#[test]
fn lists_of_an_earlier_version_follow_the_defaults_where_they_are_the_same() {
    let label = Field::Label;
    let mut list = String::new();
    let defaults = Custom::default();
    for (position, key) in defaults.keys(label).enumerate() {
        let (kind, name, usage) = (key.location.code(), &key.name, key.usage.code());
        let row = format!("('label',{position},'{kind}','{name}','{usage}')");
        write!(list, "INSERT INTO tag_fields VALUES {row};").unwrap();
    }
    let opened = |change: &str| {
        let dir = tempdir().unwrap();
        let db = dir.path().join("library.db");
        drop(Store::open(&db).unwrap());
        let conn = Connection::open(&db).unwrap();
        go_back(&conn, 7);
        conn.execute_batch(&format!("{list}{change}")).unwrap();
        drop(conn);
        let custom = Store::open(&db).unwrap().custom_tags().unwrap();
        // The next start finds the same.
        assert_eq!(Store::open(&db).unwrap().custom_tags().unwrap(), custom);
        custom
    };
    assert_eq!(opened(""), defaults, "a list without a change is none");
    let changed = opened(
        "UPDATE tag_fields SET usage = 'update' WHERE key = 'PUBLISHER' AND metadata = 'vorbis';",
    );
    assert_eq!(
        uses(&changed, label),
        [
            ("LABEL", Use::Write, true),
            ("PUBLISHER", Use::Update, false),
            ("ORGANIZATION", Use::Read, true),
        ]
    );
    let chosen = changed.keys(label).filter(|key| !key.default);
    assert_eq!(chosen.count(), 1);
    // It could be taken out of the list, which left it alone in files, or took it out of them.
    let without = "DELETE FROM tag_fields WHERE key = 'PUBLISHER' AND metadata = 'vorbis';";
    let custom = opened(without);
    assert!(uses(&custom, label).contains(&("PUBLISHER", Use::Ignore, false)));
    let unmapped = "INSERT INTO options VALUES ('metadata/unmapped','remove');";
    let custom = opened(&format!("{without}{unmapped}"));
    assert!(uses(&custom, label).contains(&("PUBLISHER", Use::Remove, false)));
}

#[test]
fn existing_lyrics_follow_the_new_default_only_where_left_to_the_app() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    drop(Store::open(&db).unwrap());
    let conn = Connection::open(&db).unwrap();
    for (usage, expected) in [
        ("default", Use::Write),
        ("read", Use::Read),
        ("ignore", Use::Ignore),
    ] {
        conn.execute_batch("DELETE FROM tag_fields").unwrap();
        conn.execute(
            "INSERT INTO tag_fields VALUES ('lyrics',0,'vorbis','LYRICS',?1),
               ('lyrics',1,'vorbis','UNSYNCEDLYRICS','update')",
            [usage],
        )
        .unwrap();
        let custom = Store::open(&db).unwrap().custom_tags().unwrap();
        let fields = uses(&custom, Field::Lyrics);
        assert!(fields.contains(&("LYRICS", expected, usage == "default")));
        assert!(fields.contains(&("UNSYNCEDLYRICS", Use::Update, false)));
    }
}

/// A later version can have other fields for a tag by default, and do something else with them.
#[test]
fn changed_and_unchanged_tags_follow_the_defaults_of_another_version() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    drop(Store::open(&db).unwrap());
    let conn = Connection::open(&db).unwrap();
    // The other version did not have PUBLISHER, but another field.
    conn.execute_batch(
        "INSERT INTO tag_fields VALUES
             ('label',0,'vorbis','LABEL','default'), ('label',1,'vorbis','FORMER','default'),
             ('label',2,'vorbis','ORGANIZATION','write'), ('label',3,'vorbis','OWN','read');",
    )
    .unwrap();
    let mut store = Store::open(&db).unwrap();
    let custom = store.custom_tags().unwrap();
    let expected = [
        ("LABEL", Use::Write, true),
        ("PUBLISHER", Use::Ignore, false),
        ("ORGANIZATION", Use::Write, false),
        ("OWN", Use::Read, false),
    ];
    assert_eq!(uses(&custom, Field::Label), expected);
    assert_eq!(custom.chosen(Field::Mood), None);

    // That is settled once, and not anew whenever something else changes.
    redefine(&mut store, |custom| {
        let mut rules = custom.rules().clone();
        rules.remove_unmapped = true;
        custom.set_rules(rules);
    })
    .unwrap();
    drop(store);
    let mut store = Store::open(&db).unwrap();
    let custom = store.custom_tags().unwrap();
    assert_eq!(uses(&custom, Field::Label), expected);
    let kept: String = conn
        .query_row(
            "SELECT usage FROM tag_fields WHERE key = 'LABEL'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(kept, "default");

    redefine(&mut store, |custom| custom.reset(&[Field::Label])).unwrap();
    let rows: i64 = conn
        .query_row("SELECT count(*) FROM tag_fields", [], |row| row.get(0))
        .unwrap();
    assert_eq!(rows, 0);
}
