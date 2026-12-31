//! Ratings and favorites in the fields of the app and of other programs.

use super::{fields::seed_comments, *};
use crate::tags::{self, Field, NativeKey};

fn save(path: &Path, edits: &Fields, custom: &Custom) -> Result<Metadata> {
    tags::write(path, edits, custom)?;
    Ok(tags::read(path, custom)?)
}

/// By default, what other programs have neither counts nor changes.
#[test]
fn ratings_of_other_programs_stay_as_they_are() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    seed_comments(&path, &[("RATING", "80"), ("LOVE RATING", "L")])?;
    let before = read(&path)?;
    assert!(!before.fields.contains_key(&Field::Rating));
    assert!(!before.fields.contains_key(&Field::Favorite));
    let mut edits = edit(Field::Rating, "3.5");
    edits.extend(edit(Field::Favorite, "1"));
    let after = save(&path, &edits, &Custom::default())?;
    for (name, text) in [
        ("RATING", "80"),
        ("LOVE RATING", "L"),
        ("FMPS_RATING", "0.7"),
        ("MO_FAVORITE", "1"),
    ] {
        assert_eq!(vorbis(&after).get(name), [text]);
    }
    let edits = Fields::from([(Field::Rating, vec![]), (Field::Favorite, vec![])]);
    let after = save(&path, &edits, &Custom::default())?;
    assert_eq!(vorbis(&after).get("RATING"), ["80"]);
    assert!(!vorbis(&after).contains("FMPS_RATING"));
    assert!(!vorbis(&after).contains("MO_FAVORITE"));
    Ok(())
}

/// Once such a field is turned on, a save keeps the scale that it has.
#[test]
fn an_updated_rating_keeps_its_scale() -> Result<()> {
    for (stored, shown, written) in [
        ("80", Some("4"), "70"),
        ("4", Some("4"), "3.5"),
        ("0.5", Some("0.5"), "3.5"),
        ("0", None, "3.5"),
    ] {
        let (_dir, path) = fixture("flac")?;
        seed_comments(&path, &[("RATING", stored)])?;
        let mut custom = Custom::default();
        let mut keys: Vec<_> = custom.keys(Field::Rating).cloned().collect();
        let mut keys_of_file = keys
            .iter_mut()
            .filter(|key| key.location == Location::Vorbis);
        let key = keys_of_file.find(|key| key.name == "RATING").unwrap();
        key.usage = Use::Update;
        custom.choose(Field::Rating, Some(keys));
        let before = tags::read(&path, &custom)?;
        let rating = before.fields.get(&Field::Rating).map(|stars| &*stars[0]);
        assert_eq!(rating, shown, "{stored}");
        let after = save(&path, &edit(Field::Rating, "3.5"), &custom)?;
        assert_eq!(vorbis(&after).get("RATING"), [written], "{stored}");
        assert_eq!(vorbis(&after).get("FMPS_RATING"), ["0.7"], "{stored}");
        assert_eq!(after.fields[&Field::Rating], ["3.5"], "{stored}");
    }
    Ok(())
}

/// A rating that is only read goes into the field of the app with the next save.
#[test]
fn a_rating_that_is_only_read_is_stored_in_the_own_field_too() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    seed_comments(&path, &[("RATING", "90")])?;
    let mut custom = Custom::default();
    let keys = custom.keys(Field::Rating).cloned().map(|key| {
        let usage = if key.name == "RATING" {
            Use::Read
        } else {
            key.usage
        };
        key.with(usage)
    });
    let keys = keys.collect();
    custom.choose(Field::Rating, Some(keys));
    let after = save(&path, &edit(Title, "New"), &custom)?;
    assert_eq!(vorbis(&after).get("RATING"), ["90"]);
    assert_eq!(vorbis(&after).get("FMPS_RATING"), ["0.9"]);
    assert_eq!(after.fields[&Field::Rating], ["4.5"]);
    let after = save(&path, &edit(Field::Rating, "2"), &custom)?;
    assert_eq!(vorbis(&after).get("RATING"), ["90"]);
    assert_eq!(after.fields[&Field::Rating], ["2"]);
    Ok(())
}

/// Only the first of several ratings in a field counts. The issues list the others before a save takes
/// the field out.
#[test]
fn further_ratings_that_go_with_a_field_are_listed() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    seed_comments(&path, &[("RATING", "80"), ("RATING", "60")])?;
    let mut custom = Custom::default();
    let keys = custom.keys(Field::Rating).cloned();
    let keys = keys.map(|key| match &*key.name {
        "RATING" => key.with(Use::Take),
        _ => key,
    });
    let keys = keys.collect();
    custom.choose(Field::Rating, Some(keys));
    let data = tags::read(&path, &custom)?;
    assert_eq!(data.fields[&Field::Rating], ["4"]);
    let plan = plan(&data, &edit(Title, "New"), None).unwrap();
    let lost: Vec<_> = plan.lost.iter().map(|found| &found.values[..]).collect();
    assert_eq!(lost, [["60"]]);
    let after = save(&path, &edit(Title, "New"), &custom)?;
    assert_eq!(vorbis(&after).get("FMPS_RATING"), ["0.8"]);
    assert!(!vorbis(&after).contains("RATING"));
    Ok(())
}

/// 0 is no rating, and is as little in the way as other texts that the app does not show.
#[test]
fn no_stars_are_no_rating() -> Result<()> {
    for (name, text) in [("FMPS_RATING", "0"), ("FMPS_RATING", "0.0")] {
        let (_dir, path) = fixture("flac")?;
        seed_comments(&path, &[(name, text)])?;
        assert!(!read(&path)?.fields.contains_key(&Field::Rating));
        let after = save(&path, &edit(Title, "New"), &Custom::default())?;
        assert_eq!(vorbis(&after).get(name), [text]);
        let after = save(&path, &edit(Field::Rating, "3.5"), &Custom::default())?;
        assert_eq!(vorbis(&after).get(name), ["0.7"]);
        assert_eq!(after.fields[&Field::Rating], ["3.5"]);
    }
    Ok(())
}

/// The rating of an ID3 popularimeter moves to the field of the app if the user has a save take it.
#[test]
fn a_popularimeter_can_become_a_rating() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let popularimeter = frame(*b"POPM", 0, b"player\0\xc4\0\0\0\x05");
    seed_frames(&path, 4, &[popularimeter])?;
    assert!(!read(&path)?.fields.contains_key(&Field::Rating));
    // Each program has its own name in it, so the user chooses which one counts.
    let mut custom = Custom::default();
    let key = NativeKey::new(Location::Id3, "POPM:player").with(Use::Take);
    let keys = custom.keys(Field::Rating).cloned().chain([key]).collect();
    custom.choose(Field::Rating, Some(keys));
    let before = tags::read(&path, &custom)?;
    assert_eq!(before.fields[&Field::Rating], ["4"]);
    let after = save(&path, &edit(Title, "New"), &custom)?;
    assert_eq!(after.fields[&Field::Rating], ["4"]);
    let id3 = items(&after, Location::Id3);
    assert_eq!(id3.get("TXXX:FMPS_Rating"), ["0.8"]);
    assert!(!id3.contains("POPM:player"));
    Ok(())
}

#[test]
fn other_texts_are_no_ratings_or_favorites() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    let data = read(&path)?;
    for (field, value, valid) in [
        (Field::Rating, "0", false),
        (Field::Rating, "3.73", true),
        (Field::Rating, "5", true),
        (Field::Rating, "5.1", false),
        (Field::Rating, "-1", false),
        (Field::Rating, "good", false),
        (Field::Favorite, "1", true),
        (Field::Favorite, "0", false),
        (Field::Favorite, "yes", false),
    ] {
        let plan = plan(&data, &edit(field, value), None);
        assert_eq!(plan.is_ok(), valid, "{field:?} {value}");
    }
    Ok(())
}
