use super::{super::edits, *};
use crate::tags::Field;

const TABLE: &[u8] = b"toc\0\x03\x02a\0b\0";

fn chapter(id: u8, start: u32, end: u32, frames: &[u8]) -> Vec<u8> {
    let mut body = vec![id, 0];
    body.extend(start.to_be_bytes());
    body.extend(end.to_be_bytes());
    body.extend([0, 0, 1, 0, 0, 0, 3, 0]); // Byte offsets
    body.extend(frames);
    body
}

// A short frame has the same size bytes in both versions.
fn frame(id: [u8; 4], bytes: &[u8]) -> Vec<u8> {
    assert!(bytes.len() < 128);
    let mut frame = id.to_vec();
    frame.extend([0, 0, 0, u8::try_from(bytes.len()).unwrap(), 0, 0]);
    frame.extend(bytes);
    frame
}

#[test]
fn the_table_picks_the_songs_and_their_ends_even_with_gaps_and_other_chapters() {
    let a = chapter(b'a', 120, 690, &frame(*b"TIT2", b"\0First"));
    let b = chapter(b'b', 800, 2300, &frame(*b"TIT2", b"\0Second"));
    let picture = chapter(b'p', 500, 2100, &frame(*b"APIC", b"\x01\xff\xfe"));
    let frames = [&b, &picture, &a].into_iter().map(Vec::as_slice);
    let table = [TABLE, &frame(*b"TIT2", b"\x03Contents")].concat();
    let tables = [table.as_slice()].into_iter();
    let got = read(frames.clone(), tables.clone(), true).unwrap();
    assert_eq!(got.ends, [Position::millis(690), Position::millis(2300)]);
    assert_eq!(got.songs.songs[0].start, Position::millis(120));
    assert_eq!(got.songs.songs[1].start, Position::millis(800));
    assert_eq!(got.songs.songs[1].values[&Field::Title], ["Second"]);
    let changed = edit(frames, tables, true, &edits(1, Field::Title, "Début")).unwrap();
    let first = chapter(b'a', 120, 690, &frame(*b"TIT2", "\x03Début".as_bytes()));
    assert_eq!(changed, [b, picture, first]);
}

#[test]
fn without_an_ordered_table_only_the_times_count() {
    let a = chapter(b'a', 100, 800, &[]);
    let b = chapter(b'b', 0, 90, &[]);
    let frames = [&a, &b].into_iter().map(Vec::as_slice);
    let unordered = [b"toc\0\x02\x02a\0b\0".as_slice()].into_iter();
    let got = read(frames.clone(), [].into_iter(), false).unwrap();
    assert_eq!(got.ends, [Position::millis(90), Position::millis(800)]);
    assert_eq!(read(frames.clone(), unordered, false).unwrap(), got);
    assert!(read(frames, [TABLE].into_iter(), false).is_none());
}

#[test]
fn reads_all_four_text_encodings_and_keeps_artist_names_whole() {
    let text = [
        frame(*b"TIT2", b"\0Caf\xe9\0"),
        frame(*b"TPE1", b"\x03A/B; C\0D\0"),
        frame(*b"TALB", b"\x01\xfe\xff\x73\x2b"),
        frame(*b"TCON", b"\x02\0P\0o\0p"),
        frame(*b"TRCK", b"\x0002/18"),
        frame(*b"TSRC", b"\0GBABC1200001"),
        frame(*b"TCOM", b"\x01\xff\xfe\xeb\x00"),
    ]
    .concat();
    let frames = [chapter(b'a', 0, 10, &text), chapter(b'b', 10, 30, &[])];
    let input = frames.iter().map(Vec::as_slice);
    let got = read(input.clone(), [].into_iter(), true).unwrap();
    let values = &got.songs.songs[0].values;
    assert_eq!(values[&Field::Title], ["Café"]);
    assert_eq!(values[&Field::Artist], ["A/B; C", "D"]);
    assert_eq!(values[&Field::Album], ["猫"]);
    assert_eq!(values[&Field::Genre], ["Pop"]);
    assert_eq!(values[&Field::TrackNumber], ["02"]);
    assert_eq!(values[&Field::TrackTotal], ["18"]);
    assert_eq!(values[&Field::Isrc], ["GBABC1200001"]);
    assert_eq!(values[&Field::Composer], ["ë"]);
    let unchanged = BTreeMap::from([(1, values.clone())]);
    assert_eq!(
        edit(input, [].into_iter(), true, &unchanged).unwrap(),
        frames
    );
}

#[test]
fn replaces_adds_and_removes_only_the_requested_text() {
    let mut opaque = frame(*b"PRIV", b"\0\xff\0\x80");
    opaque[9] = 0x40;
    let art = frame(*b"APIC", b"\0image/jpeg\0\x03\0\xff\xd8\xff");
    let title = frame(*b"TIT2", b"\0Kept");
    let text = [
        opaque.clone(),
        frame(*b"TALB", b"\x03Clear"),
        title.clone(),
        art.clone(),
        frame(*b"TRCK", b"\x0004/11"),
        vec![0; 7],
    ]
    .concat();
    let a = chapter(b'a', 0, 980, &text);
    let b = chapter(b'b', 1100, 2300, &[]);
    let changes = Fields::from([
        (Field::Album, vec![]),
        (Field::TrackNumber, vec!["03".into()]),
        (Field::Artist, vec!["A".into(), "B".into()]),
        (Field::Title, vec!["Bad\0input".into()]),
        (Field::Comment, vec!["Other".into()]),
    ]);
    let frames = [&a, &b].into_iter().map(Vec::as_slice);
    let got = edit(
        frames,
        [].into_iter(),
        true,
        &BTreeMap::from([(1, changes)]),
    )
    .unwrap();
    let expected = [
        opaque,
        title,
        art,
        frame(*b"TRCK", b"\x0303/11"),
        frame(*b"TPE1", b"\x03A\0B"),
        vec![0; 7],
    ]
    .concat();
    assert_eq!(got, [chapter(b'a', 0, 980, &expected), b]);
}

#[test]
fn large_frames_use_the_size_and_text_encoding_of_the_tag_version() {
    let frames = [chapter(b'a', 0, 10, &[]), chapter(b'b', 10, 20, &[])];
    let title = "ä".repeat(80);
    for (v4, size_encoding) in [
        (true, [0, 0, 1, 33, 0, 0, 3]),
        (false, [0, 0, 0, 163, 0, 0, 1]),
    ] {
        let changes = edits(2, Field::Title, &title);
        let got = edit(
            frames.iter().map(Vec::as_slice),
            [].into_iter(),
            v4,
            &changes,
        )
        .unwrap();
        assert_eq!(&got[1][22..29], &size_encoding);
        let songs = read(got.iter().map(Vec::as_slice), [].into_iter(), v4)
            .unwrap()
            .songs;
        assert_eq!(songs.songs[1].values[&Field::Title], [title.as_str()]);
    }
}

#[test]
fn rejects_broken_sizes_times_and_text_before_making_any_edits() {
    let a = chapter(b'a', 120, 690, &[]);
    let b = chapter(b'b', 700, 900, &frame(*b"TIT2", b"\x03part"));
    let invalid = |body: &[u8]| {
        let input = [a.as_slice(), body].into_iter();
        for v4 in [true, false] {
            assert!(read(input.clone(), [].into_iter(), v4).is_none());
            assert!(
                edit(
                    input.clone(),
                    [].into_iter(),
                    v4,
                    &edits(1, Field::Title, "New")
                )
                .is_none()
            );
        }
    };
    assert!(read([a.as_slice()].into_iter(), [].into_iter(), true).is_none());
    for length in (0..b.len()).filter(|&n| n != 18) {
        invalid(&b[..length]);
    }
    invalid(&chapter(b'a', 700, 900, &[]));
    invalid(&chapter(b'b', 120, 900, &[]));
    invalid(&chapter(b'b', 700, 700, &[]));
    invalid(&chapter(b'b', 700, 600, &[]));
    for bytes in [
        frame(*b"TIT2", b"\x03\xff"),
        frame(*b"TIT2", b"\x01xx"),
        frame(*b"TIT2", b"\x02x"),
        frame(*b"TIT2", b"\x08other"),
        frame(*b"CTOC", TABLE),
        frame(*b"CHAP", &a),
        b"TIT2\xff\xff\xff\xff\0\0".to_vec(),
        b"\0\0\0x".to_vec(),
    ] {
        invalid(&chapter(b'b', 700, 900, &bytes));
    }
}

#[test]
fn leaves_nested_incomplete_and_conflicting_tables_alone() {
    let frames = [chapter(b'a', 0, 10, &[]), chapter(b'b', 10, 20, &[])];
    let input = frames.iter().map(Vec::as_slice);
    assert!(read(input.clone(), [TABLE, TABLE].into_iter(), true).is_none());
    for table in [
        b"toc\0\x01\x02a\0b\0".as_slice(),
        b"toc\0\x03\x02a\0a\0",
        b"toc\0\x03\x02a\0c\0",
        b"toc\0\x03\x02a\0b\0TIT2",
        b"a\0\x03\x02a\0b\0",
        b"toc\0\x03\x01a\0",
    ]
    .into_iter()
    .chain((0..TABLE.len()).map(|len| &TABLE[..len]))
    {
        assert!(read(input.clone(), [table].into_iter(), true).is_none());
        assert!(edit(input.clone(), [table].into_iter(), true, &BTreeMap::new()).is_none());
    }
}

#[test]
fn respects_read_only_text_and_keeps_other_status_flags_and_the_track_number() {
    for (v4, protected, ordinary) in [(true, 0x10, 0x40), (false, 0x20, 0x80)] {
        let mut title = frame(*b"TIT2", b"\0Keep");
        title[8] = protected;
        let mut track = frame(*b"TRCK", b"\x0002/12");
        track[8] = ordinary;
        let a = chapter(b'a', 0, 10, &[title.clone(), track].concat());
        let b = chapter(b'b', 10, 20, &[]);
        let fields = Fields::from([
            (Field::Title, vec!["Replace".into()]),
            (Field::TrackTotal, vec!["13".into()]),
        ]);
        let frames = [&a, &b].into_iter().map(Vec::as_slice);
        let got = edit(frames, [].into_iter(), v4, &BTreeMap::from([(1, fields)])).unwrap();
        let start = 18 + title.len();
        assert_eq!(&got[0][..start], &a[..start]);
        assert_eq!(got[0][start + 8], ordinary);
        let songs = read(got.iter().map(Vec::as_slice), [].into_iter(), v4)
            .unwrap()
            .songs;
        assert_eq!(songs.songs[0].values[&Field::TrackNumber], ["02"]);
        assert_eq!(songs.songs[0].values[&Field::TrackTotal], ["13"]);
    }
}
