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

/// The keys that a tag does not ignore, but for those of the files that are always left to the app.
fn used(custom: &Custom, field: Field) -> Vec<&str> {
    custom
        .keys(field)
        .filter(|key| key.usage != Use::Ignore && !key.location.defaults_for_old_lists())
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

/// The same if it is left to the app.
fn default(name: &str, usage: Use) -> NativeKey {
    NativeKey {
        default: true,
        ..key(name, usage)
    }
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
            NativeKey::new(Location::Asf, "Rating source"),
            NativeKey::new(Location::MatroskaAudio, "RATING_SOURCE"),
            NativeKey::new(Location::MatroskaVideo, "RATING_SOURCE"),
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
        written(Location::MatroskaAudio, &["30: shelf ", "Shelf"]),
        written(Location::MatroskaVideo, &["50:Shelf: mark"]),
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
            vec!["30:SHELF", "SHELF"],
            vec!["50:SHELF: MARK"],
            vec![],
            vec!["ISHF"],
            vec![],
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
        (Field::LabelWebsite, Location::Id3, "wpub", "WPUB"),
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
    // A chosen key takes precedence over a default one.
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
        let expected = format!("already stores {owner}. Choose Ignore for it in that tag first.");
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
        used(&custom, number),
        ["CATALOGNUMBER", "CATNO", "CATALOG NO"]
    );
    // The other ones of the tag are only ignored.
    assert!(keys(&custom, number, vorbis).contains(&"LABELNO"));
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
    assert!(empty.chosen(number).is_some());
    assert_eq!(used(&empty, number), [""; 0]);
    assert_eq!(empty.clone().settled(), empty);
    assert_eq!(empty.with_default_keys(), built_in);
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
    let kept = custom.keys(Field::AlbumArtist);
    let kept = kept.filter(|key| key.usage != Use::Ignore && key.location == vorbis);
    assert!(kept.eq([&written, &updated, &read]));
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
        let slot = |field| {
            let mut slots = custom.slots(field).iter();
            slots.find(|slot| slot.key.name == "TRCK").unwrap()
        };
        assert_eq!(slot(Field::TrackNumber).form, Form::Number);
        assert_eq!(slot(Field::TrackTotal).form, Form::Total);
        assert_eq!(slot(Field::TrackTotal).key.usage, usage);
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
    let reason = "ARTIST already stores Artist. Choose Ignore for it in that tag first.".to_owned();
    assert_eq!(custom.check_new_key(field, &artist), Err(reason));
    custom
        .add_key(field, &NativeKey::new(Location::Id3, "APIC"))
        .unwrap();
    let added = custom.keys(field).find(|key| key.name == "APIC");
    assert_eq!(added.map(|key| key.usage), Some(Use::Ignore));
}

/// The frames of user texts, web addresses and credits are fields with their descriptions, which no
/// tag can have alone. Musicians are a field together. One that could be read keeps its own reason.
#[test]
fn added_keys_without_text_still_follow_the_other_rules() {
    let mut custom = Custom::default();
    custom.insert(tag(1, "Other"));
    let field = Field::Custom(CustomId(1));
    for typed in ["TXXX", "wxxx", "TIPL", "IPLS", "TMCL:guitar"] {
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
fn added_keys_follow_the_default_ones() {
    let mut custom = Custom::default();
    let vorbis = Location::Vorbis;
    custom
        .add_key(Field::Label, &NativeKey::new(vorbis, " imprint "))
        .unwrap();
    let label = [
        default("LABEL", Use::Write),
        key("IMPRINT", Use::Write),
        default("PUBLISHER", Use::Read),
        default("ORGANIZATION", Use::Read),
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
        (
            "artist",
            "ARTIST already stores Artist. Choose Ignore for it in that tag first.",
        ),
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
fn standard_fields_go_back_to_their_default_keys_where_those_are_free() {
    let vorbis = Location::Vorbis;
    let mut custom = Custom::default();
    for (field, own, other) in [
        // Two fields that swapped keys.
        (Field::Title, "TITLE", "ALBUM"),
        (Field::Album, "ALBUM", "TITLE"),
        // One whose key a custom tag took, and one that has the key of that one.
        (Field::Mood, "MOOD", "FEELING"),
        (Field::Artist, "ARTIST", "SINGER"),
        (Field::Composer, "COMPOSER", "ARTIST"),
        (Field::Genre, "GENRE", "STYLE"),
    ] {
        let keys = vec![key(other, Use::Write), key(own, Use::Ignore)];
        custom.choose(field, Some(keys));
    }
    custom.choose(Field::Subtitle, Some(written(Location::Id3, &["TXXX:Sub"])));
    let mut shelf = tag(1, "Shelf");
    shelf.keys = written(vorbis, &["MOOD", "COMPOSER"]);
    custom.insert(shelf.clone());
    let custom = custom.checked(&Custom::default()).unwrap();

    let reset = custom.with_default_keys();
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
    assert_eq!(reset.with_default_keys(), reset);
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
            let writable = matches!(
                field.group(),
                Some(TagGroup::ReplayGain | TagGroup::MusicBrainz)
            );
            let expected_use = |key: &NativeKey| {
                if key.is_binary() {
                    key.usage.writes() == (field == Field::Pictures && key.holds_picture())
                } else if field == Field::Lyrics {
                    let main = super::super::keys::own_key(field, key.location);
                    let own = main == Some(key.name.as_str());
                    key.usage == if own { Use::Write } else { Use::Read }
                } else {
                    key.usage.writes() == writable
                }
            };
            // Those have fields of the app besides those of other programs.
            let mixed = [
                Field::ReleaseType,
                Field::Favorite,
                Field::Rating,
                Field::Subtracks,
            ];
            if !mixed.contains(&field) {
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
        assert!(reason.contains("Rating") && reason.contains("Edit Tag"));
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

/// A picture is not read as a text or taken from another program, so there is nothing between.
#[test]
fn picture_fields_offer_to_write_remove_or_ignore() {
    for key in Custom::default().keys(Field::Pictures) {
        let (usage, offered) = if key.name == "COVERARTMIME" {
            (Use::Ignore, &[Use::Remove, Use::Ignore][..])
        } else {
            (Use::Write, &[Use::Write, Use::Remove, Use::Ignore][..])
        };
        assert_eq!(key.usage, usage, "{key:?}");
        assert_eq!(key.uses(Field::Pictures), offered, "{key:?}");
        let custom = Field::Custom(CustomId(1));
        assert_eq!(key.uses(custom), [Use::Remove, Use::Ignore], "{key:?}");
    }
}

/// Settings from before the app could write pictures.
#[test]
fn a_chosen_use_of_pictures_stays() {
    let before = Custom::default();
    for usage in [Use::Ignore, Use::Remove] {
        let mut custom = before.clone();
        custom.choose_for_all(&[Field::Pictures], usage).unwrap();
        let checked = custom.checked(&before).unwrap();
        assert!(checked.keys(Field::Pictures).all(|key| key.usage == usage));
    }
}

#[test]
fn bulk_choices_require_at_least_one_field() {
    let mut custom = Custom::default();
    custom.choose(Field::Label, Some(Vec::new()));
    let reason = custom
        .choose_for_all(&[Field::Label], Use::Ignore)
        .unwrap_err();
    assert!(reason.contains("Label") && reason.contains("Edit Tag"));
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
fn mapping_shows_replay_gain_and_musicbrainz_by_default() {
    let custom = Custom::default();
    let groups: BTreeSet<_> = custom.columns().filter_map(Field::group).collect();
    assert_eq!(
        groups,
        BTreeSet::from([TagGroup::ReplayGain, TagGroup::MusicBrainz])
    );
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

/// The keys of a field in Vorbis comments, each with its use.
fn uses(custom: &Custom, field: Field) -> Vec<(&str, Use, bool)> {
    let keys = custom.keys(field);
    keys.filter(|key| key.location == Location::Vorbis)
        .map(|key| (key.name.as_str(), key.usage, key.default))
        .collect()
}

/// These definitions with another use of one key.
fn set(custom: &mut Custom, field: Field, name: &str, usage: Use) {
    let mut keys: Vec<_> = custom.keys(field).cloned().collect();
    let mut found = keys.iter_mut();
    let id3 = name.starts_with("TXXX:");
    let location = if id3 { Location::Id3 } else { Location::Vorbis };
    let found = found.find(|key| key.is(location, name)).unwrap();
    *found = found.clone().with(usage);
    custom.choose(field, Some(keys));
}

#[test]
fn a_field_that_is_not_changed_follows_the_app() {
    let mut custom = Custom::default();
    let label = Field::Label;
    set(&mut custom, label, "PUBLISHER", Use::Update);
    assert_eq!(
        uses(&custom, label),
        [
            ("LABEL", Use::Write, true),
            ("PUBLISHER", Use::Update, false),
            ("ORGANIZATION", Use::Read, true),
        ]
    );
    // The same choice as the default one is still a choice.
    set(&mut custom, label, "PUBLISHER", Use::Read);
    assert_eq!(uses(&custom, label)[1], ("PUBLISHER", Use::Read, false));
    assert!(custom.chosen(label).is_some());
    let files = custom.rekeyed(&Custom::default()).count();
    assert_eq!(files, 0, "it does nothing else to files");
    custom.use_default(label, &key("PUBLISHER", Use::Read));
    assert_eq!(custom, Custom::default());
    // Only what the app has by default can follow it.
    custom.choose(
        label,
        Some(vec![
            default("LABEL", Use::Read),
            default("IMPRINT", Use::Write),
        ]),
    );
    let chosen = [("IMPRINT", Use::Write, false), ("LABEL", Use::Read, false)];
    assert_eq!(uses(&custom, label), chosen);
}

/// Whatever was chosen before in which order, and in which order it is taken back.
#[test]
fn fields_go_back_to_their_places() {
    let field = Field::ReleaseDate;
    let names: Vec<_> = uses(&Custom::default(), field)
        .into_iter()
        .map(|(name, ..)| name.to_owned())
        .collect();
    assert!(names.len() >= 5);
    // A generator of numbers that are the same each time.
    let mut state = 7_usize;
    let mut next = |count: usize| {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345) % (1 << 31);
        (state >> 8) % count
    };
    for _ in 0..300 {
        let mut custom = Custom::default();
        for _ in 0..next(12) {
            let name = &names[next(names.len())];
            if next(4) == 0 {
                custom.use_default(field, &key(name, Use::Read));
            } else {
                set(&mut custom, field, name, Use::ALL[next(6)]);
            }
        }
        let mut left = names.clone();
        while !left.is_empty() {
            let name = left.remove(next(left.len()));
            custom.use_default(field, &key(&name, Use::Read));
        }
        assert_eq!(custom, Custom::default());
    }
}

#[test]
fn every_part_of_a_tag_is_changed_with_one() {
    let mut custom = Custom::default();
    custom
        .add_key(Field::ArtistNames, &key("CREDITS", Use::Write))
        .unwrap();
    for part in Field::Artist.panels() {
        assert!(custom.chosen(part).is_some(), "{part:?}");
    }
    assert_eq!(custom.chosen(Field::AlbumArtist), None);
    custom.reset(&[Field::Artist, Field::Custom(CustomId(1))]);
    assert_eq!(custom, Custom::default());
}

#[test]
fn old_lists_get_the_windows_media_defaults_without_changing_any_other_keys() {
    let mut before = Custom::default();
    let old = Field::ALL.map(|field| {
        let keys = built_in(field)
            .iter()
            .filter(|key| key.location != Location::Asf);
        let mut keys: Vec<_> = keys.cloned().collect();
        if let Some(first) = keys.first_mut() {
            first.default = false;
            first.usage = Use::Ignore;
        }
        (field, keys)
    });
    before.choose_many(old.clone());
    let after = before.completed();
    for (field, old) in old {
        let (windows, others): (Vec<_>, Vec<_>) = after
            .keys(field)
            .partition(|key| key.location == Location::Asf);
        let expected = built_in(field)
            .iter()
            .filter(|key| key.location == Location::Asf);
        assert!(windows.into_iter().eq(expected), "{field:?}");
        assert!(others.into_iter().eq(&old), "{field:?}");
    }
    assert_eq!(after.completed(), after);
}

/// An earlier version did not have these fields, or its user could take them out.
#[test]
fn a_changed_list_gets_new_fields_without_a_change_to_files() {
    let label = Field::Label;
    let old = |lists: &[(Field, &[NativeKey])], remove: bool| {
        let mut custom = Custom::default();
        let lists = lists.iter().map(|(field, keys)| (*field, keys.to_vec()));
        custom.choose_many(lists);
        let mut rules = custom.rules().clone();
        rules.remove_unmapped = remove;
        custom.set_rules(rules);
        custom
    };
    let list = [
        key("ORGANIZATION", Use::Write),
        default("LABEL", Use::Write),
        key("IMPRINT", Use::Read),
    ];
    for (remove, usage) in [(false, Use::Ignore), (true, Use::Remove)] {
        let before = old(&[(label, &list)], remove);
        let custom = before.completed();
        assert_eq!(
            uses(&custom, label),
            [
                ("ORGANIZATION", Use::Write, false),
                ("LABEL", Use::Write, true),
                ("PUBLISHER", usage, false),
                ("IMPRINT", Use::Read, false),
            ]
        );
        // Older lists cannot say anything about the files that the app did not know then.
        let (new, others): (Vec<_>, Vec<_>) = custom
            .keys(label)
            .partition(|key| key.location.defaults_for_old_lists());
        let usual = built_in(label).iter();
        let (usual_new, usual): (Vec<_>, Vec<_>) =
            usual.partition(|key| key.location.defaults_for_old_lists());
        assert!(new == usual_new && !new.is_empty());
        let unlisted = others.iter().filter(|key| key.usage == usage).count();
        assert_eq!(unlisted, usual.len() - 2);
        assert_eq!(custom.completed(), custom);
        assert_eq!(uses(&custom, Field::Mood), uses(&before, Field::Mood));
    }
    assert_eq!(Custom::default().completed(), Custom::default());

    // One that another tag has stays with that, which decides what happens to it.
    let total = [key("TRACKTOTAL", Use::Write)];
    let custom = old(&[(Field::TrackTotal, &total)], true).completed();
    let shared = uses(&custom, Field::TrackTotal);
    assert!(
        shared.contains(&("TRACKNUMBER", Use::Ignore, false)),
        "{shared:?}"
    );
    assert!(shared.contains(&("TOTALTRACKS", Use::Remove, false)));
}

/// The app has one use for a key of the release tags. A list of an earlier version can lack it, so
/// that its tag had no value from there, although the others did.
#[test]
fn a_shared_key_that_a_list_lacked_is_not_read_for_its_tag() {
    use Field::{Medium, ReleaseStatus, ReleaseType};
    let shared = |custom: &Custom, field| {
        let mut keys = uses(custom, field).into_iter();
        let (_, usage, default) = keys.find(|(name, ..)| *name == "RELEASE_TYPE").unwrap();
        (usage, default)
    };
    let kind = vec![key("RELEASETYPE", Use::Write)];
    // A longer list has other fields that it shares, which the tags without a list then follow.
    let mut longer = built_in(ReleaseType).to_vec();
    longer.retain(|key| !key.is(Location::Vorbis, "RELEASE_TYPE"));
    let usages = [None, Some(Use::Take), Some(Use::Remove), Some(Use::Ignore)];
    let cases = usages.map(|usage| [(&kind, usage), (&longer, usage)]);
    for (kind, usage) in cases.into_iter().flatten() {
        let mut before = Custom::default();
        let medium = usage.map(|usage| (Medium, vec![key("RELEASE_TYPE", usage)]));
        let lists = [(ReleaseType, kind.clone())].into_iter().chain(medium);
        // The index did not say yet which of them are left to the app.
        let lists = lists.map(|(field, keys)| {
            let stored = keys.into_iter().map(|key| {
                let usage = key.usage;
                key.with(usage)
            });
            (field, stored.collect())
        });
        before.choose_many(lists);
        let before = before.with_shared_uses();
        let mut custom = before.clone().with_defaults_recognized().completed();
        let others = usage.map_or((Use::Read, true), |usage| (usage, false));
        assert_eq!(shared(&custom, ReleaseType), (Use::Ignore, false));
        assert_eq!(shared(&custom, Medium), others);
        assert_eq!(shared(&custom, ReleaseStatus), others);
        assert_eq!(custom.completed(), custom);
        let mut stored = Custom::default();
        let lists = [ReleaseType, ReleaseStatus, Medium].into_iter();
        let lists = lists.filter_map(|field| Some((field, custom.chosen(field)?.to_vec())));
        stored.choose_many(lists);
        assert_eq!(stored, custom, "it is the same when read again");

        // A change of another field leaves that as it is, and one of this field is for all.
        set(&mut custom, ReleaseType, "RELEASETYPE", Use::Read);
        assert_eq!(shared(&custom, Medium), others);
        set(&mut custom, ReleaseType, "RELEASE_TYPE", Use::Remove);
        for field in [ReleaseType, ReleaseStatus, Medium] {
            assert_eq!(shared(&custom, field), (Use::Remove, false));
        }
        custom.reset(&[ReleaseType]);
        assert_eq!(shared(&custom, Medium), (Use::Read, true));
        assert_eq!(custom.chosen(ReleaseStatus), None);
    }
}

/// The user picks the use for all fields of the tag, also for those that have it there already.
#[test]
fn a_choice_for_all_fields_goes_for_the_tags_that_share_them() {
    use Field::{Medium, ReleaseStatus, ReleaseType};
    let mut custom = Custom::default();
    let status = vec![key("RELEASE_TYPE", Use::Remove)];
    custom.choose_many([(ReleaseType, Vec::new()), (ReleaseStatus, status)]);
    let custom = custom.with_shared_uses().completed();
    let shared = |custom: &Custom| {
        [ReleaseType, ReleaseStatus, Medium].map(|field| {
            let mut keys = uses(custom, field).into_iter();
            keys.find(|(name, ..)| *name == "RELEASE_TYPE").unwrap().1
        })
    };
    assert_eq!(shared(&custom), [Use::Ignore, Use::Remove, Use::Remove]);
    let mut ignored = custom.clone();
    ignored.choose_for_all(&[ReleaseType], Use::Ignore).unwrap();
    assert_eq!(shared(&ignored), [Use::Ignore; 3]);
    let mut reset = custom.clone();
    reset.reset(&[ReleaseType]);
    assert_eq!(shared(&reset), [Use::Read; 3]);
}

/// A field for the data of one owner was part of the rest before.
#[test]
fn a_new_field_of_an_owner_goes_on_as_the_rest_did() {
    let field = Field::MbRecordingId;
    let owner = built_in(field).iter().find(|key| key.family().is_some());
    let owner = owner.expect("ID3 has it with an owner");
    let family = owner.family().unwrap();
    let mut before = Custom::default();
    before.choose_many([(field, vec![key("MUSICBRAINZ_TRACKID", Use::Write)])]);
    let rest = Field::ALL.into_iter().find(|&rest| {
        let mut keys = before.keys(rest);
        keys.any(|key| key.catch_all() && key.name == family)
    });
    let rest = rest.expect("a tag has the rest");
    let of_owner = |custom: &Custom| {
        let mut keys = custom.keys(field);
        keys.find(|key| key.same(owner)).map(|key| key.usage)
    };
    assert_eq!(of_owner(&before.completed()), Some(Use::Ignore));
    before.choose_for_all(&[rest], Use::Remove).unwrap();
    assert_eq!(of_owner(&before.completed()), Some(Use::Remove));
}

/// A default field cannot be taken out of its tag, so a tag that ignores it gives it away.
#[test]
fn an_ignored_field_is_free_for_another_tag() {
    let mut custom = Custom::default();
    custom.insert(tag(1, "Imprint"));
    let own = Field::Custom(CustomId(1));
    let publisher = key("PUBLISHER", Use::Write);
    for usage in [Use::Read, Use::Remove] {
        set(&mut custom, Field::Label, "PUBLISHER", usage);
        assert!(custom.clone().add_key(own, &publisher).is_err());
    }
    set(&mut custom, Field::Label, "PUBLISHER", Use::Ignore);
    let before = custom.clone();
    custom.add_key(own, &publisher).unwrap();
    let custom = custom.checked(&before).unwrap();
    let label = |custom: &Custom| -> Vec<String> {
        let keys = keys(custom, Field::Label, Location::Vorbis);
        keys.into_iter().map(str::to_owned).collect()
    };
    assert_eq!(label(&custom), ["LABEL", "ORGANIZATION"]);
    assert_eq!(custom.clone().settled(), custom);
    assert_eq!(custom.completed(), custom);

    // Another change of the tag does not touch it, and it comes back when the other one has gone.
    let mut later = custom.clone();
    set(&mut later, Field::Label, "ORGANIZATION", Use::Ignore);
    later.remove(CustomId(1));
    let ignored = |name| (name, Use::Ignore, false);
    assert_eq!(
        uses(&later, Field::Label)[1..],
        [ignored("PUBLISHER"), ignored("ORGANIZATION")]
    );
}

/// The app ignores ratings of other programs by itself, which is no choice to give them away.
#[test]
fn a_choice_for_all_fields_is_one_for_each() {
    let mut custom = Custom::from_iter([tag(1, "Stars")]);
    let stars = Field::Custom(CustomId(1));
    let rating = key("RATING", Use::Write);
    assert!(custom.clone().add_key(stars, &rating).is_err());
    custom
        .choose_for_all(&[Field::Rating], Use::Ignore)
        .unwrap();
    assert!(custom.keys(Field::Rating).all(|key| !key.default));
    custom.add_key(stars, &rating).unwrap();
}

#[test]
fn a_refusal_names_the_field_that_is_in_the_way() {
    let mut custom = Custom::from_iter([tag(1, "Stars")]);
    let stars = Field::Custom(CustomId(1));
    let rating = NativeKey::new(Location::Id3, "TXXX:RATING");
    for (chosen, refusing) in [
        ("TXXX:RATING", Some("TXXX:Rating")),
        ("TXXX:Rating", Some("TXXX:rating")),
        ("TXXX:rating", None),
    ] {
        set(&mut custom, Field::Rating, chosen, Use::Ignore);
        let added = custom.clone().add_key(stars, &rating);
        let refusal = refusing.map(|name| {
            format!("{name} already stores Rating. Choose Ignore for it in that tag first.")
        });
        assert_eq!(added.err(), refusal);
    }
}

/// Every change was fine by itself, and so is what they lead to together.
#[test]
fn a_given_field_stays_when_the_page_is_reset_before_it_is_applied() {
    let before = Custom::default();
    let own = Field::Custom(CustomId(1));
    let mut custom = before.clone();
    set(&mut custom, Field::Label, "PUBLISHER", Use::Ignore);
    custom.insert(tag(1, "Imprint"));
    custom.add_key(own, &key("PUBLISHER", Use::Write)).unwrap();
    let custom = custom.checked(&before).unwrap().with_default_keys();
    assert_eq!(custom.chosen(Field::Label), None);
    let applied = custom.checked_together(&before).unwrap();
    assert_eq!(applied, custom);
    let owner = applied.other_owner(Field::Mood, Location::Vorbis, "PUBLISHER");
    assert_eq!(owner, Some(own));

    // ID3 can have another field that only differs in case.
    let mut custom = before.clone();
    custom
        .choose_for_all(&[Field::Rating], Use::Ignore)
        .unwrap();
    custom.insert(tag(1, "Stars"));
    let stars = NativeKey::new(Location::Id3, "TXXX:RATING");
    custom.add_key(own, &stars).unwrap();
    let custom = custom.checked(&before).unwrap().with_default_keys();
    assert_eq!(custom.checked_together(&before), Ok(custom.clone()));

    // Two tags of the user still cannot have the same field.
    let mut twice = custom.clone();
    let mut other = tag(2, "Press");
    other.keys = vec![stars];
    twice.insert(other);
    assert!(twice.checked_together(&before).is_err());
}

#[test]
fn only_standard_tags_have_defaults() {
    let custom = Custom::from_iter([tag(1, "Shelf")]);
    let shelf = Field::Custom(CustomId(1));
    assert_eq!(custom.check_defaults(&[Field::Title, Field::Mood]), Ok(()));
    assert_eq!(
        custom.check_defaults(&[Field::Title, shelf]).unwrap_err(),
        "Shelf is a custom tag, which has no defaults."
    );
    for key in custom.keys(shelf) {
        assert_eq!(key.usual(shelf), None);
        assert!(!key.default);
    }
}

#[test]
fn added_subtrack_fields_start_read_only_and_keep_their_owner() {
    let field = Field::Subtracks;
    let before = Custom::default();
    let mut custom = before.clone();
    let key = NativeKey::new(Location::Vorbis, "TRACK_LIST");
    let place = custom.add_key(field, &key).unwrap();
    let custom = custom.checked(&before).unwrap();
    assert!(!custom.lists_alike(&before));
    let added = custom.keys(field).nth(place).unwrap();
    assert_eq!(added.usage, Use::Read);
    assert_eq!(added.uses(field), &Use::ALL[1..]);
    let mut taken = with(&before, tag(1, "Songs")).unwrap();
    taken.add_key(Field::Custom(CustomId(1)), &key).unwrap();
    assert!(taken.add_key(field, &key).unwrap_err().contains("Songs"));
    assert!(taken.lists_alike(&before));
}

#[test]
fn chapter_fields_cannot_also_hold_lists_of_subtracks() {
    let mut custom = Custom::default();
    for name in ["CHAPTER001", "chapter002name"] {
        let key = NativeKey::new(Location::Vorbis, name);
        assert!(custom.add_key(Field::Subtracks, &key).is_err(), "{name}");
    }
}

#[test]
fn added_lists_only_offer_uses_the_field_accepts() {
    let field = Field::Subtracks;
    let mut custom = Custom::default();
    let key = NativeKey::new(Location::Lyrics3, "INF");
    let place = custom.add_key(field, &key).unwrap();
    let added = custom.keys(field).nth(place).unwrap();
    assert_eq!(added.uses(field), Use::BULK);
    for key in custom.keys(field) {
        for &usage in key.uses(field) {
            Custom::normalized(field, &key.clone().with(usage)).unwrap();
        }
    }
}
