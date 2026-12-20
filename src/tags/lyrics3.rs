//! The Lyrics3 tag, which comes right before an `ID3v1` tag and is only found with it.
//!
//! The older version has only lyrics. The newer one has fields, each with three letters for its name
//! and five digits for its size. The app reads both, and can only take them out.

use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

use super::{Error, Items, Result, TagKind, id3v1};

const BEGIN: &[u8] = b"LYRICSBEGIN";
/// The end of the older version, which has up to 5100 bytes in between.
const END: &[u8] = b"LYRICSEND";
const MOST: u64 = 5100;
/// The end of the newer version, after six digits with the size of what is before them.
const SIZED: &[u8] = b"LYRICS200";
const DIGITS: usize = 6;
/// The field that only says which others there are.
const INDICATIONS: &str = "IND";
/// The field with the lyrics.
const LYRICS: &str = "LYR";

/// A tag and the place where it starts.
struct Found {
    start: u64,
    items: Items,
}

/// Read what a file has before its `ID3v1` tag. One that is damaged counts as none.
///
/// Several can follow each other, which a removal takes out together. The last one counts first,
/// and those before it add what it lacks.
pub(super) fn read(file: &mut (impl Read + Seek)) -> Result<Option<Items>> {
    let mut end = id3v1::Tag::start(file)?;
    let mut read: Option<Items> = None;
    loop {
        let found = match before(file, end) {
            Ok(Some(found)) if found.start < end => found,
            Ok(_) | Err(Error::NotRemoved(..)) => return Ok(read),
            Err(error) => return Err(error),
        };
        end = found.start;
        read = Some(match read {
            None => found.items,
            Some(later) => {
                let earlier = found.items.iter().filter(|(key, _)| !later.contains(key));
                let items = later.iter().chain(earlier);
                items
                    .flat_map(|(key, texts)| texts.into_iter().map(move |text| (key, text)))
                    .collect()
            }
        });
    }
}

/// Take all such tags out of a file, and leave the `ID3v1` tag behind them.
pub(super) fn remove(path: &Path) -> Result<()> {
    let mut file = File::options().read(true).write(true).open(path)?;
    let legacy = id3v1::Tag::read(&mut file)?;
    let start = id3v1::Tag::start(&mut file)?;
    let mut end = start;
    while let Some(found) = before(&mut file, end)? {
        end = found.start;
    }
    if end < start {
        file.set_len(end)?;
        if let Some(legacy) = legacy {
            legacy.save(path)?;
        }
    }
    Ok(())
}

/// The tag that ends at this place of a file.
fn before(file: &mut (impl Read + Seek), end: u64) -> Result<Option<Found>> {
    let around = (BEGIN.len() + END.len()) as u64;
    let last = end.saturating_sub(MOST + around);
    let bytes = part(file, last, end)?;
    let missing = || Error::NotRemoved(TagKind::Lyrics3, "its start is missing");
    if let Some(text) = bytes.strip_suffix(END) {
        let mut places = text.windows(BEGIN.len());
        let start = places.rposition(|text| text == BEGIN);
        let start = start.ok_or_else(missing)?;
        let lyrics = decode(&text[start + BEGIN.len()..]);
        let lyrics = Some(lyrics).filter(|lyrics| !lyrics.trim().is_empty());
        return Ok(Some(Found {
            start: last + start as u64,
            items: lyrics.map(|lyrics| (LYRICS, lyrics)).into_iter().collect(),
        }));
    }
    let Some(sized) = bytes.strip_suffix(SIZED) else {
        return Ok(None);
    };
    let size = sized.last_chunk::<DIGITS>().and_then(|size| number(size));
    let size = size.ok_or_else(missing)?;
    let stop = end - (SIZED.len() + DIGITS) as u64;
    let start = stop.checked_sub(size as u64).ok_or_else(missing)?;
    let body = part(file, start, stop)?;
    let body = body.strip_prefix(BEGIN).ok_or_else(missing)?;
    Ok(Some(Found {
        start,
        items: fields(body),
    }))
}

fn part(file: &mut (impl Read + Seek), start: u64, end: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.seek(SeekFrom::Start(start))?;
    file.take(end - start).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The fields of the newer version with a text. Anything that is not a field ends the tag.
fn fields(mut rest: &[u8]) -> Items {
    let mut fields = Vec::new();
    while let Some((name, after)) = rest.split_first_chunk::<3>()
        && let Some((size, after)) = after.split_first_chunk::<5>()
        && let Some((text, next)) = number(size).and_then(|size| after.split_at_checked(size))
    {
        let (name, text) = (decode(name), decode(text));
        if name != INDICATIONS && !text.trim().is_empty() {
            fields.push((name, text));
        }
        rest = next;
    }
    fields.into_iter().collect()
}

fn number(digits: &[u8]) -> Option<usize> {
    let digits = Some(digits).filter(|digits| digits.iter().all(u8::is_ascii_digit))?;
    str::from_utf8(digits).ok()?.parse().ok()
}

/// The text is in Latin-1, although some programs write UTF-8.
fn decode(bytes: &[u8]) -> String {
    let text = str::from_utf8(bytes).map(str::to_owned);
    text.unwrap_or_else(|_| bytes.iter().map(|&byte| char::from(byte)).collect())
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    const FIELDS: &[u8] = b"IND000020\x30ETT00005TitleINF00001 LYR00003La\xe9";

    fn sized(body: &[u8]) -> Vec<u8> {
        let size = format!("{:06}", BEGIN.len() + body.len());
        [BEGIN, body, size.as_bytes(), SIZED].concat()
    }

    /// Audio with a tag before an `ID3v1` one.
    fn file(tag: &[u8]) -> Vec<u8> {
        let mut legacy = b"TAG".to_vec();
        legacy.resize(128, 0);
        [&[b'-'; 200], tag, &legacy].concat()
    }

    #[test]
    fn both_versions_are_read_and_removed() {
        let old = [BEGIN, b"La la", END].concat();
        let fields = vec![("ETT", vec!["Title"]), ("LYR", vec!["La\u{e9}"])];
        for (tag, expected) in [
            (old.clone(), vec![("LYR", vec!["La la"])]),
            (sized(FIELDS), fields.clone()),
            ([old.clone(), sized(FIELDS)].concat(), fields),
            // The lyrics of the older tag count, as the newer one has none.
            (
                [old, sized(b"ETT00005Title")].concat(),
                vec![("ETT", vec!["Title"]), ("LYR", vec!["La la"])],
            ),
        ] {
            let bytes = file(&tag);
            let items = read(&mut Cursor::new(&bytes)).unwrap().unwrap();
            assert_eq!(items.iter().collect::<Vec<_>>(), expected);
            let copy = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(copy.path(), &bytes).unwrap();
            remove(copy.path()).unwrap();
            assert_eq!(std::fs::read(copy.path()).unwrap(), file(&[]));
        }
        assert!(read(&mut Cursor::new(file(&[]))).unwrap().is_none());
    }

    #[test]
    fn a_tag_without_its_start_stays() {
        for tag in [
            END.to_vec(),
            [b"000900", SIZED].concat(),
            [b"000100", SIZED].concat(),
        ] {
            let bytes = file(&tag);
            assert!(read(&mut Cursor::new(&bytes)).unwrap().is_none());
            let copy = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(copy.path(), &bytes).unwrap();
            assert!(matches!(remove(copy.path()), Err(Error::NotRemoved(..))));
            assert_eq!(std::fs::read(copy.path()).unwrap(), bytes);
        }
    }
}
