//! Edits that a file cannot hold, divided between it and the library.

use super::{
    super::{
        DatePart,
        Field::{self, OriginalDate},
        Kept, KeptChanges, KeptValue, Split, TagKind, remark_on_edit, split,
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
    data.tag = tag;
    data.fields = fields(values);
    data
}

fn value(value: &str, in_file: &str) -> KeptValue {
    let values = |text: &str| fields(&[(Title, text)]).remove(&Title).unwrap();
    KeptValue {
        values: values(value),
        in_file: values(in_file),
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
    let expected = Split {
        file: fields(file),
        library: library.collect(),
    };
    let found = split(data, &fields(edits), kept).unwrap();
    assert_eq!(found, expected, "{:?}: {edits:?}", data.tag);
}

#[test]
fn a_file_gets_what_it_can_hold_of_an_edit() {
    use TagKind::{Ape, Id3v23, Id3v24, Mp4, Riff, Vorbis};
    let none = &Kept::default();
    let old = [(Title, "Old"), (Date, "1999"), (OriginalDate, "1980")];
    for (tag, edit, file, library) in [
        // The file has room, or the edit clears it.
        (Riff, (Title, "New"), Some("New"), None),
        (Id3v23, (Date, "2004-06-05"), Some("2004-06-05"), None),
        (Id3v24, (Date, "2004-06"), Some("2004-06"), None),
        (Vorbis, (TrackNumber, "A1"), Some("A1"), None),
        (Mp4, (Title, ""), Some(""), None),
        // It has no place for the field.
        (Riff, (AlbumArtist, "Me"), None, Some(("Me", ""))),
        (Riff, (AlbumArtist, ""), None, None),
        // It can hold a part, or nothing of the value.
        (
            Id3v23,
            (Date, "2004-06"),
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
        (TagKind::Riff, Date, "2004-02-31", "does not have this day"),
        (TagKind::Id3v23, Date, "May 2004", "Use YYYY"),
        (TagKind::Vorbis, OriginalDate, "2004-2005", "Use YYYY"),
        (TagKind::Id3v24, Genre, "17", "genre number"),
        (TagKind::Mp4, TrackNumber, "01", "leading zeros"),
        (TagKind::Mp4, Field::Bpm, "0120", "whole number"),
        (TagKind::Riff, AlbumArtist, "a\0b", "NUL"),
    ] {
        let edits = fields(&[(Title, "Fine"), (field, value)]);
        let error = split(&file(tag, &[]), &edits, &Kept::default()).unwrap_err();
        let error = error.to_string();
        assert!(error.contains(reason), "{value}: {error}");
    }
}

#[test]
fn kept_values_follow_what_happens_to_the_file() {
    let before = || {
        let values = [
            (Date, value("2004-06", "2004")),
            (AlbumArtist, value("Me", "")),
            (TrackTotal, value("12", "")),
        ];
        values.into_iter().collect::<Kept>()
    };
    let kept = before();
    let title = [(Title, "New")];
    // Another edit leaves them alone, and an edit of theirs replaces or ends them.
    let old = file(TagKind::Id3v23, &[(Date, "2004")]);
    let mut other = old.fields.clone();
    other.insert(Title, vec!["New".into()]);
    let riff = file(TagKind::Riff, &[(Date, "2004")]);
    divides(
        &riff,
        &before(),
        &title,
        &[(Title, "New"), (Date, "2004-06")],
        &[(Date, "", "")],
    );
    divides(
        &old,
        &kept,
        &[(Date, "2004-07")],
        &[(AlbumArtist, "Me")],
        &[(Date, "2004-07", "2004"), (AlbumArtist, "", "")],
    );
    divides(
        &riff,
        &kept,
        &[(AlbumArtist, "")],
        &[(Date, "2004-06")],
        &[(Date, "", ""), (AlbumArtist, "", "")],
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
    let changed = file(TagKind::Id3v23, &[(Date, "2005"), (AlbumArtist, "You")]);
    let mut seen = before();
    let in_file = |field: Field| changed.fields.get(&field).cloned().unwrap_or_default();
    assert_eq!(seen.values(Date, &in_file(Date)), None);
    assert_eq!(
        seen.values(TrackTotal, &in_file(TrackTotal)),
        Some(&["12".to_owned()][..])
    );
    assert_eq!(seen.names(in_file, &changed.custom), "Total tracks");
    divides(&changed, &seen, &title, &title, &[]);
    divides(
        &changed,
        &seen,
        &[(Date, "2006")],
        &[(Date, "2006")],
        &[(Date, "", "")],
    );
    // A value that is gone from the file was not replaced.
    assert_eq!(
        seen.values(Date, &[""; 0]),
        Some(&["2004-06".to_owned()][..])
    );

    seen.apply(KeptChanges::from([
        (Date, None),
        (Title, Some(value("A", ""))),
    ]));
    assert_eq!(
        seen.names(|_| Vec::<String>::new(), &changed.custom),
        "Title; Album artist; Total tracks"
    );
}

#[test]
fn it_says_why_only_the_library_has_a_value() {
    let custom = Custom::default();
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
            "RIFF INFO has no place for this tag",
        ),
        (
            TagKind::Id3v23,
            Date,
            "2004-06",
            "ID3v2.3 stores a date as YYYY or YYYY-MM-DD",
        ),
        (
            TagKind::Mp4,
            TrackNumber,
            "A1",
            "M4A stores only numbers from 1 to 65535",
        ),
    ] {
        let new = remark_on_edit((field, None), |_| vec![value.to_owned()], tag, &custom);
        assert_eq!(new, only(reason), "an edit");
        let kept = kept(field, value, "");
        let old = kept.remark((field, None), &[""; 0], tag, &custom);
        assert_eq!(old, only(reason), "what it kept");
    }
    let remark = |kept: &Kept, field, in_file: &str, tag| {
        let in_file = value(in_file, "").values;
        kept.remark((field, None), &in_file, tag, &custom)
    };
    let total = remark(&kept(TrackTotal, "12", ""), TrackTotal, "", TagKind::Ape);
    let needs_number = "APE has a total only together with its number";
    assert_eq!(total, only(needs_number));
    for (number, expected) in [("", only(needs_number)), ("3", None)] {
        let after = fields(&[(TrackNumber, number), (TrackTotal, "12")]);
        let after = |field| after[&field].clone();
        let total = remark_on_edit((TrackTotal, None), after, TagKind::Ape, &custom);
        assert_eq!(total, expected, "with the number {number:?}");
        let total = remark_on_edit((TrackTotal, None), after, TagKind::Vorbis, &custom);
        assert_eq!(total, None, "Vorbis comments can have it alone");
    }
    let date = kept(Date, "2004-06", "2004");
    let fits = remark(&date, Date, "2004", TagKind::Id3v24).unwrap();
    assert!(fits.contains("The file can hold it by now"), "{fits}");
    assert_eq!(remark(&date, Date, "2005", TagKind::Id3v23), None);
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
            "Month",
        ),
        (
            TagKind::Vorbis,
            "XXXX-05-17",
            "",
            [false, false, true, true],
            "Month; Day",
        ),
        (
            TagKind::Vorbis,
            "2004-XX-05",
            "2004",
            [false, false, false, true],
            "Day",
        ),
        (
            TagKind::Id3v23,
            "2004-06",
            "2004",
            [true, false, true, false],
            "Date",
        ),
        (
            TagKind::Id3v24,
            "2004-06-05T07:00",
            "2004-06-05",
            [true, false, false, false],
            "Date",
        ),
    ] {
        let value = value(date, in_file);
        let new = columns.map(|part| {
            let remark = remark_on_edit((Date, part), |_| value.values.clone(), tag, &custom);
            remark.is_some()
        });
        assert_eq!(new, marked, "an edit to {date}");
        let in_file = value.in_file.clone();
        let kept: Kept = [(Date, value)].into_iter().collect();
        let old = columns.map(|part| {
            let remark = kept.remark((Date, part), &in_file, tag, &custom);
            remark.is_some()
        });
        assert_eq!(old, marked, "{date} from earlier");
        assert_eq!(kept.names(|_| in_file.clone(), &custom), names);
    }
}
