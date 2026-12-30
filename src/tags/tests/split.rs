//! Splits of artists in files, with the names for other programs.

use super::{
    super::{
        Field::{self, ArtistNames, ArtistSplit},
        Items, Kept, KeptValue, NativeKey, Split, locate, split_of,
    },
    fields::{FORMATS, seed_comments},
    *,
};

const TEXT: &str = "Nora Vale feat. Tom Reed";
const STORED: &str = "␟Nora Vale␟ feat. ␟Tom Reed␟";

fn texts(values: &[&str]) -> Vec<String> {
    values.iter().map(|&value| value.to_owned()).collect()
}

/// An edit of the artist, which an empty text clears, with a split or none.
fn artist(text: &str, stored: &str) -> Fields {
    let values = |text: &str| texts(&Vec::from_iter(Some(text).filter(|text| !text.is_empty())));
    Fields::from([(Artist, values(text)), (ArtistSplit, values(stored))])
}

/// Save edits as the editor does, with what the library has for the file. Returns what both have
/// then.
fn save(path: &Path, edits: &Fields, kept: &Kept) -> Result<(Metadata, Kept)> {
    let mut kept = kept.clone();
    let data = save_using(path, &Custom::default(), edits, &mut kept)?;
    Ok((data, kept))
}

#[test]
fn a_split_has_names_with_text_around_them() {
    for (stored, text, expected) in [
        (STORED, TEXT, &["Nora Vale", "Tom Reed"][..]),
        ("␟A␟", "A", &["A"]),
        ("by ␟A␟ (feat. ␟B␟)", "by A (feat. B)", &["A", "B"]),
        ("␟A␟␟B␟", "AB", &["A", "B"]),
    ] {
        let split = Split::new(stored).expect(stored);
        assert!(split.names().eq(expected.iter().copied()), "{stored}");
        assert_eq!(split.parts().collect::<String>(), text);
        assert!(split.is_of(text));
        for other in [
            "",
            "B",
            &text[1..],
            &format!("{text} "),
            &text.to_lowercase(),
        ] {
            assert!(other == text || !split.is_of(other), "{stored} {other}");
        }
    }
    for stored in ["", "A", "␟", "A␟B", "␟␟", "␟A␟ & ␟␟", "␟A␟ & ␟B"] {
        assert_eq!(Split::new(stored), None, "{stored}");
    }
    let names = Split::new(STORED).unwrap().names();
    assert_eq!(names.collect::<Vec<_>>(), ["Nora Vale", "Tom Reed"]);
    assert_eq!(split_of(&[TEXT], &[STORED]), Some(STORED));
    assert_eq!(split_of(&[TEXT, "Another"], &[STORED]), None);
    assert_eq!(split_of(&["Nora Vale & Tom Reed"], &[STORED]), None);
    assert_eq!(split_of(&[TEXT], &["Nora Vale"]), None);
    assert_eq!(split_of(&[TEXT], &[""; 0]), None);
}

#[test]
fn names_of_other_programs_are_found_in_the_text() {
    for (text, values, expected) in [
        (TEXT, &["Nora Vale", "Tom Reed"][..], Some(STORED)),
        (TEXT, &["Nora Vale; Tom Reed"], Some(STORED)),
        (TEXT, &["Nora Vale/Tom Reed"], Some(STORED)),
        (TEXT, &["Nora Vale\\\\Tom Reed"], Some(STORED)),
        (TEXT, &["|Nora Vale|feat.|Tom Reed|"], None),
        ("Nora", &["Nora"], Some("␟Nora␟")),
        // The separator is in the name.
        ("AC/DC", &["AC/DC"], Some("␟AC/DC␟")),
        // A name is not a part of a longer word.
        ("Timber & Tim", &["Tim"], Some("Timber & ␟Tim␟")),
        (
            "Ana & Ana Roy",
            &["Ana", "Ana Roy"],
            Some("␟Ana␟ & ␟Ana Roy␟"),
        ),
        ("Dvořák & Vořák", &["Vořák"], Some("Dvořák & ␟Vořák␟")),
        (TEXT, &["Tom Reed", "Nora Vale"], None),
        (TEXT, &["Nora Vale", "T. Reed"], None),
        (TEXT, &["nora vale"], None),
        (TEXT, &["Nora Vale", ""], None),
        (TEXT, &[""], None),
        (TEXT, &[], None),
        ("", &["Nora Vale"], None),
    ] {
        assert_eq!(
            locate(text, values).as_deref(),
            expected,
            "{text}: {values:?}"
        );
    }
}

/// Each file gets the split with the names for other programs, or the library keeps what it has no
/// place for. Both go with the text.
#[test]
fn a_split_is_stored_beside_the_text() -> Result<()> {
    for ext in FORMATS {
        let (_dir, path) = fixture(ext)?;
        seed(&path)?;
        let audio = payload(ext, &fs::read(&path)?).to_vec();
        let (data, kept) = save(&path, &artist(TEXT, STORED), &Kept::default())?;
        assert_eq!(data.fields[&Artist], [TEXT], "{ext}");
        assert_eq!(data.fields[&ArtistSplit], [STORED], "{ext}");
        assert_eq!(data.fields[&ArtistNames], ["Nora Vale", "Tom Reed"]);
        assert!(kept.is_empty());
        assert_eq!(payload(ext, &fs::read(&path)?), audio, "{ext} audio");

        // Another tag changes nothing about it.
        let title = Fields::from([(Title, texts(&["New"]))]);
        let before = data.fields;
        let (data, kept) = save(&path, &title, &kept)?;
        assert_eq!(data.fields.get(&ArtistSplit), before.get(&ArtistSplit));
        assert!(kept.is_empty());

        // Another text has another split, or none.
        for (text, stored, split) in [
            ("A & B & C", "␟A␟ & ␟B␟ & ␟C␟", true),
            ("A & B", "␟A␟ & ␟B␟ & ␟C␟", false),
        ] {
            let (data, kept) = save(&path, &artist(text, stored), &kept)?;
            assert_eq!(data.fields[&Artist], [text]);
            let in_file = data.fields.contains_key(&ArtistSplit);
            assert_eq!(in_file, split, "{ext} {text}");
            assert_eq!(data.fields.contains_key(&ArtistNames), in_file);
            assert!(kept.is_empty());
        }
        assert_extra(&path)?;
    }
    Ok(())
}

#[test]
fn a_split_ends_when_the_text_changes() -> Result<()> {
    for edits in [
        Fields::from([(Artist, texts(&["Someone"]))]),
        Fields::from([(Artist, Vec::new())]),
    ] {
        for ext in ["flac", "wav"] {
            let (_dir, path) = fixture(ext)?;
            let (_, kept) = save(&path, &artist(TEXT, STORED), &Kept::default())?;
            let (data, kept) = save(&path, &edits, &kept)?;
            assert!(!data.fields.contains_key(&ArtistSplit), "{edits:?}");
            assert!(!data.fields.contains_key(&ArtistNames), "{edits:?}");
            assert_eq!(kept, Kept::default(), "{edits:?}");
        }
    }
    Ok(())
}

#[test]
fn clearing_a_split_keeps_the_artist_text() -> Result<()> {
    for ext in ["flac", "wav"] {
        let (_dir, path) = fixture(ext)?;
        let (_, kept) = save(&path, &artist(TEXT, STORED), &Kept::default())?;
        let (data, kept) = save(&path, &Fields::from([(ArtistSplit, Vec::new())]), &kept)?;
        assert_eq!(data.fields[&Artist], [TEXT]);
        assert!(!data.fields.contains_key(&ArtistSplit));
        assert!(!data.fields.contains_key(&ArtistNames));
        assert!(kept.is_empty());
    }
    Ok(())
}

/// What another program has stored only goes when it is no longer so.
#[test]
fn names_of_other_programs_stay_while_they_are_in_the_text() -> Result<()> {
    let helium = "|Nora Vale|with|Tom Reed|";
    for (edits, names) in [
        (
            Fields::from([(Title, texts(&["New"]))]),
            &["Nora Vale", "Tom Reed"][..],
        ),
        (
            Fields::from([(Artist, texts(&["Nora Vale & Tom Reed"]))]),
            &["Nora Vale", "Tom Reed"],
        ),
        (Fields::from([(Artist, texts(&["Nora Vale"]))]), &[]),
        (
            artist("Nora Vale & A", "␟Nora Vale␟ & ␟A␟"),
            &["Nora Vale", "A"],
        ),
    ] {
        let (_dir, path) = fixture("flac")?;
        seed_comments(
            &path,
            &[
                ("ARTIST", TEXT),
                ("ARTISTS", "Nora Vale"),
                ("ARTISTS", "Tom Reed"),
                ("H2_MULTIPLE_ARTISTS", helium),
            ],
        )?;
        assert!(
            !read(&path)?.fields.contains_key(&ArtistSplit),
            "they split nothing"
        );
        let (data, _) = save(&path, &edits, &Kept::default())?;
        assert_eq!(vorbis(&data).get("ARTISTS"), names, "{edits:?}");
        // This app does not write another one's layout.
        assert_eq!(vorbis(&data).get("H2_MULTIPLE_ARTISTS"), [helium]);
    }
    Ok(())
}

/// The fields that a file uses for a tag in these tests, with what the app does with each.
fn using(fields: &[(Field, &[(&str, Use)])]) -> Custom {
    let mut custom = Custom::default();
    for (field, keys) in fields {
        let keys = keys.iter().map(|&(name, usage)| NativeKey {
            location: Location::Vorbis,
            name: name.to_owned(),
            usage,
            default: false,
        });
        custom.choose(*field, Some(keys.collect()));
    }
    custom
}

/// Save edits of a file with these settings.
fn save_using(path: &Path, custom: &Custom, edits: &Fields, kept: &mut Kept) -> Result<Metadata> {
    let data = super::super::read(path, custom)?;
    let planned = plan(&data, edits, Some(kept))?;
    kept.apply(planned.library.clone());
    if !planned.writes() {
        return Ok(data);
    }
    Ok(Change::new(&data, planned).save(path)?)
}

/// Give the file a list of names independently of how the app derives them from a split.
fn external_names(path: &Path, names: &[&str]) -> Result<()> {
    let opened = open(path, true)?;
    let tag = opened.natives.into_iter().next().unwrap();
    let kind = tag.kind();
    let key = super::super::keys::own_key(ArtistNames, kind.location()).unwrap();
    let edits = vec![(key.into(), texts(names))];
    let step = super::super::Step {
        kind,
        edits: None,
        chapters: None,
        pictures: None,
    };
    tag.save(path, opened.format.file_type(), &step, &edits)?;
    Ok(())
}

/// What another program stores after a split counts, whatever else this app writes.
#[test]
fn other_edits_leave_the_names_of_other_programs_alone() -> Result<()> {
    for text in [TEXT, "Nora Vale with Someone"] {
        let (_dir, path) = fixture("flac")?;
        let custom = using(&[(ArtistSplit, &[])]);
        let mut kept = Kept::default();
        save_using(&path, &custom, &artist(TEXT, STORED), &mut kept)?;
        assert_ne!(kept, Kept::default(), "the library has the split");
        super::super::write(&path, &edit(Artist, text), &custom)?;
        external_names(&path, &["Nora Vale"])?;
        let title = Fields::from([(Title, texts(&["New"]))]);
        let data = save_using(&path, &custom, &title, &mut kept)?;
        assert_eq!(vorbis(&data).get("TITLE"), ["New"]);
        assert_eq!(vorbis(&data).get("ARTISTS"), ["Nora Vale"], "{text}");
        let stays = kept.values(ArtistSplit, &[""; 0]).is_some();
        assert_eq!(stays, text == TEXT, "a split goes with its text");
        // Without the split, its names go. These are others.
        let unsplit = Fields::from([(ArtistSplit, Vec::new())]);
        let data = save_using(&path, &custom, &unsplit, &mut kept)?;
        assert_eq!(vorbis(&data).get("ARTISTS"), ["Nora Vale"], "{text}");
        assert_eq!(kept, Kept::default());
    }
    Ok(())
}

/// Names that another program has stored since a split was saved are not those of that split, which
/// can be taken out or get its own field in the file without them.
#[test]
fn newer_names_stay_when_the_split_is_removed() -> Result<()> {
    let newer = ["Nora Vale", "Thomas Reed"];
    let names = |data: &Metadata| data.fields.get(&ArtistNames).cloned().unwrap_or_default();

    // Outside the library, all edits go into the file, also those that change nothing.
    for name in ["flac", "m4a", "wv", "mp3"] {
        for other in [false, true] {
            let (_dir, path) = fixture(name)?;
            save(&path, &artist(TEXT, STORED), &Kept::default())?;
            if other {
                external_names(&path, &newer)?;
            }
            let data = read(&path)?;
            let divided = plan(&data, &artist(TEXT, ""), None)?;
            let data = Change::new(&data, divided).save(&path)?;
            assert!(!data.fields.contains_key(&ArtistSplit), "{name}");
            assert_eq!(names(&data), if other { &newer[..] } else { &[] }, "{name}");
        }
    }

    Ok(())
}

#[test]
fn newer_names_stay_when_the_split_changes_place() -> Result<()> {
    let newer = ["Nora Vale", "Thomas Reed"];
    let names = |data: &Metadata| data.fields.get(&ArtistNames).cloned().unwrap_or_default();
    // The file gets the split that the library had for the lack of a field.
    let (_dir, path) = fixture("flac")?;
    let none = using(&[(ArtistSplit, &[])]);
    let title = Fields::from([(Title, texts(&["New"]))]);
    let mut kept = Kept::default();
    save_using(&path, &none, &artist(TEXT, STORED), &mut kept)?;
    external_names(&path, &newer)?;
    let data = save_using(&path, &Custom::default(), &title, &mut kept)?;
    assert_eq!(vorbis(&data).get("MO_ARTIST"), [STORED]);
    assert_eq!(names(&data), newer);
    assert_eq!(kept, Kept::default());

    // The edit of a text that only the library gets is not about the one in the file.
    let read_only = using(&[(Artist, &[("ARTIST", Use::Read)])]);
    let other = artist("A & B", "␟A␟ & ␟B␟");
    let data = save_using(&path, &read_only, &other, &mut kept)?;
    assert_eq!(vorbis(&data).get("ARTIST"), [TEXT]);
    assert_eq!(names(&data), newer);
    let data = save_using(&path, &Custom::default(), &title, &mut kept)?;
    assert_eq!(vorbis(&data).get("ARTIST"), ["A & B"]);
    assert_eq!(names(&data), ["A", "B"]);
    Ok(())
}

/// The file gets the names of a split from the library with it if it has none, or those of the
/// split that it replaces.
#[test]
fn names_come_with_a_split_from_the_library() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    let none = using(&[(ArtistSplit, &[]), (ArtistNames, &[])]);
    let read_only = using(&[
        (ArtistSplit, &[("MO_ARTIST", Use::Read)]),
        (ArtistNames, &[("ARTISTS", Use::Read)]),
    ]);
    let title = Fields::from([(Title, texts(&["New"]))]);
    let mut kept = Kept::default();
    for (custom, parts, names) in [
        (&none, STORED, &["Nora Vale", "Tom Reed"][..]),
        (&read_only, "␟Nora Vale feat. Tom Reed␟", &[TEXT]),
    ] {
        let before = read(&path)?;
        let data = save_using(&path, custom, &artist(TEXT, parts), &mut kept)?;
        assert_eq!(vorbis(&data).get("ARTISTS"), vorbis(&before).get("ARTISTS"));
        let data = save_using(&path, &Custom::default(), &title, &mut kept)?;
        assert_eq!(vorbis(&data).get("MO_ARTIST"), [parts]);
        assert_eq!(vorbis(&data).get("ARTISTS"), names);
        assert_eq!(kept, Kept::default());
    }
    Ok(())
}

/// The fields of a file are about the text in it, also where the library has another one.
#[test]
fn a_file_has_no_split_of_a_text_that_only_the_library_has() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    save(&path, &artist(TEXT, STORED), &Kept::default())?;
    let custom = using(&[(Artist, &[("ARTIST", Use::Read)])]);
    let mut kept = Kept::default();
    let other = artist("A & B", "␟A␟ & ␟B␟");
    let title = Fields::from([(Title, texts(&["New"]))]);
    for edits in [&other, &title] {
        let data = save_using(&path, &custom, edits, &mut kept)?;
        assert_eq!(vorbis(&data).get("ARTIST"), [TEXT]);
        assert_eq!(vorbis(&data).get("MO_ARTIST"), [STORED]);
        assert_eq!(vorbis(&data).get("ARTISTS"), ["Nora Vale", "Tom Reed"]);
        let in_library = |field| kept.values(field, &data.fields[&field]);
        assert_eq!(in_library(Artist), Some(&other[&Artist][..]));
        assert_eq!(in_library(ArtistSplit), Some(&other[&ArtistSplit][..]));
    }
    // All of them follow once the file can have the text.
    let data = save_using(&path, &Custom::default(), &title, &mut kept)?;
    assert_eq!(vorbis(&data).get("ARTIST"), ["A & B"]);
    assert_eq!(vorbis(&data).get("MO_ARTIST"), other[&ArtistSplit]);
    assert_eq!(vorbis(&data).get("ARTISTS"), ["A", "B"]);
    assert_eq!(kept, Kept::default());
    Ok(())
}

/// An explicit split also writes names alongside the original layout.
#[test]
fn names_that_are_only_read_are_written_for_other_programs() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    let helium = "|Nora Vale|feat.|Tom Reed|";
    seed_comments(&path, &[("ARTIST", TEXT), ("H2_MULTIPLE_ARTISTS", helium)])?;
    let split = Fields::from([(ArtistSplit, texts(&[STORED]))]);
    let (data, _) = save(&path, &split, &Kept::default())?;
    assert_eq!(vorbis(&data).get("ARTISTS"), ["Nora Vale", "Tom Reed"]);
    assert_eq!(vorbis(&data).get("H2_MULTIPLE_ARTISTS"), [helium]);
    Ok(())
}

/// Only the library can keep that a tag has no value where the file still shows one.
#[test]
fn a_value_that_is_only_read_cannot_be_cleared_outside_the_library() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    seed_comments(&path, &[("ARTIST", "Edited"), ("CREDIT", "Original")])?;
    let custom = using(&[(Artist, &[("ARTIST", Use::Write), ("CREDIT", Use::Read)])]);
    let data = super::super::read(&path, &custom)?;
    let clear = Fields::from([(Artist, Vec::new())]);
    let refused = plan(&data, &clear, None);
    assert!(matches!(
        refused,
        Err(Error::InvalidValue { field: Artist, .. })
    ));
    let other = Fields::from([(Artist, texts(&["Another"]))]);
    assert_eq!(
        plan(&data, &other, None)?
            .after
            .get(Location::Vorbis)
            .unwrap()
            .1
            .get("ARTIST"),
        ["Another"]
    );
    let divided = plan(&data, &clear, Some(&Kept::default()))?;
    assert_eq!(divided.library[&Artist].as_ref().unwrap().values, [""; 0]);

    // A split in such a field ends with its text. It cannot be taken out alone.
    let (_dir, path) = fixture("flac")?;
    save(&path, &artist(TEXT, STORED), &Kept::default())?;
    let custom = using(&[(ArtistSplit, &[("MO_ARTIST", Use::Read)])]);
    let data = super::super::read(&path, &custom)?;
    let refused = plan(&data, &Fields::from([(ArtistSplit, Vec::new())]), None);
    assert!(matches!(
        refused,
        Err(Error::InvalidValue {
            field: ArtistSplit,
            ..
        })
    ));
    let divided = plan(&data, &artist("Someone", ""), None)?;
    let data = Change::new(&data, divided).save(&path)?;
    assert_eq!(vorbis(&data).get("ARTIST"), ["Someone"]);
    Ok(())
}

/// `ID3v2.3` has only one text in a frame, which other programs could take for a single name.
#[test]
fn id3v23_stores_at_most_one_name() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let frames = [
        frame(*b"TPE1", 0, b"\0A"),
        frame(*b"TXXX", 0, b"\0ARTISTS\0A"),
    ];
    seed_frames(&path, 3, &frames)?;
    let mut kept = Kept::default();
    let data = save_using(&path, &same_version(), &artist(TEXT, STORED), &mut kept)?;
    assert_eq!(data.tags.get(Location::Id3).unwrap().0, TagKind::Id3v23);
    assert_eq!(items(&data, Location::Id3).get("TXXX:MO_ARTIST"), [STORED]);
    assert!(
        !items(&data, Location::Id3).contains("TXXX:ARTISTS"),
        "the old name is gone"
    );
    assert_eq!(kept, Kept::default());
    let data = save_using(
        &path,
        &same_version(),
        &artist("by Nora", "by ␟Nora␟"),
        &mut kept,
    )?;
    assert_eq!(items(&data, Location::Id3).get("TXXX:ARTISTS"), ["Nora"]);
    Ok(())
}

/// Without a field for the split in the settings, the library keeps it, and the file still tells
/// other programs the names.
#[test]
fn the_names_do_not_need_the_split_in_the_file() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    let mut custom = Custom::default();
    custom.choose(ArtistSplit, Some(Vec::new()));
    let data = super::super::read(&path, &custom)?;
    let planned = plan(&data, &artist(TEXT, STORED), Some(&Kept::default()))?;
    let expected = KeptValue {
        values: texts(&[STORED]),
        in_file: Vec::new(),
    };
    assert_eq!(planned.library[&ArtistSplit], Some(expected));
    let library = planned.library.clone();
    let data = Change::new(&data, planned).save(&path)?;
    assert_eq!(vorbis(&data).get("ARTISTS"), ["Nora Vale", "Tom Reed"]);

    // They go with a split that only the library had.
    let mut kept = Kept::default();
    kept.apply(library);
    let names = |kept: &Kept, text: &str| {
        let values = |field| {
            if field == Artist {
                vec![text]
            } else {
                Vec::new()
            }
        };
        kept.names(values, &custom)
    };
    assert_eq!(names(&kept, TEXT), "Artist split");
    assert_eq!(
        names(&kept, "Someone"),
        "",
        "another program changed the text"
    );
    let removed = Fields::from([(ArtistSplit, Vec::new())]);
    let planned = plan(&data, &removed, Some(&kept))?;
    assert_eq!(
        planned.steps[0].edits.as_deref().unwrap(),
        [("ARTISTS".to_owned(), Vec::new())]
    );
    assert_eq!(planned.library[&ArtistSplit], None);
    Ok(())
}

/// A file that the library does not have gets the same, and refuses what it has no place for.
#[test]
fn a_file_outside_the_library_is_split_too() -> Result<()> {
    let (_dir, path) = fixture("ogg")?;
    let data = read(&path)?;
    let divided = plan(&data, &artist(TEXT, STORED), None)?;
    assert!(divided.library.is_empty());
    let data = Change::new(&data, divided).save(&path)?;
    assert_eq!(data.fields[&ArtistSplit], [STORED]);
    let divided = plan(&data, &Fields::from([(Artist, texts(&["A"]))]), None)?;
    let data = Change::new(&data, divided).save(&path)?;
    assert_eq!(vorbis(&data).get("ARTIST"), ["A"]);
    assert!(!vorbis(&data).contains("MO_ARTIST") && !vorbis(&data).contains("ARTISTS"));

    let (_dir, path) = fixture("wav")?;
    let data = read(&path)?;
    let plain = plan(&data, &Fields::from([(Artist, texts(&["A"]))]), None)?;
    assert_eq!(plain.steps.len(), 2);
    Change::new(&data, plain).save(&path)?;
    Ok(())
}

#[test]
fn only_a_split_is_one() -> Result<()> {
    let custom = Custom::default();
    let items = |stored| Items::from_iter([("ARTIST", TEXT), ("MO_ARTIST", stored)]);
    let split = |stored| {
        super::super::InFile {
            format: Format::Flac,
            tags: &[(TagKind::Vorbis, items(stored))].into_iter().collect(),
            custom: &custom,
        }
        .values(ArtistSplit)
        .len()
    };
    assert_eq!(split(STORED), 1);
    assert_eq!(split(TEXT), 0);

    let (_dir, path) = fixture("flac")?;
    let wrong = plan(&read(&path)?, &artist(TEXT, "Nora Vale"), None);
    assert!(matches!(
        wrong,
        Err(Error::InvalidValue {
            field: ArtistSplit,
            ..
        })
    ));
    assert!(custom.keys(ArtistNames).all(|key| key.usage.writes()));
    Ok(())
}

#[test]
fn barred_fields_split_only_the_exact_artist() {
    let custom = Custom::default();
    for (format, kind, key) in [
        (
            Format::Mp3,
            TagKind::Id3v24,
            "TXXX:#Helium Multiple Artists",
        ),
        (Format::Mp3, TagKind::Id3v24, "TXXX:H2_MULTIPLE_ARTISTS"),
        (Format::Flac, TagKind::Vorbis, "H2_MULTIPLE_ARTISTS"),
        (Format::WavPack, TagKind::Ape, "H2_MULTIPLE_ARTISTS"),
        (Format::WavPack, TagKind::Ape, "H2_MultipleArtists"),
        (Format::M4a, TagKind::Mp4, "muar"),
        (Format::Wav, TagKind::Riff, "MART"),
    ] {
        let location = kind.location();
        let artist = super::super::keys::own_key(Artist, location).unwrap();
        for (text, bars, split) in [
            (TEXT, "|Nora Vale|feat.|Tom Reed|", Some(STORED)),
            (
                "by Å  B, C & D!",
                "by|ÅB|,| C |&|D|!",
                Some("by ␟Å  B␟, ␟C␟ & ␟D␟!"),
            ),
            (TEXT, "|Nora Vale feat. Tom Reed|", None),
            (TEXT, "|Nora Vale|with|Tom Reed|", None),
            (TEXT, "|Nora Vale|feat.|Tom Ray|", None),
            (TEXT, "|Nora Vale|feat.|Tom Reed", None),
        ] {
            let items = Items::from_iter([(artist, text), (key, bars)]);
            let tags = [(kind, items)].into_iter().collect();
            let file = super::super::InFile {
                format,
                tags: &tags,
                custom: &custom,
            };
            assert_eq!(
                file.values(ArtistSplit),
                split.into_iter().collect::<Vec<_>>(),
                "{key}: {bars}"
            );
            assert_eq!(file.values(ArtistNames), [""; 0]);
        }
        let native = custom
            .keys(ArtistSplit)
            .find(|k| k.name == key && k.location == location)
            .unwrap();
        assert_eq!(native.usage, Use::Read);
        assert_eq!(
            native.uses(ArtistSplit),
            &[Use::Read, Use::Take, Use::Remove, Use::Ignore]
        );
    }
}

#[test]
fn barred_split_is_saved_and_can_be_cleared_in_the_library() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    let key = "H2_MULTIPLE_ARTISTS";
    let bars = "|Nora Vale|feat.|Tom Reed|";
    seed_comments(&path, &[("ARTIST", TEXT), (key, bars)])?;
    let (data, kept) = save(&path, &Fields::new(), &Kept::default())?;
    assert_eq!(vorbis(&data).get("MO_ARTIST"), [STORED]);
    assert_eq!(vorbis(&data).get("ARTISTS"), ["Nora Vale", "Tom Reed"]);
    let clear = Fields::from([(ArtistSplit, Vec::new())]);
    assert!(plan(&data, &clear, None).is_err());
    let (data, kept) = save(&path, &clear, &kept)?;
    assert_eq!(vorbis(&data).get(key), [bars]);
    assert!(!vorbis(&data).contains("MO_ARTIST"));
    assert!(!vorbis(&data).contains("ARTISTS"));
    assert_eq!(kept.values(ArtistSplit, &[STORED]), Some(&[][..]));
    assert!(plan(&data, &Fields::new(), Some(&kept))?.is_empty());
    Ok(())
}

#[test]
fn barred_split_can_be_ignored_or_taken() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    let key = "H2_MULTIPLE_ARTISTS";
    seed_comments(
        &path,
        &[("ARTIST", TEXT), (key, "|Nora Vale|feat.|Tom Reed|")],
    )?;
    for usage in [Use::Ignore, Use::Take] {
        let custom = using(&[(ArtistSplit, &[("MO_ARTIST", Use::Write), (key, usage)])]);
        let data = save_using(&path, &custom, &Fields::new(), &mut Kept::default())?;
        let taken = usage == Use::Take;
        assert_eq!(vorbis(&data).contains(key), !taken);
        assert_eq!(vorbis(&data).contains("MO_ARTIST"), taken);
        assert_eq!(vorbis(&data).contains("ARTISTS"), taken);
    }
    Ok(())
}

#[test]
fn barred_split_follows_an_artist_edit_with_or_without_a_saved_split() -> Result<()> {
    for saved in [false, true] {
        let (_dir, path) = fixture("flac")?;
        seed_comments(
            &path,
            &[
                ("ARTIST", "Nora Vale  feat. Tom Reed"),
                ("H2_MULTIPLE_ARTISTS", "|Nora Vale|feat.|Tom Reed|"),
            ],
        )?;
        let kept = Kept::default();
        if saved {
            save(&path, &Fields::new(), &kept)?;
        }
        let data = read(&path)?;
        let edit = Fields::from([(Artist, texts(&[TEXT]))]);
        assert_eq!(crate::tags::refusal(&data, Artist, &edit, false), None);
        assert!(plan(&data, &edit, None)?.writes());
        let (data, kept) = save(&path, &edit, &kept)?;
        assert!(kept.is_empty());
        assert_eq!(vorbis(&data).get("MO_ARTIST"), [STORED]);
        assert_eq!(vorbis(&data).get("ARTISTS"), ["Nora Vale", "Tom Reed"]);
        assert!(plan(&data, &Fields::new(), Some(&kept))?.is_empty());

        let edit = Fields::from([(Artist, texts(&["Someone else"]))]);
        assert_eq!(crate::tags::refusal(&data, Artist, &edit, false), None);
        assert!(plan(&data, &edit, None)?.writes());
        let (data, kept) = save(&path, &edit, &kept)?;
        assert!(kept.is_empty());
        assert!(!data.fields.contains_key(&ArtistSplit));
        assert!(!vorbis(&data).contains("ARTISTS"));

        let edit = Fields::from([(Artist, texts(&[TEXT]))]);
        let (data, kept) = save(&path, &edit, &kept)?;
        assert_eq!(vorbis(&data).get("MO_ARTIST"), [STORED]);
        assert_eq!(vorbis(&data).get("ARTISTS"), ["Nora Vale", "Tom Reed"]);
        assert!(kept.is_empty());
    }
    Ok(())
}
