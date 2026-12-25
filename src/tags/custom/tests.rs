use super::{super::field::TagGroup, *};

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
    custom
        .keys(field)
        .filter(|key| key.location == location)
        .map(|key| key.name.as_str())
        .collect()
}

/// Keys that every edit writes.
fn written(location: Location, keys: &[&str]) -> Vec<NativeKey> {
    keys.iter()
        .map(|&key| NativeKey::new(location, key))
        .collect()
}

/// A key with its use.
fn key(name: &str, usage: Use) -> NativeKey {
    NativeKey::new(Location::Vorbis, name).with(usage)
}

#[test]
fn a_name_fills_in_the_usual_keys() {
    let custom = with(&Custom::default(), tag(1, " Rating source ")).unwrap();
    let rating = custom.get(CustomId(1)).unwrap();
    assert_eq!(rating.name, "Rating source");
    assert_eq!(
        rating.keys,
        [
            NativeKey::new(Location::Id3, "TXXX:Rating source"),
            NativeKey::new(Location::Vorbis, "RATING SOURCE"),
            NativeKey::new(Location::Mp4, "----:com.apple.iTunes:Rating source"),
            NativeKey::new(Location::Ape, "Rating source"),
        ]
    );
    let unnamed = with(&Custom::default(), tag(1, "  "));
    assert_eq!(rejected(unnamed), (Part::Name, "Enter a name.".into()));
}

#[test]
fn keys_are_stored_the_way_the_format_writes_them() {
    let mut shelf = tag(1, "Shelf");
    shelf.keys = [
        written(Location::Id3, &["txxx:Shelf mark", "trso"]),
        written(Location::Vorbis, &["shelf", " Catalog shelf "]),
        written(Location::Riff, &["ishf"]),
    ]
    .concat();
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
            vec![],
            vec![],
            vec![],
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
        let key = custom.check_key(field, &NativeKey::new(location, text));
        assert_eq!(key.as_ref().map(|key| key.name.as_str()), Ok(stored));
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
                custom
                    .check_key(field, &NativeKey::new(location, text))
                    .is_err(),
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
        rack.keys = written(location, &["Rack", key]);
        with(&custom, rack)
    };
    assert_eq!(
        rejected(rack(Location::Ape, "SHELF")),
        (
            Part::Key(1),
            "SHELF already stores the custom tag Shelf.".into()
        )
    );
    // A chosen key takes precedence over a built-in one.
    for (location, text, owner) in [
        (Location::Vorbis, "totaltracks", Field::TrackTotal),
        (Location::Vorbis, "Mood", Field::Mood),
        (Location::Vorbis, "publisher", Field::Label),
        (Location::Ape, "album artist", Field::AlbumArtist),
    ] {
        assert_eq!(
            custom.other_owner(Field::Custom(CustomId(2)), location, text),
            Some(owner)
        );
    }
    let free = Field::Custom(CustomId(2));
    for (location, text, owner) in [
        (Location::Id3, "TXXX:barcode", "Barcode"),
        (Location::Id3, "tkey", "Key"),
        (Location::Id3, "TXXX:ReleaseDate", "Release date"),
        (Location::Mp4, "----:com.apple.iTunes:INITIALKEY", "Key"),
        (Location::Riff, "icop", "Copyright"),
    ] {
        let reason = custom
            .check_key(free, &NativeKey::new(location, text))
            .unwrap_err();
        let expected = format!("already stores {owner}.");
        assert!(reason.ends_with(&expected), "{reason}");
    }

    let mut rack = tag(2, "Rack");
    rack.keys.clear();
    let unstored = with(&custom, rack).unwrap();
    assert_eq!(unstored.chosen(free), Some(&[][..]));
    let twice = with(&custom, {
        let mut rack = tag(2, "Rack");
        rack.keys = written(Location::Vorbis, &["RACK", "rack"]);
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
    more.keys.push(NativeKey::new(Location::Vorbis, "FEELING"));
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
        later.choose(field, Some(written(location, keys)));
        later.checked(custom)
    };
    let names = ["CatalogNumber", "catno", "CATALOG NO"];
    let custom = choose(&built_in, number, vorbis, &names).unwrap();
    assert_eq!(
        keys(&custom, number, vorbis),
        ["CATALOGNUMBER", "CATNO", "CATALOG NO"]
    );
    assert_eq!(
        keys(&built_in, number, Location::Ape),
        ["CatalogNumber", "Catalog"]
    );

    // A chosen key belongs to the field, for custom tags and standard fields.
    let catno = custom.check_key(Field::Label, &NativeKey::new(vorbis, "CATNO"));
    let taken = "CATNO already stores Catalog number.";
    assert_eq!(catno.unwrap_err(), taken);
    assert_eq!(
        rejected(with(&custom, tag(1, "Catno"))),
        (Part::Key(1), taken.into())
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
            .check_key(Field::Album, &NativeKey::new(Location::Mp4, "©nam"))
            .is_err()
    );

    // Without any, only the library has its values. That is no way back to the built-in ones.
    let empty = choose(&built_in, number, vorbis, &[]).unwrap();
    assert_eq!(empty.chosen(number), Some(&[][..]));
    assert_eq!(empty.keys(number).count(), 0);
    assert_eq!(empty.clone().settled(), empty);
    assert_eq!(empty.with_built_in_keys(), built_in);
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
    custom.choose(Field::AlbumArtist, Some(keys));
    let custom = custom.checked(&Custom::default()).unwrap();
    let expected = [written, updated, read];
    assert_eq!(custom.chosen(Field::AlbumArtist).unwrap(), expected);
    // It belongs to the field as the others do.
    let taken = custom.check_key(Field::Artist, &NativeKey::new(vorbis, "album artist"));
    assert!(taken.is_err());
    assert!(
        Use::ALL
            .iter()
            .all(|usage| Use::from_code(usage.code()) == Some(*usage))
    );
}

#[test]
fn a_number_and_its_total_can_share_a_key_with_different_uses() {
    for usage in Use::ALL {
        let mut custom = Custom::default();
        for field in [Field::TrackNumber, Field::TrackTotal] {
            let key = NativeKey::new(Location::Id3, "TRCK");
            custom.choose(
                field,
                Some(vec![if field == Field::TrackNumber {
                    key
                } else {
                    key.with(usage)
                }]),
            );
        }
        let custom = custom.checked(&Custom::default()).unwrap();
        assert_eq!(custom.slots(Field::TrackNumber)[0].form, Form::Number);
        assert_eq!(custom.slots(Field::TrackTotal)[0].form, Form::Total);
        assert_eq!(custom.keys(Field::TrackTotal).next().unwrap().usage, usage);
    }
}

#[test]
fn picture_keys_on_another_tag_can_only_be_ignored_or_removed() {
    let mut custom = Custom::default();
    custom.choose(Field::Pictures, Some(Vec::new()));
    for (location, name) in [
        (Location::Id3, "APIC"),
        (Location::Mp4, "covr"),
        (Location::Vorbis, "METADATA_BLOCK_PICTURE"),
    ] {
        for usage in Use::ALL {
            let key = NativeKey::new(location, name).with(usage);
            assert_eq!(
                custom.check_key(Field::Mood, &key).is_ok(),
                matches!(usage, Use::Ignore | Use::Remove),
                "{key:?}"
            );
        }
    }
    let old = NativeKey::new(Location::Vorbis, "CoverArt").with(Use::Remove);
    let usual = NativeKey::new(Location::Vorbis, "METADATA_BLOCK_PICTURE").with(Use::Remove);
    assert_eq!(custom.check_key(Field::Mood, &old), Ok(usual));
}

#[test]
fn a_released_key_can_be_taken_but_not_given_back_twice() {
    let built_in = Custom::default();
    let vorbis = Location::Vorbis;
    let mut custom = built_in.clone();
    custom.choose(Field::Label, Some(written(vorbis, &["LABEL"])));
    custom.choose(Field::Mood, Some(written(vorbis, &["FEELING"])));
    let custom = custom.checked(&built_in).unwrap();
    let mut later = custom.clone();
    let mut publisher = tag(1, "House");
    publisher.keys = written(vorbis, &["PUBLISHER"]);
    later.insert(publisher);
    let mut second = tag(2, "Second mood");
    second.keys = written(vorbis, &["MOOD"]);
    later.insert(second);
    let later = later.checked(&custom).unwrap();

    // The built-in mapping comes back without a secondary key that has a new owner.
    let mut reset = later.clone();
    reset.choose(Field::Label, None);
    let mut reset = reset.checked(&later).unwrap();
    assert_eq!(
        keys(&reset, Field::Label, vorbis),
        ["LABEL", "ORGANIZATION"]
    );
    reset.choose(Field::Mood, None);
    let reset = reset.checked(&later).unwrap();
    assert!(!keys(&reset, Field::Mood, vorbis).contains(&"MOOD"));
    assert_eq!(
        reset.other_owner(Field::Mood, vorbis, "MOOD"),
        Some(Field::Custom(CustomId(2)))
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
    after.choose(rack, Some(written(Location::Vorbis, &["RACK", "OTHER"])));
    after.choose(Field::Custom(CustomId(3)), None);
    after.remove(CustomId(4));
    after.insert(tag(6, "Bin"));
    // The same keys, but every edit writes all of them now.
    let label = ["LABEL", "PUBLISHER", "ORGANIZATION"];
    after.choose(Field::Label, Some(written(Location::Vorbis, &label)));
    assert_eq!(
        before.rekeyed(&after).collect::<Vec<_>>(),
        [Field::Label, rack, Field::Custom(CustomId(3))]
    );
    assert_eq!(before.rekeyed(&before).count(), 0);

    // The total has its own list. It stays the second half of a key that the number has no more.
    let mut after = before.clone();
    let total = written(Location::Vorbis, &["TRACKTOTAL", "MYTOTAL"]);
    after.choose(Field::TrackTotal, Some(total));
    let rekeyed: Vec<_> = before.rekeyed(&after).collect();
    assert_eq!(rekeyed, [Field::TrackTotal]);
    let mut after = before.clone();
    after.choose(Field::DiscNumber, Some(written(Location::Riff, &["IDSC"])));
    let rekeyed: Vec<_> = before.rekeyed(&after).collect();
    assert_eq!(rekeyed, [Field::DiscNumber]);
}

#[test]
fn settled_definitions_leave_every_key_to_one_tag() {
    let vorbis = Location::Vorbis;
    let mut custom = Custom::default();
    let names = ["CATALOGNUMBER", "CATNO", "MOOD"];
    custom.choose(Field::CatalogNumber, Some(written(vorbis, &names)));
    custom.choose(Field::Subtitle, Some(written(vorbis, &["CATNO"])));
    let mut first = tag(1, "First");
    first.keys = written(vorbis, &["CATNO", "FIRST"]);
    custom.insert(first);
    let custom = custom.settled();
    assert_eq!(
        keys(&custom, Field::Custom(CustomId(1)), vorbis),
        ["CATNO", "FIRST"]
    );
    assert_eq!(
        keys(&custom, Field::CatalogNumber, vorbis),
        ["CATALOGNUMBER", "MOOD"]
    );
    assert!(!keys(&custom, Field::Mood, vorbis).contains(&"MOOD"));
    assert_eq!(custom.chosen(Field::Subtitle), Some(&[][..]));
    assert_eq!(custom.clone().settled(), custom);
}

/// A field without text, such as a picture, can only be ignored or removed, so it is not refused.
#[test]
fn added_keys_without_text_are_ignored() {
    let mut custom = Custom::default();
    custom.choose(Field::Pictures, Some(Vec::new()));
    custom.choose(Field::PrivateFrames, Some(Vec::new()));
    custom.insert(tag(1, "Cover"));
    let field = Field::Custom(CustomId(1));
    for (location, typed, stored) in [
        (Location::Id3, "apic", "APIC"),
        (Location::Id3, "PRIV", "PRIV"),
        (Location::Mp4, "covr", "covr"),
        (Location::Vorbis, "coverart", "METADATA_BLOCK_PICTURE"),
    ] {
        let key = NativeKey::new(location, typed);
        let checked = custom.check_new_key(field, &key);
        assert_eq!(
            checked,
            Ok(NativeKey::new(location, stored).with(Use::Ignore))
        );
    }
    let text = NativeKey::new(Location::Vorbis, "SHELF");
    assert_eq!(custom.check_new_key(field, &text), Ok(text.clone()));
    // Other reasons still count.
    let artist = NativeKey::new(Location::Vorbis, "ARTIST");
    let reason = "ARTIST already stores Artist.".to_owned();
    assert_eq!(custom.check_new_key(field, &artist), Err(reason));
    custom
        .add_key(field, &NativeKey::new(Location::Id3, "APIC"))
        .unwrap();
    let added = custom.keys(field).find(|key| key.name == "APIC");
    assert_eq!(added.map(|key| key.usage), Some(Use::Ignore));
}

/// The frames of user texts, web addresses, credits and musicians are fields with their
/// descriptions, which no tag can have alone. A field that could be read keeps its own reason.
#[test]
fn added_keys_without_text_still_follow_the_other_rules() {
    let mut custom = Custom::default();
    custom.insert(tag(1, "Other"));
    let field = Field::Custom(CustomId(1));
    for typed in ["TXXX", "wxxx", "TIPL", "IPLS", "TMCL", "TMCL:guitar"] {
        for usage in [Use::Write, Use::Ignore, Use::Remove] {
            let key = NativeKey::new(Location::Id3, typed).with(usage);
            let checked = custom.check_new_key(field, &key);
            assert!(checked.is_err(), "{typed} {usage:?}: {checked:?}");
        }
    }
    let lyrics = NativeKey::new(Location::Lyrics3, "INF").with(Use::Write);
    let reason = "The app cannot write Lyrics3 tags.".to_owned();
    assert_eq!(custom.check_new_key(field, &lyrics), Err(reason));
    custom.choose(Field::Pictures, Some(Vec::new()));
    custom
        .add_key(Field::Title, &NativeKey::new(Location::Id3, "APIC"))
        .unwrap();
    let apic = NativeKey::new(Location::Id3, "APIC");
    let reason = "APIC already stores Title.".to_owned();
    assert_eq!(custom.check_new_key(field, &apic), Err(reason));
}

#[test]
fn added_keys_follow_the_built_in_ones_and_become_chosen() {
    let mut custom = Custom::default();
    let vorbis = Location::Vorbis;
    custom
        .add_key(Field::Label, &NativeKey::new(vorbis, " imprint "))
        .unwrap();
    let label = [
        key("LABEL", Use::Write),
        key("IMPRINT", Use::Write),
        key("PUBLISHER", Use::Read),
        key("ORGANIZATION", Use::Read),
    ];
    assert_eq!(
        custom
            .chosen(Field::Label)
            .unwrap()
            .iter()
            .filter(|key| key.location == vorbis)
            .cloned()
            .collect::<Vec<_>>(),
        label
    );
    for (key, reason) in [
        ("Imprint", "IMPRINT is in the list already."),
        ("artist", "ARTIST already stores Artist."),
    ] {
        let refused = custom.add_key(Field::Label, &NativeKey::new(vorbis, key));
        assert_eq!(refused, Err(reason.to_owned()));
    }
    assert_eq!(
        custom
            .keys(Field::Label)
            .filter(|key| key.location == vorbis)
            .cloned()
            .collect::<Vec<_>>(),
        label
    );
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
        .add_key(Field::Label, &NativeKey::new(Location::Vorbis, "IMPRINT"))
        .unwrap();
    other
        .add_key(Field::Mood, &NativeKey::new(Location::Vorbis, "FEELING"))
        .unwrap();
    let mut custom = Custom::default();
    custom.insert(tag(1, "Occasion"));
    custom.adopt(Field::Label, &other);
    custom.adopt(Field::Custom(CustomId(3)), &other);
    custom.adopt(Field::Custom(CustomId(1)), &other);
    let mut expected = other.clone();
    expected.choose(Field::Mood, None);
    assert_eq!(custom, expected);
    custom.adopt(Field::Label, &Custom::default());
    assert_eq!(
        Field::ALL
            .into_iter()
            .filter(|&field| custom.chosen(field).is_some())
            .count(),
        0
    );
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
        custom.choose(field, Some(written(vorbis, &[key])));
    }
    custom.choose(Field::Subtitle, Some(written(Location::Id3, &["TXXX:Sub"])));
    let mut shelf = tag(1, "Shelf");
    shelf.keys = written(vorbis, &["MOOD", "COMPOSER"]);
    custom.insert(shelf.clone());
    let custom = custom.checked(&Custom::default()).unwrap();

    let reset = custom.with_built_in_keys();
    assert_eq!(reset.get(CustomId(1)), Some(&shelf));
    assert!(
        Field::ALL
            .into_iter()
            .all(|field| reset.chosen(field).is_none())
    );
    for (field, key) in [
        (Field::Artist, "ARTIST"),
        (Field::Title, "TITLE"),
        (Field::Album, "ALBUM"),
    ] {
        assert!(keys(&reset, field, vorbis).contains(&key));
    }
    assert!(!keys(&reset, Field::Mood, vorbis).contains(&"MOOD"));
    assert!(!keys(&reset, Field::Composer, vorbis).contains(&"COMPOSER"));
    assert_eq!(reset.checked(&custom).unwrap(), reset);
    assert_eq!(reset.with_built_in_keys(), reset);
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
    custom.reorder(Field::ALL);
    let reset = custom;
    assert!(reset.fields().eq(reset.order().iter().copied()));
}

/// Changing the use of a built-in field keeps its spelling and ownership. Lyrics3 has no writer.
#[test]
fn the_new_mappings_accept_each_use() {
    let before = Custom::default();
    for usage in Use::ALL {
        let mut custom = before.clone();
        let mut expected = Vec::new();
        for field in Field::ALL {
            if field != Field::ReleaseType && field < Field::ReplayGainTrackGain {
                continue;
            }
            let replay_gain = field.group() == Some(TagGroup::ReplayGain);
            let expected_use = |key: &NativeKey| {
                if key.is_binary() {
                    key.usage == Use::Ignore
                } else {
                    key.usage.writes() == replay_gain
                }
            };
            // Those have fields of the app besides those of other programs.
            if ![Field::ReleaseType, Field::Favorite, Field::Rating].contains(&field) {
                assert!(before.keys(field).all(expected_use), "{field:?}");
            }
            assert!(!field.shown_by_default());
            let keys = before.keys(field).cloned().map(|key| {
                if key.uses(field).contains(&usage) {
                    key.with(usage)
                } else {
                    key
                }
            });
            let keys: Vec<_> = keys.collect();
            assert!(!keys.is_empty(), "{field:?}");
            custom.choose(field, Some(keys.clone()));
            expected.push((field, keys));
        }
        let checked = custom.checked(&before).unwrap();
        for (field, keys) in expected {
            assert!(
                keys.iter()
                    .all(|key| checked.keys(field).any(|stored| key == stored)),
                "{field:?} {usage:?}"
            );
        }
    }
}

#[test]
fn bulk_choices_apply_to_every_selected_key_or_none() {
    let extra = Field::Custom(CustomId(77));
    let before = Custom::from_iter([CustomTag::named(CustomId(77), "Occasion")]);
    let mut custom = before.clone();
    let mixed = [Field::Rating, Field::Pictures, extra];
    for usage in [Use::Write, Use::Update] {
        assert!(custom.choose_for_all(&[Field::Label], usage).is_err());
    }
    for usage in [Use::Read, Use::Take] {
        let reason = custom.choose_for_all(&mixed, usage).unwrap_err();
        assert!(reason.contains("Rating") && reason.contains("Edit Tag…"));
    }
    assert_eq!(custom, before);
    custom.choose_for_all(&mixed, Use::Remove).unwrap();
    let custom = custom.checked(&before).unwrap();
    for field in mixed {
        assert!(custom.keys(field).all(|key| key.usage == Use::Remove));
        assert_eq!(custom.keys(field).len(), before.keys(field).len());
    }
    assert!(custom.keys(Field::Title).eq(before.keys(Field::Title)));
    let mut all = before.clone();
    all.choose_for_all(before.order(), Use::Remove).unwrap();
    let all = all.checked(&before).unwrap();
    for field in all.fields() {
        assert!(
            all.keys(field).all(|key| key.usage == Use::Remove),
            "{field:?}"
        );
    }
}

#[test]
fn picture_fields_only_offer_ignore_and_remove() {
    for key in Custom::default().keys(Field::Pictures) {
        for field in [Field::Pictures, Field::Custom(CustomId(1))] {
            assert_eq!(key.uses(field), [Use::Remove, Use::Ignore], "{key:?}");
        }
    }
}

#[test]
fn bulk_choices_require_at_least_one_field() {
    let mut custom = Custom::default();
    custom.choose(Field::Label, Some(Vec::new()));
    let reason = custom
        .choose_for_all(&[Field::Label], Use::Ignore)
        .unwrap_err();
    assert!(reason.contains("Label") && reason.contains("Edit Tag…"));
    for usage in Use::BULK {
        custom
            .choose_for_all(&[Field::Label, Field::Mood], usage)
            .unwrap();
        assert!(custom.keys(Field::Mood).all(|key| key.usage == usage));
        assert_eq!(custom.keys(Field::Label).len(), 0);
    }
}

#[test]
fn mapping_applies_to_the_whole_credit() {
    let mut custom = Custom::default();
    custom
        .choose_for_all(&[Field::Artist], Use::Remove)
        .unwrap();
    for field in [Field::ArtistNames, Field::ArtistSplit] {
        assert!(custom.keys(field).all(|key| key.usage == Use::Remove));
    }
}

#[test]
fn mapping_hides_groups_but_replay_gain_by_default() {
    let custom = Custom::default();
    let groups: BTreeSet<_> = custom.columns().filter_map(Field::group).collect();
    assert_eq!(groups, BTreeSet::from([TagGroup::ReplayGain]));
    assert!(custom.columns().any(|tag| tag == Field::Rating));
}

#[test]
fn the_frame_id_is_normalized_but_the_owner_is_exact() {
    let mut custom = Custom::default();
    let field = Field::PrivateFrames;
    let key = |name| NativeKey::new(Location::Id3, name);
    let at = custom.add_key(field, &key("priv:Tagger")).unwrap();
    assert_eq!(at, 0);
    assert_eq!(
        custom.keys(field).next(),
        Some(&key("PRIV:Tagger").with(Use::Ignore))
    );
    assert_eq!(
        custom.other_owner(Field::Title, Location::Id3, "PRIV:Tagger"),
        Some(field)
    );
    assert_eq!(
        custom.other_owner(Field::Title, Location::Id3, "PRIV:tagger"),
        None
    );
    assert!(custom.keys(field).last().unwrap().catch_all());
}

#[test]
fn named_owners_need_a_column_to_supply_values() {
    let custom = Custom::default();
    for field in [Field::PrivateFrames, Field::UniqueFileIds, Field::Pictures] {
        let key = NativeKey::new(Location::Id3, "PRIV:PeakValue");
        assert_eq!(key.uses(field), [Use::Remove, Use::Ignore]);
        assert_eq!(
            custom.check_new_key(field, &key).unwrap().usage,
            Use::Ignore
        );
    }
}

#[test]
fn owner_can_be_empty_but_not_contain_controls() {
    let custom = Custom::default();
    for id in ["PRIV", "POPM", "UFID", "RVA2"] {
        let key = NativeKey::new(Location::Id3, format!("{id}:"));
        let checked = custom.check_new_key(Field::Rating, &key).unwrap();
        assert_eq!(checked.usage, Use::Read);
        assert!(!checked.catch_all());
        let bad = NativeKey::new(Location::Id3, format!("{id}:a\nb"));
        assert!(
            custom
                .check_new_key(Field::Rating, &bad)
                .unwrap_err()
                .contains("owner")
        );
    }
}
