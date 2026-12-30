//! Run library checks with conspicuous translations in their own process. Other tests rely on
//! the original English messages.

use std::sync::Once;

use media_organizer::{
    tags::{
        Container, Custom, CustomId, CustomTag, Error, Field, Format, Id3Version, Location,
        NativeKey, Part, TagKind, Use,
    },
    translation,
};

fn start() {
    static START: Once = Once::new();
    START.call_once(|| translation::start_test_language(include_str!("../po/media-organizer.pot")));
}

fn translated(text: &str) {
    assert!(text.starts_with('⟦') && text.ends_with('⟧'), "{text}");
}

#[test]
fn the_labels_in_metadata_settings_leave_the_codes_and_file_names_alone() {
    start();
    for usage in Use::ALL {
        translated(usage.title());
        assert_eq!(Use::from_code(usage.code()), Some(usage));
    }
    assert_eq!(Use::Take.code(), "take");
    translated(Id3Version::Same.title());
    assert_eq!(Id3Version::Same.code(), "same");
    translated(Location::Vorbis.title());
    assert_eq!(Location::Vorbis.code(), "vorbis");
    translated(TagKind::VorbisLegacy.name());
    translated(TagKind::MatroskaAudio.name());
    assert_eq!(TagKind::MatroskaAudio.name(), Format::MatroskaAudio.title());
    assert_eq!(
        Error::NotRemoved(TagKind::VorbisLegacy, "reason").to_string(),
        "The Vorbis comment (not UTF-8) tag cannot be removed: reason"
    );
    assert_eq!(
        Error::ReadOnly(TagKind::MatroskaAudio).to_string(),
        "The Matroska audio tag marks something as read-only that this would change"
    );
    let formats = [
        (Format::Mp3, "MP3"),
        (Format::Video(Container::MpegTs), "TS"),
        (Format::Rf64, "RF64"),
        (Format::Bw64, "BW64"),
    ];
    for (format, label) in formats {
        translated(format.title());
        assert_eq!(format.label(), label);
    }
    for (format, label) in [
        (Format::OggFlac, "Ogg FLAC"),
        (Format::Cd, "CD"),
        (Format::Video(Container::Dvd), "DVD"),
        (Format::Video(Container::BluRay), "Blu-ray"),
    ] {
        assert_eq!(format.title(), label);
        assert_eq!(format.label(), label);
    }
}

#[test]
fn tag_mapping_explains_the_problem_without_changing_the_field() {
    start();
    let before = Custom::default();
    let mut custom = before.clone();
    let id = CustomId(1);
    let tag = Field::Custom(id);
    custom.insert(CustomTag::named(id, "Shelf {tag}"));
    let reason = custom.check_defaults(&[tag]).unwrap_err();
    translated(&reason);
    assert!(reason.contains("Shelf {tag}"));
    let mut key = NativeKey::new(Location::Vorbis, "artist");
    custom.choose(tag, Some(vec![key.clone()]));
    let error = custom.checked(&before).unwrap_err();
    assert_eq!((error.field, error.part), (tag, Part::Key(0)));
    translated(&error.to_string());
    translated(&error.reason);
    assert!(error.reason.contains("ARTIST"));
    assert!(error.reason.contains(Field::Artist.display_name()));
    key.name = "shelf".into();
    custom.choose(tag, Some(vec![key]));
    let checked = custom.checked(&before).unwrap();
    assert_eq!(checked.keys(tag).next().unwrap().name, "SHELF");
    assert_eq!(checked.display_name(tag), "Shelf {tag}");
}

#[test]
fn unavailable_bulk_choices_name_the_field_and_its_allowed_uses() {
    start();
    let mut custom = Custom::default();
    for (field, location, name) in [
        (Field::Pictures, Location::Id3, "APIC"),
        (Field::PrivateFrames, Location::Id3, "PRIV:PeakValue"),
    ] {
        let key = NativeKey::new(location, name);
        custom.choose(field, Some(vec![key.clone()]));
        let reason = custom.check_bulk_use(&[field], Use::Read).unwrap_err();
        translated(&reason);
        assert!(
            reason.contains(field.display_name()) && reason.contains(name),
            "{reason}"
        );
        for usage in key.uses(field) {
            assert!(reason.contains(usage.title()), "{reason}");
        }
    }
}
