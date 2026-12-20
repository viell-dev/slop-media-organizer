use super::*;

fn tag(id: u32, name: &str) -> CustomTag {
    CustomTag::named(CustomId(id), name)
}

/// The definitions with a custom tag of this name added, checked as a store does.
fn with(custom: &Custom, tag: CustomTag) -> Result<Custom, Invalid> {
    let mut later = custom.clone();
    later.insert(tag);
    later.checked(custom)
}

/// Why a change was refused, with the part.
fn rejected(result: Result<Custom, Invalid>) -> (Part, String) {
    let error = result.unwrap_err();
    (error.part, error.reason)
}

fn keys(custom: &Custom, field: Field, location: Location) -> Vec<&str> {
    custom.keys(field, location).map(|(key, _)| key).collect()
}

/// Keys that every edit writes.
fn written(keys: &[&str]) -> Vec<NativeKey> {
    keys.iter().map(|&key| key.into()).collect()
}

/// A key with its use.
fn key(name: &str, usage: Use) -> NativeKey {
    let name = name.into();
    NativeKey { name, usage }
}

#[test]
fn a_name_fills_in_the_usual_keys() {
    let custom = with(&Custom::default(), tag(1, " Rating source ")).unwrap();
    let rating = custom.get(CustomId(1)).unwrap();
    assert_eq!(rating.name, "Rating source");
    assert_eq!(
        rating.keys.each_ref().map(Vec::as_slice),
        [
            &["TXXX:Rating source".into()][..],
            &["RATING SOURCE".into()],
            &["Rating source".into()],
            &["----:com.apple.iTunes:Rating source".into()],
            &[],
        ]
    );
    let unnamed = with(&Custom::default(), tag(1, "  "));
    assert_eq!(rejected(unnamed), (Part::Name, "Enter a name.".into()));
}

#[test]
fn keys_are_stored_the_way_the_format_writes_them() {
    let mut shelf = tag(1, "Shelf");
    shelf.keys = [
        written(&["txxx:Shelf mark", "trso"]),
        written(&["shelf", " Catalog shelf "]),
        Vec::new(),
        Vec::new(),
        written(&["ishf"]),
    ];
    let custom = with(&Custom::default(), shelf).unwrap();
    let shelf = Field::Custom(CustomId(1));
    assert_eq!(
        Location::ALL.map(|location| keys(&custom, shelf, location)),
        [
            vec!["TXXX:Shelf mark", "TRSO"],
            vec!["SHELF", "CATALOG SHELF"],
            vec![],
            vec![],
            vec!["ISHF"],
        ]
    );

    // A built-in key of a format that ignores case has one spelling. The others are their own.
    for (field, location, text, stored) in [
        (Field::Mood, Location::Vorbis, "mood", "MOOD"),
        (Field::Mood, Location::Id3, "tmoo", "TMOO"),
        (
            Field::CatalogNumber,
            Location::Id3,
            "TXXX:CatalogNumber",
            "TXXX:CatalogNumber",
        ),
        // The usual roles have one spelling too.
        (Field::Mixer, Location::Id3, "tipl:Mix", "TIPL:mix"),
        (
            Field::Mood,
            Location::Id3,
            "TIPL:Executive producer",
            "TIPL:Executive producer",
        ),
        (Field::Mood, Location::Id3, "wpub", "WPUB"),
        (
            Field::Mood,
            Location::Mp4,
            "----:com.apple.iTunes:Mood",
            "----:com.apple.iTunes:Mood",
        ),
    ] {
        let key = custom.check_key(field, location, text);
        assert_eq!(key.as_deref(), Ok(stored));
    }
}

#[test]
fn each_format_rejects_keys_it_cannot_store() {
    let custom = with(&Custom::default(), tag(1, "Example")).unwrap();
    for (location, text) in [
        (Location::Id3, "TXXX"),
        (Location::Id3, "TXXX:"),
        (Location::Id3, "TXXX:a\u{1}"),
        (Location::Id3, "APIC"),
        (Location::Id3, "TRSOME"),
        // These hold a date or a list of people.
        (Location::Id3, "TDEN"),
        (Location::Id3, "TIPL"),
        (Location::Id3, "TIPL:"),
        (Location::Id3, "TIPL:a\u{1}"),
        (Location::Id3, "WXXX"),
        (Location::Vorbis, "A=B"),
        (Location::Vorbis, "A~B"),
        (Location::Vorbis, "Catégorie"),
        (Location::Vorbis, "metadata_block_picture"),
        (Location::Ape, "A"),
        (Location::Ape, "Tag"),
        (Location::Ape, "Catégorie"),
        (Location::Mp4, "MOOD"),
        (Location::Mp4, "©lyr"),
        (Location::Mp4, "----:com.apple.iTunes"),
        (Location::Mp4, "----::NAME"),
        (Location::Mp4, "----:com.apple.iTunes:"),
        (Location::Riff, "ISUBJ"),
        (Location::Riff, "I-BJ"),
        (Location::Riff, " "),
    ] {
        for field in [Field::Custom(CustomId(1)), Field::CatalogNumber] {
            assert!(
                custom.check_key(field, location, text).is_err(),
                "{field:?} {text}"
            );
        }
    }
}

#[test]
fn names_and_keys_cannot_be_taken_twice() {
    let custom = with(&Custom::default(), tag(1, "Shelf")).unwrap();
    for name in ["shelf", "Album Artist", " "] {
        assert_eq!(rejected(with(&custom, tag(2, name))).0, Part::Name);
    }

    // Another name still cannot claim the storage of another tag or a standard field.
    let rack = |location, key: &str| {
        let mut rack = tag(2, "Rack");
        rack.keys[location as usize] = written(&["Rack", key]);
        with(&custom, rack)
    };
    assert_eq!(
        rejected(rack(Location::Ape, "SHELF")),
        (
            Part::Keys(Location::Ape),
            "SHELF already stores the custom tag Shelf.".into()
        )
    );
    for (location, text, owner) in [
        (Location::Vorbis, "totaltracks", "Total tracks"),
        (Location::Vorbis, "Mood", "Mood"),
        (Location::Vorbis, "publisher", "Label"),
        (Location::Ape, "album artist", "Album artist"),
    ] {
        let (part, reason) = rejected(rack(location, text));
        assert_eq!(part, Part::Keys(location));
        let expected = format!("already stores {owner}.");
        assert!(reason.ends_with(&expected), "{reason}");
    }
    let free = Field::Custom(CustomId(2));
    for (location, text, owner) in [
        (Location::Id3, "TXXX:barcode", "Barcode"),
        (Location::Id3, "tkey", "Key"),
        (Location::Id3, "TXXX:ReleaseDate", "Release date"),
        (Location::Mp4, "----:com.apple.iTunes:INITIALKEY", "Key"),
        (Location::Riff, "icop", "Copyright"),
    ] {
        let reason = custom.check_key(free, location, text).unwrap_err();
        let expected = format!("already stores {owner}.");
        assert!(reason.ends_with(&expected), "{reason}");
    }

    let mut rack = tag(2, "Rack");
    rack.keys = Default::default();
    let unstored = with(&custom, rack).unwrap();
    let empty = |location| unstored.chosen(free, location) == Some(&[]);
    assert!(
        Location::ALL.into_iter().all(empty),
        "only the library has its values"
    );
    let twice = with(&custom, {
        let mut rack = tag(2, "Rack");
        rack.keys[Location::Vorbis as usize] = written(&["RACK", "rack"]);
        rack
    });
    assert_eq!(rejected(twice).1, "RACK is listed twice.");
}

#[test]
fn an_edited_tag_keeps_its_own_name_and_keys() {
    let custom: Custom = [tag(2, "Rack"), tag(1, "Shelf")].into_iter().collect();
    assert_eq!(custom.position(CustomId(2)), Some(1));
    assert_eq!(custom.at(0).unwrap().name, "Shelf");
    assert_eq!(with(&custom, tag(1, "Shelf")).unwrap(), custom);
    assert_eq!(rejected(with(&custom, tag(2, "Shelf"))).0, Part::Name);

    // A definition from before a rule or a standard field was added stays, and does not stand in
    // the way of another tag.
    let mut old = custom.clone();
    old.insert(tag(3, "Mood"));
    let renamed = with(&old, tag(1, "Ledge")).unwrap();
    assert_eq!(renamed.get(CustomId(3)).unwrap().name, "Mood");
    let mut more = tag(3, "Mood");
    more.keys[Location::Vorbis as usize].push("FEELING".into());
    let more = with(&old, more).unwrap();
    assert_eq!(
        keys(&more, Field::Custom(CustomId(3)), Location::Vorbis),
        ["MOOD", "FEELING"]
    );
}

#[test]
fn the_keys_of_a_standard_field_can_be_chosen() {
    let number = Field::CatalogNumber;
    let built_in = Custom::default();
    let vorbis = Location::Vorbis;
    assert_eq!(
        keys(&built_in, number, vorbis),
        ["CATALOGNUMBER", "LABELNO", "CATALOG NUMBER"]
    );
    assert_eq!(
        keys(&built_in, Field::Label, vorbis),
        ["LABEL", "PUBLISHER", "ORGANIZATION"]
    );

    let choose = |custom: &Custom, field, location, keys: &[&str]| {
        let mut later = custom.clone();
        later.choose(field, location, Some(written(keys)));
        later.checked(custom)
    };
    let names = ["CatalogNumber", "catno", "CATALOG NO"];
    let custom = choose(&built_in, number, vorbis, &names).unwrap();
    assert_eq!(
        keys(&custom, number, vorbis),
        ["CATALOGNUMBER", "CATNO", "CATALOG NO"]
    );
    assert_eq!(
        keys(&custom, number, Location::Ape),
        ["CatalogNumber", "Catalog"]
    );

    // A chosen key belongs to the field, for custom tags and standard fields.
    let catno = custom.check_key(Field::Label, vorbis, "CATNO");
    let taken = "CATNO already stores Catalog number.";
    assert_eq!(catno.unwrap_err(), taken);
    assert_eq!(
        rejected(with(&custom, tag(1, "Catno"))),
        (Part::Keys(vorbis), taken.into())
    );

    // A field's own frame or atom is fine for it, though not for another tag.
    let comment = choose(
        &built_in,
        Field::Comment,
        Location::Id3,
        &["comm", "TXXX:Note"],
    );
    let comment = comment.unwrap();
    assert_eq!(
        keys(&comment, Field::Comment, Location::Id3),
        ["COMM", "TXXX:Note"]
    );
    let atom = choose(&built_in, Field::Title, Location::Mp4, &["©nam"]).unwrap();
    assert_eq!(keys(&atom, Field::Title, Location::Mp4), ["©nam"]);
    assert!(
        built_in
            .check_key(Field::Album, Location::Mp4, "©nam")
            .is_err()
    );

    // Without any, only the library has its values. That is no way back to the built-in ones.
    let empty = choose(&built_in, number, vorbis, &[]).unwrap();
    assert_eq!(empty.chosen(number, vorbis), Some(&[][..]));
    assert_eq!(empty.chosen(number, Location::Ape), None);
    assert_eq!(empty.clone().settled(), empty);
    assert_eq!(empty.reset(), built_in);
}

#[test]
fn keys_that_are_only_read_are_tried_after_the_others() {
    let vorbis = Location::Vorbis;
    let mut custom = Custom::default();
    let [read, written, updated] = [
        key("ALBUM ARTIST", Use::Read),
        key("ALBUMARTIST", Use::Write),
        key("BAND", Use::Update),
    ];
    let keys = vec![read.clone(), written.clone(), updated.clone()];
    custom.choose(Field::AlbumArtist, vorbis, Some(keys));
    let custom = custom.checked(&Custom::default()).unwrap();
    let expected = [written, updated, read];
    assert_eq!(custom.chosen(Field::AlbumArtist, vorbis).unwrap(), expected);
    // It belongs to the field as the others do.
    let taken = custom.check_key(Field::Artist, vorbis, "album artist");
    assert!(taken.is_err());
    assert!(
        Use::ALL
            .iter()
            .all(|usage| Use::from_code(usage.code()) == Some(*usage))
    );
}

#[test]
fn a_number_that_shares_an_item_with_its_total_has_fixed_keys() {
    let custom = Custom::default();
    for field in [Field::TrackNumber, Field::DiscTotal] {
        for location in [Location::Id3, Location::Ape, Location::Mp4] {
            assert!(custom.check_key(field, location, "TXXX:Other").is_err());
            let mut without = custom.clone();
            without.choose(field, location, Some(Vec::new()));
            assert!(without.checked(&custom).is_err());
            assert!(native::combined(field, location).is_some());
        }
        assert!(native::combined(field, Location::Vorbis).is_none());
        let key = custom.check_key(field, Location::Vorbis, "other");
        assert_eq!(key.unwrap(), "OTHER");
    }
}

#[test]
fn a_released_key_can_be_taken_but_not_given_back_twice() {
    let built_in = Custom::default();
    let vorbis = Location::Vorbis;
    let mut custom = built_in.clone();
    custom.choose(Field::Label, vorbis, Some(written(&["LABEL"])));
    custom.choose(Field::Mood, vorbis, Some(written(&["FEELING"])));
    let custom = custom.checked(&built_in).unwrap();
    let mut later = custom.clone();
    let mut publisher = tag(1, "House");
    publisher.keys[vorbis as usize] = written(&["PUBLISHER"]);
    later.insert(publisher);
    let mut second = tag(2, "Second mood");
    second.keys[vorbis as usize] = written(&["MOOD"]);
    later.insert(second);
    let later = later.checked(&custom).unwrap();

    // The built-in mapping comes back without a secondary key that has a new owner.
    let mut reset = later.clone();
    reset.choose(Field::Label, vorbis, None);
    let reset = reset.checked(&later).unwrap();
    assert_eq!(
        keys(&reset, Field::Label, vorbis),
        ["LABEL", "ORGANIZATION"]
    );
    // The first built-in key has to be free.
    let mut reset = later.clone();
    reset.choose(Field::Mood, vorbis, None);
    assert_eq!(
        rejected(reset.checked(&later)),
        (
            Part::Keys(vorbis),
            "MOOD already stores the custom tag Second mood.".into()
        )
    );
}

#[test]
fn only_a_tag_that_is_stored_differently_is_rekeyed() {
    let before: Custom = [
        tag(1, "Shelf"),
        tag(2, "Rack"),
        tag(3, "Box"),
        tag(4, "Bin"),
        tag(5, "Crate"),
    ]
    .into_iter()
    .collect();
    let mut after = before.clone();
    let mut renamed = before.get(CustomId(1)).unwrap().clone();
    renamed.name = "Ledge".into();
    after.insert(renamed);
    let rack = Field::Custom(CustomId(2));
    after.choose(rack, Location::Vorbis, Some(written(&["RACK", "OTHER"])));
    after.choose(Field::Custom(CustomId(3)), Location::Mp4, None);
    after.remove(CustomId(4));
    after.insert(tag(6, "Bin"));
    // The same keys, but every edit writes all of them now.
    let label = ["LABEL", "PUBLISHER", "ORGANIZATION"];
    after.choose(Field::Label, Location::Vorbis, Some(written(&label)));
    assert_eq!(
        before.rekeyed(&after).collect::<Vec<_>>(),
        [Field::Label, rack, Field::Custom(CustomId(3))]
    );
    assert_eq!(before.rekeyed(&before).count(), 0);

    // In Vorbis comments a number's field can have the total too, so an edit of either depends on
    // the fields of both.
    let mut after = before.clone();
    let total = written(&["TRACKTOTAL", "MYTOTAL"]);
    after.choose(Field::TrackTotal, Location::Vorbis, Some(total));
    let rekeyed: Vec<_> = before.rekeyed(&after).collect();
    assert_eq!(rekeyed, [Field::TrackNumber, Field::TrackTotal]);
    let mut after = before.clone();
    after.choose(Field::DiscNumber, Location::Riff, Some(written(&["IDSC"])));
    let rekeyed: Vec<_> = before.rekeyed(&after).collect();
    assert_eq!(rekeyed, [Field::DiscNumber]);
}

#[test]
fn settled_definitions_leave_every_key_to_one_tag() {
    let vorbis = Location::Vorbis;
    let mut custom = Custom::default();
    let names = ["CATALOGNUMBER", "CATNO", "MOOD"];
    custom.choose(Field::CatalogNumber, vorbis, Some(written(&names)));
    custom.choose(Field::Subtitle, vorbis, Some(written(&["catno"])));
    let mut first = tag(1, "First");
    first.keys[vorbis as usize] = written(&["CATNO", "FIRST", "CATNO"]);
    custom.insert(first);
    let custom = custom.settled();
    assert_eq!(
        keys(&custom, Field::Custom(CustomId(1)), vorbis),
        ["CATNO", "FIRST"]
    );
    // Mood reads its own key, and the other one went to the custom tag.
    assert_eq!(
        keys(&custom, Field::CatalogNumber, vorbis),
        ["CATALOGNUMBER"]
    );
    assert_eq!(keys(&custom, Field::Mood, vorbis), ["MOOD"]);
    // A field that lost every chosen key has its built-in ones again.
    assert_eq!(custom.chosen(Field::Subtitle, vorbis), None);
    assert_eq!(custom.clone().settled(), custom);
}

#[test]
fn added_keys_follow_the_built_in_ones_and_become_chosen() {
    let mut custom = Custom::default();
    let vorbis = Location::Vorbis;
    custom.add_key(Field::Label, vorbis, " imprint ").unwrap();
    let label = [
        key("LABEL", Use::Write),
        key("PUBLISHER", Use::Update),
        key("ORGANIZATION", Use::Update),
        key("IMPRINT", Use::Write),
    ];
    assert_eq!(custom.chosen(Field::Label, vorbis).unwrap(), label);
    for (key, reason) in [
        ("Imprint", "IMPRINT is in the list already."),
        ("artist", "ARTIST already stores Artist."),
    ] {
        let refused = custom.add_key(Field::Label, vorbis, key);
        assert_eq!(refused, Err(reason.to_owned()));
    }
    assert_eq!(custom.to_vec(Field::Label, vorbis), label);
    assert_eq!(
        custom.other_owner(Field::Title, vorbis, "imprint"),
        Some(Field::Label)
    );
}

#[test]
fn one_definition_is_taken_from_another_set() {
    let mut other = Custom::default();
    other.insert(tag(3, "Shelf"));
    other
        .add_key(Field::Label, Location::Vorbis, "IMPRINT")
        .unwrap();
    other
        .add_key(Field::Mood, Location::Vorbis, "FEELING")
        .unwrap();
    let mut custom = Custom::default();
    custom.insert(tag(1, "Occasion"));
    custom.adopt(Field::Label, &other);
    custom.adopt(Field::Custom(CustomId(3)), &other);
    custom.adopt(Field::Custom(CustomId(1)), &other);
    let mut expected = other.clone();
    expected.choose(Field::Mood, Location::Vorbis, None);
    assert_eq!(custom, expected);
    custom.adopt(Field::Label, &Custom::default());
    assert_eq!(custom.chosen_keys().count(), 0);
}

#[test]
fn standard_fields_go_back_to_their_built_in_keys_where_those_are_free() {
    let vorbis = Location::Vorbis;
    let mut custom = Custom::default();
    for (field, key) in [
        // Two fields that swapped keys.
        (Field::Title, "ALBUM"),
        (Field::Album, "TITLE"),
        // One whose key a custom tag took, and one that has the key of that one.
        (Field::Mood, "FEELING"),
        (Field::Artist, "SINGER"),
        (Field::Composer, "ARTIST"),
        (Field::Genre, "STYLE"),
    ] {
        custom.choose(field, vorbis, Some(written(&[key])));
    }
    custom.choose(Field::Subtitle, Location::Id3, Some(written(&["TXXX:Sub"])));
    let mut shelf = tag(1, "Shelf");
    shelf.keys[vorbis as usize] = written(&["MOOD", "COMPOSER"]);
    custom.insert(shelf.clone());
    let custom = custom.checked(&Custom::default()).unwrap();

    let reset = custom.reset();
    assert_eq!(reset.get(CustomId(1)), Some(&shelf));
    let chosen: Vec<_> = reset.chosen_keys().map(|(field, ..)| field).collect();
    assert_eq!(chosen, [Field::Artist, Field::Composer, Field::Mood]);
    assert_eq!(reset.checked(&custom).unwrap(), reset);
    assert_eq!(reset.reset(), reset);
}

#[test]
fn fields_are_listed_in_the_order_of_the_user() {
    let mut custom = Custom::from_iter([tag(1, "Shelf"), tag(2, "Other")]);
    let usual: Vec<_> = custom.fields().collect();
    assert_eq!(custom.order(), usual);
    let [shelf, other, new] = [1, 2, 3].map(|id| Field::Custom(CustomId(id)));
    custom.move_field(usual.len() - 1, 0);
    assert_eq!(custom.order()[..2], [other, Field::Title]);
    assert_eq!(custom.fields().collect::<Vec<_>>(), usual);
    assert_eq!(custom.clone().checked(&Custom::default()).unwrap(), custom);

    // A changed tag stays where it is, and a new one comes last.
    let before = custom.clone();
    let mut renamed = custom.get(CustomId(2)).unwrap().clone();
    renamed.name = "Renamed".into();
    custom.insert(renamed);
    custom.insert(tag(3, "New"));
    assert_eq!(custom.order()[..2], [other, Field::Title]);
    assert_eq!(custom.order().last(), Some(&new));
    assert_eq!(before.rekeyed(&custom).count(), 0);
    custom.remove(CustomId(2));
    assert_eq!(custom.order()[0], Field::Title);
    assert!(custom.order().ends_with(&[shelf, new]));

    custom.reorder([new, shelf, other]);
    assert_eq!(
        custom.order()[..3],
        [Field::Title, Field::Artist, Field::Album]
    );
    assert!(custom.order().ends_with(&[new, shelf]));
    let reset = custom.reset();
    assert!(reset.fields().eq(reset.order().iter().copied()));
}
