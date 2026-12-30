//! The fields added after the first releases, in every format.

use std::{collections::BTreeMap, fs};

use super::{
    Result, assert_extra,
    fields::{FORMATS, save, seed_comments, seed_info},
    fixture, frame, items, payload, read, seed, seed_frames,
};
use crate::tags::{
    Custom, Error,
    Field::{self, *},
    Fields, Format, Location, TagKind, Use, keys, plan,
};

/// The fields with a text that the first releases did not have.
fn added() -> impl Iterator<Item = Field> {
    Field::ALL.into_iter().skip(17).filter(|&field| {
        keys::built_in(field)
            .iter()
            .any(|key| key.usage == Use::Write && key.accepts_text())
    })
}

fn value(field: Field) -> &'static str {
    match field {
        OriginalDate => "1999",
        RecordingDate => "1998-11",
        Bpm => "128",
        MovementNumber => "2",
        MovementTotal => "4",
        Compilation | Favorite => "1",
        Rating => "3.5",
        Isrc => "USRC17607839",
        MbDiscId => "2jmj7l5rSw0yVb_vlWAYkK_YBwk-",
        _ if field.group() == Some(crate::tags::TagGroup::MusicBrainz) => {
            "11111111-2222-3333-4444-555555555555"
        }
        Website | RecordingWebsite | SourceWebsite | LabelWebsite | RadioWebsite | PurchaseInfo
        | PaymentWebsite => "https://example.org/band",
        _ if field.is_split() => "␟Dvořák␟ & ␟Co␟",
        _ => "Dvořák & Co",
    }
}

/// Another value for the field.
fn another(field: Field) -> &'static str {
    match field {
        Rating => "4.5",
        Compilation => "0",
        _ if field.is_date() => "2009",
        _ if field.is_split() => "␟9␟",
        _ => "9",
    }
}

/// What this key has for a value.
fn stored<'a>(field: Field, key: &str, value: &'a str) -> &'a str {
    match (field, value) {
        (Rating, _) if key.ends_with("RATING") && !key.ends_with("FMPS_RATING") => value,
        (Rating, "3.5") => "0.7",
        (Rating, "4.5") => "0.9",
        (Performer, "9") if key == "TMCL" => "performer\09",
        (Performer, _) if key == "TMCL" => "performer\0Dvořák & Co",
        _ => value,
    }
}

/// The rows of a Markdown table by the name in their first column, with the other cells.
fn rows(text: &str) -> BTreeMap<&str, Vec<&str>> {
    let lines = text.lines().skip_while(|line| !line.starts_with('|'));
    let rows = lines.take_while(|line| line.starts_with('|')).skip(2);
    let rows = rows.map(|row| {
        let mut cells = row.trim_matches('|').split('|').map(str::trim);
        (cells.next().unwrap(), cells.collect())
    });
    rows.collect()
}

/// Keys as the documentation has them.
fn documented<'a>(location: Location, keys: impl Iterator<Item = &'a str>) -> String {
    let keys: Vec<_> = keys.collect();
    if location == Location::Ape && keys == lofty::picture::APE_PICTURE_TYPES {
        return "`Cover Art (…)`".into();
    }
    let keys = keys.into_iter();
    let keys = keys.map(|key| match key.strip_prefix("----:com.apple.iTunes:") {
        Some(name) => format!("`{name}`"),
        None if location.is_matroska() && key == crate::tags::matroska::PICTURE => {
            "Pictures".into()
        }
        None if location == Location::Mp4 => format!("`{key}` atom"),
        None => format!("`{key}`"),
    });
    keys.collect::<Vec<_>>().join(", ")
}

/// The page starts with what each tag is for. Every tag that has a row on **Tag Mapping** is in one
/// of its tables, and nothing else is.
#[test]
fn the_documentation_says_what_every_tag_is_for() {
    let text = include_str!("../../../docs/tag-fields.md");
    let (_, text) = text.split_once("## What each tag is for").unwrap();
    let (text, _) = text.split_once("## How to read the tables").unwrap();
    let rows = text.lines().filter(|line| line.starts_with('|'));
    let mut described = BTreeMap::new();
    for row in rows {
        let mut cells = row.trim_matches('|').split('|').map(str::trim);
        let tag = cells.next().unwrap();
        if tag != "Tag" && !tag.starts_with('-') {
            let purpose = cells.next().unwrap();
            assert!(!purpose.is_empty(), "{tag}");
            let twice = described.insert(tag, purpose).is_some();
            assert!(!twice, "{tag} is there twice");
        }
    }
    for field in Field::ALL {
        let found = described.remove(field.english_name()).is_some();
        assert_eq!(found, field.companion_of().is_none(), "{field:?}");
    }
    assert!(described.is_empty(), "{described:?}");
}

#[test]
fn the_documentation_has_the_keys_of_every_field() {
    let text = include_str!("../../../docs/tag-fields.md");
    // The tables that say what each tag is for come before these.
    let (_, text) = text.split_once("## Fields of the app").unwrap();
    let (own, other) = text.split_once("## Fields of other programs").unwrap();
    let mut own = rows(own);
    let mut other = rows(other);
    other.extend(rows(
        text.split_once("## Fields for pictures, identifiers, ratings and lyrics")
            .unwrap()
            .1,
    ));
    for field in Field::ALL {
        let keys = |own| {
            [
                Location::Id3,
                Location::Vorbis,
                Location::Ape,
                Location::Mp4,
                Location::Riff,
                Location::Asf,
            ]
            .map(|location| {
                let keys = keys::built_in(field)
                    .iter()
                    .filter(|key| key.location == location);
                // Shared number fields are already listed under the number.
                let keys = keys.map(|key| key.name.as_str()).filter(|key| {
                    !keys::pair(field).is_some_and(|(number, total)| {
                        total == field
                            && keys::own_key(field, location) != Some(*key)
                            && keys::built_in(number)
                                .iter()
                                .any(|other| other.is(location, key))
                    })
                });
                let is_own = |key: &&str| keys::own_key(field, location) == Some(*key);
                documented(location, keys.filter(|key| is_own(key) == own))
            })
        };
        let own = own.remove(field.english_name()).unwrap_or(vec![""; 6]);
        assert_eq!(own, keys(true), "{field:?}");
        let other = other.remove(field.english_name()).unwrap_or(vec![""; 6]);
        assert_eq!(other, keys(false), "{field:?}");
    }
    assert!(own.is_empty() && other.is_empty(), "{own:?} {other:?}");
}

/// The fields of Matroska files have a table of their own. A second one has those that only an audio
/// file or a video has for the tag.
#[test]
fn the_documentation_has_the_fields_of_matroska_files() {
    let text = include_str!("../../../docs/tag-fields.md");
    let (_, text) = text.split_once("## Matroska files").unwrap();
    let (text, different) = text.split_once("### Songs and films").unwrap();
    let (mut rows, mut different) = (rows(text), rows(different));
    let [audio, video] = [Location::MatroskaAudio, Location::MatroskaVideo];
    let own = |field, location| keys::own_key(field, location).into_iter();
    let others = |field, location| {
        let keys = keys::built_in(field).iter();
        let keys = keys.filter(move |key| key.location == location);
        let keys = keys.map(|key| key.name.as_str());
        let keys = keys.filter(move |key| keys::own_key(field, location) != Some(*key));
        keys.collect::<Vec<_>>()
    };
    let only = |mut keys: Vec<&'static str>, others: &[&str]| {
        keys.retain(|key| !others.contains(key));
        documented(audio, keys.into_iter())
    };
    for field in Field::ALL {
        assert!(own(field, audio).eq(own(field, video)));
        let [of_audio, of_video] = [audio, video].map(|location| others(field, location));
        let mut both = of_video.clone();
        both.retain(|key| of_audio.contains(key));
        let expected = [
            documented(audio, own(field, audio)),
            documented(audio, both.into_iter()),
        ];
        let found = rows.remove(field.english_name()).unwrap_or(vec![""; 2]);
        assert_eq!(found, expected, "{field:?}");
        let expected = [only(of_audio.clone(), &of_video), only(of_video, &of_audio)];
        let found = different
            .remove(field.english_name())
            .unwrap_or(vec![""; 2]);
        assert_eq!(found, expected, "{field:?}");
    }
    assert!(
        rows.is_empty() && different.is_empty(),
        "{rows:?} {different:?}"
    );
}

#[test]
fn added_fields_round_trip_under_their_native_keys() -> Result<()> {
    for ext in FORMATS {
        round_trip(ext)?;
    }
    Ok(())
}

#[test]
fn mp4_movement_number_round_trips() -> Result<()> {
    let (_dir, path) = fixture("m4a")?;
    let data = read(&path)?;
    let saved = super::change(&data, &super::edit(MovementNumber, "2"))?.save(&path)?;
    assert_eq!(items(&saved, Location::Mp4).get("©mvi"), ["2"]);
    assert_eq!(saved.fields[&MovementNumber], ["2"]);
    Ok(())
}

fn round_trip(ext: &str) -> Result<()> {
    let (_dir, path) = fixture(ext)?;
    seed(&path)?;
    let before = read(&path)?;
    let audio = payload(ext, &fs::read(&path)?).to_vec();
    let mut edits = Fields::new();
    for field in added() {
        assert!(!field.shown_by_default(), "{field:?} starts hidden");
        assert!(before.in_file().has_place(field), "{ext} {field:?}");
        edits.insert(field, vec![value(field).to_owned()]);
    }
    // A split describes its text. Other programs get one item for each name.
    for field in [Artist, AlbumArtist, ArtistSort, AlbumArtistSort] {
        edits.insert(field, vec![value(field).to_owned()]);
    }
    assert_eq!(edits.len(), 88);
    let after = super::change(&before, &edits)?.save(&path)?;
    for field in added() {
        let expected = if field.is_names() {
            vec!["Dvořák", "Co"]
        } else {
            vec![value(field)]
        };
        assert_eq!(after.fields[&field], expected, "{ext} {field:?}");
        for (kind, items) in after.tags.iter() {
            if let Some(key) = keys::own_key(field, kind.location()) {
                let item = if key == "MVIN" {
                    vec!["2/4"]
                } else {
                    let texts = expected.iter().map(|value| stored(field, key, value));
                    texts.collect()
                };
                assert_eq!(items.get(key), item, "{ext} {field:?} {key}");
            }
        }
    }
    if ext != "aiff" {
        // The seeded extra of AIFF is its copyright chunk, which the edit replaced.
        assert_extra(&path)?;
    }
    assert_eq!(payload(ext, &fs::read(&path)?), audio, "{ext} audio");

    // Clearing removes the items.
    let clear: Fields = edits.keys().map(|&field| (field, Vec::new())).collect();
    super::write(&path, &clear)?;
    let cleared = read(&path)?;
    for field in added() {
        assert!(!cleared.fields.contains_key(&field), "{ext} {field:?}");
        for (kind, items) in cleared.tags.iter() {
            if let Some(key) = keys::own_key(field, kind.location()) {
                assert!(!items.contains(key), "{ext} {key}");
            }
        }
    }
    Ok(())
}

#[test]
fn added_fields_check_their_values() -> Result<()> {
    let invalid = |ext: &str, field: Field, text: &str| -> Result<bool> {
        let (_dir, path) = fixture(ext)?;
        let before = fs::read(&path)?;
        let result = super::write(&path, &Fields::from([(field, vec![text.to_owned()])]));
        let invalid = matches!(result, Err(Error::InvalidValue { field: f, .. }) if f == field);
        assert_eq!(invalid, result.is_err(), "{result:?}");
        assert_eq!(
            invalid,
            fs::read(&path)? == before,
            "a refused edit writes nothing"
        );
        Ok(invalid)
    };
    // MP4 stores the tempo and the numbers of movements as whole numbers. The other formats
    // store text.
    for field in [Bpm, MovementNumber, MovementTotal] {
        for text in ["120.5", "II", "0", "40000", "-3"] {
            assert!(invalid("m4a", field, text)?, "{text}");
            assert!(!invalid("flac", field, text)?, "{text}");
        }
        assert!(!invalid("m4a", field, "174")?);
    }
    // ID3 gives the original release date the timestamp form of the date.
    for text in ["1999", "1999-05", "1999-05-17"] {
        assert!(!invalid("mp3", OriginalDate, text)?, "{text}");
    }
    assert!(!invalid("mp3", ReleaseDate, "1999-05")?);
    // A date is one in every format, also where the file could hold any text.
    for (ext, field) in [
        ("mp3", OriginalDate),
        ("mp3", ReleaseDate),
        ("flac", OriginalDate),
        ("wav", ReleaseDate),
    ] {
        assert!(invalid(ext, field, "May 1999")?, "{ext} {field:?}");
    }
    assert!(!invalid("flac", ReleaseDate, "1999-05-17T20:15")?);
    // So is what marks a compilation, which MP4 stores as a flag.
    for ext in ["mp3", "flac", "m4a"] {
        assert!(invalid(ext, Compilation, "yes")?, "{ext}");
        assert!(!invalid(ext, Compilation, "0")?, "{ext}");
    }
    // An ID3 frame for an address has no encoding.
    assert!(invalid("mp3", Website, "https://example.org/dvořák")?);
    assert!(!invalid("flac", Website, "https://example.org/dvořák")?);
    Ok(())
}

#[test]
fn id3_stores_distinct_artist_and_purchase_links_in_both_versions() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let custom = super::same_version();
    for version in [3, 4] {
        seed_frames(&path, version, &[frame(*b"TIT2", 0, b"\0Test")])?;
        let links = ["https://example.org/a", "https://example.org/b"].map(str::to_owned);
        let edits = Fields::from([(PurchaseInfo, links.to_vec()), (Website, links.to_vec())]);
        let before = crate::tags::read(&path, &custom)?;
        let after = super::change(&before, &edits)?.save(&path)?;
        for field in [PurchaseInfo, Website] {
            assert_eq!(after.fields[&field], links);
            let repeated = vec![links[0].clone(), links[0].clone()];
            assert!(super::change(&after, &Fields::from([(field, repeated)])).is_err());
        }
        assert_eq!(fs::read(&path)?[3], version);
        let clear = Fields::from([(PurchaseInfo, Vec::new())]);
        let cleared = super::change(&after, &clear)?.save(&path)?;
        assert!(!cleared.fields.contains_key(&PurchaseInfo));
        assert_eq!(cleared.fields[&Website], links);
    }
    Ok(())
}

#[test]
fn id3_license_keeps_a_link_beside_unedited_text() -> Result<()> {
    use super::{change, edit, settings};
    use crate::tags::{Id3Version, read};

    let url = "https://example.org/a";
    let other = "https://example.org/b";
    let link = frame(*b"WCOP", 0, url.as_bytes());
    let custom = settings(|rules| {
        rules.id3 = Id3Version::Same;
        rules.remove_unmapped = true;
    });
    for version in [3, 4] {
        let (_dir, path) = fixture("mp3")?;
        seed_frames(&path, version, std::slice::from_ref(&link))?;
        let data = read(&path, &custom)?;
        assert_eq!(data.fields[&License], [url]);
        let data = change(&data, &edit(Title, "Test"))?.save(&path)?;
        assert_eq!(items(&data, Location::Id3).get("WCOP"), [url]);
        assert!(!items(&data, Location::Id3).contains("TXXX:LICENSE"));
        let data = change(&data, &edit(License, other))?.save(&path)?;
        assert_eq!(items(&data, Location::Id3).get("WCOP"), [other]);
        assert!(!items(&data, Location::Id3).contains("TXXX:LICENSE"));
        assert!(!plan(&data, &Fields::new(), None)?.writes());

        let data = change(&data, &edit(License, "Public domain"))?.save(&path)?;
        assert_eq!(
            items(&data, Location::Id3).get("TXXX:LICENSE"),
            ["Public domain"]
        );
        assert!(!items(&data, Location::Id3).contains("WCOP"));
        assert_eq!(fs::read(&path)?[3], version);

        let text = frame(*b"TXXX", 0, b"\0LICENSE\0CC BY 4.0");
        seed_frames(&path, version, &[link.clone(), text])?;
        let data = read(&path, &custom)?;
        assert_eq!(data.fields[&License], ["CC BY 4.0"]);
        let data = change(&data, &edit(Title, "Test"))?.save(&path)?;
        assert_eq!(
            items(&data, Location::Id3).get("TXXX:LICENSE"),
            ["CC BY 4.0"]
        );
        assert_eq!(items(&data, Location::Id3).get("WCOP"), [url]);
        assert!(!plan(&data, &Fields::new(), None)?.writes());
        let data = change(&data, &edit(License, "CC0"))?.save(&path)?;
        assert_eq!(items(&data, Location::Id3).get("TXXX:LICENSE"), ["CC0"]);
        assert!(!items(&data, Location::Id3).contains("WCOP"));

        let text = frame(*b"TXXX", 0, b"\0LICENSE\0https://example.org/b");
        seed_frames(&path, version, &[link.clone(), text])?;
        let data = read(&path, &custom)?;
        assert_eq!(data.fields[&License], [other]);
        let data = change(&data, &Fields::new())?.save(&path)?;
        assert_eq!(items(&data, Location::Id3).get("WCOP"), [other]);
        assert!(!items(&data, Location::Id3).contains("TXXX:LICENSE"));
        let data = change(&data, &Fields::from([(License, Vec::new())]))?.save(&path)?;
        assert!(!data.fields.contains_key(&License));
    }
    Ok(())
}

#[test]
fn id3_license_needs_text_for_more_than_one_address() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let url = "https://example.org/a";
    let other = "https://example.org/b";
    seed_frames(&path, 4, &[frame(*b"WCOP", 0, url.as_bytes())])?;
    let data = read(&path)?;
    for values in [
        vec![url, other],
        vec!["https://example.org/å"],
        vec!["https://"],
    ] {
        let edits = Fields::from([(License, values.iter().copied().map(str::to_owned).collect())]);
        let planned = plan(&data, &edits, None)?;
        let after = planned.tags().unwrap().get(Location::Id3).unwrap().1;
        assert_eq!(after.get("TXXX:LICENSE"), values);
        assert!(!after.contains("WCOP"));
    }
    Ok(())
}

#[test]
fn a_custom_tag_keeps_its_license_link() -> Result<()> {
    use crate::tags::{CustomId, CustomTag, NativeKey};

    let (_dir, path) = fixture("mp3")?;
    let url = "https://example.org/a";
    seed_frames(&path, 4, &[frame(*b"WCOP", 0, url.as_bytes())])?;
    let mut tag = CustomTag::named(CustomId(1), "Rights");
    let rights = Field::Custom(tag.id);
    tag.keys = vec![NativeKey::new(Location::Id3, "WCOP")];
    let mut custom = Custom::default();
    custom.insert(tag);
    let data = crate::tags::read(&path, &custom)?;
    assert_eq!(data.fields[&rights], [url]);
    assert!(!data.fields.contains_key(&License));
    let other = "https://example.org/b";
    let data = super::change(&data, &super::edit(License, other))?.save(&path)?;
    assert_eq!(items(&data, Location::Id3).get("WCOP"), [url]);
    assert_eq!(items(&data, Location::Id3).get("TXXX:LICENSE"), [other]);

    let mut custom = Custom::default();
    let link = NativeKey::new(Location::Id3, "WCOP");
    let text = NativeKey::new(Location::Id3, "TXXX:LICENSE");
    custom.choose(License, Some(vec![text, link.with(Use::Read)]));
    let data = crate::tags::read(&path, &custom)?;
    let data = super::change(&data, &super::edit(License, "Words"))?.save(&path)?;
    assert_eq!(items(&data, Location::Id3).get("WCOP"), [url]);
    assert_eq!(items(&data, Location::Id3).get("TXXX:LICENSE"), ["Words"]);
    Ok(())
}

#[test]
fn every_key_of_other_programs_is_read_and_follows_an_edit() {
    let mut others = 0;
    for (ext, location, kind) in [
        ("mp3", Location::Id3, TagKind::Id3v24),
        ("flac", Location::Vorbis, TagKind::Vorbis),
        ("wv", Location::Ape, TagKind::Ape),
        ("m4a", Location::Mp4, TagKind::Mp4),
        ("mka", Location::MatroskaAudio, TagKind::MatroskaAudio),
        ("wav", Location::Riff, TagKind::Riff),
    ] {
        let (_dir, path) = fixture(ext).unwrap();
        let mut data = read(&path).unwrap();
        let mut owners: Vec<(&str, Field)> = Vec::new();
        let custom = Custom::default();
        for field in Field::ALL {
            let own = keys::own_key(field, location);
            for key in custom.keys(field).filter(|key| key.location == location) {
                let name = key.name.as_str();
                let owner = owners
                    .iter()
                    .find(|(taken, _)| keys::same_key(location, taken, name));
                let shared =
                    keys::pair(field).is_some_and(|(number, _)| owner == Some(&(name, number)));
                let release = keys::release_key(location, name);
                if release {
                    assert!(keys::RELEASE.contains(&field));
                    assert_eq!(key.usage, Use::Read);
                }
                assert!(
                    owner.is_none() || shared || release,
                    "{name}: {field:?} {owner:?}"
                );
                owners.push((name, field));
                // A favorite has no second value to change it to.
                let text = key.usage != Use::Ignore && !key.is_binary();
                if Some(name) == own || !text || field == Favorite {
                    continue;
                }
                // Barred splits need a matching artist. The split tests exercise each one
                // with and without that context.
                if keys::barred(key) {
                    assert_eq!(field, ArtistSplit);
                    assert_eq!(key.usage, Use::Read);
                    continue;
                }
                others += 1;
                let (old, raw) = if name.starts_with("R128_") {
                    ("5.00 dB", "0")
                } else if name == "WCOP" {
                    ("https://example.org", "https://example.org")
                } else if release {
                    match field {
                        ReleaseType => ("live", "7"),
                        ReleaseStatus => ("bootleg", "4"),
                        Medium => ("DVD", "12"),
                        _ => unreachable!(),
                    }
                } else {
                    (value(field), stored(field, name, value(field)))
                };
                let text = if shared {
                    format!("1/{old}")
                } else {
                    raw.to_owned()
                };
                data.tags = [(kind, [(name, text)].into_iter().collect())]
                    .into_iter()
                    .collect();
                data.fields = data.in_file().fields();
                assert_eq!(data.fields[&field], [old], "{name}");
                let new = another(field);
                let edits = if field.is_names() {
                    let tag = field.companion_of().unwrap();
                    let mut edits = super::edit(tag, new);
                    edits.extend(super::edit(tag.split().unwrap(), "␟9␟"));
                    edits
                } else {
                    let mut edits = super::edit(field, new);
                    // A split only counts with its own text.
                    let tag = field.companion_of();
                    edits.extend(tag.map(|tag| (tag, vec!["9".to_owned()])));
                    edits
                };
                let planned = plan(&data, &edits, Some(&crate::tags::Kept::default())).unwrap();
                let tags = planned.tags().unwrap_or(&data.tags);
                let after = tags.get(location).unwrap().1;
                let expected = if shared {
                    "1/9"
                } else if key.usage == Use::Read {
                    raw
                } else if name.starts_with("R128_") {
                    "1024"
                } else {
                    stored(field, name, new)
                };
                // The new license is text, so its old link goes.
                let updated = (name != "WCOP").then_some(expected);
                assert_eq!(after.get(name), updated.as_slice(), "{name}");
                if let Some(own) = own {
                    assert_eq!(after.get(own), [stored(field, own, new)], "{name} -> {own}");
                }
            }
        }
    }
    assert!(others > 80);
}

/// The frame with a list of credits, in Latin-1.
fn credits(id: [u8; 4], credits: &[&str]) -> Vec<u8> {
    let body: Vec<_> = credits.iter().map(|text| format!("{text}\0")).collect();
    frame(id, 0, format!("\0{}", body.concat()).as_bytes())
}

#[test]
fn id3_credits_share_a_list_with_other_roles() -> Result<()> {
    for (version, id) in [(3, *b"IPLS"), (4, *b"TIPL")] {
        let (_dir, path) = fixture("mp3")?;
        let other = frame(*b"TXXX", 0, b"\0Other\0stays");
        let list = credits(
            id,
            &[
                "Producer", "Ada", "guitar", "Nora", "producer", "Tom", "mix", "Kim",
            ],
        );
        seed_frames(&path, version, &[list.clone(), other.clone()])?;
        let before = read(&path)?;
        assert_eq!(before.fields[&Producer], ["Ada", "Tom"], "v2.{version}");
        assert_eq!(before.fields[&Mixer], ["Kim"]);
        assert_eq!(items(&before, Location::Id3).get("TIPL:guitar"), ["Nora"]);

        // Another edit leaves the list as it was.
        save(&path, Title, &["New"])?;
        assert!(super::contains(&fs::read(&path)?, &list));
        let after = save(&path, Producer, &["Dvořák"])?;
        assert_eq!(after.fields[&Producer], ["Dvořák"]);
        assert_eq!(after.fields[&Mixer], ["Kim"]);
        assert_eq!(items(&after, Location::Id3).get("TIPL:guitar"), ["Nora"]);
        let after = save(&path, Engineer, &["Ida"])?;
        assert_eq!(after.fields[&Producer], ["Dvořák"]);
        assert_eq!(after.fields[&Engineer], ["Ida"]);
        let bytes = fs::read(&path)?;
        assert_eq!(bytes[3], version);
        assert!(super::contains(&bytes, &id) && super::contains(&bytes, &other));
        assert!(!super::contains(
            &bytes,
            if version == 3 { b"TIPL" } else { b"IPLS" }
        ));

        // The list goes with its last entry.
        for field in [Producer, Engineer, Mixer] {
            save(&path, field, &[])?;
        }
        assert!(super::contains(&fs::read(&path)?, b"guitar\0Nora\0"));
        super::write(&path, &Fields::from([(Arranger, vec!["Eve".into()])]))?;
        assert_eq!(
            items(&read(&path)?, Location::Id3).get("TIPL:guitar"),
            ["Nora"]
        );
    }

    // Several people with one role have an entry each where a field can have several values.
    let (_dir, path) = fixture("mp3")?;
    seed_frames(&path, 4, &[])?;
    save(&path, DjMixer, &["Ada", "Dvořák"])?;
    assert_eq!(read(&path)?.fields[&DjMixer], ["Ada", "Dvořák"]);
    let list = "\x03DJ-mix\0Ada\0DJ-mix\0Dvořák\0";
    assert!(super::contains(&fs::read(&path)?, list.as_bytes()));
    save(&path, DjMixer, &[])?;
    assert!(!super::contains(&fs::read(&path)?, b"TIPL"));
    Ok(())
}

#[test]
fn credits_keep_their_names_whatever_their_encoding() -> Result<()> {
    let wide = |text: &str, marked: bool| -> Vec<u8> {
        let mark = marked.then_some(0xfeff);
        let units = mark.into_iter().chain(text.encode_utf16()).chain([0]);
        units.flat_map(u16::to_be_bytes).collect()
    };
    for marked in [true, false] {
        let texts = ["guitar", "Dvořák", "mix", "Eliška"]
            .into_iter()
            .enumerate();
        let texts = texts.flat_map(|(n, text)| wide(text, marked || n == 0));
        let body: Vec<_> = std::iter::once(1).chain(texts).collect();
        let (_dir, path) = fixture("mp3")?;
        seed_frames(&path, 3, &[frame(*b"IPLS", 0, &body)])?;
        assert_eq!(read(&path)?.fields[&Mixer], ["Eliška"], "{marked}");
        let after = save(&path, Arranger, &["Ada"])?;
        assert_eq!(after.fields[&Mixer], ["Eliška"], "{marked}");
        assert_eq!(after.fields[&Arranger], ["Ada"]);
        assert_eq!(items(&after, Location::Id3).get("TIPL:guitar"), ["Dvořák"]);
    }
    Ok(())
}

#[test]
fn read_only_credits_refuse_an_edit_of_their_roles() -> Result<()> {
    for (version, flags) in [(3, 0x2000), (4, 0x1000)] {
        let (_dir, path) = fixture("mp3")?;
        let id = if version == 3 { *b"IPLS" } else { *b"TIPL" };
        seed_frames(&path, version, &[frame(id, flags, b"\0mix\0Kim\0")])?;
        let before = fs::read(&path)?;
        for field in [Mixer, Producer] {
            assert!(save(&path, field, &["Ada"]).is_err(), "{field:?}");
        }
        assert_eq!(fs::read(&path)?, before);
        save(&path, Title, &["New"])?;
    }
    Ok(())
}

#[test]
fn credits_of_an_old_id3_tag_move_to_the_new_list() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let list = b"\0mix\0Kim\0guitar\0Nora\0";
    let size = u8::try_from(list.len())?;
    let body = [&b"IPL\0\0"[..], &[size], list].concat();
    super::seed_tag(&path, &super::tag(2, 0, &body))?;
    let before = read(&path)?;
    assert_eq!(before.tags.get(Location::Id3).unwrap().0, TagKind::Id3v22);
    assert_eq!(before.fields[&Mixer], ["Kim"]);
    let after = save(&path, Producer, &["Dvořák"])?;
    assert_eq!(after.tags.get(Location::Id3).unwrap().0, TagKind::Id3v24);
    assert_eq!(after.fields[&Producer], ["Dvořák"]);
    assert_eq!(after.fields[&Mixer], ["Kim"]);
    assert_eq!(items(&after, Location::Id3).get("TIPL:guitar"), ["Nora"]);
    Ok(())
}

#[test]
fn only_id3_keeps_the_number_of_a_movement_with_the_total() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    save(&path, MovementNumber, &["2"])?;
    let data = save(&path, MovementTotal, &["4"])?;
    assert_eq!(items(&data, Location::Id3).get("MVIN"), ["2/4"]);
    assert_eq!(data.fields[&MovementNumber], ["2"]);
    let data = save(&path, MovementTotal, &[])?;
    assert_eq!(items(&data, Location::Id3).get("MVIN"), ["2"]);
    // The total in a separate field comes first.
    let (_dir, path) = fixture("flac")?;
    seed_comments(&path, &[("MOVEMENT", "2/4"), ("MOVEMENTTOTAL", "4")])?;
    let after = save(&path, MovementTotal, &["5"])?;
    assert_eq!(after.fields[&MovementNumber], ["2"]);
    assert_eq!(after.fields[&MovementTotal], ["5"]);
    Ok(())
}

#[test]
fn a_key_that_a_field_only_updates_is_not_added() -> Result<()> {
    let (_dir, path) = fixture("wav")?;
    seed_info(&path, &[(b"IAAR", "Band"), (b"IPRT", "3")])?;
    let before = read(&path)?;
    assert_eq!(before.fields[&AlbumArtist], ["Band"]);
    assert_eq!(before.fields[&TrackNumber], ["3"]);
    assert!(before.in_file().has_place(AlbumArtist));
    let after = save(&path, AlbumArtist, &["New"])?;
    assert_eq!(items(&after, Location::Riff).get("IAAR"), ["New"]);
    let after = save(&path, TrackNumber, &["4"])?;
    assert_eq!(items(&after, Location::Riff).get("ITRK"), ["4"]);
    assert_eq!(items(&after, Location::Riff).get("IPRT"), ["4"]);
    let after = save(&path, AlbumArtist, &[])?;
    assert!(!items(&after, Location::Riff).contains("IAAR"));
    let only_riff = super::settings(|rules| rules.choose(Format::Wav, Location::Id3, Use::Ignore));
    assert!(
        !crate::tags::read(&path, &only_riff)?
            .in_file()
            .has_place(AlbumArtist)
    );
    Ok(())
}
