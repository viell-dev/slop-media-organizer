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
    assert_eq!(renamed.keys[Location::Riff as usize], ["IRTG"]);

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

#[test]
fn chosen_keys_are_stored_in_order_and_an_earlier_build_still_opens_the_index() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let shelf = Field::Custom(define(&mut store, "Shelf").id);
    let texts = |keys: &[&str]| keys.iter().map(|&key| key.to_owned()).collect::<Vec<_>>();
    let vorbis = Location::Vorbis;
    let number = ["CATALOGNUMBER", "LABELNO", "CATALOG NUMBER"];
    let chosen = redefine(&mut store, |custom| {
        custom.choose(Field::CatalogNumber, vorbis, Some(texts(&number)));
        custom.choose(shelf, vorbis, Some(texts(&["RACK", "SHELF"])));
    })
    .unwrap();
    assert_eq!(chosen.chosen(Field::CatalogNumber, vorbis).unwrap(), number);
    assert_eq!(chosen.chosen(shelf, vorbis).unwrap(), ["RACK", "SHELF"]);
    drop(store);

    // An earlier build knows version 3 and the first key of each custom tag. What it changes
    // there wins over what it does not know.
    let conn = Connection::open(&db).unwrap();
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 3);
    conn.execute(
        "UPDATE custom_tags SET name = 'Place', vorbis = 'LABELNO'",
        [],
    )
    .unwrap();
    // A later build can store keys for fields and formats of its own.
    conn.execute_batch(
        "INSERT INTO tag_keys VALUES ('future', 'vorbis', 0, 'KEPT'), ('title', 'new', 0, 'KEPT')",
    )
    .unwrap();
    let mut store = Store::open(&db).unwrap();
    let custom = store.custom_tags().unwrap();
    assert_eq!(custom.name(shelf), "Place");
    assert_eq!(custom.chosen(shelf, vorbis).unwrap(), ["LABELNO", "SHELF"]);
    assert_eq!(
        custom.chosen(Field::CatalogNumber, vorbis).unwrap(),
        ["CATALOGNUMBER", "CATALOG NUMBER"]
    );

    // Cleared there, the other keys are gone with the first one.
    conn.execute("UPDATE custom_tags SET vorbis = NULL", [])
        .unwrap();
    let custom = store.custom_tags().unwrap();
    assert_eq!(custom.keys(shelf, vorbis).count(), 0);

    // Back to the built-in mapping, and without the custom tag.
    let custom = redefine(&mut store, |custom| {
        custom.choose(Field::CatalogNumber, vorbis, None);
        custom.remove(CustomId(1));
    })
    .unwrap();
    assert_eq!(custom, Custom::default());
    let kept: Vec<String> = conn
        .prepare("SELECT tag FROM tag_keys ORDER BY tag")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(std::result::Result::unwrap)
        .collect();
    assert_eq!(kept, ["future", "title"]);
}

/// An earlier build only knows the first keys of custom tags, and can give the others, and the keys
/// chosen for standard fields, to a tag that is added there.
#[test]
fn a_tag_added_by_an_earlier_build_gets_its_keys() {
    let vorbis = Location::Vorbis;
    let texts = |keys: &[&str]| keys.iter().map(|&key| key.to_owned()).collect::<Vec<_>>();
    let added = |name: &str, change: &dyn Fn(&mut Custom, Field)| {
        let dir = tempdir().unwrap();
        let db = dir.path().join("library.db");
        let mut store = Store::open(&db).unwrap();
        let shelf = Field::Custom(define(&mut store, "Shelf").id);
        redefine(&mut store, |custom| change(custom, shelf)).unwrap();
        let sql = "INSERT INTO custom_tags (name, vorbis) VALUES (?1, upper(?1))";
        let conn = Connection::open(&db).unwrap();
        conn.execute(sql, [name]).unwrap();
        (dir, store, shelf, Field::Custom(CustomId(2)))
    };
    let keys = |custom: &Custom, field| {
        let keys = custom.keys(field, vorbis).map(str::to_owned);
        keys.collect::<Vec<_>>()
    };

    let (_dir, mut store, shelf, rack) = added("Rack", &|custom, shelf| {
        custom.choose(shelf, vorbis, Some(texts(&["SHELF", "RACK"])));
    });
    let custom = store.custom_tags().unwrap();
    assert_eq!(keys(&custom, shelf), ["SHELF"]);
    assert_eq!(keys(&custom, rack), ["RACK"]);
    let mood = |custom: &mut Custom| {
        custom.choose(Field::Mood, vorbis, Some(texts(&["FEELING"])));
    };
    let changed = redefine(&mut store, mood).unwrap();
    assert_eq!([shelf, rack].map(|tag| keys(&changed, tag).len()), [1, 1]);

    // The title has its own key again, which a custom tag had meanwhile.
    let (_dir, mut store, shelf, local) = added("LocalName", &|custom, shelf| {
        custom.choose(Field::Title, vorbis, Some(texts(&["LOCALNAME"])));
        custom.choose(shelf, vorbis, Some(texts(&["TITLE"])));
    });
    let custom = store.custom_tags().unwrap();
    assert_eq!(keys(&custom, local), ["LOCALNAME"]);
    assert_eq!(keys(&custom, Field::Title), ["TITLE"]);
    assert_eq!(keys(&custom, shelf).len(), 0);
    // What was settled stays so when the key is free again.
    let changed = redefine(&mut store, |custom| {
        custom.choose(Field::Title, vorbis, Some(texts(&["NAME"])));
    })
    .unwrap();
    assert_eq!(keys(&changed, shelf).len(), 0);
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
            "UPDATE custom_tags SET vorbis = 'RELEASEDATE', ape = 'RELEASEDATE',
                id3 = 'TXXX:ReleaseDate', mp4 = '----:com.apple.iTunes:ReleaseDate'",
            [],
        )
        .unwrap();
    let custom = store.custom_tags().unwrap();
    let keys = |location| {
        let keys = custom.keys(Field::Custom(tag.id), location);
        keys.collect::<Vec<_>>()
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
