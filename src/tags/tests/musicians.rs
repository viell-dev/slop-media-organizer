//! The list of musicians in ID3, which **Performer** shows with their instruments.

use std::fs;

use super::{
    Result, contains, fields::save as save_field, fixture, frame, items, payload, seed_frames,
    settings,
};
use crate::tags::{
    self, Custom, Error,
    Field::{self, Performer, Title},
    Fields, Found, Id3Version, Location, Metadata, NativeKey, Preview, SaveChange, TagKind, Use,
    plan,
    save::Change,
};

const LIST: &str = "TMCL";

/// The definitions with this list as the only field that **Performer** has.
fn alone(version: Id3Version) -> Custom {
    let mut custom = settings(|rules| rules.id3 = version);
    let list = NativeKey::new(Location::Id3, LIST);
    custom.choose(Performer, Some(vec![list]));
    custom.checked(&Custom::default()).unwrap()
}

/// The frame with these instruments and names.
fn list(flags: u16, musicians: &[(&str, &str)]) -> Vec<u8> {
    let texts = musicians.iter().flat_map(|(what, name)| [*what, *name]);
    let texts: Vec<_> = texts.collect();
    frame(
        *b"TMCL",
        flags,
        format!("\x03{}", texts.join("\0")).as_bytes(),
    )
}

fn stored(data: &Metadata) -> Vec<&str> {
    items(data, Location::Id3).get(LIST)
}

fn text(name: &str) -> Vec<u8> {
    frame(*b"TXXX", 0, format!("\x03PERFORMER\0{name}").as_bytes())
}

#[test]
fn musicians_are_performers_in_every_format() -> Result<()> {
    let alone = alone(Id3Version::V4);
    for ext in ["mp3", "aac", "tta", "wav", "aiff", "dsf", "dff"] {
        let (_dir, path) = fixture(ext)?;
        let audio = payload(ext, &fs::read(&path)?).to_vec();
        let write = |values: &[&str]| {
            let values = values.iter().map(|&value| value.to_owned()).collect();
            tags::write(&path, &Fields::from([(Performer, values)]), &alone)
        };
        write(&["Nora Vale (guitar)", "Dvořák"])?;
        let data = super::read(&path)?;
        assert_eq!(
            stored(&data),
            ["guitar\0Nora Vale", "performer\0Dvořák"],
            "{ext}"
        );
        assert_eq!(data.fields[&Performer], ["Nora Vale (guitar)", "Dvořák"]);

        // The field that the app writes gets the same people.
        let data = save_field(&path, Performer, &["Dvořák", "Tom Reed (bass)"])?;
        assert_eq!(data.fields[&Performer], ["Dvořák", "Tom Reed (bass)"]);
        assert_eq!(
            stored(&data),
            ["performer\0Dvořák", "bass\0Tom Reed"],
            "{ext}"
        );
        assert_eq!(
            items(&data, Location::Id3).get("TXXX:PERFORMER"),
            ["Dvořák", "Tom Reed (bass)"]
        );
        let data = save_field(&path, Performer, &[])?;
        assert!(!data.fields.contains_key(&Performer), "{ext}");
        assert_eq!(payload(ext, &fs::read(&path)?), audio);
    }
    Ok(())
}

/// A file only gets the list if the user wants it.
#[test]
fn a_file_without_the_list_stays_without_it() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let data = save_field(&path, Performer, &["Nora Vale (guitar)"])?;
    assert_eq!(stored(&data), [""; 0]);
    assert_eq!(
        items(&data, Location::Id3).get("TXXX:PERFORMER"),
        ["Nora Vale (guitar)"]
    );
    Ok(())
}

#[test]
fn musicians_without_an_edit_stay_as_they_are() -> Result<()> {
    let musicians = [
        ("Performer", "Tom (Junior)"),
        ("guitar", "Nora Vale"),
        ("", "Ann"),
        ("drums", ""),
        ("guitar", "Kim"),
    ];
    let before = list(0, &musicians);
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 4, std::slice::from_ref(&before))?;
    let shown = ["Tom (Junior)", "Nora Vale (guitar)", "Ann", "Kim (guitar)"];
    assert_eq!(super::read(&path)?.fields[&Performer], shown);
    let data = save_field(&path, Title, &["New"])?;
    assert_eq!(data.fields[&Performer], shown);
    assert!(contains(&fs::read(&path)?, &before));

    let edited = ["Kim (guitar)", "Tom (Junior)", "Nora Vale (piano)", "Ann"];
    let data = save_field(&path, Performer, &edited)?;
    assert_eq!(data.fields[&Performer], edited);
    assert_eq!(
        stored(&data),
        [
            "guitar\0Kim",
            "Performer\0Tom (Junior)",
            "piano\0Nora Vale",
            "\0Ann"
        ]
    );
    Ok(())
}

/// The text field comes first, and a save makes the list the same, which **Info** shows.
#[test]
fn the_text_field_decides_about_the_list() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let frames = [text("Nora Vale"), list(0, &[("bass", "Tom Reed")])];
    seed_frames(&path, 4, &frames)?;
    let data = super::read(&path)?;
    assert_eq!(data.fields[&Performer], ["Nora Vale"]);
    let edits = super::edit(Title, "New");
    let planned = plan(&data, &edits, None)?;
    let preview = Preview::new(&data, &edits, None, Some(&planned));
    let change = SaveChange::Field {
        kind: TagKind::Id3v24,
        tag: Some((Performer, "Performer".into())),
        key: LIST.into(),
        before: vec!["Tom Reed (bass)".into()],
        after: vec!["Nora Vale".into()],
    };
    assert_eq!(preview.other, [change]);
    let data = save_field(&path, Title, &["New"])?;
    assert_eq!(stored(&data), ["performer\0Nora Vale"]);
    Ok(())
}

/// ID3v2.3 only has a list of all people, which does not say who is a musician.
#[test]
fn id3v23_keeps_the_performers_as_text() -> Result<()> {
    let musicians = [("Guitar", "Nora Vale"), ("performer", "Tom (Junior)")];
    let shown = ["Nora Vale (Guitar)", "Tom (Junior)"];
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 4, &[list(0, &musicians)])?;
    let custom = settings(|rules| rules.id3 = Id3Version::V3);
    let data = tags::read(&path, &custom)?;
    assert_eq!(data.fields[&Performer], shown);
    let edits = super::edit(Title, "New");
    let planned = plan(&data, &edits, None)?;
    assert_eq!(planned.lost, []);
    let preview = Preview::new(&data, &edits, None, Some(&planned));
    assert!(
        !preview.other.iter().any(|change| matches!(
            change,
            SaveChange::Field { key, .. } if key != "TXXX:PERFORMER"
        )),
        "{:?}",
        preview.other
    );
    Change::new(&data, planned).save(&path)?;
    let data = tags::read(&path, &custom)?;
    let after = items(&data, Location::Id3);
    assert_eq!(after.get("TIPL:Guitar"), ["Nora Vale"]);
    assert_eq!(after.get("TIPL:performer"), ["Tom (Junior)"]);
    assert_eq!(after.get("TXXX:PERFORMER"), [shown.join("; ")]);
    assert!(!after.contains(LIST));

    // The list alone cannot take them.
    let alone = alone(Id3Version::Same);
    let edits = super::edit(Performer, "Ann (drums)");
    let result = tags::write(&path, &edits, &alone);
    let Err(Error::InvalidValue { reason, .. }) = result else {
        panic!("{result:?}");
    };
    assert_eq!(reason, "ID3v2.3 has no list for the musicians alone");
    Ok(())
}

/// Some programs write the list to a tag of ID3v2.3 nevertheless.
#[test]
fn a_list_in_id3v23_is_read_and_goes_with_an_edit() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let list = frame(*b"TMCL", 0, b"\0guitar\0Nora Vale\0bass\0Tom Reed\0");
    seed_frames(&path, 3, std::slice::from_ref(&list))?;
    let shown = ["Nora Vale (guitar)", "Tom Reed (bass)"];
    assert_eq!(super::read(&path)?.fields[&Performer], shown);
    save_field(&path, Title, &["New"])?;
    assert!(contains(&fs::read(&path)?, &list));
    let data = save_field(&path, Performer, &["Ann (drums)"])?;
    assert_eq!(data.fields[&Performer], ["Ann (drums)"]);
    assert_eq!(stored(&data), [""; 0]);

    // As ID3v2.4 it is a list like others.
    seed_frames(&path, 3, &[list])?;
    let custom = Custom::default();
    tags::write(&path, &super::edit(Performer, "Ann (drums)"), &custom)?;
    assert_eq!(stored(&super::read(&path)?), ["drums\0Ann"]);
    Ok(())
}

/// What goes without a tag is shown with the instruments too.
#[test]
fn a_list_that_no_tag_has_goes_with_the_unmapped_fields() -> Result<()> {
    let mut custom = settings(|rules| rules.remove_unmapped = true);
    let others = custom.keys(Performer).filter(|key| key.name != LIST);
    custom.choose(Performer, Some(others.cloned().collect()));
    let (_dir, path) = fixture("mp3")?;
    seed_frames(
        &path,
        4,
        &[list(0, &[("guitar", "Nora Vale"), ("bass", "Tom")])],
    )?;
    let data = tags::read(&path, &custom)?;
    assert!(!data.fields.contains_key(&Performer));
    let shown = vec!["Nora Vale (guitar)".to_owned(), "Tom (bass)".into()];
    let mut unrelated = data.in_file().unrelated(Performer);
    assert_eq!(
        unrelated.next(),
        Some((
            TagKind::Id3v24,
            LIST,
            shown.iter().map(|text| text.as_str().into()).collect()
        ))
    );
    let edits = super::edit(Title, "New");
    let planned = plan(&data, &edits, None)?;
    let lost = Found {
        tag: TagKind::Id3v24,
        name: LIST.into(),
        values: shown.clone(),
    };
    assert_eq!(planned.lost, [lost]);
    let preview = Preview::new(&data, &edits, None, Some(&planned));
    let change = SaveChange::Field {
        kind: TagKind::Id3v24,
        tag: None,
        key: LIST.into(),
        before: shown,
        after: Vec::new(),
    };
    assert_eq!(preview.other, [change]);
    Ok(())
}

#[test]
fn a_read_only_list_refuses_an_edit() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 4, &[list(0x1000, &[("guitar", "Nora Vale")])])?;
    let before = fs::read(&path)?;
    let result = save_field(&path, Performer, &["Ann"]);
    assert!(matches!(result, Err(Error::ReadOnly(TagKind::Id3v24))));
    assert_eq!(fs::read(&path)?, before);
    save_field(&path, Title, &["New"])?;
    Ok(())
}

/// Any tag can have the list if **Performer** leaves it alone.
#[test]
fn another_tag_can_have_the_list() -> Result<()> {
    let mut custom = Custom::default();
    let mut keys: Vec<_> = custom.keys(Performer).cloned().collect();
    let own = keys.iter_mut().find(|key| key.name == LIST).unwrap();
    *own = own.clone().with(Use::Ignore);
    custom.choose(Performer, Some(keys));
    let mut tag = tags::CustomTag::named(tags::CustomId(1), "Band");
    tag.keys = vec![NativeKey::new(Location::Id3, LIST)];
    custom.insert(tag);
    let custom = custom.checked(&Custom::default()).unwrap();
    let band = Field::Custom(tags::CustomId(1));
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 4, &[list(0, &[("guitar", "Nora Vale")])])?;
    let data = tags::read(&path, &custom)?;
    assert_eq!(data.fields[&band], ["Nora Vale (guitar)"]);
    assert!(!data.fields.contains_key(&Performer));
    let values = vec!["Nora Vale (guitar)".to_owned(), "Tom".into()];
    tags::write(&path, &Fields::from([(band, values)]), &custom)?;
    let data = tags::read(&path, &custom)?;
    assert_eq!(stored(&data), ["guitar\0Nora Vale", "performer\0Tom"]);
    Ok(())
}
