//! Exercise the writer directly, comparing native items with Lofty's independent reader.

use super::{
    Result, append_chunk, change, contains, edit, fixture, frame, payload, read, same_version,
    seed_frames, seed_tag, tag,
};
use crate::tags::{
    Error,
    Field::{Album, Artist, Genre, Title, TrackNumber},
    Fields, Items,
    id3::{
        Edits,
        Version::{self, V3, V4},
        remove,
    },
};
use lofty::file::FileType::{self, Aiff, Mpeg, Wav};
use std::{fs, path::Path};

fn items(path: &Path) -> Result<crate::tags::Items> {
    Ok(super::items(&read(path)?, crate::tags::Location::Id3).clone())
}

fn save(path: &Path, format: FileType, edits: &Edits, version: Version) -> crate::tags::Result<()> {
    let content = crate::tags::id3::Content {
        edits,
        version,
        chapters: None,
        pictures: None,
    };
    crate::tags::id3::save(path, format, &content)
}

fn convert(path: &Path, version: Version) -> Result<()> {
    Ok(save(path, Mpeg, &Edits::new(), version)?)
}

fn edits(values: &[(&str, &str)]) -> Edits {
    values
        .iter()
        .map(|(key, value)| {
            (
                key.to_string(),
                (!value.is_empty()).then(|| value.to_string()),
            )
        })
        .collect()
}

pub(super) fn old(id: [u8; 3], body: &[u8]) -> Vec<u8> {
    [
        id.as_slice(),
        &[0, 0, u8::try_from(body.len()).unwrap()],
        body,
    ]
    .concat()
}

#[test]
fn upgrade_v2_and_fill_in_from_both_later_versions() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let first = tag(
        2,
        0,
        &[
            old(*b"TT2", b"\0First"),
            old(*b"TXX", b"\0a\0one"),
            old(*b"COM", b"\0eng\0original"),
            old(*b"PIC", b"\0JPG\x03\0\xff\xd8\xff"),
            old(*b"XYZ", b"unread"),
        ]
        .concat(),
    );
    let second = tag(
        3,
        0,
        &[
            frame(*b"TIT2", 0, b"\0Discard"),
            frame(*b"TALB", 0, b"\0Album"),
            frame(*b"TXXX", 0, b"\0a\0discard"),
            frame(*b"COMM", 0, b"\0eng\0discard"),
            frame(*b"COMM", 0, b"\0fra\0autre"),
            frame(*b"PRIV", 0, b"owner\0data"),
        ]
        .concat(),
    );
    let third = tag(
        4,
        0,
        &[
            frame(*b"TALB", 0, b"\x03Discard"),
            frame(*b"TXXX", 0, b"\x03b\0two"),
            frame(*b"PRIV", 0, b"owner\0data"),
            frame(*b"PRIV", 0, b"owner\0other"),
        ]
        .concat(),
    );
    let tags = [first, second, third].concat();
    for version in [V3, V4] {
        seed_tag(&path, &tags)?;
        let before = items(&path)?;
        let size = fs::metadata(&path)?.len();
        convert(&path, version)?;
        assert_eq!(fs::metadata(&path)?.len(), size);
        let after = items(&path)?;
        // The frame that no later version has keeps its content behind another ID.
        assert_eq!(before.get("XYZ"), ["unread"]);
        assert_eq!(after.get("XXYZ"), ["unread"]);
        let known = |items: &Items| {
            let known = items.iter().filter(|(key, _)| !key.ends_with("XYZ"));
            let known = known.map(|(key, values)| format!("{key}={values:?}"));
            known.collect::<Vec<_>>()
        };
        assert_eq!(known(&after), known(&before));
        assert_eq!(after.get("COMM"), ["original", "autre"]);
        assert_eq!(after.get("TXXX:b"), ["two"]);
        let bytes = fs::read(&path)?;
        assert!(!payload("mp3", &bytes).starts_with(b"ID3"));
        assert!(!contains(&bytes, b"Discard"));
        assert!(contains(&bytes, b"image/jpeg\0\x03\0\xff\xd8\xff"));
        assert!(contains(&bytes, &frame(*b"XXYZ", 0, b"unread")));
        assert_eq!(bytes.windows(4).filter(|w| *w == b"PRIV").count(), 2);
    }
    Ok(())
}

#[test]
fn v2_identifiers_and_whole_tag_unsynchronization() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let ids = [
        (b"TCP", b"TCMP"),
        (b"TS2", b"TSO2"),
        (b"TSA", b"TSOA"),
        (b"TSC", b"TSOC"),
        (b"TSP", b"TSOP"),
        (b"TST", b"TSOT"),
        (b"GP1", b"GRP1"),
        (b"MVN", b"MVNM"),
        (b"MVI", b"MVIN"),
        (b"PCS", b"PCST"),
        (b"TDR", b"TDRL"),
        (b"TID", b"TGID"),
        (b"TDS", b"TDES"),
        (b"TCT", b"TCAT"),
        (b"TKW", b"TKWD"),
        (b"WFD", b"WFED"),
        (b"RVA", b"RVAD"),
        (b"EQU", b"EQUA"),
        (b"CRM", b"XCRM"),
        (b"TSI", b"TSIZ"),
    ];
    let mut body: Vec<_> = ids
        .iter()
        .flat_map(|(id, _)| old(**id, b"\0test"))
        .collect();
    body.extend(old(*b"LNK", b"TT2url\0"));
    body.extend(old(*b"TYE", b"\x002002"));
    body.extend(old(*b"TDA", b"\x000506"));
    body.extend(old(*b"TIM", b"\x001234"));
    body.extend(old(*b"PIC", b"\0PNG\x03\0\xff\xe0"));
    body.insert(body.len() - 1, 0);
    seed_tag(&path, &tag(2, 0x80, &body))?;
    convert(&path, V4)?;
    let bytes = fs::read(&path)?;
    for (_, id) in ids {
        assert!(contains(&bytes, &frame(*id, 0, b"\0test")), "{id:?}");
    }
    assert!(contains(&bytes, &frame(*b"LINK", 0, b"TIT2url\0")));
    assert!(contains(&bytes, b"image/png\0\x03\0\xff\xe0"));
    assert!(contains(&bytes, b"2002-06-05T12:34"));
    Ok(())
}

#[test]
fn dates_and_credits_round_trip_with_other_text() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let frames = [
        frame(*b"TYER", 0, b"\x002004"),
        frame(*b"TDAT", 0, b"\x000506"),
        frame(*b"TIME", 0, b"\x001230"),
        frame(*b"TORY", 0, b"\x001999"),
        frame(*b"IPLS", 0, b"\0mix\0Kim\0guitar\0Jo\0"),
        frame(*b"TIT2", 0, b"\0Caf\xe9"),
        frame(*b"COMM", 0, b"\0engnote\0ok"),
        frame(*b"USLT", 0, b"\0eng\0song"),
        frame(*b"WXXX", 0, b"\0web\0https://example.org"),
        frame(*b"XABC", 0, b"\x03\xff\x04"),
    ];
    seed_frames(&path, 3, &frames)?;
    let before = items(&path)?;
    for version in [V4, V3, V4] {
        convert(&path, version)?;
        assert_eq!(items(&path)?, before);
        let bytes = fs::read(&path)?;
        assert!(contains(&bytes, &frames[5..].concat()));
        if version == V4 {
            assert!(contains(&bytes, b"2004-06-05T12:30"));
            assert!(contains(&bytes, b"TIPL"));
            assert!(!contains(&bytes, b"TYER"));
        } else {
            assert!(contains(&bytes, &frames[..5].concat()));
        }
    }
    Ok(())
}

#[test]
fn downgrade_keeps_complete_parts_and_combines_people() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let mut frames = vec![
        frame(*b"TDRC", 0, b"\x032004-06-05T12:30:45"),
        frame(*b"TDOR", 0, b"\x031999-07-12"),
        frame(*b"TIPL", 0, b"\x03mix\0Kim"),
        frame(*b"TMCL", 0, b"\x03violin\0Jo"),
        frame(*b"TPE1", 0, b"\x03A\0B"),
        frame(*b"TXXX", 0, b"\x02\0A\0\0\0B\0\0\0C"),
    ];
    let kept = [
        b"TSOA", b"TSOP", b"TSOT", b"TMOO", b"TSST", b"TDRL", b"TSIZ",
    ];
    frames.extend(kept.iter().map(|id| frame(**id, 0, b"\x032001")));
    seed_frames(&path, 4, &frames)?;
    convert(&path, V3)?;
    let bytes = fs::read(&path)?;
    assert_eq!(bytes.windows(4).filter(|w| *w == b"IPLS").count(), 1);
    for version in [V3, V4] {
        convert(&path, version)?;
        let items = items(&path)?;
        for (key, value) in [
            ("TIPL:mix", "Kim"),
            ("TIPL:violin", "Jo"),
            ("TPE1", "A; B"),
            ("TXXX:A", "B; C"),
            ("TDRC", "2004-06-05T12:30"),
            ("TDOR", "1999"),
        ] {
            assert_eq!(items.get(key), [value], "{key}");
        }
        for id in kept {
            assert_eq!(items.get(std::str::from_utf8(id)?), ["2001"]);
        }
    }
    Ok(())
}

#[test]
fn imperfect_dates_do_not_block_other_edits() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    for value in ["", "bad", "2001-02", "2001-05-04", "2001 broken"] {
        seed_frames(
            &path,
            4,
            &[frame(*b"TDRC", 0, &[b"\x03", value.as_bytes()].concat())],
        )?;
        save(&path, Mpeg, &edits(&[("TIT2", "ok")]), V3)?;
        if value.starts_with("2001") {
            assert!(contains(&fs::read(&path)?, b"2001"));
        }
        convert(&path, V4)?;
        assert_eq!(items(&path)?.get("TIT2"), ["ok"]);
    }
    let date = frame(*b"TDRC", 0, b"\x032001/05/04");
    seed_frames(&path, 4, &[date])?;
    convert(&path, V3)?;
    assert_eq!(items(&path)?.get("TDRC"), ["2001-05-04"]);
    seed_frames(
        &path,
        3,
        &[
            frame(*b"TYER", 0, b"\x002004"),
            frame(*b"TDAT", 0, b"\0bad"),
            frame(*b"TIME", 0, b"\0"),
        ],
    )?;
    convert(&path, V4)?;
    assert_eq!(items(&path)?.get("TDRC"), ["2004"]);
    Ok(())
}

#[test]
fn genre_references_and_refinements() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    for (old, new) in [
        ("(17)", "17"),
        ("(51)(39)Text", "51\x0039\0Text"),
        ("(RX)(CR)", "RX\0CR"),
        ("(17)((odd)", "17\0(odd)"),
    ] {
        seed_frames(
            &path,
            3,
            &[frame(*b"TCON", 0, &[b"\0", old.as_bytes()].concat())],
        )?;
        convert(&path, V4)?;
        assert_eq!(
            items(&path)?.get("TCON"),
            new.split('\0').collect::<Vec<_>>()
        );
        convert(&path, V3)?;
        assert_eq!(items(&path)?.get("TCON"), [old]);
    }
    Ok(())
}

#[test]
fn edit_or_clear_each_described_field_and_binary_id() -> Result<()> {
    for version in [V3, V4] {
        let (_dir, path) = fixture("mp3")?;
        let initial = [
            frame(*b"COMM", 0, b"\0swe\0A"),
            frame(*b"COMM", 0, b"\0eng\0B"),
            frame(*b"COMM", 0, b"\0franote\0C"),
            frame(*b"USLT", 0, b"\0deuverse\0D"),
            frame(*b"USLT", 0, b"\0eng\0E"),
            frame(*b"WXXX", 0, b"\0site\0old"),
            frame(*b"TXXX", 0, b"\0x\0old"),
            frame(*b"TIPL", 0, b"\0Mix\0Jo\0guitar\0Eve\0"),
            frame(*b"APIC", 0, b"\0image/jpeg\0\x03\0data"),
            frame(*b"PRIV", 0, b"one\0data"),
            frame(*b"PRIV", 0, b"two\0data"),
        ];
        seed_frames(&path, 4, &initial)?;
        let changes = [
            ("COMM", "Ä"),
            ("COMM:note", "new"),
            ("USLT", "chorus"),
            ("USLT:verse", "文字"),
            ("WXXX:site", "https://example.org"),
            ("TXXX:x", "changed"),
            ("TIPL:mix", ""),
            ("APIC", ""),
            ("PRIV", ""),
        ];
        save(&path, Mpeg, &edits(&changes), version)?;
        let after = items(&path)?;
        assert_eq!(after.get("COMM"), ["Ä", "B"]);
        for (key, value) in &changes[1..6] {
            assert_eq!(after.get(key), [*value]);
        }
        assert!(!after.contains("TIPL:mix"));
        assert_eq!(after.get("TIPL:guitar"), ["Eve"]);
        let bytes = fs::read(&path)?;
        assert!(contains(&bytes, b"swe") && contains(&bytes, b"fra") && contains(&bytes, b"deu"));
        assert!(!contains(&bytes, b"PRIV") && !contains(&bytes, b"APIC"));
        save(
            &path,
            Mpeg,
            &edits(&[
                ("COMM", ""),
                ("USLT", ""),
                ("TIPL:guitar", ""),
                ("WXXX:site", ""),
                ("TXXX:x", ""),
            ]),
            version,
        )?;
        let after = items(&path)?;
        assert_eq!(after.get("COMM:note"), ["new"]);
        assert_eq!(after.get("USLT:verse"), ["文字"]);
        assert_eq!(after.iter().count(), 2);
        let audio = payload("mp3", &fs::read(&path)?).to_vec();
        save(
            &path,
            Mpeg,
            &edits(&[("COMM:note", ""), ("USLT:verse", "")]),
            version,
        )?;
        assert_eq!(fs::read(&path)?, audio);
    }
    Ok(())
}

#[test]
fn repeated_links_have_one_frame_per_address() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    for version in [V3, V4] {
        for id in [*b"WCOM", *b"WOAR"] {
            let key = str::from_utf8(&id)?;
            let first = frame(id, 0, b"https://example.org/a");
            let next = frame(id, 0, b"https://example.org/b");
            let tags = [tag(3, 0, &first), tag(4, 0, &[first, next].concat())];
            seed_tag(&path, &tags.concat())?;
            let links = ["https://example.org/a", "https://example.org/b"];
            assert_eq!(items(&path)?.get(key), links);
            convert(&path, version)?;
            assert_eq!(items(&path)?.get(key), links);
            let reversed = [links[1], links[0]];
            save(&path, Mpeg, &edits(&[(key, &reversed.join("\0"))]), version)?;
            assert_eq!(items(&path)?.get(key), reversed);
        }
    }
    Ok(())
}

/// Windows does not show comments and lyrics in UTF-8, and empties them when it changes any other
/// tag of the file.
#[test]
fn comments_and_lyrics_are_stored_as_windows_reads_them() -> Result<()> {
    for version in [V3, V4] {
        for key in ["COMM", "USLT"] {
            let (_dir, path) = fixture("mp3")?;
            for (text, stored) in [
                ("Live", b"\0XXX\0Live".as_slice()),
                ("Ä文", b"\x01XXX\xff\xfe\0\0\xff\xfe\xc4\0\x87\x65"),
            ] {
                save(&path, Mpeg, &edits(&[(key, text)]), version)?;
                assert_eq!(items(&path)?.get(key), [text]);
                assert!(contains(&fs::read(&path)?, stored));
            }
        }
    }
    // A save of another tag leaves those of other programs alone.
    let (_dir, path) = fixture("mp3")?;
    let others = [
        frame(*b"COMM", 0, b"\x03eng\0Live"),
        frame(*b"USLT", 0, "\x03deu\0Ä文".as_bytes()),
    ];
    seed_frames(&path, 4, &others)?;
    save(&path, Mpeg, &edits(&[("TIT2", "New")]), V4)?;
    assert!(contains(&fs::read(&path)?, &others.concat()));
    Ok(())
}

#[test]
fn headers_translate_in_both_directions_without_touching_opaque_payloads() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let compressed = b"\x78\x01\x01\x06\0\xf9\xff\0eng\0A\x05\x2d\x01\x7c";
    let v3 = [
        frame(*b"XABC", 0xe0e0, b"\0\0\x01\x01\x85\x90opaque"),
        frame(
            *b"COMM",
            0x80,
            &[b"\0\0\0\x06".as_slice(), compressed].concat(),
        ),
        frame(*b"PRIV", 0x20, b"\x91owner\0data"),
        frame(*b"TIT2", 0x2000, b"\0title"),
    ];
    let v4 = [
        frame(*b"XABC", 0x704d, b"\x90\x85\0\0\x02\x01opaque"),
        frame(
            *b"COMM",
            9,
            &[b"\0\0\0\x06".as_slice(), compressed].concat(),
        ),
        frame(*b"PRIV", 0x40, b"\x91owner\0data"),
        frame(*b"TIT2", 0x1000, b"\0title"),
    ];
    seed_frames(&path, 3, &v3)?;
    convert(&path, V4)?;
    assert!(contains(&fs::read(&path)?, &v4.concat()));
    let before = fs::read(&path)?;
    assert!(matches!(
        save(&path, Mpeg, &edits(&[("TIT2", "new")]), V3),
        Err(Error::ReadOnly(crate::tags::TagKind::Id3v24))
    ));
    assert_eq!(fs::read(&path)?, before);
    convert(&path, V3)?;
    assert!(contains(&fs::read(&path)?, &v3.concat()));
    seed_frames(
        &path,
        4,
        &[frame(*b"PRIV", 0x43, b"\x90\0\0\0\x04a\0\xff\0\xe0")],
    )?;
    convert(&path, V3)?;
    assert!(contains(
        &fs::read(&path)?,
        &frame(*b"PRIV", 0x20, b"\x90a\0\xff\xe0")
    ));
    Ok(())
}

#[test]
fn chapter_children_and_embedded_strings() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let header = [b"one\0".as_slice(), &[0; 16]].concat();
    let child = frame(*b"TDRC", 0, b"\x032004-06-05");
    let chapter = frame(*b"CHAP", 0, &[header, child].concat());
    let table = frame(
        *b"CTOC",
        0,
        &[b"root\0\x03\x01one\0".as_slice(), &chapter].concat(),
    );
    let cover = frame(*b"APIC", 0, b"\x03image/jpeg\0\x03a\0\xff\xd8\xff");
    let object = frame(*b"GEOB", 0, b"\x03text/plain\0a\0b\0\x80\xff");
    let lyrics = frame(*b"SYLT", 0, b"\x03eng\x02\x01a\0b\0\0\0\0\x01");
    seed_frames(&path, 4, &[table, cover, object, lyrics])?;
    convert(&path, V3)?;
    let bytes = fs::read(&path)?;
    assert!(contains(&bytes, b"root\0\x03\x01one\0CHAP"));
    assert!(contains(&bytes, &frame(*b"TDAT", 0, b"\x000506")));
    assert!(contains(
        &bytes,
        b"\x01image/jpeg\0\x03\xff\xfea\0\0\0\xff\xd8\xff"
    ));
    assert!(contains(
        &bytes,
        b"text/plain\0\xff\xfea\0\0\0\xff\xfeb\0\0\0\x80\xff"
    ));
    assert!(contains(
        &bytes,
        b"\x01eng\x02\x01\xff\xfea\0\0\0\xff\xfeb\0\0\0\0\0\0\x01"
    ));
    convert(&path, V4)?;
    assert!(contains(&fs::read(&path)?, b"2004-06-05"));
    seed_frames(&path, 4, &[frame(*b"CTOC", 0, b"root\0\x03\x01bad")])?;
    let before = fs::read(&path)?;
    assert!(convert(&path, V3).is_err());
    assert_eq!(fs::read(&path)?, before);
    Ok(())
}

#[test]
fn sizes_and_damaged_frames() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let data = [0x55; 160];
    let ordinary = [b"XABC\0\0\0\xa0\0\0".as_slice(), &data].concat();
    let safe = [b"XABC\0\0\x01\x20\0\0".as_slice(), &data].concat();
    for version in [3, 4] {
        seed_frames(&path, version, std::slice::from_ref(&ordinary))?;
        convert(&path, V4)?;
        assert!(contains(&fs::read(&path)?, &safe));
        convert(&path, V3)?;
        assert!(contains(&fs::read(&path)?, &ordinary));
    }
    for bad in [
        tag(2, 0, b"TT2\0\0\x08a"),
        tag(3, 0, b"TIT2"),
        tag(4, 0, &frame(*b"PRIV", 0x41, b"\x90\0")),
    ] {
        seed_tag(&path, &bad)?;
        let before = fs::read(&path)?;
        assert!(convert(&path, V3).is_err());
        assert_eq!(fs::read(&path)?, before);
    }
    Ok(())
}

#[test]
fn remove_every_leading_tag_and_move_long_audio_forward() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    for (format, magic) in [
        (Mpeg, b"\xff\xfb\x90\0"),
        (FileType::Flac, b"fLaC"),
        (FileType::Ape, b"MAC "),
        (FileType::WavPack, b"wvpk"),
    ] {
        let mut audio = magic.to_vec();
        audio.extend((0..2_500_000u32).map(|i| (i % 251) as u8));
        let tags = [
            tag(2, 0, &old(*b"TT2", b"\0first")),
            tag(3, 0, &frame(*b"TIT2", 0, b"\0second")),
            tag(4, 0, &[]),
        ]
        .concat();
        fs::write(&path, [tags.as_slice(), &audio].concat())?;
        remove(&path, format)?;
        assert_eq!(fs::read(&path)?, audio);
        remove(&path, format)?;
        assert_eq!(fs::read(&path)?, audio);
    }
    Ok(())
}

#[test]
fn add_convert_and_remove_odd_chunks_among_other_chunks() -> Result<()> {
    for (ext, format, id) in [("wav", Wav, b"id3 "), ("aiff", Aiff, b"ID3 ")] {
        let (_dir, path) = fixture(ext)?;
        append_chunk(&path, *b"JUNK", b"odd")?;
        let original = fs::read(&path)?;
        save(&path, format, &edits(&[("TIT2", "AB")]), V4)?;
        let bytes = fs::read(&path)?;
        let start = original.len();
        assert_eq!(&bytes[start..start + 4], id);
        assert_eq!(&bytes[start + 8..start + 12], b"ID3\x04");
        assert_eq!(items(&path)?.get("TIT2"), ["AB"]);
        assert_eq!(payload(ext, &bytes), payload(ext, &original));
        save(&path, format, &edits(&[("TIT2", "")]), V3)?;
        assert_eq!(fs::read(&path)?, original);

        let one = tag(3, 0, &frame(*b"TIT2", 0, b"\0AB"));
        append_chunk(&path, *id, &one)?;
        append_chunk(&path, *b"JUNK", b"after")?;
        append_chunk(&path, *id, &tag(4, 0, &frame(*b"TALB", 0, b"\x03CD")))?;
        save(&path, format, &edits(&[("TPE1", &"長".repeat(800))]), V4)?;
        let after = items(&path)?;
        assert_eq!(after.get("TIT2"), ["AB"]);
        assert_eq!(after.get("TALB"), ["CD"]);
        assert_eq!(after.get("TPE1"), ["長".repeat(800)]);
        assert!(fs::read(&path)?.ends_with(b"after\0"));
        remove(&path, format)?;
        let after = fs::read(&path)?;
        fs::write(&path, original)?;
        append_chunk(&path, *b"JUNK", b"after")?;
        assert_eq!(after, fs::read(&path)?);
    }
    Ok(())
}

#[test]
fn unreadable_frames_do_not_hide_later_text_or_spread_unsynchronization() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let first = tag(
        4,
        0x80,
        &[
            frame(*b"TIT2", 0, b""),
            frame(*b"PRIV", 0, b"one\0\xff\0\xe0"),
        ]
        .concat(),
    );
    let second = tag(
        4,
        0,
        &[
            frame(*b"TIT2", 0, b"\x03Title"),
            frame(*b"PRIV", 0, b"two\0\xff\0\xe0"),
        ]
        .concat(),
    );
    seed_tag(&path, &[first, second].concat())?;
    let before = items(&path)?;
    assert_eq!(before.get("TIT2"), ["Title"]);
    convert(&path, V4)?;
    assert_eq!(items(&path)?, before);
    let bytes = fs::read(&path)?;
    assert_eq!(bytes[5], 0);
    assert!(contains(&bytes, &frame(*b"PRIV", 2, b"one\0\xff\0\xe0")));
    assert!(contains(&bytes, &frame(*b"PRIV", 0, b"two\0\xff\0\xe0")));
    Ok(())
}

/// `TDAT` has the day first, but `sacd_extract` writes the month first.
#[test]
fn days_and_months_in_the_other_order() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    for (date, time, expected) in [
        ("3112", "2359", "2020-12-31T23:59"),
        ("1231", "2400", "2020-12-31"),
        ("0506", "", "2020-06-05"),
        ("0000", "1200", "2020"),
        ("3113", "1200", "2020"),
        ("0012", "1200", "2020"),
    ] {
        let parts = [(*b"TYER", "2020"), (*b"TDAT", date), (*b"TIME", time)];
        let frames = parts.map(|(id, text)| frame(id, 0, &[b"\0", text.as_bytes()].concat()));
        seed_frames(&path, 3, &frames)?;
        assert_eq!(items(&path)?.get("TDRC"), [expected], "{date}");
        convert(&path, V4)?;
        let items = items(&path)?;
        assert_eq!(items.get("TDRC"), [expected], "{date}");
        // What is no date stays as it is.
        if expected == "2020" {
            assert_eq!(items.get("TDAT"), [date]);
        }
    }
    Ok(())
}

/// Read the file and save a new title, as the app does.
fn retitle(path: &Path) -> Result<()> {
    let metadata = crate::tags::read(path, &same_version())?;
    let saved = change(&metadata, &edit(Title, "New"))?.save(path)?;
    assert_eq!(saved.fields[&Title], ["New"]);
    Ok(())
}

#[test]
fn texts_without_a_valid_encoding_are_latin1() -> Result<()> {
    // A space where the encoding belongs, then no encoding at all.
    let frames: [(_, _, &[u8], &[u8]); 6] = [
        (*b"TRK", *b"TRCK", b" 0", b"\x000"),
        (*b"TYE", *b"TYER", b" 0", b"\x000"),
        (*b"TCO", *b"TCON", b" (12)Other", b"\0(12)Other"),
        (*b"COM", *b"COMM", b" engD\0Caf\xe9", b"\0engD\0Caf\xe9"),
        (*b"TXX", *b"TXXX", b" A\0B", b"\0A\0B"),
        (*b"TP1", *b"TPE1", b"Nora", b"\0Nora"),
    ];
    for version in [2, 3, 4] {
        let (_dir, path) = fixture("mp3")?;
        let body = frames.map(|(old_id, id, body, _)| match version {
            2 => old(old_id, body),
            _ => frame(id, 0, body),
        });
        seed_tag(&path, &tag(version, 0, &body.concat()))?;
        let check = || -> Result<()> {
            let metadata = read(&path)?;
            assert_eq!(metadata.fields[&Genre], ["Other"]);
            assert_eq!(metadata.fields[&TrackNumber], ["0"]);
            let items = items(&path)?;
            for (key, value) in [("COMM:D", "Café"), ("TXXX:A", "B"), ("TPE1", "Nora")] {
                assert_eq!(items.get(key), [value], "ID3v2.{version}, {key}");
            }
            Ok(())
        };
        check()?;
        retitle(&path)?;
        check()?;
        let data = fs::read(&path)?;
        for (_, id, _, body) in frames {
            // A tag of ID3v2.2 becomes one of ID3v2.4, which has other years and genres.
            if version != 2 || !matches!(&id, b"TYER" | b"TCON") {
                assert!(
                    contains(&data, &frame(id, 0, body)),
                    "ID3v2.{version}, {body:?}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn unreadable_frames_do_not_block_others() -> Result<()> {
    for version in [3, 4] {
        let (_dir, path) = fixture("mp3")?;
        let bad = [
            // UTF-16 without a byte order mark, and cut off
            frame(*b"TALB", 0, b"\x01A\0b"),
            // Another encoding than any of these
            frame(*b"TCOM", 0, b"\xffA"),
            frame(*b"APIC", 0, b"image/jpeg\0\x03\0\xff\xd8"),
            frame(*b"TXXX", 0, b"\x01A\0\0\0b"),
            // Not compressed
            frame(
                *b"TENC",
                if version == 4 { 9 } else { 0x80 },
                b"\0\0\0\x05None",
            ),
        ]
        .concat();
        let good = frame(*b"TPE1", 0, b"\0Nora");
        seed_tag(&path, &tag(version, 0, &[bad.clone(), good].concat()))?;
        assert_eq!(read(&path)?.fields, edit(Artist, "Nora"));
        retitle(&path)?;
        let data = fs::read(&path)?;
        assert!(contains(&data, &bad));
        let fields = Fields::from([(Album, vec!["B".into()])]);
        crate::tags::write(&path, &fields, &same_version())?;
        let after = read(&path)?;
        assert_eq!(after.fields[&Album], ["B"]);
        assert!(!contains(&fs::read(&path)?, b"TALB\0\0\0\x04\0\0\x01A\0b"));
    }
    Ok(())
}
