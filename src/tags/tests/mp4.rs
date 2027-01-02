use super::{Album, Artist, Fields, Result, Title, change, edit, fixture, fs, read, write};
use lofty::{
    config::WriteOptions,
    mp4::{Atom, AtomData, AtomIdent, DataType, Ilst},
    tag::TagExt,
};
use std::{path::Path, process::Command};

// Made with ffmpeg -f lavfi -i sine=d=1:r=8000 -c:a aac -b:a 16k -metadata title=LongOriginalTitle
// followed by one of:
// -movflags +empty_moov+frag_keyframe -frag_duration 200000 fragmented.m4a
// -movflags +frag_keyframe -frag_duration 500000 fragments-after-start.m4a, with d=2
// -movflags +use_metadata_tags -metadata artist=Artist -metadata album=Album
//     -metadata session_id=extra keyed.m4a
// The audiobook has a file with two chapters, One and Two, of a second each instead:
// ffmpeg -f lavfi -i sine=d=2:r=8000 -i chapters.txt -map 0:a -map_chapters 1 -map_metadata 1
//     -c:a aac -b:a 16k -fflags +bitexact -flags:a +bitexact -movflags +faststart chapters.m4b
// The same with -b:a 8k and -movflags +frag_keyframe -frag_duration 1000000 has the chapters, and
// the sound of the first second, before the fragments: fragments-with-chapters.m4a
pub(super) const FRAGMENTED: &[u8] = include_bytes!("fragmented.m4a");
const PARTLY_FRAGMENTED: &[u8] = include_bytes!("fragments-after-start.m4a");
const KEYED: &[u8] = include_bytes!("keyed.m4a");
pub(super) const AUDIOBOOK: &[u8] = include_bytes!("chapters.m4b");

fn refused(original: &[u8], title: &str, reason: &str) -> Result<()> {
    let (_dir, path) = fixture("m4a")?;
    fs::write(&path, original)?;
    let edits = edit(Title, title);
    let change = change(&read(&path)?, &edits)?;
    let error = change.prepare(&path, &|_| true).unwrap_err();
    assert!(error.reason().contains(reason), "{error}");
    assert_eq!(fs::read(&path)?, original);

    // Even a direct write without the editor's temporary copy must leave the file intact.
    assert!(write(&path, &edits).is_err());
    assert_eq!(fs::read(path)?, original);
    Ok(())
}

/// A save can move the sound, and then changes the table with its positions. A wrong count must not
/// make it write over what follows the table, such as the next track.
#[test]
fn a_table_of_positions_with_too_large_a_count_is_refused() -> Result<()> {
    let video = include_bytes!("../../../tests/videos/video.mp4");
    let table = video.windows(4).position(|name| name == b"stco").unwrap();
    let mut damaged = video.to_vec();
    damaged[table + 11] += 1;
    refused(&damaged, "Another title", "size")?;
    // The other kind of table has twice as many bytes for each.
    let mut damaged = video.to_vec();
    damaged[table..table + 4].copy_from_slice(b"co64");
    refused(&damaged, "Another title", "size")
}

/// The header of such a file says that it has no length, or only has that of the first part.
#[test]
fn fragments_have_a_duration() -> Result<()> {
    let (_dir, path) = fixture("m4a")?;
    for (file, length, rate) in [(FRAGMENTED, 1128, 21), (PARTLY_FRAGMENTED, 2128, 17)] {
        fs::write(&path, file)?;
        let properties = read(&path)?.properties;
        assert_eq!(properties.duration().as_millis(), length);
        assert_eq!(properties.audio_bitrate(), None);
        assert_eq!(properties.overall_bitrate(), Some(rate));
    }
    Ok(())
}

/// What follows the fragments can have positions of its own.
#[test]
fn refuse_to_move_fragments_with_something_unknown() -> Result<()> {
    let unknown = [FRAGMENTED, b"\0\0\0\x10\x01\x02\x03\x04????????"].concat();
    refused(&unknown, "A much longer title than before", "fragmented")?;
    // One byte less leaves too little room for a padding atom.
    refused(&unknown, "LongOriginalTitl", "fragmented")
}

#[test]
fn refuse_to_replace_quicktime_keys() -> Result<()> {
    refused(KEYED, "New title", "QuickTime")
}

fn decode(path: &Path, seek: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-xerror"])
        .args(seek)
        .arg("-i")
        .arg(path)
        .args(["-map", "0:a", "-f", "f32le", "-"])
        .output()?;
    assert!(output.status.success() && !output.stdout.is_empty());
    Ok(output.stdout)
}

pub(super) fn audio(path: &Path) -> Result<Option<[Vec<u8>; 2]>> {
    if let Err(error) = Command::new("ffmpeg").arg("-version").output() {
        if error.kind() == std::io::ErrorKind::NotFound {
            return Ok(None);
        }
        return Err(error.into());
    }
    Ok(Some([decode(path, &[])?, decode(path, &["-ss", "0.8"])?]))
}

#[test]
fn relocate_every_fragment_when_growing_and_removing_tags() -> Result<()> {
    let index = FRAGMENTED.windows(4).position(|w| w == b"mfra").unwrap() - 4;
    // The final random access index is not in every file. FFmpeg omits it with +skip_trailer.
    for end in [FRAGMENTED.len(), index] {
        relocate(&FRAGMENTED[..end])?;
    }
    Ok(())
}

fn relocate(original: &[u8]) -> Result<()> {
    let (_dir, path) = fixture("m4a")?;
    let end = original.len();
    fs::write(&path, original)?;
    let before = audio(&path)?;
    let title = "A much longer title than before";
    change(&read(&path)?, &edit(Title, title))?.save(&path)?;
    assert_eq!(read(&path)?.fields[&Title], [title]);
    let grown = fs::read(&path)?;
    assert!(grown.len() > end);
    assert_eq!(audio(&path)?, before);

    // Disable padding to force a negative shift as well.
    Ilst::default().save_to_path(&path, WriteOptions::new().preferred_padding(0))?;
    let smaller = fs::read(&path)?;
    assert!(smaller.len() < end);
    assert_eq!(audio(&path)?, before);

    for bytes in [&grown, &smaller] {
        let positions = |name: &[u8]| {
            bytes
                .windows(4)
                .enumerate()
                .filter_map(|(i, w)| (w == name).then_some(i))
                .collect::<Vec<_>>()
        };
        let fragments = positions(b"moof");
        let headers = positions(b"tfhd");
        assert_eq!(fragments.len(), 5);
        assert_eq!(headers.len(), fragments.len());
        for (fragment, header) in fragments.into_iter().zip(headers) {
            assert_eq!(&bytes[header + 8..header + 12], &1_u32.to_be_bytes());
            assert_eq!(
                &bytes[header + 12..header + 20],
                &u64::try_from(fragment - 4)?.to_be_bytes()
            );
        }
        // The index has an entry for each fragment, with its time and its position first. Behind
        // them are the numbers of its track, its run and its sample, which take a byte each.
        let fragments = positions(b"moof").into_iter();
        for (entry, fragment) in fragments.enumerate() {
            let Some(index) = positions(b"tfra").pop() else {
                break;
            };
            assert_eq!(&bytes[index + 4..index + 5], [1]);
            assert_eq!(&bytes[index + 16..index + 20], &5_u32.to_be_bytes());
            let position = index + 20 + entry * 19 + 8;
            assert_eq!(
                &bytes[position..position + 8],
                &u64::try_from(fragment - 4)?.to_be_bytes()
            );
        }
    }
    Ok(())
}

#[test]
fn fragmented_edits_that_fit_keep_audio_and_indexes() -> Result<()> {
    let (_dir, path) = fixture("m4a")?;
    fs::write(&path, FRAGMENTED)?;
    let start = FRAGMENTED.windows(4).position(|w| w == b"moof").unwrap() - 4;
    let before = audio(&path)?;
    for title in [None, Some("A"), Some("LongOriginalTitle")] {
        let values = title.into_iter().map(str::to_owned).collect::<Vec<_>>();
        let edits = Fields::from([(Title, values.clone())]);
        change(&read(&path)?, &edits)?.save(&path)?;
        assert_eq!(
            read(&path)?.fields.get(&Title).cloned().unwrap_or_default(),
            values
        );
        assert_eq!(&fs::read(&path)?[start..], &FRAGMENTED[start..]);
        assert_eq!(audio(&path)?, before);
    }
    Ok(())
}

/// An audiobook has its chapters twice: as an atom beside the tag, and as a track of text that is
/// found by its position in the file, which moves when the tag grows.
#[test]
fn an_audiobook_keeps_its_chapters() -> Result<()> {
    let positions = |bytes: &[u8], name: &[u8]| -> Vec<usize> {
        let atoms = bytes.windows(4).enumerate();
        atoms
            .filter_map(|(at, atom)| (atom == name).then_some(at))
            .collect()
    };
    let word = |bytes: &[u8], at: usize| -> Result<usize> {
        Ok(u32::from_be_bytes(bytes[at..at + 4].try_into()?).try_into()?)
    };
    // The start of the sound, and the names of the chapters with 12 bytes between them.
    let pieces = |bytes: &[u8]| -> Result<Vec<Vec<u8>>> {
        let mut pieces = Vec::new();
        for table in positions(bytes, b"stco") {
            for entry in 0..word(bytes, table + 8)? {
                let start = word(bytes, table + 12 + entry * 4)?;
                pieces.push(bytes[start..start + 22].to_vec());
            }
        }
        Ok(pieces)
    };
    let list = |bytes: &[u8]| -> Result<Vec<u8>> {
        let at = positions(bytes, b"chpl")[0];
        Ok(bytes[at - 4..at - 4 + word(bytes, at - 4)?].to_vec())
    };
    let before = pieces(AUDIOBOOK)?;
    assert!(before[1].starts_with(b"\0\x03One") && before[1].ends_with(b"\0\x03Two"));

    let (dir, _) = fixture("m4a")?;
    let path = dir.path().join("book.m4b");
    fs::write(&path, AUDIOBOOK)?;
    let sound = audio(&path)?;
    let long = "A much longer title than before".repeat(100);
    for title in [long.as_str(), "A"] {
        change(&read(&path)?, &edit(Title, title))?.save(&path)?;
        let data = read(&path)?;
        assert_eq!(data.fields[&Title], [title]);
        assert_eq!(data.format.extension(), "M4A");
        let saved = fs::read(&path)?;
        assert!(saved.len() > AUDIOBOOK.len() + long.len() / 2);
        assert_eq!(pieces(&saved)?, before);
        assert_eq!(list(&saved)?, list(AUDIOBOOK)?);
        assert_eq!(audio(&path)?, sound);
    }
    Ok(())
}

#[test]
fn ordinary_itunes_tags_still_save() -> Result<()> {
    let (_dir, path) = fixture("m4a")?;
    write(&path, &edit(Artist, "Artist"))?;
    for title in ["A much longer title than before", "A"] {
        change(&read(&path)?, &edit(Title, title))?.save(&path)?;
        let data = read(&path)?;
        assert_eq!(data.fields[&Title], [title]);
        assert_eq!(data.fields[&Artist], ["Artist"]);
    }
    Ok(())
}

#[test]
fn a_text_in_utf_16_keeps_its_type_when_another_tag_changes() -> Result<()> {
    let (_dir, path) = fixture("m4a")?;
    let text = "Två 🎵";
    let data: Vec<_> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let mut tag = Ilst::new();
    let codes = [
        (*b"\xa9nam", DataType::Utf16),
        (*b"sonm", DataType::Utf16Sort),
    ];
    for (name, code) in codes {
        let data = data.clone();
        tag.insert(Atom::new(
            AtomIdent::Fourcc(name),
            AtomData::Unknown { code, data },
        ));
    }
    tag.save_to_path(&path, WriteOptions::new())?;
    let stored = |name: [u8; 4], code| {
        let file = fs::read(&path).unwrap();
        let length = u32::try_from(data.len() + 16).unwrap().to_be_bytes();
        let code = u32::from(code).to_be_bytes();
        let atom = [name.as_slice(), &length, b"data", &code, &[0; 4], &data].concat();
        file.windows(atom.len()).any(|part| part == atom)
    };
    assert!(codes.iter().all(|&(name, code)| stored(name, code)));

    change(&read(&path)?, &edit(Album, "Pier"))?.save(&path)?;
    let after = read(&path)?;
    assert_eq!(after.fields[&Title], [text]);
    assert_eq!(after.fields[&Album], ["Pier"]);
    assert!(codes.iter().all(|&(name, code)| stored(name, code)));

    change(&read(&path)?, &edit(Title, "Tre"))?.save(&path)?;
    assert_eq!(read(&path)?.fields[&Title], ["Tre"]);
    Ok(())
}
