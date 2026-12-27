//! Tell an MP4 file with a song from a video, without reading more than the list of its tracks.

use std::{
    fs::File,
    io::{self, BufReader, Read, Seek},
    path::Path,
};

/// What the tracks of an MP4 file are.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Tracks {
    /// Whether there is sound.
    pub sound: bool,
    /// Whether there is a video. The pictures of the chapters of an audiobook or a podcast are none.
    pub video: bool,
}

/// What the file has about one track.
#[derive(Default)]
struct Track {
    number: Option<u32>,
    kind: Option<[u8; 4]>,
    /// The tracks with the titles and the pictures of its chapters.
    chapters: Vec<u32>,
}

/// Look for the tracks of an MP4 file. One without a list of them, or with a broken one, has none.
pub(crate) fn tracks(path: &Path) -> io::Result<Tracks> {
    let file = File::open(path)?;
    let end = file.metadata()?.len();
    let mut tracks = Vec::new();
    match collect(&mut BufReader::new(file), *b"file", end, &mut tracks) {
        Err(error) if error.kind() != io::ErrorKind::UnexpectedEof => return Err(error),
        _ => {}
    }
    let chapters: Vec<_> = tracks.iter().flat_map(|track| &track.chapters).collect();
    let mut found = Tracks::default();
    for track in &tracks {
        let shown = |number| !chapters.contains(&number);
        match track.kind.as_ref() {
            Some(b"soun") => found.sound = true,
            Some(b"vide") if track.number.as_ref().is_none_or(shown) => found.video = true,
            _ => {}
        }
    }
    Ok(found)
}

/// Read about each track from here to the `end` of the file or of the atom around it, which has
/// this name.
fn collect(
    reader: &mut BufReader<File>,
    around: [u8; 4],
    end: u64,
    tracks: &mut Vec<Track>,
) -> io::Result<()> {
    let mut start = reader.stream_position()?;
    while start + 8 <= end {
        let (size, name): ([u8; 4], [u8; 4]) = (array(reader)?, array(reader)?);
        let size = match u32::from_be_bytes(size) {
            0 => end - start,
            1 => u64::from_be_bytes(array(reader)?),
            size => size.into(),
        };
        let next = start.checked_add(size.max(8)).filter(|next| *next <= end);
        let Some(next) = next else {
            // The rest is missing, as in a file that is still being downloaded.
            break;
        };
        match (&around, &name, tracks.last_mut()) {
            (b"file", b"moov", _) | (b"trak", b"mdia" | b"tref", _) => {
                collect(reader, name, next, tracks)?;
            }
            (b"moov", b"trak", _) => {
                tracks.push(Track::default());
                collect(reader, name, next, tracks)?;
            }
            (b"trak", b"tkhd", Some(track)) => {
                // Two times come before the number. They are longer in the second version.
                let [version, ..] = array::<4>(reader)?;
                reader.seek_relative(if version == 1 { 16 } else { 8 })?;
                track.number = Some(u32::from_be_bytes(array(reader)?));
            }
            (b"mdia", b"hdlr", Some(track)) => {
                // The version, the flags and a number that is always zero come before the kind.
                reader.seek_relative(8)?;
                track.kind = Some(array(reader)?);
            }
            (b"tref", b"chap", Some(track)) => {
                while reader.stream_position()? + 4 <= next {
                    track.chapters.push(u32::from_be_bytes(array(reader)?));
                }
            }
            _ => {}
        }
        // Most atoms are small, so the next one is often in the buffer already.
        let ahead = next.checked_signed_diff(reader.stream_position()?);
        reader.seek_relative(ahead.ok_or(io::ErrorKind::InvalidData)?)?;
        start = next;
    }
    Ok(())
}

fn array<const N: usize>(reader: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    reader.read_exact(&mut bytes)?;
    Ok(bytes)
}
