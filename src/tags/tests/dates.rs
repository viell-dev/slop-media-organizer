//! Which of the dates in a file is the release date, and what a save does with the others.

use super::{Result, append_chunk, change, fixture, frame, items, read, seed_tag, settings, tag};
use crate::tags::{
    self, Custom, CustomId, CustomTag, Field, Fields, Id3Version, Location, NativeKey, Preview,
    SaveChange, Use,
};

/// Store different texts under the keys of the release date, as other programs may.
fn seed(path: &std::path::Path, location: Location, stored: &[(&str, &str)]) -> Result<()> {
    let tags = (1..).zip(stored).map(|(id, (key, _))| CustomTag {
        id: CustomId(id),
        name: format!("Tag {id}"),
        keys: vec![NativeKey::new(location, *key)],
    });
    let edits = (1..).zip(stored).map(|(id, (_, text))| {
        let field = Field::Custom(CustomId(id));
        (field, vec![(*text).to_owned()])
    });
    Ok(tags::write(path, &edits.collect(), &tags.collect())?)
}

fn date(value: &str) -> Fields {
    Fields::from([(Field::ReleaseDate, vec![value.to_owned()])])
}

#[test]
fn the_release_date_counts_before_the_plain_date_unless_that_says_more() -> Result<()> {
    for (stored, shown) in [
        (&[("DATE", "1998"), ("RELEASEDATE", "1997")][..], "1997"),
        (&[("DATE", "1998"), ("RELEASEYEAR", "1997")], "1997"),
        (
            &[("DATE", "2004-06-05"), ("RELEASEDATE", "2004-07")],
            "2004-07",
        ),
        (&[("DATE", "1998")], "1998"),
        (&[("RELEASEYEAR", "1997")], "1997"),
        (&[("DATE", "1998"), ("RELEASE DATE", "1997")], "1997"),
        (&[("DATE", "1998"), ("YEAR", "1999")], "1998"),
        // The same date with more of it.
        (
            &[("DATE", "2004-06-05"), ("RELEASEYEAR", "2004")],
            "2004-06-05",
        ),
        (&[("DATE", "2004"), ("RELEASEDATE", "2004-06")], "2004-06"),
        (
            &[
                ("DATE", "2004-06"),
                ("RELEASEDATE", "2004"),
                ("YEAR", "2004-06-05"),
            ],
            "2004-06-05",
        ),
        // A time is no part that counts.
        (
            &[("DATE", "2004-06-05T07:00"), ("RELEASEDATE", "2004-06-05")],
            "2004-06-05",
        ),
        // Other text comes after a date.
        (&[("DATE", "2004"), ("RELEASEYEAR", "0")], "2004"),
        (&[("DATE", "May 2004"), ("RELEASEYEAR", "0")], "0"),
    ] {
        let (_dir, path) = fixture("flac")?;
        seed(&path, Location::Vorbis, stored)?;
        assert_eq!(
            read(&path)?.fields[&Field::ReleaseDate],
            [shown],
            "{stored:?}"
        );
    }
    Ok(())
}

/// Several dates of one field are not a date that says more, and do not mix with others.
#[test]
fn several_dates_stay_together() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    super::fields::seed_comments(
        &path,
        &[
            ("RELEASEDATE", "2004"),
            ("RELEASEDATE", "2005"),
            ("DATE", "2004-06"),
        ],
    )?;
    assert_eq!(read(&path)?.fields[&Field::ReleaseDate], ["2004", "2005"]);
    Ok(())
}

/// A field that is only read stays as it is, so it would come back after an edit.
#[test]
fn a_date_that_is_only_read_does_not_add_to_the_others() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    seed(
        &path,
        Location::Vorbis,
        &[("RELEASEDATE", "2004-06-05"), ("DATE", "2004")],
    )?;
    let mut custom = Custom::default();
    let keys = custom
        .keys(Field::ReleaseDate)
        .map(|key| match key.name.as_str() {
            "RELEASEDATE" => key.clone().with(Use::Read),
            _ => key.clone(),
        });
    let keys = keys.collect();
    custom.choose(Field::ReleaseDate, Some(keys));
    let data = tags::read(&path, &custom)?;
    assert_eq!(data.fields[&Field::ReleaseDate], ["2004"]);
    Ok(())
}

/// Any save stores the release date in the field that all programs read, and wherever else the file
/// has a date, also over another one. **Info** lists that.
#[test]
fn a_save_brings_every_date_in_line() -> Result<()> {
    let title = Fields::from([(Field::Title, vec!["New".to_owned()])]);
    let edited = date("2005-03-04");
    let apple = |name: &str| format!("----:com.apple.iTunes:{name}");
    for (ext, at, plain, release) in [
        ("mp3", Location::Id3, "TDRC", "TDRL".to_owned()),
        ("wav", Location::Id3, "TDRC", "TXXX:RELEASEDATE".to_owned()),
        ("flac", Location::Vorbis, "DATE", "RELEASEDATE".to_owned()),
        ("flac", Location::Vorbis, "DATE", "RELEASE DATE".to_owned()),
        ("wv", Location::Ape, "Year", "Releasedate".to_owned()),
        ("wv", Location::Ape, "Year", "Release Date".to_owned()),
        ("m4a", Location::Mp4, "©day", apple("RELEASEDATE")),
        ("m4a", Location::Mp4, "©day", apple("RELEASE DATE")),
    ] {
        let (_dir, path) = fixture(ext)?;
        seed(&path, at, &[(plain, "1998"), (&release, "1997")])?;
        let data = read(&path)?;
        assert_eq!(data.fields[&Field::ReleaseDate], ["1997"], "{ext}");
        let plan = tags::plan(&data, &title, None)?;
        let preview = Preview::new(&data, &title, None, Some(&plan));
        let listed: Vec<_> = preview
            .other
            .iter()
            .filter_map(|change| match change {
                SaveChange::Field {
                    tag: Some((Field::ReleaseDate, _)),
                    key,
                    before,
                    after,
                    ..
                } if !before.is_empty() => Some((key.as_str(), before.concat(), after.concat())),
                _ => None,
            })
            .collect();
        let expected = (plain, "1998".to_owned(), "1997".to_owned());
        assert_eq!(listed, [expected], "{ext}");
        let saved = change(&data, &title)?.save(&path)?;
        for key in [plain, &release] {
            assert_eq!(items(&saved, at).get(key), ["1997"], "{ext} {key}");
        }

        let saved = change(&saved, &edited)?.save(&path)?;
        for key in [plain, &release] {
            assert_eq!(items(&saved, at).get(key), ["2005-03-04"], "{ext} {key}");
        }

        // A file that has no field for the release alone gets none.
        let (_dir, path) = fixture(ext)?;
        let saved = change(&read(&path)?, &edited)?.save(&path)?;
        assert_eq!(items(&saved, at).get(plain), ["2005-03-04"], "{ext}");
        assert!(!items(&saved, at).contains(&release), "{ext}");
    }
    Ok(())
}

/// `CUERipper` writes `2017/10/18` in some files. Every save writes such a date with hyphens, and
/// **Info** says so. A date that does not say which number is the month stays as it is.
#[test]
fn a_save_writes_other_separators_as_hyphens() -> Result<()> {
    let title = Fields::from([(Field::Title, vec!["New".to_owned()])]);
    for (ext, at, key, field) in [
        ("mp3", Location::Id3, "TXXX:RELEASEDATE", Field::ReleaseDate),
        (
            "mp3",
            Location::Id3,
            "TXXX:RECORDINGDATE",
            Field::RecordingDate,
        ),
        ("flac", Location::Vorbis, "RELEASE DATE", Field::ReleaseDate),
        (
            "flac",
            Location::Vorbis,
            "ORIGINALDATE",
            Field::OriginalDate,
        ),
        ("wv", Location::Ape, "Year", Field::ReleaseDate),
        ("m4a", Location::Mp4, "©day", Field::ReleaseDate),
        ("wav", Location::Riff, "ICRD", Field::ReleaseDate),
    ] {
        for (stored, saved) in [
            ("2017/10/18", "2017-10-18"),
            ("2017.6.5", "2017-06-05"),
            ("10/11/2017", "10/11/2017"),
        ] {
            let (_dir, path) = fixture(ext)?;
            seed(&path, at, &[(key, stored)])?;
            let data = read(&path)?;
            assert_eq!(data.fields[&field], [saved], "{ext} {key}");
            assert_eq!(tags::replaces(data.in_file(), field), stored != saved);
            let plan = tags::plan(&data, &title, None)?;
            let preview = Preview::new(&data, &title, None, Some(&plan));
            let listed = preview.other.iter().any(|change| {
                matches!(change, SaveChange::Field { key: listed, before, after, .. }
                    if listed == key && *before == [stored] && *after == [saved])
            });
            assert_eq!(listed, stored != saved, "{ext} {key} {stored}");
            let data = change(&data, &title)?.save(&path)?;
            assert_eq!(items(&data, at).get(key), [saved], "{ext} {key}");
        }
    }
    Ok(())
}

/// Date frames have texts that ID3 does not allow too. None of these gets lost in a save of
/// something else, also with a less exact date beside it.
#[test]
fn date_frames_with_other_texts_count() -> Result<()> {
    let title = Fields::from([(Field::Title, vec!["New".to_owned()])]);
    let text = |id: &[u8; 4], text: &str| frame(*id, 0, &[b"\x03", text.as_bytes()].concat());
    for (ext, version, id) in [
        ("mp3", 4, b"TDRC"),
        ("mp3", 3, b"TYER"),
        ("wav", 4, b"TDRC"),
        ("wav", 3, b"TYER"),
    ] {
        for (stored, saved) in [
            ("2017-10-18", "2017-10-18"),
            ("2017/10/18", "2017-10-18"),
            ("2017 10 18", "2017-10-18"),
            ("2017:10:18", "2017-10-18"),
            ("2017-1-8", "2017-01-08"),
            ("20171018", "2017-10-18"),
            ("2017-10-18T12:30", "2017-10-18T12:30"),
            ("18/10/2017", "18/10/2017"),
            ("May 2017", "May 2017"),
        ] {
            for release in [None, Some("2017")] {
                let mut frames = text(id, stored);
                if let Some(release) = release {
                    frames.extend(text(b"TDRL", release));
                }
                let (_dir, path) = fixture(ext)?;
                if ext == "mp3" {
                    seed_tag(&path, &tag(version, 0, &frames))?;
                } else {
                    append_chunk(&path, *b"ID3 ", &tag(version, 0, &frames))?;
                }
                let data = read(&path)?;
                assert_eq!(items(&data, Location::Id3).get("TDRC").len(), 1, "{stored}");
                let exact = saved.starts_with("2017");
                let shown = release.filter(|_| !exact).unwrap_or(saved);
                assert_eq!(data.fields[&Field::ReleaseDate], [shown], "{ext} {stored}");
                let data = change(&data, &title)?.save(&path)?;
                assert_eq!(
                    items(&data, Location::Id3).get("TDRC"),
                    [shown],
                    "{ext} {stored}"
                );
                assert_eq!(data.fields[&Field::ReleaseDate], [shown], "{ext} {stored}");
            }
        }
    }
    Ok(())
}

/// A save of something else goes through with any text in a date frame, also into the other version
/// of ID3, and only leaves out what that version has no room for.
#[test]
fn empty_date_frames_are_no_dates() -> Result<()> {
    let title = Fields::from([(Field::Title, vec!["New".to_owned()])]);
    for (version, id) in [(3, *b"TYER"), (4, *b"TDRC")] {
        for text in ["", " "] {
            let (_dir, path) = fixture("wav")?;
            let frames = frame(id, 0, &[b"\x03", text.as_bytes()].concat());
            append_chunk(&path, *b"ID3 ", &tag(version, 0, &frames))?;
            let data = read(&path)?;
            assert!(!data.fields.contains_key(&Field::ReleaseDate), "{version}");
            let data = change(&data, &title)?.save(&path)?;
            assert_eq!(data.fields[&Field::Title], ["New"], "{version}");
        }
    }
    Ok(())
}

#[test]
fn date_frames_with_other_texts_go_into_each_version() -> Result<()> {
    let title = Fields::from([(Field::Title, vec!["New".to_owned()])]);
    let text = |id: &str, text: &str| {
        let id = id.as_bytes().try_into().unwrap();
        frame(id, 0, &[b"\x03", text.as_bytes()].concat())
    };
    let day = [text("TDAT", "0506"), text("TIME", "1322")].concat();
    for (version, id, field) in [
        (3, "TYER", Field::ReleaseDate),
        (4, "TDRC", Field::ReleaseDate),
        (4, "TDRL", Field::ReleaseDate),
        (3, "TORY", Field::OriginalDate),
        (4, "TDOR", Field::OriginalDate),
    ] {
        for (stored, shown) in [
            ("2017/10/18", "2017-10-18"),
            ("2017/10/18 12:30", "2017-10-18T12:30"),
            ("2017-10-18 12:30", "2017-10-18T12:30"),
            ("2017-6", "2017-06"),
            ("2017\x002018", "2017"),
            ("2017 reissue", "2017 reissue"),
            ("May 2017", "May 2017"),
        ] {
            for id3 in [Id3Version::Same, Id3Version::V3, Id3Version::V4] {
                let custom = settings(|rules| rules.id3 = id3);
                let (_dir, path) = fixture("mp3")?;
                seed_tag(&path, &tag(version, 0, &text(id, stored)))?;
                let data = tags::read(&path, &custom)?;
                let case = format!("{id} {stored:?} {id3:?}");
                assert_eq!(data.fields[&field][0], shown, "{case}");
                let saved = change(&data, &title)?.save(&path)?;
                assert_eq!(saved.fields[&Field::Title], ["New"], "{case}");
                let saved = &saved.fields[&field][0];
                assert!(shown.starts_with(&**saved), "{case}: {saved}");
                // The older version has no month without a day, and other text only fits as it is.
                let v3 = id3 == Id3Version::V3 || id3 == Id3Version::Same && version == 3;
                let short = v3 || shown.contains(' ');
                let room = if short { 4 } else { shown.len() };
                assert!(saved.len() >= room, "{case}: {saved}");

                // The older version has the day and the time in frames of their own.
                if id == "TYER" && stored.starts_with("2017") {
                    let (_dir, path) = fixture("mp3")?;
                    let frames = [text(id, stored), day.clone()].concat();
                    seed_tag(&path, &tag(version, 0, &frames))?;
                    let data = tags::read(&path, &custom)?;
                    assert_eq!(data.fields[&field], ["2017-06-05T13:22"], "{case}");
                    let saved = change(&data, &title)?.save(&path)?;
                    assert_eq!(saved.fields[&field], ["2017-06-05T13:22"], "{case}");
                }
            }
        }
    }
    Ok(())
}

/// Files of Helium only have the year of the release. Other programs find it after a save.
#[test]
fn a_release_year_alone_reaches_the_field_that_all_programs_read() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    seed(&path, Location::Vorbis, &[("RELEASEYEAR", "1992")])?;
    let title = Fields::from([(Field::Title, vec!["New".to_owned()])]);
    let saved = change(&read(&path)?, &title)?.save(&path)?;
    assert_eq!(items(&saved, Location::Vorbis).get("DATE"), ["1992"]);
    let saved = change(&saved, &date("1992-05-17"))?.save(&path)?;
    let comments = items(&saved, Location::Vorbis);
    assert_eq!(comments.get("DATE"), ["1992-05-17"]);
    assert_eq!(comments.get("RELEASEYEAR"), ["1992"], "it is for the year");
    assert_eq!(saved.fields[&Field::ReleaseDate], ["1992-05-17"]);
    Ok(())
}

/// The page of the guide about dates tells how to give the plain date to the recording date, or to
/// a tag of one's own, and keep the release date in the fields that are named after it.
#[test]
fn the_plain_date_can_be_that_of_another_tag() -> Result<()> {
    const PLAIN: [&str; 5] = ["TDRC", "DATE", "Year", "©day", "ICRD"];
    let own = CustomTag {
        id: CustomId(1),
        name: "Plain date".to_owned(),
        keys: Vec::new(),
    };
    let own: Custom = std::iter::once(own).collect();
    for (other, before) in [
        (Field::RecordingDate, Custom::default()),
        (Field::Custom(CustomId(1)), own),
    ] {
        let mut first = before.clone();
        let is_plain = |key: &NativeKey| PLAIN.contains(&&*key.name);
        let release = first.keys(Field::ReleaseDate).cloned();
        let release = release.map(|key| {
            let usage = if is_plain(&key) {
                Use::Ignore
            } else {
                Use::Write
            };
            key.with(usage)
        });
        first.choose(Field::ReleaseDate, Some(release.collect()));
        let first = first.checked(&before).unwrap();

        let mut custom = first.clone();
        let plain = first.keys(Field::ReleaseDate).cloned();
        let plain: Vec<_> = plain.filter(is_plain).collect();
        let kinds = "ID3v1 and APE both have the key Year, and two kinds of Matroska files DATE";
        assert_eq!(plain.len(), 8, "{kinds}");
        let plain = plain.into_iter().map(|key| key.with(Use::Write));
        let keys = plain.chain(first.keys(other).cloned()).collect();
        custom.choose(other, Some(keys));
        let custom = custom.checked(&first).unwrap();
        assert!(!custom.keys(Field::ReleaseDate).any(is_plain));
        for (ext, at, plain) in [
            ("mp3", Location::Id3, "TDRC"),
            ("wav", Location::Id3, "TDRC"),
            ("flac", Location::Vorbis, "DATE"),
            ("wv", Location::Ape, "Year"),
            ("m4a", Location::Mp4, "©day"),
        ] {
            let (_dir, path) = fixture(ext)?;
            seed(&path, at, &[(plain, "1968-10-27")])?;
            let data = tags::read(&path, &custom)?;
            assert_eq!(data.fields[&other], ["1968-10-27"], "{ext}");
            assert!(!data.fields.contains_key(&Field::ReleaseDate), "{ext}");
            let saved = change(&data, &date("2020-09-18"))?.save(&path)?;
            assert_eq!(saved.fields[&other], ["1968-10-27"], "{ext}");
            assert_eq!(saved.fields[&Field::ReleaseDate], ["2020-09-18"], "{ext}");
            assert_eq!(items(&saved, at).get(plain), ["1968-10-27"], "{ext}");
        }
    }
    Ok(())
}

/// The frame for a date only takes dates, whichever tag it is given to.
#[test]
fn a_date_frame_of_a_custom_tag_only_gets_dates() -> Result<()> {
    let tag = CustomTag {
        id: CustomId(1),
        name: "Bought".to_owned(),
        keys: vec![NativeKey::new(Location::Id3, "TDRL")],
    };
    let mut custom: Custom = std::iter::once(tag).collect();
    let keys = custom.keys(Field::ReleaseDate).cloned();
    let keys = keys.filter(|key| key.name != "TDRL").collect();
    custom.choose(Field::ReleaseDate, Some(keys));
    let bought = Field::Custom(CustomId(1));
    let (_dir, path) = fixture("mp3")?;
    let data = tags::read(&path, &custom)?;
    let edit = |values: &[&str]| {
        let values = values.iter().map(|&value| value.to_owned()).collect();
        Fields::from([(bought, values)])
    };
    assert!(change(&data, &edit(&["Spring"])).is_err());
    assert!(change(&data, &edit(&["2004", "2005"])).is_err());
    let saved = change(&data, &edit(&["2004-06"]))?.save(&path)?;
    assert_eq!(items(&saved, Location::Id3).get("TDRL"), ["2004-06"]);
    assert_eq!(saved.fields[&bought], ["2004-06"]);
    Ok(())
}
