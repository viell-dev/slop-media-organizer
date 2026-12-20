//! The definitions of tags as the index keeps them, and what they show of indexed files.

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
        tag.keys[Location::Vorbis as usize] = vec!["MY RATING".into()];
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
    stars.keys[Location::Riff as usize] = vec!["irtg".into()];
    let renamed = redefine(&mut other, |custom| custom.insert(stars)).unwrap();
    let renamed = renamed.get(rating.id).unwrap();
    assert_eq!(renamed.name, "Stars");
    assert_eq!(renamed.keys[Location::Riff as usize], written(&["IRTG"]));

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

/// Keys that every edit writes.
fn written(keys: &[&str]) -> Vec<NativeKey> {
    keys.iter().map(|&key| key.into()).collect()
}

#[test]
fn chosen_keys_are_stored_in_order_with_their_uses() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let shelf = Field::Custom(define(&mut store, "Shelf").id);
    let vorbis = Location::Vorbis;
    let uses = [Use::Update, Use::Write, Use::Read];
    let names = ["CATALOGNUMBER", "CATNO", "CATALOG NO"];
    let number = names.map(str::to_owned).into_iter().zip(uses);
    let number = number.map(|(name, usage)| NativeKey { name, usage });
    let number: Vec<_> = number.collect();
    let custom = redefine(&mut store, |custom| {
        custom.choose(Field::CatalogNumber, vorbis, Some(number.clone()));
        custom.choose(Field::Mood, vorbis, Some(Vec::new()));
        custom.choose(shelf, vorbis, Some(written(&["RACK", "SHELF"])));
        custom.choose(shelf, Location::Ape, None);
    })
    .unwrap();
    assert_eq!(custom.chosen(Field::CatalogNumber, vorbis).unwrap(), number);
    assert_eq!(custom.chosen(Field::Mood, vorbis).unwrap(), []);
    assert_eq!(custom.chosen(Field::Mood, Location::Ape), None);
    let shelves = custom.chosen(shelf, vorbis).unwrap();
    assert_eq!(shelves, written(&["RACK", "SHELF"]));
    assert_eq!(custom.chosen(shelf, Location::Ape).unwrap(), []);
    drop(store);

    // A later build can store keys for fields and formats of its own, and other uses.
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(
        "INSERT INTO tag_fields VALUES
             ('future', 'vorbis', 0, 'KEPT', 'write'), ('title', 'new', 0, 'KEPT', 'write');
         UPDATE tag_fields SET usage = 'future' WHERE key = 'SHELF'",
    )
    .unwrap();
    let mut store = Store::open(&db).unwrap();
    let custom = store.custom_tags().unwrap();
    let read = &custom.chosen(shelf, vorbis).unwrap()[1];
    assert_eq!((&*read.name, read.usage), ("SHELF", Use::Read));

    // Back to the built-in mapping, and without the custom tag.
    let custom = redefine(&mut store, |custom| {
        custom.choose(Field::CatalogNumber, vorbis, None);
        custom.choose(Field::Mood, vorbis, None);
        custom.remove(CustomId(1));
    })
    .unwrap();
    assert_eq!(custom, Custom::default());
    let mut kept = conn
        .prepare("SELECT tag FROM tag_fields ORDER BY tag")
        .unwrap();
    let kept = kept.query_map([], |row| row.get(0)).unwrap();
    let kept: Vec<String> = kept.map(std::result::Result::unwrap).collect();
    assert_eq!(kept, ["future", "title"]);
}

/// What version 3 had for the definitions, and nothing else that the upgrade needs.
const SCHEMA_3: &str = "
    CREATE TABLE files (id INTEGER PRIMARY KEY, tag TEXT, modified_ns INTEGER);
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

#[test]
fn files_with_items_that_were_not_read_before_are_read_again() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(SCHEMA_3).unwrap();
    conn.execute_batch(
        "INSERT INTO files (tag, modified_ns) VALUES
             ('id3v2.3', 5), ('vorbis', 5), ('mp4', 5), ('ape', 5), (NULL, NULL)",
    )
    .unwrap();
    Store::open(&db).unwrap();
    let mut times = conn.prepare("SELECT modified_ns FROM files").unwrap();
    let times = times.query_map([], |row| row.get(0)).unwrap();
    let times: Vec<Option<i64>> = times.map(std::result::Result::unwrap).collect();
    assert_eq!(times, [Some(0), Some(5), Some(0), Some(5), None]);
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
fn the_definitions_of_an_index_of_the_third_version_stay() {
    let shelf = "INSERT INTO custom_tags (name, id3, vorbis, riff)
         VALUES ('Shelf', 'TXXX:Shelf', 'RACK', 'ISHF');";
    let mut expected = Custom::default();
    let mut tag = CustomTag::named(CustomId(1), "Shelf");
    tag.keys = ["TXXX:Shelf", "RACK", "", "", "ISHF"].map(|key| {
        let keys = [key].into_iter().filter(|key| !key.is_empty());
        keys.map(Into::into).collect()
    });
    expected.insert(tag);
    assert_eq!(upgraded(shelf), expected);

    // The next key of the tag in MP4 belongs to a first one that an earlier build has removed.
    let further = "INSERT INTO tag_keys VALUES
        ('custom-1', 'vorbis', 1, 'SHELF'), ('custom-1', 'mp4', 1, '----:a:B'),
        ('catalog-number', 'vorbis', 0, 'CATNO'), ('catalog-number', 'vorbis', 1, 'NUMBER');";
    let vorbis = Location::Vorbis;
    expected.choose(
        Field::Custom(CustomId(1)),
        vorbis,
        Some(written(&["RACK", "SHELF"])),
    );
    expected.choose(
        Field::CatalogNumber,
        vorbis,
        Some(written(&["CATNO", "NUMBER"])),
    );
    assert_eq!(upgraded(&[shelf, TAG_KEYS, further].concat()), expected);
}

/// A build that only knew the first keys of custom tags could give the others, and the keys chosen
/// for standard fields, to a tag that was added there.
#[test]
fn a_tag_added_by_an_earlier_build_gets_its_keys() {
    let vorbis = Location::Vorbis;
    let [shelf, other] = [1, 2].map(|id| Field::Custom(CustomId(id)));
    let keys = |custom: &Custom, field| {
        let keys = custom.keys(field, vorbis).map(|(key, _)| key.to_owned());
        keys.collect::<Vec<_>>()
    };
    let rack = "
        INSERT INTO custom_tags (name, vorbis) VALUES ('Shelf', 'SHELF'), ('Rack', 'RACK');
        INSERT INTO tag_keys VALUES ('custom-1', 'vorbis', 1, 'RACK');";
    let custom = upgraded(&[TAG_KEYS, rack].concat());
    assert_eq!(keys(&custom, shelf), ["SHELF"]);
    assert_eq!(keys(&custom, other), ["RACK"]);

    // The title has its own key again, which a custom tag had meanwhile.
    let local = "
        INSERT INTO custom_tags (name, vorbis) VALUES ('Shelf', 'TITLE'), ('Local', 'LOCALNAME');
        INSERT INTO tag_keys VALUES ('title', 'vorbis', 0, 'LOCALNAME');";
    let custom = upgraded(&[TAG_KEYS, local].concat());
    assert_eq!(keys(&custom, other), ["LOCALNAME"]);
    assert_eq!(keys(&custom, Field::Title), ["TITLE"]);
    assert_eq!(keys(&custom, shelf).len(), 0);
}

#[test]
fn a_custom_tag_gives_up_a_key_that_a_standard_field_took_over() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let tag = define(&mut store, "Imprint");
    // What builds accepted before there was a field for the release date.
    Connection::open(&db)
        .unwrap()
        .execute(
            "UPDATE tag_fields SET key = CASE format WHEN 'id3' THEN 'TXXX:ReleaseDate'
                WHEN 'mp4' THEN '----:com.apple.iTunes:ReleaseDate' ELSE 'RELEASEDATE' END",
            [],
        )
        .unwrap();
    let custom = store.custom_tags().unwrap();
    let keys = |location| {
        let keys = custom.keys(Field::Custom(tag.id), location);
        keys.map(|(key, _)| key).collect::<Vec<_>>()
    };
    assert!(keys(Location::Vorbis).is_empty() && keys(Location::Ape).is_empty());
    // The field is not read from these, which differ in case.
    assert_eq!(keys(Location::Id3), ["TXXX:ReleaseDate"]);
    assert_eq!(keys(Location::Mp4), ["----:com.apple.iTunes:ReleaseDate"]);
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
        keys: [
            vec!["TXXX:Occasion".into()],
            vec!["OCCASION".into()],
            Vec::new(),
            Vec::new(),
            Vec::new(),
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
    event.keys[Location::Vorbis as usize] = vec!["EVENT".into()];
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
    let rating = Field::Custom(define(&mut store, "Rating").id);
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
