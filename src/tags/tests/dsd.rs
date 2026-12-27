//! DSD files: where the tag is in them, and what surrounds it.

use std::{fs, path::Path};

use super::{
    Artist, Error, Location, Result, TagKind, Title, Use, append_chunk, change, edit, fixture,
    frame, items, payload, read, settings, tag, write,
};
use crate::tags::{self, Field, Fields, Format, stated_length};

/// A chunk of a DSDIFF file.
pub(super) fn chunk(id: [u8; 4], content: &[u8]) -> Vec<u8> {
    let size = (content.len() as u64).to_be_bytes();
    let mut chunk = [&id[..], &size, content].concat();
    chunk.resize(chunk.len().next_multiple_of(2), 0);
    chunk
}

/// Put a tag where most programs have it.
pub(super) fn give(path: &Path, tag: &[u8]) -> Result<()> {
    let mut data = fs::read(path)?;
    if data.starts_with(b"FRM8") {
        return append_chunk(path, *b"ID3 ", tag);
    }
    let start = data.len();
    data.extend(tag);
    let sizes = [data.len() as u64, start as u64].map(u64::to_le_bytes);
    data[12..28].copy_from_slice(sizes.as_flattened());
    Ok(fs::write(path, data)?)
}

/// Put a chunk at the start of what describes the sound of a DSDIFF file.
fn describe(path: &Path, chunk: &[u8]) -> Result<()> {
    let mut data = fs::read(path)?;
    let start = data.windows(4).position(|id| id == b"PROP").unwrap();
    for place in [4, start + 4] {
        let size = u64::from_be_bytes(data[place..place + 8].try_into()?) + chunk.len() as u64;
        data[place..place + 8].copy_from_slice(&size.to_be_bytes());
    }
    data.splice(start + 16..start + 16, chunk.iter().copied());
    Ok(fs::write(path, data)?)
}

/// The IDs of the chunks at the top of a DSDIFF file. The sizes have to be right for that.
fn outline(data: &[u8]) -> String {
    let size = |start: usize| u64::from_be_bytes(data[start + 4..start + 12].try_into().unwrap());
    assert_eq!(size(0), data.len() as u64 - 12);
    let mut ids = Vec::new();
    let mut start = 16;
    while start < data.len() {
        ids.push(String::from_utf8_lossy(&data[start..start + 4]).into_owned());
        start += 12 + usize::try_from(size(start)).unwrap().next_multiple_of(2);
    }
    assert_eq!(start, data.len());
    ids.join("|")
}

fn title(text: &str) -> Vec<u8> {
    let text = [b"\x03", text.as_bytes()].concat();
    tag(4, 0, &frame(*b"TIT2", 0, &text))
}

#[test]
fn the_tag_of_a_dsf_file_is_at_its_end() -> Result<()> {
    let (_dir, path) = fixture("dsf")?;
    let original = fs::read(&path)?;
    let sizes = |data: &[u8]| {
        let size = |start: usize| u64::from_le_bytes(data[start..start + 8].try_into().unwrap());
        [size(12), size(20)]
    };
    write(&path, &edit(Title, &"Long ".repeat(500)))?;
    write(&path, &edit(Title, "Short"))?;
    let data = fs::read(&path)?;
    let (size, end) = (data.len() as u64, original.len() as u64);
    assert_eq!(sizes(&data), [size, end]);
    assert_eq!(&data[original.len()..original.len() + 3], b"ID3");
    assert_eq!(data[28..original.len()], original[28..]);

    write(&path, &Fields::from([(Title, Vec::new())]))?;
    assert!(fs::read(&path)? == original);

    // A place that is not behind the sound.
    for wrong in [40_u64, size * 2] {
        let mut damaged = data.clone();
        damaged[20..28].copy_from_slice(&wrong.to_le_bytes());
        fs::write(&path, &damaged)?;
        let metadata = read(&path)?;
        assert!(metadata.fields.is_empty() && metadata.properties.duration().as_millis() == 70);
        let error = write(&path, &edit(Title, "New")).unwrap_err();
        assert!(matches!(error, Error::DsdLayout(_)), "{error}");
        assert!(fs::read(&path)? == damaged);
    }
    Ok(())
}

#[test]
fn the_tag_of_a_dsdiff_file_keeps_its_place() -> Result<()> {
    for id in [*b"ID3 ", *b"id3 "] {
        for (inside, before) in [(false, false), (false, true), (true, false)] {
            let (_dir, path) = fixture("dff")?;
            let original = fs::read(&path)?;
            if inside {
                describe(&path, &chunk(id, &title("Old")))?;
            } else {
                append_chunk(&path, id, &title("Old"))?;
            }
            if before {
                append_chunk(&path, *b"MANF", b"odd")?;
            }
            let expected = outline(&fs::read(&path)?);
            for new in ["New", &"Longer ".repeat(300), "Short"] {
                write(&path, &edit(Title, new))?;
                assert_eq!(read(&path)?.fields[&Title], [new]);
                let data = fs::read(&path)?;
                assert_eq!(outline(&data), expected);
                assert_eq!(payload("dff", &data), payload("dff", &original));
            }
            write(&path, &Fields::from([(Title, Vec::new())]))?;
            let mut original = original;
            if before {
                fs::write(&path, &original)?;
                append_chunk(&path, *b"MANF", b"odd")?;
                original = fs::read(&path)?;
            }
            assert!(fs::read(&path)? == original);
        }
    }
    Ok(())
}

#[test]
fn the_two_tags_of_a_dsdiff_file_become_one() -> Result<()> {
    let (_dir, path) = fixture("dff")?;
    let original = fs::read(&path)?;
    let frames = [
        frame(*b"TIT2", 0, b"\x03Hidden"),
        frame(*b"TALB", 0, b"\x03Album"),
        frame(*b"PRIV", 0, b"owner\0data"),
    ];
    describe(&path, &chunk(*b"ID3 ", &tag(4, 0, &frames.concat())))?;
    append_chunk(&path, *b"ID3 ", &title("Shown"))?;
    let before = read(&path)?;
    assert_eq!(before.fields[&Title], ["Shown"]);
    assert_eq!(before.fields[&Field::Album], ["Album"]);
    write(&path, &edit(Artist, "New"))?;
    let after = read(&path)?;
    assert_eq!(after.fields[&Title], ["Shown"]);
    assert_eq!(after.fields[&Field::Album], ["Album"]);
    let data = fs::read(&path)?;
    assert_eq!(outline(&data), "FVER|PROP|DSD |ID3 ");
    assert!(super::contains(&data, b"owner\0data"));
    for hidden in ["TIT2", "TALB"] {
        let count = data.windows(4).filter(|id| *id == hidden.as_bytes());
        assert_eq!(count.count(), 1, "{hidden}");
    }
    assert_eq!(payload("dff", &data), payload("dff", &original));
    Ok(())
}

/// `sacd_extract` can write an album into one file, with a tag for each song.
#[test]
fn tags_of_several_songs_are_not_those_of_the_file() -> Result<()> {
    let (_dir, path) = fixture("dff")?;
    for song in ["One", "Two"] {
        append_chunk(&path, *b"ID3 ", &title(song))?;
    }
    // The field of the artist is damaged.
    let info = [
        chunk(*b"DIAR", b"\0\0"),
        chunk(*b"DITI", b"\0\0\0\x05Album"),
    ];
    append_chunk(&path, *b"DIIN", &info.concat())?;
    let before = fs::read(&path)?;
    let metadata = read(&path)?;
    assert_eq!(metadata.fields[&Title], ["Album"]);
    let error = write(&path, &edit(Title, "New")).unwrap_err();
    assert!(
        error.to_string().contains("tags of several songs"),
        "{error}"
    );
    assert!(fs::read(&path)? == before);
    // Its own fields can still be written.
    let custom = settings(|rules| rules.choose(Format::Dsdiff, Location::Id3, Use::Ignore));
    tags::write(&path, &edit(Title, "New"), &custom)?;
    assert_eq!(read(&path)?.fields[&Title], ["New"]);
    assert_eq!(outline(&fs::read(&path)?), outline(&before));
    Ok(())
}

#[test]
fn the_fields_of_dsdiff_itself_are_updated() -> Result<()> {
    let text = |id, text: &[u8]| {
        let size = u32::try_from(text.len()).unwrap().to_be_bytes();
        chunk(id, &[&size[..], text].concat())
    };
    let (_dir, path) = fixture("dff")?;
    // As sacd_extract writes them: in Latin-1, and with an even size.
    let artist = chunk(*b"DIAR", b"\0\0\0\x05Bj\xf6rk\0");
    let info = [
        artist.clone(),
        text(*b"DITI", b"Old"),
        chunk(*b"XYZW", b"keep"),
    ]
    .concat();
    append_chunk(&path, *b"DIIN", &info)?;
    append_chunk(&path, *b"ID3 ", &title("Old"))?;
    let stored = |path: &Path| -> Result<Vec<String>> {
        let metadata = read(path)?;
        let items = items(&metadata, Location::Dsdiff);
        Ok(["DIAR", "DITI"].map(|key| items.get(key).join("|")).into())
    };
    assert_eq!(stored(&path)?, ["Björk", "Old"]);

    write(&path, &edit(Title, "Jóga"))?;
    assert_eq!(stored(&path)?, ["Björk", "Jóga"]);
    let data = fs::read(&path)?;
    assert_eq!(outline(&data), "FVER|PROP|DSD |DIIN|ID3 ");
    // What was not edited has the same bytes, and the new title is in Latin-1 as well.
    let info = [artist, text(*b"DITI", b"J\xf3ga"), chunk(*b"XYZW", b"keep")].concat();
    assert!(super::contains(&data, &chunk(*b"DIIN", &info)));

    // Not all characters are in it.
    for title in ["東京", "Ã¶"] {
        write(&path, &edit(Title, title))?;
        assert_eq!(stored(&path)?, ["Björk", title]);
    }

    let custom = settings(|rules| rules.choose(Format::Dsdiff, Location::Dsdiff, Use::Remove));
    let metadata = tags::read(&path, &custom)?;
    let after = change(&metadata, &edit(Title, "New"))?.save(&path)?;
    assert!(after.tags.get(TagKind::Dsdiff.location()).is_none());
    let data = fs::read(&path)?;
    assert!(super::contains(
        &data,
        &chunk(*b"DIIN", &chunk(*b"XYZW", b"keep"))
    ));
    Ok(())
}

/// The compressed form, whose index says where in the file each part of the sound is.
#[test]
fn compressed_sound_is_not_moved_away_from_its_index() -> Result<()> {
    let sound = [
        chunk(*b"FRTE", b"\0\0\x01\xc2\0\x4b"),
        chunk(*b"DSTF", b"sound"),
    ];
    for index in [false, true] {
        for inside in [false, true] {
            let (_dir, path) = fixture("dff")?;
            let mut data = fs::read(&path)?;
            let start = data.windows(4).rposition(|id| id == b"DSD ").unwrap();
            data.truncate(start);
            fs::write(&path, &data)?;
            append_chunk(&path, *b"DST ", &sound.concat())?;
            if index {
                append_chunk(&path, *b"DSTI", &[0; 12])?;
            }
            if inside {
                describe(&path, &chunk(*b"ID3 ", &title("Old")))?;
            } else {
                append_chunk(&path, *b"ID3 ", &title("Old"))?;
            }
            assert_eq!(stated_length(&path, "iff").unwrap().as_secs(), 6);
            let before = fs::read(&path)?;
            let saved = write(&path, &edit(Title, "Longer"));
            if index && inside {
                let error = saved.unwrap_err().to_string();
                assert!(error.contains("compressed sound"), "{error}");
                assert!(fs::read(&path)? == before);
            } else {
                saved?;
                assert_eq!(read(&path)?.fields[&Title], ["Longer"]);
                assert!(super::contains(&fs::read(&path)?, &sound.concat()));
            }
        }
    }
    Ok(())
}

#[test]
fn an_incomplete_dsdiff_file_is_read_but_not_saved() -> Result<()> {
    let (_dir, path) = fixture("dff")?;
    let whole = fs::read(&path)?;
    let junk = [&whole[..], b"TAGjunk"].concat();
    let zeros = [&whole[..], &[0; 100]].concat();
    for damaged in [&whole[..whole.len() - 1000], &junk, &zeros] {
        fs::write(&path, damaged)?;
        let properties = read(&path)?.properties;
        assert_eq!(properties.duration().as_millis(), 70);
        assert_eq!(properties.audio_bitrate(), Some(2822));
        let error = write(&path, &edit(Title, "New")).unwrap_err();
        assert!(matches!(error, Error::DsdLayout(_)), "{error}");
        assert!(fs::read(&path)? == damaged);
    }
    fs::write(&path, &whole[..40])?;
    assert!(read(&path).is_err());
    Ok(())
}

/// The file is read with this title, if it has one, but a save leaves it as it is.
fn read_only(path: &Path, data: &[u8], title: &[&str]) -> Result<()> {
    fs::write(path, data)?;
    let metadata = read(path)?;
    let found = metadata.fields.get(&Title);
    assert_eq!(found.map_or(&[][..], Vec::as_slice), title);
    let error = write(path, &edit(Title, "New")).unwrap_err();
    assert!(
        matches!(error, Error::DsdLayout(_) | Error::Id3Layout),
        "{error}"
    );
    assert!(fs::read(path)? == data);
    Ok(())
}

#[test]
fn a_tag_that_is_cut_off_does_not_hide_the_sound() -> Result<()> {
    for ext in ["dsf", "dff"] {
        let (_dir, path) = fixture(ext)?;
        let end = fs::read(&path)?.len();
        give(&path, &title("Old"))?;
        let whole = fs::read(&path)?;
        let header = if ext == "dsf" { 0 } else { 12 };
        // Where it starts, within its header and within the rest of it.
        for rest in [0, 3, 9, 10, 15] {
            read_only(&path, &whole[..end + header + rest], &[])?;
        }
    }
    let (_dir, path) = fixture("dff")?;
    let end = fs::read(&path)?.len();
    give(&path, &title("Old"))?;
    // The file ends with its sound, but it states more.
    let data = fs::read(&path)?;
    read_only(&path, &data[..end], &[])
}

#[test]
fn a_file_without_sound_is_not_saved() -> Result<()> {
    let (_dir, path) = fixture("dsf")?;
    let mut data = fs::read(&path)?;
    data[84..92].fill(0);
    read_only(&path, &data, &[])?;
    let (_dir, path) = fixture("dff")?;
    let mut data = fs::read(&path)?;
    data.truncate(data.windows(4).rposition(|id| id == b"DSD ").unwrap());
    fs::write(&path, &data)?;
    append_chunk(&path, *b"DSD ", b"")?;
    read_only(&path, &fs::read(&path)?, &[])
}

/// A chunk with an odd size has a byte behind it, which is not a part of the size. Without it, all
/// that follows moves with each change of what is in front of it, and players no longer find it.
#[test]
fn a_file_with_chunks_at_odd_places_is_not_saved() -> Result<()> {
    let (_dir, path) = fixture("dff")?;
    describe(&path, &chunk(*b"ID3 ", &title("Old")))?;
    let mut odd = chunk(*b"XYZW", b"odd");
    odd.pop();
    describe(&path, &odd)?;
    // What describes the sound has an odd size now, so it is followed by such a byte itself.
    let mut data = fs::read(&path)?;
    let sound = data.windows(4).rposition(|id| id == b"DSD ").unwrap();
    data.insert(sound, 0);
    let size = data.len() as u64 - 12;
    data[4..12].copy_from_slice(&size.to_be_bytes());
    assert_eq!(outline(&data), "FVER|PROP|DSD ");
    read_only(&path, &data, &["Old"])
}

#[test]
fn a_damaged_field_does_not_block_the_others() -> Result<()> {
    for ext in ["dsf", "dff"] {
        let (_dir, path) = fixture(ext)?;
        // UTF-16 that is cut off, and a space where the encoding belongs.
        let damaged = frame(*b"TALB", 0, b"\x01A\0b");
        let frames = [damaged.clone(), frame(*b"TIT2", 0, b" Old")].concat();
        give(&path, &tag(4, 0, &frames))?;
        assert_eq!(read(&path)?.fields, edit(Title, "Old"));
        write(&path, &edit(Artist, "New"))?;
        let data = fs::read(&path)?;
        let repaired = frame(*b"TIT2", 0, b"\0Old");
        assert!(super::contains(&data, &[damaged, repaired].concat()));
    }
    Ok(())
}
