//! Edits that a file cannot hold, divided between it and the library.

use super::{
    super::{
        DatePart,
        Field::{self, Mood, OriginalDate},
        Items, Kept, KeptChanges, KeptValue, NativeKey,
        keys::own_key,
        remark_on_edit,
    },
    *,
};

type Given<'a> = &'a [(Field, &'a str)];

fn fields(values: Given<'_>) -> Fields {
    let values = values.iter();
    values
        .map(|&(field, value)| {
            let values = if value.is_empty() {
                Vec::new()
            } else {
                vec![value.to_owned()]
            };
            (field, values)
        })
        .collect()
}

/// A file with this tag, which has these values.
fn file(tag: TagKind, values: Given<'_>) -> Metadata {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut data = read(&fixtures.join("tone.flac")).unwrap();
    data.format = match tag {
        TagKind::Mp4 => Format::M4a,
        TagKind::Ape => Format::WavPack,
        TagKind::Vorbis => Format::Flac,
        TagKind::Riff => Format::Wav,
        TagKind::Aiff => Format::Aiff,
        _ => Format::Mp3,
    };
    data.custom = settings(|rules| {
        rules.id3 = Id3Version::Same;
        for &(location, _) in data.format.metadata() {
            rules.choose(
                data.format,
                location,
                if tag.location() == location {
                    Use::Write
                } else {
                    Use::Ignore
                },
            );
        }
    });
    let text = |field| {
        values
            .iter()
            .find(|(f, _)| *f == field)
            .map_or("", |(_, value)| *value)
    };
    let shared = matches!(
        tag,
        TagKind::Id3v23 | TagKind::Id3v24 | TagKind::Ape | TagKind::Mp4
    );
    let items = values.iter().filter_map(|&(field, value)| {
        let key = own_key(field, tag.location())?;
        let value = match field {
            TrackNumber if shared && (!text(TrackTotal).is_empty() || tag == TagKind::Mp4) => {
                format!("{value}/{}", text(TrackTotal))
            }
            TrackTotal if shared => return None,
            _ => value.to_owned(),
        };
        (!value.is_empty()).then_some((key, value))
    });
    data.tags = [(tag, items.collect())].into_iter().collect();
    data.fields = data.in_file().fields();
    data
}

/// The text as the values of a field, which has none if it is empty.
fn value_of(text: &str) -> Vec<String> {
    let text = Some(text).filter(|text| !text.is_empty());
    text.map(str::to_owned).into_iter().collect()
}

fn value(value: &str, in_file: &str) -> KeptValue {
    KeptValue {
        values: value_of(value),
        in_file: value_of(in_file),
    }
}

/// Divide edits and check what changes in the file and in the library, given as the value there
/// and the one in the file, or as two empty texts for none.
fn divides(
    data: &Metadata,
    kept: &Kept,
    edits: Given<'_>,
    file: Given<'_>,
    library: &[(Field, &str, &str)],
) {
    let library = library.iter().map(|&(field, text, in_file)| {
        let kept = !text.is_empty();
        (field, kept.then(|| value(text, in_file)))
    });
    let found = plan(data, &fields(edits), Some(kept)).unwrap();
    let mut expected = data.fields.clone();
    expected.extend(fields(file));
    expected.retain(|_, values| !values.is_empty());
    let after = super::super::InFile {
        tags: found.tags().unwrap_or(&data.tags),
        ..data.in_file()
    };
    assert_eq!(after.fields(), expected, "{:?}: {edits:?}", data.tags);
    assert_eq!(found.writes(), !file.is_empty(), "{edits:?}");
    assert_eq!(found.library, library.collect(), "{edits:?}");
}

#[test]
fn a_file_gets_what_it_can_hold_of_an_edit() {
    use TagKind::{Ape, Id3v23, Id3v24, Mp4, Riff, Vorbis};
    let none = &Kept::default();
    let old = [
        (Title, "Old"),
        (ReleaseDate, "1999"),
        (OriginalDate, "1980"),
    ];
    for (tag, edit, file, library) in [
        // The file has room, or the edit clears it.
        (Riff, (Title, "New"), Some("New"), None),
        (
            Id3v23,
            (ReleaseDate, "2004-06-05"),
            Some("2004-06-05"),
            None,
        ),
        (Id3v24, (ReleaseDate, "2004-06"), Some("2004-06"), None),
        (Vorbis, (TrackNumber, "A1"), Some("A1"), None),
        (Mp4, (Title, ""), Some(""), None),
        // It has no place for the field.
        (Riff, (AlbumArtist, "Me"), None, Some(("Me", ""))),
        (Riff, (AlbumArtist, ""), None, None),
        // It can hold a part, or nothing of the value.
        (
            Id3v23,
            (ReleaseDate, "2004-06"),
            Some("2004"),
            Some(("2004-06", "2004")),
        ),
        (
            Id3v23,
            (OriginalDate, "1980-06-05"),
            None,
            Some(("1980-06-05", "1980")),
        ),
        (
            Mp4,
            (Field::Bpm, "120.6"),
            Some("121"),
            Some(("120.6", "121")),
        ),
        (Mp4, (Field::Bpm, "Fast"), None, Some(("Fast", ""))),
        (Mp4, (TrackNumber, "A1"), None, Some(("A1", ""))),
        (Mp4, (TrackTotal, "70000"), None, Some(("70000", ""))),
        // A total is written after its number.
        (Ape, (TrackTotal, "12"), None, Some(("12", ""))),
        (Id3v24, (DiscTotal, "2"), None, Some(("2", ""))),
        (Vorbis, (TrackTotal, "12"), Some("12"), None),
    ] {
        let data = self::file(tag, &old);
        let field = edit.0;
        let file: Vec<_> = file.map(|value| (field, value)).into_iter().collect();
        let library = library.map(|(value, in_file)| (field, value, in_file));
        let library: Vec<_> = library.into_iter().collect();
        divides(&data, none, &[edit], &file, &library);
    }
    // What replaces a value in the file does not leave the old one there.
    let numbered = file(Mp4, &[(TrackNumber, "1")]);
    let edit = [(TrackNumber, "A1")];
    divides(
        &numbered,
        none,
        &edit,
        &[(TrackNumber, "")],
        &[(TrackNumber, "A1", "")],
    );
    let full = file(Id3v24, &[(TrackNumber, "1"), (TrackTotal, "12")]);
    let cleared = [(TrackNumber, ""), (TrackTotal, "")];
    divides(
        &full,
        none,
        &cleared[..1],
        &cleared,
        &[(TrackTotal, "12", "")],
    );
}

#[test]
fn neither_takes_a_mistake() {
    for (tag, field, value, reason) in [
        (
            TagKind::Riff,
            ReleaseDate,
            "2004-02-31",
            "does not have this day",
        ),
        (TagKind::Id3v23, ReleaseDate, "May 2004", "Use YYYY"),
        (TagKind::Vorbis, OriginalDate, "2004-2005", "Use YYYY"),
        (TagKind::Id3v24, Genre, "17", "genre number"),
        (TagKind::Riff, AlbumArtist, "a\0b", "NUL"),
    ] {
        let edits = fields(&[(Title, "Fine"), (field, value)]);
        let error = plan(&file(tag, &[]), &edits, Some(&Kept::default())).unwrap_err();
        let error = error.to_string();
        assert!(error.contains(reason), "{value}: {error}");
    }
}

#[test]
fn the_library_keeps_the_zeros_that_mp4_numbers_cannot_have() {
    let data = file(TagKind::Mp4, &[]);
    for (field, text, number) in [(TrackNumber, "01", "1"), (Field::Bpm, "0120", "120")] {
        let edits = fields(&[(field, text)]);
        let planned = plan(&data, &edits, Some(&Kept::default())).unwrap();
        let kept = [(field, Some(value(text, number)))];
        assert_eq!(planned.library, kept.into_iter().collect::<KeptChanges>());
        // Without a library, nothing would have the zeros.
        let error = plan(&data, &edits, None).unwrap_err();
        assert!(matches!(error, Error::InvalidValue { field: f, .. } if f == field));
    }
}

#[test]
fn kept_values_follow_what_happens_to_the_file() {
    let before = || {
        let values = [
            (ReleaseDate, value("2004-06", "2004")),
            (AlbumArtist, value("Me", "")),
            (TrackTotal, value("12", "")),
        ];
        values.into_iter().collect::<Kept>()
    };
    let kept = before();
    let title = [(Title, "New")];
    // Another edit leaves them alone, and an edit of theirs replaces or ends them.
    let old = file(TagKind::Id3v23, &[(ReleaseDate, "2004")]);
    let riff = file(TagKind::Riff, &[(ReleaseDate, "2004")]);
    divides(
        &riff,
        &before(),
        &title,
        &[(Title, "New"), (ReleaseDate, "2004-06")],
        &[(ReleaseDate, "", "")],
    );
    divides(
        &old,
        &kept,
        &[(ReleaseDate, "2004-07")],
        &[(AlbumArtist, "Me")],
        &[(ReleaseDate, "2004-07", "2004"), (AlbumArtist, "", "")],
    );
    divides(
        &riff,
        &kept,
        &[(AlbumArtist, "")],
        &[(ReleaseDate, "2004-06")],
        &[(ReleaseDate, "", ""), (AlbumArtist, "", "")],
    );
    // The number that a total was waiting for brings it into the file.
    let numbered = [(AlbumArtist, "Me"), (TrackNumber, "1"), (TrackTotal, "12")];
    divides(
        &old,
        &kept,
        &[(TrackNumber, "1")],
        &numbered,
        &[(AlbumArtist, "", ""), (TrackTotal, "", "")],
    );

    // What another program wrote into the file counts, and a later edit leaves it there.
    let changed = file(
        TagKind::Id3v23,
        &[(ReleaseDate, "2005"), (AlbumArtist, "You")],
    );
    let mut seen = before();
    let in_file = |field: Field| changed.fields.get(&field).cloned().unwrap_or_default();
    assert_eq!(seen.values(ReleaseDate, &in_file(ReleaseDate)), None);
    assert_eq!(
        seen.values(TrackTotal, &in_file(TrackTotal)),
        Some(&["12".to_owned()][..])
    );
    assert_eq!(seen.names(in_file, &changed.custom), "Total tracks");
    divides(
        &changed,
        &seen,
        &title,
        &title,
        &[(AlbumArtist, "", ""), (ReleaseDate, "", "")],
    );
    divides(
        &changed,
        &seen,
        &[(ReleaseDate, "2006")],
        &[(ReleaseDate, "2006")],
        &[(ReleaseDate, "", ""), (AlbumArtist, "", "")],
    );
    // A value that is gone from the file was not replaced.
    assert_eq!(
        seen.values(ReleaseDate, &[""; 0]),
        Some(&["2004-06".to_owned()][..])
    );

    seen.apply(KeptChanges::from([
        (ReleaseDate, None),
        (Title, Some(value("A", ""))),
    ]));
    assert_eq!(
        seen.names(|_| Vec::<String>::new(), &changed.custom),
        "Title; Album artist; Total tracks"
    );
}

#[test]
fn it_says_why_only_the_library_has_a_value() {
    let kept = |field, text: &str, in_file: &str| {
        let kept = [(field, value(text, in_file))];
        kept.into_iter().collect::<Kept>()
    };
    let only = |reason| Some(format!("Only in the library: {reason}"));
    for (tag, field, value, reason) in [
        (
            TagKind::Riff,
            AlbumArtist,
            "5",
            "A save only updates the fields of this tag, and the file has none of them",
        ),
        (
            TagKind::Id3v23,
            ReleaseDate,
            "2004-06",
            "ID3v2.3 stores a date as YYYY or YYYY-MM-DD",
        ),
        (
            TagKind::Mp4,
            TrackNumber,
            "A1",
            "M4A stores numbers from 1 to 65535 without leading zeros",
        ),
        (
            TagKind::Mp4,
            TrackNumber,
            "18446744073709551615.5",
            "M4A stores numbers from 1 to 65535 without leading zeros",
        ),
    ] {
        let none = file(tag, &[]);
        let after = |_| vec![value.to_owned()];
        let new = remark_on_edit((field, None), after, none.in_file());
        assert_eq!(new, only(reason), "an edit");
        let kept = kept(field, value, "");
        let old = kept.remark((field, None), none.in_file());
        assert_eq!(old, only(reason), "what it kept");
        let planned = plan(&none, &Fields::new(), Some(&kept)).unwrap();
        let preview =
            super::super::Preview::new(&none, &Fields::new(), Some(&kept), Some(&planned));
        assert_eq!(preview.library.len(), 1);
        assert_eq!(preview.library[0].values, [value]);
        assert_eq!(preview.library[0].reason, reason);
    }
    let remark = |kept: &Kept, field, in_file: &str, tag| {
        kept.remark((field, None), file(tag, &[(field, in_file)]).in_file())
    };
    let total = remark(&kept(TrackTotal, "12", ""), TrackTotal, "", TagKind::Ape);
    let needs_number = "The file can only have a total together with its number";
    assert_eq!(total, only(needs_number));
    for (number, expected) in [("", only(needs_number)), ("3", None)] {
        let after = fields(&[(TrackNumber, number), (TrackTotal, "12")]);
        let after = |field| after[&field].clone();
        let on_edit = |tag| remark_on_edit((TrackTotal, None), after, file(tag, &[]).in_file());
        let total = on_edit(TagKind::Ape);
        assert_eq!(total, expected, "with the number {number:?}");
        let total = on_edit(TagKind::Vorbis);
        assert_eq!(total, None, "Vorbis comments can have it alone");
    }
    let date = kept(ReleaseDate, "2004-06", "2004");
    let fits = remark(&date, ReleaseDate, "2004", TagKind::Id3v24).unwrap();
    assert!(fits.contains("The file can hold it by now"), "{fits}");
    assert_eq!(remark(&date, ReleaseDate, "2005", TagKind::Id3v23), None);
}

#[test]
fn it_marks_the_parts_of_a_date_that_the_file_lacks() {
    let custom = Custom::default();
    let columns = [
        None,
        Some(DatePart::Year),
        Some(DatePart::Month),
        Some(DatePart::Day),
    ];
    for (tag, date, in_file, marked, names) in [
        (
            TagKind::Vorbis,
            "XXXX-05",
            "",
            [false, false, true, false],
            "Release month",
        ),
        (
            TagKind::Vorbis,
            "XXXX-05-17",
            "",
            [false, false, true, true],
            "Release month; Release day",
        ),
        (
            TagKind::Vorbis,
            "2004-XX-05",
            "2004",
            [false, false, false, true],
            "Release day",
        ),
        (
            TagKind::Id3v23,
            "2004-06",
            "2004",
            [true, false, true, false],
            "Release date",
        ),
        (
            TagKind::Id3v23,
            "2004-06-05T07:00:15",
            "2004-06-05T07:00",
            [true, false, false, false],
            "Release date",
        ),
    ] {
        let none = file(tag, &[]);
        let value = value(date, in_file);
        let new = columns.map(|part| {
            let after = |_| value.values.clone();
            let remark = remark_on_edit((ReleaseDate, part), after, none.in_file());
            remark.is_some()
        });
        assert_eq!(new, marked, "an edit to {date}");
        let kept: Kept = [(ReleaseDate, value)].into_iter().collect();
        let old = columns.map(|part| {
            let remark = kept.remark(
                (ReleaseDate, part),
                file(tag, &[(ReleaseDate, in_file)]).in_file(),
            );
            remark.is_some()
        });
        assert_eq!(old, marked, "{date} from earlier");
        assert_eq!(kept.names(|_| value_of(in_file), &custom), names);
        let data = file(tag, &[(ReleaseDate, in_file)]);
        let edits = Fields::new();
        let planned = plan(&data, &edits, Some(&kept)).unwrap();
        let preview = super::super::Preview::new(&data, &edits, Some(&kept), Some(&planned));
        let listed: Vec<_> = preview
            .library
            .iter()
            .map(|value| value.tag.as_str())
            .collect();
        assert_eq!(listed.join("; "), names);
    }
}

/// Every way to give each of `N` fields one of the uses, or to leave it out.
fn all_uses<const N: usize>() -> Vec<[Option<Use>; N]> {
    let choices: Vec<_> = Use::ALL.into_iter().map(Some).chain([None]).collect();
    let count = choices.len().pow(u32::try_from(N).unwrap());
    let nth = |index: usize| {
        std::array::from_fn(|place| {
            let digit = index / choices.len().pow(u32::try_from(place).unwrap());
            choices[digit % choices.len()]
        })
    };
    (0..count).map(nth).collect()
}

/// The fields that are not left out, as keys to choose.
fn keys(names: &[&str], uses: &[Option<Use>]) -> Vec<NativeKey> {
    names
        .iter()
        .zip(uses)
        .filter_map(|(&name, usage)| {
            usage.map(|usage| NativeKey::new(Location::Vorbis, name).with(usage))
        })
        .collect()
}

/// Apply the predicted changes to the tags and return what the library keeps.
fn save(data: &mut Metadata, edits: &Fields) -> Result<Kept> {
    let planned = plan(data, edits, Some(&Kept::default()))?;
    if planned.writes() {
        data.tags = planned.after;
    }
    let mut kept = Kept::default();
    kept.apply(planned.library);
    Ok(kept)
}

fn seed_vorbis(data: &mut Metadata, items: Items, fields: &[Field]) {
    data.tags = [(TagKind::Vorbis, items)].into_iter().collect();
    data.fields = fields
        .iter()
        .filter_map(|&field| {
            let values = data.in_file().values(field);
            (!values.is_empty()).then(|| (field, super::super::values::owned(&values)))
        })
        .collect();
}

/// The tag shows every edit afterwards, from the file or from the library, and every field is only
/// changed as its use says.
#[test]
fn an_edit_shows_whatever_the_uses_of_the_fields_are() -> Result<()> {
    let names = ["MOOD", "FEELING", "ATMOSPHERE"];
    let texts = ["", "Calm", "Wild"];
    let mut data = file(TagKind::Vorbis, &[]);
    let mut in_library = Vec::new();
    for uses in all_uses::<3>() {
        let mut custom = Custom::default();
        custom.choose(Mood, Some(keys(&names, &uses)));
        data.custom = custom;
        for (index, edit) in (0..27).flat_map(|index| ["New", ""].map(|edit| (index, edit))) {
            let seed = [index % 3, index / 3 % 3, index / 9].map(|text| texts[text]);
            let case = format!("{uses:?} {seed:?} {edit:?}");
            let items = names.iter().zip(seed).filter(|(_, text)| !text.is_empty());
            let items: Items = items.collect();
            seed_vorbis(&mut data, items, &[Mood]);
            let remark = remark_on_edit((Mood, None), |_| value_of(edit), data.in_file());
            let kept = save(&mut data, &fields(&[(Mood, edit)]))?;
            let in_file = data.in_file().values(Mood);
            let effective = kept.values(Mood, &in_file).map(<[String]>::concat);
            in_library.push(effective.is_some());
            assert_eq!(remark.is_some(), effective.is_some(), "{case} {remark:?}");
            assert_eq!(effective.unwrap_or(in_file.concat()), edit, "{case}");
            let later = kept.remark((Mood, None), data.in_file());
            assert_eq!(later, remark, "{case}");
            for ((name, usage), before) in names.iter().zip(uses).zip(seed) {
                let expected = match usage {
                    Some(Use::Write) => edit,
                    Some(Use::Take | Use::Remove) => "",
                    Some(Use::Update) if !before.is_empty() => edit,
                    _ => before,
                };
                assert_eq!(
                    data.tags
                        .get(Location::Vorbis)
                        .map_or_else(String::new, |(_, items)| items.get(name).concat()),
                    expected,
                    "{case} in {name}"
                );
            }
            // What is settled stays so when something else is saved.
            data.fields = data.in_file().fields();
            let again = plan(&data, &Fields::new(), Some(&kept))?;
            assert!(again.is_empty(), "{case} {again:?}");
        }
    }
    let kept = in_library.iter().filter(|kept| **kept).count();
    assert!(kept > 400 && in_library.len() - kept > 2000, "{kept}");
    Ok(())
}

/// The same for a number and its total, which the fields of the number can have too. An edit of
/// one leaves the other as it was. Each choice of uses gets a few of the files in turn, as all of
/// them would take a minute.
#[test]
fn a_number_and_its_total_show_edits_whatever_the_uses_of_their_fields_are() -> Result<()> {
    let names = ["TRACKNUMBER", "TRACK", "TRACKTOTAL", "MYTOTAL"];
    let edits: [Given<'_>; 6] = [
        &[(TrackNumber, "4")],
        &[(TrackNumber, "")],
        &[(TrackTotal, "15")],
        &[(TrackTotal, "")],
        &[(TrackNumber, "4"), (TrackTotal, "15")],
        &[(TrackNumber, ""), (TrackTotal, "")],
    ];
    let mut data = file(TagKind::Vorbis, &[]);
    for (turn, uses) in all_uses::<4>().into_iter().enumerate() {
        let mut custom = Custom::default();
        for (field, at) in [(TrackNumber, 0..2), (TrackTotal, 2..4)] {
            let keys = keys(&names[at.clone()], &uses[at]);
            custom.choose(field, Some(keys));
        }
        data.custom = custom;
        let files = (turn % 8..32).step_by(8);
        for (index, edit) in files.flat_map(|index| edits.map(|edit| (index, edit))) {
            let seed = [
                ["", "3", "3/12", "/12"][index % 4],
                ["", "9/14"][index / 4 % 2],
                ["", "12"][index / 8 % 2],
                ["", "99"][index / 16],
            ];
            let case = format!("{uses:?} {seed:?} {edit:?}");
            let items = names.iter().zip(seed).filter(|(_, text)| !text.is_empty());
            let items: Items = items.collect();
            seed_vorbis(&mut data, items, &[TrackNumber, TrackTotal]);
            let mut expected =
                [TrackNumber, TrackTotal].map(|field| data.in_file().values(field).concat());
            for (field, text) in edit {
                (*text).clone_into(&mut expected[usize::from(*field == TrackTotal)]);
            }
            let saved = save(&mut data, &fields(edit));
            let kept = saved.map_err(|error| format!("{case}: {error}"))?;
            let shown = [TrackNumber, TrackTotal].map(|field| {
                let in_file = data.in_file().values(field);
                let kept = kept.values(field, &in_file).map(<[String]>::concat);
                kept.unwrap_or(in_file.concat())
            });
            assert_eq!(shown, expected, "{case} {:?} {kept:?}", data.tags);
            for ((name, usage), before) in names.iter().zip(uses).zip(seed) {
                if usage.is_none_or(|usage| matches!(usage, Use::Read | Use::Ignore)) {
                    assert_eq!(
                        data.tags
                            .get(Location::Vorbis)
                            .map_or_else(String::new, |(_, items)| items.get(name).concat()),
                        before,
                        "{case} in {name}"
                    );
                }
            }
        }
    }
    Ok(())
}
